//! How far the joints of a real arm go. A hand can be in its place to the millimetre and still hang on a wrist that is broken.

use super::arm::Arm;
use super::body::{bone, Body};
use super::{Hand, Rows};
use glam::Vec3;
use mote_core::glam;

/// Angles of an arm in radians, 0 where a joint is at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Joints {
    /// How far the elbow is bent.
    pub elbow: f32,
    /// How far the upper arm is rolled away from the way in which its elbow hinges.
    pub hinge: f32,
    /// The upper arm around itself: outwards more than 0, inwards less.
    pub shoulder: f32,
    /// The forearm around itself: palm down more than 0, palm up less. At rest the thumb looks up.
    pub forearm: f32,
    /// The wrist towards the palm more than 0, towards its back less.
    pub wrist: f32,
    /// The wrist towards the little finger more than 0, towards the thumb less.
    pub aside: f32,
}

const DEGREE: f32 = std::f32::consts::PI / 180.0;
/// From where to where they go in healthy people, in degrees.
const RANGES: [(&str, f32, f32); 6] = [("elbow", 0.0, 150.0), ("elbow out of its hinge", -35.0, 35.0), ("upper arm", -90.0, 100.0), ("forearm", -90.0, 90.0), ("wrist", -70.0, 75.0), ("wrist to the side", -25.0, 40.0)];

/// Nothing is said about so many degrees beyond.
const PEOPLE_DIFFER: f32 = 4.0;

/// Where an arm and its hand are, for [`Joints::of`].
pub(super) struct Posed {
    /// The ways of upper arm and forearm.
    pub upper: Vec3,
    pub lower: Vec3,
    /// What the elbow bends around; anything while the arm is straight.
    pub bends: Vec3,
    /// Where the fingers point, and out of the back of the hand.
    pub fingers: Vec3,
    pub back: Vec3,
    /// Out to the side of the arm, up and forwards, on the chest.
    pub chest: [Vec3; 3],
}

impl Joints {
    fn all(&self) -> [f32; 6] {
        [self.elbow, self.hinge, self.shoulder, self.forearm, self.wrist, self.aside]
    }

    /// How far each joint is beyond what it can do: its name, its angle and the angle it can have, in degrees.
    pub fn beyond(&self) -> Vec<(&'static str, f32, f32)> {
        RANGES.iter().zip(self.all()).filter_map(|((name, low, high), a)| {
            let a = a / DEGREE;
            (a < *low - PEOPLE_DIFFER || a > *high + PEOPLE_DIFFER).then(|| (*name, a, a.clamp(*low, *high)))
        }).collect()
    }

    /// How hard it is to hold: near 0 for an arm at ease, more than 1 as soon as one joint goes beyond its end.
    pub(super) fn strain(&self) -> f32 {
        RANGES.iter().zip(self.all()).map(|((_, low, high), a)| {
            let a = a / DEGREE;
            let k = if a > 0.0 { a / high } else { a / low.min(-1.0) };
            let over = (a - high).max(low - a).max(0.0) * DEGREE;
            0.12 * k * k * k * k + if over > 0.0 { 1.0 + 12.0 * over } else { 0.0 } * (over * 8.0).min(1.0)
        }).sum()
    }

    pub(super) fn of(p: &Posed, side: usize) -> Joints {
        let s = [1.0, -1.0][side];
        let elbow = p.upper.angle_between(p.lower);
        let n = p.bends.reject_from_normalized(p.lower).normalize_or(p.lower.any_orthonormal_vector());
        // The hand carried back in line with the forearm, to see how far that is turned.
        let straight = glam::Quat::from_rotation_arc(p.fingers, p.lower) * p.back;
        let rest = -s * n;
        let forearm = s * p.lower.dot(rest.cross(straight)).atan2(rest.dot(straight));
        let thumb = s * p.fingers.cross(p.back);
        let (up, over, on) = (p.lower.dot(p.back), p.lower.dot(thumb), p.lower.dot(p.fingers));
        let off = up.hypot(over);
        let angle = off.atan2(on);
        let (wrist, aside) = if off > 1e-5 { (angle * up / off, angle * over / off) } else { (0.0, 0.0) };
        // The arm lifted to the side the shortest way, and what it is turned from there.
        let [out, high, _] = p.chest;
        let lifted = glam::Quat::from_rotation_arc(out, p.upper) * (-s * high);
        let m = p.bends.reject_from_normalized(p.upper).normalize_or(lifted);
        let shoulder = -s * p.upper.dot(lifted.cross(m)).atan2(lifted.dot(m));
        Joints { elbow, hinge: 0.0, shoulder, forearm, wrist, aside }
    }
}

