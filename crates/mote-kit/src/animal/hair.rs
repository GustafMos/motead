//! Mane, forelock and tail of horses: solid masses with a few broad locks, as people wear their hair.

use super::coat::cloud;
use super::form::{Loft, Part, Ring, Tint};
use super::shape::{Pull, Shape};
use super::skin::pulls;
use crate::maths::*;
use crate::{net, simplify::simplify};

#[derive(Default)]
pub struct Hair {
    pub p: Vec<Vec3>,
    pub n: Vec<Vec3>,
    /// Brightness, 1 = the color of the mane.
    pub tone: Vec<f32>,
    pub pull: Vec<Pull>,
    pub tris: Vec<[u32; 3]>,
}

/// Brightest streak.
pub const BRIGHT: f32 = 1.45;

/// Locks side by side: how far into one, -1..1, and its number.
fn lock(v: f32, wide: f32) -> (f32, i32) { let i = (v / wide).floor(); ((v / wide - i) * 2.0 - 1.0, i as i32) }

impl Hair {
    fn mass(&mut self, lo: Vec3, hi: Vec3, step: f32, most: usize, seed: u32, f: impl Fn(Vec3) -> f32 + Sync, pull: impl Fn(Vec3) -> Pull) {
        let net::Surface { points: p, quads, .. } = net::surface(lo, hi, step, &f);
        let mut tris = net::cut(&p, &quads);
        // Over more than a grid step, so that light runs calmly over a lock.
        let e = step * 0.9;
        let normal = |q: Vec3| vec3(f(q + Vec3::X * e) - f(q - Vec3::X * e), f(q + Vec3::Y * e) - f(q - Vec3::Y * e), f(q + Vec3::Z * e) - f(q - Vec3::Z * e)).normalize_or(Vec3::Y);
        simplify(&p, &vec![Vec3::ZERO; p.len()], &vec![1.0; p.len()], &mut tris, most);
        let mut place = vec![u32::MAX; p.len()];
        for t in tris {
            self.tris.push(t.map(|i| {
                let i = i as usize;
                if place[i] == u32::MAX {
                    place[i] = self.p.len() as u32;
                    let (q, n) = (p[i], normal(p[i]));
                    let streak = cloud(vec3(q.x * 14.0, q.y * 3.5, (q.z + q.y * 0.25) * 26.0) + 50.0, seed + 18);
                    let open = [0.02f32, 0.05].iter().map(|&r| (f(q + n * r) / r).clamp(0.0, 1.0)).sum::<f32>() / 2.0;
                    self.p.push(q);
                    self.n.push(n);
                    self.tone.push((0.62 + 0.76 * streak) * (0.5 + 0.5 * open));
                    self.pull.push(pull(q));
                }
                place[i]
            }));
        }
    }
}

