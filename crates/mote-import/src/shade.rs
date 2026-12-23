//! Soft shade: how much of the light from all around reaches each vertex past the rest of the model.

use mote_core::glam::{Mat4, Vec3};
use mote_model::{Extra, Model};
use std::collections::HashMap;

/// Rays from each vertex.
const RAYS: usize = 64;
/// Places at which a mesh is looked at that stands in many; it gets what is common to them.
const PLACES: usize = 6;

struct Tri {
    a: Vec3,
    ab: Vec3,
    ac: Vec3,
    /// Only seen from one side.
    single: bool,
}
struct Box3 {
    min: Vec3,
    max: Vec3,
    /// Children are this and the next; for a leaf the first triangle.
    first: u32,
    /// Triangles of a leaf, 0 for others.
    count: u32,
}
/// Triangles in a tree of boxes.
struct Tree {
    tris: Vec<Tri>,
    boxes: Vec<Box3>,
}

impl Tree {
    fn new(mut tris: Vec<Tri>) -> Tree {
        let n = tris.len() as u32;
        let mut t = vec![Box3 { min: Vec3::ZERO, max: Vec3::ZERO, first: 0, count: n }];
        let mut todo = vec![(0, 0)];
        while let Some((i, deep)) = todo.pop() {
            let (first, count) = (t[i].first as usize, t[i].count as usize);
            let own = &mut tris[first..first + count];
            let ends = |x: &Tri| [x.a, x.a + x.ab, x.a + x.ac];
            let (min, max) = own.iter().flat_map(ends).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
            (t[i].min, t[i].max) = (min, max);
            if count <= 4 {
                continue;
            }
            let middle = |x: &Tri| x.a + (x.ab + x.ac) / 3.0;
            // Halves in number keep the tree from getting deeper than the stack of `hit`.
            let half = match (deep < 32).then(|| best_cut(own, middle, ends)).flatten() {
                Some((axis, at)) => {
                    let mut n = 0;
                    for i in 0..count {
                        if middle(&own[i])[axis] < at {
                            own.swap(i, n);
                            n += 1;
                        }
                    }
                    n
                }
                None => count / 2,
            } as u32;
            let next = t.len();
            t.push(Box3 { min, max, first: first as u32, count: half });
            t.push(Box3 { min, max, first: first as u32 + half, count: count as u32 - half });
            (t[i].first, t[i].count) = (next as u32, 0);
            todo.extend([(next, deep + 1), (next + 1, deep + 1)]);
        }
        Tree { tris, boxes: t }
    }

    /// Distance to the nearest triangle, up to `far`. 0 when it is seen from behind: the place is inside of something.
    fn hit(&self, from: Vec3, dir: Vec3, far: f32) -> f32 {
        let (mut best, mut inside, inv) = (far, false, dir.recip());
        let mut stack = [0u32; 64];
        let mut n = 1;
        while n > 0 {
            n -= 1;
            let b = &self.boxes[stack[n] as usize];
            let (t0, t1) = ((b.min - from) * inv, (b.max - from) * inv);
            if t0.min(t1).max_element().max(0.0) > t0.max(t1).min_element().min(best) {
                continue;
            }
            if b.count == 0 {
                // The nearer one first; it often ends the search.
                let (l, r) = (&self.boxes[b.first as usize], &self.boxes[b.first as usize + 1]);
                let far = dir.dot((r.min + r.max) - (l.min + l.max)) < 0.0;
                stack[n] = b.first + !far as u32;
                stack[n + 1] = b.first + far as u32;
                n += 2;
                continue;
            }
            for t in &self.tris[b.first as usize..(b.first + b.count) as usize] {
                let p = dir.cross(t.ac);
                let det = t.ab.dot(p);
                if det.abs() < 1e-12 {
                    continue;
                }
                let s = (from - t.a) / det;
                let u = s.dot(p);
                let q = s.cross(t.ab);
                let v = dir.dot(q);
                let d = t.ac.dot(q);
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && d > 0.0 && d < best {
                    (best, inside) = (d, t.single && det < 0.0);
                }
            }
        }
        if inside { 0.0 } else { best }
    }
}

/// Where to divide triangles so that rays meet few of both sides: axis and place. None when they are all
/// at one place.
fn best_cut(own: &[Tri], middle: impl Fn(&Tri) -> Vec3, ends: impl Fn(&Tri) -> [Vec3; 3]) -> Option<(usize, f32)> {
    const BINS: usize = 16;
    let (lo, hi) = own.iter().map(&middle).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
    let empty = (Vec3::MAX, Vec3::MIN, 0usize);
    let join = |a: (Vec3, Vec3, usize), b: (Vec3, Vec3, usize)| (a.0.min(b.0), a.1.max(b.1), a.2 + b.2);
    let cost = |b: (Vec3, Vec3, usize)| {
        let d = b.1 - b.0;
        if b.2 == 0 { 0.0 } else { (d.x * d.y + d.y * d.z + d.z * d.x) * b.2 as f32 }
    };
    let mut best = (f32::MAX, None);
    for axis in 0..3 {
        let step = (hi[axis] - lo[axis]) / BINS as f32;
        if step <= 0.0 {
            continue;
        }
        let mut bins = [empty; BINS];
        for t in own {
            let b = &mut bins[(((middle(t)[axis] - lo[axis]) / step) as usize).min(BINS - 1)];
            *b = ends(t).into_iter().fold((b.0, b.1, b.2), |b, p| (b.0.min(p), b.1.max(p), b.2));
            b.2 += 1;
        }
        let mut right = [empty; BINS + 1];
        (0..BINS).rev().for_each(|i| right[i] = join(right[i + 1], bins[i]));
        let mut left = empty;
        for i in 1..BINS {
            left = join(left, bins[i - 1]);
            let at = lo[axis] + step * i as f32;
            let c = cost(left) + cost(right[i]);
            if left.2 > 0 && right[i].2 > 0 && c < best.0 {
                best = (c, Some((axis, at)));
            }
        }
    }
    // Rounding may still put all of them on one side.
    best.1.filter(|(axis, at)| own.iter().any(|t| middle(t)[*axis] < *at) && own.iter().any(|t| middle(t)[*axis] >= *at))
}

