//! Heads seen from close by: they blink, look about, and show what somebody feels.
//!
//! Nothing here is part of the game's state. What a face does by itself follows from the id of its unit and the time,
//! so the same moment always looks the same.

use crate::scene3d::Walk;
use mote_core::draw::{Feeling, MOODS};
use mote_core::nodes::CrowdInstance3D;
use mote_core::NodeId;
use mote_model::Model;
use std::collections::HashMap;

use crate::meshes::ModelParts;

/// More faces than this are not shown in one picture: each is worked out and sent to the graphics card anew.
const MOST: usize = 6;

/// How far a face goes for each of `MOODS`, by morph target.
const SHOWN: [&[(&str, f32)]; MOODS.len()] = [
    // calm
    &[],
    // glad
    &[("mouthSmileLeft", 0.50), ("mouthSmileRight", 0.50), ("cheekSquint", 0.45), ("eyeSquint", 0.22), ("mouthUpperUp", 0.12), ("browOuterUpLeft", 0.10), ("browOuterUpRight", 0.10)],
    // sad
    &[("browInnerUp", 1.10), ("mouthFrown", 0.75), ("mouthShrugLower", 0.30), ("eyeBlink", 0.14), ("eyeLookDown", 0.18)],
    // afraid
    &[("browInnerUp", 0.75), ("browOuterUpLeft", 0.45), ("browOuterUpRight", 0.45), ("eyeWide", 0.80), ("jawOpen", 0.14), ("mouthStretch", 0.55)],
    // angry
    &[("browDownLeft", 1.60), ("browDownRight", 1.60), ("eyeSquint", 0.35), ("noseSneer", 0.60), ("mouthPress", 0.50), ("mouthFrown", 0.30)],
    // disgusted
    &[("noseSneer", 0.80), ("browDownLeft", 0.45), ("browDownRight", 0.55), ("mouthUpperUp", 0.40), ("mouthFrown", 0.40), ("eyeSquint", 0.35), ("cheekSquint", 0.30)],
    // pain
    &[("browDownLeft", 1.10), ("browDownRight", 1.10), ("browInnerUp", 0.55), ("eyeSquint", 0.60), ("eyeBlink", 0.45), ("cheekSquint", 0.70), ("noseSneer", 0.45), ("mouthStretch", 0.65), ("jawOpen", 0.10), ("mouthUpperUp", 0.35)],
    // surprised
    &[("browInnerUp", 0.70), ("browOuterUpLeft", 0.80), ("browOuterUpRight", 0.80), ("eyeWide", 0.75), ("jawOpen", 0.30), ("mouthFunnel", 0.20)],
    // tired
    &[("eyeBlink", 0.30), ("browInnerUp", 0.22), ("mouthFrown", 0.18), ("eyeLookDown", 0.12), ("jawOpen", 0.03)],
    // thinking
    &[("browDownLeft", 0.45), ("browDownRight", 0.20), ("eyeSquint", 0.25), ("mouthPress", 0.40), ("mouthPucker", 0.15), ("eyeLookUp", 0.20), ("eyeLookLeft", 0.35)],
    // shouting
    &[("jawOpen", 0.75), ("browDownLeft", 1.20), ("browDownRight", 1.20), ("mouthUpperUp", 0.45), ("mouthLowerDown", 0.45), ("noseSneer", 0.55), ("mouthStretch", 0.25)],
    // asleep
    &[("eyeBlink", 1.0), ("jawOpen", 0.04), ("eyeLookDown", 0.30)],
    // dead
    &[("eyeBlink", 0.45), ("jawOpen", 0.16), ("eyeLookUp", 0.15)],
    // wild
    &[("browDownLeft", 1.40), ("browDownRight", 1.20), ("eyeWide", 0.60), ("noseSneer", 0.65), ("mouthUpperUp", 0.50), ("mouthLowerDown", 0.40), ("jawOpen", 0.30)],
];

