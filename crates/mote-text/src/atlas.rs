//! Glyph images packed in square pages, by rows of similar height.
//!
//! When the pages are full, the one unused for longest is emptied. Pages used in the current
//! frame are never touched, so quads handed out this frame stay right; if all are in use, a page
//! is added.

use crate::fonts::Fonts;
use crate::Glyph;
use mote_core::draw::AtlasPage;
use mote_core::glam::Vec4;
use std::collections::HashMap;
use swash::scale::{image::Content, Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Join, Stroke, Transform, Vector};

const SIZE: u32 = 1024;
/// Pages kept before old ones are reused.
const PAGES: usize = 6;
/// Largest pixel size rasterised; bigger glyphs are stretched.
const MAX_PX: f32 = 512.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphQuad {
    pub page: u32,
    /// u0, v0, u1, v1.
    pub uv: Vec4,
    /// x, y, width, height in design pixels, relative to the layout.
    pub rect: Vec4,
    /// The image has its own colors (emoji): tint with white, only alpha applies.
    pub color_glyph: bool,
    pub span: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    face: u16,
    id: u16,
    weight: u16,
    fake: u8,
    size: u32,
    /// Quarter pixels right of a whole pixel.
    x: u8,
    /// Outline and blur in quarter pixels.
    outline: u16,
    blur: u16,
}

#[derive(Clone, Copy)]
struct Slot {
    page: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    left: i32,
    top: i32,
    color: bool,
}

struct Row {
    y: u32,
    h: u32,
    x: u32,
}

pub struct Atlas {
    pub pages: Vec<AtlasPage>,
    rows: Vec<Vec<Row>>,
    used: Vec<u64>,
    frame: u64,
    slots: HashMap<Key, Option<Slot>>,
    scaler: ScaleContext,
}

impl Atlas {
    pub fn new() -> Self {
        Atlas { pages: vec![], rows: vec![], used: vec![], frame: 1, slots: HashMap::new(), scaler: ScaleContext::new() }
    }

    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    pub fn quad(&mut self, fonts: &Fonts, g: &Glyph, scale: f32, outline: f32, blur: f32) -> Option<GlyphQuad> {
        let scale = if scale.is_finite() { scale.max(0.01) } else { 1.0 };
        let scale = scale.min(MAX_PX / g.size.max(1.0)).min(256.0 / (outline + blur).max(0.5));
        let px = g.x * scale;
        let bin = ((px - px.floor()) * 4.0).round();
        let (ix, bin) = if bin >= 4.0 { (px.floor() + 1.0, 0.0) } else { (px.floor(), bin) };
        let iy = (g.y * scale).round();
        let q = |v: f32| (v.max(0.0) * scale * 4.0).round() as u16;
        let key = Key {
            face: g.face,
            id: g.id,
            weight: g.weight,
            fake: g.fake_bold as u8 | (g.fake_italic as u8) << 1,
            size: (g.size * scale).to_bits(),
            x: bin as u8,
            outline: q(outline),
            blur: q(blur),
        };
        let slot = match self.slots.get(&key) {
            Some(s) => *s,
            None => {
                let s = self.render(fonts, &key);
                self.slots.insert(key, s);
                s
            }
        }?;
        self.used[slot.page as usize] = self.frame;
        let s = SIZE as f32;
        Some(GlyphQuad {
            page: slot.page,
            uv: Vec4::new(slot.x as f32 / s, slot.y as f32 / s, (slot.x + slot.w) as f32 / s, (slot.y + slot.h) as f32 / s),
            rect: Vec4::new(ix + slot.left as f32, iy - slot.top as f32, slot.w as f32, slot.h as f32) / scale,
            color_glyph: slot.color,
            span: g.span,
        })
    }

