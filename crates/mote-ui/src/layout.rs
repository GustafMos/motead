//! Boxes and their places. Elements become boxes with a Taffy style; runs of text become leaves
//! measured by `mote-text`. A change to a few boxes or texts is made in place ([`update`]), other
//! changes build the boxes again ([`layout`]); both keep the sizes and texts of what is the same.

use crate::dom::{Dom, El, Rect, Style};
use crate::props::*;
use crate::value::*;
use crate::{html, svg};
use mote_core::glam::{Affine2, Mat2, Mat3, Mat4, Vec2, Vec3};
use mote_text::{Align, TextEngine, TextLayout, TextStyle, Wrap};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use taffy::prelude::{auto, fr, length, percent};
use taffy::{
    compute_block_layout, compute_cached_layout, compute_flexbox_layout, compute_grid_layout, compute_leaf_layout, compute_root_layout, AvailableSpace, Cache, CacheTree, Display, LayoutInput,
    LayoutOutput, NodeId, Size,
};

type Css = taffy::Style<Arc<str>>;

/// Text placed inside an element.
#[derive(Clone)]
pub struct TextBox {
    pub layout: Arc<TextLayout>,
    /// Top left corner.
    pub at: Vec2,
    /// Element that styles each span.
    pub spans: Rc<[usize]>,
    /// Room the text was given.
    pub width: f32,
    pub text: Rc<str>,
}

#[derive(Clone, PartialEq, Debug)]
enum Leaf {
    None,
    /// Pieces with the element that styles them.
    Text { spans: Vec<(String, usize, TextStyle)>, no_wrap: bool, ellipsis: bool, lines: Option<usize> },
    /// Natural size.
    Image(Vec2),
}

struct Node {
    /// Element drawn by this box, and its key.
    el: Option<usize>,
    key: Option<Rc<str>>,
    /// Element whose text it holds.
    owner: usize,
    style: Css,
    kids: Vec<usize>,
    /// Box that this one is placed in.
    parent: usize,
    leaf: Leaf,
    /// Flowing elements whose text the leaf holds.
    run: Vec<usize>,
    /// Room after an item in a line of words.
    gap: f32,
    cache: Cache,
    out: taffy::Layout,
    /// Computed or changed since it was last placed.
    fresh: bool,
    /// Where it was last placed and what cuts it.
    placed: Option<(Vec2, Vec2, Option<usize>)>,
    /// The text without line breaks, and as it was last placed for some width.
    one: OnceCell<Arc<TextLayout>>,
    shaped: Option<TextBox>,
}

impl Leaf {
    /// Same size, whichever elements the text belongs to.
    fn alike(&self, o: &Leaf) -> bool {
        match (self, o) {
            (Leaf::Text { spans: a, no_wrap: aw, ellipsis: ae, lines: al }, Leaf::Text { spans: b, no_wrap: bw, ellipsis: be, lines: bl }) => {
                (aw, ae, al) == (bw, be, bl) && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && a.2 == b.2)
            }
            (a, b) => a == b,
        }
    }
}

#[derive(Default)]
pub struct Boxes {
    nodes: Vec<Node>,
    /// Lengths that depend on a percentage in more than one way, for `calc()` and `min()`.
    calc: Vec<Val>,
    /// Box of each element, or the one that holds its text; `NONE` if there is none.
    of: Vec<usize>,
    /// Something is `sticky`, so its place depends on scrolling.
    sticky: bool,
}

const NOWHERE: usize = usize::MAX;

struct Builder<'a> {
    dom: &'a Dom,
    image: &'a mut dyn FnMut(&str) -> Option<Vec2>,
    out: Boxes,
}

pub fn text_style(s: &Style) -> TextStyle {
    let size = s.font_size();
    TextStyle {
        family: s[FONT_FAMILY].str().into(),
        size,
        weight: s[FONT_WEIGHT].num() as u16,
        italic: !s.is(FONT_STYLE, "normal"),
        line_height: match &s[LINE_HEIGHT] {
            Val::Num(n) => *n,
            v => v.len(size) / size,
        },
        letter_spacing: s[LETTER_SPACING].len(size),
        tabular: s.is(FONT_VARIANT_NUMERIC, "tabular-nums"),
        align: match s.kw(TEXT_ALIGN) {
            "center" => Align::Center,
            "right" | "end" => Align::Right,
            "justify" => Align::Justify,
            _ => Align::Left,
        },
        rise: 0.0,
    }
}

/// Places absolute children itself instead of leaving them to an ancestor.
fn contains_absolute(e: &El) -> bool {
    !e.style.is(POSITION, "static") || !e.style.is(TRANSFORM, "none") || matches!(e.tag, "body" | "input" | "progress" | "select")
}
fn absolute(e: &El) -> bool {
    // Text shares the style of the element it is in, but only inherited values are its own.
    e.tag != "#text" && (e.style.is(POSITION, "absolute") || e.style.is(POSITION, "fixed"))
}
fn gone(e: &El) -> bool {
    e.hidden || e.tag != "#text" && e.style.is(DISPLAY, "none")
}

