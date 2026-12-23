//! Paint order, hit testing order, and drawing commands.

use crate::dom::{grouped, Dom, El, Rect, Style};
use crate::layout::{view, TextBox};
use crate::props::*;
use crate::value::Val;
use crate::{html, svg};
use mote_core::draw::{Blend, DrawCmd, Gradient, GradientKind, Group, Quad, Shape, Tex};
use mote_core::glam::{Affine2, Mat3, Vec2, Vec3, Vec4};
use mote_text::TextEngine;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Elements from back to front.
pub fn order(dom: &Dom) -> Vec<usize> {
    let mut out = vec![];
    let mut top = vec![];
    context(dom, 0, &mut out, &mut top);
    // Dialogs, drop-downs, what is dragged and tooltips are above everything, in this order.
    let rank = |e: usize| match dom.els[e].tag {
        _ if dom.drag == Some(e) => 2,
        "dialog" => 0,
        "::tooltip" => 3,
        _ => 1,
    };
    while let Some(i) = (0..top.len()).min_by_key(|i| (rank(top[*i]), top[*i])) {
        let e = top.remove(i);
        context(dom, e, &mut out, &mut top);
    }
    out
}

/// An element whose descendants are painted together, not mixed with elements outside.
/// Positioned elements always are, which differs from browsers only for `z-index: auto`.
fn context(dom: &Dom, e: usize, out: &mut Vec<usize>, top: &mut Vec<usize>) {
    fn walk(dom: &Dom, e: usize, flow: &mut Vec<usize>, lifted: &mut Vec<(i64, usize)>, top: &mut Vec<usize>) {
        for &c in &dom.els[e].children {
            let el = &dom.els[c];
            // Text is drawn with the element it is in.
            if !el.shown || el.tag == "#text" || el.tag == "::backdrop" {
                continue;
            }
            let s = &el.style;
            let z = &s[Z_INDEX];
            if matches!(el.tag, "::options" | "dialog" | "::tooltip") || dom.drag == Some(c) {
                top.push(c);
            } else if El::lifted(s) {
                lifted.push((z.num() as i64, c));
            } else {
                flow.push(c);
                walk(dom, c, flow, lifted, top);
            }
        }
    }
    let (mut flow, mut lifted) = (vec![], vec![]);
    walk(dom, e, &mut flow, &mut lifted, top);
    lifted.sort_by_key(|l| l.0);
    out.extend(dom.els[e].children.iter().filter(|c| dom.els[**c].tag == "::backdrop" && dom.els[**c].shown));
    out.push(e);
    let behind = lifted.partition_point(|l| l.0 < 0);
    lifted[..behind].iter().for_each(|l| context(dom, l.1, out, top));
    out.extend(flow);
    lifted[behind..].iter().for_each(|l| context(dom, l.1, out, top));
}

pub fn radii(s: &Style, r: Rect) -> Vec4 {
    let side = r.w.min(r.h);
    Vec4::new(s[RADIUS_TL].len(side), s[RADIUS_TR].len(side), s[RADIUS_BR].len(side), s[RADIUS_BL].len(side))
}

/// Box that an element cuts its content to.
pub fn clip_box(dom: &Dom, e: usize) -> (Affine2, Rect, Vec4) {
    let el = &dom.els[e];
    let [t, r, b, l] = el.style.borders();
    let inner = el.rect.shrink(t, r, b, l);
    let rad = radii(&el.style, el.rect);
    (el.xf, inner, (rad - Vec4::new(t.max(l), t.max(r), b.max(r), b.max(l))).max(Vec4::ZERO))
}

/// What `clip-path` leaves of an element: a box with round corners, or any shape.
enum Cut {
    Round(Rect, Vec4),
    Shape(Shape),
}

impl Cut {
    fn has(&self, p: Vec2) -> bool {
        match self {
            Cut::Round(r, radius) => inside(*r, *radius, p),
            Cut::Shape(s) => s.has(p),
        }
    }
}

fn clip_path(el: &El) -> Option<Cut> {
    let r = el.rect;
    let Val::Func(f, a) = &el.style[CLIP_PATH] else { return None };
    let at = |v: &Val| if let Val::Func(_, p) = v { Vec2::new(r.x + p[0].len(r.w), r.y + p[1].len(r.h)) } else { r.center() };
    let side = |v: &Val, c: f32, from: f32, size: f32, basis: f32| match v {
        Val::Kw("farthest-side") => (c - from).abs().max((from + size - c).abs()),
        Val::Kw(_) => (c - from).abs().min((from + size - c).abs()),
        v => v.len(basis),
    }.max(0.0);
    let ring = |points: Vec<Vec2>, even_odd: bool| Cut::Shape(svg::filled(&[svg::Ring { points, closed: true }], even_odd));
    Some(match *f {
        "circle" => {
            let c = at(&a[1]);
            let (x, y) = (side(&a[0], c.x, r.x, r.w, 0.0), side(&a[0], c.y, r.y, r.h, 0.0));
            let d = match &a[0] {
                Val::Kw("farthest-side") => x.max(y),
                Val::Kw(_) => x.min(y),
                v => v.len(((r.w * r.w + r.h * r.h) / 2.0).sqrt()).max(0.0),
            };
            Cut::Round(Rect { x: c.x - d, y: c.y - d, w: 2.0 * d, h: 2.0 * d }, Vec4::splat(d))
        }
        "ellipse" => {
            let c = at(&a[2]);
            let d = Vec2::new(side(&a[0], c.x, r.x, r.w, r.w), side(&a[1], c.y, r.y, r.h, r.h));
            Cut::Shape(svg::filled(&[svg::ellipse(c, d, 0.1)], false))
        }
        "inset" => {
            let inner = r.shrink(a[0].len(r.h), a[1].len(r.w), a[2].len(r.h), a[3].len(r.w));
            let side = inner.w.min(inner.h);
            Cut::Round(inner, Vec4::new(a[4].len(side), a[5].len(side), a[6].len(side), a[7].len(side)))
        }
        "polygon" => ring(a[1..].iter().map(at).collect(), a[0].is("evenodd")),
        _ => {
            let rings = svg::path(a[0].str(), 0.2).unwrap_or_default();
            Cut::Shape(svg::filled(&svg::moved(&rings, Affine2::from_translation(Vec2::new(r.x, r.y))), false))
        }
    })
}

/// Everything that cuts an element, from the outside in: twice the element's index for what it
/// hides of its content, one more for its `clip-path`. `within` includes the element's own box.
fn cuts(dom: &Dom, e: usize, within: bool) -> Vec<usize> {
    let el = &dom.els[e];
    let clips = !(el.style.is(OVERFLOW_X, "visible") && el.style.is(OVERFLOW_Y, "visible"));
    let mut v: Vec<usize> = std::iter::successors(if within && clips { Some(e) } else { el.clip }, |c| dom.els[*c].clip).map(|c| 2 * c).collect();
    v.extend(std::iter::successors(el.mask, |m| dom.els[*m].parent.and_then(|p| dom.els[p].mask)).map(|m| 2 * m + 1));
    // What is in front of everything is only cut by what it has inside.
    v.retain(|c| el.top.is_none_or(|t| c / 2 >= t));
    v.sort();
    v
}

