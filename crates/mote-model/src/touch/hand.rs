//! The palm and the fingers. A hand is laid on a [`super::Spot`] once: its fingers close until they touch, and from then on
//! they keep that shape for as long as the hand lies there.

use super::body::{bone, Body};
use super::spot::meets;
use super::{Patch, HANDS};
use crate::human::FINGERS;
use glam::{Mat4, Quat, Vec3};
use mote_core::glam;

/// How the hand lies: x along the fingers, y out of its back.
pub struct Hand {
    pub side: usize,
    /// From that frame to where the skin was made.
    pub(super) frame: Mat4,
    /// Middle of the palm on the skin, in the frame.
    palm: Vec3,
    /// The palm around it: along and across, and how high the skin is there.
    pad: Vec<Vec3>,
    pub(super) fingers: Vec<Finger>,
}

pub(super) struct Finger {
    /// Bones, and their joints in the frame of the hand.
    pub joints: Vec<(usize, Vec3)>,
    /// Bends towards the palm around this.
    pub axis: Vec3,
    thumb: bool,
    /// Balls that fill it: which joint moves them, middle and radius.
    balls: Vec<(usize, Vec3, f32)>,
}

/// A hand that lies on a surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Grasp {
    /// How the palm leans to lie flat where the surface is not.
    pub tilt: Quat,
    /// How far the palm keeps off, so that nothing of it is inside.
    pub lift: f32,
    /// How far before the middle of the palm the spot is.
    pub ahead: f32,
    /// How far each joint is bent, by finger, in radians; last how far the finger is swung towards the others.
    pub bends: Vec<[f32; 4]>,
}

impl Grasp {
    /// Between two, for fingers that point between the ways these were made for.
    pub fn mix(&self, b: &Grasp, k: f32) -> Grasp {
        let bends = self.bends.iter().zip(&b.bends).map(|(a, b)| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)).collect();
        Grasp { tilt: self.tilt.slerp(b.tilt, k), lift: self.lift + (b.lift - self.lift) * k, ahead: self.ahead, bends }
    }
}

/// How far the joints of a finger and of a thumb can bend, and in which measure they do.
const BENDS: [[f32; 3]; 2] = [[1.35, 1.65, 1.1], [0.6, 0.75, 0.9]];
/// Fingers and thumbs begin bent back, as far as they go.
const OPEN: [[f32; 3]; 2] = [[-0.4, -0.05, -0.05], [-0.75, -0.3, -0.2]];
const STEP: f32 = 0.03;

impl Hand {
    pub fn new(body: &Body, side: usize) -> Option<Hand> {
        let b = bone(HANDS[side]);
        let grip = body.grip(side)?;
        let (thumb, along) = (grip.y_axis.truncate(), -grip.z_axis.truncate());
        // Out of the back of the hand.
        let back = if side == 0 { thumb.cross(along) } else { along.cross(thumb) };
        let wrist = body.bound(b)?.w_axis.truncate();
        let frame = Mat4::from_cols(along.extend(0.0), back.extend(0.0), along.cross(back).extend(0.0), wrist.extend(1.0));
        let to = frame.inverse();
        let own = FINGERS + side * 15..FINGERS + side * 15 + 15;
        let mut fingers = vec![];
        let mut length = 0.0f32;
        for f in 0..5 {
            let bones: Vec<usize> = (0..3).map(|j| own.start + f * 3 + j).filter(|b| body.bound(*b).is_some()).collect();
            if bones.is_empty() {
                continue;
            }
            let joints: Vec<(usize, Vec3)> = bones.iter().map(|b| (*b, to.transform_point3(body.bound(*b).expect("filtered").w_axis.truncate()))).collect();
            if f > 0 {
                length = length.max(joints[0].1.x);
            }
            let last = joints.last().expect("not empty").1;
            let before = if joints.len() > 1 { joints[joints.len() - 2].1 } else { Vec3::ZERO };
            let way = (last - before).normalize_or(Vec3::X);
            let mut balls = vec![];
            for (j, (b, at)) in joints.iter().enumerate() {
                let skin: Vec<Vec3> = body.corners_of(|c| c == *b).map(|p| to.transform_point3(p)).collect();
                if skin.is_empty() {
                    continue;
                }
                let next = joints.get(j + 1).map_or_else(|| *at + way * skin.iter().map(|p| (*p - *at).dot(way)).fold(0.0, f32::max), |n| n.1);
                let line = (next - *at).normalize_or(way);
                let across = line.cross(Vec3::Y).normalize_or(Vec3::Z);
                let up = across.cross(line);
                // Where one bone moves two fingers, they lie side by side.
                let bounds = |v: Vec3| skin.iter().map(|p| (*p - *at).dot(v)).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
                let ((lo, hi), (left, right)) = (bounds(up), bounds(across));
                let r = ((hi - lo) * 0.5).clamp(0.004 * body.metre, 0.014 * body.metre);
                let rows = if right - left > 3.2 * r { vec![left + r, right - r] } else { vec![(left + right) * 0.5] };
                let long = at.distance(next);
                let n = ((long / (r * 1.6)).ceil() as usize).max(1);
                for i in 0..n {
                    let k = (i as f32 + 0.5) / n as f32;
                    // The tip is round, not cut off.
                    let k = if j + 1 == joints.len() { k * (1.0 - r / long.max(r)).max(0.3) } else { k };
                    balls.extend(rows.iter().map(|z| (j, *at + line * (long * k) + across * *z + up * (lo + hi) * 0.5, r)));
                }
            }
            let axis = if f == 0 { way.cross(Vec3::NEG_Y).normalize_or(Vec3::Z) } else { Vec3::NEG_Z };
            fingers.push(Finger { joints, axis, thumb: f == 0, balls });
        }
        if length <= 0.0 {
            length = 0.085 * body.metre;
        }
        let fleshy = |c: usize| c == b || own.contains(&c);
        let skin: Vec<[Vec3; 3]> = body.triangles_of(fleshy).map(|(_, t)| t.map(|p| to.transform_point3(p))).collect();
        let under = |x: f32, z: f32| {
            let from = Vec3::new(x, -length, z);
            skin.iter().filter_map(|t| meets(from, Vec3::Y, t)).filter(|t| *t > 0.0).reduce(f32::min).map(|t| from + Vec3::Y * t)
        };
        // The middle finger's side; the thumb is on the other.
        let middle = Vec3::new(length * 0.72, 0.0, 0.0);
        let palm = under(middle.x, middle.z).unwrap_or(middle - Vec3::Y * 0.014 * body.metre);
        let pad = [0.05, 0.28, 0.5, 0.75, 1.0].iter().flat_map(|x| [-0.3, -0.12, 0.08, 0.26, 0.42].map(|z| (x * length, z * length * if side == 0 { 1.0 } else { -1.0 }))).filter_map(|(x, z)| under(x, z)).filter(|p| (p.y - palm.y).abs() < 0.03 * body.metre).collect();
        Some(Hand { side, frame, palm, pad, fingers })
    }