impl Builder<'_> {
    /// Taffy takes sums as an opaque handle; ours is the index, shifted past its tag bits.
    fn sum(&mut self, v: &Val) -> *const () {
        let calc = &mut self.out.calc;
        let i = calc.iter().position(|c| c == v).unwrap_or_else(|| {
            calc.push(v.clone());
            calc.len() - 1
        });
        std::ptr::without_provenance((i + 1) * 8)
    }
    fn dim(&mut self, v: &Val) -> taffy::Dimension {
        match v {
            Val::Len(l) if l.pct == 0.0 => length(l.px),
            Val::Len(l) if l.px == 0.0 => percent(l.pct),
            v if v.is_len() => taffy::Dimension::calc(self.sum(v)),
            _ => auto(),
        }
    }
    fn lpa(&mut self, v: &Val) -> taffy::LengthPercentageAuto {
        match v {
            Val::Len(l) if l.pct == 0.0 => length(l.px),
            Val::Len(l) if l.px == 0.0 => percent(l.pct),
            v if v.is_len() => taffy::LengthPercentageAuto::calc(self.sum(v)),
            _ => auto(),
        }
    }
    fn lp(&mut self, v: &Val) -> taffy::LengthPercentage {
        match v {
            Val::Len(l) if l.pct == 0.0 => length(l.px.max(0.0)),
            Val::Len(l) if l.px == 0.0 => percent(l.pct),
            v if v.is_len() => taffy::LengthPercentage::calc(self.sum(v)),
            _ => length(0f32),
        }
    }

    fn track(&mut self, v: &Val) -> taffy::TrackSizingFunction {
        match v {
            Val::Func("fr", a) => fr(a[0].num()),
            Val::Kw("min-content") => taffy::prelude::min_content(),
            Val::Kw("max-content") => taffy::prelude::max_content(),
            Val::Func("minmax", a) => {
                let (lo, hi) = (self.track(&a[0]), self.track(&a[1]));
                taffy::prelude::minmax(lo.min, hi.max)
            }
            v if v.is_len() => {
                let l = self.lp(v);
                l.into()
            }
            _ => auto(),
        }
    }

    fn css(&mut self, s: &Style) -> Css {
        use taffy::{AlignContent as C, AlignItems as A};
        let align = |p: usize| match s.kw(p) {
            "stretch" => Some(A::STRETCH),
            "flex-start" => Some(A::FLEX_START),
            "start" => Some(A::START),
            "center" => Some(A::CENTER),
            "flex-end" => Some(A::FLEX_END),
            "end" => Some(A::END),
            "baseline" => Some(A::BASELINE),
            _ => None,
        };
        let justify = |p: usize| match s.kw(p) {
            "flex-start" => Some(C::FLEX_START),
            "start" => Some(C::START),
            "center" => Some(C::CENTER),
            "flex-end" => Some(C::FLEX_END),
            "end" => Some(C::END),
            "space-between" => Some(C::SPACE_BETWEEN),
            "space-around" => Some(C::SPACE_AROUND),
            "space-evenly" => Some(C::SPACE_EVENLY),
            "stretch" => Some(C::STRETCH),
            _ => None,
        };
        let overflow = |p: usize, other: usize| match s.kw(p) {
            "hidden" => taffy::Overflow::Hidden,
            "scroll" | "auto" => taffy::Overflow::Scroll,
            // One visible side next to a clipped one clips too.
            _ if !s.is(other, "visible") => taffy::Overflow::Hidden,
            _ => taffy::Overflow::Visible,
        };
        let [bt, br, bb, bl] = s.borders();
        let mut out = Css {
            display: match s.kw(DISPLAY) {
                "flex" | "inline-flex" => Display::Flex,
                "grid" | "inline-grid" => Display::Grid,
                _ => Display::Block,
            },
            box_sizing: if s.is(BOX_SIZING, "content-box") { taffy::BoxSizing::ContentBox } else { taffy::BoxSizing::BorderBox },
            overflow: taffy::Point { x: overflow(OVERFLOW_X, OVERFLOW_Y), y: overflow(OVERFLOW_Y, OVERFLOW_X) },
            position: if s.is(POSITION, "absolute") || s.is(POSITION, "fixed") { taffy::Position::Absolute } else { taffy::Position::Relative },
            size: Size { width: self.dim(&s[WIDTH]), height: self.dim(&s[HEIGHT]) },
            min_size: Size { width: self.dim(&s[MIN_WIDTH]), height: self.dim(&s[MIN_HEIGHT]) },
            max_size: Size { width: self.dim(&s[MAX_WIDTH]), height: self.dim(&s[MAX_HEIGHT]) },
            aspect_ratio: match &s[ASPECT_RATIO] {
                Val::Num(n) if *n > 0.0 => Some(*n),
                _ => None,
            },
            margin: taffy::Rect { top: self.lpa(&s[MARGIN_TOP]), right: self.lpa(&s[MARGIN_RIGHT]), bottom: self.lpa(&s[MARGIN_BOTTOM]), left: self.lpa(&s[MARGIN_LEFT]) },
            padding: taffy::Rect { top: self.lp(&s[PADDING_TOP]), right: self.lp(&s[PADDING_RIGHT]), bottom: self.lp(&s[PADDING_BOTTOM]), left: self.lp(&s[PADDING_LEFT]) },
            border: taffy::Rect { top: length(bt), right: length(br), bottom: length(bb), left: length(bl) },
            align_items: align(ALIGN_ITEMS),
            align_self: align(ALIGN_SELF),
            justify_items: align(JUSTIFY_ITEMS),
            justify_self: align(JUSTIFY_SELF),
            align_content: justify(ALIGN_CONTENT),
            justify_content: justify(JUSTIFY_CONTENT),
            gap: Size { width: self.lp(&s[COLUMN_GAP]), height: self.lp(&s[ROW_GAP]) },
            flex_direction: match s.kw(FLEX_DIRECTION) {
                "column" => taffy::FlexDirection::Column,
                "row-reverse" => taffy::FlexDirection::RowReverse,
                "column-reverse" => taffy::FlexDirection::ColumnReverse,
                _ => taffy::FlexDirection::Row,
            },
            flex_wrap: match s.kw(FLEX_WRAP) {
                "wrap" => taffy::FlexWrap::Wrap,
                "wrap-reverse" => taffy::FlexWrap::WrapReverse,
                _ => taffy::FlexWrap::NoWrap,
            },
            flex_basis: self.dim(&s[FLEX_BASIS]),
            flex_grow: s[FLEX_GROW].num(),
            flex_shrink: s[FLEX_SHRINK].num(),
            ..Css::DEFAULT
        };
        if !s.is(POSITION, "static") && !s.is(POSITION, "sticky") {
            out.inset = taffy::Rect { top: self.lpa(&s[TOP]), right: self.lpa(&s[RIGHT]), bottom: self.lpa(&s[BOTTOM]), left: self.lpa(&s[LEFT]) };
        }
        if out.display == Display::Grid {
            out.grid_template_columns = self.template(&s[GRID_COLUMNS]);
            out.grid_template_rows = self.template(&s[GRID_ROWS]);
            out.grid_auto_columns = s[GRID_AUTO_COLUMNS].items().iter().map(|t| self.track(t)).collect();
            out.grid_auto_rows = s[GRID_AUTO_ROWS].items().iter().map(|t| self.track(t)).collect();
            out.grid_auto_flow = match s.kw(GRID_AUTO_FLOW) {
                "column" => taffy::GridAutoFlow::Column,
                "row dense" => taffy::GridAutoFlow::RowDense,
                "column dense" => taffy::GridAutoFlow::ColumnDense,
                _ => taffy::GridAutoFlow::Row,
            };
            let mut areas: Vec<taffy::GridTemplateArea<Arc<str>>> = vec![];
            for (r, row) in s[GRID_AREAS].items().iter().enumerate() {
                for (c, name) in row.str().split_whitespace().enumerate().filter(|n| !n.1.starts_with('.')) {
                    let (r, c) = (r as u16 + 1, c as u16 + 1);
                    match areas.iter_mut().find(|a| &*a.name == name) {
                        Some(a) => (a.row_end, a.column_end) = (a.row_end.max(r + 1), a.column_end.max(c + 1)),
                        None => areas.push(taffy::GridTemplateArea { name: name.into(), row_start: r, row_end: r + 1, column_start: c, column_end: c + 1 }),
                    }
                }
            }
            out.grid_template_areas = areas;
        }
        let place = |p: usize, end: bool| match &s[p] {
            Val::Num(n) => taffy::prelude::line(*n as i16),
            Val::Func("span", a) => taffy::prelude::span(a[0].num() as u16),
            Val::Str(name) => taffy::GridPlacement::NamedLine(format!("{name}-{}", if end { "end" } else { "start" }).as_str().into(), 1),
            _ => auto(),
        };
        out.grid_row = taffy::Line { start: place(GRID_ROW_START, false), end: place(GRID_ROW_END, true) };
        out.grid_column = taffy::Line { start: place(GRID_COLUMN_START, false), end: place(GRID_COLUMN_END, true) };
        out
    }

    fn template(&mut self, v: &Val) -> Vec<taffy::GridTemplateComponent<Arc<str>>> {
        v.items().iter().map(|t| match t {
            Val::Func("repeat", a) => {
                let tracks = a[1..].iter().map(|t| self.track(t)).collect();
                let count = match &a[0] {
                    Val::Kw("auto-fill") => taffy::RepetitionCount::AutoFill,
                    Val::Kw("auto-fit") => taffy::RepetitionCount::AutoFit,
                    n => taffy::RepetitionCount::Count(n.num() as u16),
                };
                taffy::GridTemplateComponent::Repeat(taffy::GridTemplateRepetition { count, tracks, line_names: vec![] })
            }
            t => taffy::GridTemplateComponent::Single(self.track(t)),
        }).collect()
    }

    fn add(&mut self, el: Option<usize>, owner: usize, style: Css, parent: usize) -> usize {
        let key = el.map(|e| self.dom.els[e].key.clone());
        self.out.nodes.push(Node { el, key, owner, style, kids: vec![], parent, leaf: Leaf::None, run: vec![], gap: 0.0, cache: Cache::new(), out: taffy::Layout::new(), fresh: true, placed: None, one: OnceCell::new(), shaped: None });
        let i = self.out.nodes.len() - 1;
        if let Some(e) = el {
            self.out.of[e] = i;
        }
        if i > 0 {
            self.out.nodes[parent].kids.push(i);
        }
        i
    }

    /// Text that flows with the text around it: plain inline elements without a box of their own.
    fn flows(&self, e: usize) -> bool {
        let el = &self.dom.els[e];
        if el.tag == "#text" || el.tag == "br" {
            return true;
        }
        let s = &el.style;
        let zero = |p: usize| matches!(&s[p], Val::Len(l) if *l == Len::default());
        // An offset or `clip-path` moves or cuts a box, so what can be dragged has one.
        s.is(DISPLAY, "inline")
            && s.is(POSITION, "static")
            && !el.interactive()
            && el.drag().is_none()
            && [MARGIN_TOP, MARGIN_RIGHT, MARGIN_BOTTOM, MARGIN_LEFT, PADDING_TOP, PADDING_RIGHT, PADDING_BOTTOM, PADDING_LEFT].iter().all(|p| zero(*p))
            && s.borders() == [0.0; 4]
            && s.is(WIDTH, "auto")
            && s.is(HEIGHT, "auto")
            && s.is(BACKGROUND_IMAGE, "none")
            && s.is(TRANSFORM, "none")
            && el.children.iter().all(|c| gone(&self.dom.els[*c]) || self.flows(*c))
    }
    fn inline_level(&self, e: usize) -> bool {
        let el = &self.dom.els[e];
        el.tag == "#text" || el.tag == "br" || el.style.kw(DISPLAY).starts_with("inline")
    }

    /// Text of a run of flowing elements, with white space folded as `white-space` says.
    fn pieces(&self, run: &[usize]) -> Vec<(String, usize)> {
        fn walk(dom: &Dom, e: usize, out: &mut Vec<(String, usize)>) {
            let el = &dom.els[e];
            if gone(el) {
                return;
            }
            if el.tag == "br" {
                out.push(("\u{2028}".into(), e));
            } else if !el.text.is_empty() {
                out.push((el.text.clone(), e));
            }
            el.children.iter().for_each(|c| walk(dom, *c, out));
        }
        let mut out = vec![];
        run.iter().for_each(|e| walk(self.dom, *e, &mut out));
        let mut space = true;
        for (t, e) in &mut out {
            let s = &self.dom.els[*e].style;
            let mode = s.kw(WHITE_SPACE);
            let (keep_spaces, keep_lines) = (matches!(mode, "pre" | "pre-wrap"), !matches!(mode, "normal" | "nowrap"));
            let mut r = String::with_capacity(t.len());
            for c in t.chars() {
                match c {
                    '\u{2028}' => {
                        if !keep_spaces && r.ends_with(' ') {
                            r.pop();
                        }
                        r.push('\n');
                        space = true;
                    }
                    '\n' if keep_lines => {
                        r.push('\n');
                        space = true;
                    }
                    ' ' | '\n' | '\t' | '\r' if !keep_spaces => {
                        if !space {
                            r.push(' ');
                        }
                        space = true;
                    }
                    c => {
                        r.push(c);
                        space = false;
                    }
                }
            }
            let mut start = true;
            *t = match s.kw(TEXT_TRANSFORM) {
                "uppercase" => r.to_uppercase(),
                "lowercase" => r.to_lowercase(),
                "capitalize" => r.chars().flat_map(|c| {
                    let up = std::mem::replace(&mut start, c.is_whitespace()) && c.is_alphabetic();
                    if up { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }
                }).collect(),
                _ => r,
            };
        }
        out.retain(|p| !p.0.is_empty());
        if let Some((t, e)) = out.last_mut() {
            if !matches!(self.dom.els[*e].style.kw(WHITE_SPACE), "pre" | "pre-wrap") && t.ends_with(' ') {
                t.pop();
            }
        }
        out.retain(|p| !p.0.is_empty());
        out
    }

    fn text_leaf(&self, owner: usize, pieces: Vec<(String, usize)>) -> Leaf {
        let s = &self.dom.els[owner].style;
        let align = text_style(s).align;
        let no_wrap = matches!(s.kw(WHITE_SPACE), "nowrap" | "pre");
        let spans = pieces.into_iter().map(|(t, e)| {
            // Raised or lowered against the text around it, and that against its own.
            let mut rise = 0.0;
            let mut at = e;
            while at != owner {
                let el = &self.dom.els[at];
                let Some(p) = el.parent else { break };
                if el.tag != "#text" {
                    rise += self.dom.els[p].style.font_size() * match el.style.kw(VERTICAL_ALIGN) {
                        "super" => 0.34,
                        "sub" => -0.18,
                        _ => 0.0,
                    };
                }
                at = p;
            }
            (t, e, TextStyle { align, rise, ..text_style(&self.dom.els[e].style) })
        }).collect();
        let lines = if let Val::Num(n) = s[LINE_CLAMP] { Some(n as usize) } else { None };
        Leaf::Text { spans, no_wrap, ellipsis: no_wrap && s.is(TEXT_OVERFLOW, "ellipsis"), lines }
    }

    /// Fill box `b` with the text of `run`. False if there is none.
    fn fill(&mut self, b: usize, owner: usize, run: Vec<usize>) -> bool {
        let pieces = self.pieces(&run);
        if pieces.is_empty() && !self.dom.els[owner].is_text_input() {
            return false;
        }
        let pieces = if pieces.is_empty() { vec![(String::new(), run[0])] } else { pieces };
        self.out.nodes[b].leaf = self.text_leaf(owner, pieces);
        let mut stack = run.clone();
        while let Some(e) = stack.pop() {
            self.out.of[e] = b;
            stack.extend(&self.dom.els[e].children);
        }
        self.out.nodes[b].run = run;
        true
    }

    /// Controls center their content vertically.
    fn centered(el: &El, css: &Css) -> bool {
        css.display == Display::Block && (el.tag == "button" || el.is_text_input())
    }
    fn css_of(&mut self, e: usize) -> Css {
        let el = &self.dom.els[e];
        let mut css = self.css(&el.style);
        if matches!(el.tag, "img" | "svg") {
            css.item_is_replaced = true;
        } else if Self::centered(el, &css) {
            css.display = Display::Flex;
            css.flex_direction = taffy::FlexDirection::Column;
            css.justify_content = Some(taffy::AlignContent::CENTER);
            css.align_items = Some(taffy::AlignItems::STRETCH);
        }
        css
    }

    /// Size of an image or drawing without any CSS.
    fn natural(&mut self, e: usize) -> Vec2 {
        let el = &self.dom.els[e];
        let mut size = if el.tag == "svg" {
            let v = el.attr("viewbox").map(svg::numbers).unwrap_or_default();
            if let [_, _, w, h] = v[..] { Vec2::new(w, h) } else { Vec2::new(300.0, 150.0) }
        } else {
            el.attr("src").filter(|s| !s.is_empty()).and_then(|s| (self.image)(s)).unwrap_or(Vec2::ZERO)
        };
        let attr = |n: &str| el.attr(n).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok());
        size = match (attr("width"), attr("height")) {
            (Some(w), Some(h)) => Vec2::new(w, h),
            (Some(w), None) => Vec2::new(w, w * size.y / size.x.max(1.0)),
            (None, Some(h)) => Vec2::new(h * size.x / size.y.max(1.0), h),
            _ => size,
        };
        size
    }

    /// Box for an element. `holder` is the box that places absolute descendants.
    fn element(&mut self, e: usize, parent: usize, holder: usize) -> usize {
        let dom = self.dom;
        let el = &dom.els[e];
        let css = self.css_of(e);
        let flex = matches!(el.style.kw(DISPLAY), "flex" | "inline-flex" | "grid" | "inline-grid");
        let centered = !flex && css.display == Display::Flex;
        self.out.sticky |= el.style.is(POSITION, "sticky");
        let b = self.add(Some(e), e, css, parent);
        if matches!(el.tag, "img" | "svg") {
            self.out.nodes[b].leaf = Leaf::Image(self.natural(e));
            return b;
        }
        let holder = if contains_absolute(el) { b } else { holder };
        let kids: Vec<usize> = el.children.iter().copied().filter(|c| !gone(&dom.els[*c])).collect();
        let (out_of_flow, mut flow): (Vec<usize>, Vec<usize>) = kids.into_iter().partition(|c| absolute(&dom.els[*c]));
        if flex {
            flow.sort_by_key(|c| if dom.els[*c].tag == "#text" { 0 } else { dom.els[*c].style[ORDER].num() as i64 });
        }
        if !el.text.is_empty() {
            // Generated content holds its text itself.
            let leaf = self.text_leaf(e, self.pieces(&[e]));
            self.out.nodes[b].leaf = leaf;
            self.out.nodes[b].run = vec![e];
            return b;
        }
        let same = |a: &usize, b: &usize| if flex { dom.els[*a].tag == "#text" && dom.els[*b].tag == "#text" } else { self.inline_level(*a) == self.inline_level(*b) };
        let groups: Vec<Vec<usize>> = flow.chunk_by(same).map(<[usize]>::to_vec).collect();
        let only = groups.len() == 1 && out_of_flow.is_empty() && !centered && !flex;
        for g in groups {
            let inline = if flex { dom.els[g[0]].tag == "#text" } else { self.inline_level(g[0]) };
            if !inline {
                g.iter().for_each(|c| {
                    self.element(*c, b, holder);
                });
            } else if g.iter().all(|c| self.flows(*c)) {
                let t = if only { b } else { self.add(None, e, Css::DEFAULT, b) };
                if !self.fill(t, e, g) && t != b {
                    self.out.nodes.pop();
                    self.out.nodes[b].kids.pop();
                }
            } else {
                self.row(e, b, holder, &g);
            }
        }
        for c in out_of_flow {
            let s = &dom.els[c].style;
            // Without offsets it stays where it was written.
            let free = [TOP, RIGHT, BOTTOM, LEFT].iter().all(|p| s.is(*p, "auto"));
            let mut to = if s.is(POSITION, "fixed") { 0 } else if free { b } else { holder };
            if free && dom.els[c].tag == "dialog" && to == 0 {
                // In the middle of the screen, whatever its size.
                let css = Css {
                    display: Display::Flex,
                    position: taffy::Position::Absolute,
                    size: Size { width: percent(1f32), height: percent(1f32) },
                    inset: taffy::Rect { left: length(0f32), top: length(0f32), right: auto(), bottom: auto() },
                    align_items: Some(taffy::AlignItems::CENTER),
                    justify_content: Some(taffy::AlignContent::CENTER),
                    ..Css::DEFAULT
                };
                to = self.add(None, c, css, 0);
                let d = self.element(c, to, 0);
                self.out.nodes[d].style.position = taffy::Position::Relative;
                continue;
            }
            self.element(c, to, if to == b { holder } else { to });
        }
        b
    }

    /// A line that mixes text with boxes such as buttons and icons: a wrapping row of words.
    fn row(&mut self, owner: usize, parent: usize, holder: usize, run: &[usize]) {
        let dom = self.dom;
        let s = &dom.els[owner].style;
        let css = Css {
            display: Display::Flex,
            flex_wrap: if matches!(s.kw(WHITE_SPACE), "nowrap" | "pre") { taffy::FlexWrap::NoWrap } else { taffy::FlexWrap::Wrap },
            align_items: Some(taffy::AlignItems::CENTER),
            justify_content: match s.kw(TEXT_ALIGN) {
                "center" => Some(taffy::AlignContent::CENTER),
                "right" | "end" => Some(taffy::AlignContent::END),
                _ => None,
            },
            ..Css::DEFAULT
        };
        let row = self.add(None, owner, css, parent);
        let mut last: Option<usize> = None;
        // A space becomes room after the item before it.
        let mut space = false;
        let gap = s.font_size() * 0.28;
        let mut place = |b: &mut Self, item: usize, space: &mut bool| {
            if let (Some(l), true) = (last, *space) {
                if b.out.nodes[l].style.margin.right == length(0f32) {
                    b.out.nodes[l].style.margin.right = length(gap);
                    b.out.nodes[l].gap = gap;
                }
            }
            *space = false;
            last = Some(item);
        };
        for part in run.chunk_by(|a, b| self.flows(*a) == self.flows(*b)).map(<[usize]>::to_vec).collect::<Vec<_>>() {
            if !self.flows(part[0]) {
                for e in part {
                    let item = self.element(e, row, holder);
                    if !dom.els[e].style.is(WIDTH, "auto") {
                        self.out.nodes[item].style.flex_shrink = 0.0;
                    }
                    place(self, item, &mut space);
                }
                continue;
            }
            let raw: String = part.iter().map(|e| dom.text_of(*e)).collect();
            space |= raw.starts_with(|c: char| c.is_whitespace());
            for (text, e) in self.pieces(&part) {
                for word in text.split_inclusive([' ', '\n']) {
                    let w = word.trim_end_matches([' ', '\n']);
                    if !w.is_empty() {
                        let item = self.add(None, owner, Css { flex_shrink: 0.0, ..Css::DEFAULT }, row);
                        self.out.nodes[item].leaf = self.text_leaf(owner, vec![(w.into(), e)]);
                        self.out.nodes[item].run = vec![e];
                        place(self, item, &mut space);
                    }
                    space |= word.ends_with(' ');
                    if word.ends_with('\n') {
                        self.add(None, owner, Css { size: Size { width: percent(1f32), height: length(0f32) }, ..Css::DEFAULT }, row);
                    }
                }
            }
            space |= raw.ends_with(|c: char| c.is_whitespace());
        }
    }
}

