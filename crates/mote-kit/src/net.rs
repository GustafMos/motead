//! A surface out of a measure: one point in every cell that it crosses.

use crate::maths::*;

pub struct Surface {
    pub points: Vec<Vec3>,
    pub quads: Vec<[u32; 4]>,
    /// For points on a sharp edge: the directions of the two surfaces that meet there.
    pub edges: Vec<Option<[Vec3; 2]>>,
}

/// Points and faces of where `field` is zero, inside `lo..hi`.
pub fn surface(lo: Vec3, hi: Vec3, step: f32, field: impl Fn(Vec3) -> f32) -> Surface {
    let n = ((hi - lo) / step).ceil().to_array().map(|v| v as usize + 1);
    let id = |x: usize, y: usize, z: usize| (z * n[1] + y) * n[0] + x;
    let mut value = vec![1.0f32; n[0] * n[1] * n[2]];
    for z in 0..n[2] {
        for y in 0..n[1] {
            let mut x = 0;
            while x < n[0] {
                let edge = x == 0 || y == 0 || z == 0 || x == n[0] - 1 || y == n[1] - 1 || z == n[2] - 1;
                let d = field(lo + vec3(x as f32, y as f32, z as f32) * step);
                value[id(x, y, z)] = if edge { d.max(step * 0.01) } else { d };
                // Far from everything the next cells are empty as well.
                let skip = ((d * 0.45 / step) as usize).clamp(1, 8);
                for i in 1..skip.min(n[0] - x) {
                    value[id(x + i, y, z)] = d;
                }
                x += skip;
            }
        }
    }
    let mut points: Vec<Vec3> = vec![];
    let mut edges = vec![];
    let mut cell = vec![u32::MAX; value.len()];
    for z in 0..n[2] - 1 {
        for y in 0..n[1] - 1 {
            for x in 0..n[0] - 1 {
                let v: [f32; 8] = std::array::from_fn(|i| value[id(x + (i & 1), y + (i >> 1 & 1), z + (i >> 2))]);
                let inside = v.iter().filter(|v| **v < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                let mut planes = [(Vec3::ZERO, Vec3::ZERO); 12];
                for a in 0..8usize {
                    for bit in [1, 2, 4] {
                        let b = a | bit;
                        if a & bit == 0 && (v[a] < 0.0) != (v[b] < 0.0) {
                            let p = |i: usize| vec3((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
                            let at = p(a).lerp(p(b), v[a] / (v[a] - v[b]));
                            planes[count as usize].0 = at;
                            sum += at;
                            count += 1.0;
                        }
                    }
                }
                cell[id(x, y, z)] = points.len() as u32;
                let from = lo + vec3(x as f32, y as f32, z as f32) * step;
                let mut at = sum / count;
                // Where edges are cut sharply, the point moves onto the edge, so that hems and brims run straight.
                let planes = &mut planes[..count as usize];
                let e = step * 0.08;
                for (p, n) in planes.iter_mut() {
                    let q = from + *p * step;
                    let f = field(q);
                    *n = vec3(field(q + Vec3::X * e) - f, field(q + Vec3::Y * e) - f, field(q + Vec3::Z * e) - f).normalize_or(Vec3::ZERO);
                }
                let one = planes[0].1;
                let other = planes.iter().map(|p| p.1).min_by(|a, b| a.dot(one).total_cmp(&b.dot(one))).unwrap_or(one);
                edges.push((other.dot(one) < 0.7).then_some([one, other]));
                if other.dot(one) < 0.8 {
                    for _ in 0..12 {
                        let push: Vec3 = planes.iter().map(|(p, n)| *n * n.dot(*p - at)).sum();
                        at = (at + push * (1.6 / count)).clamp(Vec3::splat(-0.1), Vec3::splat(1.1));
                    }
                }
                points.push(from + at * step);
            }
        }
    }
    let mut quads = vec![];
    for z in 1..n[2] - 1 {
        for y in 1..n[1] - 1 {
            for x in 1..n[0] - 1 {
                let a = value[id(x, y, z)] < 0.0;
                for (other, around) in [
                    (id(x + 1, y, z), [id(x, y - 1, z - 1), id(x, y, z - 1), id(x, y, z), id(x, y - 1, z)]),
                    (id(x, y + 1, z), [id(x - 1, y, z - 1), id(x - 1, y, z), id(x, y, z), id(x, y, z - 1)]),
                    (id(x, y, z + 1), [id(x - 1, y - 1, z), id(x, y - 1, z), id(x, y, z), id(x - 1, y, z)]),
                ] {
                    if a != (value[other] < 0.0) {
                        let q = around.map(|i| cell[i]);
                        if !q.contains(&u32::MAX) {
                            quads.push(if a { q } else { [q[3], q[2], q[1], q[0]] });
                        }
                    }
                }
            }
        }
    }
    Surface { points, quads, edges }
}

/// Two triangles for every face, cut along the shorter diagonal.
pub fn cut(points: &[Vec3], quads: &[[u32; 4]]) -> Vec<[u32; 3]> {
    let far = |a: u32, b: u32| (points[a as usize] - points[b as usize]).length_squared();
    let mut out = Vec::with_capacity(quads.len() * 2);
    for &[a, b, c, d] in quads {
        let two = if far(a, c) <= far(b, d) { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] };
        out.extend(two.into_iter().filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]));
    }
    out
}