    /// Lays the hand on the surface. `along` is where the fingers point in the frame of the spot, `size` how large the
    /// spot is for this hand. `ahead` is how many metres before the middle of the palm the spot is: small things lie under
    /// the fingers.
    pub fn lay(&self, near: &Patch, along: Vec3, size: f32, ahead: f32) -> Grasp {
        let palm = self.palm + Vec3::X * ahead;
        let mut tilt = Quat::IDENTITY;
        let mut patch = self.seen(near, turn(along), size);
        for _ in 0..3 {
            // The plane that lies best between the palm and what is below it.
            let gaps: Vec<Vec3> = self.under(&patch, palm).filter(|g| g.y.abs() < 0.045 * size.max(1.0)).collect();
            if gaps.len() < 4 {
                break;
            }
            let middle = gaps.iter().sum::<Vec3>() / gaps.len() as f32;
            let (mut xx, mut xz, mut zz, mut xy, mut zy) = (1e-9, 0.0, 1e-9, 0.0, 0.0);
            for g in &gaps {
                let d = *g - middle;
                (xx, xz, zz, xy, zy) = (xx + d.x * d.x, xz + d.x * d.z, zz + d.z * d.z, xy + d.x * d.y, zy + d.z * d.y);
            }
            let det = xx * zz - xz * xz;
            let (a, b) = ((xy * zz - zy * xz) / det, (zy * xx - xy * xz) / det);
            let next = tilt * Quat::from_rotation_arc(Vec3::Y, Vec3::new(-a, 1.0, -b).normalize());
            // More would bend the wrist and look like a claw.
            let (axis, angle) = next.to_axis_angle();
            tilt = Quat::from_axis_angle(axis, angle.min(0.5));
            patch = self.seen(near, turn(along) * tilt, size);
        }
        let lift = self.under(&patch, palm).map(|g| g.y).reduce(f32::max).unwrap_or(0.0).clamp(-0.02, 0.04);
        // From here on in the frame of the hand.
        let down = palm - Vec3::Y * lift;
        let bends = self.fingers.iter().map(|f| {
            let reach = f.balls.iter().map(|b| b.1.distance(f.joints[0].1) + b.2).fold(0.0, f32::max);
            let near: Vec<[Vec3; 3]> = patch.iter().filter(|(_, c, r)| (*c + down).distance(f.joints[0].1) < r + reach).map(|(t, ..)| t.map(|p| p + down)).collect();
            f.close(&near)
        }).collect();
        Grasp { tilt, lift, ahead, bends }
    }

