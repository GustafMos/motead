//! Holes torn into meshes. A hole is a stack of courses of bricks, or a row of planks, with ragged ends: boxes that are
//! cut out of every triangle, and new faces that show how thick the wall is. The same hole gives the same mesh everywhere.

use crate::mesh::{Mesh, Vertex};
use glam::Vec3;
use mote_core::{glam, Ty, Value};

/// One entry of `MeshInstance3D.cuts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// Middle of the hole on the surface, and the way out of the surface.
    pub at: Vec3,
    pub normal: Vec3,
    pub width: f32,
    pub height: f32,
    /// Thickness of the wall. 0 draws no edge.
    pub depth: f32,
    /// How far in everything goes.
    pub deep: f32,
    /// Width and height of a brick. Taller than wide are planks, which break in columns.
    pub grain: (f32, f32),
    /// 0 is an even oval, 1 very ragged.
    pub rough: f32,
    pub seed: u64,
    /// Of the new faces.
    pub color: [f32; 4],
    pub uv: [f32; 2],
}

impl Cut {
    pub fn from_value(v: &Value) -> Result<Cut, String> {
        const KEYS: [&str; 10] = ["at", "normal", "size", "depth", "deep", "grain", "rough", "seed", "color", "uv"];
        let Value::Map(m) = v else { return Err(format!("cuts: a hole is a map such as {{\"at\": [0, 1, -3], \"normal\": [0, 0, -1], \"size\": [2, 2]}}, got {v:?}")) };
        if let Some(k) = m.keys().find(|k| !KEYS.contains(&&***k)) {
            return Err(format!("cuts: a hole has no \"{k}\"; it has {}", KEYS.join(", ")));
        }
        let get = |k: &str, ty: Ty, or: Value| match v.field(k) {
            Value::Nil => Ok(or),
            x => x.clone().coerce(ty).map_err(|e| format!("cuts: {k}: {e}")),
        };
        let pair = |k: &str, x: f32, y: f32| get(k, Ty::Vec2, glam::Vec2::new(x, y).into()).map(|v| v.as_vec2());
        let number = |k: &str, or: f32| get(k, Ty::Float, or.into()).map(|v| v.as_f32());
        let (size, grain, uv) = (pair("size", 2.0, 2.0)?, pair("grain", 0.5, 0.26)?, pair("uv", 0.0, 0.0)?);
        let depth = number("depth", 0.4)?.max(0.0);
        let color = get("color", Ty::Color, Value::from("#8a5a46").coerce(Ty::Color).expect("a color"))?.as_vec4();
        let c = Cut {
            at: get("at", Ty::Vec3, Vec3::ZERO.into())?.as_vec3(),
            normal: get("normal", Ty::Vec3, Vec3::NEG_Z.into())?.as_vec3().normalize_or(Vec3::NEG_Z),
            width: size.x, height: size.y, depth,
            deep: number("deep", depth + 0.1)?.max(0.01),
            grain: (grain.x.max(0.02), grain.y.max(0.02)),
            rough: number("rough", 0.5)?.clamp(0.0, 1.0),
            seed: get("seed", Ty::Int, 0i64.into())?.as_i64() as u64,
            color: crate::to_linear(color).into(),
            uv: uv.into(),
        };
        if !(c.at.is_finite() && size.is_finite() && size.min_element() >= 0.0 && size.max_element() <= 1000.0) {
            return Err(format!("cuts: a hole needs a place and a size up to 1000 m, got {v:?}"));
        }
        Ok(c)
    }

    /// Right, up and out.
    fn frame(&self) -> [Vec3; 3] {
        let n = self.normal;
        let u = if n.y.abs() > 0.95 { Vec3::X } else { Vec3::Y.cross(n).normalize() };
        [u, n.cross(u), n]
    }