/// Color matrix of the filters that change colors, after `m`; and what `opacity()` leaves.
type Matrix = [Vec4; 3];
fn color_filter(filters: &[Val], mut m: Matrix) -> (Matrix, f32) {
    let mut a = 1.0;
    for f in filters {
        let Val::Func(name, v) = f else { continue };
        let n = v[0].num();
        // The sum of `keep` times the color and `1 - keep` times its light.
        let mix = |keep: f32, light: [f32; 3]| [0, 1, 2].map(|i| Vec3::from(light.map(|l| l * (1.0 - keep))) + Vec3::AXES[i] * keep).map(|r| r.extend(0.0));
        let own: Matrix = match *name {
            "brightness" => [Vec4::X * n, Vec4::Y * n, Vec4::Z * n],
            "contrast" => [Vec4::X, Vec4::Y, Vec4::Z].map(|r| r * n + Vec4::W * (0.5 - 0.5 * n)),
            "saturate" => mix(n, [0.213, 0.715, 0.072]),
            "grayscale" => mix(1.0 - n.min(1.0), [0.2126, 0.7152, 0.0722]),
            "invert" => [Vec4::X, Vec4::Y, Vec4::Z].map(|r| r * (1.0 - 2.0 * n.min(1.0)) + Vec4::W * n.min(1.0)),
            "sepia" => {
                let k = n.min(1.0);
                let s = [Vec4::new(0.393, 0.769, 0.189, 0.0), Vec4::new(0.349, 0.686, 0.168, 0.0), Vec4::new(0.272, 0.534, 0.131, 0.0)];
                [Vec4::X.lerp(s[0], k), Vec4::Y.lerp(s[1], k), Vec4::Z.lerp(s[2], k)]
            }
            "hue-rotate" => {
                let (s, c) = libm::sincosf(n.to_radians());
                let l = Vec3::new(0.213, 0.715, 0.072);
                let turn = [Vec3::new(-0.213, -0.715, 0.928), Vec3::new(0.143, 0.140, -0.283), Vec3::new(-0.787, 0.715, 0.072)];
                [0, 1, 2].map(|i| (l + (Vec3::AXES[i] - l) * c + turn[i] * s).extend(0.0))
            }
            "opacity" => {
                a *= n.min(1.0);
                continue;
            }
            _ => continue,
        };
        // Values are limited between the steps only by the end result, unlike in browsers.
        m = own.map(|r| m[0] * r.x + m[1] * r.y + m[2] * r.z + Vec4::W * r.w);
    }
    (m, a)
}
fn tinted(m: &Option<Rc<Matrix>>, c: Vec4) -> Vec4 {
    m.as_ref().map_or(c, |m| {
        let v = c.truncate().extend(1.0);
        Vec3::new(m[0].dot(v), m[1].dot(v), m[2].dot(v)).clamp(Vec3::ZERO, Vec3::ONE).extend(c.w)
    })
}

/// What an element takes from those around it.
#[derive(Clone, Default)]
struct Look {
    opacity: f32,
    filter: Option<Rc<Matrix>>,
    /// Nearest element that is drawn as a picture of its own first.
    group: Option<usize>,
}

/// Something between the drawing commands that lasts until it is ended.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Cut(usize),
    Group(usize),
}

/// Text cursor of the focused input.
pub struct Caret {
    pub el: usize,
    pub caret: usize,
    pub anchor: usize,
    /// Text moved left by this much.
    pub scroll: f32,
    pub on: bool,
}

pub struct Painter<'a> {
    pub dom: &'a Dom,
    pub text: &'a mut TextEngine,
    /// Physical pixels per design pixel.
    pub scale: f32,
    pub image: &'a mut dyn FnMut(&str) -> Option<Vec2>,
    pub cmds: Vec<DrawCmd>,
    /// Clips and groups in force, outermost first.
    open: Vec<Open>,
    looks: Vec<Look>,
    /// Filter of the element that is drawn.
    filter: Option<Rc<Matrix>>,
    proj: Option<Rc<Mat3>>,
    /// Visible part of the screen inside a clip.
    rooms: HashMap<Option<usize>, Rect>,
}

fn alpha(c: Vec4, a: f32) -> Vec4 {
    c.truncate().extend(c.w * a)
}

/// 1 for round corners; square ones stay square when a box grows.
fn rounded(r: Vec4) -> Vec4 {
    Vec4::select(r.cmpgt(Vec4::ZERO), Vec4::ONE, Vec4::ZERO)
}

impl<'a> Painter<'a> {
    pub fn new(dom: &'a Dom, text: &'a mut TextEngine, scale: f32, image: &'a mut dyn FnMut(&str) -> Option<Vec2>) -> Self {
        Painter { dom, text, scale, image, cmds: vec![], open: vec![], looks: vec![], filter: None, proj: None, rooms: HashMap::new() }
    }

    fn quad(&mut self, mut q: Quad) {
        if let Some(m) = &self.filter {
            q.border_color = tinted(&self.filter, q.border_color);
            if let Some(g) = &mut q.gradient {
                g.stops.iter_mut().for_each(|s| s.1 = tinted(&self.filter, s.1));
            }
            if matches!(q.tex, Tex::File(_)) || matches!(q.tex, Tex::Page(_)) && q.nearest {
                q.filter = Some(Box::new(**m));
            } else {
                q.color = tinted(&self.filter, q.color);
            }
        }
        if q.rect.z > 0.0 && q.rect.w > 0.0 && (q.color.w > 0.0 || q.gradient.is_some() || q.border_color.w > 0.0 && q.border != Vec4::ZERO) {
            self.cmds.push(DrawCmd::Quad(Box::new(q)));
        }
    }