impl Arm {
    /// The angles of this arm in a pose.
    pub fn joints(&self, body: &Body, hand: &Hand, rows: &Rows) -> Joints {
        let s = [1.0, -1.0][self.side];
        let at = |b: usize| body.bone(rows, b).map_or(Vec3::ZERO, |m| m.w_axis.truncate());
        let (u, e, w) = (at(self.upper), at(self.lower), at(self.hand));
        let (upper, lower) = ((e - u).normalize_or(Vec3::X), (w - e).normalize_or(Vec3::X));
        let hinge = body.from_tee_now(rows, self.upper, Vec3::Y * -s).normalize_or(Vec3::Y);
        let bends = upper.cross(lower);
        let now = self.hand_now(body, hand, rows);
        let (fingers, back) = (now.x_axis.truncate().normalize_or(Vec3::X), now.y_axis.truncate().normalize_or(Vec3::Y));
        let p = Posed { upper, lower, bends: bends + hinge * 0.12, fingers, back, chest: self.chest(body, rows) };
        let mut out = Joints::of(&p, self.side);
        // Of an arm that is nearly straight nobody can tell.
        let sure = ((bends.length() - 0.17) / 0.17).clamp(0.0, 1.0);
        out.hinge = hinge.reject_from_normalized(upper).angle_between(bends) * sure;
        out
    }

    pub(super) fn chest(&self, body: &Body, rows: &Rows) -> [Vec3; 3] {
        let b = ["UpperChest", "Chest", "Spine", "Hips"].iter().map(|n| bone(n)).find(|b| body.bound(*b).is_some()).unwrap_or(0);
        [Vec3::X * [1.0, -1.0][self.side], Vec3::Y, Vec3::Z].map(|v| body.from_tee_now(rows, b, v).normalize_or(v))
    }
}

#[test]
fn angles_are_those_of_a_real_arm() {
    let chest = |s: f32| [Vec3::X * s, Vec3::Y, Vec3::Z];
    let near = |j: Joints, want: [f32; 6]| {
        let got = j.all().map(|a| a.to_degrees());
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 2.0), "{got:?} instead of {want:?}");
    };
    for (side, s) in [(0, 1.0), (1, -1.0)] {
        let arm = |upper: Vec3, lower: Vec3, fingers: Vec3, back: Vec3| Joints::of(&Posed { upper, lower, bends: upper.cross(lower), fingers, back, chest: chest(s) }, side);
        let (down, ahead, out) = (Vec3::NEG_Y, Vec3::Z, Vec3::X * s);
        // The elbow at the side, the forearm forwards: as if to shake hands, palm down, palm up.
        near(arm(down, ahead, ahead, out), [90.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        near(arm(down, ahead, ahead, Vec3::Y), [90.0, 0.0, 0.0, 90.0, 0.0, 0.0]);
        near(arm(down, ahead, ahead, Vec3::NEG_Y), [90.0, 0.0, 0.0, -90.0, 0.0, 0.0]);
        // The hand on the belly, and turned out.
        near(arm(down, -out, -out, ahead), [90.0, 0.0, -90.0, 0.0, 0.0, 0.0]);
        near(arm(down, out, out, -ahead), [90.0, 0.0, 90.0, 0.0, 0.0, 0.0]);
        // Palm down and the hand hanging from the wrist, or to the outside.
        near(arm(down, ahead, down, ahead), [90.0, 0.0, 0.0, 90.0, 90.0, 0.0]);
        near(arm(down, ahead, (ahead * 3f32.sqrt() + out).normalize(), Vec3::Y), [90.0, 0.0, 0.0, 90.0, 0.0, 30.0]);
        assert!(arm(down, ahead, down, ahead).beyond().iter().map(|b| b.0).eq(["wrist"]));
        assert!(arm(down, ahead, ahead, out).strain() < 0.1);
    }
}