    /// The surface as the hand sees it, from the middle of its palm: triangles, their middles and how large they are.
    fn seen(&self, near: &Patch, turn: Quat, size: f32) -> Vec<([Vec3; 3], Vec3, f32)> {
        let back = turn.inverse();
        near.0.iter().map(|t| {
            let t = t.map(|p| back * p * size);
            let c = (t[0] + t[1] + t[2]) / 3.0;
            (t, c, t.iter().map(|p| p.distance(c)).fold(0.0, f32::max))
        }).collect()
    }

    /// For each point of the palm how high the surface is above it.
    fn under<'a>(&'a self, patch: &'a [([Vec3; 3], Vec3, f32)], palm: Vec3) -> impl Iterator<Item = Vec3> + 'a {
        self.pad.iter().filter_map(move |p| {
            let p = *p - palm;
            let from = p.with_y(0.06);
            let t = patch.iter().filter_map(|(t, ..)| meets(from, Vec3::NEG_Y, t)).filter(|t| *t > 0.0).reduce(f32::min)?;
            Some(p.with_y(from.y - t - p.y))
        })
    }

    /// Where the hand is when it lies on a spot, in the space that `spot` leads to. `size` is that of the hand there.
    pub fn at(&self, spot: Mat4, along: Vec3, grasp: &Grasp, size: f32) -> Mat4 {
        let r = Quat::from_mat4(&unit(spot)) * turn(along) * grasp.tilt;
        let p = spot.w_axis.truncate() + r * ((Vec3::Y * grasp.lift - Vec3::X * grasp.ahead - self.palm) * size);
        Mat4::from_rotation_translation(r, p)
    }
}

impl Finger {
    /// Where each joint takes what hangs on it, in the frame of the hand.
    pub fn bent(&self, bends: &[f32; 4]) -> Vec<Mat4> {
        let first = self.joints[0].1;
        let mut m = around(first, Quat::from_rotation_y(bends[3] * first.z.signum()));
        self.joints.iter().zip(bends).map(|((_, at), b)| {
            m *= around(*at, Quat::from_axis_angle(self.axis, *b));
            m
        }).collect()
    }

    /// Bends all joints together, and holds those still that carry something which touches.
    fn close(&self, near: &[[Vec3; 3]]) -> [f32; 4] {
        let most = BENDS[self.thumb as usize];
        let open = OPEN[self.thumb as usize];
        let touches = |bends: &[f32; 4]| {
            let m = self.bent(bends);
            self.balls.iter().filter(|(j, p, r)| {
                let p = m[*j].transform_point3(*p);
                near.iter().any(|t| super::spot::nearest(p, t).distance_squared(p) < r * r)
            }).map(|b| b.0).max()
        };
        if near.is_empty() {
            // Nothing to close around: as a hand hangs.
            return if self.thumb { [0.1, 0.15, 0.15, 0.0] } else { [0.25, 0.35, 0.2, 0.0] };
        }
        // Where something is beside the hand, such as a neck, the finger goes to the others.
        let swings: &[f32] = if self.thumb { &[0.0, 0.3, 0.6, 0.9, 1.2] } else { &[0.0, 0.15, -0.15] };
        let mut bends = [open[0], open[1], open[2], 0.0];
        if let Some(s) = swings.iter().find(|s| touches(&[open[0], open[1], open[2], **s]).is_none()) {
            bends[3] = *s;
        }
        let mut free = 0;
        while free < self.joints.len() {
            let mut next = bends;
            let mut moved = false;
            for j in free..self.joints.len() {
                let to = (bends[j] + STEP * (most[j] - open[j])).min(most[j]);
                moved |= to > bends[j];
                next[j] = to;
            }
            if !moved {
                break;
            }
            match touches(&next) {
                Some(j) if j >= free => {
                    // The last one that touches stops, and all before it.
                    free = j + 1;
                }
                // Something before it touched already and cannot move any more.
                _ => bends = next,
            }
        }
        // Found nothing until it was a fist: rather a hand at ease.
        match free {
            0 if self.thumb => [0.1, 0.2, 0.15, 0.6],
            0 => [0.3, 0.4, 0.25, 0.0],
            _ => bends,
        }
    }
}

fn around(at: Vec3, turn: Quat) -> Mat4 {
    Mat4::from_translation(at) * Mat4::from_quat(turn) * Mat4::from_translation(-at)
}

/// Turns x to `along`, which lies in the surface.
fn turn(along: Vec3) -> Quat {
    Quat::from_rotation_y((-along.z).atan2(along.x))
}

fn unit(m: Mat4) -> Mat4 {
    let c = |v: glam::Vec4| v.truncate().normalize_or_zero().extend(0.0);
    Mat4::from_cols(c(m.x_axis), c(m.y_axis), c(m.z_axis), glam::Vec4::W)
}