    fn project(&mut self, m: &Option<Rc<Mat3>>) {
        let same = match (&self.proj, m) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            self.proj = m.clone();
            self.cmds.push(DrawCmd::Project(m.as_ref().map(|m| Box::new(**m))));
        }
    }

    /// Open and close clips and groups until those of element `e` are in force, or none.
    fn enter(&mut self, e: Option<(usize, bool)>) {
        let dom = self.dom;
        let mut want: Vec<Open> = vec![];
        if let Some((e, within)) = e {
            let mut groups: Vec<usize> = std::iter::successors(self.looks[e].group, |g| dom.els[*g].parent.and_then(|p| self.looks[p].group)).collect();
            groups.reverse();
            let add = |want: &mut Vec<Open>, cuts: Vec<usize>| {
                for c in cuts.into_iter().map(Open::Cut) {
                    if !want.contains(&c) {
                        want.push(c);
                    }
                }
            };
            for g in groups {
                add(&mut want, cuts(dom, g, false));
                want.push(Open::Group(g));
            }
            add(&mut want, cuts(dom, e, within));
        }
        let same = self.open.iter().zip(&want).take_while(|(a, b)| a == b).count();
        for o in self.open.drain(same..).rev() {
            self.cmds.push(if matches!(o, Open::Cut(_)) { DrawCmd::PopClip } else { DrawCmd::PopGroup });
        }
        for o in want[same..].iter().copied() {
            match o {
                Open::Cut(c) => {
                    let el = &dom.els[c / 2];
                    self.project(&el.proj);
                    let cut = if c % 2 == 1 { clip_path(el) } else { None };
                    self.cmds.push(match cut {
                        Some(Cut::Shape(s)) => DrawCmd::PushShape { transform: el.xf, shape: Arc::new(s) },
                        Some(Cut::Round(r, radius)) => DrawCmd::PushClip { transform: el.xf, rect: r.vec4(), radius },
                        None => {
                            let (transform, r, radius) = clip_box(dom, c / 2);
                            DrawCmd::PushClip { transform, rect: r.vec4(), radius }
                        }
                    });
                }
                Open::Group(g) => {
                    let s = &dom.els[g].style;
                    let up = dom.els[g].parent.map_or(1.0, |p| self.looks[p].opacity);
                    let k = scale_of(&dom.els[g]);
                    let mut group = Group { opacity: up * s[OPACITY].num() * color_filter(s[FILTER].items(), NEUTRAL).1, blur: 0.0, shadows: vec![], blend: match s.kw(MIX_BLEND) {
                        "multiply" => Blend::Multiply,
                        "screen" => Blend::Screen,
                        "plus-lighter" => Blend::Add,
                        "lighten" => Blend::Lighten,
                        _ => Blend::Normal,
                    } };
                    for f in s[FILTER].items() {
                        match f {
                            Val::Func("blur", b) => group.blur += b[0].len(0.0) * k,
                            Val::Func("drop-shadow", v) => {
                                let c = if let Val::Color(c) = &v[3] { *c } else { s.color(COLOR) };
                                group.shadows.push((Vec2::new(v[0].len(0.0), v[1].len(0.0)) * k, v[2].len(0.0) * k / 2.0, c));
                            }
                            _ => {}
                        }
                    }
                    self.cmds.push(DrawCmd::PushGroup(Box::new(group)));
                }
            }
        }
        self.open = want;
    }

    /// Part of the screen where something inside `clip` can be seen.
    fn room(&mut self, clip: Option<usize>) -> Rect {
        if let Some(r) = self.rooms.get(&clip) {
            return *r;
        }
        let r = match clip {
            None => self.dom.els[0].rect,
            Some(c) => {
                let up = self.room(self.dom.els[c].clip);
                let own = crate::inspect::bounds(&self.dom.els[c]);
                let (x, y) = (up.x.max(own.x), up.y.max(own.y));
                Rect { x, y, w: ((up.x + up.w).min(own.x + own.w) - x).max(0.0), h: ((up.y + up.h).min(own.y + own.h) - y).max(0.0) }
            }
        };
        self.rooms.insert(clip, r);
        r
    }
    /// Can anything of `r` with `reach` around it be seen?
    fn seen(&mut self, e: usize, clip: Option<usize>, r: Rect, reach: f32) -> bool {
        let el = &self.dom.els[e];
        // The picture of a group is blurred and shifted later.
        if self.looks[e].group.is_some() || el.proj.is_some() {
            return true;
        }
        let room = self.room(if el.top.is_some() { None } else { clip });
        let (c, h) = (el.xf.transform_point2(r.center()), Vec2::new(r.w, r.h) / 2.0 + reach);
        let h = el.xf.matrix2.x_axis.abs() * h.x + el.xf.matrix2.y_axis.abs() * h.y;
        c.x + h.x >= room.x && c.y + h.y >= room.y && c.x - h.x <= room.x + room.w && c.y - h.y <= room.y + room.h
    }

    pub fn run(mut self, order: &[usize], caret: Option<Caret>) -> Vec<DrawCmd> {
        let dom = self.dom;
        self.looks = vec![Look { opacity: 1.0, ..Default::default() }; dom.els.len()];
        for e in dom.order() {
            let el = &dom.els[e];
            if el.tag == "#text" {
                continue;
            }
            let mut look = el.parent.map_or(Look { opacity: 1.0, ..Default::default() }, |p| self.looks[p].clone());
            let filters = el.style[FILTER].items();
            let (m, a) = if filters.is_empty() { (NEUTRAL, 1.0) } else { color_filter(filters, look.filter.as_ref().map_or(NEUTRAL, |f| **f)) };
            if !filters.is_empty() {
                look.filter = (m != NEUTRAL).then(|| Rc::new(m));
            }
            look.opacity *= el.style[OPACITY].num() * a;
            if grouped(&el.style) && look.opacity > 0.0 {
                (look.opacity, look.group) = (1.0, Some(e));
            }
            self.looks[e] = look;
        }
        for &e in order {
            let el = &dom.els[e];
            let a = self.looks[e].opacity;
            if a <= 0.0 {
                continue;
            }
            self.filter = self.looks[e].filter.clone();
            let seen = el.style.is(VISIBILITY, "visible");
            if html::is_shape(el.tag) {
                if seen && el.tag != "g" && self.seen(e, el.clip, el.rect, el.style[LINE_WIDTH].len(0.0) * 8.0) {
                    self.enter(Some((e, false)));
                    self.project(&el.proj);
                    self.shape(e, a);
                }
                continue;
            }
            if seen && el.boxed && (el.tag == "img" || !plain(&el.style)) && self.seen(e, el.clip, el.rect, reach(&el.style)) {
                self.enter(Some((e, false)));
                self.project(&el.proj);
                self.decorate(e, a);
            }
            if !el.texts.is_empty() {
                let clips = !(el.style.is(OVERFLOW_X, "visible") && el.style.is(OVERFLOW_Y, "visible"));
                for t in &el.texts {
                    let area = Rect { x: t.at.x, y: t.at.y, w: t.width.max(t.layout.size.x), h: t.layout.size.y };
                    if !self.seen(e, if clips { Some(e) } else { el.clip }, area, text_reach(&el.style)) {
                        continue;
                    }
                    self.enter(Some((e, true)));
                    self.project(&el.proj);
                    self.text_box(e, t, el.xf, caret.as_ref().filter(|c| c.el == e));
                }
            }
        }
        // Scrollbars last, each inside the clips around its element.
        for &e in order {
            let el = &dom.els[e];
            if el.scroll_max != Vec2::ZERO && el.boxed && !el.style.is(SCROLLBAR_WIDTH, "none") && self.looks[e].opacity > 0.0 {
                self.filter = self.looks[e].filter.clone();
                self.enter(Some((e, false)));
                self.project(&el.proj);
                self.scrollbars(e, self.looks[e].opacity);
            }
        }
        self.enter(None);
        self.project(&None);
        self.cmds
    }

    /// A part of a drawing: its inside, then its line.
    fn shape(&mut self, e: usize, a: f32) {
        let el = &self.dom.els[e];
        let s = &el.style;
        let (Some(rings), Some(svg)) = (&el.rings, self.dom.up(e, |x| x.tag == "svg")) else { return };
        let transform = el.xf * view(self.dom, svg);
        let color = |p: usize| match &s[p] {
            Val::Color(c) => Some(alpha(*c, a)),
            Val::Kw("none") => None,
            _ => Some(alpha(s.color(COLOR), a)),
        };
        if let Some(c) = color(FILL).filter(|_| el.tag != "line") {
            self.path(transform, svg::filled(&rings.0, s.is(FILL_RULE, "evenodd")), c);
        }
        if let Some(c) = color(STROKE) {
            if let Some(line) = line(s, &rings.0) {
                self.path(transform, line, c);
            }
        }
    }
    fn path(&mut self, transform: Affine2, shape: Shape, color: Vec4) {
        if !shape.lines.is_empty() {
            self.quad(Quad { transform, rect: shape.bounds(), color, shape: Some(Arc::new(shape)), ..Default::default() });
        }
    }

    /// Dashed or dotted lines around a box. True if all its lines are drawn.
    fn dashed(&mut self, xf: Affine2, r: Rect, radius: Vec4, widths: [f32; 4], colors: [Vec4; 4], styles: [&str; 4]) {
        let part = |ring: svg::Ring, w: f32, style: &str| {
            let n = ring.points.len();
            let length: f32 = (0..if ring.closed { n } else { n - 1 }).map(|i| ring.points[i].distance(ring.points[(i + 1) % n])).sum();
            let (dash, gap) = if style == "dotted" { (0.0, 2.0 * w) } else { (2.0 * w, 1.5 * w) };
            // A whole number of dashes, so that corners and ends look alike.
            let count = (length / (dash + gap)).round().max(1.0);
            let k = length / count / (dash + gap);
            svg::stroked(&[ring], w, if style == "dotted" { svg::Cap::Round } else { svg::Cap::Butt }, &[dash * k, gap * k], 0.0)
        };
        let whole = (1..4).all(|i| (widths[i], colors[i], styles[i]) == (widths[0], colors[0], styles[0]));
        if whole {
            let w = widths[0];
            let m = r.shrink(w / 2.0, w / 2.0, w / 2.0, w / 2.0);
            let ring = svg::rect(m.x, m.y, m.w, m.h, (radius - w / 2.0).max(Vec4::ZERO).to_array(), 0.1);
            self.path(xf, part(ring, w, styles[0]), colors[0]);
            return;
        }
        for i in (0..4).filter(|i| widths[*i] > 0.0) {
            let w = widths[i];
            let d = w / 2.0;
            let (x0, y0, x1, y1) = (r.x + d, r.y + d, r.x + r.w - d, r.y + r.h - d);
            let (a, b) = [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))][i];
            let ring = svg::Ring { points: vec![Vec2::from(a), Vec2::from(b)], closed: false };
            self.path(xf, part(ring, w, styles[i]), colors[i]);
        }
    }

    fn decorate(&mut self, e: usize, a: f32) {
        let el = &self.dom.els[e];
        let (s, r, xf) = (&el.style, el.rect, el.xf);
        let radius = radii(s, r);
        if let Val::Func("blur", b) = &s[BACKDROP_FILTER] {
            self.cmds.push(DrawCmd::BackdropBlur { transform: xf, rect: r.vec4(), radius, blur: b[0].len(0.0) });
        }
        // The first shadow in the list is the topmost.
        for sh in s[BOX_SHADOW].items().iter().rev() {
            let Val::Func("shadow", v) = sh else { continue };
            let (x, y, blur, spread) = (v[0].len(0.0), v[1].len(0.0), v[2].len(0.0), v[3].len(0.0));
            let color = if let Val::Color(c) = &v[4] { *c } else { s.color(COLOR) };
            let grown = Rect { x: r.x + x - spread, y: r.y + y - spread, w: r.w + 2.0 * spread, h: r.h + 2.0 * spread };
            let sharp = Vec4::splat(spread) * rounded(radius);
            self.quad(Quad { transform: xf, rect: grown.vec4(), color: alpha(color, a), radius: (radius + sharp).max(Vec4::ZERO), blur, cut_out: Some(r.vec4()), ..Default::default() });
        }
        let b = s.borders();
        let colors = [BORDER_TOP_COLOR, BORDER_RIGHT_COLOR, BORDER_BOTTOM_COLOR, BORDER_LEFT_COLOR].map(|p| alpha(s.color(p), a));
        let framed = !s[BORDER_IMAGE_SOURCE].items().is_empty();
        let styles = [BORDER_TOP_STYLE, BORDER_RIGHT_STYLE, BORDER_BOTTOM_STYLE, BORDER_LEFT_STYLE].map(|p| s.kw(p));
        let broken = (0..4).any(|i| b[i] > 0.0 && styles[i] != "solid");
        let has_border = b != [0.0; 4] && !framed && !broken;
        let drawn: Vec<usize> = (0..4).filter(|i| b[*i] > 0.0).collect();
        let one_color = drawn.windows(2).all(|w| colors[w[0]] == colors[w[1]]);
        let fill = alpha(s.color(BACKGROUND_COLOR), a);
        let images = s[BACKGROUND_IMAGE].items();
        let mut base = Quad { transform: xf, rect: r.vec4(), color: fill, radius, ..Default::default() };
        let border = |q: &mut Quad, sides: &[usize]| {
            for i in sides {
                q.border[*i] = b[*i];
                q.border_color = colors[*i];
            }
        };
        if has_border && one_color && images.is_empty() {
            border(&mut base, &drawn);
            self.quad(base);
        } else {
            self.quad(base);
            for (i, img) in images.iter().enumerate().rev() {
                self.background(e, i, img, a);
            }
            if has_border {
                let clear = Quad { transform: xf, rect: r.vec4(), color: Vec4::ZERO, radius, ..Default::default() };
                if one_color {
                    let mut q = clear;
                    border(&mut q, &drawn);
                    self.quad(q);
                } else {
                    for i in &drawn {
                        let mut q = clear.clone();
                        border(&mut q, &[*i]);
                        self.quad(q);
                    }
                }
            }
        }
        for sh in s[BOX_SHADOW].items().iter().rev() {
            let Val::Func("inset-shadow", v) = sh else { continue };
            let (x, y, blur, spread) = (v[0].len(0.0), v[1].len(0.0), v[2].len(0.0), v[3].len(0.0));
            let color = if let Val::Color(c) = &v[4] { *c } else { s.color(COLOR) };
            let (_, inner, rad) = clip_box(self.dom, e);
            let open = inner.shrink(spread + y, spread - x, spread - y, spread + x);
            let open = Rect { w: open.w.max(0.0), h: open.h.max(0.0), ..open };
            self.quad(Quad { transform: xf, rect: inner.vec4(), radius: rad, color: alpha(color, a), blur, cut_out: Some(open.vec4()), inset: Some((rad - spread).max(Vec4::ZERO) * rounded(rad)), ..Default::default() });
        }
        if broken && !framed {
            self.dashed(xf, r, radius, b, colors, styles);
        }
        if framed {
            self.border_image(e, a);
        }
        if el.tag == "img" {
            self.picture(e, a);
        }
        let w = s.line(OUTLINE_WIDTH, OUTLINE_STYLE);
        if w > 0.0 {
            let d = w + s[OUTLINE_OFFSET].len(0.0);
            let grown = r.shrink(-d, -d, -d, -d);
            let radius = (radius + Vec4::splat(d) * rounded(radius)).max(Vec4::ZERO);
            let style = s.kw(OUTLINE_STYLE);
            if style != "solid" {
                self.dashed(xf, grown, radius, [w; 4], [alpha(s.color(OUTLINE_COLOR), a); 4], [style; 4]);
                return;
            }
            self.quad(Quad { transform: xf, rect: grown.vec4(), color: Vec4::ZERO, radius, border: Vec4::splat(w), border_color: alpha(s.color(OUTLINE_COLOR), a), ..Default::default() });
        }
    }

    fn background(&mut self, e: usize, i: usize, img: &Val, a: f32) {
        let el = &self.dom.els[e];
        let (s, xf) = (&el.style, el.xf);
        let [t, r, b, l] = s.borders();
        let area = el.rect.shrink(t, r, b, l);
        let layer = |p: usize| {
            let v = s[p].items();
            v.get(i % v.len().max(1)).cloned().unwrap_or(s[p].clone())
        };
        let Val::Func(kind, args) = img else { return };
        let natural = if *kind == "url" {
            match (self.image)(args[0].str()) {
                Some(n) if n.min_element() > 0.0 => Some(n),
                _ => return,
            }
        } else {
            None
        };
        let room = Vec2::new(area.w, area.h);
        let size = match (&layer(BACKGROUND_SIZE), natural) {
            (Val::Kw("cover"), Some(n)) => n * (room / n).max_element(),
            (Val::Kw("contain"), Some(n)) => n * (room / n).min_element(),
            (Val::Func(_, v), n) => {
                let part = |v: &Val, basis: f32| (!v.is("auto")).then(|| v.len(basis));
                match (part(&v[0], room.x), part(&v[1], room.y), n) {
                    (Some(w), Some(h), _) => Vec2::new(w, h),
                    (Some(w), None, Some(n)) => Vec2::new(w, w * n.y / n.x),
                    (None, Some(h), Some(n)) => Vec2::new(h * n.x / n.y, h),
                    (w, h, None) => Vec2::new(w.unwrap_or(room.x), h.unwrap_or(room.y)),
                    (_, _, Some(n)) => n,
                }
            }
            (_, Some(n)) => n,
            _ => room,
        };
        if size.min_element() < 0.5 {
            return;
        }
        let at = match layer(BACKGROUND_POSITION) {
            Val::Func(_, v) => {
                let gap = room - size;
                Vec2::new(area.x + v[0].len(gap.x), area.y + v[1].len(gap.y))
            }
            _ => Vec2::new(area.x, area.y),
        };
        let repeat = layer(BACKGROUND_REPEAT);
        let (rx, ry) = (repeat.is("repeat") || repeat.is("repeat-x"), repeat.is("repeat") || repeat.is("repeat-y"));
        let nearest = !s.is(IMAGE_RENDERING, "auto");
        let whole = radii(s, el.rect);
        let radius = (whole - Vec4::new(t.max(l), t.max(r), b.max(r), b.max(l))).max(Vec4::ZERO);
        let mut quad = Quad { transform: xf, nearest, color: Vec4::new(1.0, 1.0, 1.0, a), ..Default::default() };
        if natural.is_some() {
            quad.tex = Tex::File(args[0].str().into());
        } else {
            quad.color = Vec4::ZERO;
            quad.gradient = Some(gradient(kind, args, size, s.color(COLOR), a));
        }
        let first = |on: bool, at: f32, size: f32, from: f32| if on { at - ((at - from) / size).ceil() * size } else { at };
        let (x0, y0) = (first(rx, at.x, size.x, area.x), first(ry, at.y, size.y, area.y));
        let count = |on: bool, x0: f32, size: f32, end: f32| if on { (((end - x0) / size) - 1e-3).ceil().clamp(0.0, 256.0) as usize } else { 1 };
        let (nx, ny) = (count(rx, x0, size.x, area.x + area.w), count(ry, y0, size.y, area.y + area.h));
        let one = Rect { x: x0, y: y0, w: size.x, h: size.y };
        if nx * ny == 1 && (natural.is_some() || one == area) {
            // One tile: cut it to the box by its texture coordinates, so corners can be round.
            let (l, t) = (one.x.max(area.x), one.y.max(area.y));
            let (r, b) = ((one.x + one.w).min(area.x + area.w), (one.y + one.h).min(area.y + area.h));
            if r > l && b > t {
                quad.rect = Vec4::new(l, t, r - l, b - t);
                quad.uv = Vec4::new((l - one.x) / one.w, (t - one.y) / one.h, (r - one.x) / one.w, (b - one.y) / one.h);
                quad.radius = if quad.rect == area.vec4() { radius } else { Vec4::ZERO };
                self.quad(quad);
            }
            return;
        }
        self.cmds.push(DrawCmd::PushClip { transform: xf, rect: area.vec4(), radius });
        for y in 0..ny {
            for x in 0..nx {
                self.quad(Quad { rect: Vec4::new(x0 + x as f32 * size.x, y0 + y as f32 * size.y, size.x, size.y), ..quad.clone() });
            }
        }
        self.cmds.push(DrawCmd::PopClip);
    }

    /// Nine pieces: corners keep their size, edges and middle stretch.
    fn border_image(&mut self, e: usize, a: f32) {
        let el = &self.dom.els[e];
        let (s, r) = (&el.style, el.rect);
        let Some(Val::Func("url", src)) = s[BORDER_IMAGE_SOURCE].items().first() else { return };
        let Some(n) = (self.image)(src[0].str()).filter(|n| n.min_element() > 0.0) else { return };
        let Val::Func(_, sl) = &s[BORDER_IMAGE_SLICE] else { return };
        let cut = [sl[0].len(n.y), sl[1].len(n.x), sl[2].len(n.y), sl[3].len(n.x)];
        let b = s.borders();
        let w = match &s[BORDER_IMAGE_WIDTH] {
            Val::List(v) => [v[0].len(r.h), v[1].len(r.w), v[2].len(r.h), v[3].len(r.w)],
            _ if b != [0.0; 4] => b,
            _ => cut,
        };
        let xs = [r.x, r.x + w[3], r.x + r.w - w[1], r.x + r.w];
        let ys = [r.y, r.y + w[0], r.y + r.h - w[2], r.y + r.h];
        let us = [0.0, cut[3] / n.x, 1.0 - cut[1] / n.x, 1.0];
        let vs = [0.0, cut[0] / n.y, 1.0 - cut[2] / n.y, 1.0];
        for y in 0..3 {
            for x in 0..3 {
                if x == 1 && y == 1 && sl[4].num() == 0.0 {
                    continue;
                }
                self.quad(Quad {
                    transform: el.xf,
                    rect: Vec4::new(xs[x], ys[y], xs[x + 1] - xs[x], ys[y + 1] - ys[y]),
                    uv: Vec4::new(us[x], vs[y], us[x + 1], vs[y + 1]),
                    tex: Tex::File(src[0].str().into()),
                    nearest: !s.is(IMAGE_RENDERING, "auto"),
                    color: Vec4::new(1.0, 1.0, 1.0, a),
                    ..Default::default()
                });
            }
        }
    }

    fn picture(&mut self, e: usize, a: f32) {
        let el = &self.dom.els[e];
        let s = &el.style;
        let Some(src) = el.attr("src") else { return };
        let Some(n) = (self.image)(src).filter(|n| n.min_element() > 0.0) else { return };
        let [t, r, b, l] = s.borders();
        let basis = el.parent.map_or(0.0, |p| self.dom.els[p].rect.w);
        let pad = |p: usize| s[p].len(basis);
        let area = el.rect.shrink(t + pad(PADDING_TOP), r + pad(PADDING_RIGHT), b + pad(PADDING_BOTTOM), l + pad(PADDING_LEFT));
        let room = Vec2::new(area.w, area.h);
        let size = match s.kw(OBJECT_FIT) {
            "contain" => n * (room / n).min_element(),
            "cover" => n * (room / n).max_element(),
            "none" => n,
            _ => room,
        };
        let part = (room / size.max(Vec2::splat(1e-3))).min(Vec2::ONE);
        let shown = size.min(room);
        let at = Vec2::new(area.x, area.y) + (room - shown) / 2.0;
        self.quad(Quad {
            transform: el.xf,
            rect: Vec4::new(at.x, at.y, shown.x, shown.y),
            uv: Vec4::new(0.5 - part.x / 2.0, 0.5 - part.y / 2.0, 0.5 + part.x / 2.0, 0.5 + part.y / 2.0),
            tex: Tex::File(src.into()),
            nearest: !s.is(IMAGE_RENDERING, "auto"),
            color: Vec4::new(1.0, 1.0, 1.0, a),
            radius: radii(s, el.rect),
            ..Default::default()
        });
    }

    fn text_box(&mut self, owner: usize, t: &TextBox, xf: Affine2, caret: Option<&Caret>) {
        let dom = self.dom;
        let looks = std::mem::take(&mut self.looks);
        let opacity = |e: usize| looks[e].opacity;
        let flat = dom.els[owner].proj.is_none();
        // Whole steps, so that a card that turns does not need new glyphs every frame.
        let scale = if flat { self.scale * xf.matrix2.x_axis.length() } else { self.scale * (scale_of(&dom.els[owner]) * 4.0).ceil().clamp(1.0, 16.0) / 4.0 };
        let mut at = t.at - Vec2::new(caret.map_or(0.0, |c| c.scroll), 0.0);
        if flat && xf.matrix2.x_axis.y == 0.0 && xf.matrix2.y_axis.x == 0.0 {
            // Glyph images are made for whole pixels.
            at = ((at + xf.translation / xf.matrix2.x_axis.x.max(1e-6)) * scale).round() / scale - xf.translation / xf.matrix2.x_axis.x.max(1e-6);
        }
        let solid = |rect: Vec4, color: Vec4| Quad { transform: xf, rect, color, ..Default::default() };
        for (i, span) in t.spans.iter().enumerate() {
            for l in &t.layout.lines {
                let Some((x0, x1)) = t.layout.span_extent(l, i as u16) else { continue };
                let mut e = *span;
                while e != owner {
                    let el = &dom.els[e];
                    if el.boxed {
                        break;
                    }
                    if el.tag != "#text" {
                        let c = alpha(el.style.color(BACKGROUND_COLOR), opacity(e));
                        self.quad(Quad { radius: radii(&el.style, Rect { x: 0.0, y: 0.0, w: x1 - x0, h: l.height }), ..solid(Vec4::new(at.x + x0, at.y + l.top, x1 - x0, l.height), c) });
                    }
                    let Some(p) = el.parent else { break };
                    e = p;
                }
            }
        }
        if let Some(c) = caret {
            if c.caret != c.anchor {
                let (a, b) = (c.caret.min(c.anchor), c.caret.max(c.anchor));
                let sel = dom.els[owner].children.iter().find(|x| dom.els[**x].tag == "::selection");
                let color = sel.map_or(Vec4::ONE, |s| dom.els[*s].style.color(BACKGROUND_COLOR));
                let ((x0, l0), (x1, l1)) = (t.layout.caret(a), t.layout.caret(b));
                for (i, l) in t.layout.lines.iter().enumerate().take(l1 + 1).skip(l0) {
                    let from = if i == l0 { x0 } else { l.x };
                    let to = if i == l1 { x1 } else { l.x + l.width };
                    self.quad(solid(Vec4::new(at.x + from, at.y + l.top, to - from, l.height), alpha(color, opacity(owner))));
                }
            }
        }
        // Style and opacity per span; text nodes take both from the element they are in.
        let spans: Vec<(&Style, f32)> = t.spans.iter().map(|s| {
            let el = &dom.els[*s];
            let e = if el.tag == "#text" { el.parent.unwrap_or(0) } else { *s };
            (&*el.style, if el.style.is(VISIBILITY, "visible") { opacity(e) } else { 0.0 })
        }).collect();
        let mut passes: Vec<(usize, Vec2, f32, f32, Vec4)> = vec![];
        for (i, (s, a)) in spans.iter().enumerate() {
            for sh in s[TEXT_SHADOW].items().iter().rev() {
                let Val::Func(_, v) = sh else { continue };
                let c = if let Val::Color(c) = &v[3] { *c } else { s.color(COLOR) };
                passes.push((i, Vec2::new(v[0].len(0.0), v[1].len(0.0)), 0.0, v[2].len(0.0), alpha(c, *a)));
            }
        }
        for (i, (s, a)) in spans.iter().enumerate() {
            let w = s[STROKE_WIDTH].len(0.0);
            if w > 0.0 {
                passes.push((i, Vec2::ZERO, w, 0.0, alpha(s.color(STROKE_COLOR), *a)));
            }
        }
        for (i, (s, a)) in spans.iter().enumerate() {
            passes.push((i, Vec2::ZERO, 0.0, 0.0, alpha(s.color(COLOR), *a)));
        }
        for group in passes.chunk_by(|a, b| a.2 == b.2 && a.3 == b.3 && a.1 == b.1) {
            if group.iter().all(|g| g.4.w <= 0.0) {
                continue;
            }
            for q in self.text.glyphs(&t.layout, scale, group[0].2, group[0].3) {
                let Some(g) = group.iter().find(|g| g.0 == q.span as usize) else { continue };
                let off = at + g.1;
                let color = if q.color_glyph { Vec4::new(1.0, 1.0, 1.0, g.4.w) } else { g.4 };
                // The flag tells `quad` that the picture has colors of its own.
                self.quad(Quad { uv: q.uv, tex: Tex::Page(q.page), nearest: q.color_glyph && self.filter.is_some(), ..solid(q.rect + Vec4::new(off.x, off.y, 0.0, 0.0), color) });
            }
        }
        for (i, (s, a)) in spans.iter().enumerate() {
            let line = s.kw(TEXT_DECORATION);
            if line == "none" {
                continue;
            }
            for l in &t.layout.lines {
                let Some((x0, x1)) = t.layout.span_extent(l, i as u16) else { continue };
                let size = s.font_size();
                let y = l.baseline + if line == "underline" { size * 0.12 } else { -size * 0.28 };
                self.quad(solid(Vec4::new(at.x + x0, at.y + y, x1 - x0, (size / 14.0).max(1.0)), alpha(s.color(COLOR), *a)));
            }
        }
        if let Some(c) = caret.filter(|c| c.on) {
            let (x, line) = t.layout.caret(c.caret);
            let (top, h) = t.layout.lines.get(line).map_or((0.0, t.layout.size.y), |l| (l.top, l.height));
            self.quad(solid(Vec4::new(at.x + x - 0.5, at.y + top + 1.0, 1.5, h - 2.0), alpha(dom.els[owner].style.color(COLOR), opacity(owner))));
        }
        self.looks = looks;
    }

    fn scrollbars(&mut self, e: usize, a: f32) {
        let el = &self.dom.els[e];
        let s = &el.style;
        let w = if s.is(SCROLLBAR_WIDTH, "thin") { 4.0 } else { 8.0 };
        let (thumb, track) = match s[SCROLLBAR_COLOR].items() {
            [Val::Color(a), Val::Color(b)] => (*a, *b),
            _ => (Vec4::new(1.0, 1.0, 1.0, 0.4), Vec4::new(0.0, 0.0, 0.0, 0.2)),
        };
        for r in bars(self.dom, e, w).into_iter().flatten() {
            let round = |v: Rect, c: Vec4| Quad { transform: el.xf, rect: v.vec4(), color: alpha(c, a), radius: Vec4::splat(w / 2.0), ..Default::default() };
            self.quad(round(r.0, track));
            self.quad(round(r.1, thumb));
        }
    }
}

