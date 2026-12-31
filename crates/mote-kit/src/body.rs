//! The bodies that people are made of: MakeHuman's free shapes (CC0), mixed by age, build and face, and their skeleton.
//!
//! `data/pack_people.py` tells where `people.bin` comes from.

use crate::maths::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Head {
    /// Points of body, eyes, teeth, tongue.
    parts: [usize; 4],
    faces: usize,
    bones: Vec<Named>,
    marks: Vec<String>,
    /// Metres of one step in a shape.
    unit: f32,
    moves: usize,
    /// Name: first move, number of moves.
    shapes: BTreeMap<String, (usize, usize)>,
}
#[derive(Deserialize)]
struct Named {
    name: String,
    parent: Option<usize>,
}

pub struct Data {
    head: Head,
    base: Vec<Vec3>,
    pub faces: Vec<[u32; 4]>,
    pub joints: Vec<[u8; 4]>,
    pub weights: Vec<[f32; 4]>,
    marks: Vec<u8>,
    moves: Vec<u8>,
    /// Pairs of shapes that are each other's opposite, for faces.
    pairs: Vec<(String, String)>,
}

pub fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(include_bytes!("../data/people.bin")).expect("people.bin is whole");
        let n = u32::from_le_bytes(raw[..4].try_into().expect("four")) as usize;
        let head: Head = serde_json::from_slice(&raw[4..4 + n]).expect("people.bin has a head");
        let mut at = 4 + n;
        let mut take = |n: usize| { at += n; &raw[at - n..at] };
        let solid: usize = head.parts.iter().sum();
        let all = solid + head.bones.len() * 2 + 1;
        let short = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]);
        let base = take(all * 6).chunks_exact(6).map(|b| vec3(short(b) as f32, short(&b[2..]) as f32, short(&b[4..]) as f32) * 1e-4).collect();
        let faces = take(head.faces * 8).chunks_exact(8).map(|b| std::array::from_fn(|i| short(&b[i * 2..]) as u16 as u32)).collect();
        let joints = take(solid * 4).chunks_exact(4).map(|b| std::array::from_fn(|i| b[i])).collect();
        let weights = take(solid * 4).chunks_exact(4).map(|b| std::array::from_fn(|i| b[i] as f32 / 255.0)).collect();
        let marks = take(solid * head.marks.len()).to_vec();
        let moves = take(head.moves * 7).to_vec();
        let mut pairs = vec![];
        for (less, more) in [("decr", "incr"), ("down", "up"), ("backward", "forward"), ("in", "out"), ("concave", "convex"), ("compress", "uncompress")] {
            for a in head.shapes.keys() {
                let place = ["head-", "nose-", "mouth-", "chin-", "cheek-", "eye-", "ear-", "forehead-", "eyebrows-"].iter().any(|s| a.starts_with(s));
                if let Some(b) = a.strip_suffix(&format!("-{less}")).map(|a| format!("{a}-{more}")).filter(|b| place && head.shapes.contains_key(b)) {
                    if !["head-age", "head-fat", "eye-bag", "nose-septum", "eye-epicanthus"].iter().any(|s| a.starts_with(s)) {
                        pairs.push((a.clone(), b));
                    }
                }
            }
        }
        Data { head, base, faces, joints, weights, marks, moves, pairs }
    })
}

