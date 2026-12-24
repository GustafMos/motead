//! Soft forms along curves: what muscles, legs and heads are made of.
//!
//! Every form is a [`Loft`]: a curve with an egg-shaped section at each station. All forms of a [`Body`] flow
//! together, and the left half is made only (x >= 0), the right one is its mirror image.

use crate::maths::*;

/// A station: place, size towards the front or top, towards the back or below, to each side.
#[derive(Clone, Copy)]
pub struct Ring {
    pub at: Vec3,
    pub up: f32,
    pub down: f32,
    pub wide: f32,
    /// Above 0 the top is wider than the bottom.
    pub egg: f32,
}

pub fn ring(z: f32, y: f32, x: f32, up: f32, down: f32, wide: f32) -> Ring { Ring { at: vec3(x, y, z), up, down, wide, egg: 0.0 } }

/// What the skin of a form is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tint { Coat, Nose, Hoof, Ear }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part { Trunk, Neck, Head, Jaw, Ear, Fore, Hind, Tail }

pub struct Loft {
    rings: Vec<Ring>,
    /// Sideways and forwards at each station.
    axes: Vec<(Vec3, Vec3)>,
    lo: Vec3,
    hi: Vec3,
    /// How softly it flows into the others.
    pub soft: f32,
    /// Roundness of the ends, 1 = like a ball.
    cap: f32,
    pub part: Part,
    pub tint: Tint,
}

/// The nearest place on a form.
#[derive(Clone, Copy)]
pub struct Hit {
    pub d: f32,
    /// Its place on the curve.
    pub on: Vec3,
    /// 0 at the first station .. 1 at the last.
    pub t: f32,
    /// -1 at the back or below .. 1 at the front or top.
    pub side: f32,
}

const FINE: usize = 5;

impl Loft {
    /// `side` is the direction of `wide`.
    pub fn new(part: Part, tint: Tint, soft: f32, side: Vec3, stations: &[Ring]) -> Loft {
        let n = stations.len();
        let get = |i: isize| stations[i.clamp(0, n as isize - 1) as usize];
        let mut rings = vec![];
        for i in 0..n - 1 {
            for k in 0..FINE {
                let t = k as f32 / FINE as f32;
                let [a, b, c, d] = [-1, 0, 1, 2].map(|o| get(i as isize + o));
                // Catmull and Rom's curve, for the place and every size.
                let f = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
                let size = |g: fn(&Ring) -> f32| f(g(&a), g(&b), g(&c), g(&d)).max(1e-3);
                rings.push(Ring {
                    at: vec3(f(a.at.x, b.at.x, c.at.x, d.at.x), f(a.at.y, b.at.y, c.at.y, d.at.y), f(a.at.z, b.at.z, c.at.z, d.at.z)),
                    up: size(|r| r.up), down: size(|r| r.down), wide: size(|r| r.wide), egg: f(a.egg, b.egg, c.egg, d.egg),
                });
            }
        }
        rings.push(stations[n - 1]);
        let m = rings.len();
        let axes = (0..m).map(|i| {
            let along = (rings[(i + 1).min(m - 1)].at - rings[i.max(1) - 1].at).normalize_or(Vec3::Z);
            let s = (side - along * side.dot(along)).normalize_or(Vec3::X);
            (s, along.cross(s))
        }).collect();
        let r = |r: &Ring| Vec3::splat(r.up.max(r.down).max(r.wide * (1.0 + r.egg.abs())));
        let lo = rings.iter().fold(Vec3::MAX, |b, x| b.min(x.at - r(x)));
        let hi = rings.iter().fold(Vec3::MIN, |b, x| b.max(x.at + r(x)));
        Loft { rings, axes, lo, hi, soft, cap: 1.0, part, tint }
    }
    pub fn cap(mut self, cap: f32) -> Loft { self.cap = cap; self }


    pub fn low(&self) -> Vec3 { self.lo }
    /// The lowest point of a form that lies along the body.
    pub fn bottom(&self) -> f32 { self.rings.iter().map(|r| r.at.y - r.down).fold(f32::MAX, f32::min) }
    /// How far it reaches to the side above a height.
    pub fn side(&self, above: f32) -> f32 { self.rings.iter().filter(|r| r.at.y > above).map(|r| r.at.x.abs() + r.wide).fold(0.0, f32::max) }
    pub fn high(&self) -> Vec3 { self.hi }

    /// Distance to the box around it: never more than the real one.
    pub fn far(&self, q: Vec3) -> f32 { (self.lo - q).max(q - self.hi).max(Vec3::ZERO).length() }