/// Track and thumb of the horizontal and vertical scrollbar.
pub fn bars(dom: &Dom, e: usize, w: f32) -> [Option<(Rect, Rect)>; 2] {
    let el = &dom.els[e];
    let (_, r, _) = clip_box(dom, e);
    let long = |room: f32, max: f32| (room * room / (room + max)).max(16.0).min(room);
    let x = (el.scroll_max.x > 0.0).then(|| {
        let n = long(r.w, el.scroll_max.x);
        let track = Rect { x: r.x, y: r.y + r.h - w - 1.0, w: r.w, h: w };
        (track, Rect { x: r.x + (r.w - n) * el.scroll.x / el.scroll_max.x, w: n, ..track })
    });
    let y = (el.scroll_max.y > 0.0).then(|| {
        let n = long(r.h, el.scroll_max.y);
        let track = Rect { x: r.x + r.w - w - 1.0, y: r.y, w, h: r.h };
        (track, Rect { y: r.y + (r.h - n) * el.scroll.y / el.scroll_max.y, h: n, ..track })
    });
    [x, y]
}

const NEUTRAL: Matrix = [Vec4::X, Vec4::Y, Vec4::Z];

/// How much larger than written an element is on the screen, roughly.
fn scale_of(el: &El) -> f32 {
    let c = el.rect.center();
    let (o, x, y) = (el.to_screen(c), el.to_screen(c + Vec2::X), el.to_screen(c + Vec2::Y));
    let k = (x - o).perp_dot(y - o).abs().sqrt();
    if el.proj.is_some() { k.max((x - o).length()).max((y - o).length()) } else { k }
}