struct Solver<'a> {
    b: &'a mut Boxes,
    text: &'a mut TextEngine,
}

fn shape(text: &mut TextEngine, spans: &[(String, usize, TextStyle)], width: Option<f32>, no_wrap: bool, ellipsis: bool, lines: Option<usize>) -> Arc<TextLayout> {
    let v: Vec<(&str, &TextStyle)> = spans.iter().map(|s| (s.0.as_str(), &s.2)).collect();
    text.layout_lines(&v, Wrap { width, no_wrap, ellipsis }, lines.map_or(0, |l| l as u16))
}

impl Solver<'_> {
    /// Size of the content. `known` sizes are those of the whole box; the room inside it is in `space`.
    fn measure(text: &mut TextEngine, node: &Node, known: Size<Option<f32>>, space: Size<AvailableSpace>) -> Size<f32> {
        let inner = |known: Option<f32>, space: AvailableSpace| known.map(|k| if let AvailableSpace::Definite(s) = space { s } else { k });
        let known = Size { width: inner(known.width, space.width), height: inner(known.height, space.height) };
        match &node.leaf {
            Leaf::Text { spans, no_wrap, lines, .. } => {
                let one = node.one.get_or_init(|| shape(text, spans, None, true, false, None));
                let natural = one.size.x.ceil();
                let width = known.width.unwrap_or(match space.width {
                    AvailableSpace::Definite(w) => w.min(natural),
                    AvailableSpace::MinContent if !no_wrap => one.min_width.ceil(),
                    _ => natural,
                });
                let height = if *no_wrap || width >= natural && one.lines.len() <= lines.unwrap_or(usize::MAX) { one.size.y } else { shape(text, spans, Some(width), false, false, *lines).size.y };
                Size { width, height: known.height.unwrap_or(height) }
            }
            Leaf::Image(s) => match (known.width, known.height) {
                (Some(width), Some(height)) => Size { width, height },
                (Some(width), None) => Size { width, height: if s.x > 0.0 { width * s.y / s.x } else { 0.0 } },
                (None, Some(height)) => Size { width: if s.y > 0.0 { height * s.x / s.y } else { 0.0 }, height },
                _ => Size { width: s.x, height: s.y },
            },
            Leaf::None => Size { width: 0.0, height: 0.0 },
        }
    }
}