impl Data {
    /// Numbers of the points: 0 body, 1 eyes, 2 teeth, 3 tongue.
    pub fn part(&self, k: usize) -> std::ops::Range<usize> {
        let a: usize = self.head.parts[..k].iter().sum();
        a..a + self.head.parts[k]
    }
    pub fn bone(&self, name: &str) -> usize { self.head.bones.iter().position(|b| b.name == name).unwrap_or_else(|| panic!("no bone {name}")) }
    pub fn bones(&self) -> impl Iterator<Item = (&str, Option<usize>)> { self.head.bones.iter().map(|b| (b.name.as_str(), b.parent)) }
    /// How much a point is of something, such as `lips`: 0..1.
    pub fn mark(&self, name: &str, point: usize) -> f32 {
        let m = self.head.marks.iter().position(|m| m == name).unwrap_or_else(|| panic!("no mark {name}"));
        self.marks[m * self.head.parts.iter().sum::<usize>() + point] as f32 / 255.0
    }
    /// Calls `f` with every point that a shape moves, and how far. An unknown shape moves nothing.
    pub fn shape(&self, name: &str, mut f: impl FnMut(usize, Vec3)) {
        let Some(&(first, n)) = self.head.shapes.get(name) else { return };
        let (all, unit) = (self.head.moves, self.head.unit);
        let mut point = usize::MAX;
        for i in first..first + n {
            let gap = self.moves[i] as usize;
            if gap == 255 {
                point = point.wrapping_add(255);
                continue;
            }
            point = point.wrapping_add(gap + 1);
            let way = |k: usize| i16::from_le_bytes([self.moves[k * all + i], self.moves[(k + 1) * all + i]]) as f32;
            f(point, vec3(way(1), way(3), way(5)) * unit);
        }
    }
    pub fn face_shapes(&self) -> impl Iterator<Item = &str> { self.head.shapes.keys().filter_map(|k| k.strip_prefix("face:")) }
}

/// What a body is mixed from.
pub struct Build {
    /// 0 woman .. 1 man.
    pub man: f32,
    pub years: f32,
    /// -1 thin .. 1 heavy, and weak .. strong.
    pub weight: f32,
    pub muscle: f32,
    /// Shares of the features, together 1.
    pub features: [f32; 3],
    /// Shapes on top, by name.
    pub more: Vec<(String, f32)>,
    /// Wider or narrower, fuller or flatter than the shapes give: shoulders, chest, waist, hips, each -1 .. 1.
    pub measures: [f32; 4],
}

pub struct Body {
    /// Metres, arms hanging out at half height, soles at y = 0.
    pub p: Vec<Vec3>,
    pub n: Vec<Vec3>,
    /// Head and tail of every bone, as the points stand.
    pub head: Vec<Vec3>,
    pub tail: Vec<Vec3>,
    /// The same skeleton in a T-pose: the place of every bone, and how it turned from where the points stand.
    pub rest: Vec<Vec3>,
    pub turn: Vec<Quat>,
}

impl Build {
    /// A face of its own: a head shape and some strong traits, on small differences everywhere. The first half of the
    /// traits comes from `kin`, so people with the same one look related.
    pub fn face(&mut self, rng: &mut Rng, kin: &mut Rng, much: f32, soft: bool) {
        const HEADS: [&str; 7] = ["head-oval", "head-round", "head-square", "head-rectangular", "head-triangular", "head-invertedtriangular", "head-diamond"];
        // Heavy jaws are for men; the choice takes the same numbers for both.
        const SOFT: [&str; 7] = ["head-oval", "head-round", "head-oval", "head-invertedtriangular", "head-round", "head-invertedtriangular", "head-diamond"];
        let heads = if soft { &SOFT } else { &HEADS };
        const TRAITS: [&str; 26] = [
            "nose-scale-vert", "nose-scale-horiz", "nose-hump", "nose-curve", "nose-point", "nose-volume", "nose-width1", "nose-width3", "nose-scale-depth", "chin-width", "chin-height", "chin-prominent",
            "chin-prognathism", "chin-bones", "cheek-bones", "cheek-volume", "head-scale-horiz", "head-scale-vert", "mouth-scale-horiz", "mouth-upperlip-volume", "mouth-lowerlip-volume", "mouth-trans",
            "eye-scale", "forehead-scale-vert", "forehead-nubian", "eyebrows-trans",
        ];
        let pairs = &data().pairs;
        let mut all: Vec<f32> = pairs.iter().map(|(n, _)| { let v = rng.about(0.3); v * if ["eye", "mouth", "forehead"].iter().any(|s| n.starts_with(s)) { 0.4 } else { 0.7 } }).collect();
        for i in 0..12 {
            let from: &mut Rng = if i < 6 { kin } else { rng };
            let (trait_, v) = (TRAITS[from.below(TRAITS.len())], from.range(0.4, 0.85) * if from.chance(0.5) { -1.0 } else { 1.0 });
            for (p, v0) in pairs.iter().zip(&mut all).filter(|(p, _)| p.0.rsplit_once('-').is_some_and(|(n, _)| n == trait_)) {
                // Where things sit in a face, and how large the eyes are, differs only a little between people.
                *v0 = v * if ["trans", "eye", "forehead", "head-scale"].iter().any(|s| p.0.contains(s)) { 0.45 } else { 1.0 };
            }
        }
        self.more.push((heads[kin.below(HEADS.len())].to_string(), kin.range(0.3, 0.8) * much));
        self.more.push((heads[rng.below(HEADS.len())].to_string(), rng.range(0.1, 0.5) * much));
        for ((less, more), v) in pairs.iter().zip(all) {
            self.more.push((if v < 0.0 { less } else { more }.clone(), (v * much).abs().min(0.9)));
        }
    }