/// Directions around +Z, more of them towards it, as light falls onto a surface.
fn directions() -> Vec<Vec3> {
    (0..RAYS).map(|i| {
        let (r, a) = (((i as f32 + 0.5) / RAYS as f32).sqrt(), i as f32 * 2.399_963_2);
        Vec3::new(r * a.cos(), r * a.sin(), (1.0 - r * r).sqrt())
    }).collect()
}

pub fn shade(m: &Model, distance: f32, threads: usize, out: &mut [Extra]) {
    // Glass and leaves with holes would shade like walls.
    let solid = |p: &&mote_model::Part| p.material.transparency == mote_model::Transparency::Opaque;
    let tris: Vec<Tri> = m.flat.iter().filter(solid).flat_map(|p| p.mesh.indices.chunks_exact(3).map(|t| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(p.mesh.vertices[i as usize].position));
        Tri { a, ab: b - a, ac: c - a, single: !p.material.double_sided }
    })).collect();
    if tris.is_empty() || distance <= 0.0 {
        return;
    }
    let tree = Tree::new(tris);
    let rays = directions();
    let globals = m.globals(&m.rest_pose());
    let light = |p: Vec3, n: Vec3| {
        let (x, y) = n.any_orthonormal_pair();
        // Away from the surface that the vertex is part of.
        let from = p + n * (distance * 2e-3).max(1e-4);
        let lost: f32 = rays.iter().map(|d| {
            let k = 1.0 - tree.hit(from, x * d.x + y * d.y + n * d.z, distance) / distance;
            // What is near takes much more than what is far.
            k * k
        }).sum();
        1.0 - lost / RAYS as f32
    };
    let mut part = 0;
    for (i, mesh) in m.meshes.iter().enumerate() {
        let places: Vec<(usize, Option<usize>)> = m.order.iter().filter(|n| m.nodes[**n].mesh == Some(i)).map(|n| (*n, m.nodes[*n].skin)).collect();
        let places: Vec<_> = (0..places.len().min(PLACES)).map(|k| places[k * places.len() / places.len().min(PLACES)]).collect();
        for p in &mesh.parts {
            let e = &mut out[part];
            part += 1;
            if places.is_empty() {
                continue;
            }
            // Vertices that differ only in what they look like share their light.
            let mut first: HashMap<[u32; 6], u32> = HashMap::new();
            let mut each: Vec<usize> = vec![];
            let same: Vec<u32> = p.mesh.vertices.iter().enumerate().map(|(i, v)| {
                let ([a, b, c], [d, e, f]) = (v.position.map(f32::to_bits), v.normal.map(f32::to_bits));
                *first.entry([a, b, c, d, e, f]).or_insert_with(|| {
                    each.push(i);
                    each.len() as u32 - 1
                })
            }).collect();
            // Towards the middle of the faces around it: at the foot of a wall, half of what a vertex sees would be
            // below the floor.
            let mut middle = vec![(Vec3::ZERO, 0.0); each.len()];
            for t in p.mesh.indices.chunks_exact(3) {
                let c = t.iter().map(|i| Vec3::from(p.mesh.vertices[*i as usize].position)).sum::<Vec3>() / 3.0;
                for i in t {
                    let m = &mut middle[same[*i as usize] as usize];
                    *m = (m.0 + c, m.1 + 1.0);
                }
            }
            let ids: Vec<usize> = (0..each.len()).collect();
            let blocks: Vec<_> = ids.chunks(512).collect();
            let joints: Vec<_> = places.iter().map(|(_, s)| s.map(|s| m.joint_matrices(s, &globals))).collect();
            let at = |id: usize| {
                let k = each[id];
                let (x, m) = (&p.mesh.vertices[k], middle[id]);
                let sum: f32 = places.iter().zip(&joints).map(|((node, _), joints)| {
                    let to = match (joints, p.mesh.skin.get(k)) {
                        (Some(j), Some(s)) => s.joints.iter().zip(s.weights).filter(|(_, w)| *w > 0.0).fold(Mat4::ZERO, |a, (i, w)| a + j[*i as usize] * w),
                        _ => globals[*node],
                    };
                    let place = to.transform_point3(x.position.into());
                    let inwards = if m.1 > 0.0 { to.transform_point3(m.0 / m.1) - place } else { Vec3::ZERO };
                    light(place + inwards.clamp_length_max(distance * 0.02), to.inverse().transpose().transform_vector3(x.normal.into()).normalize_or(Vec3::Y))
                }).sum();
                (sum / places.len() as f32 * 255.0).round() as u8
            };
            let light = crate::each(threads, blocks.len(), |b| blocks[b].iter().map(|k| at(*k)).collect::<Vec<u8>>()).concat();
            e.shade = same.iter().map(|i| light[*i as usize]).collect();
        }
    }
}