type Iter<'a> = std::iter::Map<std::slice::Iter<'a, usize>, fn(&usize) -> NodeId>;

impl taffy::TraversePartialTree for Solver<'_> {
    type ChildIter<'b> = Iter<'b> where Self: 'b;
    fn child_ids(&self, n: NodeId) -> Iter<'_> {
        self.b.nodes[usize::from(n)].kids.iter().map(|k| NodeId::from(*k))
    }
    fn child_count(&self, n: NodeId) -> usize {
        self.b.nodes[usize::from(n)].kids.len()
    }
    fn get_child_id(&self, n: NodeId, i: usize) -> NodeId {
        self.b.nodes[usize::from(n)].kids[i].into()
    }
}

impl taffy::LayoutPartialTree for Solver<'_> {
    type CoreContainerStyle<'b> = &'b Css where Self: 'b;
    type CustomIdent = Arc<str>;
    fn get_core_container_style(&self, n: NodeId) -> &Css {
        &self.b.nodes[usize::from(n)].style
    }
    fn resolve_calc_value(&self, p: *const (), basis: f32) -> f32 {
        self.b.calc.get((p.addr() / 8).wrapping_sub(1)).map_or(0.0, |l| l.len(basis))
    }
    fn set_unrounded_layout(&mut self, n: NodeId, l: &taffy::Layout) {
        self.b.nodes[usize::from(n)].out = *l;
    }
    fn compute_child_layout(&mut self, n: NodeId, i: LayoutInput) -> LayoutOutput {
        compute_cached_layout(self, n, i, |t, n, i| {
            t.b.nodes[usize::from(n)].fresh = true;
            let node = &t.b.nodes[usize::from(n)];
            if node.leaf != Leaf::None || node.kids.is_empty() {
                let calc = &t.b.calc;
                return compute_leaf_layout(i, &node.style, |p, b| calc.get((p.addr() / 8).wrapping_sub(1)).map_or(0.0, |l| l.len(b)), |k, s| Self::measure(t.text, node, k, s));
            }
            match node.style.display {
                Display::Flex => compute_flexbox_layout(t, n, i),
                Display::Grid => compute_grid_layout(t, n, i),
                _ => compute_block_layout(t, n, i, None),
            }
        })
    }
}

