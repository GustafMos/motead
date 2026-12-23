//! Roofs of single tiles over boards and rafters.

use crate::glb::{LookId, Scene};
use crate::maths::*;
use crate::mesh::*;
use crate::paint::lin;

const WIDE: f32 = 0.235;
const COURSE: f32 = 0.205;

/// One flat side: eaves from `e0` to `e1`, left to right seen from outside, and the ridge above.
pub struct Slope<'a> {
    pub e0: Vec3,
    pub e1: Vec3,
    pub r0: Vec3,
    pub r1: Vec3,
    pub seed: u32,
    pub sag: f32,
    pub moss: f32,
    /// Part of the tiles that are missing one by one.
    pub loss: f32,
    pub tones: &'a [&'a str; 5],
    pub holes: usize,
    /// Nothing stands here.
    pub gone: &'a dyn Fn(Vec3) -> bool,
    pub clay: LookId,
    pub wood: LookId,
}

/// A tile with a round tail: x across, y up the roof, z away from it.
fn tile() -> Mesh {
    let (w, l, t) = (0.226, 0.36, 0.02);
    let mut edge: Vec<(f32, f32)> = (0..=5).map(|i| { let a = PI + PI * i as f32 / 5.0; (w / 2.0 * cos(a), 0.07 * sin(a) + 0.07) }).collect();
    edge.extend([(w / 2.0, l), (-w / 2.0, l)]);
    let mut p: Vec<Vec3> = edge.iter().map(|&(x, y)| vec3(x, y, t)).collect();
    p.extend(edge[..6].iter().map(|&(x, y)| vec3(x, y, 0.0)));
    let mut f = vec![(0..8).collect::<Vec<_>>()];
    f.extend((0..5).map(|i| vec![i + 8, i + 9, i + 1, i]));
    Mesh::new(&p, &f, 25.0)
}

impl Slope<'_> {
    pub fn build(&self, s: &mut Scene, parent: usize) {
        let mut rng = Rng::new(self.seed, 300);
        let (e, long) = (self.e0, (self.e1 - self.e0).length());
        let x = (self.e1 - e) / long;
        let q = self.r0 - e;
        let y = q - x * q.dot(x);
        let high = y.length();
        let y = y / high;
        let n = x.cross(y);
        let (a0, a1) = (q.dot(x), (self.r1 - e).dot(x));
        let (lump, grow) = (Noise::new(4.0, self.seed + 5, 3), Noise::new(1.6, self.seed + 6, 3));
        let at = |u: f32, t: f32, up: f32| {
            let (i, j) = ((u / long).clamp(0.0, 1.0), (t / high).clamp(0.0, 1.0));
            e + x * u + y * t + n * up - Vec3::Y * (self.sag * sin(PI * i) * sin(PI * (j * 0.85 + 0.15)) + (lump.at(u, t) - 0.5) * self.sag * 0.4)
        };
        let ends = |t: f32| (a0 * t / high, long + (a1 - long) * t / high);
        let holes: Vec<Vec3> = (0..self.holes).map(|_| { let t = rng.range(0.15, 0.8) * high; let (l, h) = ends(t); vec3(rng.range(l + 0.8, (h - 0.8).max(l + 0.9)), t, rng.range(0.3, 0.8)) }).collect();
        let ragged = Noise::new(0.5, self.seed + 8, 2);
        let hole = |u: f32, t: f32, more: f32| holes.iter().any(|h| { let (a, b) = (u - h.x, t - h.y); (a * a + b * b).sqrt() < h.z * (0.7 + 0.6 * ragged.at(u, t)) + more });

        let mut row = 0;
        while (row as f32) * COURSE < high {
            let t = row as f32 * COURSE;
            let (lo, hi) = ends(t);
            let mut k = (lo / WIDE).floor() as i32;
            while (k as f32) * WIDE < hi + WIDE {
                let u = k as f32 * WIDE + if row % 2 == 1 { WIDE / 2.0 } else { 0.0 };
                k += 1;
                let p = at(u, t, 0.045);
                if u < lo - 0.02 || u > hi + 0.02 || rng.chance(self.loss) || hole(u, t, 0.0) || (self.gone)(p) {
                    continue;
                }
                let slip = rng.chance(self.loss.min(0.03));
                let turn = spin(Vec3::X, -0.06 + rng.about(0.015)) * spin(Vec3::Z, rng.about(0.02) + if slip { rng.about(0.3) } else { 0.0 }) * spin(Vec3::Y, rng.about(0.02));
                let m = frame(p, x, y, n) * Mat4::from_quat(turn) * shift(0.0, if slip { -0.07 } else { -0.012 * rng.unit() }, 0.0);
                let moss = self.moss * step(0.5, 0.85, grow.at(u, t) + 0.18 * (0.8 - t / high));
                let green = if moss < 0.15 { 0 } else if moss < 0.45 { 1 } else { 2 };
                let tone = rng.below(5);
                let mesh = s.shared(&format!("tile-{tone}-{green}"), self.clay, || {
                    let c = lin(self.tones[tone]).lerp(lin("#3f4d24"), [0.0, 0.45, 0.8][green]);
                    tile().color(c)
                });
                s.node("tile", Some(parent), m, Some(mesh));
            }
            row += 1;
        }

        // Boards under the tiles, open where the roof is.
        let (nu, nt) = ((long / 0.4).ceil() as usize, (high / 0.4).ceil() as usize);
        let mut p = vec![];
        for j in 0..=nt {
            let t = high * j as f32 / nt as f32;
            let (lo, hi) = ends(t);
            p.extend((0..=nu).map(|i| at(lo + (hi - lo) * i as f32 / nu as f32, t, -0.02)));
        }
        let mut f = vec![];
        for j in 0..nt {
            for i in 0..nu {
                let k = j * (nu + 1) + i;
                let c = (p[k] + p[k + nu + 2]) / 2.0;
                if !hole((c - e).dot(x), (c - e).dot(y), 0.05) && !(self.gone)(c) {
                    f.push(vec![k, k + 1, k + nu + 2, k + nu + 1]);
                }
            }
        }
        let mut deck = Mesh::new(&p, &f, 60.0);
        // The same boards seen from inside.
        f.iter_mut().for_each(|q| q.reverse());
        p.iter_mut().for_each(|p| *p -= n * 0.03);
        deck.add(Mesh::new(&p, &f, 60.0));
        let deck = s.mesh("boards", vec![(deck.color(lin("#4a3c2e")), self.wood)]);
        s.node("boards", Some(parent), Mat4::IDENTITY, Some(deck));

        // Rafters show in holes and broken ends only.
        let mut u = 0.35;
        while u < long {
            let top = if u < a0 { high * u / a0 } else if u > a1 { high * (long - u) / (long - a1) } else { high };
            let steps = (top / 0.4).ceil() as usize;
            let point = |i: usize| top * i as f32 / steps.max(1) as f32;
            let see = (0..=steps).any(|i| hole(u, point(i), 0.4) || (self.gone)(at(u, point(i), 0.0)));
            let stands = (0..=steps).filter(|&i| !(self.gone)(at(u, point(i), 0.0))).count();
            if see && top > 0.5 && stands * 3 > steps {
                // It reaches a little into the open.
                let last = (0..=steps).rev().find(|&i| !(self.gone)(at(u, point(i), 0.0))).unwrap_or(0);
                let first = (0..=steps).find(|&i| !(self.gone)(at(u, point(i), 0.0))).unwrap_or(0);
                let reach = |i: usize, by: f32| (point(i) + by).clamp(0.0, top);
                let (a, b) = (at(u, reach(first, -rng.range(0.0, 1.0)), -0.13), at(u, reach(last, rng.range(0.0, 1.0)), -0.13));
                let m = s.mesh("rafter", vec![(beam(a, b, 0.11, 0.15).color(lin("#7a6146") * rng.range(0.8, 1.2)), self.wood)]);
                s.node("rafter", Some(parent), Mat4::IDENTITY, Some(m));
            }
            u += 0.75;
        }
    }
}

