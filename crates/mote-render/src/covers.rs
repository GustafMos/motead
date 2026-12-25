//! What stands wholly behind solid things, such as the houses of a street, is not drawn for the camera. Its shadow is.
//!
//! The solid boxes are painted into a small picture of depths first. Then a thing is hidden if all of its place in that
//! picture is nearer than the thing itself. In doubt it counts as seen.

use crate::scene3d::Camera;
use mote_core::glam::{Mat4, Vec2, Vec3};

/// A box through which nobody can see.
#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub m: Mat4,
    pub low: Vec3,
    pub high: Vec3,
}

impl Solid {
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|i| self.m.transform_point3(Vec3::new([self.low, self.high][i & 1].x, [self.low, self.high][i >> 1 & 1].y, [self.low, self.high][i >> 2].z)))
    }
    pub fn center(&self) -> Vec3 {
        self.m.transform_point3((self.low + self.high) / 2.0)
    }
    pub fn radius(&self) -> f32 {
        self.center().distance(self.corners()[0])
    }
}

const WIDE: usize = 480;
const HIGH: usize = 270;

pub struct Covers {
    cam: Camera,
    /// The depth behind which nothing can be seen, for each point. Empty without anything solid.
    depth: Vec<f32>,
}

impl Covers {
    pub fn new<'a>(cam: &Camera, solids: impl Iterator<Item = &'a Solid>) -> Covers {
        let mut it = Covers { cam: cam.clone(), depth: vec![] };
        if !cam.orthogonal {
            solids.for_each(|s| it.paint(s));
        }
        it
    }

    /// To the right, down and into the depth.
    fn seen_from_here(&self, p: Vec3) -> Vec3 {
        let p = p - self.cam.pos;
        Vec3::new(p.dot(self.cam.right), -p.dot(self.cam.up), p.dot(self.cam.forward))
    }

    fn on_picture(&self, p: Vec3) -> Vec2 {
        Vec2::new((p.x / p.z / self.cam.half.x + 1.0) * WIDE as f32 / 2.0, (p.y / p.z / self.cam.half.y + 1.0) * HIGH as f32 / 2.0)
    }

    fn paint(&mut self, s: &Solid) {
        let c = s.corners().map(|p| self.seen_from_here(p));
        let near = self.cam.near.max(0.05);
        let far = c.iter().map(|p| p.z).fold(0.0, f32::max);
        let at = s.m.inverse().transform_point3(self.cam.pos);
        if far <= near || at.cmpge(s.low - near * 2.0).all() && at.cmple(s.high + near * 2.0).all() {
            return;
        }
        // The outline of what lies before the camera: corners there, and edges where they come through the near plane.
        let mut points: Vec<Vec2> = c.iter().filter(|p| p.z > near).map(|p| self.on_picture(*p)).collect();
        for (i, j) in (0..8).flat_map(|i| [1, 2, 4].into_iter().filter(move |b| i & b == 0).map(move |b| (i, i | b))) {
            if (c[i].z > near) != (c[j].z > near) {
                points.push(self.on_picture(c[i].lerp(c[j], (near - c[i].z) / (c[j].z - c[i].z)).with_z(near)));
            }
        }
        let hull = outline(points);
        let (top, bottom) = hull.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        let first = (top - 0.5).ceil().max(0.0) as usize;
        for y in first..HIGH {
            let v = y as f32 + 0.5;
            if v > bottom {
                break;
            }
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            for (a, b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
                if (a.y <= v) != (b.y <= v) {
                    let x = a.x + (b.x - a.x) * (v - a.y) / (b.y - a.y);
                    (left, right) = (left.min(x), right.max(x));
                }
            }
            let (l, r) = ((left - 0.5).ceil().max(0.0), (right - 0.5).floor().min(WIDE as f32 - 1.0));
            if l > r {
                continue;
            }
            if self.depth.is_empty() {
                self.depth = vec![f32::INFINITY; WIDE * HIGH];
            }
            for d in &mut self.depth[y * WIDE + l as usize..=y * WIDE + r as usize] {
                *d = d.min(far);
            }
        }
    }

    /// Whether nothing of a ball can be seen.
    pub fn hides(&self, center: Vec3, radius: f32) -> bool {
        let p = self.seen_from_here(center);
        let (near, far) = (p.z - radius, p.z + radius);
        if self.depth.is_empty() || near <= self.cam.near {
            return false;
        }
        let range = |x: f32, half: f32, size: usize| {
            let on = |v: f32| (v / half + 1.0) * size as f32 / 2.0;
            // One point more on each side, since those were painted that are covered in their middle.
            let (lo, hi) = (on(((x - radius) / near).min((x - radius) / far)) - 1.0, on(((x + radius) / near).max((x + radius) / far)) + 1.0);
            (lo.max(0.0) as usize, (hi.max(0.0) as usize).min(size - 1))
        };
        let ((x0, x1), (y0, y1)) = (range(p.x, self.cam.half.x, WIDE), range(p.y, self.cam.half.y, HIGH));
        x0 <= x1 && y0 <= y1 && (y0..=y1).all(|y| self.depth[y * WIDE + x0..=y * WIDE + x1].iter().all(|d| *d < near))
    }
}

