//! A clothed person: a free body of MakeHuman's shapes, and clothes, hair and gear cut to fit it.
//!
//! The skeleton has Godot's bone names, rests in a T-pose with the soles at y = 0, looks along +z and has the left
//! arm along +x. The points themselves stand with their arms half down, where shoulders and sleeves look best.

use crate::body::{Build, data};
use crate::glb::{Look, Scene, Skin};
use crate::maths::*;
use crate::mesh::{Mesh, Vertex};
use crate::near::{Near, shares};
use crate::net;
use crate::paint::{self, is_color, lin};
use crate::simplify::simplify;
use crate::{Bad, within};
use crate::wear;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Person {
    #[allow(dead_code)]
    kind: String,
    /// Chooses everything that is not given.
    seed: u32,
    pub outfit: Option<String>,
    pub figure: Option<Figure>,
    pub age: Age,
    height: Option<f32>,
    /// -1 thin .. 1 heavy, and -1 weak .. 1 strong.
    weight: Option<f32>,
    muscle: Option<f32>,
    features: Features,
    /// People with the same number look related: features, hair and skin.
    family: Option<u32>,
    /// How much a face differs from the average one: 0..1.
    character: f32,
    skin: Option<String>,
    hair: Option<String>,
    hair_style: Option<Hair>,
    beard: Option<Beard>,
    shirt: Option<String>,
    /// Jacket, or coat with `coat` above 0.
    jacket: Option<String>,
    vest: Option<String>,
    legs: Option<String>,
    shoes: Option<String>,
    boots: bool,
    barefoot: bool,
    sleeves: Sleeves,
    /// How far down to the knees and beyond: 0 a jacket, 1 = to the knee, 1.6 = nearly to the ground.
    coat: f32,
    skirt: f32,
    stockings: Option<String>,
    hat: Option<String>,
    hat_style: HatStyle,
    scarf: Option<String>,
    pack: Option<String>,
    apron: Option<String>,
    belt: Option<String>,
    /// Over the left shoulder to the right hip.
    strap: Option<String>,
    armband: Option<String>,
    gas_mask: bool,
    /// An arm above the elbow or a leg above the knee that is gone, with a bandage.
    without: Option<Limb>,
    /// 0 clean .. 1 filthy.
    dirt: f32,
    dead: Dead,
    /// Adds the 52 shapes of face capture.
    faces: bool,
    /// Bones for the fingers.
    fingers: bool,
    /// About how many triangles.
    triangles: usize,
}

/// `true`, or how rotten: 0..1.
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum Dead { Is(bool), Much(f32) }

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Figure { Man, Woman }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Age { Baby, Child, Teen, Adult, Old }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Features { European, African, Asian }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Hair { Short, Side, Long, Waves, Bun, Bald, Balding }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Beard { None, Stubble, Moustache, Full }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Sleeves { Long, Rolled, Short }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum HatStyle { Cap, Brim, SideCap, Beret, Helmet, Headscarf, Wool }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Limb { LeftArm, RightArm, LeftLeg, RightLeg }

impl Default for Person {
    fn default() -> Person {
        Person {
            kind: String::new(), seed: 1, outfit: None, figure: None, age: Age::Adult, family: None, height: None, weight: None, muscle: None, features: Features::European, character: 0.7,
            skin: None, hair: None, hair_style: None, beard: None, shirt: None, jacket: None, vest: None, legs: None, shoes: None, boots: false, barefoot: false, sleeves: Sleeves::Long,
            coat: 0.0, skirt: 0.0, stockings: None, hat: None, hat_style: HatStyle::Cap, scarf: None, pack: None, apron: None, belt: None, strap: None, armband: None, gas_mask: false,
            without: None, dirt: 0.3, dead: Dead::Is(false), faces: false, fingers: true, triangles: 8000,
        }
    }
}

/// What goes under a description that names an outfit.
pub fn outfit(name: &str) -> Result<&'static str, Bad> {
    Ok(match name {
        "worker" => r##"{"vest": "#4a4238", "legs": "#4b4a48", "shirt": "#a7a08e", "sleeves": "rolled", "hat": "#4d473c", "boots": true}"##,
        "farmer" => r##"{"shirt": "#b9ad92", "legs": "#5b4c38", "vest": "#5d4a35", "hat": "#8a7650", "hat_style": "brim", "boots": true, "dirt": 0.5}"##,
        "farmer-woman" => r##"{"figure": "woman", "shirt": "#a89f8c", "legs": "#5a4a4c", "skirt": 1.35, "apron": "#b3ab98", "hat": "#8c3f33", "hat_style": "headscarf"}"##,
        "town" => r##"{"jacket": "#4a4a4d", "vest": "#4a4a4d", "legs": "#4a4a4d", "shirt": "#cfc8b8", "hat": "#3d3b38", "hat_style": "brim", "dirt": 0.15}"##,
        "town-woman" => r##"{"figure": "woman", "jacket": "#6b4038", "shirt": "#d3cab8", "legs": "#5a4a44", "skirt": 1.05, "hair_style": "waves", "hat": "#4f2d2a", "hat_style": "beret", "dirt": 0.15}"##,
        "refugee" => r##"{"jacket": "#5c5246", "coat": 1.15, "scarf": "#7a5b48", "pack": "#7d6a4a", "hat": "#5b5348", "hat_style": "wool", "dirt": 0.6}"##,
        "partisan" => r##"{"jacket": "#5b5a44", "legs": "#4d4638", "shirt": "#8d846c", "boots": true, "belt": "#3a2a1c", "strap": "#4a3725", "hat": "#4c4a3a", "hat_style": "side-cap", "dirt": 0.45}"##,
        "soldier" => r##"{"jacket": "#6a6a58", "legs": "#62624f", "boots": true, "belt": "#33261a", "strap": "#33261a", "pack": "#5f5f4a", "hat": "#4f5244", "hat_style": "helmet", "dirt": 0.35}"##,
        "nurse" => r##"{"figure": "woman", "shirt": "#8f9aa3", "legs": "#8f9aa3", "skirt": 1.2, "apron": "#bdb8a8", "hat": "#bdb8a8", "hat_style": "headscarf", "armband": "#bdb8a8", "dirt": 0.15}"##,
        _ => return Err(("outfit", format!("unknown outfit `{name}`; known: {OUTFITS}"))),
    })
}
const OUTFITS: &str = "worker, farmer, farmer-woman, town, town-woman, refugee, partisan, soldier, nurse";

const SKINS: [&str; 5] = ["#d3a78f", "#cb9b83", "#cb9c80", "#c1937a", "#ad846b"];
const HAIRS: [&str; 8] = ["#17120f", "#2b2019", "#4a3522", "#6b4a2a", "#96774a", "#b0935f", "#7a4526", "#4f2816"];
const SHIRTS: [&str; 6] = ["#b3aa96", "#8a94a0", "#a08c70", "#c9c0ad", "#7f8a78", "#9a7466"];
const JACKETS: [&str; 6] = ["#4f4a40", "#5c4a38", "#40464f", "#5a5648", "#3c3a38", "#6a5a44"];
const LEGS: [&str; 5] = ["#45454a", "#55493a", "#3a424d", "#5f5848", "#3b3834"];
const SHOES: [&str; 3] = ["#2a201a", "#40301f", "#1c1b1c"];

fn capsule(q: Vec3, a: Vec3, b: Vec3, ra: f32, rb: f32) -> f32 {
    let d = b - a;
    let t = ((q - a).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
    (q - a - d * t).length() - (ra + (rb - ra) * t)
}
fn ball(q: Vec3, c: Vec3, r: Vec3) -> f32 {
    let k = (q - c) / r;
    let l = k.length();
    if l < 1e-4 { -r.min_element() } else { l * (l - 1.0) / (k / r).length() }
}
fn joined(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * (1.0 - h) + a * h - k * h * (1.0 - h)
}
fn bump(x: f32, at: f32, wide: f32) -> f32 { exp(-((x - at) / wide) * ((x - at) / wide)) }

type Field<'a> = Box<dyn Fn(Vec3) -> f32 + 'a>;

/// How a piece hangs on the bones.
#[derive(Clone, Copy)]
enum Hang {
    /// Like the skin below it; the number makes it softer.
    Skin(usize),
    Bone(usize),
    /// Falls from the hips and follows the thighs.
    Skirt,
}

struct Piece<'a> {
    f: Field<'a>,
    lo: Vec3,
    hi: Vec3,
    step: f32,
    color: Vec3,
    /// Marks painted on it: a factor.
    paint: Field<'a>,
    hang: Hang,
}

/// A coat or skirt below the hips: it falls straight down from the widest places of what it lies on.
struct Drape {
    top: f32,
    hem: f32,
    row: f32,
    middle: f32,
    /// Distance from the middle for every row and direction.
    r: Vec<[f32; Drape::WAYS]>,
}
impl Drape {
    const WAYS: usize = 48;
    fn new(on: &dyn Fn(Vec3) -> f32, top: f32, hem: f32, middle: f32, far: f32, flare: f32) -> Drape {
        let row = 0.02;
        let rows = ((top - hem) / row).ceil().max(1.0) as usize + 2;
        let mut last = [0.0f32; Drape::WAYS];
        let r = (0..rows).map(|i| {
            let y = top - i as f32 * row;
            for (k, l) in last.iter_mut().enumerate() {
                let a = k as f32 / Drape::WAYS as f32 * TAU;
                let way = vec3(sin(a), 0.0, cos(a));
                let mut r = far;
                while r > 0.02 {
                    let d = on(vec3(0.0, y, middle) + way * r);
                    if d <= 0.001 { break }
                    r -= d.max(0.004) * 0.7;
                }
                *l = r.max(*l + if i > 0 { flare * row } else { 0.0 });
            }
            // Cloth spans hollows.
            for _ in 0..3 {
                let old = last;
                for k in 0..Drape::WAYS {
                    last[k] = old[k].max((old[(k + 1) % Drape::WAYS] + old[(k + Drape::WAYS - 1) % Drape::WAYS]) * 0.5);
                }
            }
            last
        }).collect();
        Drape { top, hem, row, middle, r }
    }
    fn at(&self, q: Vec3, folds: f32, seed: f32) -> f32 {
        let (x, z) = (q.x, q.z - self.middle);
        let a = libm::atan2f(x, z).rem_euclid(TAU);
        let (i, k) = (((self.top - q.y) / self.row).clamp(0.0, self.r.len() as f32 - 1.001), a / TAU * Drape::WAYS as f32);
        let (i0, k0) = (i as usize, k as usize % Drape::WAYS);
        let (s, t) = (i - i0 as f32, k - k.floor());
        let v = |i: usize| self.r[i][k0] * (1.0 - t) + self.r[i][(k0 + 1) % Drape::WAYS] * t;
        let low = ((self.top - q.y) / 0.5).clamp(0.0, 1.3);
        let wave = sin(a * 9.0 + seed) * 0.6 + sin(a * 14.0 + seed * 2.0 + q.y * 2.0) * 0.4;
        let r = v(i0) * (1.0 - s) + v(i0 + 1) * s + folds * low * (wave + 0.4);
        (((x * x + z * z).sqrt() - r) * 0.85).max(self.hem - q.y).max(q.y - self.top)
    }
}

