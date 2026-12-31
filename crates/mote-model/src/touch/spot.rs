//! A piece of surface that a hand can lie on.

use super::{matrix, Rows};
use crate::Mesh;
use glam::{Mat4, Vec3, Vec4};
use mote_core::glam;

/// How far around the middle of the palm the surface is known, in metres.
const AROUND: f32 = 0.17;

/// Triangles around a spot, in its frame.
#[derive(Clone, Default)]
pub struct Patch(pub Vec<[Vec3; 3]>);

/// A point on a surface as it is at rest: y goes straight out of it.
#[derive(Clone)]
pub struct Spot {
    /// From the frame of the spot to the space of the surface.
    pub frame: Mat4,
    /// What moves it: joints, and in w their share of it. The rest is where the corners of its triangle are, times that share: on a
    /// large triangle whose corners go different ways a place is between them, not where their mixed joints would bring it.
    /// Nothing for a thing that is rigid.
    pub moved: Vec<(usize, Vec4)>,
}

/// Where a ray meets a triangle from either side.
pub(super) fn meets(from: Vec3, way: Vec3, [a, b, c]: &[Vec3; 3]) -> Option<f32> {
    let (e, f) = (*b - *a, *c - *a);
    let p = way.cross(f);
    let det = e.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = from - *a;
    let u = s.dot(p) / det;
    let q = s.cross(e);
    let v = way.dot(q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| f.dot(q) / det)
}

