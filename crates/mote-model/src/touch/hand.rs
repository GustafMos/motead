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
    /// How far beside it, along z.
    pub aside: f32,
    /// How far each joint is bent, by finger, in radians; last how far the finger is swung towards the others.
    pub bends: Vec<[f32; 4]>,
}

impl Grasp {
    /// Between two, for fingers that point between the ways these were made for.
    pub fn mix(&self, b: &Grasp, k: f32) -> Grasp {
        let bends = self.bends.iter().zip(&b.bends).map(|(a, b)| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)).collect();
        // Closed in two different ways, half of each would go through the thing.
        if self.bends.iter().zip(&b.bends).any(|(a, b)| (0..4).any(|i| (a[i] - b[i]).abs() > 0.25)) {
            return if k < 0.5 { self.clone() } else { b.clone() };
        }
        Grasp { tilt: self.tilt.slerp(b.tilt, k), lift: self.lift + (b.lift - self.lift) * k, ahead: self.ahead, aside: self.aside, bends }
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
    /// the fingers. `round` is for a handle: the fingers go around it as far as they can, instead of stopping where one tip meets it.
    pub fn lay(&self, near: &Patch, along: Vec3, size: f32, ahead: f32, round: bool) -> Grasp {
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
        // A handle lies on the roots of the fingers, which stand out from the palm: only so there is room to close around it.
        let lift = if round { lift + 0.01 } else { lift };
        // From here on in the frame of the hand.
        let down = palm - Vec3::Y * lift;
        let bends = self.fingers.iter().map(|f| {
            let reach = f.balls.iter().map(|b| b.1.distance(f.joints[0].1) + b.2).fold(0.0, f32::max);
            let near: Vec<[Vec3; 3]> = patch.iter().filter(|(_, c, r)| (*c + down).distance(f.joints[0].1) < r + reach).map(|(t, ..)| t.map(|p| p + down)).collect();
            let bends = f.close(&near);
            if round { f.wrap(&near, bends) } else { bends }
        }).collect();
        Grasp { tilt, lift, ahead, aside: 0.0, bends }
    }

