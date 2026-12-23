//! Shapes of inline `<svg>` and of `clip-path`: path data to straight lines, and lines to strokes.

use crate::value::{parse_num, tokenize, Tok};
use mote_core::draw::Shape;
use mote_core::glam::{Affine2, Mat2, Vec2, Vec4};
use std::f32::consts::{PI, TAU};

/// One connected line, or the edge of an area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ring {
    pub points: Vec<Vec2>,
    pub closed: bool,
}

/// Points of one curve are limited, whatever its size.
const MOST: f32 = 64.0;

fn steps(length: f32, tolerance: f32) -> usize {
    (length / tolerance.max(1e-4)).sqrt().ceil().clamp(1.0, MOST) as usize
}

/// Numbers of an attribute such as `points` or `viewBox`.
pub fn numbers(s: &str) -> Vec<f32> {
    let mut r = Reader(s);
    std::iter::from_fn(|| r.number()).collect()
}

struct Reader<'a>(&'a str);

impl Reader<'_> {
    fn space(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\t', '\n', '\r', ',']);
    }
    fn number(&mut self) -> Option<f32> {
        self.space();
        let b = self.0.as_bytes();
        let mut i = matches!(b.first(), Some(b'+' | b'-')) as usize;
        let (mut dot, mut digits) = (false, false);
        while let Some(c) = b.get(i) {
            match c {
                b'0'..=b'9' => digits = true,
                b'.' if !dot => dot = true,
                b'e' | b'E' if digits && matches!(b.get(i + 1), Some(b'0'..=b'9' | b'-' | b'+')) => {
                    i += 2;
                    while matches!(b.get(i), Some(b'0'..=b'9')) {
                        i += 1;
                    }
                    break;
                }
                _ => break,
            }
            i += 1;
        }
        let n = self.0[..i].parse().ok().filter(|n: &f32| digits && n.is_finite())?;
        self.0 = &self.0[i..];
        Some(n)
    }
    /// Flags of an arc may be written without a space after them.
    fn flag(&mut self) -> Option<bool> {
        self.space();
        let f = match self.0.as_bytes().first()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.0 = &self.0[1..];
        Some(f)
    }
    fn point(&mut self) -> Option<Vec2> {
        Some(Vec2::new(self.number()?, self.number()?))
    }
}