impl taffy::LayoutFlexboxContainer for Solver<'_> {
    type FlexboxContainerStyle<'b> = &'b Css where Self: 'b;
    type FlexboxItemStyle<'b> = &'b Css where Self: 'b;
    fn get_flexbox_container_style(&self, n: NodeId) -> &Css {
        &self.b.nodes[usize::from(n)].style
    }
    fn get_flexbox_child_style(&self, n: NodeId) -> &Css {
        &self.b.nodes[usize::from(n)].style
    }
}
impl taffy::LayoutGridContainer for Solver<'_> {
    type GridContainerStyle<'b> = &'b Css where Self: 'b;
    type GridItemStyle<'b> = &'b Css where Self: 'b;
    fn get_grid_container_style(&self, n: NodeId) -> &Css {
        &self.b.nodes[usize::from(n)].style
    }
    fn get_grid_child_style(&self, n: NodeId) -> &Css {
        &self.b.nodes[usize::from(n)].style
    }
}
impl taffy::LayoutBlockContainer for Solver<'_> {
    type BlockContainerStyle<'b> = &'b Css where Self: 'b;
    type BlockItemStyle<'b> = &'b Css where Self: 'b;
    fn get_block_container_style(&self, n: NodeId) -> &Css {
        &self.b.nodes[usize::from(n)].style
    }
    fn get_block_child_style(&self, n: NodeId) -> &Css {
        &self.b.nodes[usize::from(n)].style
    }
}
impl CacheTree for Solver<'_> {
    fn cache_get(&self, n: NodeId, i: &LayoutInput) -> Option<LayoutOutput> {
        self.b.nodes[usize::from(n)].cache.get(i)
    }
    fn cache_store(&mut self, n: NodeId, i: &LayoutInput, o: LayoutOutput) {
        self.b.nodes[usize::from(n)].cache.store(i, o);
    }
    fn cache_clear(&mut self, n: NodeId) {
        self.b.nodes[usize::from(n)].cache.clear();
    }
}

fn solve(b: &mut Boxes, text: &mut TextEngine, size: Vec2) {
    let space = Size { width: AvailableSpace::Definite(size.x), height: AvailableSpace::Definite(size.y) };
    compute_root_layout(&mut Solver { b, text }, NodeId::from(0usize), space);
}

/// Take over sizes and texts of boxes that are the same as before, with everything inside.
fn inherit(new: &mut Boxes, old: &mut Boxes) {
    let keys: HashMap<Rc<str>, usize> = old.nodes.iter().enumerate().filter_map(|(i, n)| Some((n.key.clone()?, i))).collect();
    let n = new.nodes.len();
    let mut twin = vec![NOWHERE; n];
    for i in 0..n {
        let node = &new.nodes[i];
        twin[i] = match &node.key {
            Some(k) => keys.get(k).copied().unwrap_or(NOWHERE),
            None => {
                let at = new.nodes[node.parent].kids.iter().position(|k| *k == i);
                let p = twin[node.parent];
                at.filter(|_| p != NOWHERE).and_then(|at| old.nodes[p].kids.get(at).copied()).filter(|o| old.nodes[*o].el.is_none()).unwrap_or(NOWHERE)
            }
        };
    }
    // Boxes come after the boxes that hold them, so going backwards sees children first.
    let mut same = vec![false; n];
    for i in (0..n).rev().filter(|i| twin[*i] != NOWHERE) {
        let o = twin[i];
        if !new.nodes[i].leaf.alike(&old.nodes[o].leaf) {
            continue;
        }
        let (a, b) = (&mut new.nodes[i], &mut old.nodes[o]);
        a.one = std::mem::take(&mut b.one);
        if let (Some(mut t), Leaf::Text { spans, .. }) = (b.shaped.take(), &a.leaf) {
            t.spans = spans.iter().map(|s| s.1).collect();
            a.shaped = Some(t);
        }
        let (a, b) = (&new.nodes[i], &old.nodes[o]);
        same[i] = a.style == b.style && a.kids.len() == b.kids.len() && a.kids.iter().zip(&b.kids).all(|(k, l)| same[*k] && twin[*k] == *l);
        if same[i] {
            let (a, b) = (&mut new.nodes[i], &mut old.nodes[o]);
            (a.cache, a.out) = (std::mem::take(&mut b.cache), b.out);
        }
    }
}

/// Lay out the document and write places into the elements. `image` gives the natural size of an
/// image file.
pub fn layout(dom: &mut Dom, old: &mut Boxes, text: &mut TextEngine, size: Vec2, image: &mut dyn FnMut(&str) -> Option<Vec2>) {
    let mut out = Boxes { of: vec![NOWHERE; dom.els.len()], ..Default::default() };
    // Handles in cached styles stay valid. Animated formulas would fill the table without end.
    if old.calc.len() < 256 {
        out.calc = std::mem::take(&mut old.calc);
    } else {
        old.nodes.clear();
    }
    let mut b = Builder { dom, image, out };
    b.element(0, 0, 0);
    let mut new = b.out;
    if !old.nodes.is_empty() {
        inherit(&mut new, old);
    }
    *old = new;
    solve(old, text, size);
    for e in &mut dom.els {
        (e.shown, e.boxed) = (false, false);
        e.texts.clear();
        e.clip = None;
        e.rect = Rect::default();
    }
    let mut p = Placer { dom, text, sticky: old.sticky, owners: vec![] };
    p.place(old, 0, Vec2::ZERO, None);
    p.inline_boxes();
}

