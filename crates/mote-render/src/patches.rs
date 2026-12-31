//! Large meshes in patches of at most some dozen triangles, so that only those are drawn that lie in the picture and turn
//! their face to it. A trial, see `render.patches`.
//!
//! A mesh that is long is cut into cells first, each of which chooses its own version for its distance. The cut goes
//! through the triangles, or two cells with different versions would leave holes between them. What was chosen is copied
//! into one list of indices for each picture, so a mesh still takes one call, with the shader and the vertices it always had.

use crate::scene3d::Frustum;
use mote_core::glam::Vec3;
use mote_model::Vertex;
use std::collections::HashMap;

/// Meshes with fewer triangles are drawn as they are.
pub const LEAST: usize = 800;
/// Triangles in a patch at most.
const MOST: usize = 96;
/// A cell is at least so many metres of the mesh wide. A tower or a roof is one: half of it finer than the rest would be seen.
const CELL: f32 = 16.0;
/// Cells are not worth it when the cuts make so many times more triangles.
const DEARER: f32 = 1.15;

struct Patch {
    center: Vec3,
    radius: f32,
    /// The middle of the ways that its triangles face, and the sine of how far they turn from it; 2 if they face all ways.
    axis: Vec3,
    spread: f32,
    first: u32,
    count: u32,
}

struct Cell {
    center: Vec3,
    radius: f32,
    /// How far each version is off, from fine to coarse. The first is the whole one.
    versions: Vec<(f32, Vec<Patch>)>,
}

pub struct Patches {
    indices: Vec<u32>,
    cells: Vec<Cell>,
}

/// From where a view looks.
#[derive(Clone, Copy)]
pub enum From {
    Point(Vec3),
    /// Along a direction of length 1, as sunlight falls.
    Along(Vec3),
}

/// Where a mesh stands: its rows as shaders get them, and its largest scale.
pub struct Place {
    pub rows: [[f32; 4]; 3],
    pub scale: f32,
    /// Metres by which its shader moves vertices at most.
    pub moves: f32,
}

impl Place {
    fn turn(&self, v: Vec3) -> Vec3 {
        Vec3::from(self.rows.map(|r| Vec3::new(r[0], r[1], r[2]).dot(v)))
    }
    fn at(&self, p: Vec3) -> Vec3 {
        self.turn(p) + Vec3::from(self.rows.map(|r| r[3]))
    }
    /// Turned and sized, but not squeezed: then what faces where stays true.
    fn even(&self) -> bool {
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|a| self.turn(a));
        let s = self.scale * self.scale;
        [x, y, z].iter().all(|a| (a.length_squared() - s).abs() < 0.01 * s) && [x.dot(y), y.dot(z), z.dot(x)].iter().all(|d| d.abs() < 0.01 * s)
    }
}

/// A view that chooses patches.
pub struct Eye<'a> {
    pub frustum: &'a Frustum,
    pub from: From,
    /// Something else that nothing is seen behind.
    pub hidden: &'a dyn Fn(Vec3, f32) -> bool,
}

impl Patches {
    /// `versions`: how far each is off, and its triangles, the whole one first. New vertices go behind `vertices`.
    pub fn new(vertices: &mut Vec<Vertex>, versions: &[(f32, &[u32])]) -> Patches {
        let known = vertices.len();
        let it = Self::cut(vertices, versions, true);
        let count = |v: usize| it.cells.iter().flat_map(|c| &c.versions[v].1).map(|p| p.count).sum::<u32>() as f32;
        if (0..versions.len()).all(|v| count(v) <= versions[v].1.len() as f32 * DEARER) {
            return it;
        }
        vertices.truncate(known);
        Self::cut(vertices, versions, false)
    }