/// How far shadows and outlines reach beyond the box.
fn reach(s: &Style) -> f32 {
    let shadow = s[BOX_SHADOW].items().iter().map(|v| if let Val::Func(_, v) = v { v[0].len(0.0).abs().max(v[1].len(0.0).abs()) + v[2].len(0.0) * 1.5 + v[3].len(0.0) } else { 0.0 }).fold(0.0, f32::max);
    shadow.max(s.line(OUTLINE_WIDTH, OUTLINE_STYLE) + s[OUTLINE_OFFSET].len(0.0)).max(0.0)
}
fn text_reach(s: &Style) -> f32 {
    let shadow = s[TEXT_SHADOW].items().iter().map(|v| if let Val::Func(_, v) = v { v[0].len(0.0).abs().max(v[1].len(0.0).abs()) + v[2].len(0.0) * 1.5 } else { 0.0 }).fold(0.0, f32::max);
    s.font_size() + shadow + s[STROKE_WIDTH].len(0.0)
}
/// Does a box show nothing at all?
fn plain(s: &Style) -> bool {
    s.color(BACKGROUND_COLOR).w <= 0.0 && s[BACKGROUND_IMAGE].items().is_empty() && s.borders() == [0.0; 4] && s[BOX_SHADOW].items().is_empty() && s[BORDER_IMAGE_SOURCE].items().is_empty()
        && s.line(OUTLINE_WIDTH, OUTLINE_STYLE) == 0.0 && s.is(BACKDROP_FILTER, "none")
}