    pub fn grow(&self, height: Option<f32>, sole: f32) -> Body {
        let d = data();
        const AGES: [(f32, &str); 4] = [(1.0, "baby"), (10.0, "child"), (25.0, "young"), (85.0, "old")];
        let y = self.years.clamp(1.0, 85.0);
        let k = (1..4).find(|&i| y <= AGES[i].0).unwrap_or(3);
        let t = (y - AGES[k - 1].0) / (AGES[k].0 - AGES[k - 1].0);
        let ages = [(AGES[k - 1].1, 1.0 - t), (AGES[k].1, t)];
        let three = |v: f32, what: &str| [(format!("min{what}"), (-v).max(0.0)), (format!("average{what}"), 1.0 - v.abs()), (format!("max{what}"), v.max(0.0))];
        // Grown people are drawn a little taller than they are measured, with longer legs and a smaller head.
        let ideal = 0.35 + 0.55 * ((y - 12.0) / 8.0).clamp(0.0, 1.0);
        let mut mix: Vec<(String, f32)> = vec![];
        for (sex, s) in [("female", 1.0 - self.man), ("male", self.man)] {
            for (age, a) in ages {
                for (from, r) in ["caucasian", "african", "asian"].into_iter().zip(self.features) {
                    mix.push((format!("{from}-{sex}-{age}"), s * a * r));
                }
                for (m, mv) in three(self.muscle, "muscle") {
                    for (w, wv) in three(self.weight, "weight") {
                        mix.push((format!("{sex}-{age}-{m}-{w}"), s * a * mv * wv));
                    }
                }
                mix.push((format!("{sex}-{age}-averagemuscle-averageweight-idealproportions"), s * a * ideal));
            }
        }
        let mut p = d.base.clone();
        for (name, v) in mix.iter().chain(&self.more).filter(|m| m.1 > 1e-4) {
            d.shape(name, |i, m| p[i] += m * *v);
        }
        let body = d.part(0);
        let (lo, hi) = p[body.clone()].iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        let scale = height.map_or(1.0, |h| (h - sole) / (hi - lo));
        p.iter_mut().for_each(|v| *v = vec3(v.x, v.y - lo, v.z) * scale + Vec3::Y * sole);
        if self.measures != [0.0; 4] { measure(&mut p, self.measures, height.map_or((hi - lo) / 1.7, |h| h / 1.7)); }
        let mut n = vec![Vec3::ZERO; p.len()];
        for f in &d.faces {
            let f = f.map(|i| i as usize);
            let a = (p[f[2]] - p[f[0]]).cross(p[f[3]] - p[f[1]]);
            f.iter().for_each(|&i| n[i] += a);
        }
        n.iter_mut().for_each(|n| *n = n.normalize_or(Vec3::Y));

        let solid = d.part(3).end;
        let count = d.head.bones.len();
        let (head, tail) = (p[solid..solid + count].to_vec(), p[solid + count..solid + 2 * count].to_vec());
        p.truncate(solid);
        n.truncate(solid);
        let mut body = Body { p, n, head, tail, rest: vec![], turn: vec![] };
        body.stand(0.0);
        body
    }
}