/// The faces of one picture and what they showed in the last one.
#[derive(Default)]
pub struct Faces {
    now: HashMap<i64, (Vec<(&'static str, f32)>, f64)>,
    /// Who has one in this picture.
    who: Vec<i64>,
    /// Whose heads follow somebody, see `crowd.watch`. Their eyes stay there as well, but for small glances.
    watch: std::collections::HashSet<i64>,
}

impl Faces {
    pub fn begin(&mut self, w: &mote_core::World) {
        self.watch = w.watches().into_iter().map(|w| w.0).collect();
        let who = std::mem::take(&mut self.who);
        self.now.retain(|id, _| who.contains(id));
    }
    /// Whether one more face fits into the picture.
    pub fn takes(&mut self, id: i64) -> bool {
        self.who.contains(&id) || self.who.len() < MOST && { self.who.push(id); true }
    }
    /// How far each morph target goes. A new mood comes over a face, it does not jump into it.
    fn weights(&mut self, id: i64, feeling: Feeling, time: f64) -> HashMap<&'static str, f32> {
        let shown = SHOWN.get(feeling.mood as usize).copied().unwrap_or(&[]);
        let wants = |name: &str| shown.iter().find(|s| s.0 == name).map_or(0.0, |s| s.1 * feeling.strength * one_sided(id, name));
        let (held, seen) = self.now.entry(id).or_insert_with(|| (shown.iter().map(|s| (s.0, wants(s.0))).collect(), time));
        // Eyes and brows are quick, the rest follows.
        let step = (time - *seen).clamp(0.0, 1.0) as f32;
        *seen = time;
        for s in shown {
            if held.iter().all(|h| h.0 != s.0) { held.push((s.0, 0.0)); }
        }
        for (name, w) in held.iter_mut() {
            *w += (wants(name) - *w) * (1.0 - (-step / if name.starts_with("mouth") || *name == "jawOpen" { 0.22 } else { 0.13 }).exp());
        }
        held.retain(|h| h.1.abs() > 0.002 || wants(h.0) != 0.0);
        let mut all: HashMap<&str, f32> = held.iter().copied().collect();
        by_itself(&mut all, id, feeling, time, if self.watch.contains(&id) { 0.3 } else { 1.0 });
        all
    }
}

/// A number between 0 and 1 that belongs to a unit, a purpose and a moment.
fn chance(id: i64, what: u64, n: i64) -> f32 {
    let mut x = (id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ what.wrapping_mul(0xbf58_476d_1ce4_e5b9) ^ (n as u64).wrapping_mul(0x94d0_49bb_1331_11eb);
    x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ x >> 31) >> 40) as f32 / (1u64 << 24) as f32
}

