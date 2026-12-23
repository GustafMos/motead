//! The picture of an animal: its skin cut into flat pieces and laid side by side on one sheet.

use crate::maths::*;
use std::collections::HashMap;

pub struct Sheet {
    /// Pixels for one metre of the shape.
    pub scale: f32,
    /// Three for every triangle, 0..1 from the top left.
    pub uv: Vec<[Vec2; 3]>,
    /// For every pixel the triangle that it shows and how much of its corners. Nothing outside the pieces.
    pub dots: Vec<Option<(u32, Vec3)>>,
}

/// Right and up, seen from outside, for left, right, top, below, front, back.
const VIEWS: [(Vec3, Vec3, Vec3); 6] = [
    (Vec3::X, Vec3::NEG_Z, Vec3::Y), (Vec3::NEG_X, Vec3::Z, Vec3::Y), (Vec3::Y, Vec3::X, Vec3::NEG_Z),
    (Vec3::NEG_Y, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::X, Vec3::Y), (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
];

/// `fine` says how much more room a triangle gets than others. The lowest `keep` pixels stay free.
pub fn sheet(p: &[Vec3], tris: &[[u32; 3]], size: usize, keep: usize, fine: &[f32]) -> Sheet {
    let normal = |t: &[u32; 3]| { let [a, b, c] = t.map(|i| p[i as usize]); (b - a).cross(c - a).normalize_or(Vec3::X) };
    let normals: Vec<Vec3> = tris.iter().map(normal).collect();
    // From the side where possible: an animal is flat that way.
    let mut view: Vec<usize> = normals.iter().map(|n| (0..6).max_by(|a, b| { let f = |i: usize| n.dot(VIEWS[i].0) * if i < 2 { 1.25 } else { 1.0 }; f(*a).total_cmp(&f(*b)).then(b.cmp(a)) }).expect("six")).collect();
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    let next: Vec<Vec<usize>> = tris.iter().enumerate().map(|(i, t)| (0..3).flat_map(|k| { let (a, b) = (t[k], t[(k + 1) % 3]); edges[&(a.min(b), a.max(b))].iter().copied().filter(move |&o| o != i) }).collect()).collect();
    // A triangle between others goes with them, so that there are few seams.
    for _ in 0..4 {
        for i in 0..tris.len() {
            let mut votes = [0; 6];
            next[i].iter().filter(|&&o| fine[o] == fine[i]).for_each(|&o| votes[view[o]] += 1);
            if let Some(v) = (0..6).find(|&v| votes[v] >= 2 && normals[i].dot(VIEWS[v].0) > 0.3) { view[i] = v }
        }
    }
    let mut piece = vec![usize::MAX; tris.len()];
    let mut pieces: Vec<(Vec<usize>, Vec2, Vec2)> = vec![];
    let flat = |i: usize, k: usize| { let q = p[tris[i][k] as usize]; vec2(q.dot(VIEWS[view[i]].1), -q.dot(VIEWS[view[i]].2)) * fine[i] };
    for first in 0..tris.len() {
        if piece[first] != usize::MAX { continue }
        let (mut todo, mut mine) = (vec![first], vec![]);
        piece[first] = pieces.len();
        while let Some(i) = todo.pop() {
            mine.push(i);
            for &o in &next[i] {
                if piece[o] == usize::MAX && view[o] == view[first] && fine[o] == fine[first] {
                    piece[o] = pieces.len();
                    todo.push(o);
                }
            }
        }
        let all = mine.iter().flat_map(|&i| (0..3).map(move |k| (i, k)));
        let (lo, hi) = all.fold((Vec2::MAX, Vec2::MIN), |(a, b), (i, k)| (a.min(flat(i, k)), b.max(flat(i, k))));
        pieces.push((mine, lo, hi - lo));
    }
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&a, &b| pieces[b].2.y.total_cmp(&pieces[a].2.y).then(a.cmp(&b)));
    // As large as they fit in rows, tallest first; small ones go on top of each other within a row.
    let gap = 3.0;
    let pack = |scale: f32| -> Option<Vec<Vec2>> {
        let mut at = vec![Vec2::ZERO; pieces.len()];
        let (w, h) = (size as f32, (size - keep) as f32);
        let mut columns: Vec<f32> = vec![0.0; size];
        for &i in &order {
            let need = pieces[i].2 * scale + gap * 2.0;
            let wide = need.x.ceil() as usize;
            if wide > w as usize { return None }
            // The lowest place along the skyline.
            let mut best = (f32::MAX, 0);
            let mut x = 0;
            while x + wide <= size {
                let top = columns[x..x + wide].iter().copied().fold(0.0, f32::max);
                if top < best.0 { best = (top, x) }
                x += 4;
            }
            if best.0 + need.y > h { return None }
            at[i] = vec2(best.1 as f32 + gap, best.0 + gap);
            columns[best.1..best.1 + wide].iter_mut().for_each(|c| *c = best.0 + need.y);
        }
        Some(at)
    };
    let mut scale = size as f32 * 1.2;
    let at = loop {
        if let Some(at) = pack(scale) { break at }
        scale *= 0.96;
    };
    let uv: Vec<[Vec2; 3]> = (0..tris.len()).map(|i| std::array::from_fn(|k| (flat(i, k) - pieces[piece[i]].1) * scale + at[piece[i]])).collect();
    let mut dots = vec![None; size * size];
    let mut out = vec![f32::MAX; size * size];
    for (i, t) in uv.iter().enumerate() {
        let lo = (t[0].min(t[1]).min(t[2]) - gap).max(Vec2::ZERO);
        let hi = (t[0].max(t[1]).max(t[2]) + gap).min(Vec2::splat(size as f32 - 1.0));
        let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
        let area = cross(t[1] - t[0], t[2] - t[0]);
        if area.abs() < 1e-6 { continue }
        for y in lo.y as usize..=hi.y as usize {
            for x in lo.x as usize..=hi.x as usize {
                let q = vec2(x as f32 + 0.5, y as f32 + 0.5);
                let w = vec3(cross(t[1] - q, t[2] - q), cross(t[2] - q, t[0] - q), cross(t[0] - q, t[1] - q)) / area;
                // Pixels around a piece show its edge.
                let inside = w.max(Vec3::ZERO);
                let inside = inside / (inside.x + inside.y + inside.z);
                let far = (t[0] * inside.x + t[1] * inside.y + t[2] * inside.z - q).length();
                if far < gap && far < out[y * size + x] {
                    out[y * size + x] = far;
                    dots[y * size + x] = Some((i as u32, inside));
                }
            }
        }
    }
    let s = size as f32;
    Sheet { scale, uv: uv.iter().map(|t| t.map(|v| v / s)).collect(), dots }
}