/// Change the boxes of `dom.boxes` and the texts of `dom.texts`, and lay out what depends on
/// them. False if that is not enough and [`layout`] is needed.
pub fn update(dom: &mut Dom, b: &mut Boxes, text: &mut TextEngine, size: Vec2) -> bool {
    let (boxes, texts) = (std::mem::take(&mut dom.boxes), std::mem::take(&mut dom.texts));
    if b.calc.len() > 256 {
        return false;
    }
    let mut none = |_: &str| None;
    let mut c = Builder { dom, image: &mut none, out: std::mem::take(b) };
    let mut good = true;
    let mut dirty = vec![];
    for e in boxes {
        let i = c.out.of[e];
        if i == NOWHERE {
            // Not displayed, so nothing depends on it yet.
            continue;
        }
        if c.out.nodes[i].el != Some(e) {
            good = false;
            break;
        }
        let mut css = c.css_of(e);
        let n = &c.out.nodes[i];
        if n.gap > 0.0 && css.margin.right == length(0f32) {
            css.margin.right = length(n.gap);
        }
        // Boxes whose place in the tree changed its style.
        if n.parent != 0 && (n.style.flex_shrink != css.flex_shrink || n.style.position != css.position) {
            good = false;
            break;
        }
        c.out.nodes[i].fresh = true;
        if restyle(&mut c.out.nodes[i], css) {
            dirty.push(i);
        } else {
            let mut up = i;
            while up != 0 {
                up = c.out.nodes[up].parent;
                c.out.nodes[up].fresh = true;
            }
        }
    }
    for t in texts.into_iter().filter(|_| good).collect::<Vec<_>>() {
        let i = c.out.of[t];
        let gone = c.dom.up(t, gone).is_some();
        if gone {
            continue;
        }
        if i == NOWHERE || c.out.nodes[i].run.is_empty() {
            good = false;
            break;
        }
        let (owner, run) = (c.out.nodes[i].owner, c.out.nodes[i].run.clone());
        if !c.fill(i, owner, run) {
            good = false;
            break;
        }
        let n = &mut c.out.nodes[i];
        (n.one, n.shaped) = (OnceCell::new(), None);
        dirty.push(i);
    }
    *b = c.out;
    for mut i in dirty {
        loop {
            let n = &mut b.nodes[i];
            n.cache.clear();
            n.fresh = true;
            if i == 0 {
                break;
            }
            i = n.parent;
        }
    }
    if !good {
        return false;
    }
    solve(b, text, size);
    let mut p = Placer { dom, text, sticky: b.sticky, owners: vec![] };
    p.place(b, 0, Vec2::ZERO, None);
    p.inline_boxes();
    true
}

fn restyle(n: &mut Node, css: Css) -> bool {
    let differs = n.style != css;
    n.style = css;
    differs
}

/// How far the content of a box reaches from its top left corner.
fn extent(b: &Boxes, i: usize) -> Vec2 {
    let n = &b.nodes[i];
    let mut far = match n.leaf {
        Leaf::None => Vec2::ZERO,
        _ => Vec2::new(n.out.content_size.width - n.out.padding.right, n.out.content_size.height - n.out.padding.bottom),
    };
    for k in &n.kids {
        let c = &b.nodes[*k];
        let mut size = Vec2::new(c.out.size.width + c.out.margin.right.max(0.0), c.out.size.height + c.out.margin.bottom.max(0.0));
        if c.style.overflow.x == taffy::Overflow::Visible {
            size = size.max(extent(b, *k));
        }
        far = far.max(Vec2::new(c.out.location.x, c.out.location.y) + size);
    }
    far
}

struct Placer<'a> {
    dom: &'a mut Dom,
    text: &'a mut TextEngine,
    sticky: bool,
    /// Elements whose texts were placed.
    owners: Vec<usize>,
}

impl Placer<'_> {
    /// Position of box `i` and everything in it. `origin` is where its parent's content starts.
    fn place(&mut self, b: &mut Boxes, i: usize, origin: Vec2, clip: Option<usize>) {
        let base = origin + Vec2::new(b.nodes[i].out.location.x, b.nodes[i].out.location.y);
        let (w, h) = (b.nodes[i].out.size.width, b.nodes[i].out.size.height);
        let now = (base, Vec2::new(w, h), clip);
        if let (Some(e), false, Some(old)) = (b.nodes[i].el, b.nodes[i].fresh, b.nodes[i].placed) {
            let depends = matches!(self.dom.els[e].tag, "::thumb" | "::options") || self.sticky;
            if old == now && !depends {
                return;
            }
        }
        b.nodes[i].fresh = false;
        b.nodes[i].placed = Some(now);
        let mut at = base;
        let dom = &mut *self.dom;
        let (mut inner_origin, mut inner_clip) = (at, clip);
        if let Some(e) = b.nodes[i].el {
            if let Some(p) = dom.els[e].parent {
                let r = dom.els[p].rect;
                if dom.els[e].tag == "::thumb" {
                    // The thumb travels the track without leaving it, and sits on its middle.
                    at = Vec2::new(r.x + dom.els[e].fraction * (r.w - w), r.y + (r.h - h) / 2.0);
                } else if dom.els[e].tag == "::options" && at.y + h > b.nodes[0].out.size.height && r.y - h >= 0.0 {
                    at.y = r.y - h;
                } else if dom.els[e].style.is(POSITION, "sticky") {
                    at = stick(dom, e, at, Vec2::new(w, h), clip, b.nodes[0].out.size);
                }
            }
            let n = &b.nodes[i];
            let far = extent(b, i);
            let el = &mut dom.els[e];
            inner_origin = at;
            el.shown = true;
            el.boxed = true;
            el.rect = Rect { x: at.x, y: at.y, w, h };
            // The drop-down of a select may leave a scrolling list.
            el.clip = if el.tag == "::options" { None } else { clip };
            inner_clip = el.clip;
            el.texts.clear();
            let clips = |p: usize| !el.style.is(p, "visible");
            if clips(OVERFLOW_X) || clips(OVERFLOW_Y) {
                inner_clip = Some(e);
                let (bd, p) = (&n.out.border, &n.out.padding);
                let max = far + Vec2::new(p.right + bd.right - w, p.bottom + bd.bottom - h);
                let can = |p: usize| matches!(el.style.kw(p), "auto" | "scroll") as u8 as f32;
                // Half a pixel of rounding is not worth a scrollbar.
                el.scroll_max = (max - 0.5).max(Vec2::ZERO).ceil() * Vec2::new(can(OVERFLOW_X), can(OVERFLOW_Y));
                el.scroll = el.scroll.clamp(Vec2::ZERO, el.scroll_max);
                inner_origin -= el.scroll;
            } else {
                el.scroll_max = Vec2::ZERO;
            }
        }
        if let Leaf::Text { spans, no_wrap, ellipsis, lines } = &b.nodes[i].leaf {
            let n = &b.nodes[i];
            let (p, bd) = (&n.out.padding, &n.out.border);
            let width = (w - p.left - p.right - bd.left - bd.right).max(0.0);
            let mut t = n.shaped.clone().filter(|s| s.width == width).unwrap_or_else(|| {
                let one = n.one.get_or_init(|| shape(self.text, spans, None, true, false, None)).clone();
                // Aligned text needs its width; the rest shares the unwrapped layout.
                let fits = one.size.x <= width + 0.01;
                let left = spans.first().is_none_or(|s| s.2.align == Align::Left);
                let short = one.lines.len() <= lines.unwrap_or(usize::MAX);
                let layout = if fits && left && short { one } else { shape(self.text, spans, Some(if fits { width } else { width.max(1.0) }), *no_wrap || fits, *ellipsis && !fits, if *no_wrap { None } else { *lines }) };
                TextBox { layout, at, spans: spans.iter().map(|s| s.1).collect(), width, text: spans.iter().map(|s| s.0.as_str()).collect::<String>().into() }
            });
            t.at = inner_origin + Vec2::new(p.left + bd.left, p.top + bd.top);
            // Inline elements get their places from the glyphs; those without any have none.
            let mut stack = n.run.clone();
            while let Some(e) = stack.pop() {
                let el = &mut self.dom.els[e];
                if !el.boxed && e != n.owner {
                    (el.shown, el.clip, el.rect) = (false, None, Rect::default());
                    stack.extend(&el.children);
                }
            }
            let owner = &mut self.dom.els[n.owner];
            owner.texts.push(t.clone());
            if self.owners.last() != Some(&n.owner) {
                self.owners.push(n.owner);
            }
            b.nodes[i].shaped = Some(t);
        }
        for k in 0..b.nodes[i].kids.len() {
            self.place(b, b.nodes[i].kids[k], inner_origin, inner_clip);
        }
    }
}