/// Point of a triangle that is nearest to `p`.
pub fn nearest(p: Vec3, [a, b, c]: &[Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (*b - *a, *c - *a, p - *a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return *a;
    }
    let bp = p - *b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return *b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return *a + ab * (d1 / (d1 - d3));
    }
    let cp = p - *c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return *c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return *a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return *b + (*c - *b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let n = va + vb + vc;
    if n.abs() < 1e-20 { *a } else { *a + ab * (vb / n) + ac * (vc / n) }
}

impl Spot {
    /// The surface that is met first on the way from outside towards `at`. `out` is the way from there to the outside,
    /// `up` the way that x of the frame takes along the surface.
    pub(super) fn cast(triangles: impl Iterator<Item = (usize, [Vec3; 3])> + Clone, at: Vec3, out: Vec3, up: Vec3, metre: f32) -> Option<(Spot, usize)> {
        let far = 10.0 * metre;
        let from = at + out * far;
        let (which, t) = triangles.clone().filter_map(|(i, t)| Some((i, meets(from, -out, &t)?))).filter(|h| h.1 > 0.0 && h.1 < far * 1.02).min_by(|a, b| a.1.total_cmp(&b.1))?;
        let p = from - out * t;
        // Folds and single triangles say little about how the surface lies under a palm.
        let mut n = Vec3::ZERO;
        for (_, t) in triangles {
            let off = nearest(p, &t).distance(p) / metre;
            if off > 0.055 {
                continue;
            }
            let face = (t[1] - t[0]).cross(t[2] - t[0]);
            let face = if face.dot(out) < 0.0 { -face } else { face };
            // The far side of something thin is not what the palm lies on.
            if face.normalize_or_zero().dot(out) > 0.35 {
                // Only as much of a large triangle as lies under the palm.
                let most = 0.002 * metre * metre;
                n += face.clamp_length_max(most) * (1.0 - off / 0.055);
            }
        }
        let n = n.try_normalize().unwrap_or(out);
        let x = up.reject_from_normalized(n).try_normalize().unwrap_or_else(|| n.any_orthonormal_vector());
        let frame = Mat4::from_cols(x.extend(0.0), n.extend(0.0), x.cross(n).extend(0.0), p.extend(1.0));
        Some((Spot { frame, moved: vec![] }, which))
    }

    /// On a thing: the surface that a hand meets which comes from the side `from` towards `at`.
    pub fn on_mesh(meshes: &[&Mesh], at: Vec3, from: Vec3) -> Option<(Spot, Patch)> {
        let out = from.try_normalize()?;
        let corner = |m: &Mesh, i: u32| Vec3::from(m.vertices[i as usize].position);
        let all: Vec<[Vec3; 3]> = meshes.iter().flat_map(|m| m.indices.chunks_exact(3).map(move |t| [corner(m, t[0]), corner(m, t[1]), corner(m, t[2])])).collect();
        let up = if out.y.abs() > 0.9 { Vec3::Z } else { Vec3::Y };
        let (spot, _) = Spot::cast(all.iter().copied().enumerate(), at, out, up, 1.0)?;
        let patch = Patch::new(all.into_iter(), spot.frame, 1.0);
        Some((spot, patch))
    }

    /// Something thin that is held at `at` between thumb and forefinger, whose way from one to the other is `through`: the frame
    /// of a hand that points along `fingers` with its back to `back`, and where the two touch.
    pub fn pinched(meshes: &[&Mesh], at: Vec3, through: Vec3, back: Vec3, fingers: Vec3) -> Option<(Spot, Patch, [Vec3; 2])> {
        let through = through.try_normalize()?;
        let (under, _) = Spot::on_mesh(meshes, at, -through)?;
        let (over, _) = Spot::on_mesh(meshes, at, through)?;
        let x = fingers.try_normalize().unwrap_or(through);
        let y = back.reject_from_normalized(x).try_normalize().unwrap_or_else(|| x.any_orthonormal_vector());
        let frame = Mat4::from_cols(x.extend(0.0), y.extend(0.0), x.cross(y).extend(0.0), at.extend(1.0));
        let to = frame.inverse();
        let ends = [under, over].map(|s| to.transform_point3(s.frame.w_axis.truncate()));
        let corner = |m: &Mesh, i: u32| Vec3::from(m.vertices[i as usize].position);
        let all = meshes.iter().flat_map(|m| m.indices.chunks_exact(3).map(move |t| [corner(m, t[0]), corner(m, t[1]), corner(m, t[2])]));
        Some((Spot { frame, moved: vec![] }, Patch::new(all, frame, 1.0), ends))
    }

    /// A flat place of the world.
    pub fn flat(at: Vec3, out: Vec3) -> (Spot, Patch) {
        let n = out.normalize_or(Vec3::Y);
        let x = Vec3::Y.reject_from_normalized(n).try_normalize().unwrap_or(Vec3::Z);
        let r = AROUND * 1.5;
        let c = |x: f32, z: f32| Vec3::new(x * r, 0.0, z * r);
        let frame = Mat4::from_cols(x.extend(0.0), n.extend(0.0), x.cross(n).extend(0.0), at.extend(1.0));
        (Spot { frame, moved: vec![] }, Patch(vec![[c(-1.0, -1.0), c(-1.0, 1.0), c(1.0, 1.0)], [c(-1.0, -1.0), c(1.0, 1.0), c(1.0, -1.0)]]))
    }

    /// Where the spot is on a body in a pose, or on a thing.
    pub fn now(&self, rows: &Rows) -> Mat4 {
        if self.moved.is_empty() {
            return self.frame;
        }
        let m = self.moved.iter().fold(Mat4::ZERO, |m, (j, k)| m + matrix(rows, *j) * k.w);
        let f = m * self.frame;
        let at = self.moved.iter().fold(Vec4::ZERO, |p, (j, k)| p + matrix(rows, *j) * *k);
        let size = m.determinant().abs().cbrt();
        let (x, y) = (f.x_axis.truncate(), f.y_axis.truncate().normalize_or(Vec3::Y));
        let x = x.reject_from_normalized(y).normalize_or_zero();
        Mat4::from_cols((x * size).extend(0.0), (y * size).extend(0.0), (x.cross(y) * size).extend(0.0), at)
    }
}

impl Patch {
    /// The triangles near a spot whose frame is `spot`, in the space of the triangles.
    pub(super) fn new(triangles: impl Iterator<Item = [Vec3; 3]>, spot: Mat4, metre: f32) -> Patch {
        let (at, back) = (spot.w_axis.truncate(), spot.inverse());
        let (reach, bounds) = (AROUND * metre, |t: &[Vec3; 3]| (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2])));
        let may = |t: &[Vec3; 3]| { let (low, high) = bounds(t); at.clamp(low, high).distance_squared(at) < reach * reach };
        Patch(triangles.filter(|t| may(t) && nearest(at, t).distance(at) < reach).map(|t| t.map(|p| back.transform_point3(p))).collect())
    }

    /// How far a point in the frame of the spot is from the surface, below 0 inside.
    pub fn gap(&self, p: Vec3) -> f32 {
        // Next to an edge several triangles are equally near, and the one that looks most towards the point or away from it
        // knows the side. Beside an open hem none does: that is outside.
        let (mut best, mut side) = (f32::MAX, 0.0f32);
        for t in &self.0 {
            let off = p - nearest(p, t);
            let d = off.length();
            if d > best + 1e-5 {
                continue;
            }
            let towards = off.dot((t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero()) / d.max(1e-9);
            if d < best - 1e-5 || towards.abs() > side.abs() {
                side = towards;
            }
            best = best.min(d);
        }
        // What is inside has a surface above it. Beside a hem that stands off, its edge alone may look like the inside.
        let covered = || self.0.iter().any(|t| meets(p, Vec3::Y, t).is_some_and(|k| k > 0.0));
        if side < -0.35 && covered() { -best } else { best }
    }
}
