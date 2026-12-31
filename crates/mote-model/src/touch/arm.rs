//! Shoulder, elbow and wrist that bring a hand to its place, with the elbow kept out of bodies.

use super::body::{bone, Body};
use super::joints::{Joints, Posed};
use super::{matrix, put, Grasp, Hand, Rows, HANDS};
use crate::human::BONES;
use glam::{Mat3, Mat4, Quat, Vec3};
use mote_core::glam;

/// What stays the same about an arm.
pub struct Arm {
    shoulder: Option<usize>,
    pub(super) upper: usize,
    pub(super) lower: usize,
    pub(super) hand: usize,
    pub(super) side: usize,
}

/// A trunk that arms keep out of, in some pose.
pub struct Around<'a> {
    body: &'a Body,
    unposed: Vec<(f32, Mat4)>,
}

/// Where a hand shall be, in the space of the model whose arm it is.
pub struct Aim<'a> {
    /// See [`Hand::at`].
    pub at: Mat4,
    /// Without one the fingers stay as they are, closed around a tool for example.
    pub grasp: Option<&'a Grasp>,
    /// 0 leaves the arm as it is.
    pub weight: f32,
    /// How the elbow was turned out in the last picture, and how much that may change, in radians.
    pub last: Option<(f32, f32)>,
    /// Whether the collarbone may help. Not when something hangs on it that is being touched.
    pub leans: bool,
}

/// What became of it.
#[derive(Clone, Debug, Default)]
pub struct Bent {
    /// Metres that the arm is too short.
    pub short: f32,
    /// How the elbow is turned out.
    pub swivel: f32,
    /// How deep the arm is in a trunk at the worst place, in metres.
    pub inside: f32,
    /// How hard it is for the arm: near 0 at ease, more than 1 with a joint beyond its end or a part of it in a body.
    pub strain: f32,
    /// Bones and how they were moved, in the space of the model.
    pub moved: Vec<(u8, Mat4)>,
}

impl<'a> Around<'a> {
    /// `rows` are the joints of the one whose body it is, `to_model` leads from the space of the arm to that of this body.
    pub fn new(body: &'a Body, rows: &Rows, to_model: Mat4) -> Around<'a> {
        Around { body, unposed: body.unposed(rows, to_model) }
    }
}

/// Three axes from the way of a bone and roughly the axis its joint bends around.
fn axes(way: Vec3, hinge: Vec3) -> Mat3 {
    let x = way.normalize_or(Vec3::X);
    let y = hinge.reject_from_normalized(x).try_normalize().unwrap_or_else(|| x.any_orthonormal_vector());
    Mat3::from_cols(x, y, x.cross(y))
}

fn around(point: Vec3, turn: Quat, to: Vec3) -> Mat4 {
    Mat4::from_translation(to) * Mat4::from_quat(turn) * Mat4::from_translation(-point)
}

/// The part of a turn that goes around an axis, from -PI to PI.
fn twist(q: Quat, axis: Vec3) -> f32 {
    let q = if q.w < 0.0 { -q } else { q };
    2.0 * Vec3::new(q.x, q.y, q.z).dot(axis).atan2(q.w)
}

fn turned(m: Mat4) -> Quat {
    let c = |v: glam::Vec4| v.truncate().normalize_or_zero();
    Quat::from_mat3(&Mat3::from_cols(c(m.x_axis), c(m.y_axis), c(m.z_axis))).normalize()
}

fn at(m: Mat4) -> Vec3 {
    m.w_axis.truncate()
}

/// Straight arms look stiff and their elbows flip.
const STRETCH: f32 = 0.985;

impl Arm {
    pub fn new(body: &Body, side: usize) -> Option<Arm> {
        let b = |n: &str| bone(&format!("{}{n}", ["Left", "Right"][side]));
        let arm = Arm { shoulder: Some(b("Shoulder")).filter(|b| body.bound(*b).is_some()), upper: b("UpperArm"), lower: b("LowerArm"), hand: bone(HANDS[side]), side };
        [arm.upper, arm.lower, arm.hand].iter().all(|b| body.bound(*b).is_some()).then_some(arm)
    }

    /// Whether the hand gets to a spot, with some help of the shoulder.
    pub fn reaches(&self, body: &Body, rows: &Rows, spot: Mat4) -> bool {
        let of = |b: usize| body.bone(rows, b).map_or(Vec3::ZERO, at);
        let (u, e, w) = (of(self.upper), of(self.lower), of(self.hand));
        // The wrist stays behind the palm, and that much nearer.
        u.distance(at(spot)) <= u.distance(e) + e.distance(w) + 0.07 * body.metre
    }

