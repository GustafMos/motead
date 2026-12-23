//! The skin over a shape: few triangles, bones, and a sheet of pictures cut from its sides.

use super::form::*;
use super::shape::*;
use crate::maths::*;
use crate::{net, simplify::simplify};

#[derive(Default)]
pub struct Skin {
    pub p: Vec<Vec3>,
    pub n: Vec<Vec3>,
    pub pull: Vec<Pull>,
    pub tris: Vec<[u32; 3]>,
}

/// Fine first, then only the triangles that the shape needs. The right half mirrors the left one.
pub fn skin(s: &Shape, step: f32, most: usize) -> Skin {
    let body = &s.body;
    let lo = body.lofts.iter().fold(Vec3::MAX, |b, l| b.min(l.low())) - step * 2.0;
    let hi = body.lofts.iter().fold(Vec3::MIN, |b, l| b.max(l.high())) + step * 2.0;
    let lo = vec3(-2.5 * step, lo.y.max(-2.0 * step), lo.z);
    let net::Surface { points: mut p, quads, .. } = net::surface(lo, hi, step, |q| body.d(q));
    let inside = |i: &u32| p[*i as usize].x > -step * 0.6;
    let mut tris = net::cut(&p, &quads.into_iter().filter(|q| q.iter().all(inside)).collect::<Vec<_>>());
    for q in &mut p {
        if q.x < step * 0.6 {
            q.x = 0.0;
        }
        // Exactly on the skin, so that nothing wobbles.
        for _ in 0..2 {
            let n = body.normal(*q);
            let to = *q - n * body.d(*q).clamp(-step, step);
            *q = if q.x == 0.0 { vec3(0.0, to.y, to.z) } else { to.max(vec3(0.0, f32::MIN, f32::MIN)) };
        }
    }
    let joints: Vec<(Vec3, f32)> = s.chains.iter().filter(|c| matches!(c.part, Part::Fore | Part::Hind)).flat_map(|c| c.points[2..].iter().map(|&p| (p, 0.05))).collect();
    let care: Vec<f32> = p.iter().map(|&q| {
        let eye = step_near(q, s.eye.at, s.eye.r * 2.2);
        let h = s.head.local(q);
        let face = if h.z > -0.05 && h.z < 0.6 && h.y.abs() < 0.2 && h.x < 0.2 { 5.0 } else { 1.0 };
        let joint = joints.iter().map(|j| step_near(q, j.0, j.1 * 1.6)).fold(0.0, f32::max);
        // With few triangles the outline comes first.
        powf(face + 14.0 * eye + 7.0 * joint, (most as f32 / 3000.0).clamp(0.3, 1.0))
    }).collect();
    simplify(&p, &vec![Vec3::ZERO; p.len()], &care, &mut tris, most / 2);

    let mut out = Skin::default();
    let mut place = vec![(u32::MAX, u32::MAX); p.len()];
    for t in &tris {
        for &i in t {
            if place[i as usize].0 != u32::MAX { continue }
            let q = p[i as usize];
            let (n, w) = (body.normal(q), pulls(s, q));
            let me = out.p.len() as u32;
            out.p.push(q);
            let middle = q.x == 0.0;
            out.n.push(if middle { vec3(0.0, n.y, n.z).normalize_or(Vec3::Y) } else { n });
            out.pull.push(w);
            if !middle {
                out.p.push(vec3(-q.x, q.y, q.z));
                out.n.push(vec3(-n.x, n.y, n.z));
                out.pull.push((w.0.map(|b| s.other(b)), w.1));
            }
            place[i as usize] = (me, me + !middle as u32);
        }
    }
    for t in &tris {
        let t = t.map(|i| place[i as usize]);
        out.tris.push(t.map(|i| i.0));
        out.tris.push([t[0].1, t[2].1, t[1].1]);
    }
    out
}

fn step_near(q: Vec3, at: Vec3, r: f32) -> f32 { step(r, r * 0.6, (q - at).length()) }

impl Shape {
    /// The bone on the other side.
    pub fn other(&self, b: u8) -> u8 {
        let name = &self.bones[b as usize].name;
        let Some(rest) = name.strip_prefix("Left") else { return b };
        self.bones.iter().position(|b| b.name.strip_prefix("Right") == Some(rest)).map_or(b, |i| i as u8)
    }
}

/// A point goes with the forms that it lies on, and with the bones next to its place on their curves.
pub fn pulls(s: &Shape, q: Vec3) -> Pull {
    let mut w = vec![0.0f32; s.bones.len()];
    let hits: Vec<(Hit, Part)> = s.body.lofts.iter().map(|l| (l.hit(q), l.part)).collect();
    let near = hits.iter().map(|h| h.0.d).fold(f32::MAX, f32::min);
    for (h, part) in hits {
        let soft = if matches!(part, Part::Head | Part::Jaw | Part::Ear) { 0.006 } else { s.flesh };
        let share = exp(-(h.d - near) / soft);
        if share < 0.02 { continue }
        let c = s.chains.iter().find(|c| c.part == part).expect("every part has bones");
        // Legs meet the trunk in the middle of the point, bones of the neck in the middle of the neck.
        let n = c.bones.len();
        let (mut best, mut at) = (f32::MAX, (0, 0.0));
        for i in 0..n {
            let (a, d) = (c.points[i], c.points[i + 1] - c.points[i]);
            let t = ((h.on - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            let far = (h.on - a - d * t).length_squared();
            if far < best { (best, at) = (far, (i, t)) }
        }
        let (i, t) = at;
        let long = (c.points[i + 1] - c.points[i]).length();
        let blend = |near: usize| {
            let other = (c.points[near + 1] - c.points[near]).length();
            let r = match part { Part::Hind => s.fold, Part::Fore => 0.05, Part::Trunk => 0.16, Part::Neck => 0.10, _ => 0.06 };
            (long.min(other) * 0.5).min(r)
        };
        let (mut before, mut after) = (0.0, 0.0);
        if i > 0 { before = 0.5 * step(1.0, 0.0, t * long / blend(i - 1)) }
        if i + 1 < n { after = 0.5 * step(1.0, 0.0, (1.0 - t) * long / blend(i + 1)) }
        if i > 0 { w[c.bones[i - 1]] += share * before }
        if i + 1 < n { w[c.bones[i + 1]] += share * after }
        w[c.bones[i]] += share * (1.0 - before - after);
    }
    let mut all: Vec<(f32, usize)> = w.into_iter().enumerate().map(|(i, w)| (w, i)).filter(|w| w.0 > 0.0).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    all.truncate(4);
    let sum: f32 = all.iter().map(|w| w.0).sum();
    let get = |i: usize| all.get(i).copied().unwrap_or((0.0, 0));
    (std::array::from_fn(|i| get(i).1 as u8), std::array::from_fn(|i| get(i).0 / sum))
}
