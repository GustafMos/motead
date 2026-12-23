//! The shape that clothes have before they get a thickness: tubes that span the hollows of a body and hang straight.

use crate::maths::*;
use crate::near::Near;

/// A ring of the tube: its middle and the two directions that the angles count from.
#[derive(Clone, Copy)]
pub struct Ring {
    pub at: Vec3,
    pub side: Vec3,
    pub front: Vec3,
}

const WAYS: usize = 48;

/// Rings along a line of points, about `gap` apart.
pub fn rings(line: &[Vec3], front: Vec3, gap: f32) -> Vec<Ring> {
    let mut out = vec![];
    for (i, w) in line.windows(2).enumerate() {
        let n = ((w[1] - w[0]).length() / gap).ceil().max(1.0) as usize;
        for k in (if i == 0 { 0 } else { 1 })..=n {
            // Bends are shared between the rings on both sides of a corner.
            let way = |j: usize| line.windows(2).nth(j).map(|w| (w[1] - w[0]).normalize());
            let (mut along, t) = (way(i).expect("a window"), k as f32 / n as f32);
            if t > 0.5 { if let Some(next) = way(i + 1) { along = along.lerp(next, t - 0.5).normalize() } }
            if t < 0.5 && i > 0 { along = along.lerp(way(i - 1).expect("the one before"), 0.5 - t).normalize() }
            let side = front.cross(along).normalize();
            out.push(Ring { at: w[0].lerp(w[1], t), side, front: along.cross(side) });
        }
    }
    out
}

/// Cloth round `rings`. `skin` measures the body that is inside, `most` is the largest radius of each ring, and between
/// the rings `hang` nothing follows a hollow: neither around the body nor along it.
pub fn tube(rings: &[Ring], skin: &dyn Fn(Vec3) -> f32, most: &dyn Fn(usize) -> f32, hang: std::ops::Range<usize>, cell: f32) -> Near {
    let way = |r: &Ring, k: usize| { let a = k as f32 / WAYS as f32 * TAU; r.side * sin(a) + r.front * cos(a) };
    let raw: Vec<[f32; WAYS]> = rings.iter().enumerate().map(|(i, g)| std::array::from_fn(|k| {
        let (w, mut r) = (way(g, k), most(i));
        while r > 0.008 {
            let d = skin(g.at + w * r);
            if d <= 0.0005 { break }
            r -= (d * 0.8).max(0.0008);
        }
        r.max(0.008)
    })).collect();
    let mut r = raw.clone();
    for ring in &mut r[hang.clone()] {
        // Where a straight line between two places passes outside, cloth follows the line.
        for _ in 0..2 {
            let old = *ring;
            for far in 1..WAYS / 4 {
                let a = far as f32 / WAYS as f32 * TAU;
                for k in 0..WAYS {
                    let (p, q) = (old[(k + far) % WAYS], old[(k + WAYS - far) % WAYS]);
                    ring[k] = ring[k].max(2.0 * p * q * cos(a) / (p + q));
                }
            }
        }
    }
    for k in 0..WAYS {
        let old: Vec<f32> = hang.clone().map(|i| r[i][k]).collect();
        let mut top: Vec<usize> = vec![];
        for i in 0..old.len() {
            while let [.., a, b] = top[..] {
                if (old[b] - old[a]) * (i - a) as f32 <= (old[i] - old[a]) * (b - a) as f32 { top.pop(); } else { break }
            }
            top.push(i);
        }
        for w in top.windows(2) {
            for i in w[0]..=w[1] { r[hang.start + i][k] = old[w[0]] + (old[w[1]] - old[w[0]]) * (i - w[0]) as f32 / (w[1] - w[0]) as f32; }
        }
    }
    let blur = |r: &mut Vec<[f32; WAYS]>, times: usize| for _ in 0..times {
        let old = r.clone();
        for i in 0..old.len() {
            let (up, down) = (&old[i.saturating_sub(1)], &old[(i + 1).min(old.len() - 1)]);
            for k in 0..WAYS {
                r[i][k] = old[i][k] * 0.3 + (up[k] + down[k]) * 0.175 + (old[i][(k + 1) % WAYS] + old[i][(k + WAYS - 1) % WAYS]) * 0.175;
            }
        }
    };
    blur(&mut r, 5);
    // What sticks out lifts the cloth around it as well.
    for _ in 0..3 {
        let mut lift: Vec<[f32; WAYS]> = r.iter().zip(&raw).map(|(r, raw)| std::array::from_fn(|k| (raw[k] - r[k]).max(0.0) * 1.6)).collect();
        blur(&mut lift, 4);
        r.iter_mut().zip(&lift).for_each(|(r, l)| (0..WAYS).for_each(|k| r[k] += l[k]));
    }

    let mut p: Vec<Vec3> = rings.iter().zip(&r).flat_map(|(g, r)| (0..WAYS).map(move |k| g.at + way(g, k) * r[k])).collect();
    let mut tris: Vec<[u32; 3]> = vec![];
    let id = |i: usize, k: usize| (i * WAYS + k % WAYS) as u32;
    for i in 0..rings.len() - 1 {
        for k in 0..WAYS {
            tris.push([id(i, k), id(i + 1, k), id(i + 1, k + 1)]);
            tris.push([id(i, k), id(i + 1, k + 1), id(i, k + 1)]);
        }
    }
    for (i, turn) in [(0, false), (rings.len() - 1, true)] {
        let mid = p.len() as u32;
        p.push(rings[i].at);
        tris.extend((0..WAYS).map(|k| if turn { [mid, id(i, k + 1), id(i, k)] } else { [mid, id(i, k), id(i, k + 1)] }));
    }
    // Outwards, whichever way the line runs.
    let volume: f32 = tris.iter().map(|t| { let [a, b, c] = t.map(|i| p[i as usize] - p[0]); a.dot(b.cross(c)) }).sum();
    if volume < 0.0 { tris.iter_mut().for_each(|t| t.swap(1, 2)); }
    let mut n = vec![Vec3::ZERO; p.len()];
    for t in &tris {
        let [a, b, c] = t.map(|i| p[i as usize]);
        t.iter().for_each(|&i| n[i as usize] += (b - a).cross(c - a));
    }
    n.iter_mut().for_each(|n| *n = n.normalize_or(Vec3::Y));
    let (lo, hi) = p.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    Near::new(&p, &n, &tris, lo - 0.05, hi + 0.05, cell).blurred(4)
}