/// `long` is how far the mane falls, `most` the number of triangles.
pub fn hair(s: &Shape, seed: u32, long: f32, thin: bool, most: usize) -> Hair {
    let mut h = Hair::default();
    let mut rng = Rng::new(seed, 501);
    let body = &s.body;
    let foal = long < 0.1;
    // Falls to one side.
    let side: f32 = if rng.chance(0.5) { 1.0 } else { -1.0 };
    let crest = &s.crest;
    let n = crest.len() - 1;
    // Place along the crest 0..1, in metres, and how far below it.
    let whole: f32 = crest.windows(2).map(|w| w[0].distance(w[1])).sum();
    let at = |q: Vec3| {
        let (mut best, mut out, mut before) = (f32::MAX, (0.0, 0.0), 0.0);
        for w in crest.windows(2) {
            let (a, d) = (w[0], w[1] - w[0]);
            let d = vec3(0.0, d.y, d.z);
            let v = vec3(0.0, q.y - a.y, q.z - a.z);
            let t = (v.dot(d) / d.length_squared()).clamp(0.0, 1.0);
            let far = (v - d * t).length();
            if far < best { (best, out) = (far, (before + t * d.length(), far)) }
            before += d.length();
        }
        (out.0 / whole, out.0, out.1)
    };
    let grid = if most < 300 { 0.010 } else { 0.0075 };
    let mane = |q: Vec3| {
        let near = body.d(q);
        if near > 0.07 { return near - 0.04 }
        let (t, along, down) = at(q);
        // Locks lean backwards as they fall.
        let (v, i) = lock(along + down * 0.30, if foal { 0.05 } else { 0.062 });
        let r = |k: u32| hash(i, 7, seed + 510 + k);
        let gone = if thin && r(3) < 0.45 { 0.35 } else { 1.0 };
        let len = long * (0.86 + 0.28 * r(1)) * gone * (1.0 - 0.16 * v * v) * step(0.10, 0.36, t);
        let fall = (down / len.max(0.01)).min(1.5);
        let thick = (if foal { 0.030 } else { 0.028 }) * (0.66 + 0.34 * (1.0 - v * v).max(0.0).sqrt()) * (1.0 - 0.55 * fall * fall).max(0.1) * step(0.08, 0.30, t) * (0.85 + 0.3 * r(2));
        let other = -q.x * side - if foal { 0.03 } else { 0.012 };
        (near - thick).max((down - len) * 0.8).max(other).max((0.10 - t) * whole)
    };
    let (lo, hi) = crest.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &c| (a.min(c), b.max(c)));
    let reach = vec3(0.15, long * 1.3 + 0.03, 0.10);
    if n > 0 {
        h.mass(lo - reach, hi + vec3(0.15, 0.06, 0.08), grid, most * 48 / 100, seed, mane, |q| pulls(s, vec3(q.x.abs(), q.y, q.z)));
    }
    // Forelock between the ears.
    if most > 250 {
        let len = long * 0.95;
        let f = |q: Vec3| {
            let v = s.head.local(q);
            let k = ((v.z + 0.02) / len).clamp(0.0, 1.0);
            let wide = 0.036 * (1.0 - 0.75 * k * k);
            let u = ((v.x + 0.012 * side * k) / wide).abs();
            let thick = 0.020 * (1.0 - u * u * 0.6).max(0.1) * (1.0 - 0.5 * k) * (0.8 + 0.4 * cloud(vec3(v.x * 60.0, 0.5, v.z * 6.0) + 9.0, seed + 520));
            (body.d(q) - thick).max((u - 1.0) * wide * 0.7).max(v.z + 0.02 - len).max(-0.035 - v.z).max(-v.y)
        };
        let (a, b) = (s.head.place(-0.05, 0.05, 0.0), s.head.place(len, 0.05, 0.0));
        let head = s.bone("Head");
        h.mass(a.min(b) - 0.07, a.max(b) + 0.07, 0.006, most * 10 / 100, seed + 1, f, |_| ([head, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
    }
    // Tail: one heavy mass around the dock, parted into locks towards its end.
    let dock = s.tail.len() - 1;
    let end = s.back * if foal { 0.52 } else { rng.range(0.22, 0.32) };
    let (from, turn) = (s.tail[2], s.tail[dock]);
    let full = if thin { 0.62 } else if foal { 0.6 } else { 1.0 };
    let line = [from, s.tail[(2 + dock) / 2], turn, vec3(0.0, turn.y + (end - turn.y) * 0.4, turn.z - 0.012), vec3(0.0, turn.y + (end - turn.y) * 0.75, turn.z + 0.004), vec3(0.0, end, turn.z + 0.022)];
    let mut fat = [0.026f32, 0.040, 0.052, 0.064, 0.054, 0.012];
    for f in &mut fat[1..] { *f *= full }
    let rings: Vec<Ring> = line.iter().zip(fat).map(|(&at, r)| Ring { at, up: r, down: r, wide: r * 0.85, egg: 0.0 }).collect();
    let loft = Loft::new(Part::Tail, Tint::Coat, 0.02, Vec3::X, &rings);
    let f = |q: Vec3| {
        let far = loft.far(q);
        if far > 0.05 { return far }
        let hit = loft.hit(q);
        let v = q - hit.on;
        // Eight locks around it.
        let a = libm::atan2f(v.x, v.z) + 0.7 * hit.t + hash(1, 2, seed + 530);
        let (u, i) = lock(a + 4.0, TAU / 7.0);
        let r = hash(i.rem_euclid(7), 3, seed + 531);
        hit.d + (0.006 + 0.012 * hit.t) * (u * u - 0.4) + 0.05 * (r - 0.3) * step(0.72, 1.0, hit.t) + 0.006 * (cloud(vec3(q.x * 30.0, q.y * 5.0, q.z * 30.0) + 20.0, seed + 532) - 0.5)
    };
    h.mass(loft.low() - 0.03, loft.high() + 0.03, grid, most * 42 / 100, seed + 2, f, |q| s.tail_pull(q));
    h
}
