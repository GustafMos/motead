//! Human skeletons: finds the bones of a person whatever they are called, and carries moves from
//! one skeleton to another.
//!
//! A move is stored without its skeleton: for each bone the rotation away from a T-pose that
//! stands upright, looks along +z and has its left arm along +x. Every skeleton is first turned
//! into that pose in thought, so an A-pose, other bone axes or another size make no difference.

use crate::moves::Move;
use crate::{Animation, Channel, Curve, Model, ModelNode, Pose, Skin};
use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use mote_core::glam;

/// Godot's names (`SkeletonProfileHumanoid`), parents first.
pub const BONES: &[&str] = &[
    "Hips", "Spine", "Chest", "UpperChest", "Neck", "Head", //
    "LeftShoulder", "LeftUpperArm", "LeftLowerArm", "LeftHand", "RightShoulder", "RightUpperArm", "RightLowerArm", "RightHand", //
    "LeftUpperLeg", "LeftLowerLeg", "LeftFoot", "LeftToes", "RightUpperLeg", "RightLowerLeg", "RightFoot", "RightToes", //
    "LeftThumbMetacarpal", "LeftThumbProximal", "LeftThumbDistal", "LeftIndexProximal", "LeftIndexIntermediate", "LeftIndexDistal", //
    "LeftMiddleProximal", "LeftMiddleIntermediate", "LeftMiddleDistal", "LeftRingProximal", "LeftRingIntermediate", "LeftRingDistal", //
    "LeftLittleProximal", "LeftLittleIntermediate", "LeftLittleDistal", //
    "RightThumbMetacarpal", "RightThumbProximal", "RightThumbDistal", "RightIndexProximal", "RightIndexIntermediate", "RightIndexDistal", //
    "RightMiddleProximal", "RightMiddleIntermediate", "RightMiddleDistal", "RightRingProximal", "RightRingIntermediate", "RightRingDistal", //
    "RightLittleProximal", "RightLittleIntermediate", "RightLittleDistal", //
    // No bones of a body: what hangs behind of the coats and skirts that mote-kit makes.
    "CoatBack", "LeftCoatBack", "RightCoatBack", "CoatHem", "LeftCoatHem", "RightCoatHem",
];
/// What a `BoneAttachment3D` can also follow, see [`Human::grip`].
pub const GRIPS: [&str; 2] = ["LeftGrip", "RightGrip"];
pub const HIPS: usize = 0;
const SPINE: usize = 1;
const LEG: usize = 14;
pub(crate) const FINGERS: usize = 22;
/// Distance from the left bone to the same one on the right.
const ARMS: usize = 4;
const LEGS: usize = 4;
const RIGHT_LEG: usize = LEG + LEGS;
const HANDS: usize = 15;
const COAT: usize = FINGERS + 2 * HANDS;

type Map = Vec<Option<usize>>;

/// The bones of a person in a model.
#[derive(Debug)]
pub struct Human {
    /// Model node of each of [`BONES`].
    pub bones: Map,
    /// Turns the model to look along +z.
    turn: Quat,
    /// Global rotation of each bone in the T-pose, after `turn`.
    tee: Vec<Quat>,
    /// Place of the hips with straight legs, and their height over the ankles.
    hips: Vec3,
    pub leg: f32,
    /// From the left and the right hand to what the fist holds, see [`Human::grip`].
    grips: [Option<Mat4>; 2],
}