/// Lines of path data. `tolerance` is how far they may be from the curve.
pub fn path(d: &str, tolerance: f32) -> Result<Vec<Ring>, String> {
    let mut out: Vec<Ring> = vec![];
    let mut r = Reader(d);
    let (mut at, mut start) = (Vec2::ZERO, Vec2::ZERO);
    // Control point of the last curve, for S and T.
    let mut ctrl: Option<(bool, Vec2)> = None;
    let mut cmd = ' ';
    loop {
        r.space();
        let Some(c) = r.0.chars().next() else { return Ok(out) };
        if c.is_ascii_alphabetic() {
            cmd = c;
            r.0 = &r.0[1..];
        } else if cmd == ' ' || matches!(cmd, 'Z' | 'z') {
            return Err(format!("path data `{}`: expected a command such as M or L", r.0.chars().take(12).collect::<String>()));
        }
        let rel = if cmd.is_ascii_lowercase() { at } else { Vec2::ZERO };
        let up = cmd.to_ascii_uppercase();
        let left = r.0;
        let done = (|| {
            if out.is_empty() && up != 'M' {
                return None;
            }
            // After a closed ring the next one starts where that one did.
            if up != 'M' && up != 'Z' && out.last().is_some_and(|r| r.closed) {
                out.push(Ring { points: vec![at], closed: false });
            }
            let mut next = None;
            match up {
                'M' => {
                    at = r.point()? + rel;
                    start = at;
                    out.push(Ring { points: vec![at], closed: false });
                    // More points after the first are lines.
                    cmd = if cmd == 'm' { 'l' } else { 'L' };
                }
                'L' => {
                    at = r.point()? + rel;
                    out.last_mut()?.points.push(at);
                }
                'H' => {
                    at.x = r.number()? + rel.x;
                    out.last_mut()?.points.push(at);
                }
                'V' => {
                    at.y = r.number()? + rel.y;
                    out.last_mut()?.points.push(at);
                }
                'C' | 'S' => {
                    let a = if up == 'C' { r.point()? + rel } else { ctrl.filter(|c| c.0).map_or(at, |c| at * 2.0 - c.1) };
                    let (b, to) = (r.point()? + rel, r.point()? + rel);
                    let n = steps(((a - at) - (b - a)).length().max(((b - a) - (to - b)).length()), tolerance * 1.3);
                    let points = &mut out.last_mut()?.points;
                    for i in 1..=n {
                        let (t, s) = (i as f32 / n as f32, 1.0 - i as f32 / n as f32);
                        points.push(if i == n { to } else { at * (s * s * s) + a * (3.0 * s * s * t) + b * (3.0 * s * t * t) + to * (t * t * t) });
                    }
                    (next, at) = (Some((true, b)), to);
                }
                'Q' | 'T' => {
                    let a = if up == 'Q' { r.point()? + rel } else { ctrl.filter(|c| !c.0).map_or(at, |c| at * 2.0 - c.1) };
                    let to = r.point()? + rel;
                    let n = steps(((a - at) - (to - a)).length(), tolerance * 4.0);
                    let points = &mut out.last_mut()?.points;
                    for i in 1..=n {
                        let (t, s) = (i as f32 / n as f32, 1.0 - i as f32 / n as f32);
                        points.push(if i == n { to } else { at * (s * s) + a * (2.0 * s * t) + to * (t * t) });
                    }
                    (next, at) = (Some((false, a)), to);
                }
                'A' => {
                    let (radius, turn, large, sweep, to) = (r.point()?, r.number()?, r.flag()?, r.flag()?, r.point()? + rel);
                    arc(&mut out.last_mut()?.points, at, radius.abs(), turn, large, sweep, to, tolerance);
                    at = to;
                }
                'Z' => {
                    out.last_mut()?.closed = true;
                    at = start;
                }
                _ => return None,
            }
            ctrl = next;
            Some(())
        })();
        if done.is_none() {
            return Err(match up {
                _ if out.is_empty() => "path data starts with M and a point".to_string(),
                'M' | 'L' | 'H' | 'V' | 'C' | 'S' | 'Q' | 'T' | 'A' | 'Z' => format!("path data: `{cmd}` misses a number at `{}`", left.trim().chars().take(12).collect::<String>()),
                _ => format!("path data has no command `{cmd}`; there are M L H V C S Q T A Z"),
            });
        }
    }
}

/// Arc as in SVG: through two points with given radii.
#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<Vec2>, from: Vec2, radius: Vec2, turn: f32, large: bool, sweep: bool, to: Vec2, tolerance: f32) {
    if radius.min_element() <= 0.0 || from == to {
        out.push(to);
        return;
    }
    let (s, c) = libm::sincosf(turn.to_radians());
    let rot = Mat2::from_cols(Vec2::new(c, s), Vec2::new(-s, c));
    let half = rot.transpose() * ((from - to) / 2.0);
    let grow = (half / radius).length_squared();
    let radius = if grow > 1.0 { radius * grow.sqrt() } else { radius };
    let (r2, h2) = (radius * radius, half * half);
    let k = ((r2.x * r2.y - r2.x * h2.y - r2.y * h2.x) / (r2.x * h2.y + r2.y * h2.x)).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let mid = Vec2::new(radius.x * half.y / radius.y, -radius.y * half.x / radius.x) * k;
    let center = rot * mid + (from + to) / 2.0;
    let angle = |v: Vec2| libm::atan2f(v.y, v.x);
    let a = angle((half - mid) / radius);
    let mut by = angle((-half - mid) / radius) - a;
    if sweep && by < 0.0 {
        by += TAU;
    } else if !sweep && by > 0.0 {
        by -= TAU;
    }
    let n = (steps(radius.max_element(), tolerance) as f32 * by.abs() / 2.8).ceil().max(1.0) as usize;
    for i in 1..=n {
        let (s, c) = libm::sincosf(a + by * i as f32 / n as f32);
        out.push(if i == n { to } else { center + rot * (Vec2::new(c, s) * radius) });
    }
}