    /// Metres that are missing between the shoulder and a hand that is laid there, see [`Hand::at`].
    pub fn beyond(&self, body: &Body, rows: &Rows, hand: Mat4) -> f32 {
        let of = |b: usize| body.bone(rows, b).map_or(Vec3::ZERO, at);
        let (u, e, w) = (of(self.upper), of(self.lower), of(self.hand));
        (u.distance(at(hand)) - (u.distance(e) + e.distance(w)) * STRETCH).max(0.0)
    }

    /// How hard it would be for this arm to have its hand there: near 0 at ease, more than 1 where a joint would go beyond its end.
    pub fn strain(&self, body: &Body, rows: &Rows, hand: Mat4) -> f32 {
        let of = |b: usize| body.bone(rows, b).map_or(Vec3::ZERO, at);
        let (u, e, w, goal) = (of(self.upper), of(self.lower), of(self.hand), at(hand));
        let (a, b) = (u.distance(e).max(1e-6), e.distance(w).max(1e-6));
        let way = (goal - u).normalize_or(Vec3::NEG_Y);
        let d = u.distance(goal).clamp((a - b).abs() * 1.05 + 1e-4, (a + b) * STRETCH);
        let along = (a * a - b * b + d * d) / (2.0 * d);
        let off = (a * a - along * along).max(0.0).sqrt();
        let (wrist, chest) = (u + way * d, self.chest(body, rows));
        // Down and a little out, where elbows are.
        let pole = (chest[0] * 0.3 - chest[1]).reject_from_normalized(way).try_normalize().unwrap_or_else(|| way.any_orthonormal_vector());
        let (fingers, back) = (turned(hand) * Vec3::X, turned(hand) * Vec3::Y);
        (-3..=3).map(|i| {
            let s = i as f32 * 0.4;
            let e = u + way * along + Quat::from_axis_angle(way, s) * pole * off;
            let (upper, lower) = ((e - u).normalize_or(way), (wrist - e).normalize_or(way));
            Joints::of(&Posed { upper, lower, bends: upper.cross(lower), fingers, back, chest }, self.side).strain() + 0.12 * s * s
        }).fold(f32::MAX, f32::min)
    }

    /// How far the fingers turn on the surface of a spot so that the wrist can follow, at most `most` radians to a side. `to` is where the hand
    /// would be otherwise. Turn `along` by it around y.
    pub fn eases(&self, body: &Body, hand: &Hand, rows: &Rows, spot: Mat4, to: Mat4, most: f32, around_: &[Around]) -> f32 {
        let normal = spot.y_axis.truncate().normalize_or(Vec3::Y);
        let cost = |a: f32| {
            let aim = Aim { at: around(at(spot), Quat::from_axis_angle(normal, a), at(spot)) * to, grasp: None, weight: 1.0, last: None, leans: true };
            self.solve(body, hand, &mut rows.to_vec(), &aim, around_).strain + 0.6 * a * a
        };
        if cost(0.0) < 0.5 {
            return 0.0;
        }
        let n = (most / 0.15).round() as i32;
        (-n..=n).map(|i| (i as f32 * 0.15, cost(i as f32 * 0.15))).min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0.0, |b| b.0)
    }

    /// Where the fingers point when nobody says it: on from the arm, and up where the arm comes straight at the surface. In
    /// the frame of the spot. `wish` is a way in the space of the model.
    pub fn along(&self, body: &Body, rows: &Rows, spot: Mat4, wish: Option<Vec3>) -> Vec3 {
        let to_spot = turned(spot).conjugate();
        let up = Vec3::X;
        let way = match wish {
            Some(w) => to_spot * w.normalize_or(Vec3::Y),
            None => {
                let from = body.bone(rows, self.upper).map_or(Vec3::ZERO, at);
                let d = to_spot * (at(spot) - from).normalize_or(Vec3::Z);
                d + up * (0.45 - d.with_y(0.0).length()).max(0.0)
            }
        };
        way.with_y(0.0).try_normalize().unwrap_or(up)
    }

    /// The hand as the move has it: x where the fingers point, y out of its back.
    pub fn hand_now(&self, body: &Body, hand: &Hand, rows: &Rows) -> Mat4 {
        body.skin(rows, self.hand).map_or(Mat4::IDENTITY, |s| s * hand.frame)
    }