    /// Holds something between thumb and forefinger, the others beside the forefinger or, if it is too short for them, curled up: `low` is where the thumb presses and `high` where
    /// the forefinger does. The frame of the spot is roughly that of the hand: x along the fingers, y out of its back.
    pub fn pinch(&self, near: &Patch, [low, high]: [Vec3; 2], size: f32, flat: bool) -> Grasp {
        let seen = self.seen(near, Quat::IDENTITY, size);
        let (low, high) = (low * size, high * size);
        let out = (high - low).normalize_or(Vec3::X);
        let part = |thumb: bool| self.fingers.iter().position(|f| f.thumb == thumb);
        let mut bends: Vec<[f32; 4]> = self.fingers.iter().enumerate().map(|(i, f)| if f.thumb { [0.1, 0.2, 0.15, 0.6] } else { let k = (i as f32 - 2.0).max(0.0) * 0.08; [1.15 + k, 1.4 + k, 0.75, 0.0] }).collect();
        let (Some(t), Some(i)) = (part(true), part(false)) else { return self.lay(near, Vec3::X, size, 0.0, false) };
        // For thumb and forefinger how far each joint goes, and where it is at ease.
        const LEAST: [[f32; 4]; 2] = [[-0.5, -0.1, -0.1, 0.0], [0.1, 0.25, 0.1, -0.35]];
        // Fingers that are closed go beside each other as the middle one does.
        let way = |f: &Finger| f.joints.get(1).map_or(0.0, |j| { let d = j.1 - f.joints[0].1; d.z.atan2(d.x) });
        let middle_way = self.fingers.iter().filter(|f| !f.thumb).nth(1).map_or(0.0, way);
        let closed = |f: &Finger| (way(f) - middle_way).clamp(-0.35, 0.35) * f.joints[0].1.z.signum();
        let easy: [[f32; 4]; 2] = if flat { [[0.1, 0.15, 0.1, 0.5], [0.6, 0.55, 0.3, closed(&self.fingers[i])]] } else { [[0.15, 0.3, 0.3, 0.7], [0.75, 1.0, 0.55, 0.0]] };
        const MOST: [[f32; 4]; 2] = [[0.7, 0.8, 0.9, 1.4], [1.35, 1.6, 0.9, 0.35]];
        let both = [t, i];
        let tip = |f: usize| self.fingers[f].balls.last().copied();
        let (Some(a), Some(b)) = (tip(t), tip(i)) else { return self.lay(near, Vec3::X, size, 0.0, false) };
        // Eight bends, how the hand leans, and where the middle of what it holds is in the frame of the hand.
        let mut x = [0.0f32; 14];
        (0..8).for_each(|k| x[k] = easy[k / 4][k % 4]);
        let middle = (low + high) * 0.5;
        let place = |x: &[f32; 14]| both.map(|f| self.fingers[f].bent(x[if f == t { 0..4 } else { 4..8 }].try_into().expect("four")));
        let start = {
            let m = place(&x);
            (m[0][a.0].transform_point3(a.1) + m[1][b.0].transform_point3(b.1)) * 0.5
        };
        (x[11], x[12], x[13]) = (start.x, start.y, start.z);
        let cm = 100.0;
        let cost = |x: &[f32; 14], solid: bool| {
            let m = place(x);
            let lean = Quat::from_scaled_axis(Vec3::new(x[8], x[9], x[10])).inverse();
            let at = Vec3::new(x[11], x[12], x[13]);
            let to = |p: Vec3| lean * (p - middle) + at;
            let off = m[0][a.0].transform_point3(a.1).distance_squared(to(low - out * a.2)) + m[1][b.0].transform_point3(b.1).distance_squared(to(high + out * b.2));
            let mut c = 6.0 * off * cm * cm;
            for k in 0..8 {
                c += if flat { 1.5 } else { 0.35 } * (x[k] - easy[k / 4][k % 4]).powi(2);
            }
            c += 1.2 * Vec3::new(x[8], x[9], x[10]).length_squared();
            if solid {
                let mut inside = |p: Vec3, r: f32| {
                    let p = lean.inverse() * (p - at) + middle;
                    let near = seen.iter().filter(|(_, c, l)| c.distance_squared(p) < (l + r).powi(2)).map(|(t, ..)| super::spot::nearest(p, t).distance_squared(p)).fold(r * r, f32::min);
                    c += 5.0 * ((r - near.sqrt()) * cm).powi(2);
                };
                for (f, m) in both.iter().zip(&m) {
                    self.fingers[*f].balls.iter().for_each(|(j, p, r)| inside(m[*j].transform_point3(*p), *r * 0.9));
                }
                // The palm is as thick as a finger.
                self.pad.iter().for_each(|p| inside(*p + Vec3::Y * 0.008, 0.009));
            }
            c
        };
        for solid in [false, true] {
            let mut step = if solid { 0.12 } else { 0.3 };
            let mut now = cost(&x, solid);
            while step > 0.01 {
                let before = now;
                for k in 0..14 {
                    for way in [1.0, -1.0] {
                        let mut y = x;
                        y[k] += way * step * if k >= 11 { 0.05 } else { 1.0 };
                        if k < 8 {
                            y[k] = y[k].clamp(LEAST[k / 4][k % 4], MOST[k / 4][k % 4]);
                        } else if k < 11 {
                            y[k] = y[k].clamp(-0.6, 0.6);
                        }
                        let c = cost(&y, solid);
                        if c < now {
                            (x, now) = (y, c);
                            break;
                        }
                    }
                }
                if now > before * 0.99 {
                    step *= 0.5;
                }
            }
        }
        bends[t] = x[0..4].try_into().expect("four");
        bends[i] = x[4..8].try_into().expect("four");
        let tilt = Quat::from_scaled_axis(Vec3::new(x[8], x[9], x[10]));
        // Along something long, such as a flute, the others lie beside the forefinger, if there is a place for each.
        let at = Vec3::new(x[11], x[12], x[13]);
        let here: Vec<[Vec3; 3]> = seen.iter().map(|(t, ..)| t.map(|p| tilt.inverse() * (p - middle) + at)).collect();
        let beside: Vec<Option<[f32; 4]>> = self.fingers.iter().enumerate().filter(|(k, _)| !both.contains(k)).map(|(_, f)| {
            let way = |k: f32| [0, 1, 2, 3].map(|j| if j < 3 { (bends[i][j] * k).min(BENDS[0][j] * 0.95) } else { 0.0 });
            // How far the finger is from just touching, whichever part of it does.
            let off = |b: &[f32; 4]| {
                let m = f.bent(b);
                f.balls.iter().filter(|b| b.0 > 0).map(|(j, p, r)| { let p = m[*j].transform_point3(*p); here.iter().map(|t| super::spot::nearest(p, t).distance(p)).fold(f32::MAX, f32::min) - r }).fold(f32::MAX, f32::min)
            };
            (0..=20).map(|n| way(0.5 + n as f32 * 0.04)).map(|b| (off(&b).abs(), b)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 < 0.004).map(|b| b.1)
        }).collect();
        // The little one is short: it may stay above the thing.
        if beside.iter().rev().skip(usize::from(beside.len() > 1)).all(Option::is_some) && !beside.is_empty() {
            (0..self.fingers.len()).filter(|k| !both.contains(k)).zip(beside).for_each(|(k, b)| bends[k] = b.unwrap_or([0.4, 0.9, 0.5, 0.0]));
        }
        if flat {
            // Closed beside the forefinger, a little further round the thing.
            for k in (0..self.fingers.len()).filter(|k| !both.contains(k)) {
                let more = (k - i.min(k)) as f32 * 0.12;
                bends[k] = [bends[i][0] + more, bends[i][1] + more, bends[i][2] + more, closed(&self.fingers[k])];
            }
        }
        // The spot itself is not the middle of the thing.
        let d = self.palm - (tilt.inverse() * -middle + Vec3::new(x[11], x[12], x[13]));
        Grasp { tilt, lift: d.y, ahead: -d.x, aside: d.z, bends }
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
        let p = spot.w_axis.truncate() + r * ((Vec3::Y * grasp.lift - Vec3::X * grasp.ahead + Vec3::Z * grasp.aside - self.palm) * size);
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

    /// Bends each joint on its own until as much of the finger as possible lies on a handle and nothing is inside of it.
    fn wrap(&self, near: &[[Vec3; 3]], first: [f32; 4]) -> [f32; 4] {
        if near.is_empty() || self.joints.len() < 3 {
            return first;
        }
        let most = BENDS[self.thumb as usize];
        let least = if self.thumb { OPEN[1] } else { [-0.25, 0.1, 0.05] };
        let cost = |b: &[f32; 4]| {
            let m = self.bent(b);
            // In centimetres. Something far away does not pull.
            let on: f32 = self.balls.iter().map(|(j, p, r)| {
                let p = m[*j].transform_point3(*p);
                let gap = (near.iter().map(|t| super::spot::nearest(p, t).distance_squared(p)).fold(f32::MAX, f32::min).sqrt() - r) * 100.0;
                if gap < 0.0 { 12.0 * gap * gap } else { 0.4 * gap.min(3.0) }
            }).sum();
            // The last two joints of a finger bend together. Of two ways to lie on it, the one that goes further round holds.
            on + 1.5 * (b[2] - 0.6 * b[1]).powi(2) + if self.thumb { 0.2 * b[3] * b[3] } else { -0.8 * (b[0] + b[1] + b[2]) }
        };
        let mut best = (f32::MAX, first);
        for start in [first, [0.3, 0.9, 0.6, first[3]], [0.8, 1.2, 0.7, first[3]]] {
            let mut b: [f32; 4] = std::array::from_fn(|j| if j < 3 { start[j].clamp(least[j], most[j]) } else { start[j] });
            let (mut now, mut step) = (cost(&b), 0.24);
            while step > 0.02 {
                let before = now;
                for j in 0..if self.thumb { 4 } else { 3 } {
                    for way in [step, -step] {
                        let mut next = b;
                        next[j] = if j < 3 { (b[j] + way).clamp(least[j], most[j]) } else { (b[j] + way).clamp(0.0, 1.2) };
                        let c = cost(&next);
                        if c < now {
                            (b, now) = (next, c);
                            break;
                        }
                    }
                }
                if now > before - 1e-3 {
                    step *= 0.5;
                }
            }
            if now < best.0 {
                best = (now, b);
            }
        }
        best.1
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
