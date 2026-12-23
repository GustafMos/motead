//! Triangle meshes with soft and hard edges, and the shapes that houses are made of. Metres, y up.

use crate::maths::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct Vertex {
    pub p: Vec3,
    pub n: Vec3,
    pub uv: Vec2,
    /// Linear light.
    pub c: Vec3,
}

/// Three vertices for every triangle; the writer joins equal ones.
#[derive(Clone, Default)]
pub struct Mesh {
    pub v: Vec<Vertex>,
}

impl Mesh {
    /// Faces over shared points. Where faces meet at less than `crease` degrees the edge is soft.
    pub fn new(points: &[Vec3], faces: &[Vec<usize>], crease: f32) -> Mesh {
        let mut tri: Vec<[usize; 3]> = vec![];
        for f in faces {
            for i in 1..f.len() - 1 {
                tri.push([f[0], f[i], f[i + 1]]);
            }
        }
        let area = |t: &[usize; 3]| (points[t[1]] - points[t[0]]).cross(points[t[2]] - points[t[0]]);
        tri.retain(|t| area(t).length() > 1e-9);
        let areas: Vec<Vec3> = tri.iter().map(area).collect();
        let key = |p: Vec3| ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64, (p.z * 1e4).round() as i64);
        let mut around: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        for (i, t) in tri.iter().enumerate() {
            for &k in t {
                around.entry(key(points[k])).or_default().push(i);
            }
        }
        let limit = cos(crease.to_radians());
        let mut v = Vec::with_capacity(tri.len() * 3);
        for (i, t) in tri.iter().enumerate() {
            let me = areas[i].normalize();
            for &k in t {
                let p = points[k];
                let mut n = Vec3::ZERO;
                for &o in &around[&key(p)] {
                    if areas[o].normalize().dot(me) >= limit {
                        n += areas[o];
                    }
                }
                v.push(Vertex { p, n: n.normalize_or(me), uv: flat_uv(p, me), c: Vec3::ONE });
            }
        }
        Mesh { v }
    }

    /// A closed shape, turned the right way out.
    pub fn closed(points: &[Vec3], mut faces: Vec<Vec<usize>>, crease: f32) -> Mesh {
        let mut volume = 0.0;
        for f in &faces {
            for i in 1..f.len() - 1 {
                volume += points[f[0]].dot(points[f[i]].cross(points[f[i + 1]]));
            }
        }
        if volume < 0.0 {
            faces.iter_mut().for_each(|f| f.reverse());
        }
        Mesh::new(points, &faces, crease)
    }

    pub fn color(mut self, c: Vec3) -> Mesh {
        self.v.iter_mut().for_each(|v| v.c = c);
        self
    }

    /// Lets the grain of wood run along the longer side of every triangle.
    pub fn grain(mut self) -> Mesh {
        for t in self.v.chunks_exact_mut(3) {
            let lo = t[0].uv.min(t[1].uv).min(t[2].uv);
            let hi = t[0].uv.max(t[1].uv).max(t[2].uv);
            if (hi - lo).x > (hi - lo).y {
                t.iter_mut().for_each(|v| v.uv = vec2(v.uv.y, v.uv.x));
            }
        }
        self
    }

    pub fn moved(mut self, m: Mat4) -> Mesh {
        self.transform(m);
        self
    }

    fn transform(&mut self, m: Mat4) {
        for v in &mut self.v {
            v.p = m.transform_point3(v.p);
            v.n = m.transform_vector3(v.n).normalize_or(Vec3::Y);
        }
    }

    pub fn add(&mut self, o: Mesh) { self.v.extend(o.v); }
}

/// Metres on the plane that a face looks along most.
fn flat_uv(p: Vec3, n: Vec3) -> Vec2 {
    let a = n.abs();
    if a.x >= a.y && a.x >= a.z { vec2(p.z, p.y) } else if a.y >= a.z { vec2(p.x, p.z) } else { vec2(p.x, p.y) }
}

/// Axes x, y, z and origin.
pub fn frame(o: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Mat4 {
    Mat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), o.extend(1.0))
}
pub fn shift(x: f32, y: f32, z: f32) -> Mat4 { Mat4::from_translation(vec3(x, y, z)) }

/// A block around its middle with slightly uneven corners.
pub fn block(w: f32, h: f32, d: f32, uneven: f32, seed: u32) -> Mesh {
    let mut p = vec![];
    for i in 0..8 {
        let s = |b: i32| if i & b != 0 { 0.5 } else { -0.5 };
        let j = |k| (hash(i, k, seed) - 0.5) * 2.0 * uneven;
        p.push(vec3(s(1) * w + j(0), s(2) * h + j(1), s(4) * d + j(2)));
    }
    let f = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    Mesh::closed(&p, f.iter().map(|q| q.to_vec()).collect(), 20.0)
}