/// Where the bones were when the skin was made, if the file rests in another pose. Programs that save
/// a character in the middle of a move leave it standing like that, and nothing else in the file
/// tells how a bent arm looks when it is straight.
pub(crate) fn bound(nodes: &[ModelNode], order: &[usize], skins: &[Skin], rest: &[Mat4]) -> Option<Vec<Mat4>> {
    let mut bind: Vec<Option<Mat4>> = vec![None; nodes.len()];
    for s in skins {
        for (j, i) in s.joints.iter().zip(&s.inverse) {
            let m = i.inverse();
            if m.is_finite() {
                bind[*j].get_or_insert(m);
            }
        }
    }
    let joints: Vec<(usize, Mat4)> = order.iter().filter_map(|i| Some((*i, bind[*i]?))).collect();
    let (top, first) = *joints.first()?;
    let size = |m: &Mat4| m.determinant().abs().cbrt();
    let place = |m: &Mat4| m.w_axis.truncate();
    let height = joints.iter().map(|(i, _)| place(&rest[*i]).distance(place(&rest[top]))).fold(0.0, f32::max);
    // The skin is bound in the space of the model or of a node above the bones. What is right shows in the size.
    let mut spaces = vec![Mat4::IDENTITY];
    let mut at = nodes[top].parent;
    while let Some(i) = at {
        spaces.push(rest[i]);
        at = nodes[i].parent;
    }
    let far = |x: &Mat4| joints.iter().map(|(i, b)| place(&(*x * *b)).distance(place(&rest[*i]))).fold(0.0, f32::max);
    spaces.retain(|x| (size(&(*x * first)) / size(&rest[top]) - 1.0).abs() < 0.01);
    let x = spaces.into_iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
    let turned = |(i, b): &(usize, Mat4)| rotation(&(x * *b)).angle_between(rotation(&rest[*i])) > 0.02;
    if !joints.iter().any(turned) && far(&x) <= height * 0.01 {
        return None;
    }
    let mut out = vec![Mat4::IDENTITY; nodes.len()];
    for i in order {
        out[*i] = match bind[*i] {
            Some(b) => x * b,
            None => nodes[*i].parent.map_or(Mat4::IDENTITY, |p| out[p]) * nodes[*i].rest.matrix(),
        };
    }
    Some(out)
}

fn globals(nodes: &[ModelNode], order: &[usize], local: impl Fn(usize) -> Mat4) -> Vec<Mat4> {
    let mut out = vec![Mat4::IDENTITY; nodes.len()];
    for i in order {
        out[*i] = nodes[*i].parent.map_or(local(*i), |p| out[p] * local(*i));
    }
    out
}

/// Lower-case words of a bone name, without numbers.
fn words(name: &str) -> (Vec<String>, Vec<u32>) {
    let (mut out, mut nums): (Vec<String>, Vec<u32>) = (vec![], vec![]);
    let mut last = ' ';
    for c in name.chars() {
        let new = !last.is_alphanumeric() || last.is_numeric() != c.is_numeric() || last.is_lowercase() && c.is_uppercase();
        if c.is_ascii_digit() {
            let d = c as u32 - '0' as u32;
            match nums.last_mut() {
                Some(n) if !new => *n = n.saturating_mul(10).saturating_add(d),
                _ => nums.push(d),
            }
        } else if c.is_alphabetic() {
            if new || out.is_empty() {
                out.push(String::new());
            }
            out.last_mut().expect("pushed").extend(c.to_lowercase());
        }
        last = c;
    }
    (out, nums)
}

/// Bones that steer or fill, and are not part of the body.
const NOT_BODY: &[&str] = &["ik", "fk", "pole", "target", "control", "ctrl", "twist", "end", "nub", "roll", "slot", "handslot", "weapon", "prop", "socket", "attach", "helper", "aim", "mch", "tip", "leaf"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Hips,
    Spine,
    Neck,
    Head,
    Shoulder,
    UpperArm,
    /// The upper arm where there is a forearm, or a whole arm.
    Arm,
    LowerArm,
    Hand,
    UpperLeg,
    /// The lower leg where there is a thigh.
    Leg,
    LowerLeg,
    Foot,
    Toes,
    Finger(usize),
    CoatBack,
    CoatHem,
}