pub fn build(k: &Person) -> Result<Scene, Bad> {
    for (name, v, lo, hi) in [("coat", k.coat, 0.0, 1.7), ("skirt", k.skirt, 0.0, 1.8), ("dirt", k.dirt, 0.0, 1.0), ("character", k.character, 0.0, 1.0), ("triangles", k.triangles as f32, 300.0, 60000.0)] {
        within(name, v, lo, hi)?;
    }
    for (name, v, lo, hi) in [("height", k.height, 0.5, 2.3), ("weight", k.weight, -1.0, 1.0), ("muscle", k.muscle, -1.0, 1.0)] {
        if let Some(v) = v { within(name, v, lo, hi)?; }
    }
    let rot = match k.dead { Dead::Is(d) => if d { 0.6 } else { 0.0 }, Dead::Much(v) => { within("dead", v, 0.0, 1.0)?; v } };
    for (name, c) in [("skin", &k.skin), ("hair", &k.hair), ("shirt", &k.shirt), ("jacket", &k.jacket), ("vest", &k.vest), ("legs", &k.legs), ("shoes", &k.shoes), ("stockings", &k.stockings), ("hat", &k.hat), ("scarf", &k.scarf), ("pack", &k.pack), ("apron", &k.apron), ("belt", &k.belt), ("strap", &k.strap), ("armband", &k.armband)] {
        if let Some(c) = c { is_color(name, c)?; }
    }

    // What is not given.
    let mut rng = Rng::new(k.seed, 77);
    let mut kin = Rng::new(k.family.unwrap_or(k.seed), 78);
    // Colors between two neighbours of a list.
    let blend = |given: &Option<String>, from: &[&str], r: &mut Rng| {
        let (i, t) = (r.below(from.len() - 1), r.unit());
        given.as_deref().map_or_else(|| lin(from[i]).lerp(lin(from[i + 1]), t), lin)
    };
    let mut pick = |given: &Option<String>, from: &[&str]| { let r = rng.below(from.len()); lin(given.as_deref().unwrap_or(from[r])) };
    let skin = blend(&k.skin, match k.features { Features::European => &SKINS, Features::African => &["#6b4632", "#4f3325", "#7d5540"], Features::Asian => &["#d3a57e", "#c69468", "#dcb48f"] }, &mut kin);
    let hair = blend(&k.hair, if k.age == Age::Old { &["#8e8a84", "#b5b1a9", "#6f6a64"] } else if k.features == Features::European { &HAIRS } else { &["#17130f", "#221a14"] }, &mut kin);
    let (shirt, jacket, legs, shoes) = (pick(&k.shirt, if k.age == Age::Baby { &["#a9b4bd", "#c4bda9", "#b7a7a2"] } else { &SHIRTS }), pick(&k.jacket, &JACKETS), pick(&k.legs, &LEGS), pick(&k.shoes, &SHOES));
    let woman = k.figure.unwrap_or(if rng.chance(0.5) { Figure::Woman } else { Figure::Man }) == Figure::Woman;
    let grown = matches!(k.age, Age::Adult | Age::Old);
    let baby = k.age == Age::Baby;
    let years = match k.age { Age::Baby => 1.0, Age::Child => 8.0, Age::Teen => 15.0, Age::Adult => rng.range(24.0, 50.0), Age::Old => rng.range(66.0, 82.0) };
    let style = k.hair_style.unwrap_or(match (k.age, woman) {
        (Age::Baby, _) => Hair::Bald,
        (_, true) => [Hair::Waves, Hair::Bun, Hair::Long][rng.below(3)],
        (Age::Old, _) => [Hair::Balding, Hair::Side, Hair::Bald][rng.below(3)],
        _ => [Hair::Side, Hair::Short, Hair::Side][rng.below(3)],
    });
    let style = if k.gas_mask && k.hat.is_some() && matches!(style, Hair::Waves | Hair::Long | Hair::Bun) { Hair::Short } else { style };
    let beard = k.beard.unwrap_or(if woman || !grown { Beard::None } else { [Beard::Stubble, Beard::None, Beard::Moustache, Beard::Stubble, Beard::Full][rng.below(5)] });
    let mut make = Build {
        man: if woman { 0.0 } else { 1.0 }, years,
        weight: k.weight.unwrap_or(rng.about(0.6) - rot * 0.6 - if k.age == Age::Child { 0.45 } else { 0.0 }).clamp(-1.0, 1.0),
        muscle: k.muscle.unwrap_or(rng.about(0.5) - rot * 0.3 - if k.age == Age::Child { 0.6 } else { 0.0 }).clamp(-1.0, 1.0),
        features: match k.features { Features::European => [1.0, 0.0, 0.0], Features::African => [0.0, 1.0, 0.0], Features::Asian => [0.0, 0.0, 1.0] },
        more: vec![],
    };
    make.face(&mut rng, &mut kin, k.character * if k.age == Age::Child { 0.45 } else if baby { 0.35 } else if woman { 0.75 } else { 1.05 });
    if woman && !baby {
        make.more.extend([("chin-bones-decr", 0.4), ("chin-width-decr", 0.3), ("cheek-volume-incr", 0.25), ("eye-scale-incr", 0.4), ("mouth-upperlip-volume-incr", 0.3), ("nose-scale-horiz-decr", 0.3), ("eyebrows-trans-up", 0.5), ("eyebrows-angle-down", 0.4)].map(|(n, v)| (n.to_string(), v)));
    }
    if k.age == Age::Child {
        make.more.extend([("head-round", 0.4), ("eye-scale-incr", 0.5), ("chin-bones-decr", 0.5), ("chin-prominent-decr", 0.3), ("cheek-volume-incr", 0.4), ("nose-scale-vert-decr", 0.3), ("nose-hump-decr", 0.4), ("nose-point-up", 0.3), ("mouth-scale-horiz-decr", 0.2), ("neck-scale-horiz-decr", 0.5)].map(|(n, v)| (n.to_string(), v)));
    }
    if rot == 0.0 {
        // At ease: lids a little lower than wide open, brows up in the middle, the corners of the mouth not hanging.
        let (lid, smile, brow) = (rng.range(0.03, 0.14), rng.range(0.08, 0.30), rng.range(0.05, 0.25));
        for (n, v) in [("eyeBlink", lid), ("mouthSmile", smile), ("eyeSquint", 0.05)] {
            for side in ["Left", "Right"] { make.more.push((format!("face:{n}{side}"), v)); }
        }
        make.more.push(("face:browInnerUp".to_string(), brow));
    }
    if k.age == Age::Old {
        make.more.extend([("head-age-incr", 0.9), ("mouth-laugh-lines-in", 0.6), ("eye-bag-incr", 0.6)].map(|(n, v)| (n.to_string(), v)));
    }
    if rot > 0.0 {
        make.more.extend([("cheek-volume-decr", rot), ("cheek-inner-decr", rot * 0.6), ("eye-bag-incr", rot * 0.8), ("head-fat-decr", rot * 0.5), ("face:jawOpen", 0.25 + 0.3 * rot), ("face:mouthStretchLeft", 0.4), ("face:mouthUpperUpRight", 0.4 * rot)].map(|(n, v)| (n.to_string(), v)));
    }
    let d = data();
    let tall = k.height.or(match k.age { Age::Baby => Some(0.74), Age::Child => Some(1.27 + rng.about(0.05)), Age::Teen => Some(1.6 + rng.about(0.05)), Age::Adult => Some(if woman { 1.63 } else { 1.75 } + rng.about(0.075)), Age::Old => Some(if woman { 1.59 } else { 1.70 } + rng.about(0.05)) }).map(|h| h.max(0.5));
    let sole = if k.barefoot || baby { 0.0 } else { 0.02 };
    let body = make.grow(tall, sole);
    let u = tall.expect("always set") / 1.7;
    let h = |name: &str| body.head[d.bone(name)];
    let t = |name: &str| body.tail[d.bone(name)];

    // Measures of the body: skin that clothes lie on, and a finer one of the head.
    let part = d.part(0);
    let all = net::cut(&body.p, &d.faces);
    let (skin_t, inner_t): (Vec<[u32; 3]>, Vec<[u32; 3]>) = all.iter().partition(|t| part.contains(&(t[0] as usize)));
    let (lo, hi) = body.p[part.clone()].iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let near = Near::new(&body.p, &body.n, &skin_t, lo - 0.06 * u, hi + 0.06 * u, (0.015 * u).max(0.0055));
    let (neck, head) = (h("Neck"), h("Head"));
    let head_t: Vec<[u32; 3]> = skin_t.iter().copied().filter(|t| body.p[t[0] as usize].y > neck.y - 0.03 * u).collect();
    let (hlo, hhi) = (vec3(-0.17 * u, neck.y - 0.05 * u, neck.z - 0.17 * u), vec3(0.17 * u, hi.y + 0.04 * u, neck.z + 0.21 * u));
    let face = Near::new(&body.p, &body.n, &head_t, hlo, hhi, 0.0065 * u.max(0.6));
    let (s1, s2, scalp) = (near.soft(3), near.soft(9), face.soft(4));
    let (s1, s2, scalp, face_at) = (&s1, &s2, &scalp, &face);

    // Landmarks of the face, and `hs`, the height of the head, as its ruler.
    let mean = |it: &mut dyn Iterator<Item = usize>| { let (s, n) = it.fold((Vec3::ZERO, 0.0), |(s, n), i| (s + body.p[i], n + 1.0)); s / f32::max(n, 1.0) };
    let eyes = d.part(1);
    let half = eyes.len() / 2;
    let eye = [mean(&mut (eyes.start..eyes.start + half)), mean(&mut (eyes.start + half..eyes.end))];
    let between = (eye[0] + eye[1]) * 0.5;
    let lips = mean(&mut part.clone().filter(|&i| d.mark("lips", i) > 0.5 && body.p[i].z > between.z - 0.02 * u));
    let chin = part.clone().map(|i| body.p[i]).filter(|p| p.x.abs() < 0.02 * u && p.z > lips.z - 0.03 * u && p.y < lips.y && p.y > lips.y - 0.09 * u).fold(f32::MAX, |a, p| a.min(p.y));
    let hs = hi.y - chin;
    let on_head = part.clone().map(|i| body.p[i]).filter(|p| p.y > between.y - 0.02 * hs);
    let (sl, sh) = on_head.fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
    let wide = body.p[part.clone()].iter().filter(|p| p.y > between.y + 0.2 * hs).fold(0.0f32, |a, p| a.max(p.x));
    let skull = vec3(0.0, between.y + 0.12 * hs, (sl.z + sh.z) * 0.5);
    let long = (sh.z - sl.z) * 0.5;
    let q_of = move |p: Vec3| (p - between) / hs;

    let (hips, waist) = (h("Hips"), h("Spine").y + 0.045 * u);
    let knee = (h("LeftLowerLeg").y + h("RightLowerLeg").y) * 0.5;
    let ankle = (h("LeftFoot").y + h("RightFoot").y) * 0.5;
    let xh = (h("LeftHand").x + h("LeftUpperLeg").x) * 0.5;
    let arms = [("Left", 1.0f32), ("Right", -1.0)].map(|(s, x)| (h(&format!("{s}UpperArm")), h(&format!("{s}LowerArm")), h(&format!("{s}Hand")), t(&format!("{s}MiddleDistal")), x));
    let legs_at = ["Left", "Right"].map(|s| (h(&format!("{s}UpperLeg")), h(&format!("{s}LowerLeg")), h(&format!("{s}Foot")), h(&format!("{s}Toes"))));
    let up_neck = (head - neck).normalize_or(Vec3::Y);
    let nape = neck + up_neck * 0.018 * u;
    // Where a sleeve ends: above 0 beyond it. Elsewhere far below.
    let sleeve = move |q: Vec3, how: f32| {
        let (a, b, c, tip, x) = arms[(q.x < 0.0) as usize];
        if q.x * x < a.x * x || capsule(q, a, b, 0.0, 0.0).min(capsule(q, b, c, 0.0, 0.0)).min(capsule(q, c, tip, 0.0, 0.0)) > 0.13 * u {
            return -1.0;
        }
        if how <= 1.0 { (q - a.lerp(b, how)).dot((b - a).normalize()) } else { (q - b.lerp(c, how - 1.0)).dot((c - b).normalize()) }
    };
    // Along the arm: 1 at the elbow, 2 at the wrist.
    let along = move |q: Vec3| {
        let (a, b, c, _, _) = arms[(q.x < 0.0) as usize];
        let s = |a: Vec3, b: Vec3| ((q - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        s(a, b) + s(b, c)
    };
    let seed = k.seed;
    let creases = Noise::long(0.15 * u, 0.065 * u, seed + 3, 2);

    // The shape of the clothes: the trunk, two sleeves and two trouser legs, each spans the hollows of the body in it.
    let chest = h("UpperChest");
    let edge = arms[0].0.x.abs();
    let crotch = (0..60).map(|i| hips.y - i as f32 * 0.004 * u).find(|&y| near.at(vec3(0.0, y, hips.z)) > 0.0).unwrap_or(hips.y - 0.1 * u);
    let cell = (0.0125 * u).max(0.006);
    // Arms that hang beside the trunk are not in it.
    let on_arm: Vec<bool> = d.bones().map(|(n, _)| ["Arm", "Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|p| n.contains(p))).collect();
    let arm_share = |i: u32| (0..4).filter(|&j| on_arm[d.joints[i as usize][j] as usize]).map(|j| d.weights[i as usize][j]).sum::<f32>();
    let arm_t: Vec<bool> = skin_t.iter().map(|t| t.iter().any(|&i| arm_share(i) > 0.5)).collect();
    let arm_t = &arm_t;
    let pit = arms[0].0.y - 0.10 * u;
    let trunk_of = |low: f32, high: f32, hang_from: f32, wide: f32| {
        let spine = [vec3(0.0, 0.0, hips.z), vec3(0.0, hips.y, hips.z), vec3(0.0, waist, (hips.z + chest.z) * 0.5), vec3(0.0, chest.y, chest.z), neck, neck + up_neck * 0.2 * u];
        let at = |y: f32| spine.windows(2).find(|w| y <= w[1].y).map_or(spine[5], |w| w[0].lerp(w[1], (y - w[0].y) / (w[1].y - w[0].y)));
        let line: Vec<Vec3> = [at(low)].into_iter().chain(spine.into_iter().filter(|p| p.y > low + 0.002 && p.y < high - 0.002)).chain([at(high)]).collect();
        let rings = wear::rings(&line, Vec3::Z, 0.012 * u);
        let from = rings.iter().position(|r| r.at.y >= hang_from).unwrap_or(0);
        let to = rings.iter().rposition(|r| r.at.y < arms[0].0.y - 0.05 * u).map_or(rings.len(), |i| i + 1).max(from + 1);
        wear::tube(&rings, &|q| if q.y < pit && arm_t[near.tri(q)] { 0.004 * u } else { near.at(q).max(q.x.abs() - wide) }, &|_| 0.34 * u, from..to, cell)
    };
    // One that is tucked in at the waist, one that falls from the chest past the hips.
    let tucked = trunk_of(waist - 0.05 * u, nape.y + 0.03 * u, waist - 0.05 * u, edge);
    let falling = trunk_of(crotch - 0.03 * u, nape.y + 0.03 * u, crotch - 0.03 * u, edge + 0.004 * u);
    let seat = trunk_of(crotch - 0.01 * u, waist + 0.05 * u, crotch - 0.01 * u, xh);
    let limb = |line: [Vec3; 3], front: Vec3, own: &dyn Fn(Vec3) -> f32, most: f32| {
        let rings = wear::rings(&line, front, 0.012 * u);
        let n = rings.len();
        wear::tube(&rings, &|q| near.at(q).max(own(q)), &|_| most, 0..n, cell)
    };
    let sleeves = arms.map(|(a, b, c, _, x)| {
        let way = (b - a).normalize();
        limb([a - way * 0.02 * u, b, c + (c - b).normalize() * 0.02 * u], Vec3::Z, &move |q| (a.x * x - 0.02 * u) - q.x * x, 0.085 * u)
    });
    let trousers = legs_at.map(|(a, b, c, _)| {
        let x = a.x.signum();
        limb([a, b, c + (c - b).normalize() * 0.03 * u], Vec3::Z, &move |q| (-q.x * x).max(0.03 * u - q.y), 0.14 * u)
    });
    let (tucked, falling, seat, sleeves, trousers) = (&tucked, &falling, &seat, &sleeves, &trousers);
    let side_of = |q: Vec3| (q.x < 0.0) as usize;
    let sleeve_at = move |q: Vec3| sleeves[side_of(q)].at(q);
    let legs_shape = move |q: Vec3| joined(seat.at(q), trousers[side_of(q)].at(q), 0.02 * u);
    // Without sleeves, tucked in; then with sleeves; then what is worn over it.
    let vest_shape = move |q: Vec3| tucked.at(q);
    let shirt_shape = move |q: Vec3| joined(tucked.at(q), sleeve_at(q), 0.03 * u);
    let jacket_shape = move |q: Vec3| joined(falling.at(q).min(tucked.at(q)), sleeve_at(q), 0.035 * u);
    // The few folds that sleeves have inside the elbow and trousers above the shoe.
    let fold = move |q: Vec3| {
        let ripple = |s: f32, at: f32, gap: f32, wide: f32| cos((s - at) / gap * TAU) * bump(s, at, wide);
        if q.x.abs() > edge + 0.03 * u && q.y > hips.y - 0.1 * u {
            let (_, b, _, _, _) = arms[side_of(q)];
            ripple(along(q), 1.0, 0.2, 0.17) * step_at(-0.01 * u, 0.045 * u, q.z - b.z) * 0.002 * u
        } else if q.y < knee {
            ripple(q.y + 0.35 * (q.z - hips.z), ankle + 0.045 * u, 0.045 * u, 0.045 * u) * 0.0035 * u
        } else { 0.0 }
    };

    let smooth = k.gas_mask.then(|| face.soft(16));
    // Which pieces are hair, so that the skin next to them can take a little of it.
    let mut hairy: Vec<usize> = vec![];
    let mut pieces: Vec<Piece> = vec![];
    // Rows of buttons: which piece they are on, how far from the middle, from where to where, and the color.
    let mut buttons: Vec<(usize, f32, f32, f32, f32, Vec3)> = vec![];
    let plain = || -> Field { Box::new(|_| 1.0) };
    let (step, pad) = ((0.0125 * u).max(0.0065), 0.07 * u);
    let boxed = |a: Vec3, b: Vec3| (a - pad, b + pad);

    // Shoes and boots; a sole that is flat below.
    let bare = k.skirt > 0.0;
    let boot_top = if k.boots { ankle + (knee - ankle) * 0.62 } else { ankle + 0.035 * u };
    let shod = !k.barefoot && !baby;
    if shod {
        let boots = k.boots;
        let f = move |q: Vec3| {
            let low = vec3(q.x, q.y.max(sole + 0.012 * u), q.z);
            let leg = if boots { 0.010 * u + 0.004 * u * step_at(ankle, boot_top, q.y) } else { 0.006 * u };
            let foot = step_at(ankle + 0.02 * u, ankle - 0.02 * u, q.y);
            let mut d = s1.at(low) * (1.0 - foot) + s2.at(low).min(s1.at(low)) * foot - leg - 0.004 * u * foot - 0.003 * u * step_at(0.02 * u, 0.0, q.y);
            if boots { d -= (sin(q.y / u * 160.0 + q.x * 40.0) * 0.0016 * u) * bump(q.y, ankle + 0.02 * u, 0.05 * u); }
            d.max(-q.y).max(q.y - boot_top).max(q.x.abs() - xh)
        };
        let (a, b) = (vec3(-xh, 0.0, lo.z), vec3(xh, boot_top, hi.z));
        pieces.push(Piece { f: Box::new(f), lo: a - 0.03, hi: b + 0.03, step: step * 0.85, color: shoes, paint: Box::new(move |q| if q.y < 0.016 * u { 0.45 } else { 1.0 }), hang: Hang::Skin(2) });
    }

    // Trousers, or the skirt.
    let far = xh * 1.05;
    let mut under: Option<std::rc::Rc<Drape>> = None;
    if !bare {
        let boots = k.boots;
        let end = if boots { boot_top - 0.03 * u } else { ankle - 0.012 * u };
        let loose = if baby { 0.012 } else { 0.0 };
        let f = move |q: Vec3| {
            let wide = 0.009 + loose + if boots { 0.010 * bump(q.y, boot_top + 0.03 * u, 0.06 * u) } else { 0.010 * step_at(hips.y, ankle, q.y) };
            let mut d = legs_shape(q) - wide * u - fold(q);
            // Clear of the boots that they are tucked into.
            if boots && q.y < boot_top + 0.09 * u { d = joined(d, s1.at(q) - 0.027 * u, 0.02 * u); }
            d.max(end - q.y).max(q.y - waist).max(q.x.abs() - xh)
        };
        let paint = move |q: Vec3| {
            // The crease in front and behind, and the fly.
            let (a, b, c, _) = legs_at[(q.x < 0.0) as usize];
            let mid = if q.y > b.y { b.lerp(a, ((q.y - b.y) / (a.y - b.y)).clamp(0.0, 1.0)) } else { c.lerp(b, ((q.y - c.y) / (b.y - c.y)).clamp(0.0, 1.0)) };
            1.0 + 0.16 * bump(q.x, mid.x, 0.006 * u) - 0.25 * bump(q.x, 0.0, 0.004 * u) * step_at(hips.y - 0.06 * u, hips.y - 0.02 * u, q.y)
        };
        pieces.push(Piece { f: Box::new(f), lo: boxed(vec3(-xh, end, lo.z), Vec3::ZERO).0, hi: vec3(xh, waist, hi.z) + pad, step, color: legs, paint: Box::new(paint), hang: Hang::Skin(3) });
    } else {
        let hem = hips.y + (knee - hips.y) * k.skirt;
        let drape = std::rc::Rc::new(Drape::new(&move |q| (legs_shape(q) - 0.010 * u).max(q.x.abs() - xh), waist, hem.max(0.03 * u), hips.z, far, 0.16));
        under = Some(drape.clone());
        let (s, r) = (seed as f32, far + 0.12 * u);
        pieces.push(Piece { f: Box::new(move |q| drape.at(q, 0.013 * u, s)), lo: vec3(-r, hem.max(0.03 * u), hips.z - r) - 0.03, hi: vec3(r, waist, hips.z + r) + 0.03, step: step * 1.1, color: legs, paint: plain(), hang: Hang::Skirt });
    }

    // Shirt, waistcoat, jacket or coat: each lies on the one below.
    let (tlo, thi) = boxed(vec3(lo.x, arms[0].2.y.min(hips.y) - 0.08 * u, lo.z), vec3(hi.x, head.y, hi.z));
    let has_jacket = k.jacket.is_some() || k.coat > 0.0;
    // A shirt lies flat below other clothes.
    let covered = k.vest.is_some() || k.apron.is_some();
    let bone = lin("#8a8170");
    if !baby && !covered && !has_jacket { buttons.push((pieces.len(), 0.0, nape.y - 0.06 * u, waist + 0.01 * u, 0.075 * u, bone)); }
    let cuff = match k.sleeves { Sleeves::Long => 1.97, Sleeves::Rolled => 1.12, Sleeves::Short => 0.55 };
    let shirt_end = if has_jacket { 1.99 } else { cuff };
    let shirt_low = if bare { waist - 0.02 * u } else { waist - 0.03 * u };
    let shirt_f = move |q: Vec3| {
        let s = sleeve(q, shirt_end);
        // A rolled sleeve is thicker at its end, a long one is tight there.
        let roll = if cuff == 1.12 && !has_jacket { 0.007 * bump(s, -0.02 * u, 0.02 * u) } else { 0.0 };
        let puff = if has_jacket || covered || q.x.abs() > edge { 0.0 } else { 0.012 * bump(q.y, waist + 0.035 * u, 0.04 * u) };
        let cut = if has_jacket { 0.005 } else { 0.007 + roll + puff };
        let trunk = (shirt_shape(q) - cut * u - if has_jacket { 0.0 } else { fold(q) }).max(s).max((q - nape).dot(up_neck).min(q.y - nape.y + 0.03 * u)).max(if s > -0.5 { -1.0 } else { shirt_low - q.y });
        trunk
    };
    // A collar: a band round the neck that opens in front.
    let shirt_collar = move |q: Vec3| {
        let high = (q - nape).dot(up_neck);
        let lean = 0.006 * step_at(0.02 * u, -0.01 * u, high);
        (vest_shape(q).min(s1.at(q)) - (0.0165 + lean) * u).max(high - 0.027 * u).max(-0.06 * u - high).max((q - nape - up_neck * high).length() - (0.078 + 0.022 * step_at(0.0, 0.06 * u, q.z - neck.z)) * u).max(if q.z > neck.z { 0.004 * u + (0.02 * u - high) * 0.35 - q.x.abs() } else { -1.0 })
    };
    let around_neck = (nape - vec3(0.17, 0.12, 0.15) * u, nape + vec3(0.17, 0.10, 0.17) * u);
    pieces.push(Piece {
        f: Box::new(shirt_f), lo: tlo, hi: thi, step, color: shirt,
        paint: plain(),
        hang: Hang::Skin(3),
    });
    if !(k.hat.is_some() && k.hat_style == HatStyle::Headscarf) && !baby {
        pieces.push(Piece { f: Box::new(shirt_collar), lo: around_neck.0, hi: around_neck.1, step: step * 0.55, color: shirt * 1.05, paint: plain(), hang: Hang::Skin(6) });
    }
    // An open front: how far a place lies inside the V that ends at `from`.
    let open = move |q: Vec3, from: f32, slope: f32| if q.z > neck.z - 0.02 * u { (q.y - from) * slope - q.x.abs() } else { -0.2 };
    if let Some(c) = &k.vest {
        let low = waist - 0.05 * u;
        let from = chest.y - 0.01 * u;
        let edge = edge - 0.022 * u;
        if !has_jacket { buttons.push((pieces.len(), 0.0, from - 0.02 * u, low + 0.03 * u, 0.055 * u, bone * 0.4)); }
        pieces.push(Piece {
            f: Box::new(move |q| {
                // Points in front, below.
                let hem = low - if q.z > hips.z { 0.03 * u * bump(q.x.abs(), 0.045 * u, 0.03 * u) } else { 0.0 };
                (vest_shape(q) - 0.013 * u).max(hem - q.y).max(open(q, from, 0.34)).max((q - nape).dot(up_neck) + 0.004 * u).max(q.x.abs() - edge + 0.10 * (q.y - chest.y).abs())
            }),
            lo: tlo.with_x(-edge) - 0.02, hi: thi.with_x(edge) + 0.02, step, color: lin(c),
            paint: plain(),
            hang: Hang::Skin(6),
        });
    }
    let coat = k.coat > 0.0;
    let thick = if coat { 0.024 } else { 0.019 };
    let jacket_f = move |q: Vec3| jacket_shape(q) - thick * u;
    if has_jacket {
        let low = if coat { hips.y + 0.02 * u } else { hips.y - 0.07 * u };
        let from = if k.belt.is_some() { chest.y + 0.06 * u } else if coat { chest.y + 0.0 } else { waist + 0.13 * u };
        let slope = if coat || k.belt.is_some() { 0.36 } else { 0.27 };
        let hem = hips.y + (knee - hips.y) * k.coat;
        let drape = coat.then(|| Drape::new(&move |q| jacket_f(q).max(q.x.abs() - xh), waist + 0.02 * u, hem.max(0.03 * u), hips.z, far, 0.10));
        let s = seed as f32 * 1.7;
        let belted = k.belt.is_some();
        let f = move |q: Vec3| {
            let out = open(q, from, slope);
            // Lapels lie along the opening, a collar round the neck.
            let lapel = if q.z > neck.z - 0.03 * u && q.y > from - 0.01 * u { 0.0075 * step_at(-0.066 * u, -0.050 * u, out) * step_at(nape.y + 0.02 * u, nape.y - 0.05 * u, q.y) } else { 0.0 };
            let sl = sleeve(q, 1.9);
            let nip = if belted && sl < -0.5 { 0.008 * bump(q.y, waist, 0.04 * u) } else { 0.0 };
            let on = under.as_ref().map_or(9.0, |d| d.at(q, 0.0, 0.0).max(low - 0.02 * u - q.y)) - 0.014 * u;
            let trunk = (joined(jacket_f(q), on, 0.01 * u) - (lapel * u - nip * u + fold(q))).max(sl).max(if sl > -0.5 { -1.0 } else { low - q.y }).max(out).max((q - nape).dot(up_neck) + 0.002 * u);
            let mut d = trunk;
            if let Some(dr) = &drape {
                d = joined(d, dr.at(q, 0.010 * u, s), 0.012 * u);
                // The slit in front.
                if q.z > hips.z && q.y < hips.y { d = d.max(0.004 * u * step_at(hips.y, hem, q.y) - q.x.abs()); }
            }
            d
        };
        pieces.push(Piece {
            f: Box::new(move |q| {
                let high = (q - nape).dot(up_neck);
                let lean = 0.012 * step_at(0.025 * u, -0.03 * u, high);
                (jacket_f(q) - (0.007 + lean) * u).max(high - 0.020 * u).max(-0.07 * u - high).max((q - nape - up_neck * high).length() - 0.102 * u).max(open(q, from, slope) + 0.004 * u).max(nape.y - 0.075 * u - q.y).max(q.x.abs() - 0.12 * u)
            }),
            lo: around_neck.0, hi: around_neck.1, step: step * 0.6, color: jacket * 0.92, paint: plain(), hang: Hang::Skin(6),
        });
        buttons.push((pieces.len(), -0.018 * u, from - 0.02 * u, if coat { hips.y - 0.05 * u } else { low + 0.05 * u }, 0.085 * u, jacket * 0.35));
        let r = if coat { far + 0.10 * u } else { 0.0 };
        let bottom = if coat { hem.max(0.03 * u) - 0.03 } else { tlo.y.min(low - 0.03) };
        pieces.push(Piece {
            f: Box::new(f),
            lo: vec3(tlo.x, bottom, tlo.z.min(hips.z - r)), hi: vec3(thi.x, thi.y, thi.z.max(hips.z + r)), step: step * 0.8, color: jacket,
            paint: plain(),
            hang: if coat { Hang::Skirt } else { Hang::Skin(5) },
        });
    }
    // Everything that lies on the outermost clothes.
    let outer = move |q: Vec3| if has_jacket { jacket_f(q) - 0.002 * u } else { joined(shirt_shape(q), if q.y < waist + 0.05 * u { legs_shape(q) } else { 9.0 }, 0.01 * u) - if k.vest.is_some() { 0.016 } else { 0.011 } * u };
    if let Some(c) = &k.belt {
        pieces.push(Piece {
            f: Box::new(move |q| (outer(q) - 0.002 * u).max((q.y - waist).abs() - 0.021 * u).max(q.x.abs() - xh)),
            lo: vec3(-xh, waist - 0.03 * u, lo.z) - pad * 0.3, hi: vec3(xh, waist + 0.03 * u, hi.z) + pad, step: step * 0.8, color: lin(c),
            paint: Box::new(move |q| if q.x.abs() < 0.024 * u && q.z > hips.z { 3.0 } else { 1.0 }), hang: Hang::Skin(8),
        });
    }
    if let Some(c) = &k.strap {
        let (a, b) = (vec3(arms[0].0.x * 0.62, nape.y, 0.0), vec3(-0.13 * u, waist, 0.0));
        let n = vec3(a.y - b.y, b.x - a.x, 0.0).normalize();
        pieces.push(Piece { f: Box::new(move |q| (outer(q) - 0.007 * u).max((q - a).dot(n).abs() - 0.017 * u).max(waist - 0.02 * u - q.y).max(q.x.abs() - arms[0].0.x)), lo: tlo, hi: thi, step: step * 0.8, color: lin(c), paint: plain(), hang: Hang::Skin(5) });
    }
    if let Some(c) = &k.armband {
        let (a, b, ..) = arms[0];
        let (mid, way) = (a.lerp(b, 0.6), (b - a).normalize());
        pieces.push(Piece { f: Box::new(move |q| (outer(q) - 0.002 * u).max((q - mid).dot(way).abs() - 0.04 * u).max((q - mid).length() - 0.13 * u)), lo: mid - 0.14 * u, hi: mid + 0.14 * u, step: step * 0.8, color: lin(c), paint: plain(), hang: Hang::Skin(3) });
    }
    if let Some(c) = &k.apron {
        let hem = if bare { hips.y + (knee - hips.y) * k.skirt + 0.1 * u } else { knee + 0.02 * u };
        let drape = Drape::new(&move |q| (outer(q) - 0.002 * u).max(q.x.abs() - xh), waist, hem.max(0.05 * u), hips.z, far, if bare { 0.19 } else { 0.05 });
        let (r, s) = (far + 0.12 * u, seed as f32);
        pieces.push(Piece {
            f: Box::new(move |q| {
                let bib = (outer(q) - 0.003 * u).max(q.x.abs() - 0.105 * u).max(chest.y - 0.02 * u - q.y).max(q.y - chest.y - 0.06 * u).max(neck.z - q.z);
                let bib = bib.min((outer(q) - 0.003 * u).max(q.x.abs() - 0.105 * u).max(waist - q.y).max(q.y - chest.y - 0.06 * u).max(neck.z - q.z));
                let band = (outer(q) - 0.004 * u).max((q.y - waist).abs() - 0.014 * u).max(q.x.abs() - xh);
                (drape.at(q, 0.013 * u, s) - 0.007 * u).max(hips.z + 0.03 * u - q.z).max(q.x.abs() - 0.18 * u).min(bib).min(band)
            }),
            lo: vec3(-r, hem - 0.03, hips.z - r), hi: vec3(r, chest.y + 0.1 * u, hips.z + r), step, color: lin(c),
            paint: Box::new(move |q| 1.0 - 0.3 * bump(q.y, hips.y - 0.03 * u, 0.004 * u) * bump(q.x, 0.0, 0.08 * u)), hang: Hang::Skirt,
        });
    }
    if let Some(c) = &k.scarf {
        let knot = vec3(0.028 * u, nape.y - 0.035 * u, 0.0);
        let front = (0..40).map(|i| 0.2 * u - i as f32 * 0.005 * u + neck.z).find(|&z| outer(knot.with_z(z)) < 0.01 * u).unwrap_or(neck.z + 0.08 * u);
        let end = knot.with_z(front + 0.02 * u);
        pieces.push(Piece {
            f: Box::new(move |q| {
                let high = (q - nape).dot(up_neck);
                let ring = vec3((s1.at(q).min(outer(q)) - 0.024 * u) * 0.9, high - 0.004 * u + (q.z - neck.z) * 0.25, 0.0).length() - 0.023 * u;
                let ring = ring.max((q - nape - up_neck * high).length() - 0.125 * u);
                let tail = (outer(q) - 0.016 * u).max((q.x - end.x - (end.y - q.y) * 0.1).abs() - 0.026 * u).max(end.y - 0.2 * u - q.y).max(q.y - end.y).max(neck.z - q.z);
                joined(ring + (creases.at(q.x * 1.5 + 4.0, q.y * 2.0 + q.z + 4.0) - 0.5) * 0.012 * u, tail, 0.012 * u).max(q.y - lips.y + 0.01 * u)
            }),
            lo: vec3(-0.16, -0.27, -0.16) * u + nape, hi: vec3(0.16, 0.10, 0.2) * u + nape, step: step * 0.9, color: lin(c), paint: plain(), hang: Hang::Skin(10),
        });
    }
    if let Some(c) = &k.pack {
        let mid = vec3(0.0, chest.y - 0.02 * u, 0.0);
        let back = (0..60).map(|i| -0.3 * u + i as f32 * 0.005 * u + neck.z).find(|&z| outer(mid.with_z(z)) < 0.0).unwrap_or(neck.z - 0.12 * u);
        let c0 = mid.with_z(back - 0.075 * u);
        pieces.push(Piece {
            f: Box::new(move |q| {
                let r = (q - c0) / u;
                let bag = |c: Vec3, half: Vec3, round: f32| { let e = (r - c).abs() - half + round; (e.max(Vec3::ZERO).length() + e.max_element().min(0.0) - round) * u };
                let sag = 0.012 * sin(r.x * 14.0 + 1.0) * step_at(0.1, -0.2, r.y) * u;
                let main = bag(Vec3::ZERO, vec3(0.145, 0.185, 0.082), 0.05) - sag;
                let flap = bag(vec3(0.0, 0.12, -0.012), vec3(0.15, 0.075, 0.088), 0.04);
                let roll = capsule(r, vec3(-0.15, 0.215, 0.01), vec3(0.15, 0.215, 0.01), 0.05, 0.05) * u;
                let pocket = bag(vec3(0.0, -0.08, -0.09), vec3(0.08, 0.07, 0.03), 0.02);
                let strap = (outer(q) - 0.013 * u).max((q.x.abs() - 0.085 * u - 0.12 * (q.y - chest.y).abs()).abs() - 0.017 * u).max(chest.y - 0.1 * u - q.y).max(q.y - nape.y - 0.01 * u);
                main.min(flap).min(roll).min(pocket).min(strap)
            }),
            lo: vec3(-0.24 * u, c0.y - 0.24 * u, c0.z - 0.16 * u), hi: vec3(0.24 * u, nape.y + 0.12 * u, hi.z + 0.06 * u), step, color: lin(c),
            paint: Box::new(move |q| { let r = (q - c0) / u; if r.y > 0.165 { 0.75 + 0.2 * sin(r.x * 220.0).abs().min(0.2) } else { 1.0 - 0.35 * bump(r.y, 0.045, 0.004) - if (r.x.abs() - 0.075).abs() < 0.011 && r.y < 0.16 { 0.45 } else { 0.0 } } }),
            hang: Hang::Skin(20),
        });
    }

    // Hair and what is worn on the head move with the head alone.
    let hb = d.bone("Head");
    let hat = k.hat.as_ref().map(|c| lin(c));
    let hood = hat.is_some() && k.hat_style == HatStyle::Headscarf;
    // The lower edge of a hat, in head heights above the eyes: lower behind.
    let brow = move |q: Vec3| q.y - (0.20 + 0.16 * (q.z + 0.35)).clamp(0.08, 0.30);
    let hair_step = 0.0065 * u.max(0.55);
    if style != Hair::Bald && !hood {
        let covered = hat.is_some();
        let strands = Noise::long(0.045 * hs, 0.5 * hs, seed + 8, 2);
        let waves = matches!(style, Hair::Waves | Hair::Long);
        let f = move |p: Vec3| {
            let q = q_of(p);
            // Where hair grows: down to a line that runs from the forehead over the ears to the nape.
            let recede = if style == Hair::Balding { 0.40 } else { 0.0 };
            let line = if woman { 0.225 } else { 0.25 } + recede * 0.4 + 0.02 * step_at(0.12, 0.0, q.x.abs());
            let side = if woman { step_at(-0.04, -0.15, q.z) } else { step_at(-0.08, -0.22, q.z) };
            let behind = step_at(-0.40, -0.62, q.z);
            let mut low = line * (1.0 - side) + if woman { -0.10 } else { -0.03 } * side;
            low = low * (1.0 - behind) - 0.20 * behind;
            if waves || style == Hair::Bun { low = low.min(if q.z < -0.30 { -0.12 } else { 9.0 }); }
            let mut t = match style { Hair::Short => 0.035, Hair::Side => 0.045 + 0.035 * step_at(0.15, 0.5, q.y), Hair::Balding => 0.028, Hair::Bun => 0.05, _ => 0.075 };
            if style == Hair::Balding && q.y > 0.42 - 0.2 * step_at(-0.3, -0.5, q.z) { t = -0.03; }
            if style == Hair::Side { t += 0.03 * step_at(-0.02, 0.1, q.x) * step_at(-0.1, 0.1, q.z) * step_at(0.3, 0.5, q.y); }
            // The parting.
            if !matches!(style, Hair::Short | Hair::Balding) { t -= 0.03 * bump(q.x, -0.11, 0.015) * step_at(0.25, 0.4, q.y) * step_at(-0.5, -0.3, q.z); }
            if waves { t += 0.022 * sin(q.y * 26.0 + q.z * 9.0) * step_at(0.45, 0.2, q.y); }
            let mut d = (scalp.at(p) - (t * step_at(low, low + 0.09, q.y) - 0.035 * step_at(low + 0.04, low, q.y)) * hs).max((low - 0.03 - q.y) * hs);
            if waves {
                let end = if style == Hair::Long { -0.95 } else { -0.62 };
                let curl = 0.03 * sin(q.y * 24.0 + q.x * 5.0);
                let fall = (scalp.at(p).min(s1.at(p) + 0.004) - (0.085 + curl + 0.05 * bump(q.y, end + 0.1, 0.12)) * hs).max((end - q.y) * hs).max((q.y - 0.2) * hs).max((q.z + 0.27 - 0.08 * step_at(-0.2, -0.6, q.y)) * hs)
                    // Beside the face and behind the neck, never below the chin.
                    .max((0.28 - q.x.abs()).min(q.z + 0.46) * hs).max({ let r = p - nape; ((r - up_neck * r.dot(up_neck)).length() - 0.092 * u).max(0.012 * u - r.dot(up_neck)) });
                d = joined(d, fall, 0.03 * hs);
            }
            if style == Hair::Bun { d = joined(d, ball(q, vec3(0.0, 0.02, -0.92 * long * 2.0 / hs * 0.62 - 0.36), vec3(0.17, 0.15, 0.13)) * hs, 0.03 * hs); }
            // Strands run back from the forehead and down.
            d += (strands.at(p.x + 5.0 + p.z * 0.25, p.y + p.z + 5.0) - 0.5) * 0.024 * hs * step_at(low, low + 0.16, q.y);
            if covered { d = d.max(scalp.at(p).max(-1.0) - (0.018 + 0.05 * step_at(0.02, -0.01, brow(q)) + if waves { 0.10 * step_at(0.0, -0.15, brow(q)) } else { 0.0 }) * hs); }
            d
        };
        let low = if waves { between.y - 1.0 * hs } else { between.y - 0.35 * hs };
        let shade = Noise::long(0.03 * hs, 0.6 * hs, seed + 18, 2);
        hairy.push(pieces.len());
        pieces.push(Piece {
            f: Box::new(f), lo: vec3(hlo.x, low, hlo.z - 0.06 * u), hi: vec3(hhi.x, hhi.y + 0.03 * u, hhi.z), step: hair_step, color: hair,
            paint: Box::new(move |p| 0.62 + 0.76 * shade.at(p.x + p.z * 0.3 + 5.0, p.y + p.z + 5.0)), hang: if waves { Hang::Skin(12) } else { Hang::Bone(hb) },
        });
    }
    if matches!(beard, Beard::Full | Beard::Moustache) && !k.gas_mask {
        let tufts = Noise::long(0.03 * hs, 0.14 * hs, seed + 9, 2);
        let ly = q_of(lips);
        hairy.push(pieces.len());
        pieces.push(Piece {
            f: Box::new(move |p| {
                let q = q_of(p);
                let on = face_at.at(p);
                let m = q.y - ly.y;
                // Above the lips, thick in the middle; below them down to the jaw.
                let lip = vec3(q.x / 0.23, (m - 0.054 + q.x * q.x * 1.5) / 0.030, 0.0).length() - 1.0;
                let mut d = (on - 0.034 * hs).max(lip * 0.03 * hs).max((ly.z - 0.12 - q.z) * hs);
                if beard == Beard::Full {
                    let hole = 1.0 - vec3(q.x / 0.118, (m + 0.004) / 0.031, 0.0).length();
                    let cheek = m - 0.02 - (q.x.abs() - 0.12).max(0.0) * 1.3;
                    d = d.min((on - (0.05 + 0.05 * step_at(-0.1, -0.25, m)) * hs).max(hole * 0.04 * hs).max(cheek * hs).max((-0.42 - q.z) * hs).max((-0.33 - m) * hs).max((q.x.abs() - 0.36 - (m + 0.12).min(0.0) * 0.8) * hs));
                }
                d + (tufts.at(p.x + 3.0, p.y + 3.0) - 0.5) * 0.014 * hs
            }),
            lo: vec3(hlo.x, chin - 0.12 * hs, between.z - 0.5 * hs), hi: vec3(hhi.x, between.y, hhi.z), step: hair_step, color: hair * 0.9, paint: Box::new(move |p| 0.7 + 0.6 * tufts.at(p.x + 9.0, p.y + 9.0)), hang: Hang::Bone(hb),
        });
    }
    if let Some(color) = hat {
        let kind = k.hat_style;
        let (w, l) = (wide / hs, long / hs);
        let s = (skull - between) / hs;
        let crest = (hi.y - between.y) / hs;
        let rough_wool = Noise::new(0.05 * hs, seed + 10, 2);
        // Every hat has a lining that keeps hair and skull inside.
        let lined = move |p: Vec3, y: f32, d: f32| joined(d, (scalp.at(p) / hs - 0.048).max(-y), 0.02) * hs;
        let f = move |p: Vec3| {
            let q = q_of(p);
            let r = q - s;
            match kind {
                HatStyle::Headscarf => {
                    // Closed under the chin, open round the face.
                    let on = scalp.at(p).min(s1.at(p) + 0.006 * u);
                    let hole = 1.0 - vec3(q.x / (w * 0.90), (q.y + 0.10) / 0.42, 0.0).length();
                    let full = 0.06 + 0.05 * step_at(-0.3, -0.7, q.z) * step_at(0.4, 0.0, q.y);
                    let cloth = (on - full * hs).max(if q.z > -0.34 { hole * 0.3 * hs } else { -1.0 }).max((-1.0 - q.y - (q.z + 0.3).min(0.0) * 0.4) * hs);
                    let low = (chin - between.y) / hs - 0.10;
                    let knot = ball(q, vec3(0.0, low, -0.02), vec3(0.06, 0.045, 0.045)) * hs;
                    let ends = capsule(vec3(q.x.abs(), q.y, q.z), vec3(0.03, low, 0.0), vec3(0.11, low - 0.17, 0.05), 0.02, 0.045) * hs;
                    let round = { let r = p - nape; (r - up_neck * r.dot(up_neck)).length() - (0.105 + 0.03 * step_at(0.0, -0.08 * u, r.z)) * u };
                    joined(cloth.max((low - 0.12 - q.y - if q.z < -0.2 { 0.3 } else { 0.0 }) * hs).max(if q.y < -0.5 { round } else { -1.0 }), knot.min(ends), 0.02 * hs)
                }
                HatStyle::Wool => (scalp.at(p) - (0.055 + 0.03 * step_at(0.09, 0.05, brow(q)) + 0.004 * sin(libm::atan2f(q.x, r.z) * 24.0)) * hs).max(-brow(q) * hs - 0.05 * hs),
                HatStyle::Helmet => {
                    let edge = q.y - (0.16 - 0.14 * step_at(0.0, -0.4, q.z) + 0.06 * step_at(0.1, 0.4, q.z));
                    let flare = 0.05 * step_at(0.10, 0.0, edge);
                    lined(p, edge, ball(q, s + vec3(0.0, 0.02, 0.0), vec3(w + 0.13 + flare, 0.51, l + 0.13 + flare)).max(-edge))
                }
                HatStyle::Brim => {
                    let y = brow(q) + 0.0;
                    let crown = (ball(q, s + vec3(0.0, 0.10, -0.01), vec3(w + 0.085, 0.56, l + 0.08)) + 0.07 * bump(q.x, 0.0, 0.06) * step_at(0.35, 0.55, q.y)).max(-y);
                    let e = vec3(q.x / (w + 0.31), 0.0, (r.z) / (l + 0.30)).length() - 1.0;
                    // The brim dips in front and curls up at the sides.
                    let brim = (e * 0.6).max((y - 0.012 - 0.06 * step_at(0.6, 1.0, e + 1.0) * (q.x.abs() * 2.0 - 0.5)).abs() - 0.028);
                    lined(p, y, joined(crown, brim, 0.02))
                }
                HatStyle::Cap => {
                    let y = brow(q);
                    let tilt = q.y - 0.10 * r.z;
                    let band = (scalp.at(p) / hs - 0.05).max(-y).max(y - 0.16);
                    let top = ball(vec3(q.x, tilt, q.z), vec3(0.0, crest - 0.10, s.z + 0.03), vec3(w + 0.15, 0.165, l + 0.14));
                    let peak = (vec3(q.x / (w + 0.02), 0.0, (r.z - l * 0.62) / (l * 0.38 + 0.20)).length() - 1.0) * 0.25;
                    let peak = peak.max((y - 0.034 + 0.25 * (r.z - l).max(0.0)).abs() - 0.024).max(l * 0.5 - r.z);
                    lined(p, y, joined(joined(band, top, 0.04), peak, 0.015))
                }
                HatStyle::SideCap => {
                    let y = brow(q) - 0.02 + 0.35 * q.x;
                    let c = s + vec3(0.03, 0.14, -0.02);
                    let two = ball(q, c, vec3(w * 0.80, 0.36, l + 0.07)) - 0.03 * bump(q.x - 0.03, 0.0, 0.03);
                    let band = (scalp.at(p) / hs - 0.045).max(y - 0.17);
                    lined(p, y, joined(two, band, 0.03).max(-y))
                }
                HatStyle::Beret => {
                    let y = brow(q);
                    let band = (scalp.at(p) / hs - 0.045).max(-y).max(y - 0.10);
                    let top = ball(vec3(q.x, q.y - 0.24 * q.x, q.z), vec3(0.05, crest - 0.10, s.z - 0.03), vec3(w + 0.15, 0.16, l + 0.09));
                    lined(p, y, joined(band, top + (rough_wool.at(q.x * hs + 3.0, q.z * hs + 3.0) - 0.5) * 0.012, 0.08))
                }
            }
        };
        let r = if kind == HatStyle::Brim { 0.16 * u } else { 0.05 * u };
        let low = if kind == HatStyle::Headscarf { between.y - 1.1 * hs } else { between.y - 0.1 * hs };
        let metal = kind == HatStyle::Helmet;
        pieces.push(Piece {
            f: Box::new(f), lo: vec3(hlo.x - r, low, hlo.z - r), hi: vec3(hhi.x + r, hhi.y + 0.08 * u, hhi.z + r * 0.6), step: hair_step * 1.15, color,
            paint: Box::new(move |p| {
                let y = brow(q_of(p));
                match kind { HatStyle::Brim => if (0.03..0.12).contains(&y) { 0.45 } else { 1.0 }, HatStyle::Wool => 0.8 + 0.4 * rough_wool.at(p.x + p.z + 4.0, p.y + 4.0), _ if metal => 1.0, _ => 1.0 - 0.2 * bump(y, 0.10, 0.012) }
            }),
            hang: if kind == HatStyle::Headscarf { Hang::Skin(10) } else { Hang::Bone(hb) },
        });
    }
    let mut mask: Option<usize> = None;
    if let Some(smooth) = &smooth {
        let ly = q_of(lips);
        mask = Some(pieces.len());
        // The mask goes over a headscarf and ends below any other hat.
        let (over, below, tilt) = (if hood { 0.092 } else { 0.055 }, hat.is_some() && !hood, if k.hat_style == HatStyle::SideCap { (0.35, 0.02) } else { (0.0, 0.0) });
        pieces.push(Piece {
            f: Box::new(move |p| {
                let q = q_of(p);
                // Thin where it slips under the edge of the hat.
                let edge = if below { brow(q) + tilt.0 * q.x - tilt.1 } else { -1.0 };
                let rubber = (smooth.at(p) - (over - 0.035 * step_at(-0.05, 0.0, edge)) * hs).max((q.y - if below { 0.6 } else { 0.36 }) * hs).max((edge - 0.05) * hs).max((-0.26 - q.z) * hs).max((ly.y - 0.22 - q.y) * hs);
                let snout = ball(q, vec3(0.0, ly.y + 0.01, ly.z - 0.02), vec3(0.17, 0.16, 0.14));
                let bands = (scalp.at(p) - 0.05 * hs - if hood { 0.018 } else if style == Hair::Bald { 0.0 } else if below { 0.022 } else { 0.05 } * hs).max(((q.y - 0.10 - q.z * 0.2).abs() - 0.03) * hs);
                joined(rubber, snout * hs, 0.09 * hs).min(bands)
            }),
            lo: vec3(hlo.x, chin - 0.25 * hs, hlo.z), hi: vec3(hhi.x, between.y + 0.4 * hs, hhi.z + 0.12 * u), step: hair_step, color: lin("#4a4d42"),
            paint: plain(), hang: Hang::Bone(hb),
        });
    }

    // What is gone ends in a bandage.
    let mut gone: Option<(Vec3, Vec3, bool)> = None;
    if let Some(limb) = k.without {
        let i = matches!(limb, Limb::RightArm | Limb::RightLeg) as usize;
        let arm = matches!(limb, Limb::LeftArm | Limb::RightArm);
        let (a, b, share) = if arm { (arms[i].0, arms[i].1, 0.62) } else { (legs_at[i].0, legs_at[i].1, 0.6) };
        gone = Some((a.lerp(b, share), (b - a).normalize(), arm));
    }
    // Above 0 where the limb is gone.
    let cut_off = move |q: Vec3| {
        let Some((end, way, arm)) = gone else { return -1.0 };
        if q.x * end.x < 0.0 || arm && q.x.abs() < arms[0].0.x { return -1.0 }
        let far = (q - end).dot(way);
        // A coat falls past a missing leg.
        if arm && capsule(q, end, arms[0].3 * vec3(end.x.signum(), 1.0, 1.0), 0.0, 0.0) > 0.17 * u { return -1.0 }
        if arm || q.x.abs() < xh { far } else { -1.0 }
    };
    if let Some((end, way, arm)) = gone {
        for p in &mut pieces {
            if matches!(p.hang, Hang::Bone(_) | Hang::Skirt | Hang::Skin(20..)) { continue }
            let whole = std::mem::replace(&mut p.f, Box::new(|_| 1.0));
            p.f = Box::new(move |q| whole(q).max(cut_off(q)));
        }
        let r = if arm { 0.13 } else { 0.18 } * u;
        pieces.push(Piece {
            f: Box::new(move |q| {
                let s = (q - end).dot(way);
                { let q = q - way * s.max(-0.02 * u).min(0.5) * step_at(-0.02 * u, 0.0, s); (s1.at(q) - 0.019 * u).min(outer(q) - 0.007 * u) }.max(-0.09 * u - s).max(s - 0.012 * u).max((q - end).length() - r)
            }),
            lo: end - r - 0.02, hi: end + r + 0.02, step: step * 0.8, color: lin("#c2b8a0"),
            paint: Box::new(move |q| 1.0 - 0.75 * step_at(0.055 * u, 0.02 * u, (q - end - way * 0.02 * u).length())), hang: Hang::Skin(2),
        });
    }

    // Everything as points, each with its shares of the bones.
    let count = body.head.len();
    let fingers = k.fingers;
    let hand = |i: usize| if fingers { i } else { let n = d.bones().nth(i).expect("bone"); let mut i = i; let mut p = n.1; while d.bones().nth(i).is_some_and(|b| ["Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|f| b.0.contains(f))) { i = p.expect("a hand"); p = d.bones().nth(i).expect("bone").1; } i };
    let to_bone: Vec<usize> = (0..count).map(hand).collect();
    let (mut ps, mut ns, mut cs, mut ws, mut from_skin): (Vec<Vec3>, Vec<Vec3>, Vec<Vec3>, Vec<([u8; 4], [f32; 4])>, Vec<u32>) = Default::default();
    let mut care: Vec<f32> = vec![];
    let mut tris: Vec<[u32; 3]> = vec![];
    let grime = lin("#3b3022");
    let blood = lin("#3a100b");
    let (spots, fine) = (Noise::new(0.16, seed + 5, 3), Noise::new(0.05, seed + 6, 2));
    let four = |all: &[f32]| {
        let mut top: Vec<usize> = (0..all.len()).filter(|&i| all[i] > 0.004).collect();
        top.sort_by(|&a, &b| all[b].total_cmp(&all[a]).then(a.cmp(&b)));
        top.truncate(4);
        let sum: f32 = top.iter().map(|&i| all[i]).sum();
        (std::array::from_fn(|i| top.get(i).map_or(0, |&b| b as u8)), std::array::from_fn(|i| top.get(i).map_or(0.0, |&b| all[b] / sum)))
    };
    let pieces = &pieces;
    // Light from the sky reaches a place less where cloth or skin is close in front of it.
    let shade = |p: Vec3, n: Vec3| {
        let clear = |q: Vec3| pieces.iter().filter(|g| q.cmpge(g.lo).all() && q.cmple(g.hi).all()).map(|g| (g.f)(q)).fold(s1.at(q), f32::min);
        let n = (n + Vec3::Y * 0.25).normalize_or(Vec3::Y);
        let mut dark = 0.0;
        for (far, k) in [(0.015 * u, 0.30), (0.045 * u, 0.32), (0.11 * u, 0.28)] {
            dark += k * (1.0 - (clear(p + n * far) / far).clamp(0.0, 1.0));
        }
        1.0 - dark.min(0.72)
    };
    let dirty = |p: Vec3, c: Vec3, much: f32| {
        let low = step_at(0.55 * u, 0.0, p.y);
        let spot = step_at(0.55, 0.85, spots.at(p.x + p.z * 0.6 + 7.0, p.y + 7.0));
        c.lerp(grime, much * (0.6 * low + 0.45 * spot).min(0.85))
    };
    // Never on babies and children.
    let young = matches!(k.age, Age::Baby | Age::Child);
    let bloody = |p: Vec3, c: Vec3| {
        if young { return c; }
        if rot <= 0.0 { return c }
        let front = step_at(-0.02, 0.06, p.z - neck.z) * step_at(0.52, 0.8, spots.at(p.x * 1.3 + 31.0, p.y + 31.0) + 0.20 * bump(p.y, chest.y, 0.2 * u));
        c.lerp(blood, front * 0.85 * (0.4 + 0.6 * rot))
    };

    // Skin, where nothing covers it.
    let ear = |i: usize| d.mark("ears", i);
    let hidden = |p: Vec3, deep: f32, but: usize| pieces.iter().enumerate().any(|(i, g)| i != but && p.cmpge(g.lo).all() && p.cmple(g.hi).all() && (g.f)(p) < -deep);
    // Close to a hem or a cuff things stay, because in a movement one sees a little way in.
    // With very few triangles there are none to spare for that.
    let far_off = k.triangles < 1500;
    // A rough moustache or fringe shrinks, so more of the skin stays below it.
    let rough = k.triangles < 4000;
    let well_under = |p: Vec3, deep: f32, but: usize| hidden(p, if p.y > chin && !rough { 0.007 * u } else { deep }, but) && (far_off || {
        let way = if p.y > chin { Vec3::Y * 0.012 } else if p.x.abs() > edge + 0.05 * u && p.y > hips.y { Vec3::X * p.x.signum() * -0.035 } else { Vec3::Y * 0.045 };
        hidden(p - way * u, deep, but)
    });
    let masked = |p: Vec3| { let q = q_of(p); k.gas_mask && q.z > -0.24 && q.y < 0.34 && p.y > lips.y - 0.18 * hs };
    // What is below a shirt and trousers or a skirt is never seen.
    let lowest = if bare { hips.y - 0.05 * u } else { ankle + 0.03 * u };
    let dressed = |i: usize| { let p = body.p[i]; p.y > lowest && p.y < nape.y - 0.05 * u && (arm_share(i as u32) < 0.5 || p.y > waist && along(p) < cuff - 0.2) };
    let cover: Vec<bool> = part.clone().map(|i| cut_off(body.p[i]) > -0.005 * u || masked(body.p[i]) || dressed(i) || shod && body.p[i].y < ankle || well_under(body.p[i], if rough && body.p[i].y > chin { 0.012 } else { -0.005 } * u, usize::MAX)).collect();
    let stockings = k.stockings.as_deref().map(lin).or((bare && grown).then(|| lin("#8f7860")));
    let wash = lin("#75766c");
    let mut place = vec![u32::MAX; body.p.len()];
    let mouth_in = k.faces || rot > 0.0;
    let mut add_skin = |t: &[u32; 3], tris: &mut Vec<[u32; 3]>| {
        tris.push(t.map(|i| {
            let i = i as usize;
            if place[i] == u32::MAX {
                place[i] = ps.len() as u32;
                let (mut p, n) = (body.p[i], body.n[i]);
                let q = q_of(p);
                // Skin gives way to what lies on it, so that it never comes through in a movement.
                if i < part.end && !(p.y > chin && q.z > -0.2) {
                    let over = pieces.iter().filter(|g| p.cmpge(g.lo).all() && p.cmple(g.hi).all()).map(|g| (g.f)(p)).fold(1.0, f32::min);
                    p -= n * 0.010 * u * step_at(0.004 * u, -0.004 * u, over);
                    // Long hair lies over the ears.
                    if matches!(style, Hair::Waves | Hair::Long) { p.x -= (p.x - between.x) * 0.16 * ear(i); }
                }
                let mut c = skin * (0.93 + 0.14 * fine.at(p.x + p.z + 7.0, p.y + 7.0));
                let mut mind = 1.0;
                if i >= part.end {
                    c = if d.part(3).contains(&i) { lin("#8a3f3a") } else { lin(if rot > 0.0 { "#8f8258" } else { "#d8cfb8" }) } * 0.7;
                } else {
                    let on_face = p.y > chin - 0.02 * hs && q.z > -0.35;
                    if on_face {
                        mind = 8.0 + 10.0 * bump(q.y, 0.10, 0.05) * step_at(0.33, 0.25, q.x.abs());
                        // Warm where the blood is near: cheeks, nose, ears.
                        let ex = (eye[0].x - between.x) / hs;
                        let warm = 0.5 * bump(q.x.abs(), ex * 1.25, 0.10) * bump(q.y, -0.20, 0.09) + 0.55 * bump(q.x, 0.0, 0.07) * bump(q.y, -0.20, 0.08) + 0.5 * ear(i);
                        c = c.lerp(c * vec3(1.10, 0.72, 0.66), warm * (1.0 - rot));
                        let lip = d.mark("lips", i);
                        c = c.lerp(if woman && grown && rot == 0.0 { lin("#a3473f") } else { skin * vec3(0.80, 0.50, 0.46) }, lip * 0.75);
                        // A shade in the corners of the eyes.
                        let socket = bump(q.x.abs(), ex, 0.10) * bump(q.y, 0.0, 0.06);
                        c *= 1.0 - (0.22 + 0.60 * rot) * socket;
                        c = c.lerp(lin("#2a1c16"), 0.55 * bump(vec3(q.x.abs() - ex, (q.y - 0.027) * 1.6, 0.0).length(), 0.0, 0.03) * f32::from(woman && grown));
                        if beard != Beard::None && grown {
                            let m = q.y - (lips.y - between.y) / hs;
                            let area = step_at(0.13, 0.06, m - (q.x.abs() - 0.1).max(0.0) * 1.2) * step_at(-0.45, -0.25, q.z) * (1.0 - lip);
                            c = c.lerp(c * 0.45 + hair * 0.25, area * if beard == Beard::Stubble { 0.55 } else { 0.35 });
                        }
                        // Fine hair and a soft shade where the hair begins.
                        for (i, &g) in hairy.iter().enumerate() {
                            let far = (pieces[g].f)(p) / hs;
                            let much = if q.y > 0.1 && i == 0 { 0.75 } else { 0.45 };
                            c = c.lerp(c * 0.45 + hair * 0.30, much * step_at(0.055, 0.0, far) * (1.0 - lip));
                        }
                        c *= 1.0 - 0.6 * d.mark("inside-mouth", i);
                        // The line of the mouth, corners too, keeps its shape.
                        let v = p.y - lips.y;
                        if q.x.abs() < 0.26 && q.z > 0.0 && v.abs() < 0.10 * hs { mind = 30.0; }
                    } else if p.y > neck.y {
                        mind = 1.5;
                        // Short hair shows on the scalp.
                        if baby { c = c.lerp(hair, 0.35 * step_at(0.28, 0.42, q.y - 0.3 * (q.z + 0.3).min(0.0))); }
                        if q.y > 0.1 && (hood || !matches!(style, Hair::Bald | Hair::Balding)) { c = c.lerp(hair, 0.7); }
                    } else {
                        if along(p) > 1.9 { mind = 5.0; }
                        c = c.lerp(c * vec3(1.05, 0.80, 0.74), 0.5 * d.mark("fingernails", i));
                        if p.y < hips.y && p.x.abs() < xh {
                            if let Some(s) = stockings { c = s; }
                        }
                    }
                    if rot > 0.0 {
                        let grey = (c.x + c.y + c.z) / 3.0;
                        c = c.lerp(wash * (0.35 + 1.3 * grey), 0.6 + 0.35 * rot);
                        // Dark veins under thin skin.
                        let vein = (creases.at(p.x * 2.3 + 40.0, p.y * 1.7 + p.z * 2.0 + 40.0) - 0.5).abs();
                        c *= 1.0 - 0.35 * rot * step_at(0.05, 0.0, vein);
                        let sore = step_at(0.68 - 0.12 * rot, 0.80 - 0.1 * rot, fine.at(p.x * 0.7 + 21.0, p.y * 0.7 + p.z * 0.5 + 21.0));
                        c = c.lerp(lin("#4a1c14"), sore * 0.8);
                        let mouth = vec3(q.x / 0.17, (p.y - lips.y + 0.05 * hs) / hs / 0.19, 0.0).length();
                        if on_face && !young && q.z > -0.1 { c = c.lerp(blood, step_at(1.1, 0.5, mouth + 0.6 * (fine.at(p.x + 11.0, p.y + 11.0) - 0.5)) * 0.85); }
                    }
                    c = dirty(p, c, k.dirt * 0.55) * (0.35 + 0.65 * shade(p, n));
                }
                ps.push(p);
                ns.push(n);
                cs.push(c);
                care.push(mind);
                let mut w = [0.0f32; 64];
                (0..4).for_each(|j| w[to_bone[d.joints[i][j] as usize]] += d.weights[i][j]);
                ws.push(four(&w[..count]));
                from_skin.push(i as u32);
            }
            place[i]
        }));
    };
    for t in &skin_t {
        if !t.iter().all(|&i| cover[i as usize]) { add_skin(t, &mut tris); }
    }
    for t in &inner_t {
        if d.part(1).contains(&(t[0] as usize)) || k.gas_mask || !mouth_in { continue }
        add_skin(t, &mut tris);
    }
    // Eyes of their own, with a clean iris.
    if !k.gas_mask {
        let color = lin(if rot > 0.0 { "#8f9a8c" } else { ["#4a321c", "#3f5a68", "#4f593a", "#33210f", "#56707e"][rng.below(5)] });
        let white = lin(if rot > 0.0 { "#a3906c" } else { "#c4b9a8" });
        let r = body.p[eyes.clone()].iter().take(half).map(|p| (*p - eye[0]).length()).fold(0.0f32, f32::max) * 0.985;
        for (e, x) in eye.into_iter().zip([1.0f32, -1.0]) {
            let look = vec3(x * 0.03, -0.02, 1.0).normalize();
            let side = Vec3::Y.cross(look).normalize();
            let up = look.cross(side);
            let rings = [(0.0f32, 0.0), (0.20, 0.0), (0.20, 1.0), (0.50, 0.7), (0.54, 2.0), (0.95, 2.0), (1.5, 2.0)];
            let first = ps.len() as u32;
            // Few triangles: the eyes must not take them all.
            let sides: u32 = if rough { 6 } else { 12 };
            for (a, what) in rings {
                for i in 0..sides {
                    let b = i as f32 / sides as f32 * TAU;
                    let n = look * cos(a) + (side * cos(b) + up * sin(b)) * sin(a);
                    let c = if what == 0.0 { if rot > 0.0 { white * 0.35 } else { Vec3::splat(0.006) } } else if what < 2.0 { color * what } else { white * (0.95 - 0.35 * (a - 0.5)) };
                    ps.push(e + n * r);
                    ns.push(n);
                    // The upper lid throws a shade.
                    cs.push(c * (1.0 - 0.6 * step_at(-0.05, 0.45, n.y)));
                    care.push(if what < 2.0 || a < 0.6 { 400.0 } else { 60.0 });
                    ws.push(([to_bone[hb] as u8, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
                    from_skin.push(u32::MAX);
                }
            }
            for k in 0..rings.len() as u32 - 1 {
                for i in 0..sides {
                    let v = |k: u32, i: u32| first + k * sides + i % sides;
                    if k > 0 { tris.push([v(k, i), v(k + 1, i), v(k + 1, i + 1)]); }
                    if k != 1 { tris.push([v(k, i), v(k + 1, i + 1), v(k, i + 1)]); }
                }
            }
        }
    }
    let bare_t = tris.len();

    // Eyebrows: a ribbon each, thick in the middle, that lies on the brow.
    if !k.gas_mask && !baby {
        let ex = (eye[0].x - between.x) / hs;
        let full = if woman { 0.016 } else { 0.021 } * rng.range(0.75, 1.4) * if k.age == Age::Child { 0.7 } else { 1.0 };
        let (slant, arch, high) = (rng.about(0.008) - 0.006, rng.range(0.006, 0.020), 0.090 + rng.about(0.010));
        let color = hair.lerp(skin, 0.08) * 0.6;
        const N: u32 = 9;
        for x in [1.0f32, -1.0] {
            let first = ps.len() as u32;
            // Where the ribbon runs, just in front of the face, without the small dents of the skin.
            let mut run: Vec<Vec3> = (0..(N + 1) * 3).map(|k| {
                let (t, row) = ((k / 3) as f32 / N as f32, (k % 3) as f32 - 1.0);
                let (across, thick) = (ex - 0.073 + 0.180 * t, full * (0.55 + 0.9 * t * (1.0 - t) * 2.0 - 0.5 * t * t).max(0.12));
                let y = high + slant * (t - 0.5) + arch * (1.0 - (t - 0.55) * (t - 0.55) * 2.4);
                let mut p = between + vec3(across * x, y + row * thick, 0.35) * hs;
                for _ in 0..140 { if face_at.at(p) < 0.007 * hs { break } p.z -= 0.0025 * hs; }
                p
            }).collect();
            let own = run.clone();
            for turn in 0..3 {
                let old = run.clone();
                for (k, p) in run.iter_mut().enumerate() {
                    let near = (0..old.len()).filter(|&o| (o / 3).abs_diff(k / 3) <= 1).map(|o| old[o].z);
                    p.z = if turn == 0 { near.fold(p.z, |a, b| a.max(b.min(a + 0.030 * hs))) } else { let n = near.clone().count() as f32; near.sum::<f32>() / n };
                }
            }
            for (k, mut p) in run.into_iter().enumerate() {
                // The outer end follows the temple.
                p.z += (own[k].z - p.z) * step_at(0.55, 0.9, (k / 3) as f32 / N as f32);
                let middle = k % 3 == 1;
                let n = vec3(x * (0.1 + 0.05 * (k / 3) as f32), 0.15, 1.0).normalize();
                ps.push(p + n * if middle { 0.014 * hs } else { 0.009 * hs });
                ns.push(n);
                cs.push(color * if middle { 1.0 } else { 0.85 });
                care.push(12.0);
                ws.push(([to_bone[hb] as u8, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
                from_skin.push(u32::MAX);
            }
            for i in 0..N {
                for row in 0..2 {
                    let v = |i: u32, r: u32| first + i * 3 + r;
                    let (a, b, c, e) = (v(i, row), v(i + 1, row), v(i + 1, row + 1), v(i, row + 1));
                    tris.extend(if x > 0.0 { [[a, b, c], [a, c, e]] } else { [[a, c, b], [a, e, c]] });
                }
            }
        }
    }

    // The hard parts of a gas mask: two round glasses in rims, and the filter, turned like on a lathe.
    if let Some(g) = mask {
        let f = &pieces[g].f;
        let front = |x: f32, y: f32| { let mut p = between + vec3(x, y, 0.8) * hs; for _ in 0..200 { if f(p) < 0.0 { break } p.z -= 0.004 * hs; } p };
        let around: u32 = if k.triangles < 1500 { 7 } else { 16 };
        // Rings of `(how far along, how wide, color)`; a hard edge is a ring given twice.
        let mut lathe = |at: Vec3, way: Vec3, rings: &[(f32, f32, Vec3)]| {
            let way = way.normalize();
            let side = Vec3::Y.cross(way).normalize();
            let up = way.cross(side);
            for two in rings.windows(2) {
                let ((a, ra, ca), (b, rb, cb)) = (two[0], two[1]);
                let first = ps.len() as u32;
                let lean = vec2(b - a, ra - rb).normalize_or(vec2(1.0, 0.0));
                for i in 0..around {
                    let t = i as f32 / around as f32 * TAU;
                    let out = side * cos(t) + up * sin(t);
                    for (s, r, c) in [(a, ra, ca), (b, rb, cb)] {
                        let n = (out * lean.x + way * lean.y).normalize();
                        ps.push(at + (way * s + out * r) * hs);
                        ns.push(n);
                        cs.push(c * (0.72 + 0.28 * n.y));
                        care.push(40.0);
                        ws.push(([to_bone[hb] as u8, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
                        from_skin.push(u32::MAX);
                    }
                }
                for i in 0..around {
                    let v = |i: u32, k: u32| first + (i % around) * 2 + k;
                    tris.extend([[v(i, 0), v(i + 1, 0), v(i + 1, 1)], [v(i, 0), v(i + 1, 1), v(i, 1)]]);
                }
            }
        };
        let (rim, dark, light, tin) = (lin("#6f6a55"), lin("#141a1b"), lin("#4c5a5c"), lin("#5b5f4c"));
        for e in eye {
            let q = q_of(e);
            let way = vec3(q.x * 0.9, -0.05, 1.0);
            lathe(front(q.x * 1.12, q.y - 0.01) + way.normalize() * 0.032 * hs, way, &[(-0.12, 0.134, rim), (0.022, 0.130, rim), (0.036, 0.118, rim), (0.030, 0.104, rim * 0.6), (0.012, 0.100, dark), (0.024, 0.058, dark), (0.028, 0.0, light)]);
        }
        let ly = q_of(lips);
        lathe(front(0.0, ly.y - 0.02) - Vec3::Z * 0.03 * hs, vec3(0.0, -0.42, 1.0), &[(-0.05, 0.095, rim), (0.05, 0.095, rim), (0.05, 0.150, tin), (0.075, 0.158, tin), (0.20, 0.158, tin), (0.225, 0.148, tin), (0.225, 0.110, tin * 0.7), (0.215, 0.105, dark), (0.215, 0.0, dark)]);
    }

    // Clothes.
    for (g, piece) in pieces.iter().enumerate() {
        let net::Surface { mut points, quads, edges } = net::surface(piece.lo, piece.hi, piece.step, &piece.f);
        let e = piece.step * if piece.step > hair_step { 1.0 } else { 0.6 };
        let normal = |p: Vec3| { let f = &piece.f; vec3(f(p + Vec3::X * e) - f(p - Vec3::X * e), f(p + Vec3::Y * e) - f(p - Vec3::Y * e), f(p + Vec3::Z * e) - f(p - Vec3::Z * e)).normalize_or(Vec3::Y) };
        let mut next: Vec<[u32; 6]> = vec![[u32::MAX; 6]; points.len()];
        for q in &quads {
            for i in 0..4 {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                for (a, b) in [(a, b), (b, a)] {
                    let n = &mut next[a as usize];
                    if !n.contains(&b) { if let Some(free) = n.iter_mut().find(|v| **v == u32::MAX) { *free = b } }
                }
            }
        }
        // Cloth is smooth between its edges.
        // On an edge the light falls as on the side that looks away from the body.
        let away = |p: Vec3| { let g = |a: Vec3| s1.at(p + a) - s1.at(p - a); let e = 0.01 * u; vec3(g(Vec3::X * e), g(Vec3::Y * e), g(Vec3::Z * e)) };
        let mut normals: Vec<Vec3> = points.iter().zip(&edges).map(|(&p, e)| match e {
            Some([a, b]) => { let w = away(p); let good = |n: &Vec3| n.dot(w) + 0.6 * n.y; if good(a) > good(b) { *a } else { *b } }
            None => normal(p),
        }).collect();
        for _ in 0..if piece.step > hair_step { 5 } else { 3 } {
            let (old, turned) = (points.clone(), normals.clone());
            let around = |i: usize| next[i].iter().filter(|v| **v != u32::MAX).map(|v| *v as usize);
            for i in 0..old.len() {
                let near = around(i);
                if edges[i].is_some() {
                    // A hem is smooth along itself.
                    let on = near.filter(|v| edges[*v].is_some());
                    let n = on.clone().count();
                    if n > 1 { points[i] = old[i] * 0.5 + on.map(|v| old[v]).sum::<Vec3>() * (0.5 / n as f32); }
                    continue;
                }
                if near.clone().any(|v| edges[v].is_none() && turned[v].dot(turned[i]) < 0.5) { continue }
                let n = near.clone().count().max(1) as f32;
                points[i] = old[i] * 0.5 + near.clone().map(|v| old[v]).sum::<Vec3>() * (0.5 / n);
                normals[i] = (turned[i] + near.map(|v| turned[v]).sum::<Vec3>()).normalize_or(turned[i]);
            }
        }
        let mut hung = vec![0.0f32; points.len() * count];
        match piece.hang {
            Hang::Bone(b) => (0..points.len()).for_each(|i| hung[i * count + b] = 1.0),
            Hang::Skin(_) | Hang::Skirt => {
                let times = if let Hang::Skin(t) = piece.hang { t } else { 12 };
                for (i, p) in points.iter().enumerate() {
                    let t = skin_t[near.tri(*p)];
                    let s = shares(*p, t.map(|i| body.p[i as usize]));
                    for (v, s) in t.into_iter().zip(s) {
                        (0..4).for_each(|j| hung[i * count + to_bone[d.joints[v as usize][j] as usize]] += s * d.weights[v as usize][j]);
                    }
                }
                for _ in 0..times {
                    let old = hung.clone();
                    for (i, n) in next.iter().enumerate() {
                        let near: Vec<usize> = n.iter().filter(|v| **v != u32::MAX).map(|v| *v as usize).collect();
                        if near.is_empty() { continue }
                        let k = 0.6 / near.len() as f32;
                        for b in 0..count {
                            hung[i * count + b] = old[i * count + b] * 0.4 + near.iter().map(|v| old[v * count + b]).sum::<f32>() * k;
                        }
                    }
                }
                if matches!(piece.hang, Hang::Skirt) {
                    let b = |n: &str| to_bone[d.bone(n)];
                    let (hip, upper, lower) = (b("Hips"), [b("LeftUpperLeg"), b("RightUpperLeg")], [b("LeftLowerLeg"), b("RightLowerLeg")]);
                    for (i, p) in points.iter().enumerate() {
                        let much = step_at(hips.y + 0.03 * u, hips.y - 0.10 * u, p.y);
                        if much == 0.0 { continue }
                        let left = step_at(-0.09 * u, 0.09 * u, p.x);
                        // In front the cloth lies on the thighs, behind it hangs from the seat.
                        let front = step_at(-0.05 * u, 0.06 * u, p.z - hips.z);
                        let thigh = 0.2 + (0.4 + 0.2 * front) * step_at(hips.y, hips.y * 0.5 + knee * 0.5, p.y);
                        let shin = 0.45 * step_at(knee + 0.02 * u, ankle, p.y);
                        let own = &mut hung[i * count..(i + 1) * count];
                        own.iter_mut().for_each(|w| *w *= 1.0 - much);
                        own[hip] += much * (1.0 - thigh);
                        for (side, s) in [left, 1.0 - left].into_iter().enumerate() {
                            own[upper[side]] += much * thigh * s * (1.0 - shin);
                            own[lower[side]] += much * thigh * s * shin;
                        }
                    }
                }
            }
        }
        // Hair has no edge that light could show.
        if piece.step <= hair_step {
            for (n, p) in normals.iter_mut().zip(&points) {
                let w = away(*p).normalize_or(*n);
                if n.dot(w) < 0.35 { *n = w; }
            }
        }
        let cloth = !matches!(piece.hang, Hang::Bone(_));
        let first = ps.len() as u32;
        let under: Vec<bool> = points.iter().map(|&p| well_under(p, 0.003 * u, g)).collect();
        for (i, &p) in points.iter().enumerate() {
            let n = normals[i];
            let mut c = piece.color * (piece.paint)(p) * (0.94 + 0.12 * fine.at(p.x + p.z + 7.0, p.y + 7.0));
            if cloth { c = bloody(p, dirty(p, c, k.dirt)); }
            ps.push(p);
            ns.push(n);
            cs.push(if under[i] { c * 0.6 } else if matches!(piece.hang, Hang::Bone(_)) || p.y > chin { c * (0.6 + 0.4 * shade(p, n)) } else { c * (0.30 + 0.70 * shade(p, n)) });
            care.push(if p.y > chin { 1.6 } else { 1.0 } * if edges[i].is_some() && !far_off { 3.0 } else { 1.0 });
            ws.push(four(&hung[i * count..(i + 1) * count]));
            from_skin.push(u32::MAX);
        }
        tris.extend(net::cut(&points, &quads).into_iter().filter(|t| !t.iter().all(|&i| under[i as usize])).map(|t| t.map(|i| i + first)));
    }
    let _ = bare_t;
    for (g, x, from, to, gap, color) in buttons {
        if k.triangles < 4000 { break }
        let f = &pieces[g].f;
        for i in 0..((from - to) / gap).floor().max(0.0) as usize + 1 {
            let at = |z: f32| vec3(x, from - i as f32 * gap, z);
            let Some(z) = (0..200).map(|k| hi.z + 0.1 * u - k as f32 * 0.002 * u).find(|&z| f(at(z)) < 0.0) else { continue };
            let (p, e) = (at(z), 0.01 * u);
            // Not where something else lies on top.
            if hidden(p + Vec3::Z * 0.004 * u, 0.0, g) || z < neck.z { continue }
            let n = vec3(f(p + Vec3::X * e) - f(p - Vec3::X * e), f(p + Vec3::Y * e) - f(p - Vec3::Y * e), f(p + Vec3::Z * e) - f(p - Vec3::Z * e)).normalize_or(Vec3::Z);
            let (side, first) = (Vec3::Y.cross(n).normalize(), ps.len() as u32);
            let (up, t) = (n.cross(side), skin_t[near.tri(p)]);
            let mut all = vec![0.0f32; count];
            for (v, s) in t.into_iter().zip(shares(p, t.map(|i| body.p[i as usize]))) {
                (0..4).for_each(|j| all[to_bone[d.joints[v as usize][j] as usize]] += s * d.weights[v as usize][j]);
            }
            for j in 0..7 {
                let a = j as f32 / 6.0 * TAU;
                let out = if j == 6 { Vec3::ZERO } else { side * cos(a) + up * sin(a) };
                ps.push(p + n * if j == 6 { 0.005 } else { 0.002 } * u + out * 0.0075 * u);
                ns.push((n + out * 0.6).normalize());
                cs.push(color * if j == 6 { 1.0 } else { 0.75 });
                care.push(9.0);
                ws.push(four(&all));
                from_skin.push(u32::MAX);
            }
            tris.extend((0..6).map(|j| [first + 6, first + j, first + (j + 1) % 6]));
        }
    }
    simplify(&ps, &cs, &care, &mut tris, k.triangles);

    // Writing it down.
    let mut mesh = Mesh::default();
    let (mut joints, mut weights, mut ids) = (vec![], vec![], vec![]);
    let kept: Vec<usize> = (0..count).filter(|&i| to_bone[i] == i).collect();
    let short = |b: u8| kept.iter().position(|&k| k == b as usize).unwrap_or(0) as u8;
    for i in tris.iter().flatten().map(|&i| i as usize) {
        let p = ps[i];
        mesh.v.push(Vertex { p, n: ns[i], uv: vec2(p.x + p.z, p.y), c: cs[i] });
        joints.push(ws[i].0.map(short));
        weights.push(ws[i].1);
        ids.push(from_skin[i]);
    }
    let mut faces = vec![];
    if k.faces {
        for name in d.face_shapes() {
            let mut all = vec![Vec3::ZERO; body.p.len()];
            // Shapes were made for a head of 23 cm.
            d.shape(&format!("face:{name}"), |i, m| if i < all.len() { all[i] = m * (hs / 0.23) });
            faces.push((name.to_string(), ids.iter().map(|&i| if i == u32::MAX { Vec3::ZERO } else { all[i as usize] }).collect()));
        }
    }
    let mut s = Scene::default();
    let look = s.look(Look { name: "person", metres: 0.8, paint: Some(paint::detail("cloth", 128, 0.8)), ..Look::default() });
    let root = s.node("person", None, Mat4::IDENTITY, None);
    let first = root + 1;
    let names: Vec<(&str, Option<usize>)> = d.bones().collect();
    for &i in &kept {
        let parent = names[i].1;
        let from = parent.map_or(Vec3::ZERO, |p| body.rest[p]);
        s.node(names[i].0, Some(parent.map_or(root, |p| first + short(p as u8) as usize)), Mat4::from_translation(body.rest[i] - from), None);
    }
    let m = s.mesh("body", vec![(mesh, look)]);
    s.node("body", Some(root), Mat4::IDENTITY, Some(m));
    let binds = kept.iter().map(|&i| Mat4::from_quat(body.turn[i]) * Mat4::from_translation(-body.head[i])).collect();
    s.skin = Some(Skin { joints: (0..kept.len()).map(|i| first + i).collect(), bones: joints, weights, binds, faces });
    Ok(s)
}

/// 0 at `a`, 1 at `b`, whichever is larger.
fn step_at(a: f32, b: f32, x: f32) -> f32 { step(a, b, x) }