/// Half-round tiles along a ridge or a hip.
#[allow(clippy::too_many_arguments)]
pub fn caps(s: &mut Scene, parent: usize, clay: LookId, tones: &[&str; 5], a: Vec3, b: Vec3, sag: f32, seed: u32, loss: f32, gone: &dyn Fn(Vec3) -> bool) {
    let mut rng = Rng::new(seed, 310);
    let (d, long) = ((b - a).normalize(), (b - a).length());
    let side = d.cross(Vec3::Y).normalize();
    let up = side.cross(d);
    let count = (long / 0.34).ceil() as usize;
    for i in 0..count {
        let p = a + d * (long * i as f32 / count as f32) + Vec3::Y * (0.02 - sag * sin(PI * i as f32 / count as f32));
        if rng.chance(loss) || gone(p) {
            continue;
        }
        let tone = rng.below(5);
        let m = s.shared(&format!("ridge-{tone}"), clay, || {
            // x to the side, y up, -z along the ridge.
            let mut p = vec![];
            for (r, z) in [(0.135, 0.0), (0.115, -0.40)] {
                p.extend((0..8).map(|k| { let a = -0.15 + (PI + 0.3) * k as f32 / 7.0; vec3(r * cos(a), r * 0.85 * sin(a), z) }));
            }
            let mut f: Vec<Vec<usize>> = (0..7).map(|k| vec![k, k + 8, k + 9, k + 1]).collect();
            f.push((0..8).collect());
            f.push((8..16).rev().collect());
            // Open below, but still right for the sense of its faces.
            Mesh::closed(&p, f, 60.0).color(lin(tones[tone]))
        });
        let turn = spin(Vec3::Y, rng.about(0.025)) * spin(Vec3::X, -0.035 + rng.about(0.012));
        s.node("ridge", Some(parent), frame(p, side, up, -d) * Mat4::from_quat(turn), Some(m));
    }
}