pub fn ellipse(c: Vec2, r: Vec2, tolerance: f32) -> Ring {
    let n = (steps(r.max_element(), tolerance) as f32 * 2.3).ceil().max(8.0) as usize;
    Ring { points: (0..n).map(|i| { let (s, k) = libm::sincosf(i as f32 / n as f32 * TAU); c + Vec2::new(k, s) * r }).collect(), closed: true }
}

/// Rectangle with corner radii: top left, top right, bottom right, bottom left. Starts after the
/// top left corner and goes round clockwise.
pub fn rect(x: f32, y: f32, w: f32, h: f32, radii: [f32; 4], tolerance: f32) -> Ring {
    let corners = [(Vec2::new(x, y), PI), (Vec2::new(x + w, y), 1.5 * PI), (Vec2::new(x + w, y + h), 0.0), (Vec2::new(x, y + h), 0.5 * PI)];
    let inward = [Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0)];
    let mut points = vec![];
    for i in [1, 2, 3, 0] {
        let r = radii[i].min(w / 2.0).min(h / 2.0).max(0.0);
        let n = if r > 0.0 { steps(r, tolerance).max(2) } else { 0 };
        let c = corners[i].0 + inward[i] * r;
        points.extend((0..=n).map(|k| {
            let (s, co) = libm::sincosf(corners[i].1 + if n > 0 { k as f32 / n as f32 * PI / 2.0 } else { 0.0 });
            if n > 0 { c + Vec2::new(co, s) * r } else { corners[i].0 }
        }));
    }
    points.rotate_right(1);
    Ring { points, closed: true }
}

/// `translate(10, 20) rotate(45 5 5)` of a shape's `transform` attribute.
pub fn transform(s: &str) -> Result<Affine2, String> {
    let bad = || format!("transform `{s}`: write for example translate(10 20) rotate(45) scale(2)");
    let mut m = Affine2::IDENTITY;
    for t in tokenize(s)?.iter().filter(|t| **t != Tok::Delim(',')) {
        let Tok::Func(f, a) = t else { return Err(bad()) };
        let n: Vec<f32> = a.iter().filter(|t| **t != Tok::Delim(',')).map(parse_num).collect::<Result<_, _>>()?;
        let turn = |d: f32| {
            let (s, c) = libm::sincosf(d.to_radians());
            Affine2::from_mat2(Mat2::from_cols(Vec2::new(c, s), Vec2::new(-s, c)))
        };
        m *= match (f.as_str(), &n[..]) {
            ("translate", [x]) => Affine2::from_translation(Vec2::new(*x, 0.0)),
            ("translate", [x, y]) => Affine2::from_translation(Vec2::new(*x, *y)),
            ("scale", [k]) => Affine2::from_scale(Vec2::splat(*k)),
            ("scale", [x, y]) => Affine2::from_scale(Vec2::new(*x, *y)),
            ("rotate", [d]) => turn(*d),
            ("rotate", [d, x, y]) => Affine2::from_translation(Vec2::new(*x, *y)) * turn(*d) * Affine2::from_translation(-Vec2::new(*x, *y)),
            ("skewx", [d]) => Affine2::from_mat2(Mat2::from_cols(Vec2::X, Vec2::new(libm::tanf(d.to_radians()), 1.0))),
            ("skewy", [d]) => Affine2::from_mat2(Mat2::from_cols(Vec2::new(1.0, libm::tanf(d.to_radians())), Vec2::Y)),
            ("matrix", [a, b, c, d, e, f]) => Affine2::from_cols(Vec2::new(*a, *b), Vec2::new(*c, *d), Vec2::new(*e, *f)),
            _ => return Err(bad()),
        };
    }
    Ok(m)
}