/// No face moves the same on both sides.
fn one_sided(id: i64, name: &str) -> f32 {
    let lean = chance(id, 1, 0) * 0.3 - 0.15;
    if name.ends_with("Left") { 1.0 + lean } else if name.ends_with("Right") { 1.0 - lean } else { 1.0 }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A value that wanders between -1 and 1, with a new aim every `every` seconds.
fn wander(id: i64, what: u64, time: f64, every: f64) -> f32 {
    let at = time / every + chance(id, what, -1) as f64;
    let n = at.floor();
    let v = |k: i64| chance(id, what, k) * 2.0 - 1.0;
    v(n as i64) + (v(n as i64 + 1) - v(n as i64)) * smooth((at - n) as f32)
}

/// Where the eyes point, right and up. They jump, and mostly come back to what is before them.
fn glance(id: i64, time: f64) -> (f32, f32) {
    const EVERY: f64 = 1.3;
    let at = time / EVERY + chance(id, 2, -1) as f64;
    let n = at.floor() as i64;
    let aim = |n: i64| {
        let far = match chance(id, 3, n) { c if c < 0.45 => 0.0, c if c < 0.88 => 0.12, _ => 0.50 };
        ((chance(id, 4, n) * 2.0 - 1.0) * far, (chance(id, 5, n) * 2.0 - 1.0) * far * 0.5)
    };
    // Each jump begins somewhere within its span, and takes a twentieth of a second.
    let (a, b) = (aim(n - 1), aim(n));
    let k = smooth(((at - at.floor()) as f32 - chance(id, 6, n) * 0.8) * EVERY as f32 / 0.05);
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
}

/// How far the lids are shut by blinking.
fn blink(id: i64, time: f64, every: f64) -> f32 {
    let at = time / every + chance(id, 7, -1) as f64;
    let n = at.floor() as i64;
    let since = ((at - at.floor()) as f32 - 0.1 - chance(id, 8, n) * 0.6) * every as f32;
    let one = |t: f32| if t < 0.0 { 0.0 } else if t < 0.07 { smooth(t / 0.07) } else { 1.0 - smooth((t - 0.10) / 0.16) };
    one(since).max(if chance(id, 9, n) < 0.2 { one(since - 0.34) } else { 0.0 })
}

/// What a face does whatever it feels.
fn by_itself(all: &mut HashMap<&'static str, f32>, id: i64, f: Feeling, time: f64, roams: f32) {
    let mood = MOODS.get(f.mood as usize).copied().unwrap_or("calm");
    if mood == "dead" {
        return lids(all, 0.0);
    }
    if mood == "asleep" {
        *all.entry("jawOpen").or_default() += 0.015 * (wander(id, 10, time, 2.1) + 1.0);
        return lids(all, 0.0);
    }
    let mut add = |name: &'static str, w: f32| *all.entry(name).or_default() += w;
    let (x, y) = glance(id, time);
    // Who is afraid looks about more, who thinks stays with one thing.
    let lively = match mood { "afraid" => 1.8, "wild" => 0.5, "thinking" => 0.4, _ => 1.0 } * roams;
    let (x, y) = (x * lively, y * lively);
    add("eyeLookRight", x.max(0.0));
    add("eyeLookLeft", (-x).max(0.0));
    add("eyeLookUp", y.max(0.0));
    add("eyeLookDown", (-y).max(0.0));
    // Small moves that nobody notices, but everybody misses.
    add("browInnerUp", 0.05 * wander(id, 11, time, 2.7));
    add("browOuterUpLeft", 0.05 * wander(id, 12, time, 3.4).max(0.0));
    add("mouthPress", 0.14 * (wander(id, 13, time, 2.9) - 0.4).max(0.0));
    add("mouthSmileLeft", 0.05 * wander(id, 14, time, 4.3));
    add("mouthSmileRight", 0.05 * wander(id, 15, time, 4.1));
    if mood == "wild" {
        let snap = wander(id, 16, time, 0.45);
        add("jawOpen", 0.25 * snap);
        add("noseSneer", 0.25 * wander(id, 17, time, 0.6));
        add("mouthStretch", 0.25 * wander(id, 18, time, 0.7).max(0.0));
    }
    if f.talks {
        // Syllables within words within sentences, with breaths between them.
        let speaks = smooth((wander(id, 19, time, 1.1) + 0.75) * 3.0);
        let sound = |what, every| (wander(id, what, time, every) * 0.5 + 0.5) * speaks;
        add("jawOpen", 0.26 * sound(20, 0.11));
        add("mouthFunnel", 0.35 * (sound(21, 0.17) - 0.35).max(0.0));
        add("mouthPucker", 0.40 * (sound(22, 0.21) - 0.45).max(0.0));
        add("mouthStretch", 0.30 * (sound(23, 0.19) - 0.40).max(0.0));
        add("mouthLowerDown", 0.30 * sound(24, 0.13));
        add("mouthUpperUp", 0.14 * sound(25, 0.15));
        add("browInnerUp", 0.25 * wander(id, 26, time, 0.8).max(0.0) * speaks);
    }
    lids(all, blink(id, time, match mood { "afraid" | "sad" => 2.8, "wild" => 9.0, "surprised" => 6.0, _ => 4.2 }));
}

/// Lids go along with the eyes, and bow over them on their way down.
fn lids(all: &mut HashMap<&'static str, f32>, blink: f32) {
    let of = |all: &HashMap<&'static str, f32>, name: &str| all.get(name).copied().unwrap_or(0.0);
    let held = (of(all, "eyeBlink") + 0.35 * of(all, "eyeLookDown")).clamp(0.0, 1.0);
    let shut = held.max(blink);
    all.insert("eyeBlink", shut);
    all.insert("eyeBlinkHalf", 2.2 * shut * (1.0 - shut));
    // A wide eye has to close too.
    let open = of(all, "eyeWide") * (1.0 - shut);
    all.insert("eyeWide", open);
}

impl Walk<'_> {
    /// The parts of a unit's portrait with its face as it is now, by mesh.
    pub(crate) fn face(&mut self, faces: &mut Faces, id: NodeId, u: (i64, Feeling), full: &Model, time: f64) -> Option<(std::sync::Arc<Model>, ModelParts)> {
        let (model, parts) = self.meshes.of_model(self.w, self.sh, id, CrowdInstance3D::portrait_model)?;
        if crate::crowd3d::bones(&model) != crate::crowd3d::bones(full) {
            self.sh.error(id, "portrait_model needs the bones of model".into());
            return None;
        }
        let all = faces.weights(u.0, u.1, time);
        let mut parts = (*parts).clone();
        for (m, mesh) in model.meshes.iter().enumerate() {
            let weights: Vec<f32> = mesh.shapes.iter().map(|s| all.get(s.as_str()).map_or(0.0, |w| w.clamp(-0.3, 1.8))).collect();
            if weights.iter().all(|w| *w == 0.0) { continue }
            for (i, p) in parts[m].iter_mut().enumerate() {
                p.mesh = self.meshes.morphed(&self.sh.gpu, NodeId(u.0 as u64 ^ id.0 << 32), (m, i), &mesh.parts[i].mesh, &weights);
                p.chunks = self.meshes.mesh(p.mesh).chunks.clone();
            }
        }
        Some((model, std::rc::Rc::new(parts)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(mood: &str) -> Feeling {
        Feeling { mood: MOODS.iter().position(|m| *m == mood).unwrap() as u8, strength: 1.0, talks: false }
    }

    #[test]
    fn everybody_blinks_and_looks_about_and_the_dead_do_not() {
        for id in [1, 2, 77] {
            let (mut f, mut dead) = (Faces::default(), Faces::default());
            let (mut shut, mut open, mut turns, mut last) = (0, 0, 0, 0.0f32);
            let still = dead.weights(id, of("dead"), 0.0);
            for t in 0..1800 {
                let time = t as f64 / 60.0;
                let w = f.weights(id, Feeling::default(), time);
                if w["eyeBlink"] > 0.9 { shut += 1 } else if w["eyeBlink"] < 0.2 { open += 1 }
                let x = w["eyeLookRight"] - w["eyeLookLeft"];
                if (x - last).abs() > 0.02 { turns += 1 }
                last = x;
                assert!(w.values().all(|w| w.abs() <= 1.8), "{w:?}");
                assert_eq!(dead.weights(id, of("dead"), time), still);
            }
            assert!((15..120).contains(&shut) && open > 1500 && turns > 10, "{shut} {open} {turns}");
        }
    }

    #[test]
    fn a_mood_comes_over_a_face_and_goes_again() {
        let mut f = Faces::default();
        f.weights(5, Feeling::default(), 0.0);
        let brow = |f: &mut Faces, m, t| f.weights(5, of(m), t)["browDownLeft"];
        let (first, later) = (brow(&mut f, "angry", 0.02), brow(&mut f, "angry", 1.0));
        assert!(first > 0.01 && first < 0.3 && later > 0.6, "{first} {later}");
        assert!(f.weights(5, Feeling::default(), 2.0).get("browDownLeft").is_none_or(|w| *w < 0.01));
    }
}