/// The line of a shape, or None if it has no width.
fn line(s: &Style, rings: &[svg::Ring]) -> Option<Shape> {
    let w = s[LINE_WIDTH].len(0.0);
    let cap = match s.kw(LINE_CAP) {
        "round" => svg::Cap::Round,
        "square" => svg::Cap::Square,
        _ => svg::Cap::Butt,
    };
    let dashes: Vec<f32> = s[LINE_DASH].items().iter().map(|d| d.len(0.0)).collect();
    (w > 0.0).then(|| svg::stroked(rings, w, cap, &dashes, s[LINE_DASH_OFFSET].len(0.0)))
}

/// A CSS gradient for a box of this size.
fn gradient(kind: &str, args: &[Val], size: Vec2, current: Vec4, a: f32) -> Gradient {
    let first = args.iter().position(|a| matches!(a, Val::Func("stop", _))).unwrap_or(args.len());
    let mut g = Gradient { repeat: kind.starts_with("repeating-"), ..Default::default() };
    let center = |v: &Val| if let Val::Func(_, p) = v { Vec2::new(p[0].len(size.x), p[1].len(size.y)) } else { size / 2.0 };
    // Length that stops in pixels are measured against.
    let length;
    match kind.trim_start_matches("repeating-") {
        "radial-gradient" => {
            let c = center(&args[1]);
            let (near, far) = (c.abs().min((size - c).abs()), c.abs().max((size - c).abs()));
            let Val::Func(form, v) = &args[0] else { return g };
            let round = *form == "circle";
            g.radius = match &v[0] {
                Val::Kw("closest-side") => if round { Vec2::splat(near.min_element()) } else { near },
                Val::Kw("farthest-side") => if round { Vec2::splat(far.max_element()) } else { far },
                Val::Kw("closest-corner") => if round { Vec2::splat(near.length()) } else { near * std::f32::consts::SQRT_2 },
                Val::Kw(_) => if round { Vec2::splat(far.length()) } else { far * std::f32::consts::SQRT_2 },
                r => Vec2::new(r.len(size.x), v.get(1).map_or(r.len(size.x), |y| y.len(size.y))),
            }.max(Vec2::splat(0.01));
            (g.kind, g.center, length) = (GradientKind::Radial, c - size / 2.0, g.radius.x);
        }
        "conic-gradient" => (g.kind, g.angle, g.center, length) = (GradientKind::Conic, args[0].num(), center(&args[1]) - size / 2.0, 1.0),
        _ => {
            g.angle = args[0].num();
            let (s, c) = libm::sincosf(g.angle.to_radians());
            length = (size.x * s).abs() + (size.y * c).abs();
        }
    }
    g.stops = args[first..].iter().filter_map(|s| match s {
        Val::Func(_, v) => Some((v[1].len(length) / length.max(1e-3), alpha(if let Val::Color(c) = &v[0] { *c } else { current }, a))),
        _ => None,
    }).collect();
    g
}