    fn render(&mut self, fonts: &Fonts, k: &Key) -> Option<Slot> {
        let face = &fonts.faces[k.face as usize];
        let size = f32::from_bits(k.size);
        if k.id == 0 {
            return self.missing(face.swash().glyph_metrics(&face.coords(k.weight)).scale(size).advance_width(0), size, k);
        }
        let mut scaler = self.scaler.builder(face.swash()).size(size).hint(false).normalized_coords(face.coords(k.weight)).build();
        const FILL: [Source; 3] = [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
        let mut r = Render::new(if k.outline > 0 { &FILL[2..] } else { &FILL });
        r.format(Format::Alpha).offset(Vector::new(k.x as f32 / 4.0, 0.0));
        if k.fake & 1 != 0 {
            r.embolden(size / 40.0);
        }
        if k.fake & 2 != 0 {
            r.transform(Some(Transform::skew(Angle::from_degrees(14.0), Angle::ZERO)));
        }
        if k.outline > 0 {
            let mut s = Stroke::new(k.outline as f32 / 2.0);
            s.join(Join::Round);
            r.style(s);
        }
        let img = r.render(&mut scaler, k.id)?;
        let (mut w, mut h) = (img.placement.width, img.placement.height);
        if w == 0 || h == 0 {
            return None;
        }
        let (mut left, mut top) = (img.placement.left, img.placement.top);
        let color = img.content == Content::Color && k.blur == 0;
        let mut data = img.data;
        if !color {
            if img.content == Content::Color {
                data = data.chunks_exact(4).map(|p| p[3]).collect();
            }
            if k.blur > 0 {
                let sigma = k.blur as f32 / 4.0 / 2.0;
                let pad = (sigma * 3.0).ceil() as u32;
                data = blur(&data, w, h, sigma, pad);
                (w, h, left, top) = (w + 2 * pad, h + 2 * pad, left - pad as i32, top + pad as i32);
            }
        }
        let (page, x, y) = self.place(w, h)?;
        let p = &mut self.pages[page as usize];
        for row in 0..h {
            for col in 0..w {
                let (i, o) = ((row * w + col) as usize, (((y + row) * SIZE + x + col) * 4) as usize);
                let px = if color { [data[i * 4], data[i * 4 + 1], data[i * 4 + 2], data[i * 4 + 3]] } else { [255, 255, 255, data[i]] };
                p.rgba[o..o + 4].copy_from_slice(&px);
            }
        }
        p.version += 1;
        Some(Slot { page, x, y, w, h, left, top, color })
    }

    /// The box for a character that no font has. Fonts draw it differently or not at all.
    fn missing(&mut self, advance: f32, size: f32, k: &Key) -> Option<Slot> {
        let line = (size / 14.0).round().max(1.0) as u32;
        let (w, h) = (((advance * 0.8).max(size * 0.3)).round() as u32, (size * 0.72).round() as u32);
        let grow = (k.outline / 4) as u32;
        let (w, h, line) = (w.max(3) + 2 * grow, h.max(4) + 2 * grow, line + 2 * grow);
        let mut data: Vec<u8> = (0..w * h).map(|i| (i % w, i / w)).map(|(x, y)| if x.min(y).min(w - 1 - x).min(h - 1 - y) < line { 255 } else { 0 }).collect();
        let (mut left, mut top) = ((advance * 0.1).round() as i32 - grow as i32, h as i32 - grow as i32);
        let (mut w, mut h) = (w, h);
        if k.blur > 0 {
            let sigma = k.blur as f32 / 8.0;
            let pad = (sigma * 3.0).ceil() as u32;
            data = blur(&data, w, h, sigma, pad);
            (w, h, left, top) = (w + 2 * pad, h + 2 * pad, left - pad as i32, top + pad as i32);
        }
        let (page, x, y) = self.place(w, h)?;
        self.put(page, x, y, w, &data);
        Some(Slot { page, x, y, w, h, left, top, color: false })
    }

    /// Copy coverage into a page.
    fn put(&mut self, page: u32, x: u32, y: u32, w: u32, data: &[u8]) {
        let p = &mut self.pages[page as usize];
        for (i, v) in data.iter().enumerate() {
            let o = (((y + i as u32 / w) * SIZE + x + i as u32 % w) * 4) as usize;
            p.rgba[o..o + 4].copy_from_slice(&[255, 255, 255, *v]);
        }
        p.version += 1;
    }

    /// Find room with a one pixel gap around the image.
    fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32, u32)> {
        let (w, h) = (w + 1, h + 1);
        if w >= SIZE || h >= SIZE {
            return None;
        }
        for p in 0..self.pages.len() {
            if let Some((x, y)) = fit(&mut self.rows[p], w, h) {
                return Some((p as u32, x, y));
            }
        }
        let old = (0..self.pages.len()).min_by_key(|p| self.used[*p]).filter(|p| self.pages.len() >= PAGES && self.used[*p] < self.frame);
        let p = match old {
            Some(p) => {
                self.slots.retain(|_, s| s.is_none_or(|s| s.page != p as u32));
                clear(&mut self.pages[p]);
                self.rows[p].clear();
                p
            }
            None => {
                let mut page = AtlasPage { size: SIZE, rgba: vec![0; (SIZE * SIZE * 4) as usize], version: 0 };
                clear(&mut page);
                self.pages.push(page);
                self.rows.push(vec![]);
                self.used.push(self.frame);
                self.pages.len() - 1
            }
        };
        self.used[p] = self.frame;
        fit(&mut self.rows[p], w, h).map(|(x, y)| (p as u32, x, y))
    }
}

/// Transparent white, so that filtering at glyph edges does not darken them.
fn clear(p: &mut AtlasPage) {
    p.rgba.chunks_exact_mut(4).for_each(|c| c.copy_from_slice(&[255, 255, 255, 0]));
    p.version += 1;
}

fn fit(rows: &mut Vec<Row>, w: u32, h: u32) -> Option<(u32, u32)> {
    // Rows at most a third taller than needed, so small glyphs do not waste tall rows.
    if let Some(r) = rows.iter_mut().filter(|r| r.h >= h && r.h <= h + h / 3 + 2 && r.x + w <= SIZE).min_by_key(|r| r.h) {
        r.x += w;
        return Some((r.x - w, r.y));
    }
    let y = rows.last().map_or(1, |r| r.y + r.h);
    if y + h > SIZE {
        return None;
    }
    rows.push(Row { y, h, x: 1 + w });
    Some((1, y))
}

fn blur(src: &[u8], w: u32, h: u32, sigma: f32, pad: u32) -> Vec<u8> {
    let kernel: Vec<f32> = (-(pad as i32)..=pad as i32).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = kernel.iter().sum();
    let (w, h, pad) = (w as usize, h as usize, pad as usize);
    let (ow, oh) = (w + 2 * pad, h + 2 * pad);
    let mut mid = vec![0f32; ow * h];
    for y in 0..h {
        for x in 0..w {
            let v = src[y * w + x] as f32 / sum;
            if v > 0.0 {
                kernel.iter().enumerate().for_each(|(k, c)| mid[y * ow + x + k] += v * c);
            }
        }
    }
    let mut out = vec![0f32; ow * oh];
    for y in 0..h {
        for (k, c) in kernel.iter().enumerate() {
            for x in 0..ow {
                out[(y + k) * ow + x] += mid[y * ow + x] * c / sum;
            }
        }
    }
    out.into_iter().map(|v| v.round().min(255.0) as u8).collect()
}
