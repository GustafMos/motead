//! How far any place is from a body: the measure that clothes and hair are cut by.

use crate::maths::*;

pub struct Near {
    lo: Vec3,
    cell: f32,
    n: [usize; 3],
    /// Metres, negative inside.
    d: Vec<f32>,
    /// The nearest triangle.
    tri: Vec<u32>,
}

/// The nearest place on a triangle, as shares of its corners.
pub fn shares(p: Vec3, [a, b, c]: [Vec3; 3]) -> [f32; 3] {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 { return [1.0, 0.0, 0.0] }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 { return [0.0, 1.0, 0.0] }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { let v = d1 / (d1 - d3); return [1.0 - v, v, 0.0] }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 { return [0.0, 0.0, 1.0] }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { let w = d2 / (d2 - d6); return [1.0 - w, 0.0, w] }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 >= d3 && d5 >= d6 { let w = (d4 - d3) / (d4 - d3 + d5 - d6); return [0.0, 1.0 - w, w] }
    let s = 1.0 / (va + vb + vc);
    [1.0 - (vb + vc) * s, vb * s, vc * s]
}

impl Near {
    pub fn new(points: &[Vec3], normals: &[Vec3], tris: &[[u32; 3]], lo: Vec3, hi: Vec3, cell: f32) -> Near {
        let n = ((hi - lo) / cell).ceil().to_array().map(|v| v as usize + 1);
        let all = n[0] * n[1] * n[2];
        let (mut far, mut tri) = (vec![f32::MAX; all], vec![u32::MAX; all]);
        let id = |x: usize, y: usize, z: usize| (z * n[1] + y) * n[0] + x;
        let place = |x: usize, y: usize, z: usize| lo + vec3(x as f32, y as f32, z as f32) * cell;
        let corners = |t: u32| tris[t as usize].map(|i| points[i as usize]);
        let measure = |p: Vec3, t: u32| {
            let c = corners(t);
            let s = shares(p, c);
            (p - (c[0] * s[0] + c[1] * s[1] + c[2] * s[2])).length_squared()
        };
        for t in 0..tris.len() as u32 {
            let c = corners(t);
            let (a, b) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
            let from = ((a - lo) / cell).floor().max(Vec3::ZERO).to_array().map(|v| v as usize);
            let to = ((b - lo) / cell).ceil().max(Vec3::ZERO).to_array().map(|v| v as usize);
            for z in from[2]..=to[2].min(n[2] - 1) {
                for y in from[1]..=to[1].min(n[1] - 1) {
                    for x in from[0]..=to[0].min(n[0] - 1) {
                        let (i, d) = (id(x, y, z), measure(place(x, y, z), t));
                        if d < far[i] {
                            (far[i], tri[i]) = (d, t);
                        }
                    }
                }
            }
        }
        // Neighbours tell each other what is near, back and forth.
        let ways: Vec<[isize; 3]> = (0..13).map(|k| [k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1]).collect();
        for turn in 0..4 {
            let sign = if turn % 2 == 0 { 1 } else { -1 };
            for k in 0..all {
                let i = if sign > 0 { k } else { all - 1 - k };
                let (x, y, z) = (i % n[0], i / n[0] % n[1], i / n[0] / n[1]);
                for w in &ways {
                    let (a, b, c) = (x as isize + w[0] * sign, y as isize + w[1] * sign, z as isize + w[2] * sign);
                    if a < 0 || b < 0 || c < 0 || a as usize >= n[0] || b as usize >= n[1] || c as usize >= n[2] {
                        continue;
                    }
                    let t = tri[id(a as usize, b as usize, c as usize)];
                    if t != u32::MAX && t != tri[i] {
                        let d = measure(place(x, y, z), t);
                        if d < far[i] {
                            (far[i], tri[i]) = (d, t);
                        }
                    }
                }
            }
        }
        // Outside is what can be reached from the edge without coming through the skin.
        let shut = (cell * 0.55) * (cell * 0.55);
        let mut out = vec![false; all];
        let mut todo: Vec<usize> = (0..all).filter(|&i| { let q = [i % n[0], i / n[0] % n[1], i / n[0] / n[1]]; (0..3).any(|k| q[k] == 0 || q[k] == n[k] - 1) && far[i] > shut }).collect();
        todo.iter().for_each(|&i| out[i] = true);
        while let Some(i) = todo.pop() {
            for (step, k, at) in [(1, 0, i % n[0]), (n[0], 1, i / n[0] % n[1]), (n[0] * n[1], 2, i / n[0] / n[1])] {
                for o in [(at > 0).then(|| i - step), (at + 1 < n[k]).then_some(i + step)].into_iter().flatten() {
                    if !out[o] && far[o] > shut {
                        out[o] = true;
                        todo.push(o);
                    }
                }
            }
        }
        let d = (0..all).map(|i| {
            let away = if far[i] > shut { out[i] } else {
                let (p, t) = (place(i % n[0], i / n[0] % n[1], i / n[0] / n[1]), tris[tri[i] as usize]);
                let s = shares(p, corners(tri[i]));
                let on = (0..3).map(|k| points[t[k] as usize] * s[k]).sum::<Vec3>();
                let way = (0..3).map(|k| normals[t[k] as usize] * s[k]).sum::<Vec3>();
                (p - on).dot(way) >= 0.0
            };
            far[i].sqrt() * if away { 1.0 } else { -1.0 }
        }).collect();
        Near { lo, cell, n, d, tri }
    }