/// What a name says: part, side (0 left, 1 right) and number.
fn part(name: &str) -> Option<(Part, Option<usize>, Option<u32>)> {
    // `mixamorig:LeftArm`, `CharacterArmature|Arm.L`: only the end counts.
    let (mut w, mut nums) = words(name.rsplit([':', '|']).next().unwrap_or(name));
    if w.first().is_some_and(|f| f == "bip") {
        w.remove(0);
        nums = nums.split_first().map(|(_, r)| r.to_vec()).unwrap_or_default();
    }
    if w.iter().any(|w| NOT_BODY.contains(&w.as_str())) {
        return None;
    }
    let mut side = None;
    w.retain(|w| match w.as_str() {
        "l" | "left" | "lft" => { side = Some(0); false }
        "r" | "right" | "rgt" => { side = Some(1); false }
        _ => !matches!(w.as_str(), "mixamorig" | "bip" | "def" | "org" | "cc" | "base" | "j" | "c" | "m" | "b" | "bn" | "jnt" | "joint" | "bone" | "biped" | "valve" | "rig" | "sk"),
    });
    let mut all = w.concat();
    for (p, s) in [("left", 0), ("right", 1)] {
        // `leftupperarm` in one word.
        if let (None, Some(rest)) = (side, all.strip_prefix(p).filter(|r| !r.is_empty())) {
            (side, all) = (Some(s), rest.to_string());
        }
    }
    let mut n = nums.first().copied();
    for (f, names) in [&["thumb"][..], &["index", "pointer"], &["middle", "mid"], &["ring"], &["little", "pinky", "pinkie"]].iter().enumerate() {
        if let Some(rest) = names.iter().find_map(|n| all.strip_prefix(n).or_else(|| all.strip_prefix("finger")?.strip_prefix(n)).or_else(|| all.strip_prefix("f")?.strip_prefix(n)).or_else(|| all.strip_prefix("hand")?.strip_prefix(n))) {
            // The thumb has no middle bone, but one in the palm.
            let first = if f == 0 { 1 } else { 0 };
            match rest {
                "metacarpal" => n = Some(if f == 0 { 1 } else { 0 }),
                "proximal" => n = Some(1 + first),
                "intermediate" => n = Some(2),
                "distal" => n = Some(3),
                "" | "finger" => {}
                _ => return None,
            }
            return Some((Part::Finger(f), side, n.or(Some(1))));
        }
    }
    let p = match all.as_str() {
        "hips" | "hip" | "pelvis" => Part::Hips,
        "spine" | "abdomen" | "torso" | "chest" | "upperchest" | "waist" | "stomach" | "spinelower" | "spineupper" | "spinemiddle" | "belly" | "ribs" => Part::Spine,
        "neck" => Part::Neck,
        "head" => Part::Head,
        "shoulder" | "clavicle" | "collar" | "collarbone" => Part::Shoulder,
        "upperarm" | "uparm" | "armupper" | "bicep" => Part::UpperArm,
        "arm" => Part::Arm,
        "lowerarm" | "forearm" | "armlower" | "loarm" | "elbow" => Part::LowerArm,
        "hand" | "wrist" | "palm" | "fist" => Part::Hand,
        "upperleg" | "thigh" | "upleg" | "legupper" => Part::UpperLeg,
        "leg" => Part::Leg,
        "lowerleg" | "calf" | "shin" | "downleg" | "leglower" | "loleg" | "knee" => Part::LowerLeg,
        "foot" | "ankle" => Part::Foot,
        "coatback" => Part::CoatBack,
        "coathem" => Part::CoatHem,
        "toe" | "toes" | "toebase" | "ball" | "pt" => Part::Toes,
        _ => return None,
    };
    Some((p, side, n))
}