/// Place of a sticky element: where it was written, but held inside the visible part of what
/// scrolls, as far as its parent reaches.
fn stick(dom: &Dom, e: usize, at: Vec2, size: Vec2, clip: Option<usize>, screen: Size<f32>) -> Vec2 {
    let el = &dom.els[e];
    let view = clip.map_or(Rect { x: 0.0, y: 0.0, w: screen.width, h: screen.height }, |c| crate::paint::clip_box(dom, c).1);
    // The scrolling element itself is no limit: its content is longer than it is.
    let limit = el.parent.filter(|p| Some(*p) != clip).map(|p| crate::paint::clip_box(dom, p).1);
    let side = |v: &Val, room: f32| (!v.is("auto")).then(|| v.len(room));
    let axis = |at: f32, size: f32, lo: Option<f32>, hi: Option<f32>, from: f32, room: f32, limit: Option<(f32, f32)>| {
        let mut p = at;
        if let Some(d) = hi {
            p = p.min(from + room - d - size).max(limit.map_or(f32::MIN, |l| l.0).min(at));
        }
        if let Some(d) = lo {
            p = p.max(from + d).min(limit.map_or(f32::MAX, |l| l.1 - size).max(at));
        }
        p
    };
    let s = &el.style;
    Vec2::new(
        axis(at.x, size.x, side(&s[LEFT], view.w), side(&s[RIGHT], view.w), view.x, view.w, limit.map(|l| (l.x, l.x + l.w))),
        axis(at.y, size.y, side(&s[TOP], view.h), side(&s[BOTTOM], view.h), view.y, view.h, limit.map(|l| (l.y, l.y + l.h))),
    )
}

/// CSS `transform` functions as a matrix. True if it leaves the plane.
fn matrix(ops: &Val, r: Rect) -> (Mat4, bool) {
    let (mut m, mut deep) = (Mat4::IDENTITY, false);
    let trig = |v: &Val| libm::sincosf(v.num() * (std::f32::consts::PI / 180.0));
    let flat = |a: Affine2| Mat4::from_cols(a.matrix2.x_axis.extend(0.0).extend(0.0), a.matrix2.y_axis.extend(0.0).extend(0.0), unit_z(), a.translation.extend(0.0).extend(1.0));
    for op in ops.items() {
        let Val::Func(f, a) = op else { continue };
        deep |= matches!(*f, "rotatex" | "rotatey" | "translatez" | "perspective");
        m *= match *f {
            "translate" => flat(Affine2::from_translation(Vec2::new(a[0].len(r.w), a[1].len(r.h)))),
            "scale" => flat(Affine2::from_scale(Vec2::new(a[0].num(), a[1].num()))),
            "skew" => {
                let t = |v: &Val| libm::tanf(v.num() * (std::f32::consts::PI / 180.0));
                flat(Affine2::from_mat2(Mat2::from_cols(Vec2::new(1.0, t(&a[1])), Vec2::new(t(&a[0]), 1.0))))
            }
            "matrix" => flat(Affine2::from_cols(Vec2::new(a[0].num(), a[1].num()), Vec2::new(a[2].num(), a[3].num()), Vec2::new(a[4].num(), a[5].num()))),
            "rotatex" => {
                let (s, c) = trig(&a[0]);
                Mat4::from_cols(Vec3::X.extend(0.0), Vec3::new(0.0, c, s).extend(0.0), Vec3::new(0.0, -s, c).extend(0.0), Vec3::ZERO.extend(1.0))
            }
            "rotatey" => {
                let (s, c) = trig(&a[0]);
                Mat4::from_cols(Vec3::new(c, 0.0, -s).extend(0.0), Vec3::Y.extend(0.0), Vec3::new(s, 0.0, c).extend(0.0), Vec3::ZERO.extend(1.0))
            }
            "translatez" => Mat4::from_translation(Vec3::new(0.0, 0.0, a[0].len(0.0))),
            "perspective" => eye(a[0].len(0.0)),
            _ => {
                let (s, c) = trig(&a[0]);
                flat(Affine2::from_mat2(Mat2::from_cols(Vec2::new(c, s), Vec2::new(-s, c))))
            }
        };
    }
    (m, deep)
}
fn unit_z() -> mote_core::glam::Vec4 {
    Vec3::Z.extend(0.0)
}
/// What an eye at this distance sees.
fn eye(d: f32) -> Mat4 {
    let mut m = Mat4::IDENTITY;
    m.z_axis.w = -1.0 / d.max(1.0);
    m
}

fn origin(v: &Val, r: Rect) -> Vec2 {
    match v {
        Val::Func(_, a) => Vec2::new(r.x + a[0].len(r.w), r.y + a[1].len(r.h)),
        _ => r.center(),
    }
}

/// Places on the screen, from the boxes that are there.
pub fn transforms(dom: &mut Dom) {
    for e in dom.order() {
        let (xf, proj, mask, top) = dom.els[e].parent.map_or((Affine2::IDENTITY, None, None, None), |p| {
            let p = &dom.els[p];
            (p.xf, p.proj.clone(), p.mask, p.top)
        });
        let dragged = dom.drag == Some(e);
        let mut offset = dom.els[e].offset + if dragged { dom.drag_offset } else { Vec2::ZERO };
        if dom.els[e].tag == "::tooltip" {
            offset += beside(dom, e);
        }
        if dom.els[e].tag == "svg" && dom.els[e].shown {
            shapes(dom, e);
        }
        let el = &dom.els[e];
        let raised = dragged || matches!(el.tag, "dialog" | "::tooltip" | "::options") && el.shown;
        let (mut xf, mut proj) = (xf * Affine2::from_translation(offset), proj);
        if html::is_shape(el.tag) {
            if let Some(t) = el.attr("transform").and_then(|t| svg::transform(t).ok()) {
                let view = dom.up(e, |x| x.tag == "svg").map_or(Affine2::IDENTITY, |s| view(dom, s));
                xf = xf * view * t * view.inverse();
            }
        }
        if let (true, Val::List(_)) = (el.shown, &el.style[TRANSFORM]) {
            let r = el.rect;
            let (m, deep) = matrix(&el.style[TRANSFORM], r);
            let o = origin(&el.style[TRANSFORM_ORIGIN], r);
            if deep {
                let mut all = Mat4::from_translation(o.extend(0.0)) * m * Mat4::from_translation(-o.extend(0.0));
                if let Some(p) = el.parent.map(|p| &dom.els[p]).filter(|p| p.style[PERSPECTIVE].is_len()) {
                    let c = origin(&p.style[PERSPECTIVE_ORIGIN], p.rect).extend(0.0);
                    all = Mat4::from_translation(c) * eye(p.style[PERSPECTIVE].len(0.0)) * Mat4::from_translation(-c) * all;
                }
                // The picture stays flat, so only x, y and the distance of its plane matter.
                let row = |c: mote_core::glam::Vec4| Vec3::new(c.x, c.y, c.w);
                let flat = Mat3::from_cols(row(all.x_axis), row(all.y_axis), row(all.w_axis));
                let up = Mat3::from_cols(xf.matrix2.x_axis.extend(0.0), xf.matrix2.y_axis.extend(0.0), xf.translation.extend(1.0));
                let up = proj.as_ref().map_or(up, |p| **p * up);
                (xf, proj) = (Affine2::IDENTITY, Some(Rc::new(up * flat)));
            } else {
                let m = Affine2::from_cols(m.x_axis.truncate().truncate(), m.y_axis.truncate().truncate(), m.w_axis.truncate().truncate());
                xf = xf * Affine2::from_translation(o) * m * Affine2::from_translation(-o);
            }
        }
        let cut = !el.style.is(CLIP_PATH, "none") && el.tag != "#text";
        let el = &mut dom.els[e];
        (el.xf, el.proj) = (xf, proj);
        el.mask = if cut { Some(e) } else { mask };
        el.top = if raised { Some(e) } else { top };
    }
}