    /// The bricks that are gone, as intervals along right, up and out in the frame through the mesh's own origin.
    fn boxes(&self, lo: Vec3, hi: Vec3) -> Vec<Gap> {
        let at = Vec3::from(self.frame().map(|a| a.dot(self.at)));
        let columns = self.grain.1 > self.grain.0;
        // Along: the way a course runs. Across: the way they are stacked.
        let ((along, long), (across, thick)) = if columns { ((1, self.height), (0, self.width)) } else { ((0, self.width), (1, self.height)) };
        let (piece, course) = if columns { (self.grain.1, self.grain.0) } else { self.grain };
        // No more than some hundred courses, however large the hole.
        let course = course.max(thick / 200.0);
        let (first, last) = (((at[across] - thick / 2.0) / course).floor() as i64, ((at[across] + thick / 2.0) / course).ceil() as i64);
        let mut out = vec![];
        for r in first..last {
            let middle = (r as f32 + 0.5) * course;
            let k = (middle - at[across]) / (thick / 2.0).max(1e-3);
            if k.abs() >= 1.0 {
                continue;
            }
            let half = long / 2.0 * (1.0 - k * k).sqrt();
            let end = |side: u64| {
                let ragged = half * (1.0 + self.rough * (random(self.seed, r, side) - 0.5) * 1.1) + self.rough * piece * (random(self.seed, r, side + 2) - 0.5);
                // Bricks come out whole, planks break anywhere. Every other course is set off by half a brick.
                if columns { ragged } else {
                    let x = at[along] + if side == 0 { -ragged } else { ragged };
                    let off = (r & 1) as f32 * piece / 2.0;
                    (((x - off) / piece * 2.0).round() / 2.0 * piece + off - at[along]).abs()
                }
            };
            let (a, b) = (at[along] - end(0), at[along] + end(1));
            let mut g = Gap { lo: Vec3::ZERO, hi: Vec3::ZERO, along, across, first: false, last: false };
            (g.lo[along], g.hi[along]) = (a.max(lo[along]), b.min(hi[along]));
            (g.lo[across], g.hi[across]) = ((r as f32 * course).max(lo[across]), ((r + 1) as f32 * course).min(hi[across]));
            (g.first, g.last) = (a <= lo[along], b >= hi[along]);
            // Sills and beams that stand out go with the wall.
            (g.lo.z, g.hi.z) = (at.z - self.deep, at.z + self.depth.max(0.6));
            if g.hi[along] - g.lo[along] > piece * 0.2 && g.hi[across] - g.lo[across] > 1e-4 {
                out.push(g);
            }
        }
        out
    }
}

struct Gap {
    lo: Vec3,
    hi: Vec3,
    along: usize,
    across: usize,
    /// It reaches the end of the mesh, where there is no edge to show.
    first: bool,
    last: bool,
}

