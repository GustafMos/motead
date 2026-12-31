//! The skin of a person: named places on it, and how deep a point is inside.

use super::{matrix, Patch, Rows, Spot};
use crate::human::{Human, BONES};
use crate::Model;
use glam::{Mat4, Vec3, Vec4};
use mote_core::glam;

/// A place: name, the two bones it lies between and how far from the first to the second, which way out of the body, and
/// whether there is one on each side. Ways are those of a T-pose that looks along +z, for the left side. Last the place that
/// is taken instead when an arm is too short for it.
type Place = (&'static str, &'static str, &'static str, f32, [f32; 3], bool, &'static str);

/// Where the [`mote_core::draw::BODY_PLACES`] are. Those of a pair are written with their side: `LeftWaist`.
pub const PLACES: &[Place] = &[
    ("Waist", "Spine", "Chest", 0.9, [1.0, 0.0, -0.12], true, "Ribs"),
    ("Hip", "Hips", "Spine", 0.3, [1.0, 0.0, 0.0], true, "Waist"),
    ("Ribs", "Chest", "UpperChest", 0.9, [1.0, 0.0, 0.1], true, "UpperArm"),
    ("Shoulder", "Neck", "UpperArm", 0.66, [0.12, 1.0, 0.0], true, "UpperArm"),
    ("ShoulderBlade", "UpperChest", "UpperArm", 0.55, [0.0, 0.0, -1.0], true, "Ribs"),
    ("UpperArm", "UpperArm", "LowerArm", 0.45, [0.0, 0.8, -0.35], true, ""),
    ("Forearm", "LowerArm", "Hand", 0.45, [0.0, 1.0, 0.0], true, ""),
    ("Thigh", "UpperLeg", "LowerLeg", 0.55, [0.0, 0.0, 1.0], true, ""),
    ("Knee", "LowerLeg", "LowerLeg", 0.0, [0.0, 0.0, 1.0], true, "Thigh"),
    ("Cheek", "Head", "Head", 0.0, [1.0, 0.0, 0.75], true, ""),
    ("Forehead", "Head", "Head", 0.0, [0.0, 0.45, 1.0], false, ""),
    ("Nape", "Neck", "Head", 0.4, [0.0, 0.0, -1.0], false, ""),
    ("Chest", "UpperChest", "Neck", 0.4, [0.0, 0.0, 1.0], false, ""),
    ("Belly", "Spine", "Chest", 0.6, [0.0, 0.0, 1.0], false, "Chest"),
    ("Back", "UpperChest", "Neck", 0.35, [0.0, 0.0, -1.0], false, ""),
    ("LowerBack", "Spine", "Chest", 0.8, [0.0, 0.0, -1.0], false, "Back"),
];

/// Bones from the hips up that a trunk is measured by.
const TRUNK: [&str; 4] = ["Hips", "Spine", "Chest", "UpperChest"];
const SLICES: usize = 20;
const TURNS: usize = 24;

struct Corner {
    p: Vec3,
    joints: [u16; 4],
    weights: [f32; 4],
    /// In [`BONES`]; the bone that moves it most, or the nearest one above.
    bone: u8,
}

/// The skin of a model as it is bound to its bones.
pub struct Body {
    corners: Vec<Corner>,
    triangles: Vec<[u32; 3]>,
    /// First matrix of each skin and joint in it, and where the bone was when the skin was made.
    bones: Vec<Option<(usize, Mat4)>>,
    /// For each joint the nearest bone of a person that carries it.
    pub(super) carried: Vec<u8>,
    carriers: Vec<Option<u8>>,
    human: std::sync::Arc<Model>,
    /// How far the trunk goes out from its middle, by height and by angle, and the middles.
    trunk: Vec<([f32; TURNS], Vec3)>,
    low: f32,
    high: f32,
    /// Height of a grown person over 1.75: small people have small measures.
    pub metre: f32,
}

pub(super) fn bone(name: &str) -> usize {
    BONES.iter().position(|b| *b == name).expect("a bone of a person")
}