    fn cut(vertices: &mut Vec<Vertex>, versions: &[(f32, &[u32])], cells: bool) -> Patches {
        let mut it = Patches { indices: vec![], cells: vec![] };
        let (lo, hi) = bounds(vertices, versions[0].1);
        let count = if cells && versions.len() > 1 { ((hi - lo) / CELL).floor().clamp(Vec3::ONE, Vec3::new(16.0, 1.0, 16.0)) } else { Vec3::ONE };
        let mut parts: Vec<Vec<Vec<u32>>> = versions.iter().map(|v| vec![v.1.to_vec()]).collect();
        let mut made = HashMap::new();
        for axis in 0..3 {
            let n = count[axis] as usize;
            for v in &mut parts {
                *v = std::mem::take(v).into_iter().flat_map(|mut rest| {
                    let mut out = vec![];
                    for k in 1..n {
                        let (low, high) = split(vertices, &rest, axis, lo[axis] + (hi[axis] - lo[axis]) * k as f32 / n as f32, &mut made);
                        out.push(low);
                        rest = high;
                    }
                    out.push(rest);
                    out
                }).collect();
            }
        }
        for c in 0..parts[0].len() {
            let all: Vec<u32> = parts.iter().flat_map(|v| v[c].iter().copied()).collect();
            if all.is_empty() {
                continue;
            }
            let (lo, hi) = bounds(vertices, &all);
            let versions = versions.iter().zip(&parts).map(|(v, p)| (v.0, it.gather(vertices, &p[c]))).collect();
            it.cells.push(Cell { center: (lo + hi) / 2.0, radius: lo.distance(hi) / 2.0, versions });
        }
        it
    }

    /// Triangles that face about the same way and lie near each other.
    fn gather(&mut self, vertices: &[Vertex], indices: &[u32]) -> Vec<Patch> {
        let at = |i: u32| Vec3::from(vertices[i as usize].position);
        // For each side of a cube nine fields: the narrower the ways in a patch, the sooner all of it turns away.
        let mut ways: Vec<Vec<(Vec3, Vec3, [u32; 3])>> = vec![vec![]; 54];
        for t in indices.chunks_exact(3) {
            let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
            let n = (b - a).cross(c - a).normalize_or_zero();
            if n == Vec3::ZERO {
                continue;
            }
            let k = n.abs().max_position();
            let field = |axis: usize| (n[axis] / n[k].abs()).round() as i32 + 1;
            ways[(k * 2 + (n[k] < 0.0) as usize) * 9 + (field((k + 1) % 3) * 3 + field((k + 2) % 3)) as usize].push(((a + b + c) / 3.0, n, [t[0], t[1], t[2]]));
        }
        let mut out = vec![];
        for w in &mut ways {
            let mut todo = vec![&mut w[..]];
            while let Some(t) = todo.pop() {
                if t.len() > MOST {
                    let (lo, hi) = t.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), t| (l.min(t.0), h.max(t.0)));
                    let axis = (hi - lo).max_position();
                    let half = t.len() / 2;
                    t.select_nth_unstable_by(half, |a, b| a.0[axis].total_cmp(&b.0[axis]));
                    let (a, b) = t.split_at_mut(half);
                    todo.extend([b, a]);
                } else if !t.is_empty() {
                    let first = self.indices.len() as u32;
                    self.indices.extend(t.iter().flat_map(|t| t.2));
                    let (lo, hi) = bounds(vertices, &self.indices[first as usize..]);
                    let axis = t.iter().map(|t| t.1).sum::<Vec3>().normalize_or_zero();
                    let least = t.iter().map(|t| t.1.dot(axis)).fold(1.0, f32::min);
                    out.push(Patch { center: (lo + hi) / 2.0, radius: lo.distance(hi) / 2.0, axis, spread: if least > 0.1 { (1.0 - least * least).max(0.0).sqrt() } else { 2.0 }, first, count: t.len() as u32 * 3 });
                }
            }
        }
        out
    }

    /// Add the triangles to `out` that a view needs. `off`: metres by which a cell may be off, by its middle and radius.
    pub fn choose(&self, eye: &Eye, place: &Place, both_sides: bool, off: impl Fn(Vec3, f32) -> f32, out: &mut Vec<u32>) {
        let turns = !both_sides && place.even();
        // What is bent a little also turns a little.
        let bent = if place.moves > 0.0 { 0.15 } else { 1e-3 };
        for c in &self.cells {
            let (at, radius) = (place.at(c.center), c.radius * place.scale + place.moves);
            if !eye.frustum.sees(at, radius) {
                continue;
            }
            let off = off(at, radius) / place.scale;
            let version = c.versions.iter().rev().find(|v| v.0 <= off).unwrap_or(&c.versions[0]);
            for p in &version.1 {
                let (at, radius) = (place.at(p.center), p.radius * place.scale + place.moves);
                if turns && p.spread < 1.0 {
                    let axis = place.turn(p.axis) / place.scale;
                    let away = match eye.from {
                        From::Along(way) => way.dot(axis) >= p.spread + bent,
                        From::Point(from) => (at - from).dot(axis) >= (p.spread + bent) * at.distance(from) + radius,
                    };
                    if away {
                        continue;
                    }
                }
                if eye.frustum.sees(at, radius) && !(eye.hidden)(at, radius) {
                    out.extend(&self.indices[p.first as usize..(p.first + p.count) as usize]);
                }
            }
        }
    }
}