/// Is a point in a box with round corners?
fn inside(r: Rect, radius: Vec4, q: Vec2) -> bool {
    if !r.has(q) {
        return false;
    }
    let c = r.center();
    let k = match (q.x < c.x, q.y < c.y) {
        (true, true) => radius.x,
        (false, true) => radius.y,
        (false, false) => radius.z,
        (true, false) => radius.w,
    }.min(r.w / 2.0).min(r.h / 2.0);
    let d = Vec2::new(r.w / 2.0 - k, r.h / 2.0 - k);
    let o = ((q - c).abs() - d).max(Vec2::ZERO);
    o.length_squared() <= k * k || k == 0.0
}

/// Is a point of the screen on an element, and on a part of it that is not cut off?
fn on(dom: &Dom, e: usize, p: Vec2) -> bool {
    let el = &dom.els[e];
    let s = &el.style;
    if !el.shown || !s.is(VISIBILITY, "visible") || !near(el, p) {
        return false;
    }
    let Some(q) = el.to_local(p) else { return false };
    let hit = match (&el.rings, dom.up(e, |x| x.tag == "svg")) {
        (Some(rings), Some(svg)) => {
            let to = view(dom, svg);
            let q = to.inverse().transform_point2(q);
            // Thin lines are easier to hit than to see.
            let room = 4.0 / to.matrix2.x_axis.length().max(1e-3);
            !s.is(FILL, "none") && el.tag != "line" && svg::filled(&rings.0, s.is(FILL_RULE, "evenodd")).has(q)
                || !s.is(STROKE, "none") && Shape { stroke: s[LINE_WIDTH].len(0.0).max(2.0 * room), ..svg::stroked(&rings.0, 1.0, svg::Cap::Round, &[], 0.0) }.has(q)
        }
        _ => el.tag != "g" && inside(el.rect, radii(s, el.rect), q),
    };
    hit && cuts(dom, e, false).into_iter().all(|c| {
        let at = &dom.els[c / 2];
        let Some(q) = at.to_local(p) else { return false };
        if c % 2 == 1 {
            return clip_path(at).is_none_or(|c| c.has(q));
        }
        let (_, r, rad) = clip_box(dom, c / 2);
        inside(r, rad, q)
    })
}
/// A quick test before the exact one.
fn near(el: &El, p: Vec2) -> bool {
    let b = crate::inspect::bounds(el);
    let d = if el.rings.is_some() { 40.0 } else { 0.5 };
    el.proj.is_some() || p.x >= b.x - d && p.y >= b.y - d && p.x <= b.x + b.w + d && p.y <= b.y + b.h + d
}