/// The bones by name; nothing when arms or legs are missing.
fn find(nodes: &[ModelNode], order: &[usize], places: &[Vec3]) -> Result<Map, String> {
    let mut out: Map = vec![None; BONES.len()];
    let found: Vec<(usize, Part, Option<usize>, Option<u32>)> = order.iter().filter_map(|i| part(&nodes[*i].name).map(|(p, s, n)| (*i, p, s, n))).collect();
    let has = |p: Part| found.iter().any(|f| f.1 == p);
    let (forearm, thigh) = (has(Part::LowerArm), has(Part::UpperLeg));
    let above = |mut i: usize, of: usize| loop {
        match nodes[i].parent {
            Some(p) if p == of => return true,
            Some(p) => i = p,
            None => return false,
        }
    };
    let mut spine = vec![];
    let mut fingers: Vec<Vec<(u32, usize)>> = vec![vec![]; 10];
    for (i, p, side, n) in found {
        // A spine with a side is a muscle or a wing.
        let slot = match (p, side) {
            (Part::Hips, None) => 0,
            (Part::Spine, None) => {
                spine.push(i);
                continue;
            }
            (Part::Neck, None) => 4,
            (Part::Head, None) => 5,
            (Part::Shoulder, Some(s)) => 6 + s * ARMS,
            (Part::UpperArm, Some(s)) => 7 + s * ARMS,
            (Part::Arm, Some(s)) if forearm => 7 + s * ARMS,
            (Part::LowerArm, Some(s)) => 8 + s * ARMS,
            (Part::Hand, Some(s)) => 9 + s * ARMS,
            (Part::UpperLeg, Some(s)) => 14 + s * LEGS,
            (Part::Leg, Some(s)) if thigh => 15 + s * LEGS,
            (Part::LowerLeg, Some(s)) => 15 + s * LEGS,
            (Part::Foot, Some(s)) => 16 + s * LEGS,
            (Part::Toes, Some(s)) => 17 + s * LEGS,
            (Part::CoatBack, s) => COAT + s.map_or(0, |s| s + 1),
            (Part::CoatHem, s) => COAT + 3 + s.map_or(0, |s| s + 1),
            (Part::Finger(f), Some(s)) => {
                fingers[s * 5 + f].push((n.unwrap_or(1), i));
                continue;
            }
            _ => continue,
        };
        // The first one, which is the nearest to the root.
        out[slot].get_or_insert(i);
    }
    // Where the legs hang above the hips, what carries both is the bone that moves the body.
    if let (Some(h), Some(l), Some(r)) = (out[HIPS], out[LEG], out[RIGHT_LEG]) {
        if !above(l, h) {
            let mut at = nodes[h].parent;
            while let Some(i) = at.filter(|i| !(above(l, *i) && above(r, *i))) {
                at = nodes[i].parent;
            }
            if let Some(i) = at.filter(|i| nodes[*i].parent.is_some() && !is_root(&nodes[*i].name)) {
                out[HIPS] = Some(i);
            }
        }
    }
    if let Some(h) = out[HIPS] {
        spine.retain(|s| above(*s, h));
        // One line up to the head, not a second bone beside it.
        if let Some(head) = out[5].or(out[4]) {
            spine.retain(|s| above(head, *s));
        }
    }
    match spine[..] {
        [] => {}
        [a] => out[SPINE] = Some(a),
        [a, b] => (out[SPINE], out[SPINE + 2]) = (Some(a), Some(b)),
        [a, .., b] => (out[SPINE], out[SPINE + 1], out[SPINE + 2]) = (Some(a), Some(spine[spine.len() / 2]), Some(b)),
    }
    for (k, mut f) in fingers.into_iter().enumerate() {
        f.sort();
        f.dedup_by_key(|x| x.0);
        let hand = out[9 + k / 5 * ARMS];
        // A bone in the palm begins at the wrist.
        if let (Some(hand), [a, b, _, ..], true) = (hand, &f[..], k % 5 != 0) {
            if f[0].0 == 0 || f.len() > 3 && places[a.1].distance(places[hand]) < 0.5 * places[a.1].distance(places[b.1]) {
                f.remove(0);
            }
        }
        for (j, x) in f.iter().take(3).enumerate() {
            out[FINGERS + k * 3 + j] = Some(x.1);
        }
    }
    let missing: Vec<&str> = [HIPS, 7, 8, 11, 12, 14, 15, 18, 19].iter().filter(|b| out[**b].is_none()).map(|b| BONES[*b]).collect();
    if missing.is_empty() { Ok(out) } else { Err(missing.join(", ")) }
}

fn rotation(m: &Mat4) -> Quat {
    let c = |v: Vec4| v.truncate().normalize_or_zero();
    let (x, y, z) = (c(m.x_axis), c(m.y_axis), c(m.z_axis));
    // A mirrored bone turns like its unmirrored self.
    Quat::from_mat3(&Mat3::from_cols(x, y, if x.cross(y).dot(z) < 0.0 { -z } else { z })).normalize()
}

/// Smallest turn that takes direction `a` to `b`.
fn arc(a: Vec3, b: Vec3) -> Quat {
    match a.try_normalize() {
        Some(a) => Quat::from_rotation_arc(a, b),
        None => Quat::IDENTITY,
    }
}