impl Body {
    /// Sets the skeleton's T-pose. `spread`: by how many radians the arms are held away from the body in every move, for
    /// bodies that are wider than the moves were made for. Hands turn as without it, so what they hold lies as it did.
    pub fn stand(&mut self, spread: f32) {
        let (d, head, tail) = (data(), &self.head, &self.tail);
        let count = head.len();
        let (mut rest, mut turn) = (vec![Vec3::ZERO; count], vec![Quat::IDENTITY; count]);
        for (i, (name, parent)) in d.bones().enumerate() {
            let side = head[i].x.signum();
            let up = parent.map_or(Quat::IDENTITY, |p| turn[p]);
            rest[i] = parent.map_or(head[i], |p| rest[p] + turn[p] * (head[i] - head[p]));
            let to = |way: Vec3| Quat::from_rotation_arc((up * (tail[i] - head[i])).normalize_or(way), way) * up;
            let bone = name.trim_start_matches("Left").trim_start_matches("Right");
            turn[i] = match bone {
                "UpperArm" | "LowerArm" => to(vec3(side * cos(spread), sin(spread), 0.0)),
                // Flat, with the palm down.
                "Hand" => {
                    let side_word = &name[..name.len() - 4];
                    let finger = |f: &str| head[d.bone(&format!("{side_word}{f}Proximal"))] - head[i];
                    let (a, b) = (up * finger("Index"), up * finger("Little"));
                    let along = Quat::from_rotation_arc((a + b).normalize_or(Vec3::X), Vec3::X * side);
                    let back = (along * a.cross(b)).normalize_or(Vec3::Y) * side;
                    let back = vec3(0.0, back.y, back.z).normalize_or(Vec3::Y);
                    Quat::from_rotation_arc(back, Vec3::Y) * along * up
                }
                "UpperLeg" | "LowerLeg" => to(Vec3::NEG_Y),
                "Foot" | "Toes" | "Hips" | "Spine" | "Chest" | "UpperChest" | "Neck" | "Head" | "Shoulder" => Quat::IDENTITY,
                n if n.starts_with("Thumb") => up,
                _ => to(Vec3::X * side),
            };
        }
        // Straight legs reach a little further down.
        let drop = head[d.bone("LeftFoot")].y - rest[d.bone("LeftFoot")].y;
        rest.iter_mut().for_each(|r| r.y += drop);
        (self.rest, self.turn) = (rest, turn);
    }
}

/// Moves the points of a standing body, the joints among them, to other measures. Arms go with the shoulders as they
/// are, so that they neither swell nor bend.
fn measure(p: &mut [Vec3], [shoulders, chest, waist, hips]: [f32; 4], u: f32) {
    let d = data();
    let on_arm: Vec<bool> = d.bones().map(|(n, _)| ["Arm", "Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|a| n.contains(a))).collect();
    let (solid, count) = (d.part(3).end, on_arm.len());
    let joint = |name: &str| p[solid + d.bone(name)];
    let arm = joint("LeftUpperArm");
    let (mid, top, bust, middle, hip) = (joint("Hips").z, arm.y, arm.y - 0.13 * u, joint("Spine").y + 0.045 * u, joint("Hips").y - 0.04 * u);
    let shift = shoulders * if shoulders < 0.0 { 0.085 } else { 0.14 } * arm.x.abs();
    let near = |v: f32, at: f32, wide: f32| (-((v - at) / wide).powi(2)).exp();
    for (i, q) in p.iter_mut().enumerate() {
        let share = if i < solid { (0..4).filter(|&j| on_arm[d.joints[i][j] as usize]).map(|j| d.weights[i][j]).sum::<f32>().min(1.0) } else if i < solid + 2 * count { f32::from(on_arm[(i - solid) % count]) } else { 0.0 };
        let (at_waist, at_hips) = (waist * 0.22 * near(q.y, middle, 0.10 * u), hips * 0.23 * near(q.y, hip, 0.13 * u));
        let wide = 1.0 + shoulders * if shoulders < 0.0 { 0.085 } else { 0.14 } * near(q.y, top, 0.11 * u) + chest * 0.04 * near(q.y, bust, 0.08 * u) + at_waist + at_hips;
        let front = ((q.z - mid) / (0.06 * u)).clamp(0.0, 1.0);
        let out = chest * 0.06 * u * near(q.y, bust, 0.075 * u) * near(q.x.abs(), 0.08 * u, 0.07 * u) * front;
        let trunk = vec3(q.x * wide, q.y, mid + (q.z - mid) * (1.0 + 0.7 * (at_waist + at_hips)) + out);
        let along = vec3(q.x + shift * q.x.signum(), q.y, q.z);
        *q = trunk.lerp(along, share);
    }
}