/// Inside of rings; open ones are closed by a straight line.
pub fn filled(rings: &[Ring], even_odd: bool) -> Shape {
    let mut lines = vec![];
    for r in rings.iter().filter(|r| r.points.len() > 2) {
        for (i, a) in r.points.iter().enumerate() {
            let b = r.points[(i + 1) % r.points.len()];
            if *a != b {
                lines.push(Vec4::new(a.x, a.y, b.x, b.y));
            }
        }
    }
    Shape { lines, even_odd, ..Default::default() }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

/// Lines along rings, in pieces if there are dashes.
pub fn stroked(rings: &[Ring], width: f32, cap: Cap, dashes: &[f32], offset: f32) -> Shape {
    let mut s = Shape { stroke: width, ..Default::default() };
    let mut run = |points: &[Vec2], closed: bool| {
        let n = points.len();
        let lines: Vec<(Vec2, Vec2)> = (0..if closed { n } else { n.saturating_sub(1) }).map(|i| (points[i], points[(i + 1) % n])).filter(|l| l.0 != l.1).collect();
        if lines.is_empty() {
            // A dash without length is a dot, if the end is round.
            if cap == Cap::Round && n > 0 {
                s.lines.push(Vec4::new(points[0].x, points[0].y, points[0].x, points[0].y));
                s.flat.push([false; 2]);
            }
            return;
        }
        let last = lines.len() - 1;
        for (i, (mut a, mut b)) in lines.into_iter().enumerate() {
            let flat = |end: bool| end && !closed && cap != Cap::Round;
            let (first, last) = (flat(i == 0), flat(i == last));
            if cap == Cap::Square {
                let d = (b - a).normalize() * width / 2.0;
                (a, b) = (if first { a - d } else { a }, if last { b + d } else { b });
            }
            s.lines.push(Vec4::new(a.x, a.y, b.x, b.y));
            s.flat.push([first, last]);
        }
    };
    let total: f32 = dashes.iter().map(|d| d.max(0.0)).sum();
    for r in rings.iter().filter(|r| !r.points.is_empty()) {
        let length: f32 = r.points.windows(2).map(|w| w[0].distance(w[1])).sum();
        if total <= 1e-3 || length / total > 2000.0 {
            run(&r.points, r.closed);
            continue;
        }
        // An odd number of lengths is used twice, so that dashes and gaps alternate.
        let list: Vec<f32> = dashes.iter().chain(if dashes.len() % 2 == 1 { dashes } else { &[] }).map(|d| d.max(0.0)).collect();
        let mut left = offset.rem_euclid(list.iter().sum());
        let mut k = 0;
        while left >= list[k] {
            left -= list[k];
            k = (k + 1) % list.len();
        }
        let mut room = list[k] - left;
        let mut dash = if k % 2 == 0 { vec![r.points[0]] } else { vec![] };
        let ends = r.points.iter().skip(1).chain(r.closed.then_some(&r.points[0]));
        for (a, b) in r.points.iter().zip(ends) {
            let (len, dir) = (a.distance(*b), (*b - *a).normalize_or_zero());
            let mut at = 0.0;
            while len - at > room {
                at += room;
                let p = *a + dir * at;
                if k % 2 == 0 {
                    dash.push(p);
                    run(&dash, false);
                    dash.clear();
                } else {
                    dash = vec![p];
                }
                k = (k + 1) % list.len();
                room = list[k];
            }
            room -= len - at;
            if k % 2 == 0 {
                dash.push(*b);
            }
        }
        if dash.len() > 1 {
            run(&dash, false);
        }
    }
    s
}

pub fn moved(rings: &[Ring], m: Affine2) -> Vec<Ring> {
    rings.iter().map(|r| Ring { points: r.points.iter().map(|p| m.transform_point2(*p)).collect(), closed: r.closed }).collect()
}

/// Corners of the box around the points.
pub fn bounds(rings: &[Ring]) -> Option<(Vec2, Vec2)> {
    rings.iter().flat_map(|r| &r.points).fold(None, |b, p| Some(b.map_or((*p, *p), |(lo, hi): (Vec2, Vec2)| (lo.min(*p), hi.max(*p)))))
}