fn is_arm(b: usize) -> bool {
    let n = BONES[b];
    ["UpperArm", "LowerArm", "Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|x| n.contains(x))
}

impl Body {
    /// Nothing for a model that is no person or has no skin.
    pub fn new(model: &std::sync::Arc<Model>) -> Option<Body> {
        let human = model.human.as_ref().ok()?;
        let mut of = vec![None; model.nodes.len()];
        human.bones.iter().enumerate().for_each(|(b, n)| if let Some(n) = n { of[*n] = Some(b) });
        // What hangs below a bone goes with it.
        for i in &model.order {
            if of[*i].is_none() {
                of[*i] = model.nodes[*i].parent.and_then(|p| of[p]);
            }
        }
        let mut bones = vec![None; BONES.len()];
        let mut carried = vec![];
        for s in &model.skins {
            for (j, inverse) in s.joints.iter().zip(&s.inverse) {
                if let Some(b) = human.bones.iter().position(|n| *n == Some(*j)) {
                    bones[b].get_or_insert((carried.len(), inverse.inverse()));
                }
                carried.push(of[*j].unwrap_or(0) as u8);
            }
        }
        let (mut corners, mut triangles) = (vec![], vec![]);
        for i in &model.order {
            let (Some(mesh), Some(skin)) = (model.nodes[*i].mesh, model.nodes[*i].skin) else { continue };
            let first: usize = model.skins[..skin].iter().map(|s| s.joints.len()).sum();
            for part in model.meshes[mesh].parts.iter().filter(|p| !p.mesh.skin.is_empty()) {
                let base = corners.len() as u32;
                for (v, s) in part.mesh.vertices.iter().zip(&part.mesh.skin) {
                    let most = (0..4).max_by(|a, b| s.weights[*a].total_cmp(&s.weights[*b])).expect("four");
                    corners.push(Corner { p: v.position.into(), joints: s.joints.map(|j| j + first as u16), weights: s.weights, bone: carried[first + s.joints[most] as usize] });
                }
                triangles.extend(part.mesh.indices.chunks_exact(3).map(|t| [t[0] + base, t[1] + base, t[2] + base]));
            }
        }
        let place = |n: &str| bones[bone(n)].map(|b: (usize, Mat4)| b.1.w_axis.truncate());
        let (hips, neck) = (place("Hips")?, place("Neck").or(place("Head"))?);
        let metre = (human.leg / 0.86).max(1e-6);
        let mut body = Body { corners, triangles, bones, carried, carriers: of.iter().map(|b| b.map(|b| b as u8)).collect(), human: model.clone(), trunk: vec![], low: hips.y - 0.35 * human.leg, high: neck.y, metre };
        body.measure();
        Some(body)
    }

    fn human(&self) -> &Human {
        self.human.human.as_ref().expect("checked by new")
    }

    /// The joint of a hand among all of the model.
    pub fn hand_joint(&self, side: usize) -> Option<usize> {
        self.bones[bone(super::HANDS[side])].map(|b| b.0)
    }
    /// From a way as it is in the T-pose to the same one on the chest in a pose.
    pub fn facing(&self, rows: &Rows, way: Vec3) -> Vec3 {
        self.from_tee_now(rows, bone("Hips"), way)
    }

    /// Where a bone was when the skin was made.
    pub(super) fn bound(&self, b: usize) -> Option<Mat4> {
        self.bones[b].map(|b| b.1)
    }
    /// Where a bone is in a pose.
    pub(super) fn bone(&self, rows: &Rows, b: usize) -> Option<Mat4> {
        self.bones[b].map(|(j, m)| matrix(rows, j) * m)
    }
    pub(super) fn skin(&self, rows: &Rows, b: usize) -> Option<Mat4> {
        self.bones[b].map(|(j, _)| matrix(rows, j))
    }
    /// From a way in the T-pose to the same one on this bone as the skin was made.
    pub(super) fn from_tee(&self, b: usize, way: Vec3) -> Vec3 {
        self.human().from_tee(b, &self.bones[b].map_or(Mat4::IDENTITY, |m| m.1), way)
    }
    /// From a way in the T-pose to the same one on this bone in a pose.
    pub(super) fn from_tee_now(&self, rows: &Rows, b: usize, way: Vec3) -> Vec3 {
        self.bone(rows, b).map_or(way, |m| self.human().from_tee(b, &m, way))
    }
    /// The bone that a node of the model goes with.
    pub fn carrier(&self, node: usize) -> Option<u8> {
        self.carriers[node]
    }
    /// The fist of a hand, see [`Human::grip`], where the skin was made.
    pub(super) fn grip(&self, side: usize) -> Option<Mat4> {
        let (_, on) = self.human().grip(crate::human::GRIPS[side])?;
        Some(self.bound(bone(super::HANDS[side]))? * on)
    }

    pub(super) fn corners_of<'a>(&'a self, test: impl Fn(usize) -> bool + 'a) -> impl Iterator<Item = Vec3> + 'a {
        self.corners.iter().filter(move |c| test(c.bone as usize)).map(|c| c.p)
    }
    pub(super) fn triangles_of<'a>(&'a self, test: impl Fn(usize) -> bool + Clone + 'a) -> impl Iterator<Item = (usize, [Vec3; 3])> + Clone + 'a {
        self.triangles.iter().enumerate().filter(move |(_, t)| t.iter().any(|i| test(self.corners[*i as usize].bone as usize))).map(|(i, t)| (i, t.map(|i| self.corners[i as usize].p)))
    }

    /// The place to take instead when an arm is too short for this one.
    pub fn nearer(name: &str) -> Option<String> {
        let side = ["Left", "Right"].into_iter().find(|s| name.starts_with(s)).unwrap_or("");
        let next = PLACES.iter().find(|p| p.0 == &name[side.len()..])?.6;
        (!next.is_empty()).then(|| format!("{side}{next}"))
    }

    /// The surface at one of [`PLACES`].
    pub fn spot(&self, name: &str) -> Result<Spot, String> {
        let (side, plain) = match (name.strip_prefix("Left"), name.strip_prefix("Right")) {
            (Some(r), _) => (Some("Left"), r),
            (_, Some(r)) => (Some("Right"), r),
            _ => (None, name),
        };
        mote_core::draw::body_place(name)?;
        let (_, a, b, k, out, ..) = PLACES.iter().find(|p| p.0 == plain && p.5 == side.is_some()).ok_or_else(|| format!("no place `{name}`"))?;
        let find = |n: &str| {
            let sided = side.map(|s| format!("{s}{n}")).and_then(|n| BONES.iter().position(|b| *b == n));
            sided.or_else(|| BONES.iter().position(|b| *b == n)).expect("a bone of a person")
        };
        // Who has no such bone in the back has the place at the next one.
        let have = |b: usize| (0..=b).rev().find(|b| self.bones[*b].is_some()).unwrap_or(0);
        let (a, b) = (have(find(a)), have(find(b)));
        let at = |b: usize| self.bound(b).map(|m| m.w_axis.truncate()).ok_or_else(|| format!("the model has no bone {}", BONES[b]));
        let mirror = if side == Some("Right") { -1.0 } else { 1.0 };
        let way = |v: Vec3| self.from_tee(a, Vec3::new(v.x * mirror, v.y, v.z)).normalize();
        let mut from = at(a)?.lerp(at(b)?, *k);
        if plain == "Forehead" || plain == "Cheek" {
            // The bone of the head begins at its joint, below the ears.
            from += way(Vec3::Y) * self.metre * if plain == "Cheek" { 0.045 } else { 0.1 };
        }
        // Arms that hang in front of the place are not the place.
        let own = is_arm(a);
        let head = matches!(BONES[a], "Head" | "Neck");
        let table: Vec<bool> = (0..BONES.len()).map(|b| own == is_arm(b) && (own || head || BONES[b] != "Head")).collect();
        let fits = |b: usize| table[b];
        let (mut spot, hit) = Spot::cast(self.triangles_of(fits), from, way(Vec3::from(*out)), way(Vec3::Y), self.metre).ok_or_else(|| format!("the skin of the model has a hole at {name}"))?;
        spot.moved = self.moved(hit, spot.frame.w_axis.truncate());
        Ok(spot)
    }

    /// The skin around a spot as it is in a pose, without the arms, which may be elsewhere in the next moment. `now` is what
    /// [`Spot::now`] gives.
    pub fn patch(&self, rows: &Rows, now: Mat4) -> Patch {
        self.around(rows, now, false)
    }
    /// All of the skin around a spot, for measuring.
    pub fn whole(&self, rows: &Rows, now: Mat4) -> Patch {
        self.around(rows, now, true)
    }
    fn around(&self, rows: &Rows, now: Mat4, whole: bool) -> Patch {
        let joints: Vec<Mat4> = (0..self.carried.len()).map(|j| matrix(rows, j)).collect();
        let at = now.w_axis.truncate();
        let corners: Vec<Vec3> = self.corners.iter().map(|c| c.joints.iter().zip(c.weights).fold(Vec3::ZERO, |p, (j, w)| if w > 0.0 { p + joints[*j as usize].transform_point3(c.p) * w } else { p })).collect();
        let table: Vec<bool> = (0..BONES.len()).map(|b| is_arm(b) && !BONES[b].contains("UpperArm")).collect();
        let loose = |b: u8| table[b as usize];
        // Unless it is an arm that is touched.
        let nearest = self.corners.iter().zip(&corners).min_by(|a, b| a.1.distance_squared(at).total_cmp(&b.1.distance_squared(at)));
        let arm = whole || nearest.is_some_and(|n| loose(n.0.bone) || BONES[n.0.bone as usize].contains("UpperArm"));
        let fits = self.triangles.iter().filter(|t| arm || !t.iter().any(|i| loose(self.corners[*i as usize].bone)));
        Patch::new(fits.map(|t| t.map(|i| corners[i as usize])), now, self.metre)
    }

    /// How a hand lies on a patch in a pose, measured on its skin: for the palm and each finger how near the nearest corner is,
    /// and how deep the deepest, in metres of the hand. `to_spot` leads from the space of the hand to the frame of the spot.
    pub fn measured(&self, rows: &Rows, side: usize, to_spot: Mat4, patch: &Patch) -> Vec<(&'static str, f32, f32)> {
        const PARTS: [&str; 6] = ["Hand", "Thumb", "Index", "Middle", "Ring", "Little"];
        let size = to_spot.x_axis.truncate().length().max(1e-9);
        let mut out: Vec<(&'static str, f32, f32)> = vec![];
        for c in &self.corners {
            let name = BONES[c.bone as usize];
            let Some(part) = name.strip_prefix(["Left", "Right"][side]).and_then(|n| PARTS.iter().find(|p| n.starts_with(**p))) else { continue };
            let p = c.joints.iter().zip(c.weights).filter(|j| j.1 > 0.0).fold(Vec3::ZERO, |p, (j, w)| p + matrix(rows, *j as usize).transform_point3(c.p) * w);
            let gap = patch.gap(to_spot.transform_point3(p)) / size;
            match out.iter_mut().find(|o| o.0 == *part) {
                Some(o) => (o.1, o.2) = (o.1.min(gap.abs()), o.2.min(gap)),
                None => out.push((part, gap.abs(), gap)),
            }
        }
        out.iter_mut().for_each(|o| o.2 = (-o.2).max(0.0));
        out
    }

    /// What moves a point on a triangle.
    fn moved(&self, triangle: usize, p: Vec3) -> Vec<(usize, Vec4)> {
        let c = self.triangles[triangle].map(|i| &self.corners[i as usize]);
        let area = |a: Vec3, b: Vec3, c: Vec3| (b - a).cross(c - a).length();
        let all = area(c[0].p, c[1].p, c[2].p).max(1e-12);
        let mut out: Vec<(usize, Vec4)> = vec![];
        for (k, c) in [area(p, c[1].p, c[2].p), area(c[0].p, p, c[2].p), area(c[0].p, c[1].p, p)].iter().zip(c) {
            for (j, w) in c.joints.iter().zip(c.weights).filter(|w| w.1 > 0.0) {
                let k = c.p.extend(1.0) * (k / all * w);
                match out.iter_mut().find(|o| o.0 == *j as usize) {
                    Some(o) => o.1 += k,
                    None => out.push((*j as usize, k)),
                }
            }
        }
        let sum: f32 = out.iter().map(|o| o.1.w).sum();
        out.iter_mut().for_each(|o| o.1 /= sum.max(1e-6));
        out
    }

    fn measure(&mut self) {
        let middles: Vec<Vec3> = TRUNK.iter().chain(&["Neck"]).filter_map(|n| self.bound(bone(n))).map(|m| m.w_axis.truncate()).collect();
        let middle = |y: f32| {
            let next = middles.iter().position(|m| m.y > y).unwrap_or(middles.len() - 1).max(1);
            let (a, b) = (middles[next - 1], middles[next]);
            let k = ((y - a.y) / (b.y - a.y).max(1e-6)).clamp(0.0, 1.0);
            a.lerp(b, k).with_y(y)
        };
        let step = (self.high - self.low) / SLICES as f32;
        let mut trunk: Vec<([f32; TURNS], Vec3)> = (0..SLICES).map(|i| ([0.0; TURNS], middle(self.low + (i as f32 + 0.5) * step))).collect();
        // Points along the edges, because the triangles are larger than the slices.
        let trunk_only = |b: usize| !is_arm(b) && BONES[b] != "Head";
        let points: Vec<Vec3> = self.triangles_of(trunk_only).flat_map(|(_, t)| (0..3).flat_map(move |i| (0..6).map(move |k| t[i].lerp(t[(i + 1) % 3], k as f32 / 6.0)))).collect();
        for p in points {
            let i = ((p.y - self.low) / step).floor();
            if i >= 0.0 && i < SLICES as f32 {
                let s = &mut trunk[i as usize];
                let r = &mut s.0[turn(p - s.1)];
                *r = r.max((p - s.1).with_y(0.0).length());
            }
        }
        for (r, _) in &mut trunk {
            let was = *r;
            for i in 0..TURNS {
                if was[i] == 0.0 {
                    r[i] = was[(i + 1) % TURNS].max(was[(i + TURNS - 1) % TURNS]);
                }
            }
        }
        self.trunk = trunk;
    }

    /// Takes points of a pose back to where the skin was made, one matrix for each bone of the trunk.
    pub(super) fn unposed(&self, rows: &Rows, to_model: Mat4) -> Vec<(f32, Mat4)> {
        let mut out: Vec<(f32, Mat4)> = TRUNK.iter().filter_map(|n| {
            let b = bone(n);
            Some((self.bound(b)?.w_axis.y, self.skin(rows, b)?.inverse() * to_model))
        }).collect();
        if let Some(f) = out.first_mut() {
            f.0 = f32::MIN;
        }
        out
    }

    /// How deep a ball is in the trunk, in metres of the model; 0 outside.
    pub(super) fn depth(&self, unposed: &[(f32, Mat4)], p: Vec3, radius: f32) -> f32 {
        // The bone whose part of the back the point is beside.
        let Some(q) = unposed.iter().rev().map(|(y, m)| (*y, m.transform_point3(p))).find(|(y, q)| q.y >= *y) else { return 0.0 };
        let q = q.1;
        let i = (q.y - self.low) / (self.high - self.low) * SLICES as f32 - 0.5;
        if i < -1.0 || i > SLICES as f32 {
            return 0.0;
        }
        let (a, b) = ((i.floor().max(0.0) as usize).min(SLICES - 1), (i.floor() as i32 + 1).clamp(0, SLICES as i32 - 1) as usize);
        let k = i - i.floor();
        let of = |s: &([f32; TURNS], Vec3)| {
            let d = q - s.1;
            let t = angle(d) - 0.5;
            let f = t.floor();
            let at = |i: f32| s.0[(i as i32).rem_euclid(TURNS as i32) as usize];
            at(f) + (at(f + 1.0) - at(f)) * (t - f) - d.with_y(0.0).length()
        };
        let (da, db) = (of(&self.trunk[a]), of(&self.trunk[b]));
        (da + (db - da) * k + radius).max(0.0)
    }
}

/// 0 to [`TURNS`].
fn angle(d: Vec3) -> f32 {
    (d.z.atan2(d.x) / std::f32::consts::TAU).rem_euclid(1.0) * TURNS as f32
}
fn turn(d: Vec3) -> usize {
    (angle(d) as usize).min(TURNS - 1)
}

#[test]
fn all_places_are_known() {
    assert_eq!(PLACES.iter().map(|p| (p.0, p.5)).collect::<Vec<_>>(), mote_core::draw::BODY_PLACES);
}