/// The convex outline of points.
fn outline(mut p: Vec<Vec2>) -> Vec<Vec2> {
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = &Vec2>| {
        let mut out: Vec<Vec2> = vec![];
        for q in points {
            while out.len() > 1 && (out[out.len() - 1] - out[out.len() - 2]).perp_dot(*q - out[out.len() - 1]) <= 0.0 {
                out.pop();
            }
            out.push(*q);
        }
        out.pop();
        out
    };
    let mut out = half(&mut p.iter());
    out.extend(half(&mut p.iter().rev()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(at: Vec3, solids: &[Solid]) -> Covers {
        let cam = Camera::new(Mat4::from_translation(at), Vec3::ZERO, Vec2::new(0.8, 0.45), false, 0.05, 1000.0, (Vec2::ZERO, Vec2::new(1920.0, 1080.0)));
        Covers::new(&cam, solids.iter())
    }

    fn house(x: f32, z: f32) -> Solid {
        Solid { m: Mat4::from_translation(Vec3::new(x, 0.0, z)), low: Vec3::new(-4.0, 0.0, -5.0), high: Vec3::new(4.0, 8.0, 5.0) }
    }

    #[test]
    fn only_what_is_wholly_behind_houses_is_hidden() {
        let c = covers(Vec3::new(0.0, 1.7, 0.0), &[house(0.0, -20.0), house(8.0, -20.0)]);
        assert!(c.hides(Vec3::new(0.0, 1.0, -40.0), 1.0));
        // The joint between two houses that touch lets nothing through.
        assert!(c.hides(Vec3::new(8.0, 1.0, -40.0), 1.0));
        for (seen, why) in [(Vec3::new(0.0, 1.0, -10.0), "before it"), (Vec3::new(0.0, 25.0, -40.0), "looks over the roof"), (Vec3::new(-10.0, 1.0, -40.0), "looks out at the side"), (Vec3::new(0.0, 1.0, -20.0), "inside")] {
            assert!(!c.hides(seen, 1.0), "{why}");
        }
        assert!(!c.hides(Vec3::new(0.0, 1.0, -40.0), 30.0), "too large");
    }

    #[test]
    fn a_wall_right_beside_the_camera_hides_what_is_behind_it() {
        // The house reaches behind the camera.
        let c = covers(Vec3::new(-4.5, 1.7, 0.0), &[house(0.0, -3.0)]);
        assert!(c.hides(Vec3::new(6.0, 1.7, -14.0), 0.5));
        assert!(!c.hides(Vec3::new(-6.0, 1.7, -14.0), 0.5));
        // From inside a house nothing is hidden.
        assert!(!covers(Vec3::new(0.0, 1.7, -3.0), &[house(0.0, -3.0)]).hides(Vec3::new(0.0, 1.7, -30.0), 0.5));
    }
}