/// How far a tooltip has to move to be next to its element, inside the screen.
fn beside(dom: &Dom, tip: usize) -> Vec2 {
    let Some(a) = dom.tip.map(|t| &dom.els[t]) else { return Vec2::ZERO };
    let (r, t, screen) = (a.rect, dom.els[tip].rect, dom.els[0].rect);
    let corners = [Vec2::new(r.x, r.y), Vec2::new(r.x + r.w, r.y), Vec2::new(r.x, r.y + r.h), Vec2::new(r.x + r.w, r.y + r.h)].map(|p| a.to_screen(p));
    let (lo, hi) = corners.iter().fold((corners[0], corners[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let gap = 8.0;
    let mut at = Vec2::new((lo.x + hi.x - t.w) / 2.0, hi.y + gap);
    if at.y + t.h > screen.h - gap && lo.y - gap - t.h >= 0.0 {
        at.y = lo.y - gap - t.h;
    }
    at.x = at.x.min(screen.w - t.w - gap).max(gap);
    (at - Vec2::new(t.x, t.y)).round()
}

/// From the units of a drawing to places in the document.
pub fn view(dom: &Dom, svg: usize) -> Affine2 {
    let el = &dom.els[svg];
    let basis = el.parent.map_or(0.0, |p| dom.els[p].rect.w);
    let [t, r, b, l] = el.style.borders();
    let pad = |p: usize| el.style[p].len(basis);
    let room = el.rect.shrink(t + pad(PADDING_TOP), r + pad(PADDING_RIGHT), b + pad(PADDING_BOTTOM), l + pad(PADDING_LEFT));
    let at = Vec2::new(room.x, room.y);
    match el.attr("viewbox").map(svg::numbers).as_deref() {
        Some([x, y, w, h]) if *w > 0.0 && *h > 0.0 => {
            let (size, units) = (Vec2::new(room.w, room.h), Vec2::new(*w, *h));
            let mut k = size / units;
            if el.attr("preserveaspectratio") != Some("none") {
                k = Vec2::splat(k.min_element());
            }
            Affine2::from_translation(at + (size - units * k) / 2.0) * Affine2::from_scale(k) * Affine2::from_translation(-Vec2::new(*x, *y))
        }
        _ => Affine2::from_translation(at),
    }
}

/// Lines and rectangles of the shapes in a drawing.
fn shapes(dom: &mut Dom, svg: usize) {
    let to = view(dom, svg);
    let tolerance = 0.12 / to.matrix2.x_axis.length().max(1e-3);
    let clip = if dom.els[svg].style.is(OVERFLOW_X, "visible") { dom.els[svg].clip } else { Some(svg) };
    fn walk(dom: &mut Dom, e: usize, to: Affine2, tolerance: f32, clip: Option<usize>) -> Option<Rect> {
        let mut all: Option<Rect> = None;
        for c in dom.els[e].children.clone() {
            if !html::is_shape(dom.els[c].tag) {
                continue;
            }
            let seen = !gone(&dom.els[c]);
            let mut r = if seen { walk(dom, c, to, tolerance, clip) } else { None };
            let el = &mut dom.els[c];
            (el.shown, el.clip) = (seen, clip);
            if !seen {
                continue;
            }
            if el.tag != "g" {
                if el.rings.as_ref().is_none_or(|r| r.1 != tolerance) {
                    el.rings = Some(Rc::new((outline(el, tolerance), tolerance)));
                }
                let b = svg::bounds(&el.rings.as_ref().expect("just made").0);
                r = b.map(|(lo, hi)| {
                    let (a, b) = (to.transform_point2(lo), to.transform_point2(hi));
                    Rect { x: a.x, y: a.y, w: b.x - a.x, h: b.y - a.y }
                });
            }
            el.rect = r.unwrap_or_default();
            all = match (all, r) {
                (Some(a), Some(b)) => {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Some(Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y })
                }
                (a, b) => a.or(b),
            };
        }
        all
    }
    walk(dom, svg, to, tolerance, clip);
}

/// Lines of one shape. Broken path data was reported with the markup and shows nothing.
pub fn outline(el: &El, tolerance: f32) -> Vec<svg::Ring> {
    let n = |a: &str| el.attr(a).and_then(|v| svg::numbers(v).first().copied()).unwrap_or(0.0);
    match el.tag {
        "path" => svg::path(el.attr("d").unwrap_or(""), tolerance).unwrap_or_default(),
        "circle" | "ellipse" => {
            let r = if el.tag == "circle" { Vec2::splat(n("r")) } else { Vec2::new(n("rx"), n("ry")) };
            if r.min_element() > 0.0 { vec![svg::ellipse(Vec2::new(n("cx"), n("cy")), r, tolerance)] } else { vec![] }
        }
        "rect" => {
            let (rx, ry) = (el.attr("rx").map(|_| n("rx")), el.attr("ry").map(|_| n("ry")));
            let r = rx.or(ry).unwrap_or(0.0);
            if n("width") > 0.0 && n("height") > 0.0 { vec![svg::rect(n("x"), n("y"), n("width"), n("height"), [r; 4], tolerance)] } else { vec![] }
        }
        "line" => vec![svg::Ring { points: vec![Vec2::new(n("x1"), n("y1")), Vec2::new(n("x2"), n("y2"))], closed: false }],
        _ => {
            let points: Vec<Vec2> = el.attr("points").map(svg::numbers).unwrap_or_default().chunks_exact(2).map(|p| Vec2::new(p[0], p[1])).collect();
            if points.is_empty() { vec![] } else { vec![svg::Ring { points, closed: el.tag == "polygon" }] }
        }
    }
}

impl Placer<'_> {
    /// Rectangles of inline elements, from their glyphs.
    fn inline_boxes(&mut self) {
        let dom = &mut *self.dom;
        self.owners.sort();
        self.owners.dedup();
        for owner in std::mem::take(&mut self.owners) {
            let texts = std::mem::take(&mut dom.els[owner].texts);
            let around = |dom: &Dom, span: usize| {
                let mut v = vec![];
                let mut e = span;
                while e != owner && !dom.els[e].boxed {
                    v.push(e);
                    match dom.els[e].parent {
                        Some(p) => e = p,
                        None => break,
                    }
                }
                v
            };
            for e in texts.iter().flat_map(|t| t.spans.iter()).flat_map(|s| around(dom, *s)).collect::<Vec<_>>() {
                dom.els[e].shown = false;
            }
            for t in texts {
                let clip = if dom.els[owner].style.is(OVERFLOW_X, "visible") && dom.els[owner].style.is(OVERFLOW_Y, "visible") { dom.els[owner].clip } else { Some(owner) };
                for (i, span) in t.spans.iter().enumerate() {
                    for l in &t.layout.lines {
                        let Some((a, b)) = t.layout.span_extent(l, i as u16) else { continue };
                        let r = Rect { x: t.at.x + a, y: t.at.y + l.top, w: b - a, h: l.height };
                        for e in around(dom, *span) {
                            let el = &mut dom.els[e];
                            el.rect = if el.shown {
                                let (x, y) = (el.rect.x.min(r.x), el.rect.y.min(r.y));
                                Rect { x, y, w: (el.rect.x + el.rect.w).max(r.x + r.w) - x, h: (el.rect.y + el.rect.h).max(r.y + r.h) - y }
                            } else {
                                r
                            };
                            el.shown = true;
                            el.clip = clip;
                        }
                    }
                }
                dom.els[owner].texts.push(t);
            }
        }
    }
}