impl Human {
    /// The person in a skeleton at rest; otherwise the bones that are missing.
    pub fn find(nodes: &[ModelNode], order: &[usize], rest: &[Mat4]) -> Result<Human, String> {
        let places: Vec<Vec3> = rest.iter().map(|m| m.w_axis.truncate()).collect();
        let bones = find(nodes, order, &places)?;
        let at = |b: usize| bones[b].map(|i| places[i]);
        let must = |b: usize| at(b).expect("checked by find");
        let mut left = must(7) - must(11);
        left.y = 0.0;
        let left = left.try_normalize().ok_or("arms, because they lie on each other")?;
        let turn = Quat::from_mat3(&Mat3::from_cols(left, Vec3::Y, left.cross(Vec3::Y))).conjugate().normalize();
        let dir = |a: usize, b: usize| Some(turn * (at(b)? - at(a)?));

        let mut fix = vec![Quat::IDENTITY; BONES.len()];
        for (s, x) in [(0, Vec3::X), (1, Vec3::NEG_X)] {
            let (arm, leg, palm) = (7 + s * ARMS, LEG + s * LEGS, FINGERS + s * HANDS);
            // Straight out, or a little higher for who holds the arms away from a wide body.
            let away = bones[arm].map_or(0.0, |i| nodes[i].spread);
            let out = Vec3::new(x.x * away.cos(), away.sin(), 0.0);
            fix[arm] = dir(arm, arm + 1).map_or(Quat::IDENTITY, |d| arc(d, out));
            fix[arm + 1] = dir(arm + 1, arm + 2).map_or(fix[arm], |d| arc(d, out));
            // What sits on the arm comes along, and is then straightened.
            let along = |from: Quat, a: usize, b: usize| dir(a, b).map_or(from, |d| arc(from * d, x) * from);
            fix[arm + 2] = along(fix[arm + 1], arm + 2, palm + 6);
            for f in 0..5 {
                for j in 0..3 {
                    let b = palm + f * 3 + j;
                    fix[b] = match (f, j) {
                        (0, _) => fix[arm + 2],
                        (_, 2) => fix[b - 1],
                        _ => along(fix[arm + 2], b, b + 1),
                    };
                }
            }
            fix[leg] = dir(leg, leg + 1).map_or(Quat::IDENTITY, |d| arc(d, Vec3::NEG_Y));
            fix[leg + 1] = dir(leg + 1, leg + 2).map_or(fix[leg], |d| arc(d, Vec3::NEG_Y));
            // Feet stand flat in every pose; they only turn to the front.
            fix[leg + 2] = dir(leg + 2, leg + 3).map_or(Quat::IDENTITY, |d| arc(d.with_y(0.0), Vec3::Z));
            fix[leg + 3] = fix[leg + 2];
            // Cloth on a thigh turns with it.
            fix[COAT + 1 + s] = fix[leg];
            fix[COAT + 4 + s] = fix[leg];
        }
        let tee = bones.iter().zip(&fix).map(|(b, f)| b.map_or(Quat::IDENTITY, |i| (*f * turn * rotation(&rest[i])).normalize())).collect();
        let ankle = at(16).or(at(15)).expect("checked by find").y.min(at(20).or(at(19)).expect("checked by find").y);
        if must(HIPS).y - ankle <= 1e-6 {
            return Err("legs below the hips; is the model lying down?".into());
        }
        // Who rests with bent knees stands higher once a move stretches them.
        let bent = (0..2).filter_map(|s| {
            let [a, b, c] = [0, 1, 2].map(|j| at(LEG + s * LEGS + j));
            let (a, b, c) = (a?, b?, c?);
            Some(a.distance(b) + b.distance(c) - (a.y - c.y))
        });
        let mut hips = must(HIPS);
        hips.y += bent.reduce(f32::min).unwrap_or(0.0).max(0.0);
        let mut human = Human { leg: hips.y - ankle, hips, turn, tee, bones, grips: [None; 2] };
        human.grips = [0, 1].map(|s| human.fist(s, rest));
        Ok(human)
    }