/// Does an element keep the pointer from what is behind it?
fn takes_pointer(dom: &Dom, e: usize) -> bool {
    let el = &dom.els[e];
    let s = &el.style;
    match s.kw(POINTER_EVENTS) {
        "none" => false,
        "auto" => true,
        // Layout containers and bare text let the pointer through to the game.
        _ => {
            el.interactive() || matches!(el.tag, "label" | "img") || el.scroll_max != Vec2::ZERO || el.attr("title").is_some_and(|t| !t.is_empty())
                || dom.up(e, |x| x.interactive() || x.drag().is_some()).is_some()
                || !html::is_shape(el.tag) && (s.color(BACKGROUND_COLOR).w > 0.0 || !s[BACKGROUND_IMAGE].items().is_empty() || s.borders() != [0.0; 4])
        }
    }
}

/// Topmost element at a point that takes part in pointer input, given the paint order.
pub fn hit(dom: &Dom, order: &[usize], p: Vec2, all: bool) -> Option<usize> {
    order.iter().rev().copied().find(|&e| (all || takes_pointer(dom, e)) && on(dom, e, p))
}

/// Where the dragged element would be dropped: the topmost element that takes it, unless
/// something in front covers that.
pub fn zone(dom: &Dom, order: &[usize], p: Vec2, dragged: usize) -> Option<usize> {
    for &e in order.iter().rev().filter(|e| !dom.within(**e, dragged)) {
        let ready = dom.els[e].attr("data-drop").is_some();
        if (ready || takes_pointer(dom, e)) && on(dom, e, p) {
            if let Some(z) = std::iter::successors(Some(e), |x| dom.els[*x].parent).find(|z| dom.takes(*z, dragged)) {
                return Some(z);
            }
            if takes_pointer(dom, e) && e != 0 {
                return None;
            }
        }
    }
    None
}