fn random(seed: u64, a: i64, b: u64) -> f32 {
    let mut z = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (a as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ b.wrapping_mul(0x1656_67b1_9e37_79f9);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

fn blend(a: &Vertex, b: &Vertex, k: f32) -> Vertex {
    let mix = |a: f32, b: f32| a + (b - a) * k;
    let byte = |a: u8, b: u8| mix(a as f32, b as f32).round() as u8;
    Vertex {
        position: std::array::from_fn(|i| mix(a.position[i], b.position[i])),
        normal: Vec3::from(std::array::from_fn::<f32, 3, _>(|i| mix(a.normal[i], b.normal[i]))).normalize_or(a.normal.into()).into(),
        tangent: [mix(a.tangent[0], b.tangent[0]), mix(a.tangent[1], b.tangent[1]), mix(a.tangent[2], b.tangent[2]), a.tangent[3]],
        uv: std::array::from_fn(|i| mix(a.uv[i], b.uv[i])),
        color: std::array::from_fn(|i| byte(a.color[i], b.color[i])),
        shade: std::array::from_fn(|i| byte(a.shade[i], b.shade[i])),
    }
}

type Flat = Vec<(Vec3, Vertex)>;

/// Cut a flat shape along one side of a box: what lies outside of it, and what may still be inside.
fn split(shape: &Flat, axis: usize, at: f32, sign: f32) -> (Flat, Flat) {
    let (mut outside, mut inside): (Flat, Flat) = (vec![], vec![]);
    for (i, a) in shape.iter().enumerate() {
        let b = &shape[(i + 1) % shape.len()];
        let (da, db) = ((a.0[axis] - at) * sign, (b.0[axis] - at) * sign);
        if da >= 0.0 { outside.push(*a) }
        if da <= 0.0 { inside.push(*a) }
        if da * db < 0.0 {
            let k = da / (da - db);
            let mut p = a.0.lerp(b.0, k);
            p[axis] = at;
            let v = (p, blend(&a.1, &b.1, k));
            outside.push(v);
            inside.push(v);
        }
    }
    (outside, inside)
}

fn area(s: &Flat) -> f32 {
    (1..s.len().max(2) - 1).map(|i| (s[i].0 - s[0].0).cross(s[i + 1].0 - s[0].0).length()).sum()
}

/// Take a box out of a list of flat shapes.
fn carve(shapes: Vec<Flat>, g: &Gap, took: &mut bool) -> Vec<Flat> {
    const NONE: f32 = 1e-6;
    let mut out = Vec::with_capacity(shapes.len());
    for s in shapes {
        let away = (0..3).any(|i| s.iter().all(|v| v.0[i] <= g.lo[i] + 1e-5) || s.iter().all(|v| v.0[i] >= g.hi[i] - 1e-5));
        if away {
            out.push(s);
            continue;
        }
        let mut rest = s.clone();
        let mut kept = vec![];
        for axis in 0..3 {
            for (at, sign) in [(g.lo[axis], -1.0), (g.hi[axis], 1.0)] {
                if rest.len() < 3 { break }
                let (outside, inside) = split(&rest, axis, at, sign);
                if outside.len() > 2 && area(&outside) > NONE { kept.push(outside) }
                rest = inside;
            }
        }
        // A shape that only passes by stays in one piece.
        if rest.len() < 3 || area(&rest) <= NONE {
            out.push(s);
        } else {
            *took = true;
            out.extend(kept);
        }
    }
    out
}

/// The faces that a hole opens: the ends of the courses, and what looks out above and below them.
fn edges(c: &Cut, boxes: &[Gap], hi: Vec3, lo: Vec3) -> Vec<Flat> {
    let mut out = vec![];
    if c.depth <= 0.0 {
        return out;
    }
    let front = boxes.first().map_or(0.0, |g| g.lo.z + c.deep);
    let mut face = |axis: usize, at: f32, sign: f32, other: usize, a: f32, b: f32, tone: f32| {
        let mut n = Vec3::ZERO;
        n[axis] = sign;
        let corner = |o: f32, z: f32| {
            let mut p = Vec3::ZERO;
            (p[axis], p[other], p.z) = (at, o, z);
            let k = |x: f32| ((x * tone).clamp(0.0, 1.0) * 255.0).round() as u8;
            (p, Vertex { position: [0.0; 3], normal: n.into(), tangent: [1.0, 0.0, 0.0, 1.0], uv: c.uv, color: [k(c.color[0]), k(c.color[1]), k(c.color[2]), 255], shade: [255; 4] })
        };
        let mut q = vec![corner(a, front), corner(b, front), corner(b, front - c.depth), corner(a, front - c.depth)];
        if (q[1].0 - q[0].0).cross(q[2].0 - q[0].0).dot(n) < 0.0 { q.reverse() }
        out.push(q);
    };
    for (i, g) in boxes.iter().enumerate() {
        let tone = |k: u64| 0.72 + 0.4 * random(c.seed, i as i64, 10 + k);
        let (al, ac) = (g.along, g.across);
        if !g.first { face(al, g.lo[al], 1.0, ac, g.lo[ac], g.hi[ac], tone(0)) }
        if !g.last { face(al, g.hi[al], -1.0, ac, g.lo[ac], g.hi[ac], tone(1)) }
        // Where the next course is wider or narrower.
        for (next, at, sign, end) in [(i.checked_sub(1), g.lo[ac], 1.0, lo[ac]), (Some(i + 1), g.hi[ac], -1.0, hi[ac])] {
            if (at - end).abs() < 1e-3 { continue }
            let n = next.and_then(|n| boxes.get(n)).filter(|n| (n.lo[ac] - at).abs().min((n.hi[ac] - at).abs()) < 1e-3);
            let (a, b) = n.map_or((g.hi[al], g.hi[al]), |n| (n.lo[al], n.hi[al]));
            for (from, to) in [(g.lo[al], a.min(g.hi[al])), (b.max(g.lo[al]), g.hi[al])] {
                if to - from > 1e-4 { face(ac, at, sign, al, from, to, tone(2)) }
            }
        }
    }
    out
}

/// A copy of a mesh with holes, each cut into what the ones before left.
pub fn cut(mesh: &Mesh, cuts: &[Cut]) -> Mesh {
    let mut shapes: Vec<Flat> = mesh.indices.chunks_exact(3).map(|t| t.iter().map(|i| (Vec3::ZERO, mesh.vertices[*i as usize])).collect()).collect();
    let corners: [Vec3; 8] = std::array::from_fn(|i| Vec3::new(if i & 1 == 0 { mesh.min.x } else { mesh.max.x }, if i & 2 == 0 { mesh.min.y } else { mesh.max.y }, if i & 4 == 0 { mesh.min.z } else { mesh.max.z }));
    let mut before: Vec<([Vec3; 3], Vec<Gap>)> = vec![];
    for c in cuts {
        let frame = c.frame();
        let into = |p: Vec3, f: &[Vec3; 3]| Vec3::from(f.map(|a| a.dot(p)));
        let (lo, hi) = corners.iter().map(|p| into(*p, &frame)).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
        let boxes = c.boxes(lo, hi);
        let place = |shapes: &mut Vec<Flat>, f: &[Vec3; 3]| for v in shapes.iter_mut().flatten() { v.0 = into(v.1.position.into(), f) };
        place(&mut shapes, &frame);
        let mut took = false;
        for g in &boxes {
            shapes = carve(shapes, g, &mut took);
        }
        if !took {
            continue;
        }
        let mut faces = edges(c, &boxes, hi, lo);
        for (_, v) in faces.iter_mut().flatten().map(|v| { let p = v.0; (p, v) }) {
            v.1.position = (frame[0] * v.0.x + frame[1] * v.0.y + frame[2] * v.0.z).into();
            let n = Vec3::from(v.1.normal);
            v.1.normal = (frame[0] * n.x + frame[1] * n.y + frame[2] * n.z).into();
        }
        // No edge where an older hole had taken the wall already.
        for (f, old) in &before {
            place(&mut faces, f);
            for g in old {
                faces = carve(faces, g, &mut took);
            }
        }
        shapes.extend(faces);
        before.push((frame, boxes));
    }
    let (mut vertices, mut indices) = (vec![], vec![]);
    for s in shapes {
        let first = vertices.len() as u32;
        indices.extend((1..s.len() as u32 - 1).flat_map(|i| [first, first + i, first + i + 1]));
        vertices.extend(s.into_iter().map(|v| v.1));
    }
    Mesh::new(vertices, indices)
}

/// `cuts` of a node, checked.
pub fn cuts(v: &Value) -> Result<Vec<Cut>, String> {
    v.as_list().iter().map(Cut::from_value).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitive;

    fn hole(at: Vec3, size: f32) -> Cut {
        Cut { at, normal: Vec3::Z, width: size, height: size, depth: 0.4, deep: 0.5, grain: (0.5, 0.25), rough: 0.5, seed: 3, color: [0.5; 4], uv: [5.0, 0.0] }
    }
    fn size(m: &Mesh, keep: impl Fn(Vec3) -> bool) -> f32 {
        m.indices.chunks_exact(3).map(|t| t.iter().map(|i| Vec3::from(m.vertices[*i as usize].position)).collect::<Vec<_>>()).map(|t| (t[1] - t[0]).cross(t[2] - t[0]) / 2.0).filter(|n| keep(n.normalize())).map(|n| n.length()).sum()
    }

    #[test]
    fn a_hole_takes_wall_and_shows_its_thickness() {
        let wall = primitive("quad", Vec3::new(8.0, 4.0, 1.0), 4);
        let c = cut(&wall, &[hole(Vec3::ZERO, 2.0)]);
        let left = size(&c, |n| n.z > 0.9);
        assert!((32.0 - left) > 2.0 && (32.0 - left) < 4.5, "took {}", 32.0 - left);
        // Bricks look into the hole from all four sides, as much from the left as from the right.
        let sides = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y].map(|d| size(&c, |n| n.dot(d) > 0.9));
        assert!((sides[0] - sides[1]).abs() < 1e-3 && (sides[2] - sides[3]).abs() < 1e-3 && sides[0] > 0.6 && sides[2] > 0.6, "{sides:?}");
        assert!(c.vertices.iter().all(|v| v.position[2] <= 1e-5 && v.position[2] >= -0.401));
    }

    #[test]
    fn holes_that_meet_leave_nothing_in_the_air() {
        let wall = primitive("quad", Vec3::new(8.0, 4.0, 1.0), 4);
        let (a, b) = (hole(Vec3::ZERO, 2.0), Cut { seed: 9, ..hole(Vec3::new(0.7, 0.0, 0.0), 2.0) });
        let one = cut(&wall, &[a.clone(), b.clone()]);
        let other = cut(&wall, &[b.clone(), a.clone()]);
        let front = |m: &Mesh| size(m, |n| n.z > 0.9);
        assert!((front(&one) - front(&other)).abs() < 1e-2);
        // Twice the same hole is that hole once.
        let once = cut(&wall, std::slice::from_ref(&a));
        let twice = cut(&wall, &[a.clone(), a]);
        assert!((size(&once, |_| true) - size(&twice, |_| true)).abs() < 1e-2);
    }

    #[test]
    fn what_a_hole_does_not_touch_stays_as_it_is() {
        let b = primitive("box", Vec3::splat(4.0), 4);
        assert_eq!(cut(&b, &[Cut { at: Vec3::new(0.0, 0.0, 40.0), ..hole(Vec3::ZERO, 2.0) }]).indices.len(), b.indices.len());
        // A hole in one wall leaves the one behind it.
        let c = cut(&b, &[Cut { at: Vec3::new(0.0, 0.0, 2.0), ..hole(Vec3::ZERO, 2.0) }]);
        assert!((size(&c, |n| n.z < -0.9) - 16.0).abs() < 1e-3);
    }

    #[test]
    fn mistakes_are_named() {
        let bad = Value::from_json(&serde_json::json!([{"at": [0, 0, 0], "radius": 2}]));
        assert!(cuts(&bad).unwrap_err().contains("no \"radius\""));
    }
}