    fn fist(&self, side: usize, rest: &[Mat4]) -> Option<Mat4> {
        let place = |b: usize| self.bones[b].map(|i| rest[i].w_axis.truncate());
        let (hand, knuckles) = (9 + side * ARMS, FINGERS + side * HANDS);
        let bone = self.bones[hand]?;
        // From a direction in the T-pose to the one at rest.
        let back = rotation(&rest[bone]) * self.tee[hand].conjugate();
        let wrist = place(hand)?;
        let fingers = place(knuckles + 6).map(|k| k - wrist).filter(|d| d.length() > 1e-6);
        // Without fingers, the way to the knuckles is about a third of the forearm.
        let reach = fingers.map_or_else(|| place(hand - 1).map_or(0.0, |e| e.distance(wrist) * 0.35), |d| d.length());
        let out = fingers.unwrap_or(back * if side == 0 { Vec3::X } else { Vec3::NEG_X }).normalize();
        let across = place(knuckles + 3).zip(place(knuckles + 12)).map_or(back * Vec3::Z, |(index, little)| index - little);
        let up = across.reject_from_normalized(out).try_normalize()?;
        let palm = if side == 0 { out.cross(up) } else { up.cross(out) };
        let at = wrist + out * reach * 0.85 + palm * reach * 0.33;
        let grip = Mat4::from_cols(up.cross(-out).extend(0.0), up.extend(0.0), (-out).extend(0.0), at.extend(1.0));
        Some(rest[bone].inverse() * grip)
    }

    /// Where a closed hand holds something: the hand bone, and from there to a place in the fist
    /// whose y goes along a held stick, out of the fist at the thumb, and whose -z goes on from the
    /// arm, as a barrel does. It is the same on every skeleton, unlike the axes of the bone.
    pub fn grip(&self, name: &str) -> Option<(usize, Mat4)> {
        let side = GRIPS.iter().position(|g| *g == name)?;
        Some((self.bones[9 + side * ARMS]?, self.grips[side]?))
    }

    /// Some skeletons rest looking to one side and are turned to the front by every move. The moves
    /// are right about where the front is. `poses` has one pose of each move.
    pub fn face(&mut self, nodes: &[ModelNode], order: &[usize], rest: &[Mat4], poses: impl Iterator<Item = Pose>) {
        let root = root_bone(nodes, self);
        let quarters: Vec<i32> = poses
            .map(|p| {
                let g = globals(nodes, order, |i| p.locals[i].matrix());
                let moved = root.map_or(Mat4::IDENTITY, |r| root_motion(&rest[r], &g[r]));
                // The way across the hips also tells it for one who lies or crawls.
                let across = self.read(&g, moved).0[HIPS].unwrap_or(Quat::IDENTITY) * Vec3::X;
                let quarter = (-across.z).atan2(across.x).to_degrees() / 90.0;
                if across.y.abs() < 0.5 && (quarter - quarter.round()).abs() < 0.3 { quarter.round() as i32 & 3 } else { 0 }
            })
            .collect();
        if let Some(q) = (1..4).find(|q| quarters.len() > 1 && quarters.iter().filter(|x| *x == q).count() * 4 >= quarters.len() * 3) {
            self.turn = (Quat::from_rotation_y(-q as f32 * std::f32::consts::FRAC_PI_2) * self.turn).normalize();
        }
    }

    /// Rotation of each bone away from the T-pose, and the way of the hips in leg lengths.
    /// `root` is what the whole character did; it is taken out.
    pub(crate) fn read(&self, globals: &[Mat4], root: Mat4) -> (Vec<Option<Quat>>, Vec3) {
        let back = root.inverse();
        let turns = self.bones.iter().zip(&self.tee).map(|(b, tee)| b.map(|i| (self.turn * rotation(&(back * globals[i])) * tee.conjugate()).normalize())).collect();
        let hips = back.transform_point3(globals[self.bones[HIPS].expect("checked by find")].w_axis.truncate());
        (turns, self.turn * (hips - self.hips) / self.leg)
    }

    /// Place of a bone as seen from the T-pose, in leg lengths over the resting hips.
    pub(crate) fn place(&self, globals: &[Mat4], root: Mat4, bone: usize) -> Option<Vec3> {
        let p = globals[self.bones[bone]?].w_axis.truncate();
        Some(self.turn * (root.inverse().transform_point3(p) - self.hips) / self.leg)
    }

    /// Turns the model to look along +z.
    pub fn facing(&self) -> Quat {
        self.turn
    }