fn bounds(vertices: &[Vertex], indices: &[u32]) -> (Vec3, Vec3) {
    indices.iter().map(|i| Vec3::from(vertices[*i as usize].position)).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)))
}

/// Cuts triangles in two at a height along an axis. `made`: vertices on edges that were cut before, so that both sides
/// and all neighbours use the same.
fn split(vertices: &mut Vec<Vertex>, indices: &[u32], axis: usize, height: f32, made: &mut HashMap<(u32, u32, usize, u32), u32>) -> (Vec<u32>, Vec<u32>) {
    let (mut low, mut high) = (vec![], vec![]);
    for t in indices.chunks_exact(3) {
        let d = [0, 1, 2].map(|k| vertices[t[k] as usize].position[axis] - height);
        if d.iter().all(|d| *d <= 0.0) {
            low.extend(t);
        } else if d.iter().all(|d| *d >= 0.0) {
            high.extend(t);
        } else {
            let (mut under, mut over) = (vec![], vec![]);
            for k in 0..3 {
                let (i, j) = (k, (k + 1) % 3);
                if d[i] <= 0.0 {
                    under.push(t[i]);
                }
                if d[i] >= 0.0 {
                    over.push(t[i]);
                }
                if d[i] * d[j] < 0.0 {
                    let (a, b) = (t[i].min(t[j]), t[i].max(t[j]));
                    let v = *made.entry((a, b, axis, height.to_bits())).or_insert_with(|| {
                        let v = between(&vertices[a as usize], &vertices[b as usize], axis, height);
                        vertices.push(v);
                        vertices.len() as u32 - 1
                    });
                    under.push(v);
                    over.push(v);
                }
            }
            for (from, to) in [(under, &mut low), (over, &mut high)] {
                (1..from.len().saturating_sub(1)).for_each(|k| to.extend([from[0], from[k], from[k + 1]]));
            }
        }
    }
    (low, high)
}