    pub fn hit(&self, q: Vec3) -> Hit {
        let (mut best, mut at) = (f32::MAX, (0, 0.0));
        for i in 0..self.rings.len() - 1 {
            let (a, b) = (self.rings[i].at, self.rings[i + 1].at);
            let d = b - a;
            let t = ((q - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            let far = (q - a - d * t).length_squared();
            if far < best {
                (best, at) = (far, (i, t));
            }
        }
        let (i, t) = at;
        let (a, b) = (&self.rings[i], &self.rings[i + 1]);
        let mix = |x: f32, y: f32| x + (y - x) * t;
        let on = a.at.lerp(b.at, t);
        let (s, n) = (self.axes[i].0.lerp(self.axes[i + 1].0, t), self.axes[i].1.lerp(self.axes[i + 1].1, t));
        let v = q - on;
        let (x, y) = (v.dot(s), v.dot(n));
        let over = (v - s * x - n * y).length();
        let tall = if y > 0.0 { mix(a.up, b.up) } else { mix(a.down, b.down) };
        let wide = mix(a.wide, b.wide) * (1.0 + mix(a.egg, b.egg) * (y / tall).clamp(-1.0, 1.0));
        let end = tall.min(wide) * self.cap;
        let g = ((x / wide) * (x / wide) + (y / tall) * (y / tall) + (over / end) * (over / end)).sqrt();
        let (p, q, r) = (x / (wide * wide), y / (tall * tall), over / (end * end));
        let d = if g < 1e-3 { -tall.min(wide) } else { g * (g - 1.0) / (p * p + q * q + r * r).sqrt() };
        Hit { d, on, t: (i as f32 + t) / (self.rings.len() - 1) as f32, side: (y / tall).clamp(-1.0, 1.0) }
    }
}

/// An egg that is taken away (nostrils, the gap between the eyelids).
pub struct Hole {
    pub at: Vec3,
    pub axes: [Vec3; 3],
    pub size: Vec3,
    pub soft: f32,
}

impl Hole {
    pub fn d(&self, q: Vec3) -> f32 {
        let v = q - self.at;
        let v = vec3(v.dot(self.axes[0]), v.dot(self.axes[1]), v.dot(self.axes[2]));
        let (a, b) = ((v / self.size).length(), (v / (self.size * self.size)).length());
        if a < 1e-3 { -self.size.min_element() } else { a * (a - 1.0) / b }
    }
}

/// Softly joined: less than both within `k` of each other.
pub fn joined(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[derive(Default)]
pub struct Body {
    pub lofts: Vec<Loft>,
    pub holes: Vec<Hole>,
    /// Hoofs and soles stand flat on the ground.
    pub ground: bool,
}

impl Body {
    /// Distance to the skin.
    pub fn d(&self, q: Vec3) -> f32 {
        let q = vec3(q.x.abs(), q.y, q.z);
        let mut d = f32::MAX;
        for l in &self.lofts {
            let far = l.far(q);
            // Too far to change anything.
            if far > 0.0 && far >= d + l.soft { continue }
            let e = l.hit(q).d;
            let e = if far > 0.0 { e.max(far) } else { e };
            d = if d == f32::MAX { e } else { joined(d, e, l.soft) };
        }
        for h in &self.holes {
            d = -joined(-d, h.d(q), h.soft);
        }
        if self.ground { d.max(-q.y) } else { d }
    }
    /// The forms that a point of the skin belongs to, nearest first: one for every part, with its share.
    pub fn parts(&self, q: Vec3) -> Vec<(&Loft, Hit, f32)> {
        let q = vec3(q.x.abs(), q.y, q.z);
        let mut all: Vec<(&Loft, Hit)> = self.lofts.iter().filter(|l| l.far(q) < 0.1).map(|l| (l, l.hit(q))).collect();
        all.sort_by(|a, b| a.1.d.total_cmp(&b.1.d));
        let near = all.first().map_or(0.0, |a| a.1.d);
        let mut out: Vec<(&Loft, Hit, f32)> = vec![];
        for (l, h) in all {
            // Paws, noses and ears have an edge, muscles flow into each other.
            let k = exp(-(h.d - near) / if matches!(l.part, Part::Ear | Part::Jaw | Part::Head) { 0.004 } else { 0.016 });
            if k > 0.05 && !out.iter().any(|o| o.0.part == l.part) { out.push((l, h, k)) }
        }
        let sum: f32 = out.iter().map(|o| o.2).sum();
        out.iter_mut().for_each(|o| o.2 /= sum);
        out
    }
    pub fn normal(&self, q: Vec3) -> Vec3 {
        let e = 0.0045;
        let f = |v: Vec3| self.d(q + v * e) - self.d(q - v * e);
        vec3(f(Vec3::X), f(Vec3::Y), f(Vec3::Z)).normalize_or(Vec3::Y)
    }
}