    /// The same shape with its hollows filled and its edges rounded.
    pub fn blurred(&self, times: usize) -> Near {
        let n = self.n;
        let mut d = self.d.clone();
        for _ in 0..times {
            for (step, axis) in [(1, 0), (n[0], 1), (n[0] * n[1], 2)] {
                let old = d.clone();
                for (i, v) in d.iter_mut().enumerate() {
                    let at = [i % n[0], i / n[0] % n[1], i / n[0] / n[1]][axis];
                    let (a, b) = (if at > 0 { old[i - step] } else { old[i] }, if at + 1 < n[axis] { old[i + step] } else { old[i] });
                    *v = old[i] * 0.5 + (a + b) * 0.25;
                }
            }
        }
        Near { lo: self.lo, cell: self.cell, n, d, tri: vec![] }
    }

    /// Blurred, but never sunk into what sticks out.
    pub fn soft(&self, times: usize) -> Near {
        let mut s = self.blurred(times);
        s.d.iter_mut().zip(&self.d).for_each(|(v, raw)| *v = v.min(raw + 0.15 * self.cell));
        s
    }

    pub fn at(&self, p: Vec3) -> f32 {
        let q = (p - self.lo) / self.cell;
        let most = vec3((self.n[0] - 1) as f32, (self.n[1] - 1) as f32, (self.n[2] - 1) as f32);
        let r = q.clamp(Vec3::ZERO, most - 0.001);
        let f = r.floor();
        let (i, t) = (((f.z as usize) * self.n[1] + f.y as usize) * self.n[0] + f.x as usize, r - f);
        let v = |k: usize| self.d[i + (k & 1) + (k >> 1 & 1) * self.n[0] + (k >> 2) * self.n[0] * self.n[1]];
        let line = |k: usize| v(k) + (v(k + 1) - v(k)) * t.x;
        let sheet = |k: usize| line(k) + (line(k + 2) - line(k)) * t.y;
        sheet(0) + (sheet(4) - sheet(0)) * t.z + (q - r).length() * self.cell
    }

    /// A triangle that is nearest or nearly so.
    pub fn tri(&self, p: Vec3) -> usize {
        let q = ((p - self.lo) / self.cell).round().max(Vec3::ZERO).to_array();
        let q: [usize; 3] = std::array::from_fn(|i| (q[i] as usize).min(self.n[i] - 1));
        self.tri[(q[2] * self.n[1] + q[1]) * self.n[0] + q[0]] as usize
    }
}