    /// The move for this skeleton.
    pub fn bake(&self, model: &Model, m: &Move) -> Animation {
        let pose = model.rest_pose();
        let rest = model.globals(&pose);
        let of: Vec<Option<usize>> = {
            let mut v = vec![None; model.nodes.len()];
            self.bones.iter().enumerate().for_each(|(b, i)| if let Some(i) = i { v[*i] = Some(b) });
            v
        };
        // Only what lies on the way from the root to a bone matters.
        let mut used = vec![false; model.nodes.len()];
        for i in self.bones.iter().flatten() {
            let mut at = Some(*i);
            while let Some(i) = at.filter(|i| !used[*i]) {
                used[i] = true;
                at = model.nodes[i].parent;
            }
        }
        let keys = m.keys();
        let mut turns: Vec<Vec<Vec4>> = vec![vec![]; BONES.len()];
        let mut places: Vec<Vec<Vec4>> = vec![vec![]; BONES.len()];
        let holds: Vec<Option<usize>> = (0..BONES.len()).map(|b| self.held(model, b)).collect();
        // What is carried comes after what carries it, with everything that hangs on it.
        let mut later = vec![0; model.nodes.len()];
        for _ in 0..4 {
            for i in model.order.iter().copied() {
                let parent = model.nodes[i].parent.map_or(0, |p| later[p]);
                let carrier = of[i].and_then(|b| holds[b]).map_or(0, |h| later[h] + 1);
                later[i] = parent.max(carrier);
            }
        }
        let mut order: Vec<usize> = model.order.iter().copied().filter(|i| used[*i]).collect();
        order.sort_by_key(|i| later[*i]);
        for k in 0..keys {
            let mut now = rest.clone();
            for i in order.iter().copied() {
                let parent = model.nodes[i].parent.map_or(Mat4::IDENTITY, |p| now[p]);
                let mut local = pose.locals[i];
                if let Some(b) = of[i] {
                    if b == HIPS {
                        let p = self.hips + self.turn.conjugate() * (m.hips(k) * self.leg);
                        local.t = parent.inverse().transform_point3(p);
                        places[b].push(local.t.extend(0.0));
                    } else if let Some(h) = holds[b] {
                        // Hangs on the wrong bone, as feet on the root do; so it is carried along.
                        let p = (now[h] * rest[h].inverse()).transform_point3(rest[i].w_axis.truncate());
                        local.t = parent.inverse().transform_point3(p);
                        places[b].push(local.t.extend(0.0));
                    }
                    if let Some(d) = m.turn(b, k) {
                        local.r = (rotation(&parent).conjugate() * self.turn.conjugate() * d * self.tee[b]).normalize();
                        turns[b].push(local.r.into());
                    }
                }
                now[i] = parent * local.matrix();
            }
        }
        let times: Vec<f32> = (0..keys).map(|k| m.time(k)).collect();
        let mut channels = vec![];
        for (b, i) in self.bones.iter().enumerate() {
            let Some(node) = *i else { continue };
            let mut add = |curve| channels.push(Channel { node, times: times.clone(), curve, step: false, cubic: false });
            if turns[b].len() == keys {
                add(Curve::Rotation(std::mem::take(&mut turns[b])));
            }
            if places[b].len() == keys {
                add(Curve::Translation(std::mem::take(&mut places[b])));
            }
        }
        Animation { name: m.name.clone(), length: m.seconds, channels }
    }

    /// The bone that should carry `b`, when the skeleton hangs it elsewhere.
    fn held(&self, model: &Model, b: usize) -> Option<usize> {
        let want = match b {
            LEG | RIGHT_LEG => self.bones[HIPS]?,
            15 | 16 | 17 | 19 | 20 | 21 | 8 | 9 | 12 | 13 => self.bones[b - 1]?,
            _ => return None,
        };
        let mut at = model.nodes[self.bones[b]?].parent;
        while let Some(i) = at {
            if i == want {
                return None;
            }
            at = model.nodes[i].parent;
        }
        Some(want)
    }

    /// From a way in the T-pose to the same one on a bone that stands as `now`.
    pub(crate) fn from_tee(&self, bone: usize, now: &Mat4, way: Vec3) -> Vec3 {
        rotation(now) * (self.tee[bone].conjugate() * way)
    }

    /// Model node of a bone by Godot's name.
    pub fn bone(&self, name: &str) -> Option<usize> {
        BONES.iter().position(|b| *b == name).and_then(|b| self.bones[b])
    }
}

fn is_root(name: &str) -> bool {
    words(name).0.iter().any(|w| matches!(w.as_str(), "root" | "armature" | "motion" | "rig"))
}