/// A square timber from `a` to `b`.
pub fn beam(a: Vec3, b: Vec3, w: f32, h: f32) -> Mesh {
    let d = (b - a).normalize();
    let up = if d.y.abs() < 0.95 { Vec3::Y } else { Vec3::Z };
    let s = d.cross(up).normalize();
    let u = s.cross(d);
    let mut p = vec![];
    for e in [a, b] {
        for (i, j) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            p.push(e + s * (w * i) + u * (h * j));
        }
    }
    let f = vec![vec![0, 1, 5, 4], vec![1, 2, 6, 5], vec![2, 3, 7, 6], vec![3, 0, 4, 7], vec![3, 2, 1, 0], vec![4, 5, 6, 7]];
    let mut m = Mesh::closed(&p, f, 30.0);
    for v in &mut m.v {
        v.uv = vec2(v.p.dot(s) + v.p.dot(u), v.p.dot(d));
    }
    m
}

/// Turned around the upright: (radius, height) from the bottom to the top, outside.
pub fn lathe(outline: &[(f32, f32)], sides: usize, crease: f32) -> Mesh {
    let m = outline.len();
    let mut p = vec![];
    for i in 0..sides {
        let a = TAU * i as f32 / sides as f32;
        p.extend(outline.iter().map(|&(r, y)| vec3(r * cos(a), y, -r * sin(a))));
    }
    let mut f = vec![];
    for i in 0..sides {
        let j = (i + 1) % sides;
        f.extend((0..m - 1).map(|k| vec![i * m + k, j * m + k, j * m + k + 1, i * m + k + 1]));
    }
    Mesh::new(&p, &f, crease)
}

/// A round pipe through points.
pub fn pipe(path: &[Vec3], r: f32, sides: usize) -> Mesh {
    let n = path.len();
    let mut p = vec![];
    let mut side = Vec3::ZERO;
    for i in 0..n {
        let d = (path[(i + 1).min(n - 1)] - path[i.max(1) - 1]).normalize_or(Vec3::Y);
        let other = if d.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        side = if i == 0 { d.cross(other).normalize() } else { (side - d * side.dot(d)).normalize_or(d.cross(other).normalize()) };
        let up = side.cross(d);
        p.extend((0..sides).map(|k| {
            let a = TAU * k as f32 / sides as f32;
            path[i] + (side * cos(a) + up * sin(a)) * r
        }));
    }
    let mut f = vec![];
    for i in 0..n - 1 {
        f.extend((0..sides).map(|k| vec![i * sides + k, i * sides + (k + 1) % sides, (i + 1) * sides + (k + 1) % sides, (i + 1) * sides + k]));
    }
    f.push((0..sides).rev().collect());
    f.push((0..sides).map(|k| (n - 1) * sides + k).collect());
    Mesh::closed(&p, f, 60.0)
}

/// A moulding: `profile` is (out, up) from the bottom to the top, along a path that has the outside on its right
/// when seen from above. Corners are mitred.
pub fn moulding(profile: &[(f32, f32)], path: &[Vec3], ring: bool) -> Mesh {
    let (n, m) = (path.len(), profile.len());
    let out = |a: Vec3, b: Vec3| {
        let d = (b - a).normalize();
        vec3(-d.z, 0.0, d.x)
    };
    let mut p = vec![];
    for i in 0..n {
        let before = (ring || i > 0).then(|| out(path[(i + n - 1) % n], path[i]));
        let after = (ring || i + 1 < n).then(|| out(path[i], path[(i + 1) % n]));
        let (a, b) = (before.or(after).expect("two points"), after.or(before).expect("two points"));
        let k = (a + b) / (1.0 + a.dot(b)).max(0.3);
        p.extend(profile.iter().map(|&(o, u)| path[i] + k * o + Vec3::Y * u));
    }
    let mut f = vec![];
    for i in 0..if ring { n } else { n - 1 } {
        let j = (i + 1) % n;
        f.extend((0..m - 1).map(|k| vec![i * m + k, j * m + k, j * m + k + 1, i * m + k + 1]));
    }
    if !ring {
        f.push((0..m).collect());
        f.push((0..m).rev().map(|k| (n - 1) * m + k).collect());
    }
    // The path runs with the outside on its right, so front faces need the other way round.
    Mesh::new(&p, &f, 35.0)
}