fn between(a: &Vertex, b: &Vertex, axis: usize, height: f32) -> Vertex {
    // Two vertices at one place, for two faces, must give the same place again: always from the smaller one.
    let (a, b) = if a.position.map(f32::to_bits) <= b.position.map(f32::to_bits) { (a, b) } else { (b, a) };
    let k = (height - a.position[axis]) / (b.position[axis] - a.position[axis]);
    let mix = |x: f32, y: f32| x + (y - x) * k;
    let byte = |x: u8, y: u8| mix(x as f32, y as f32).round() as u8;
    let mut v = *a;
    v.position = std::array::from_fn(|i| if i == axis { height } else { mix(a.position[i], b.position[i]) });
    v.normal = Vec3::from(a.normal).lerp(b.normal.into(), k).normalize_or(a.normal.into()).into();
    v.tangent = std::array::from_fn(|i| if i == 3 { a.tangent[3] } else { mix(a.tangent[i], b.tangent[i]) });
    v.uv = std::array::from_fn(|i| mix(a.uv[i], b.uv[i]));
    v.color = std::array::from_fn(|i| byte(a.color[i], b.color[i]));
    v.shade = std::array::from_fn(|i| byte(a.shade[i], b.shade[i]));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use mote_core::glam::Mat4;

    /// A box of 40 by 4 by 4 metres with faces of many triangles, and a version of twelve.
    fn long() -> (Vec<Vertex>, Vec<u32>, Vec<u32>) {
        let (mut v, mut fine, mut coarse) = (vec![], vec![], vec![]);
        let half = Vec3::new(20.0, 2.0, 2.0);
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let n = Vec3::AXES[axis] * side;
                let (a, b) = (Vec3::AXES[(axis + 1) % 3] * side, Vec3::AXES[(axis + 2) % 3]);
                for (steps, to) in [(16u32, &mut fine), (1, &mut coarse)] {
                    let first = v.len() as u32;
                    for i in 0..=steps {
                        for k in 0..=steps {
                            let p = (n + a * (i as f32 / steps as f32 * 2.0 - 1.0) + b * (k as f32 / steps as f32 * 2.0 - 1.0)) * half;
                            v.push(Vertex { position: p.into(), normal: n.into(), tangent: [1.0, 0.0, 0.0, 1.0], uv: [p.x, 7.0], color: [255; 4], shade: [255; 4] });
                        }
                    }
                    for i in 0..steps {
                        for k in 0..steps {
                            let q = |i: u32, k: u32| first + i * (steps + 1) + k;
                            to.extend([q(i, k), q(i + 1, k), q(i + 1, k + 1), q(i, k), q(i + 1, k + 1), q(i, k + 1)]);
                        }
                    }
                }
            }
        }
        (v, fine, coarse)
    }
    fn area(v: &[Vertex], l: &[u32]) -> f32 {
        l.chunks_exact(3).map(|t| { let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(v[t[k] as usize].position)); (b - a).cross(c - a).length() / 2.0 }).sum()
    }
    const HERE: Place = Place { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], scale: 1.0, moves: 0.0 };
    /// Sees all from -100 to 100.
    fn all() -> Frustum {
        Frustum::new(Mat4::from_cols_array(&[0.01, 0.0, 0.0, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.0, 0.005, 0.0, 0.0, 0.0, 0.5, 1.0]))
    }

    #[test]
    fn nothing_is_lost_at_the_cuts() {
        let (mut v, fine, coarse) = long();
        let p = Patches::new(&mut v, &[(0.0, &fine), (0.1, &coarse)]);
        let f = all();
        let whole = 2.0 * (40.0 * 4.0 * 2.0 + 16.0);
        // Fine on the left, coarse on the right, and every cell fits its neighbours.
        for off in [0.0, 1.0] {
            let mut out = vec![];
            p.choose(&Eye { frustum: &f, from: From::Along(Vec3::X), hidden: &|_, _| false }, &HERE, true, |_, _| off, &mut out);
            assert!((area(&v, &out) - whole).abs() < 0.01, "{}", area(&v, &out));
        }
        let mut out = vec![];
        p.choose(&Eye { frustum: &f, from: From::Along(Vec3::X), hidden: &|_, _| false }, &HERE, true, |c, _| if c.x < 0.0 { 0.0 } else { 1.0 }, &mut out);
        assert!((area(&v, &out) - whole).abs() < 0.01 && out.len() < fine.len(), "{}", area(&v, &out));
        assert!(v.iter().all(|v| v.uv[1] == 7.0), "what is the same along an edge stays exactly that");
    }

    #[test]
    fn only_what_turns_away_or_lies_outside_is_left_out() {
        let (mut v, fine, _) = long();
        let p = Patches::new(&mut v, &[(0.0, &fine)]);
        let count = |f: &Frustum, from, place: &Place| {
            let mut out = vec![];
            p.choose(&Eye { frustum: f, from, hidden: &|_, _| false }, place, false, |_, _| 0.0, &mut out);
            (area(&v, &out), out)
        };
        // Light that falls straight down reaches the roof only; the walls stand edge on and may stay.
        let (seen, out) = count(&all(), From::Along(Vec3::NEG_Y), &HERE);
        assert!(out.chunks_exact(3).any(|t| v[t[0] as usize].normal[1] > 0.9) && !out.chunks_exact(3).any(|t| v[t[0] as usize].normal[1] < -0.9), "{seen}");
        // From a corner three sides are seen; each triangle that faces the eye must be there.
        let eye = Vec3::new(30.0, 20.0, 25.0);
        let (_, out) = count(&all(), From::Point(eye), &HERE);
        let faces = |t: &[u32]| { let v = &v[t[0] as usize]; Vec3::from(v.normal).dot(eye - Vec3::from(v.position)) > 0.0 };
        assert_eq!(out.chunks_exact(3).filter(|t| faces(t)).count(), fine.chunks_exact(3).filter(|t| faces(t)).count());
        assert!(out.len() < fine.len() * 6 / 10, "{} of {}", out.len(), fine.len());
        // In a mirror the other three.
        let mirror = Place { rows: [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], scale: 1.0, moves: 0.0 };
        let (_, out) = count(&all(), From::Point(eye), &mirror);
        assert!(out.chunks_exact(3).any(|t| v[t[0] as usize].normal[0] < -0.9) && !out.chunks_exact(3).any(|t| v[t[0] as usize].normal[0] > 0.9));
        // Only the right end.
        let right = Frustum::new(Mat4::from_cols_array(&[0.1, 0.0, 0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.0, 0.05, 0.0, -2.0, 0.0, 0.5, 1.0]));
        let (seen, _) = count(&right, From::Point(eye), &HERE);
        assert!(seen > 16.0 && seen < 200.0, "{seen}");
    }
}
