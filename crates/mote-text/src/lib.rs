#![forbid(unsafe_code)]
//! Text for the UI and for `Label2D`/`Label3D`: fonts, shaping, wrapping and the glyph atlas.
//!
//! Two steps, so that simulation never depends on the window:
//! 1. [`TextEngine::layout`] places glyphs in design pixels. Cached; the same text always gives
//!    the same result.
//! 2. [`TextEngine::glyphs`] rasterises them for one display scale and returns quads into the
//!    atlas. Quads stay valid until the next [`TextEngine::begin_frame`]; ask again every frame.
//!
//! No system fonts are used. Built in: Inter (`sans-serif`), JetBrains Mono (`monospace`) and a
//! symbol font. A character missing in the wanted font comes from the next family in the style's
//! list, then Inter, symbols, JetBrains Mono, then any loaded font.

mod atlas;
mod fonts;

pub use atlas::GlyphQuad;

use atlas::Atlas;
use cosmic_text::{fontdb, Attrs, Buffer, Family, FeatureTag, FontFeatures, Metrics, Shaping};
use fonts::Fonts;
use mote_core::draw::AtlasPage;
use mote_core::glam::Vec2;
use mote_core::AssetSource;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    /// Stretch the spaces of every line but the last of a paragraph.
    Justify,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// Families in order of preference, as in CSS: `"Pixel, sans-serif"`. A name is a loaded
    /// family, a font file path given to `load_font`, or `sans-serif`/`serif`/`monospace`.
    /// Empty is the built-in font.
    pub family: String,
    /// Pixels.
    pub size: f32,
    /// 100..=900. The nearest face is used, thickened when it is too light.
    pub weight: u16,
    pub italic: bool,
    /// Multiple of `size`.
    pub line_height: f32,
    /// Extra pixels after each character.
    pub letter_spacing: f32,
    /// Digits of equal width, for timers and scores.
    pub tabular: bool,
    /// Taken from the first span of a layout.
    pub align: Align,
    /// Pixels above the baseline of the line, for small raised or lowered text.
    pub rise: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle { family: String::new(), size: 16.0, weight: 400, italic: false, line_height: 1.25, letter_spacing: 0.0, tabular: false, align: Align::Left, rise: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub(crate) face: u16,
    pub(crate) id: u16,
    pub(crate) weight: u16,
    pub(crate) fake_bold: bool,
    pub(crate) fake_italic: bool,
    pub size: f32,
    /// Origin on the baseline, relative to the layout.
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    /// Bytes of the text that this glyph stands for.
    pub start: u32,
    pub end: u32,
    /// Index of the span it came from.
    pub span: u16,
    pub rtl: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    pub glyphs: Range<usize>,
    /// Bytes of the text on this line, without the line break.
    pub text: Range<usize>,
    pub x: f32,
    pub width: f32,
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLayout {
    /// Widest line and sum of line heights.
    pub size: Vec2,
    /// Baseline of the first line, from the top.
    pub baseline: f32,
    pub lines: Vec<TextLine>,
    pub glyphs: Vec<Glyph>,
    /// Width of the longest word: the narrowest wrap width without breaking words.
    pub min_width: f32,
    /// Text was cut with an ellipsis.
    pub truncated: bool,
    /// Where characters start that show nothing, though no font has them.
    pub(crate) blank: Vec<u32>,
}

impl TextLayout {
    /// Position of the caret before byte `i`: x, and index of the line.
    pub fn caret(&self, i: usize) -> (f32, usize) {
        let l = self.lines.iter().rposition(|l| l.text.start <= i).unwrap_or(0);
        let Some(line) = self.lines.get(l) else { return (0.0, 0) };
        for g in &self.glyphs[line.glyphs.clone()] {
            let (s, e) = (g.start as usize, g.end as usize);
            if (s..e).contains(&i) {
                // Inside a ligature the caret moves in equal steps.
                let t = (i - s) as f32 / (e - s) as f32;
                return (g.x + g.advance * if g.rtl { 1.0 - t } else { t }, l);
            }
        }
        (line.x + line.width_with_spaces(&self.glyphs), l)
    }

    /// Byte index of the caret position nearest to a point.
    pub fn hit(&self, text: &str, p: Vec2) -> usize {
        let Some(line) = self.lines.iter().find(|l| p.y < l.top + l.height).or(self.lines.last()) else { return 0 };
        for g in &self.glyphs[line.glyphs.clone()] {
            if p.x < g.x + g.advance {
                let left = p.x < g.x + g.advance / 2.0;
                let i = if left != g.rtl { g.start } else { g.end } as usize;
                return (i..=text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(text.len());
            }
        }
        line.text.end
    }

    /// Bytes of the characters that no loaded font has; they are drawn as boxes.
    pub fn missing(&self) -> Vec<Range<usize>> {
        self.glyphs.iter().filter(|g| g.id == 0 && !self.blank.contains(&g.start)).map(|g| g.start as usize..g.end as usize).collect()
    }

    /// Glyphs of one span on one line as (left, right), for backgrounds and underlines.
    pub fn span_extent(&self, line: &TextLine, span: u16) -> Option<(f32, f32)> {
        self.glyphs[line.glyphs.clone()].iter().filter(|g| g.span == span).fold(None, |r, g| {
            let (a, b) = r.unwrap_or((g.x, g.x));
            Some((a.min(g.x), b.max(g.x + g.advance)))
        })
    }
}

impl TextLine {
    fn width_with_spaces(&self, glyphs: &[Glyph]) -> f32 {
        glyphs[self.glyphs.clone()].iter().map(|g| g.x + g.advance).fold(self.x, f32::max) - self.x
    }
}

/// How to break lines.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wrap {
    /// Available width. Lines are aligned in it, or to the longest line when `None`.
    pub width: Option<f32>,
    /// Keep every paragraph on one line even when `width` is smaller.
    pub no_wrap: bool,
    /// Cut lines that do not fit with "…". Only with `no_wrap`.
    pub ellipsis: bool,
}

pub struct TextEngine {
    system: cosmic_text::FontSystem,
    fonts: Fonts,
    atlas: Atlas,
    cache: HashMap<Vec<u8>, Arc<TextLayout>>,
    /// Characters that no font has: all so far, and those nobody was told about.
    missing: BTreeSet<char>,
    news: Vec<char>,
}

/// Layouts kept before the cache starts over.
const CACHE: usize = 4096;

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    pub fn new() -> Self {
        let (system, fonts) = Fonts::new();
        TextEngine { system, fonts, atlas: Atlas::new(), cache: HashMap::new(), missing: BTreeSet::new(), news: vec![] }
    }

    /// Load a `.ttf`, `.otf` or `.ttc` project file and return its family name. Afterwards both
    /// the name and the path work in [`TextStyle::family`]. Loading the same file again only
    /// does something when its content changed.
    pub fn load_font(&mut self, assets: &dyn AssetSource, path: &str) -> Result<String, String> {
        let data = assets.read(path).ok_or_else(|| {
            let files = assets.list();
            let fonts: Vec<&str> = files.iter().map(String::as_str).filter(|f| [".ttf", ".otf", ".ttc"].iter().any(|e| f.to_ascii_lowercase().ends_with(e))).collect();
            let hint = mote_core::registry::suggest(path, fonts).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            format!("font file `{path}` not found.{hint}")
        })?;
        let (name, changed) = self.fonts.load(&mut self.system, path, data)?;
        if changed {
            self.cache.clear();
        }
        Ok(name)
    }

    /// Give a loaded font file another name, for CSS `@font-face`.
    pub fn alias(&mut self, name: &str, path: &str) {
        if self.fonts.alias(name, path) {
            self.cache.clear();
        }
    }

    /// Every name usable in [`TextStyle::family`].
    pub fn families(&self) -> Vec<&str> {
        self.fonts.families()
    }

    /// Lay out one string. Wraps at `wrap_width` when given.
    pub fn layout(&mut self, text: &str, style: &TextStyle, wrap_width: Option<f32>) -> Arc<TextLayout> {
        self.layout_spans(&[(text, style)], Wrap { width: wrap_width, ..Default::default() })
    }

    /// Lay out a paragraph made of differently styled pieces.
    pub fn layout_spans(&mut self, spans: &[(&str, &TextStyle)], wrap: Wrap) -> Arc<TextLayout> {
        self.layout_lines(spans, wrap, 0)
    }

    /// The same with at most `lines` lines, the last one cut with "…"; 0 means any number.
    pub fn layout_lines(&mut self, spans: &[(&str, &TextStyle)], wrap: Wrap, lines: u16) -> Arc<TextLayout> {
        let mut key = Vec::with_capacity(64);
        key.extend(wrap.width.map_or(u32::MAX, f32::to_bits).to_le_bytes());
        key.push(wrap.no_wrap as u8 | (wrap.ellipsis as u8) << 1);
        key.extend(lines.to_le_bytes());
        for (text, s) in spans {
            for x in [text.len() as u32, s.family.len() as u32, s.size.to_bits(), s.line_height.to_bits(), s.letter_spacing.to_bits(), s.rise.to_bits()] {
                key.extend(x.to_le_bytes());
            }
            key.extend(s.weight.to_le_bytes());
            key.push(s.italic as u8 | (s.tabular as u8) << 1 | (s.align as u8) << 2);
            key.extend(s.family.as_bytes());
            key.extend(text.as_bytes());
        }
        if let Some(l) = self.cache.get(&key) {
            return l.clone();
        }
        let l = Arc::new(self.shape(spans, wrap, lines));
        if self.cache.len() >= CACHE {
            self.cache.clear();
        }
        self.cache.insert(key, l.clone());
        l
    }

    fn shape(&mut self, spans: &[(&str, &TextStyle)], wrap: Wrap, lines: u16) -> TextLayout {
        let mut out = TextLayout::default();
        let Some((_, first)) = spans.first() else { return out };
        // Pieces with one font each, so shaping never has to look for another font.
        let mut full = String::new();
        let mut runs = Vec::new();
        for (i, (text, style)) in spans.iter().enumerate() {
            let clean = if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text.to_string() };
            for (range, face) in self.fonts.runs(&clean, style) {
                runs.push((full.len() + range.start..full.len() + range.end, i, face));
            }
            full.push_str(&clean);
        }
        let metrics = |s: &TextStyle| {
            let size = s.size.clamp(1.0, 2000.0);
            Metrics::new(size, (size * s.line_height).max(1.0))
        };
        let attrs = |run: usize| {
            let (_, span, face) = &runs[run];
            let s = spans[*span].1;
            let mut a = Attrs::new().family(Family::Name(self.fonts.key(face.face))).weight(fontdb::Weight(face.weight)).metadata(run).metrics(metrics(s));
            if s.letter_spacing != 0.0 {
                a = a.letter_spacing(s.letter_spacing / s.size.max(1.0));
            }
            if s.tabular {
                let mut f = FontFeatures::new();
                f.enable(FeatureTag::new(b"tnum"));
                a = a.font_features(f);
            }
            a
        };
        let mut b = Buffer::new_empty(metrics(first));
        let width = wrap.width.map(|w| w.max(0.0));
        b.set_size(if wrap.no_wrap && !wrap.ellipsis { None } else { width }, None);
        b.set_wrap(if wrap.no_wrap { cosmic_text::Wrap::None } else { cosmic_text::Wrap::WordOrGlyph });
        if wrap.no_wrap && wrap.ellipsis {
            b.set_ellipsize(cosmic_text::Ellipsize::End(cosmic_text::EllipsizeHeightLimit::Lines(1)));
        } else if lines > 0 {
            b.set_ellipsize(cosmic_text::Ellipsize::End(cosmic_text::EllipsizeHeightLimit::Lines(lines as usize)));
        }
        let default = if runs.is_empty() { Attrs::new().family(Family::Name(self.fonts.key(0))) } else { attrs(0).metadata(0) };
        b.set_rich_text(runs.iter().enumerate().map(|(i, r)| (&full[r.0.clone()], attrs(i))), &default, Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.system, false);

        let starts: Vec<usize> = std::iter::once(0).chain(full.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let mut paragraphs = Vec::new();
        for r in b.layout_runs() {
            let base = starts.get(r.line_i).copied().unwrap_or(full.len());
            let from = out.glyphs.len();
            for g in r.glyphs {
                let (_, span, face) = runs.get(g.metadata).cloned().unwrap_or((0..0, 0, fonts::Pick { face: 0, weight: 400, fake_bold: false, fake_italic: false }));
                out.glyphs.push(Glyph {
                    face: self.fonts.index_of(g.font_id).unwrap_or(face.face),
                    id: g.glyph_id,
                    weight: face.weight,
                    fake_bold: face.fake_bold,
                    fake_italic: face.fake_italic,
                    size: g.font_size,
                    x: g.x + g.font_size * g.x_offset,
                    y: r.line_y + g.y - g.font_size * g.y_offset - spans.get(span).map_or(0.0, |s| s.1.rise),
                    advance: g.w,
                    start: (base + g.start) as u32,
                    end: (base + g.end) as u32,
                    span: span as u16,
                    rtl: g.level.is_rtl(),
                });
            }
            let glyphs = &out.glyphs[from..];
            let start = glyphs.iter().map(|g| g.start as usize).min().unwrap_or(base);
            let end = glyphs.iter().map(|g| g.end as usize).max().unwrap_or(base);
            // Trailing spaces do not count for alignment.
            let blank = |g: &Glyph| full.get(g.start as usize..g.end as usize).is_some_and(|t| !t.is_empty() && t.trim().is_empty());
            let trailing: f32 = glyphs.iter().rev().take_while(|g| blank(g)).map(|g| g.advance).sum();
            if out.lines.is_empty() {
                out.baseline = r.line_y;
            }
            out.lines.push(TextLine {
                glyphs: from..out.glyphs.len(),
                text: start..end,
                x: 0.0,
                width: (r.line_w - trailing).max(0.0),
                top: r.line_top,
                height: r.line_height,
                baseline: r.line_y,
            });
            paragraphs.push(r.line_i);
        }
        if full.ends_with('\n') && out.lines.last().is_some_and(|l| l.text.end < full.len()) && out.lines.len() < starts.len() {
            let l = out.lines.last().unwrap().clone();
            let top = l.top + l.height;
            out.lines.push(TextLine { glyphs: out.glyphs.len()..out.glyphs.len(), text: full.len()..full.len(), x: 0.0, width: 0.0, top, baseline: top + l.baseline - l.top, ..l });
            paragraphs.push(starts.len() - 1);
        }
        out.size.x = out.lines.iter().map(|l| l.width).fold(0.0, f32::max);
        out.size.y = out.lines.iter().map(|l| l.top + l.height).fold(0.0, f32::max);
        out.truncated = (wrap.ellipsis || lines > 0) && out.glyphs.last().is_some_and(|g| (g.end as usize) < full.len());
        out.min_width = min_width(&out, &full);
        let hidden = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202f}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}');
        out.blank = out.glyphs.iter().filter(|g| g.id == 0 && full.get(g.start as usize..g.end as usize).is_none_or(|t| t.chars().all(hidden))).map(|g| g.start).collect();
        for c in out.missing().into_iter().filter_map(|r| full.get(r)).flat_map(str::chars).filter(|c| !hidden(*c)) {
            if self.missing.insert(c) {
                self.news.push(c);
            }
        }

        let space = width.unwrap_or(out.size.x);
        for (i, l) in out.lines.iter_mut().enumerate() {
            let slack = space - l.width;
            let shift = match first.align {
                Align::Left => 0.0,
                Align::Center => slack / 2.0,
                Align::Right => slack,
                Align::Justify => {
                    let last = paragraphs.get(i + 1) != Some(&paragraphs[i]);
                    let glyphs = &mut out.glyphs[l.glyphs.clone()];
                    let gap = |g: &Glyph| full.get(g.start as usize..g.end as usize) == Some(" ");
                    let inner = glyphs.iter().rposition(|g| !gap(g)).unwrap_or(0);
                    let gaps = glyphs[..inner].iter().filter(|g| gap(g)).count();
                    if !last && gaps > 0 && slack > 0.0 {
                        let add = slack / gaps as f32;
                        let mut x = 0.0;
                        for (k, g) in glyphs.iter_mut().enumerate() {
                            g.x += x;
                            if k < inner && gap(g) {
                                g.advance += add;
                                x += add;
                            }
                        }
                        l.width = space;
                    }
                    0.0
                }
            };
            if shift != 0.0 {
                l.x = shift;
                out.glyphs[l.glyphs.clone()].iter_mut().for_each(|g| g.x += shift);
            }
        }
        out
    }

    /// Characters without a glyph in any font that were laid out since the last call, each once.
    pub fn take_missing(&mut self) -> Vec<char> {
        std::mem::take(&mut self.news)
    }

    /// Start drawing a new frame: quads returned before are no longer valid.
    pub fn begin_frame(&mut self) {
        self.atlas.begin_frame();
    }

    /// Quads for a layout, relative to its top left corner, in design pixels.
    /// `scale` is physical pixels per design pixel. For sharp text put the layout's origin on a
    /// whole physical pixel. `outline` gives the glyphs' outlines, that many design pixels wide,
    /// to be drawn before the fill (`outline` 0). `blur` softens them, for shadows.
    pub fn glyphs(&mut self, layout: &TextLayout, scale: f32, outline: f32, blur: f32) -> Vec<GlyphQuad> {
        let mut v = Vec::with_capacity(layout.glyphs.len());
        for g in &layout.glyphs {
            if g.id == 0 && layout.blank.contains(&g.start) {
                continue;
            }
            if let Some(q) = self.atlas.quad(&self.fonts, g, scale, outline, blur) {
                v.push(q);
            }
        }
        v
    }

    /// Atlas pages, indexed by [`GlyphQuad::page`]. Upload those whose `version` changed after
    /// all text of the frame was asked for.
    pub fn pages(&self) -> &[AtlasPage] {
        &self.atlas.pages
    }
}

fn min_width(l: &TextLayout, text: &str) -> f32 {
    let mut best = 0f32;
    for line in &l.lines {
        let mut word = 0.0;
        for g in &l.glyphs[line.glyphs.clone()] {
            let t = text.get(g.start as usize..g.end as usize).unwrap_or("");
            if !t.is_empty() && t.trim().is_empty() && t != "\u{a0}" {
                word = 0.0;
            } else {
                word += g.advance;
                best = best.max(word);
            }
        }
    }
    best
}