/// The bone above the hips that carries the whole character, if there is one.
pub(crate) fn root_bone(nodes: &[ModelNode], human: &Human) -> Option<usize> {
    let mut at = nodes[human.bones[HIPS]?].parent;
    let mut found = None;
    while let Some(i) = at {
        if is_root(&nodes[i].name) {
            found = Some(found.unwrap_or(i));
        }
        at = nodes[i].parent;
    }
    found
}

/// How the whole character moved: along the ground, and around.
pub(crate) fn root_motion(rest: &Mat4, now: &Mat4) -> Mat4 {
    let t = now.w_axis.truncate() - rest.w_axis.truncate();
    let turn = rotation(now) * rotation(rest).conjugate();
    let yaw = Quat::from_xyzw(0.0, turn.y, 0.0, turn.w);
    let yaw = if yaw.length_squared() > 1e-6 { yaw.normalize() } else { Quat::IDENTITY };
    let at = rest.w_axis.truncate();
    Mat4::from_translation(at + t.with_y(0.0)) * Mat4::from_quat(yaw) * Mat4::from_translation(-at)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_many_makers() {
        use Part::*;
        for (name, want) in [
            ("mixamorig:LeftUpLeg", Some((UpperLeg, Some(0), None))),
            ("mixamorig:RightHandIndex2", Some((Finger(1), Some(1), Some(2)))),
            ("mixamorig:LeftToeBase", Some((Toes, Some(0), None))),
            ("Bip01 L UpperArm", Some((UpperArm, Some(0), None))),
            ("Bip001 R Calf", Some((LowerLeg, Some(1), None))),
            ("Bip01 Spine1", Some((Spine, None, Some(1)))),
            ("DEF-upper_arm.L", Some((UpperArm, Some(0), None))),
            ("DEF-thigh.L.001", Some((UpperLeg, Some(0), Some(1)))),
            ("DEF-f_ring.02.R", Some((Finger(3), Some(1), Some(2)))),
            ("thigh_twist_01_l", None),
            ("ik_foot_l", None),
            ("ball_r", Some((Toes, Some(1), None))),
            ("clavicle_l", Some((Shoulder, Some(0), None))),
            ("LeftThumbProximal", Some((Finger(0), Some(0), Some(2)))),
            ("rightUpperArm", Some((UpperArm, Some(1), None))),
            ("lowerarm.r", Some((LowerArm, Some(1), None))),
            ("J_Bip_L_LowerLeg", Some((LowerLeg, Some(0), None))),
            ("handslot.r", None),
            ("Sword", None),
            ("CoatBack", Some((CoatBack, None, None))),
            ("LeftCoatBack", Some((CoatBack, Some(0), None))),
            ("RightCoatHem", Some((CoatHem, Some(1), None))),
            ("Head_end", None),
        ] {
            assert_eq!(part(name), want, "{name}");
        }
    }

    #[test]
    fn arms_that_rest_away_from_a_wide_body_stay_away() {
        let none: std::rc::Rc<dyn mote_core::AssetSource> = std::rc::Rc::new(mote_core::MemoryAssets::new(&[]));
        let path = crate::made::make(r#"{"kind": "person", "figure": 0.5, "weight": 0.7, "hips": 1, "outfit": "nurse", "triangles": 1000}"#);
        let model = crate::load(&none, &path).expect("made");
        let rest = model.globals(&model.rest_pose());
        let mut nodes = model.nodes.clone();
        let arm = nodes.iter().position(|n| n.name == "LeftUpperArm").unwrap();
        let spread = nodes[arm].spread;
        assert!(spread > 0.1, "{spread}");
        let with = Human::find(&nodes, &model.order, &rest).unwrap();
        nodes[arm].spread = 0.0;
        let without = Human::find(&nodes, &model.order, &rest).unwrap();
        // Every move is told from the T-pose: a T-pose that lies higher takes the arm out by as much.
        assert!((with.tee[7].angle_between(without.tee[7]) - spread).abs() < 0.01);
        assert!(with.tee[7].angle_between(rotation(&rest[arm])) < 0.01, "the model rests as the file says");
        assert!(with.tee[9].angle_between(without.tee[9]) < 0.01, "hands turn as before");
    }
}