    /// Moves the joints of the arm in `rows`.
    pub fn solve(&self, body: &Body, hand: &Hand, rows: &mut Rows, aim: &Aim, around_: &[Around]) -> Bent {
        let of = |b: usize| body.bone(rows, b).expect("checked by new");
        let (upper, lower, palm) = (of(self.upper), of(self.lower), of(self.hand));
        // The hand as it is, in the same frame as the one where it shall be.
        let skin = body.skin(rows, self.hand).expect("checked by new");
        let now = skin * hand.frame;
        let (r0, r1) = (turned(now), turned(aim.at));
        let r1 = if r0.dot(r1) < 0.0 { -r1 } else { r1 };
        let (turn, goal) = (r0.slerp(r1, aim.weight), at(now).lerp(at(aim.at), aim.weight));

        let (mut u, mut e, mut w) = (at(upper), at(lower), at(palm));
        let (a, b) = (u.distance(e).max(1e-6), e.distance(w).max(1e-6));
        let full = (a + b) * STRETCH;
        let mut out = Bent::default();
        // The shoulder goes along when the arm alone is short, as it does in life.
        let mut lean = Quat::IDENTITY;
        let mut joint = u;
        if let Some(s) = self.shoulder.filter(|_| aim.leans).and_then(|s| body.bone(rows, s)).map(at) {
            let easy = (a + b) * 0.93;
            let whole = Quat::from_rotation_arc((u - s).normalize_or(Vec3::X), (goal - s).normalize_or(Vec3::X));
            let (axis, angle) = whole.to_axis_angle();
            for i in 0..=8 {
                lean = Quat::from_axis_angle(axis, angle.min(0.32) * i as f32 / 8.0 * aim.weight);
                if (s + lean * (u - s)).distance(goal) <= easy {
                    break;
                }
            }
            joint = s;
        }
        let leant = around(joint, lean, joint);
        (u, e, w) = (leant.transform_point3(u), leant.transform_point3(e), leant.transform_point3(w));
        let far = u.distance(goal);
        out.short = (far - full).max(0.0);
        let way = (goal - u).normalize_or(Vec3::NEG_Y);
        let d = far.clamp((a - b).abs() * 1.05 + 1e-4, full);
        let wrist = u + way * d;

        // The elbow lies on a circle around the line from the shoulder to the wrist. It begins where the move has it.
        let follow = Quat::from_rotation_arc((w - u).normalize_or(Vec3::NEG_Y), way);
        let hinge = leant.transform_vector3(body.from_tee_now(rows, self.upper, Vec3::Y * if self.side == 0 { -1.0 } else { 1.0 })).normalize_or(Vec3::Y);
        let bends = |u: Vec3, e: Vec3, w: Vec3| (e - u).cross(w - e) / (a * b);
        let old = bends(u, e, w) + hinge * 0.12;
        // Away from the line, on the side where the elbow is.
        let pole = follow * (w - u).cross(old);
        let pole = pole.reject_from_normalized(way).try_normalize().unwrap_or_else(|| way.any_orthonormal_vector());
        let along = (a * a - b * b + d * d) / (2.0 * d);
        let off = (a * a - along * along).max(0.0).sqrt();
        let elbow = |s: f32| u + way * along + Quat::from_axis_angle(way, s) * pole * off;
        let (fingers, back) = (turn * Vec3::X, turn * Vec3::Y);
        let chest = self.chest(body, rows);
        let m = body.metre;
        // Sleeves give way a little, joints do not.
        let deep = |s: f32| {
            let e = elbow(s);
            let samples = [(u, e, 0.6, 0.042), (u, e, 0.85, 0.040), (e, wrist, 0.0, 0.040), (e, wrist, 0.3, 0.037), (e, wrist, 0.6, 0.03), (e, wrist, 0.88, 0.022)];
            samples.iter().map(|(p, q, k, r)| around_.iter().map(|x| x.body.depth(&x.unposed, p.lerp(*q, *k), r * m)).fold(0.0, f32::max)).fold((0.0f32, 0.0f32), |(sum, most), x| (sum + (x - 0.012 * m).max(0.0), most.max(x)))
        };
        let cost = |s: f32| {
            let e = elbow(s);
            let joints = Joints::of(&Posed { upper: (e - u).normalize_or(way), lower: (wrist - e).normalize_or(way), bends: bends(u, e, wrist) + follow * hinge * 0.02, fingers, back, chest }, self.side);
            let high = ((e.y - u.y) / a).max(0.0);
            0.12 * s * s + 60.0 * deep(s).0 / m + joints.strain() + 0.8 * high
        };
        const MOST: f32 = 1.9;
        const N: i32 = 9;
        let step = MOST / N as f32;
        let costs: Vec<f32> = (-N..=N).map(|i| cost(i as f32 * step)).collect();
        let best = (0..costs.len()).min_by(|a, b| costs[*a].total_cmp(&costs[*b])).expect("not empty");
        out.strain = costs[best];
        let mut s = (best as i32 - N) as f32 * step;
        if best > 0 && best + 1 < costs.len() {
            // Between the steps, so that it does not jump from one to the next.
            let (l, c, r) = (costs[best - 1], costs[best], costs[best + 1]);
            s += step * 0.5 * (l - r) / (l - 2.0 * c + r).max(1e-6);
        }
        s *= aim.weight;
        if let Some((last, most)) = aim.last {
            s = s.clamp(last - most, last + most);
        }
        out.swivel = s;
        out.inside = (deep(s).1 - 0.02 * m).max(0.0);

        let e2 = elbow(s);
        let new = bends(u, e2, wrist);
        let new = if new.length_squared() > 1e-10 { new } else { follow * old };
        // The upper arm turns until its elbow hinges the way the arm is bent now, whatever the move did.
        let axis = (wrist - e2).normalize_or(way);
        let turn_of = |from: Vec3, was: Vec3, to: Vec3| Quat::from_mat3(&(axes(to, new) * axes(from, was).transpose())).normalize();
        let ease = |a: Quat, b: Quat| a.slerp(if a.dot(b) < 0.0 { -b } else { b }, aim.weight);
        let du = around(u, ease(turn_of(e - u, old, e2 - u), turn_of(e - u, hinge, e2 - u)), u) * leant;
        let own = leant.transform_vector3(body.from_tee_now(rows, self.lower, Vec3::Y * if self.side == 0 { -1.0 } else { 1.0 })).normalize_or(hinge);
        let kept = turn_of(w - e, old, wrist - e2);
        let rolls = twist(turn * (kept * turned(leant) * r0).conjugate(), axis);
        // Half of what the hand turns around the arm the forearm takes, as its two bones do.
        let s = [1.0, -1.0][self.side];
        let forearm = Joints::of(&Posed { upper: (e2 - u).normalize_or(way), lower: axis, bends: new, fingers, back, chest }, self.side).forearm;
        let right = Quat::from_axis_angle(axis, s * forearm * 0.5) * turn_of(w - e, own, wrist - e2);
        let bend = ease(Quat::from_axis_angle(axis, rolls * 0.5) * kept, right);
        let dl = around(e, bend, e2) * leant;
        let dh = around(at(now), turn * r0.conjugate(), wrist);

        let mut moved = [None; BONES.len()];
        if let Some(s) = self.shoulder {
            moved[s] = Some(leant);
        }
        (moved[self.upper], moved[self.lower], moved[self.hand]) = (Some(du), Some(dl), Some(dh));
        let back = hand.frame.inverse();
        for (i, f) in hand.fingers.iter().enumerate() {
            let bent = aim.grasp.map(|g| f.bent(&g.bends[i]));
            for (j, (b, joint)) in f.joints.iter().enumerate() {
                let Some(old) = body.skin(rows, *b) else { continue };
                moved[*b] = Some(match &bent {
                    None => dh,
                    Some(m) => {
                        // Around the joint: half the way of a turn around the feet would be somewhere else altogether.
                        let at = Mat4::from_translation(hand.frame.transform_point3(*joint));
                        let own = blend(skin.inverse() * old * at, hand.frame * m[j] * back * at, aim.weight) * at.inverse();
                        dh * skin * own * old.inverse()
                    }
                });
            }
        }
        for (j, b) in body.carried.iter().enumerate() {
            if let Some(d) = moved[*b as usize] {
                let m = d * matrix(rows, j);
                put(rows, j, m);
            }
        }
        out.moved = moved.iter().enumerate().filter_map(|(b, d)| Some((b as u8, (*d)?))).collect();
        out
    }
}

fn blend(a: Mat4, b: Mat4, k: f32) -> Mat4 {
    if k >= 1.0 {
        return b;
    }
    let ((sa, ra, ta), (sb, rb, tb)) = (a.to_scale_rotation_translation(), b.to_scale_rotation_translation());
    Mat4::from_scale_rotation_translation(sa.lerp(sb, k), ra.slerp(rb, k), ta.lerp(tb, k))
}
