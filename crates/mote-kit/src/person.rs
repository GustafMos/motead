//! A clothed person: a free body of MakeHuman's shapes, and clothes, hair and gear cut to fit it.
//!
//! The skeleton has Godot's bone names, rests in a T-pose with the soles at y = 0, looks along +z and has the left
//! arm along +x. The points themselves stand with their arms half down, where shoulders and sleeves look best.

use crate::body::{Build, data};
use crate::glb::{Hung, Look, Scene, Skin};
use crate::hair as cut_hair;
use crate::hand::{self, Detail};
use crate::last::Last;
use crate::maths::*;
use crate::mesh::{Mesh, Vertex};
use crate::near::{Finder, Near, shares};
use crate::wrap::{Sheet, settle, slope};
use crate::net;
use crate::portrait::{self, On as Hold};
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
    /// The face by itself, 0 soft .. 1 firm: jaw, brows, lips, hairline. Where not given, as `figure` has it.
    face: Option<f32>,
    /// Wider or narrower, fuller or flatter than `figure` has them: -1 .. 1.
    shoulders: f32,
    chest: f32,
    waist: f32,
    hips: f32,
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
    eyes: Option<String>,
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
    gloves: Option<String>,
    pack: Option<String>,
    apron: Option<String>,
    belt: Option<String>,
    /// Over the left shoulder to the right hip.
    strap: Option<String>,
    armband: Option<String>,
    /// A necktie. In the outfit `town` one is worn without being named; `"none"` leaves it out.
    tie: Option<String>,
    gas_mask: bool,
    /// Round glasses; the color of the rims.
    glasses: Option<String>,
    /// An arm above the elbow or a leg above the knee that is gone, with a bandage.
    without: Option<Limb>,
    /// 0 clean .. 1 filthy.
    dirt: f32,
    dead: Dead,
    /// Adds the 52 shapes of face capture.
    faces: bool,
    /// A head to look at from close by: real lids, eyes that turn, lashes, strands of hair, pores, and the shapes of
    /// `portrait::SHAPES`.
    portrait: bool,
    /// Bones for the fingers: all, none, or `few`, where the four fingers of a hand move two by two.
    fingers: Fingers,
    /// About how many triangles.
    /// Colors times this, for a game that lights its people once more: 0.5 to 3.
    light: f32,
    triangles: usize,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum Fingers { Are(bool), Some(Few) }
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Few { Few }
/// `true`, or how rotten: 0..1.
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum Dead { Is(bool), Much(f32) }

/// How the body is built: `"woman"`, `"man"`, or a number between them, 0 to 1.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(untagged)]
pub enum Figure { Named(Sex), Between(f32) }
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Sex { Man, Woman }
impl Figure {
    /// 0 woman .. 1 man.
    fn man(self) -> f32 {
        match self { Figure::Named(Sex::Man) => 1.0, Figure::Named(Sex::Woman) => 0.0, Figure::Between(x) => x.clamp(0.0, 1.0) }
    }
}
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Age { Baby, Child, Teen, Adult, Old }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Features { European, African, Asian }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Hair { Short, Side, Long, Waves, Bun, Bald, Balding, Coils, Curls, Rows }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Beard { None, Stubble, Moustache, Full }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Sleeves { Long, Rolled, Short }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum HatStyle { Cap, Brim, SideCap, Beret, Helmet, Headscarf, Wool, Fur }
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Limb { LeftArm, RightArm, LeftLeg, RightLeg }

impl Default for Person {
    fn default() -> Person {
        Person {
            kind: String::new(), seed: 1, outfit: None, figure: None, face: None, shoulders: 0.0, chest: 0.0, waist: 0.0, hips: 0.0, age: Age::Adult, family: None, height: None, weight: None, muscle: None, features: Features::European, character: 0.7,
            skin: None, hair: None, eyes: None, hair_style: None, beard: None, shirt: None, jacket: None, vest: None, legs: None, shoes: None, boots: false, barefoot: false, sleeves: Sleeves::Long,
            coat: 0.0, skirt: 0.0, stockings: None, hat: None, hat_style: HatStyle::Cap, scarf: None, gloves: None, pack: None, apron: None, belt: None, strap: None, armband: None, tie: None, gas_mask: false, glasses: None,
            without: None, dirt: 0.3, dead: Dead::Is(false), faces: false, portrait: false, fingers: Fingers::Are(true), triangles: 8000, light: 1.0,
        }
    }
}

/// What goes under a description that names an outfit.
pub fn outfit(name: &str) -> Result<&'static str, Bad> {
    Ok(match name {
        "worker" => r##"{"vest": "#4a4238", "legs": "#4b4a48", "shirt": "#a7a08e", "sleeves": "rolled", "hat": "#4d473c", "boots": true}"##,
        "farmer" => r##"{"shirt": "#b9ad92", "legs": "#5b4c38", "vest": "#5d4a35", "hat": "#8a7650", "hat_style": "brim", "boots": true, "dirt": 0.5}"##,
        "farmer-woman" => r##"{"figure": "woman", "shirt": "#a89f8c", "legs": "#5a4a4c", "skirt": 1.35, "apron": "#b3ab98", "hat": "#8c3f33", "hat_style": "headscarf"}"##,
        "town" => r##"{"jacket": "#4a4a4d", "vest": "#4a4a4d", "legs": "#4a4a4d", "shirt": "#cfc8b8", "tie": "any", "hat": "#3d3b38", "hat_style": "brim", "dirt": 0.15}"##,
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
const TIES: [&str; 6] = ["#5a2a26", "#26364a", "#3a4a3a", "#4a3a26", "#2a2a2e", "#5a4a2e"];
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

/// How far the arms have to be held away, in radians, so that they hang beside the body and its clothes and not in them.
fn spread(body: &crate::body::Body, k: &Person, u: f32) -> f32 {
    let d = data();
    let at = |name: &str| body.head[d.bone(name)];
    let (arm, hips, knee) = (at("LeftUpperArm"), at("Hips"), at("LeftLowerLeg"));
    let on_arm: Vec<bool> = d.bones().map(|(n, _)| ["Shoulder", "Arm", "Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|p| n.contains(p))).collect();
    // Half the width of the body for every centimetre down from the shoulder, without the arms.
    let row = 0.01 * u;
    let mut wide = [0.0f32; 72];
    for i in d.part(0) {
        let (p, i4) = (body.p[i], d.joints[i]);
        let down = (arm.y - p.y) / row;
        if !(0.0..72.0).contains(&down) || (0..4).filter(|&j| on_arm[i4[j] as usize]).map(|j| d.weights[i][j]).sum::<f32>() > 0.1 { continue }
        let w = &mut wide[down as usize];
        *w = w.max(p.x.abs());
    }
    let coat = k.coat > 0.0;
    let cloth = if coat { 0.030 } else if k.jacket.is_some() { 0.022 } else if k.vest.is_some() { 0.018 } else { 0.012 } * u;
    let (hem, falls) = if k.skirt.max(k.coat) > 0.0 { (hips.y + (knee.y - hips.y) * k.skirt.max(k.coat), 0.12) } else { (f32::MAX, 0.0) };
    let (mut most, mut hangs) = (0.0f32, 0.0f32);
    for (i, w) in wide.iter().enumerate().skip(18) {
        let down = i as f32 * row;
        let y = arm.y - down;
        // What falls from the hips stays as wide as they are, and wider.
        hangs = if y < hips.y + 0.1 * u && y > hem { w.max(hangs + falls * row) } else { *w };
        // Where the inner side of a hanging arm is: a little out, down to the tips of the fingers.
        let inner = arm.x + 0.10 * down - if i < 50 { 0.047 } else { 0.036 } * u - if i < 48 { cloth * 0.6 } else { 0.0 };
        // Arms may touch the cloth.
        most = most.max((hangs + cloth - 0.012 * u - inner) / down);
    }
    libm::atanf(most).clamp(0.0, 0.24)
}

/// Bones for what of a coat or skirt hangs behind: name, parent, and place from there for a person of 1.75 m. First
/// a row below the seat, in the middle and at both sides, then the hem below it. They rest with their parent, so cloth
/// moves with hips and thighs until a move turns them.
const BEHIND: [(&str, &str, Vec3); 6] = [
    ("CoatBack", "Hips", vec3(0.0, 0.068, -0.082)), ("LeftCoatBack", "LeftUpperLeg", vec3(0.132, 0.062, -0.164)), ("RightCoatBack", "RightUpperLeg", vec3(-0.132, 0.062, -0.164)),
    ("CoatHem", "CoatBack", vec3(0.0, -0.112, -0.041)), ("LeftCoatHem", "LeftCoatBack", vec3(0.091, -0.214, 0.153)), ("RightCoatHem", "RightCoatBack", vec3(-0.091, -0.214, 0.153)),
];

/// Gives part of the weights of hips and thighs, `from`, to the bones behind them, which begin at `first`: how much of
/// the hips, how much of the thighs, and how much of that goes to the hem. Four bones stay, and at rest nothing moves.
fn lay_behind((bones, weights): ([u8; 4], [f32; 4]), from: [usize; 3], first: usize, [over, back, low]: [f32; 3]) -> ([u8; 4], [f32; 4]) {
    let mut all: Vec<(usize, u8, f32)> = vec![];
    for (b, w) in bones.into_iter().zip(weights) {
        match from.iter().position(|f| *f == b as usize) {
            Some(k) => {
                let part = if k == 0 { over } else { back };
                all.extend([(k, b, w * (1.0 - part)), (k, (first + k) as u8, w * part * (1.0 - low)), (k, (first + 3 + k) as u8, w * part * low)]);
            }
            None => all.push((3 + b as usize, b, w)),
        }
    }
    all.retain(|a| a.2 > 0.0);
    while all.len() > 4 {
        // Into the next one that rests with the same bone.
        let mates = |i: usize| (0..all.len()).filter(|&j| j != i && all[j].0 == all[i].0).max_by(|&a, &b| all[a].2.total_cmp(&all[b].2));
        let Some((i, to)) = (0..all.len()).filter_map(|i| Some((i, mates(i)?))).min_by(|a, b| all[a.0].2.total_cmp(&all[b.0].2)) else { break };
        all[to].2 += all[i].2;
        all.remove(i);
    }
    let at = |i: usize| all.get(i).map_or((0, 0.0), |a| (a.1, a.2));
    (std::array::from_fn(|i| at(i).0), std::array::from_fn(|i| at(i).1))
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
    for (name, v, lo, hi) in [("coat", k.coat, 0.0, 1.7), ("skirt", k.skirt, 0.0, 1.8), ("dirt", k.dirt, 0.0, 1.0), ("character", k.character, 0.0, 1.0), ("triangles", k.triangles as f32, 300.0, 60000.0), ("light", k.light, 0.5, 3.0), ("shoulders", k.shoulders, -1.0, 1.0), ("chest", k.chest, -1.0, 1.0), ("waist", k.waist, -1.0, 1.0), ("hips", k.hips, -1.0, 1.0)] {
        within(name, v, lo, hi)?;
    }
    for (name, v, lo, hi) in [("height", k.height, 0.5, 2.3), ("weight", k.weight, -1.0, 1.0), ("muscle", k.muscle, -1.0, 1.0)] {
        if let Some(v) = v { within(name, v, lo, hi)?; }
    }
    let rot = match k.dead { Dead::Is(d) => if d { 0.6 } else { 0.0 }, Dead::Much(v) => { within("dead", v, 0.0, 1.0)?; v } };
    for (name, c) in [("skin", &k.skin), ("hair", &k.hair), ("shirt", &k.shirt), ("jacket", &k.jacket), ("vest", &k.vest), ("legs", &k.legs), ("shoes", &k.shoes), ("stockings", &k.stockings), ("hat", &k.hat), ("scarf", &k.scarf), ("gloves", &k.gloves), ("pack", &k.pack), ("apron", &k.apron), ("belt", &k.belt), ("strap", &k.strap), ("armband", &k.armband), ("glasses", &k.glasses)] {
        if let Some(c) = c { is_color(name, c)?; }
    }

    // What is not given.
    let mut rng = Rng::new(k.seed, 77);
    let kin_seed = k.family.unwrap_or(k.seed);
    let mut kin = Rng::new(kin_seed, 78);
    // Colors between two neighbours of a list.
    let blend = |given: &Option<String>, from: &[&str], r: &mut Rng| {
        let (i, t) = (r.below(from.len() - 1), r.unit());
        given.as_deref().map_or_else(|| lin(from[i]).lerp(lin(from[i + 1]), t), lin)
    };
    let mut pick = |given: &Option<String>, from: &[&str]| { let r = rng.below(from.len()); lin(given.as_deref().unwrap_or(from[r])) };
    let skin = blend(&k.skin, match k.features { Features::European => &SKINS, Features::African => &["#6b4632", "#4f3325", "#7d5540"], Features::Asian => &["#d3a57e", "#c69468", "#dcb48f"] }, &mut kin);
    let hair = blend(&k.hair, if k.age == Age::Old { &["#8e8a84", "#b5b1a9", "#6f6a64"] } else if k.features == Features::European { &HAIRS } else { &["#17130f", "#221a14"] }, &mut kin);
    // In a dark face the white of the eyes is in the shade of the lids, or the eyes seem to glow.
    let bright = ((skin.x + skin.y + skin.z) / 3.0 / 0.30).min(1.0);
    let lip_red = if k.features == Features::African || bright < 0.45 { (skin * vec3(1.0, 0.58, 0.58)).lerp(lin("#74332f"), 0.3) } else { lin("#a3473f") };
    let (shirt, jacket, legs, shoes) = (pick(&k.shirt, if k.age == Age::Baby { &["#a9b4bd", "#c4bda9", "#b7a7a2"] } else { &SHIRTS }), pick(&k.jacket, &JACKETS), pick(&k.legs, &LEGS), pick(&k.shoes, &SHOES));
    let man = k.figure.map_or_else(|| if rng.chance(0.5) { 0.0 } else { 1.0 }, Figure::man);
    // What is either one or the other follows the nearer side; shapes and measures are mixed.
    let looks = k.face.map_or(man, |f| f.clamp(0.0, 1.0));
    let woman = looks < 0.5;
    let grown = matches!(k.age, Age::Adult | Age::Old);
    let baby = k.age == Age::Baby;
    let years = match k.age { Age::Baby => 1.0, Age::Child => 8.0, Age::Teen => 15.0, Age::Adult => rng.range(24.0, 50.0), Age::Old => rng.range(66.0, 82.0) };
    // Tight curls: they are painted as small coils, not as strands.
    let tight_curls = k.features == Features::African || matches!(k.hair_style, Some(Hair::Coils | Hair::Curls | Hair::Rows));
    let style = k.hair_style.unwrap_or(match (k.age, woman) {
        (Age::Baby, _) => Hair::Bald,
        (_, true) if tight_curls => [Hair::Curls, Hair::Rows, Hair::Coils][rng.below(3)],
        (Age::Old, _) if tight_curls => [Hair::Balding, Hair::Coils, Hair::Bald][rng.below(3)],
        _ if tight_curls => [Hair::Coils, Hair::Coils, Hair::Curls][rng.below(3)],
        (_, true) => [Hair::Waves, Hair::Bun, Hair::Long][rng.below(3)],
        (Age::Old, _) => [Hair::Balding, Hair::Side, Hair::Bald][rng.below(3)],
        _ => [Hair::Side, Hair::Short, Hair::Side][rng.below(3)],
    });
    let style = if k.gas_mask && k.hat.is_some() && matches!(style, Hair::Waves | Hair::Long | Hair::Bun) { Hair::Short } else if k.gas_mask && k.hat.is_some() && matches!(style, Hair::Curls | Hair::Rows) { Hair::Coils } else { style };
    let beard = k.beard.unwrap_or(if woman || !grown { Beard::None } else { [Beard::Stubble, Beard::None, Beard::Moustache, Beard::Stubble, Beard::Full][rng.below(5)] });
    let mut make = Build {
        man, years,
        weight: k.weight.unwrap_or(rng.about(0.6) - rot * 0.6 - if k.age == Age::Child { 0.45 } else { 0.0 }).clamp(-1.0, 1.0),
        muscle: k.muscle.unwrap_or(rng.about(0.5) - rot * 0.3 - if k.age == Age::Child { 0.6 } else { 0.0 }).clamp(-1.0, 1.0),
        features: match k.features { Features::European => [1.0, 0.0, 0.0], Features::African => [0.0, 1.0, 0.0], Features::Asian => [0.0, 0.0, 1.0] },
        more: vec![],
        measures: [k.shoulders, k.chest, k.waist, k.hips],
    };
    make.face(&mut rng, &mut kin, k.character * if k.age == Age::Child { 0.45 } else if baby { 0.35 } else { 0.75 * (1.0 - looks) + 1.05 * looks }, woman);
    if looks < 1.0 && !baby {
        make.more.extend([("chin-bones-decr", 0.75), ("chin-width-decr", 0.6), ("cheek-volume-incr", 0.15), ("eye-scale-incr", 0.6), ("mouth-upperlip-volume-incr", 0.3), ("nose-scale-horiz-decr", 0.3), ("eyebrows-trans-up", 0.5), ("eyebrows-angle-down", 0.4)].map(|(n, v)| (n.to_string(), v * (1.0 - looks))));
    }
    if k.age == Age::Child {
        make.more.extend([("head-round", 0.4), ("eye-scale-incr", 0.5), ("chin-bones-decr", 0.5), ("chin-prominent-decr", 0.3), ("cheek-volume-incr", 0.4), ("nose-scale-vert-decr", 0.3), ("nose-hump-decr", 0.4), ("nose-point-up", 0.3), ("mouth-scale-horiz-decr", 0.2), ("neck-scale-horiz-decr", 0.5)].map(|(n, v)| (n.to_string(), v)));
    }
    if rot == 0.0 {
        // At ease: lids a little lower than wide open, brows up in the middle, the corners of the mouth not hanging.
        let (lid, smile, brow) = (rng.range(0.03, 0.14), rng.range(0.08, 0.30), rng.range(0.05, 0.25));
        // Narrow eyes are drawn on few points of the picture: open wide, they still have an iris.
        if k.portrait { for side in ["Left", "Right"] { make.more.push((format!("face:eyeWide{side}"), 0.30)); } }
        let narrow = k.features == Features::Asian;
        if narrow { make.more.push(("eye-scale-incr".to_string(), 0.8)); }
        for (n, v) in [("eyeBlink", if narrow { 0.0 } else { lid }), ("eyeWide", if narrow { 0.45 } else { 0.0 }), ("mouthSmile", smile), ("eyeSquint", if narrow { 0.0 } else { 0.05 })] {
            for side in ["Left", "Right"] { make.more.push((format!("face:{n}{side}"), v)); }
        }
        make.more.push(("face:browInnerUp".to_string(), brow));
    }
    if k.age == Age::Old {
        make.more.extend([("head-age-incr", 0.9), ("mouth-laugh-lines-in", 0.6), ("eye-bag-incr", 0.6)].map(|(n, v)| (n.to_string(), v)));
    }
    if rot > 0.0 {
        make.more.extend([("cheek-volume-decr", rot), ("cheek-inner-decr", rot * 0.6), ("eye-bag-incr", rot * 0.8), ("head-fat-decr", rot * 0.5)].map(|(n, v)| (n.to_string(), v)));
        if !matches!(k.age, Age::Baby | Age::Child) {
            make.more.extend([("face:jawOpen", 0.25 + 0.3 * rot), ("face:mouthStretchLeft", 0.4), ("face:mouthUpperUpRight", 0.4 * rot)].map(|(n, v)| (n.to_string(), v)));
        }
    }
    let d = data();
    let tall = k.height.or(match k.age { Age::Baby => Some(0.74), Age::Child => Some(1.27 + rng.about(0.05)), Age::Teen => Some(1.6 + rng.about(0.05)), Age::Adult => Some(1.63 * (1.0 - man) + 1.75 * man + rng.about(0.075)), Age::Old => Some(1.59 * (1.0 - man) + 1.70 * man + rng.about(0.05)) }).map(|h| h.max(0.5));
    let sole = if k.barefoot || baby { 0.0 } else { 0.02 };
    let mut body = make.grow(tall, sole);
    let u = tall.expect("always set") / 1.7;
    let away = if baby { 0.0 } else { (spread(&body, k, u) * 1000.0).round() / 1000.0 };
    if away > 0.0 { body.stand(away); }
    let body = body;
    let h = |name: &str| body.head[d.bone(name)];
    let t = |name: &str| body.tail[d.bone(name)];

    // Measures of the body: skin that clothes lie on, and a finer one of the head.
    let part = d.part(0);
    let all = net::cut(&body.p, &d.faces);
    let (skin_t, inner_t): (Vec<[u32; 3]>, Vec<[u32; 3]>) = all.iter().partition(|t| part.contains(&(t[0] as usize)));
    let (lo, hi) = body.p[part.clone()].iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let near = Near::new(&body.p, &body.n, &skin_t, lo - 0.06 * u, hi + 0.06 * u, (0.015 * u).max(0.0055));
    let (neck, head) = (h("Neck"), h("Head"));
    // The head down to below the collar. Its box cuts the shoulders open.
    // With closed lips the inside of the mouth is left out, or the skin of the face would be drawn into it.
    let shut = rot == 0.0 || matches!(k.age, Age::Baby | Age::Child);
    let head_t: Vec<[u32; 3]> = skin_t.iter().copied().filter(|t| body.p[t[0] as usize].y > neck.y - 0.17 * u && !(shut && t.iter().all(|&i| d.mark("inside-mouth", i as usize) > 0.5))).collect();
    let (hlo, hhi) = (vec3(-0.17 * u, neck.y - 0.05 * u, neck.z - 0.17 * u), vec3(0.17 * u, hi.y + 0.04 * u, neck.z + 0.21 * u));
    // A baby's head is large for its body.
    let (hlo, hhi) = body.p.iter().filter(|p| p.y > neck.y + 0.03 * u && p.x.abs() < 0.3 * u).fold((hlo, hhi), |(l, h), &p| (l.min(p - 0.03 * u).with_y(l.y), h.max(p + 0.03 * u)));
    let face = Near::part(&body.p, &body.n, &head_t, hlo - vec3(0.03, 0.09, 0.02) * u, hhi + vec3(0.03, 0.0, 0.02) * u, 0.0065 * u.max(0.6), &|q| near.at(q) > 0.0);
    let (s1, calm, scalp) = (near.soft(3), near.soft(10), face.soft(4));
    // The head without ears and nose, for what hangs from it.
    let round = face.blurred(10);
    let (s1, calm, scalp, face_at, round) = (&s1, &calm, &scalp, &face, &round);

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
    // Under a waistcoat and on other measures than the shapes give, clothes go by how wide the body itself is between
    // hips and armpits, not by where its arms begin.
    let measured = [k.shoulders, k.chest, k.waist, k.hips] != [0.0; 4] || k.vest.is_some();
    let torso = if measured { (0..part.end).filter(|&i| body.p[i].y > hips.y && body.p[i].y < pit && arm_share(i as u32) < 0.2).fold(0.0f32, |w, i| w.max(body.p[i].x.abs())) + 0.012 * u } else { 0.0 };
    let within_arms = if measured { torso - 0.02 * u } else { f32::MIN };
    let trunk_of = |low: f32, high: f32, hang_from: f32, wide: f32| {
        let spine = [vec3(0.0, 0.0, hips.z), vec3(0.0, hips.y, hips.z), vec3(0.0, waist, (hips.z + chest.z) * 0.5), vec3(0.0, chest.y, chest.z), neck, neck + up_neck * 0.2 * u];
        let at = |y: f32| spine.windows(2).find(|w| y <= w[1].y).map_or(spine[5], |w| w[0].lerp(w[1], (y - w[0].y) / (w[1].y - w[0].y)));
        let line: Vec<Vec3> = [at(low)].into_iter().chain(spine.into_iter().filter(|p| p.y > low + 0.002 && p.y < high - 0.002)).chain([at(high)]).collect();
        let rings = wear::rings(&line, Vec3::Z, 0.012 * u);
        let from = rings.iter().position(|r| r.at.y >= hang_from).unwrap_or(0);
        let to = rings.iter().rposition(|r| r.at.y < arms[0].0.y - 0.05 * u).map_or(rings.len(), |i| i + 1).max(from + 1);
        wear::tube(&rings, &|q| if q.y < pit && q.x.abs() > within_arms && arm_t[near.tri(q)] { 0.004 * u } else { near.at(q).max(q.x.abs() - wide.max(torso)) }, &|_| 0.34 * u, from..to, cell)
    };
    // One that is tucked in at the waist, one that falls from the chest past the hips.
    let tucked = trunk_of(waist - 0.05 * u, nape.y + 0.03 * u, waist - 0.05 * u, edge);
    let falling = trunk_of(crotch - 0.03 * u, nape.y + 0.03 * u, crotch - 0.03 * u, edge + 0.004 * u);
    // On other measures the legs stay joined a little further down, so that no fold opens between them in a step.
    let joined_to = crotch - if measured { 0.08 } else { 0.01 } * u;
    let seat = trunk_of(joined_to, waist + 0.05 * u, joined_to, xh);
    let limb = |line: [Vec3; 3], front: Vec3, own: &dyn Fn(Vec3) -> f32, most: f32| {
        let rings = wear::rings(&line, front, 0.012 * u);
        let n = rings.len();
        wear::tube(&rings, &|q| near.at(q).max(own(q)), &|_| most, 0..n, cell)
    };
    let sleeves = arms.map(|(a, b, c, _, x)| {
        let way = (b - a).normalize();
        // On other measures the arm may hang close by the body: what of the body lies below the armpit is not the sleeve's.
        limb([a - way * 0.02 * u, b, c + (c - b).normalize() * 0.02 * u], Vec3::Z, &move |q| ((a.x * x - 0.02 * u) - q.x * x).max(if measured && q.y < pit - 0.02 * u { torso - q.x * x } else { -1.0 }), 0.085 * u)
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
    // What falls from the waist of a coat: a belt and a strap lie on it as well.
    let falls: std::cell::OnceCell<std::rc::Rc<Drape>> = Default::default();
    let mut pieces: Vec<Piece> = vec![];
    // Narrow things: with few triangles, what lies under them must not be cut away, or holes show at their sides.
    let mut bands: Vec<usize> = vec![];
    if let Some(c) = k.tie.as_deref().filter(|c| !["none", "any"].contains(c)) { is_color("tie", c)?; }
    let tie = k.tie.as_deref().filter(|c| *c != "none").map(|c| lin(if c == "any" { TIES[seed as usize % TIES.len()] } else { c }));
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
        let welt = k.triangles >= 6000;
        let ankles = legs_at.map(|(_, _, c, _)| c);
        let lasts = ankles.map(|c| Last::new(&body.p[part.clone()].iter().copied().filter(|p| p.y < ankle && p.x * c.x > 0.0 && p.x.abs() < xh).collect::<Vec<_>>(), u));
        let f = move |q: Vec3| {
            let low = vec3(q.x, q.y.max(sole + 0.012 * u), q.z);
            let leg = if boots { 0.010 * u + 0.004 * u * step_at(ankle, boot_top, q.y) } else { 0.006 * u };
            let foot = step_at(ankle + 0.02 * u, ankle - 0.02 * u, q.y);
            // Round the heel and the ankle it follows the foot, in front it goes from toe to toe.
            let side = (q.x < 0.0) as usize;
            let toes = step_at(ankles[side].z, ankles[side].z + 0.07 * u, q.z) * foot;
            let mut d = s1.at(low) - leg * (1.0 - 0.2 * foot) + 0.012 * u * toes;
            if q.y < ankle + 0.04 * u {
                d = joined(d, lasts[side].at(q, 0.008 * u), 0.012 * u);
                // The sole stands out a little.
                if welt { d = d.min((lasts[side].beside(q) - 0.012 * u).max(q.y - 0.016 * u)); }
            }
            if boots { d -= (sin(q.y / u * 160.0 + q.x * 40.0) * 0.0016 * u) * bump(q.y, ankle + 0.02 * u, 0.05 * u); }
            d.max(-q.y).max(q.y - boot_top).max(q.x.abs() - xh)
        };
        let (a, b) = (vec3(-xh, 0.0, lo.z), vec3(xh, boot_top, hi.z));
        pieces.push(Piece { f: Box::new(f), lo: a - 0.03, hi: b + 0.03, step: step * 0.85, color: shoes, paint: Box::new(move |q| if q.y < 0.0165 * u { 0.45 } else { 1.0 }), hang: Hang::Skin(2) });
    }

    let has_jacket = k.jacket.is_some() || k.coat > 0.0;
    // Trousers, or the skirt.
    let far = xh * 1.05;
    let mut under: Option<std::rc::Rc<Drape>> = None;
    if !bare {
        let boots = k.boots;
        let end = if boots { boot_top - 0.03 * u } else { ankle - 0.012 * u };
        // Below a waistcoat they end a little lower, or a bent back pushes the waistband through it.
        let top = if k.vest.is_some() && !has_jacket { waist - 0.025 * u } else { waist };
        let loose = if baby { 0.012 } else { 0.0 };
        let f = move |q: Vec3| {
            let wide = 0.009 + loose + if boots { 0.010 * bump(q.y, boot_top + 0.03 * u, 0.06 * u) } else { 0.010 * step_at(hips.y, ankle, q.y) };
            let mut d = legs_shape(q) - wide * u - fold(q);
            // Clear of the boots that they are tucked into.
            if boots && q.y < boot_top + 0.09 * u { d = joined(d, s1.at(q) - 0.027 * u, 0.02 * u); }
            d.max(end - q.y).max(q.y - top).max(q.x.abs() - xh)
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
        let drape = std::rc::Rc::new(Drape::new(&move |q| (legs_shape(q) - 0.010 * u).max(q.x.abs() - xh), waist, hem.max(0.03 * u), hips.z, far, 0.12));
        under = Some(drape.clone());
        let (s, r) = (seed as f32, far + 0.12 * u);
        pieces.push(Piece { f: Box::new(move |q| drape.at(q, 0.013 * u, s)), lo: vec3(-r, hem.max(0.03 * u), hips.z - r) - 0.03, hi: vec3(r, waist, hips.z + r) + 0.03, step: step * 1.1, color: legs, paint: plain(), hang: Hang::Skirt });
    }

    // Shirt, waistcoat, jacket or coat: each lies on the one below.
    let (tlo, thi) = boxed(vec3(lo.x, arms[0].2.y.min(hips.y) - 0.08 * u, lo.z), vec3(hi.x, head.y, hi.z));
    // A shirt lies flat below other clothes.
    let covered = k.vest.is_some() || k.apron.is_some();
    let bone = lin("#8a8170");
    if !baby && !covered && !has_jacket { buttons.push((pieces.len(), 0.0, nape.y - 0.06 * u, waist + 0.01 * u, 0.075 * u, bone)); }
    let cuff = match k.sleeves { Sleeves::Long => 1.97, Sleeves::Rolled => 1.12, Sleeves::Short => 0.55 };
    // Where a waistcoat covers: negative inside. Under the arms it goes round the whole body; higher up it narrows to the
    // shoulders and opens in front.
    let vest_low = waist - 0.05 * u;
    let vest_from = chest.y - 0.01 * u;
    let vest_cut = move |q: Vec3| {
        let open = if q.z > neck.z - 0.02 * u { (q.y - vest_from) * 0.34 - q.x.abs() } else { -0.2 };
        // Points in front, below.
        let hem = vest_low - if q.z > hips.z { 0.03 * u * bump(q.x.abs(), 0.045 * u, 0.03 * u) } else { 0.0 };
        // The arm holes are round, and the straps stay broad enough to lie over the shoulders, also over narrow ones.
        let high = step_at(pit - 0.04 * u, pit + 0.06 * u, q.y);
        let strap = (edge - 0.012 * u).max(0.15 * u);
        let side = (edge.max(torso) + 0.012 * u) * (1.0 - high) + strap * high;
        (hem - q.y).max(open).max((q - nape).dot(up_neck) + 0.004 * u).max(q.x.abs() - side)
    };
    // Few triangles cut corners, so a waistcoat lies further from the shirt, but stays well below a jacket.
    let vest_loose = if has_jacket { 0.009 } else if k.triangles < 1500 { 0.022 } else if k.triangles < 4000 { 0.016 } else { 0.014 };
    let waistcoat = k.vest.is_some() && !has_jacket;
    let shirt_end = if has_jacket { 1.99 } else { cuff };
    let shirt_low = if bare { waist - 0.02 * u } else { waist - 0.03 * u };
    let shirt_f = move |q: Vec3| {
        let s = sleeve(q, shirt_end);
        // A rolled sleeve is thicker at its end, a long one is tight there.
        let roll = if cuff == 1.12 && !has_jacket { 0.007 * bump(s, -0.02 * u, 0.02 * u) } else { 0.0 };
        let puff = if has_jacket || covered || k.vest.is_some() || q.x.abs() > edge { 0.0 } else { 0.012 * bump(q.y, waist + 0.035 * u, 0.04 * u) };
        let cut = if has_jacket { 0.005 } else { 0.007 + roll + puff };
        // Under a waistcoat it lies closer, or few triangles would let it through.
        let flat = if k.vest.is_some() && !has_jacket { step_at(edge, edge - 0.03 * u, q.x.abs()) * step_at(nape.y - 0.05 * u, nape.y - 0.09 * u, q.y) } else { 0.0 };
        let trunk = (shirt_shape(q) - cut * u * (1.0 - 0.8 * flat) - if has_jacket { 0.0 } else { fold(q) * (1.0 - flat) }).max(s).max({ let high = (q - nape).dot(up_neck); high.min(q.y - nape.y + 0.03 * u).min(0.072 * u - (q - nape - up_neck * high).length()) }).max(if s > -0.5 { -1.0 } else { shirt_low - q.y });
        // Also where the shirt swells into the sleeve, it stays clearly below the waistcoat.
        if waistcoat { trunk.max((vest_shape(q) - (vest_loose - 0.008) * u).min(-vest_cut(q))) } else { trunk }
    };
    let coat = k.coat > 0.0;
    let thick = if coat { 0.024 } else { 0.019 };
    // Below the waist it goes round the widest of hips and seat too, or trousers come through at the hem.
    let jacket_f = move |q: Vec3| {
        let d = jacket_shape(q) - thick * u;
        if q.y < waist && q.x.abs() < xh { joined(d, legs_shape(q) - (thick + 0.002) * u, 0.02 * u) } else { d }
    };
    // An open front: how far a place lies inside the V that ends at `from`.
    let open = move |q: Vec3, from: f32, slope: f32| if q.z > neck.z - 0.02 * u { (q.y - from) * slope - q.x.abs() } else { -0.2 };
    // Where the jacket opens.
    let from = if k.belt.is_some() { chest.y + 0.06 * u } else if coat { chest.y + 0.0 } else { waist + 0.13 * u };
    let steep = if coat || k.belt.is_some() { 0.36 } else { 0.27 };
    // A collar: a band round the neck, and over it two leaves that fold down from its upper edge, meet at the throat and
    // run out into points.
    let shirt_collar = move |q: Vec3| {
        let high = (q - nape).dot(up_neck);
        let (x, front) = (q.x.abs(), step_at(0.0, 0.05 * u, q.z - neck.z));
        let top = (0.019 - 0.007 * front) * u;
        let on = vest_shape(q).min(calm.at(q));
        // Below the leaves it runs into the shirt.
        let band = (on - (0.0105 - 0.008 * step_at(-0.018 * u, -0.036 * u, high)) * u).max(high - top).max(-0.05 * u - high);
        let low = -0.014 * u - 0.040 * u * front * (x / (0.046 * u)).min(1.0) * ((0.078 * u - x) / (0.028 * u)).clamp(0.0, 1.0);
        let gap = if q.z > neck.z { 0.002 * u + (0.012 * u - high).max(0.0) * 0.42 - x } else { -1.0 };
        let leaf = (on - (0.0175 + 0.004 * step_at(0.01 * u, -0.02 * u, high)) * u).max(high - top).max(low - high).max(gap);
        let collar = band.min(leaf).max((q - nape - up_neck * high).length() - (0.080 + 0.030 * front) * u);
        // Beside the opening of a jacket it stays under it.
        if has_jacket { collar.max((jacket_f(q) + 0.004 * u).min(-open(q, from, steep))) } else { collar }
    };
    let around_neck = (nape - vec3(0.17, 0.12, 0.15) * u, nape + vec3(0.17, 0.10, 0.17) * u);
    let shirt_piece = pieces.len();
    pieces.push(Piece {
        f: Box::new(shirt_f), lo: tlo, hi: thi, step, color: shirt,
        paint: plain(),
        hang: Hang::Skin(if k.vest.is_some() { 6 } else { 3 }),
    });
    if !(k.hat.is_some() && k.hat_style == HatStyle::Headscarf) && !baby {
        pieces.push(Piece { f: Box::new(shirt_collar), lo: around_neck.0, hi: around_neck.1, step: step * if k.triangles >= 10000 { 0.36 } else { 0.5 }, color: shirt * 1.05, paint: plain(), hang: Hang::Skin(6) });
    }
    if let Some(c) = tie {
        // A knot between the points of the collar, and below it the tie, which grows wider and goes into waistcoat or jacket.
        let (knot, low) = (nape.y - 0.030 * u, if has_jacket { waist + 0.115 * u } else if k.vest.is_some() { vest_from - 0.03 * u } else { waist + 0.02 * u });
        let f = move |q: Vec3| {
            let on_knot = bump(q.y, knot, 0.015 * u);
            let wide = 0.0125 * u + 0.014 * u * ((knot - q.y) / (knot - low)).clamp(0.0, 1.0) + 0.006 * u * on_knot;
            let on = vest_shape(q).min(s1.at(q));
            (on - (if k.triangles < 4000 { 0.021 } else { 0.0145 } + 0.009 * on_knot) * u).max(q.x.abs() - wide).max(q.y - knot - 0.020 * u).max(low - q.y).max(neck.z - q.z)
        };
        bands.push(pieces.len());
        pieces.push(Piece { f: Box::new(f), lo: vec3(-0.05 * u, low - 0.02 * u, neck.z - 0.02 * u), hi: vec3(0.05 * u, nape.y + 0.02 * u, thi.z), step: step * 0.5, color: c, paint: plain(), hang: Hang::Skin(6) });
    }
    let mut vest_piece = usize::MAX;
    if let Some(c) = &k.vest {
        vest_piece = pieces.len();
        if !has_jacket { buttons.push((pieces.len(), 0.0, vest_from - 0.02 * u, vest_low + 0.03 * u, 0.055 * u, bone * 0.4)); }
        pieces.push(Piece {
            f: Box::new(move |q| (vest_shape(q) - vest_loose * u).max(vest_cut(q))),
            lo: tlo.with_x(-edge.max(torso)) - 0.03, hi: thi.with_x(edge.max(torso)) + 0.03, step, color: lin(c),
            paint: plain(),
            hang: Hang::Skin(6),
        });
    }
    if has_jacket {
        let low = if coat { hips.y + 0.02 * u } else { hips.y - 0.07 * u };
        let hem = hips.y + (knee - hips.y) * k.coat;
        let drape = coat.then(|| std::rc::Rc::new(Drape::new(&move |q| jacket_f(q).max(q.x.abs() - xh), waist + 0.02 * u, hem.max(0.03 * u), hips.z, far, 0.10)));
        let s = seed as f32 * 1.7;
        if let Some(d) = &drape { let _ = falls.set(d.clone()); }
        let (belted, vested) = (k.belt.is_some(), k.vest.is_some());
        let under = under.clone();
        let f = move |q: Vec3| {
            let out = open(q, from, steep);
            // Lapels lie along the opening, a collar round the neck.
            let lapel = if q.z > neck.z - 0.03 * u && q.y > from - 0.01 * u { 0.0100 * step_at(-0.066 * u, -0.056 * u, out - 0.018 * u * step_at(chest.y - 0.02 * u, chest.y + 0.08 * u, q.y)) * step_at(nape.y + 0.02 * u, nape.y - 0.05 * u, q.y) } else { 0.0 };
            let sl = sleeve(q, 1.9);
            // Taken in at the waist: more where a belt pulls it.
            let nip = if sl >= -0.5 { 0.0 } else if belted { 0.008 * bump(q.y, waist, 0.04 * u) } else { (if vested { 0.003 } else { 0.006 }) * bump(q.y, waist + 0.02 * u, 0.07 * u) };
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
                (jacket_f(q) - (0.007 + lean) * u).max(high - 0.020 * u).max(-0.07 * u - high).max((q - nape - up_neck * high).length() - 0.102 * u).max(open(q, from, steep) + 0.004 * u).max(nape.y - 0.075 * u - q.y).max(q.x.abs() - 0.12 * u)
            }),
            lo: around_neck.0, hi: around_neck.1, step: step * if k.triangles >= 10000 { 0.45 } else { 0.6 }, color: jacket * 0.92, paint: plain(), hang: Hang::Skin(6),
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
    let falls = &falls;
    let outer = move |q: Vec3| if has_jacket { falls.get().map_or(9.0, |d| d.at(q, 0.010 * u, seed as f32 * 1.7)).min(jacket_f(q)) - if coat { 0.008 } else { 0.003 } * u } else { joined(shirt_shape(q), if q.y < waist + 0.05 * u { legs_shape(q) } else { 9.0 }, 0.01 * u) - if k.vest.is_some() { 0.016 } else { 0.011 } * u };
    if let Some(c) = &k.belt {
        bands.push(pieces.len());
        pieces.push(Piece {
            f: Box::new(move |q| (outer(q) - 0.002 * u).max((q.y - waist).abs() - 0.021 * u).max(q.x.abs() - xh)),
            lo: vec3(-xh - 0.02 * u, waist - 0.05 * u, lo.z - pad * 2.0), hi: vec3(xh + 0.02 * u, waist + 0.05 * u, hi.z + pad * 2.0), step: step * 0.8, color: lin(c),
            paint: Box::new(move |q| if q.x.abs() < 0.024 * u && q.z > hips.z { 3.0 } else { 1.0 }), hang: Hang::Skin(8),
        });
    }
    if let Some(c) = &k.strap {
        bands.push(pieces.len());
        // Down to the hip, where front and back meet: ending at the waist it would hang in the air on a coat without a belt.
        let (a, b) = (vec3(arms[0].0.x * 0.62, nape.y, 0.0), vec3(-0.13 * u, waist, 0.0));
        let n = vec3(a.y - b.y, b.x - a.x, 0.0).normalize();
        // Deeper than the body, or the outer side of the strap is cut away where a coat is thickest.
        pieces.push(Piece { f: Box::new(move |q| (outer(q) - 0.009 * u).max((q - a).dot(n).abs() - 0.017 * u).max(waist - 0.27 * u - q.y).max(q.x.abs() - if q.y < waist { far + 0.05 * u } else { arms[0].0.x })), lo: tlo - Vec3::Z * 0.05 * u, hi: thi + Vec3::Z * 0.05 * u, step: step * 0.8, color: lin(c), paint: plain(), hang: Hang::Skin(5) });
    }
    if let Some(c) = &k.armband {
        bands.push(pieces.len());
        let (a, b, ..) = arms[0];
        let (mid, way) = (a.lerp(b, 0.6), (b - a).normalize());
        pieces.push(Piece { f: Box::new(move |q| (outer(q) - if k.triangles < 1500 { 0.009 } else if k.triangles < 4000 { 0.007 } else { 0.003 } * u).max((q - mid).dot(way).abs() - 0.04 * u).max((q - mid).length() - 0.13 * u)), lo: mid - 0.14 * u, hi: mid + 0.14 * u, step: step * 0.8, color: lin(c), paint: plain(), hang: Hang::Skin(3) });
    }
    if let Some(c) = &k.apron {
        let hem = if bare { hips.y + (knee - hips.y) * k.skirt + 0.1 * u } else { knee + 0.02 * u };
        // On a skirt it lies as the skirt falls.
        let skirt = under.clone();
        let on_skirt = move |q: Vec3| skirt.as_ref().map_or(9.0, |d| d.at(q, 0.013 * u, seed as f32));
        let on = on_skirt.clone();
        let drape = Drape::new(&move |q| (outer(q).min(on(q)) - 0.002 * u).max(q.x.abs() - xh), waist, hem.max(0.05 * u), hips.z, far + 0.12 * u, if bare { 0.0 } else { 0.05 });
        // As broad as goes round the front of this body, not beyond its sides.
        let side = drape.r.iter().map(|r| r[Drape::WAYS / 4]).collect::<Vec<_>>();
        let (top, row) = (drape.top, drape.row);
        let broad = move |y: f32| (side[(((top - y) / row).max(0.0) as usize).min(side.len() - 1)] * 0.80).min(0.18 * u);
        let (r, s) = (far + 0.12 * u, seed as f32);
        // Few triangles cut corners, so the bib lies far enough out that the shirt does not come through.
        let off = if k.triangles < 4000 { 0.011 } else { 0.007 } * u;
        pieces.push(Piece {
            f: Box::new(move |q| {
                let bib = (outer(q) - off).max(q.x.abs() - 0.105 * u).max(chest.y - 0.02 * u - q.y).max(q.y - chest.y - 0.06 * u).max(neck.z - q.z);
                let bib = bib.min((outer(q) - off).max(q.x.abs() - 0.105 * u).max(waist - q.y).max(q.y - chest.y - 0.06 * u).max(neck.z - q.z));
                let band = (outer(q) - 0.004 * u).max((q.y - waist).abs() - 0.014 * u).max(q.x.abs() - xh);
                let front = drape.at(q, if bare { 0.0 } else { 0.013 * u }, s) - off;
                front.max(hips.z + 0.03 * u - q.z).max(q.x.abs() - broad(q.y)).min(bib).min(band)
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
                let ring = ring.max((q - nape - up_neck * high).length() - 0.165 * u);
                let tail = (outer(q) - 0.016 * u).max((q.x - end.x - (end.y - q.y) * 0.1).abs() - 0.026 * u).max(end.y - 0.2 * u - q.y).max(q.y - end.y).max(neck.z - q.z);
                joined(ring + (creases.at(q.x * 1.5 + 4.0, q.y * 2.0 + q.z + 4.0) - 0.5) * 0.012 * u, tail, 0.012 * u).max(q.y - lips.y + 0.01 * u)
            }),
            lo: vec3(-0.2, -0.27, -0.2) * u + nape, hi: vec3(0.2, 0.10, 0.22) * u + nape, step: step * 0.9, color: lin(c), paint: plain(), hang: Hang::Skin(10),
        });
    }
    if let Some(c) = &k.pack {
        bands.push(pieces.len());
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
    // Hair and beard are shapes without any roughness: they get an ordered skin of their own further down, and their
    // strands are painted. `hair_low` is the line down to which hair grows, in head heights above the eyes.
    let waves = matches!(style, Hair::Waves | Hair::Long) && !hood;
    let soft_hair = waves || hood || style == Hair::Bun;
    // Under a headscarf it is parted in the middle.
    let parting = if hood { 0.0 } else { -0.11f32 };
    let ragged = Noise::new(0.09 * hs, seed + 28, 2);
    let hair_end = if style == Hair::Long { -0.95f32 } else { -0.50 };
    let has_hair = style != Hair::Bald && !(hood && (!woman || k.gas_mask || k.triangles < 1500));
    let hair_low = move |p: Vec3| {
        let q = q_of(p);
        // From the forehead over the ears to the nape.
        let recede = if style == Hair::Balding { 0.40 } else { 0.0 };
        // Men's hair has gone back a little at the temples.
        let line = if woman { 0.225 } else { 0.24 + 0.05 * bump(q.x.abs(), 0.27, 0.10) } + recede * 0.4 + 0.02 * step_at(0.12, 0.0, q.x.abs());
        // Parted hair falls to both sides over the forehead.
        let part = q.x - parting;
        let line = if soft_hair { line - step_at(0.03, 0.34, part.abs()) * if hood { 0.165 } else if part > 0.0 { 0.150 } else { 0.125 } } else { line } + (ragged.at(p.x + 5.0, p.z + 5.0) - 0.5) * if tight_curls || hood { 0.012 } else { 0.03 };
        let side = if woman { step_at(-0.04, -0.15, q.z) } else { step_at(-0.08, -0.22, q.z) };
        let behind = step_at(-0.40, -0.62, q.z);
        let mut low = line * (1.0 - side) + if woman { -0.10 } else { -0.03 } * side;
        low = low * (1.0 - behind) - 0.20 * behind;
        if waves || matches!(style, Hair::Bun | Hair::Rows) { low -= (low + 0.12).max(0.0) * step_at(-0.26, -0.34, q.z); }
        low
    };
    // Where the crown of a balding man is bare: 0..1.
    // Under a hat the hair is pushed back from the brow: 0..1.
    let hatted = hat.is_some() && !hood && style != Hair::Rows;
    let under_hat = move |q: Vec3| if hatted { step_at(-0.20, -0.10, q.z) * step_at(-0.02, 0.06, q.y) * step_at(0.32, 0.25, q.x.abs()) } else { 0.0 };
    let bare_top = move |q: Vec3| if style == Hair::Balding { step_at(-0.05, 0.05, q.y - 0.35 + 0.13 * step_at(-0.3, -0.5, q.z) + 0.09 * (ragged.at(q.x * hs * 1.6 + 9.0, q.z * hs * 1.6 + 9.0) - 0.5)) } else { 0.0 };
    // A hat that is not of cloth: it gets an ordered skin like the hair.
    let mut hat_piece: Option<usize> = None;
    let mut hair_field: Option<Field> = None;
    let locks = Noise { cell: vec2(1.0 / 22.0, 0.8), seed: seed + 29, octaves: 2, wrap: 22 };
    let knots = Noise { cell: vec2(1.0 / 15.0, 0.16), seed: seed + 30, octaves: 2, wrap: 15 };
    if has_hair {
        let covered = hat.is_some();
        let f = move |p: Vec3| {
            let q = q_of(p);
            let low = hair_low(p);
            let mut t = match style { _ if hood => 0.05, Hair::Short => 0.035, Hair::Side => 0.045 + 0.035 * step_at(0.15, 0.5, q.y), Hair::Balding => 0.028, Hair::Bun => 0.05, Hair::Coils => 0.045 + 0.025 * step_at(0.1, 0.5, q.y), Hair::Curls => if woman { 0.16 } else { 0.115 }, Hair::Rows => 0.035, _ => 0.075 };
            t += (-0.03 - t) * bare_top(q);
            if style == Hair::Side { t += 0.03 * step_at(-0.02, 0.1, q.x) * step_at(-0.1, 0.1, q.z) * step_at(0.3, 0.5, q.y); }
            // Over the ears it is cut short, or it stands out there like a cap.
            if !waves && !tight_curls && style != Hair::Bun { t *= 1.0 - 0.6 * step_at(0.24, 0.08, q.y) * step_at(0.15, 0.25, q.x.abs()); }
            // The parting.
            if !matches!(style, Hair::Short | Hair::Balding | Hair::Coils | Hair::Curls | Hair::Rows) { t -= 0.022 * bump(q.x, parting, 0.02) * step_at(0.25, 0.4, q.y) * step_at(-0.5, -0.3, q.z); }
            let rise = match style { _ if hood => 0.15, Hair::Bun => 0.20, Hair::Curls => 0.42, Hair::Coils => 0.28, _ => 0.15 };
            // Below the line it sinks into the head, and further down there is none, also not in the hollows of the neck.
            let mut d = (scalp.at(p) - (t * step_at(low, low + rise, q.y) - if tight_curls { 0.08 } else { 0.035 } * step_at(low + 0.04, low, q.y)) * hs).max((low - 0.02 - q.y) * 1.5 * hs);
            // Hair lies in locks: shallow furrows that run down it, deeper towards the ends.
            let lock = (locks.at(libm::atan2f(q.x, q.z + 0.30) / TAU + 0.5 + 0.03 * sin(q.y * 7.0), q.y * 0.5 + 3.0) - 0.5) * step_at(0.10, 0.30, vec2(q.x, q.z + 0.30).length());
            d -= match style {
                _ if hood => lock * 0.012,
                // Small knots of curls all over, more of them where the hair is long.
                Hair::Coils | Hair::Curls => (knots.at(libm::atan2f(q.x, q.z + 0.30) / TAU + 0.5, q.y + 3.0) - 0.5) * step_at(0.05, 0.25, vec2(q.x, q.z + 0.30).length()) * if style == Hair::Curls { 0.050 } else { 0.012 },
                // Plaited rows from the forehead to the knot behind.
                Hair::Rows => 0.008 * libm::cosf((libm::atan2f(q.x, q.z + 0.30) / TAU + 0.5) * 20.0 * TAU),
                Hair::Short => lock * 0.012,
                _ => lock * 0.024,
            } * hs;
            if waves {
                let end = hair_end;
                // Long hair falls straight down from where the head is widest, and lies on shoulders and back.
                let hang = round.at(vec3(p.x, p.y.max(between.y + 0.02 * hs), p.z)) - 0.012 * hs;
                // Waves have more body, and both turn in at their ends.
                let thick = 0.082 - 0.045 * step_at(-0.05, -0.55, q.y) + if style == Hair::Waves { 0.035 * bump(q.y, end + 0.05, 0.10) } else { 0.0 };
                let lying = (s1.at(p) - 0.024 * u).max((q.z + 0.22) * hs).max((q.x.abs() - 0.36) * hs);
                // It leaves the face free: its front edge runs from the temples back along the cheeks to behind the neck.
                let front = -0.05 - 0.13 * step_at(-0.05, -0.40, q.y) - 0.12 * step_at(-0.40, -0.62, q.y);
                let mut fall = (hang - (thick + lock * 0.05) * hs).min(if style == Hair::Long { lying } else { 1.0 });
                for cut in [(end - q.y) * hs, (q.y - 0.22) * hs, (q.z - front) * hs] { fall = -joined(-fall, -cut, 0.06 * hs); }
                d = joined(d, fall, 0.045 * hs);
            }
            if matches!(style, Hair::Bun | Hair::Rows) { d = joined(d, ball(q, vec3(0.0, if style == Hair::Rows { 0.12 } else { 0.08 }, (skull.z - between.z - long) / hs - if style == Hair::Rows { 0.05 } else { 0.10 }), vec3(0.18, 0.16, 0.13)) * hs, 0.03 * hs); }
            if hood { return d.max(scalp.at(p) - 0.028 * hs).max((-0.22 - q.z) * hs).max((0.02 - q.y).max(q.y - 0.36) * hs); }
            // Under a hat it lies flat, and swells again slowly below the edge.
            if covered { d = d.max(scalp.at(p).max(-1.0) - (0.018 + 0.035 * step_at(-0.01, -0.09, brow(q)) + if waves { 0.12 * step_at(-0.05, -0.40, brow(q)) } else { 0.0 }) * hs); }
            d
        };
        hair_field = Some(Box::new(f));
    }
    // How thick the beard is at a place, in head heights; below 0 there is none.
    let has_beard = matches!(beard, Beard::Full | Beard::Moustache) && !k.gas_mask;
    let lips_q = q_of(lips);
    let beard_thick = move |p: Vec3, holed: bool| {
        let (q, ly) = (q_of(p), lips_q);
        let m = q.y - ly.y;
        // A moustache: above the lips, thick in the middle, thin at its ends and where it grows out of the skin.
        let lip = (1.0 - vec3(q.x / 0.24, (m - 0.058 + q.x * q.x * 1.6) / 0.036, 0.0).length()).max(0.0);
        let mut t = 0.034 * step_at(0.0, 0.55, lip) * step_at(ly.z - 0.30, ly.z - 0.20, q.z) - 0.012;
        if beard == Beard::Full {
            // Round the mouth and down over the jaw, growing out of the cheeks along a soft line.
            let hole = vec3(q.x / 0.125, (m + 0.014) / 0.040, 0.0).length() - 1.0;
            let cheek = (0.03 + (q.x.abs() - 0.12).max(0.0) * 1.3 - m) / 0.20;
            let side = (0.37 + (m + 0.12).min(0.0) * 0.8 - q.x.abs()) / 0.06;
            let grows = if holed { step_at(0.0, 0.25, hole) } else { 1.0 } * step_at(0.0, 1.0, cheek) * step_at(0.0, 1.0, side) * step_at(-0.47, -0.18, q.z) * step_at(-0.38, -0.22, m - 0.25 * (q.z - ly.z).min(0.0));
            t = t.max((0.045 + 0.04 * step_at(-0.1, -0.25, m)) * grows - 0.012);
        }
        if has_beard { t } else { -1.0 }
    };
    let beard_field: Option<Field> = has_beard.then(|| Box::new(move |p| face_at.at(p) - beard_thick(p, true) * hs) as Field);
    if let Some(color) = hat {
        let kind = k.hat_style;
        // A headscarf of few triangles needs more room above the head.
        let few = if k.triangles < 1500 { 0.095 } else if k.triangles < 4000 { 0.070 } else { 0.06 };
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
                    let full = few + 0.05 * step_at(-0.3, -0.7, q.z) * step_at(0.4, 0.0, q.y) + 0.035 * step_at(-0.50, -0.70, q.y);
                    let cloth = (on - full * hs).max(if q.z > -0.34 { hole * 0.3 * hs } else { -1.0 }).max((-1.0 - q.y - (q.z + 0.3).min(0.0) * 0.4) * hs);
                    let low = (chin - between.y) / hs - 0.10;
                    let knot = ball(q, vec3(0.0, low, -0.02), vec3(0.06, 0.045, 0.045)) * hs;
                    let ends = capsule(vec3(q.x.abs(), q.y, q.z), vec3(0.03, low, 0.0), vec3(0.11, low - 0.17, 0.05), 0.02, 0.045) * hs;
                    let round = { let r = p - nape; (r - up_neck * r.dot(up_neck)).length() - (0.105 + 0.03 * step_at(0.0, -0.08 * u, r.z)) * u };
                    joined(cloth.max((low - 0.12 - q.y - if q.z < -0.2 { 0.3 } else { 0.0 }) * hs).max(if q.y < -0.5 { round } else { -1.0 }), knot.min(ends), 0.02 * hs)
                }
                HatStyle::Wool => (scalp.at(p) - (0.055 + 0.03 * step_at(0.09, 0.05, brow(q)) + 0.004 * sin(libm::atan2f(q.x, r.z) * 24.0)) * hs).max(-brow(q) * hs - 0.05 * hs),
                // High and round, with a thick band turned up all around it.
                HatStyle::Fur => {
                    let y = brow(q);
                    let band = step_at(0.24, 0.20, y);
                    let rough = 0.02 * (rough_wool.at(p.x * 1.7 + 9.0, p.y * 1.7 + p.z * 1.7) - 0.5);
                    // The crown stands up as wide as it is, and only then closes.
                    let up = p - Vec3::Y * 0.13 * hs * step_at(0.12, 0.40, y);
                    (scalp.at(up) - (0.085 + 0.055 * band + rough) * hs).max(-y * hs - 0.07 * hs)
                }
                HatStyle::Helmet => {
                    let edge = q.y - (0.16 - 0.14 * step_at(0.0, -0.4, q.z) + 0.06 * step_at(0.1, 0.4, q.z));
                    let flare = 0.05 * step_at(0.10, 0.0, edge);
                    lined(p, edge, ball(q, s + vec3(0.0, 0.02, 0.0), vec3(w + 0.13 + flare, 0.51, l + 0.13 + flare)).max(-edge))
                }
                HatStyle::Brim => {
                    let y = brow(q) + 0.0;
                    let crown = (ball(q, s + vec3(0.0, 0.10, -0.01), vec3(w + 0.085, 0.56, l + 0.08)) + 0.07 * bump(q.x, 0.0, 0.06) * step_at(0.35, 0.55, q.y)).max(-y);
                    // The brim is a net of its own, see below: it is too thin to be found by one that is laid over it.
                    lined(p, y, crown)
                }
                HatStyle::Cap => {
                    let y = brow(q);
                    let tilt = q.y - 0.10 * r.z;
                    let band = (scalp.at(p) / hs - 0.05).max(-y).max(y - 0.16);
                    let top = ball(vec3(q.x, tilt, q.z), vec3(0.0, crest - 0.10, s.z + 0.03), vec3(w + 0.15, 0.165, l + 0.14));
                    let peak = (vec3(q.x / (w + 0.02), 0.0, (r.z - l * 0.62) / (l * 0.38 + 0.20)).length() - 1.0) * 0.25;
                    let peak = peak.max((y - 0.034 + 0.25 * (r.z - l).max(0.0)).abs() - 0.032).max(l * 0.5 - r.z);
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
        if kind != HatStyle::Headscarf { hat_piece = Some(pieces.len()); }
        pieces.push(Piece {
            f: Box::new(f), lo: vec3(hlo.x - r, low, hlo.z - r), hi: vec3(hhi.x + r, hhi.y + 0.08 * u, hhi.z + r * 0.6), step: hair_step * 1.15, color,
            paint: Box::new(move |p| {
                let y = brow(q_of(p));
                match kind { HatStyle::Brim => if (0.03..0.12).contains(&y) { 0.45 } else { 1.0 }, HatStyle::Wool => 0.8 + 0.4 * rough_wool.at(p.x + p.z + 4.0, p.y + 4.0), HatStyle::Fur => (if y < 0.21 { 1.2 } else if y < 0.25 { 0.55 } else { 0.85 }) * (0.62 + 0.76 * rough_wool.at((p.x + p.z) * 2.2 + 4.0, p.y * 2.2 + 4.0)), _ if metal => 1.0, _ => 1.0 - 0.2 * bump(y, 0.10, 0.012) }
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
    let hand = |mut i: usize| {
        let bone = |i: usize| d.bones().nth(i).expect("bone");
        let (name, _) = bone(i);
        match fingers {
            Fingers::Are(true) => {}
            Fingers::Some(Few::Few) => {
                if let Some((f, to)) = [("Index", "Middle"), ("Little", "Ring")].iter().find(|(f, _)| name.contains(f)) { i = d.bone(&name.replace(f, to)); }
            }
            Fingers::Are(false) => while ["Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|f| bone(i).0.contains(f)) { i = bone(i).1.expect("a hand"); },
        }
        i
    };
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
    let below = |p: Vec3, deep: f32, but: usize, bands: &[usize]| pieces.iter().enumerate().any(|(i, g)| i != but && !bands.contains(&i) && p.cmpge(g.lo).all() && p.cmple(g.hi).all() && (g.f)(p) < -deep);
    let hidden = |p: Vec3, deep: f32, but: usize| below(p, deep, but, &[]);
    // Close to a hem or a cuff things stay, because in a movement one sees a little way in.
    // With very few triangles there are none to spare for that.
    let far_off = k.triangles < 1500;
    // A rough moustache or fringe shrinks, so more of the skin stays below it.
    let rough = k.triangles < 4000;
    let all_round = |p: Vec3, deep: f32, but: usize| {
        let n = slope(&pieces[but].f, p, 0.004 * u);
        [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y].iter().all(|way| below(p + (*way - n * n.dot(*way)) * 0.035 * u, deep, but, &bands))
    };
    // A place beside or above another on the same cloth, also where it turns to the side.
    let along_cloth = |p: Vec3, x: f32, y: f32, on: usize| {
        let n = slope(&pieces[on].f, p, 0.004 * u);
        let way = vec3(x, y, 0.0) * u;
        p + way - n * n.dot(way)
    };
    // How far inside its edge a waistcoat covers this place of the shirt, measured along the cloth: below the arm the edge is
    // above it, not beside it.
    let in_vest = |p: Vec3| {
        let (e, cut) = (0.004, |x: f32, y: f32| vest_cut(along_cloth(p, x, y, shirt_piece)));
        let steep = vec2(cut(e, 0.0) - cut(-e, 0.0), cut(0.0, e) - cut(0.0, -e)).length() / (2.0 * e * u);
        -vest_cut(p) / steep.max(0.25)
    };
    let well_under = |p: Vec3, deep: f32, but: usize| below(p, if p.y > chin && !rough { 0.007 * u } else { deep }, but, &bands) && (if far_off {
        // On cloth a little is left all round, or the edges above it, made simpler, would not reach it.
        p.y > chin || but == usize::MAX || all_round(p, deep, but)
    } else {
        let way = if p.y > chin { Vec3::Y * 0.012 } else if p.x.abs() > edge + 0.05 * u && p.y > hips.y { Vec3::X * p.x.signum() * -0.035 } else { Vec3::Y * 0.045 };
        below(p - way * u, deep, but, &bands)
    });
    let masked = |p: Vec3| { let q = q_of(p); k.gas_mask && q.z > -0.24 && q.y < 0.34 && p.y > lips.y - 0.18 * hs };
    // What is below a shirt and trousers or a skirt is never seen.
    let lowest = if bare { hips.y - 0.05 * u } else if k.boots && !shod { boot_top + 0.06 * u } else { ankle + 0.03 * u };
    let dressed = |i: usize| { let p = body.p[i]; p.y > lowest && (p.y < nape.y - 0.05 * u || p.y < neck.y && p.x.abs() > 0.105 * u) && (arm_share(i as u32) < 0.5 || p.y > waist && along(p) < cuff - 0.2) };
    let cover: Vec<bool> = part.clone().map(|i| cut_off(body.p[i]) > -0.005 * u || masked(body.p[i]) || dressed(i) || shod && body.p[i].y < ankle || well_under(body.p[i], if rough && body.p[i].y > chin { 0.012 } else { -0.005 } * u, usize::MAX)).collect();
    let stockings = k.stockings.as_deref().map(lin).or((bare && grown).then(|| lin("#8f7860")));
    let wash = lin("#75766c");
    let mut place = vec![u32::MAX; body.p.len()];
    // Teeth and tongue cannot be made simpler, so a crowd goes without: its mouths stay shut.
    let mouth_in = (k.faces || k.portrait || !shut) && k.triangles >= 4000;
    let gloves = k.gloves.as_ref().map(|g| lin(g));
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
                    c = if d.part(3).contains(&i) { lin("#8a3f3a") } else { lin(if rot > 0.0 { "#8f8258" } else { "#d8cfb8" }) } * if k.portrait { 0.45 } else { 0.7 };
                } else {
                    let on_face = p.y > chin - 0.02 * hs && q.z > -0.35;
                    if on_face {
                        mind = if rough { 12.0 } else { 16.0 } + 10.0 * bump(q.y, 0.10, 0.05) * step_at(0.33, 0.25, q.x.abs());
                        // Warm where the blood is near: cheeks, nose, ears.
                        let ex = (eye[0].x - between.x) / hs;
                        let warm = 0.5 * bump(q.x.abs(), ex * 1.25, 0.10) * bump(q.y, -0.20, 0.09) + 0.55 * bump(q.x, 0.0, 0.07) * bump(q.y, -0.20, 0.08) + 0.5 * ear(i);
                        c = c.lerp(c * vec3(1.10, 0.72, 0.66), warm * (1.0 - rot));
                        let lip = d.mark("lips", i);
                        c = c.lerp(if woman && grown && rot == 0.0 { lip_red } else { skin * vec3(0.80, 0.50, 0.46) }, lip * 0.75);
                        // A shade in the corners of the eyes.
                        let socket = bump(q.x.abs(), ex, 0.10) * bump(q.y, 0.0, 0.06);
                        c *= 1.0 - (if woman { 0.12 } else { 0.18 } + 0.60 * rot) * socket;
                        c = c.lerp(lin("#2a1c16"), 0.55 * bump(vec3(q.x.abs() - ex, (q.y - 0.027) * 1.6, 0.0).length(), 0.0, 0.03) * f32::from(woman && grown));
                        if beard != Beard::None && grown {
                            let m = q.y - (lips.y - between.y) / hs;
                            let area = step_at(0.13, 0.06, m - (q.x.abs() - 0.1).max(0.0) * 1.2) * step_at(-0.45, -0.25, q.z) * (1.0 - lip);
                            c = c.lerp(c * 0.45 + hair * 0.25, area * if beard == Beard::Stubble { 0.55 } else { 0.35 });
                        }
                        c *= 1.0 - 0.6 * d.mark("inside-mouth", i);
                        // The line of the mouth, corners too, keeps its shape.
                        let v = p.y - lips.y;
                        if q.x.abs() < 0.26 && q.z > 0.0 && v.abs() < 0.10 * hs { mind = if rough { 90.0 } else { 30.0 }; }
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
                        if !young { c = c.lerp(lin("#4a1c14"), sore * 0.8); }
                        let mouth = vec3(q.x / 0.17, (p.y - lips.y + 0.05 * hs) / hs / 0.19, 0.0).length();
                        if on_face && !young && q.z > -0.1 { c = c.lerp(blood, step_at(1.1, 0.5, mouth + 0.6 * (fine.at(p.x + 11.0, p.y + 11.0) - 0.5)) * 0.85); }
                    }
                    if let Some(g) = gloves { if along(p) > 1.5 && p.y < neck.y { c = g * (0.85 + 0.3 * fine.at(p.x * 2.0 + 3.0, p.y * 2.0 + p.z)); } }
                    // The neck stays close to the tone of the face, or the face looks put on.
                    let least = 0.35 + 0.35 * step_at(neck.y - 0.02 * u, neck.y + 0.02 * u, p.y) * (1.0 - ear(i)) * (1.0 - 0.6 * rot);
                    c = dirty(p, c, k.dirt * 0.55) * (least + (1.0 - least) * shade(p, n));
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
        // Head and neck get a skin of their own.
        if t.iter().any(|&i| arm_share(i) < 0.5 && body.p[i as usize].y > nape.y - 0.05 * u) { continue }
        // Arms and hands are made by themselves, below.
        if t.iter().all(|&i| arm_share(i) > 0.5) { continue }
        if !t.iter().all(|&i| cover[i as usize]) { add_skin(t, &mut tris); }
    }
    // Hands never go through what makes the rest simpler: it would make splinters of their fingers.
    let detail = if k.triangles >= 10000 { Detail::Close } else if k.triangles >= 1500 { Detail::Fingers } else { Detail::Mitten };
    let bare_from = if baby || k.sleeves == Sleeves::Long || has_jacket { 1.86 } else { (cuff - 0.22).max(0.05) };
    let (hands, hand_tris) = hand::hands(&body, &skin_t, bare_from, detail, [Some(Limb::LeftArm), Some(Limb::RightArm)].map(|side| k.without != side));
    let hands: Vec<_> = hands.into_iter().map(|v| {
        let on = |mark: &str| v.on.0.iter().zip(v.on.1).map(|(&i, s)| if (i as usize) < part.end { d.mark(mark, i as usize) * s } else { 0.0 }).sum::<f32>();
        let mut p = v.p;
        // Under a sleeve the arm gives way.
        let over = pieces.iter().filter(|g| p.cmpge(g.lo).all() && p.cmple(g.hi).all()).map(|g| (g.f)(p)).fold(1.0, f32::min);
        if along(p) < 1.97 { p -= v.n * 0.010 * u * step_at(0.004 * u, -0.004 * u, over); }
        let mut c = skin * (0.95 + 0.10 * fine.at(p.x + p.z + 7.0, p.y + 7.0));
        // Redder over the joints, paler and pinker at the nails.
        c = c.lerp(c * vec3(1.04, 0.80, 0.74), 0.55 * v.joint);
        let nail = on("fingernails");
        c = c.lerp(c * vec3(1.12, 0.94, 0.90), nail);
        if rot > 0.0 {
            let grey = (c.x + c.y + c.z) / 3.0;
            c = c.lerp(wash * (0.35 + 1.3 * grey), 0.6 + 0.35 * rot);
            let vein = (creases.at(p.x * 2.3 + 40.0, p.y * 1.7 + p.z * 2.0 + 40.0) - 0.5).abs();
            c *= 1.0 - 0.35 * rot * step_at(0.05, 0.0, vein);
            let sore = step_at(0.68 - 0.12 * rot, 0.80 - 0.1 * rot, fine.at(p.x * 0.7 + 21.0, p.y * 0.7 + p.z * 0.5 + 21.0));
            if !young { c = c.lerp(lin("#4a1c14"), sore * 0.8); }
            c = c.lerp(grime, nail * 0.6);
        }
        if let Some(g) = gloves { c = g * (0.85 + 0.3 * fine.at(p.x * 2.0 + 3.0, p.y * 2.0 + p.z)) * (1.0 - 0.12 * v.joint); }
        let least = 0.40;
        c = dirty(p, c, k.dirt * 0.45) * (least + (1.0 - least) * shade(p, v.n));
        let mut w = [0.0f32; 64];
        if v.root { w[d.bone(if p.x > 0.0 { "LeftHand" } else { "RightHand" })] = 1.0; }
        else { for (i, s) in v.on.0.into_iter().zip(v.on.1) { (0..4).for_each(|j| w[to_bone[d.joints[i as usize][j] as usize]] += s * d.weights[i as usize][j]); } }
        // A finger that goes along with its neighbour lies as if it had the same turns from the start.
        let (mut at, mut n) = (p, v.n);
        if !v.root && matches!(fingers, Fingers::Some(Few::Few)) {
            // Its joints are not beside those of its neighbour, and it can only bend where those are: by how far out a
            // place is, not by which bone of its own it had. Else the end of the little finger folds over.
            let (mut much, mut lies, mut looks) = (0.0f32, Vec3::ZERO, Vec3::ZERO);
            let mut first = None;
            for (i, s) in v.on.0.into_iter().zip(v.on.1) {
                for j in 0..4 {
                    let (own, to) = (d.joints[i as usize][j] as usize, to_bone[d.joints[i as usize][j] as usize]);
                    if own == to { continue }
                    let k = s * d.weights[i as usize][j];
                    (much, w[to]) = (much + k, w[to] - k);
                    lies += (body.turn[own] * (p - body.head[own]) + body.rest[own]) * k;
                    looks += body.turn[own] * v.n * k;
                    let name = d.bones().nth(to).expect("bone").0;
                    first = Some(d.bone(&name.replace("Intermediate", "Proximal").replace("Distal", "Proximal")));
                }
            }
            if let Some(a) = first.filter(|_| much > 1e-4) {
                let name = d.bones().nth(a).expect("bone").0;
                let line = [a, d.bone(&name.replace("Proximal", "Intermediate")), d.bone(&name.replace("Proximal", "Distal"))];
                let (lies, looks) = (lies / much, looks / much);
                let past = |j: usize| step_at(-0.005 * u, 0.005 * u, (lies - body.rest[line[j]]).dot((body.rest[line[j]] - body.rest[line[j - 1]]).normalize_or_zero()));
                let (one, two) = (past(1), past(2).min(past(1)));
                for (to, k) in line.into_iter().zip([1.0 - one, one - two, two]) {
                    let (back, k) = (body.turn[to].inverse(), k * much);
                    w[to] += k;
                    at += (body.head[to] + back * (lies - body.rest[to]) - p) * k;
                    n += (back * looks - v.n) * k;
                }
            }
        }
        (at, n.normalize_or(v.n), c, four(&w[..count]))
    }).collect();
    // The head has an ordered skin of its own, with a picture: the face is painted, not built from colored points.
    let detail = if k.portrait || k.triangles >= 18000 { (224, 160) } else if k.triangles >= 4000 { (160, 112) } else if k.triangles >= 1500 { (96, 64) } else { (64, 48) };
    let side_px: usize = if k.portrait || k.triangles >= 18000 { 1024 } else if k.triangles >= 4000 { 512 } else if k.triangles >= 1500 { 128 } else { 64 };
    let high_px = side_px * 2;
    let fe = face.cell();
    let eye_r = { let far = body.p[eyes.clone()].iter().take(half).map(|p| (*p - eye[0]).length()); far.fold(f32::MAX, f32::min) * 0.975 };
    // The skin, and the balls of the eyes in their openings.
    // Narrow pits are closed: the slit between the lips, the nostrils, the folds of the ears.
    let tight = face.soft(1);
    let on_face = |p: Vec3| face.at(p).min(tight.at(p) + 0.0015 * u).min((p - eye[0]).length() - eye_r).min((p - eye[1]).length() - eye_r);
    let on_soft = |p: Vec3| scalp.at(p);
    let axis = [skull, vec3(head.x, head.y.min(skull.y - 0.02 * hs), head.z), vec3(neck.x, neck.y.min(head.y - 0.02 * hs), neck.z), neck - up_neck * 0.5 * u];
    let at_y = move |y: f32| axis.windows(2).find(|w| y >= w[1].y).map_or(axis[3], |w| w[0].lerp(w[1], ((w[0].y - y) / (w[0].y - w[1].y)).clamp(0.0, 1.0)));
    // Round the head: most of the columns are in front.
    let turn_of = |a: f32| { let s = a * 2.0 - 1.0; PI * (0.32 * s + 0.68 * s * s * s * s * s) };
    let low_end = nape.y - 0.075 * u;
    // Down the head: how far along, the height above the horizon of the ray, and how far its start has sunk.
    let ray_to = move |keys: [(f32, f32, f32); 5], th: f32, b: f32| -> (Vec3, Vec3) {
        let i = keys.windows(2).position(|w| b <= w[1].0).unwrap_or(3);
        let (k0, k1) = (keys[i], keys[i + 1]);
        let t = ((b - k0.0) / (k1.0 - k0.0)).clamp(0.0, 1.0);
        let (phi, drop) = ((k0.1 + (k1.1 - k0.1) * t).to_radians(), k0.2 + (k1.2 - k0.2) * t);
        (at_y(skull.y - drop), vec3(sin(th) * cos(phi), sin(phi), cos(th) * cos(phi)))
    };
    let ray_of = |keys: [(f32, f32, f32); 5], a: f32, b: f32| ray_to(keys, turn_of(a), b);
    // Hair and hats have as much to show behind.
    let even = |a: f32| { let s = a * 2.0 - 1.0; PI * (0.6 * s + 0.4 * s * s * s) };
    // From far out to a soft shell round the shape, then the shortest way onto it.
    let land = |f: &dyn Fn(Vec3) -> f32, soft: &dyn Fn(Vec3) -> f32, (c, way): (Vec3, Vec3), shell: f32| {
        let mut t = 0.6 * u;
        for _ in 0..80 {
            let far = soft(c + way * t) - shell;
            if far < 1e-4 || t <= 0.0 { break }
            t = (t - far.min(0.03) * 0.9).max(0.0);
        }
        settle(f, settle(soft, c + way * t, fe, shell * 0.3), fe, 0.0)
    };
    let head_keys = [(0.0f32, 90.0f32, 0.0f32), (0.12, 30.0, 0.0), (0.42, -30.0, 0.0), (0.80, -30.0, 0.46 * hs), (1.0, -30.0, (skull.y - low_end - 0.04 * u).max(0.5 * hs))];
    // The rows lie closest where the face is: measured down the middle of it.
    let spread = |keys: [(f32, f32, f32); 5], f: &dyn Fn(Vec3) -> f32, soft: &dyn Fn(Vec3) -> f32, shell: f32, dense: &dyn Fn(Vec3) -> f32| -> Vec<f32> {
        const N: usize = 240;
        let line: Vec<Vec3> = (0..=N).map(|i| land(f, soft, ray_of(keys, 0.5, i as f32 / N as f32), shell)).collect();
        let mut far = vec![0.0f32];
        for w in line.windows(2) { far.push(far[far.len() - 1] + (w[0].distance(w[1]) + 0.0003 * u) * dense((w[0] + w[1]) * 0.5)); }
        far
    };
    // Which ray a row takes: `far` says how far down the middle each ray lands.
    let row_of = |far: &[f32], b: f32| {
        let want = b * far[far.len() - 1];
        let i = far.partition_point(|&v| v < want).clamp(1, far.len() - 1);
        (i as f32 - 1.0 + ((want - far[i - 1]) / (far[i] - far[i - 1]).max(1e-9)).clamp(0.0, 1.0)) / (far.len() - 1) as f32
    };
    let head_far = spread(head_keys, &on_face, &on_soft, 0.02 * u, &|p| { let q = q_of(p); 0.3 + 0.7 * step_at(0.36, 0.26, q.y) * step_at(-0.58, -0.50, q.y) + 0.9 * bump(q.y, 0.03, 0.09) });
    let mut sheet = Sheet::new(detail.0, detail.1, |a, b| land(&on_face, &on_soft, ray_of(head_keys, a, row_of(&head_far, b)), 0.02 * u));
    sheet.relax(8, 0.6, &|p| settle(&on_face, p, fe, 0.0));
    // Round the mouth the light follows the roundness of the lips, not the slit between them and its folds.
    let calm_face = face.soft(2);
    let at_mouth = |p: Vec3| { let q = q_of(p); step_at(1.0, 0.55, vec3(q.x / 0.26, (q.y - lips_q.y) / 0.14, 0.0).length()) * step_at(-0.05, 0.05, q.z) };
    // The same round the eyes, whose lids end in small folds.
    let eye_q = eye.map(q_of);
    let at_eyes = |p: Vec3| { let q = q_of(p); eye_q.iter().map(|e| step_at(1.0, 0.6, vec3((q.x - e.x) / 0.15, (q.y - e.y) / 0.10, 0.0).length())).fold(0.0, f32::max) * step_at(-0.05, 0.05, q.z) };
    sheet.normals(&|p| slope(&on_face, p, fe).lerp(slope(&|p| calm_face.at(p), p, fe * 1.5), (at_mouth(p) * 0.85).max(at_eyes(p) * 0.9)).normalize_or(Vec3::Y));
    // What every point of it is on the body: a triangle and the shares of its corners.
    let head_t: Vec<[u32; 3]> = head_t.iter().copied().filter(|t| t.iter().all(|&i| d.mark("inside-mouth", i as usize) < 0.5)).collect();
    let finder = Finder::new(&body.p, &head_t, 0.012 * u);
    let mut on_body: Vec<([u32; 3], [f32; 3])> = sheet.p.iter().map(|&p| {
        finder.nearest(&body.p, &head_t, p).map_or_else(|| { let t = skin_t[near.tri(p)]; (t, shares(p, t.map(|i| body.p[i as usize]))) }, |(t, s, _)| (head_t[t], s))
    }).collect();
    let layer = |f: &dyn Fn(usize) -> f32| -> Vec<f32> { on_body.iter().map(|(t, s)| (0..3).map(|k| f(t[k] as usize) * s[k]).sum()).collect() };
    let mark_of = |name: &'static str| layer(&|i| if i < part.end { d.mark(name, i) } else { 0.0 });
    let (mut lip_l, ear_l) = (mark_of("lips"), mark_of("ears"));
    // The body knows the lips only point by point: their outline is smooth.
    for _ in 0..3 {
        let old = lip_l.clone();
        for r in 1..sheet.rows {
            for c in 0..=sheet.cols {
                let (a, b) = (if c == 0 { sheet.cols - 1 } else { c - 1 }, if c == sheet.cols { 1 } else { c + 1 });
                lip_l[sheet.id(c, r)] = old[sheet.id(c, r)] * 0.4 + (old[sheet.id(a, r)] + old[sheet.id(b, r)] + old[sheet.id(c, r - 1)] + old[sheet.id(c, r + 1)]) * 0.15;
            }
        }
    }
    let hair_at = |p: Vec3| hair_field.as_ref().map_or(1.0, |f| f(p));
    let beard_at = |p: Vec3| beard_field.as_ref().map_or(1.0, |f| f(p));
    // The outline of the lips as two smooth lines over the width of the mouth: where each column of the net meets them.
    let mut rims: [Vec<Vec3>; 2] = Default::default();
    for c in 0..sheet.cols {
        let mut met: Option<(Vec3, Vec3)> = None;
        for r in 1..sheet.rows {
            let (a, b) = (sheet.id(c, r), sheet.id(c, r + 1));
            if (lip_l[a] > 0.5) == (lip_l[b] > 0.5) || q_of(sheet.p[a]).z < 0.0 { continue }
            let q = q_of(sheet.p[a].lerp(sheet.p[b], (0.5 - lip_l[a]) / (lip_l[b] - lip_l[a])));
            met = Some(met.map_or((q, q), |(top, _)| (top, q)));
        }
        if let Some((top, low)) = met { rims[0].push(top); rims[1].push(low); }
    }
    let lip_ends = rims[0].iter().fold((0.0f32, 0.0f32), |(a, b), q| (a.min(q.x), b.max(q.x)));
    let rim_at = |k: usize, x: f32| { let (y, w) = rims[k].iter().fold((0.0, 1e-9), |(y, w), q| { let s = bump(q.x, x, 0.030); (y + q.y * s, w + s) }); y / w };
    let shade_l: Vec<f32> = sheet.p.iter().zip(&sheet.n).map(|(&p, &n)| {
        let s = shade(p, n);
        // Hair throws a soft shade too.
        let n = (n + Vec3::Y * 0.25).normalize_or(Vec3::Y);
        let dark: f32 = [(0.012 * u, 0.13), (0.035 * u, 0.12)].iter().map(|&(far, k)| k * (1.0 - (hair_at(p + n * far).min(beard_at(p + n * far)) / far).clamp(0.0, 1.0))).sum();
        s * (1.0 - dark)
    }).collect();
    // The slit between the lips is painted; its shade in the points would only blur over them.
    let mouth_light = { let (s, w) = sheet.p.iter().zip(&shade_l).fold((0.0, 1e-9), |(s, w), (&p, l)| { let k = at_mouth(p); (s + l * k, w + k) }); s / w };
    let shade_l: Vec<f32> = sheet.p.iter().zip(shade_l).map(|(&p, l)| l + (mouth_light.max(l) - l) * at_mouth(p)).collect();
    // Never seen: deep under a hat, a mask, the collar, or thick hair.
    // On the shoulders cloth lies thin on the skin, and few triangles of it would let the skin through.
    // Beyond the collar the shoulders belong to the body and what it wears.
    let lost = |p: Vec3| p.y < neck.y && p.x.abs() > 0.105 * u && hidden(p, -0.05 * u, usize::MAX) || hidden(p, if p.y < neck.y - 0.02 * u { -0.010 * u } else { 0.003 * u }, usize::MAX) || hair_at(p) < -0.012 * u || beard_at(p) < -0.012 * u;
    let gone: Vec<bool> = sheet.p.iter().map(|&p| lost(p)).collect();
    let want = |p: Vec3, much: f32| {
        let q = q_of(p);
        let middle = step_at(0.32, 0.20, q.x.abs()) * step_at(-0.60, -0.50, q.y) * step_at(0.26, 0.14, q.y) * step_at(-0.08, 0.04, q.z);
        let ears = step_at(0.24, 0.32, q.x.abs()) * bump(q.y, -0.08, 0.2) * bump(q.z, -0.38, 0.2);
        // Coarser away from the nose, little by little, so that any number of triangles can be met.
        // Finer at the lips, whose line is a cut.
        let mouth = bump(q.y, lips_q.y, 0.04) * step_at(0.22, 0.15, q.x.abs()) * step_at(0.0, 0.08, q.z);
        hs * much * (0.060 - 0.042 * middle - 0.032 * ears * (1.0 - middle)) * (0.7 + 1.1 * vec3(q.x, q.y + 0.14, (q.z - 0.1).min(0.0) * 0.6).length()) * (1.0 - 0.55 * mouth)
    };
    // As many triangles as its share allows.
    let fit = |sheet: &Sheet, gone: &[bool], lost: &dyn Fn(Vec3) -> bool, most: usize, want: &dyn Fn(Vec3, f32) -> f32| {
        let net = |much: f32| {
            let mut t = sheet.net(&|p, _| want(p, much));
            // A large triangle can show between corners that are all hidden.
            t.retain(|t| !(t.iter().all(|&i| gone[i as usize]) && { let [a, b, c] = t.map(|i| sheet.p[i as usize]); a.distance(b).max(b.distance(c)).max(c.distance(a)) < 0.012 * hs || [(a + b + c) / 3.0, (a + b) * 0.5, (b + c) * 0.5, (c + a) * 0.5].into_iter().all(lost) }));
            t
        };
        let (mut lo, mut hi) = (0.4f32, 12.0f32);
        let mut best = net(lo);
        if best.len() <= most { return best }
        for _ in 0..12 {
            let m = (lo * hi).sqrt();
            let t = net(m);
            if t.len() > most { lo = m } else { hi = m; best = t; }
            // Near enough.
            if best.len() <= most && best.len() * 100 >= most * 97 { break }
        }
        if best.len() > most { best = net(hi); }
        best
    };
    let all = k.triangles as f32;
    let live = k.portrait.then(|| {
        let quads: Vec<[u32; 4]> = d.faces.iter().copied().filter(|q| q.iter().all(|&i| part.contains(&(i as usize)) && body.p[i as usize].y > low_end) && {
            let at = q.map(|i| body.p[i as usize]);
            let covered = at.iter().all(|&p| lost(p)) && lost((at[0] + at[1] + at[2] + at[3]) * 0.25);
            !covered
        }).collect();
        portrait::Skin::new(&body.p, &quads)
    });
    let mut head_tris = fit(&sheet, &gone, &lost, (all * if hair_field.is_some() { 0.24 } else { 0.30 }) as usize, &want);

    // The picture: the head on top, a white band, and below it strands of hair that repeat sideways.
    let (band, strip) = if k.portrait { (0.68f32, if tight_curls { 0.80f32 } else { 0.86 }) } else if tight_curls { (0.785f32, 0.80f32) } else { (0.885, 0.90) };
    let cloth = paint::detail("cloth", 128, 0.8);
    // Hands are colored points under the weave of the cloth; the face must match them.
    let weave = cloth.color.iter().fold(Vec3::ZERO, |a, c| a + paint::linear(*c)) / cloth.color.len() as f32;
    let eye_color = lin(if rot > 0.0 { "#8f9a8c" } else { let i = if k.gas_mask { 0 } else { rng.below(5) }; k.eyes.as_deref().unwrap_or(if k.features == Features::European { ["#4a321c", "#3f5a68", "#4f593a", "#33210f", "#56707e"] } else { ["#2c1a0e", "#23140b", "#38220f", "#1e120a", "#2c1a0e"] }[i]) });
    let eye_white = lin(if rot > 0.0 { "#a3906c" } else { "#c9c0b0" }) * (0.45 + 0.55 * bright);
    let ex = (eye[0].x - between.x) / hs;
    let brows = (!k.gas_mask && !baby).then(|| {
        let full = if woman { 0.016 } else { 0.021 } * rng.range(0.75, 1.4) * if k.age == Age::Child { 0.7 } else { 1.0 };
        (full, rng.about(0.008) - 0.006, rng.range(0.006, 0.020), 0.090 + rng.about(0.010))
    });
    let brow_color = hair.lerp(skin, 0.08) * 0.6;
    let lid_t: Vec<[u32; 3]> = skin_t.iter().copied().filter(|t| eye.iter().any(|e| body.p[t[0] as usize].distance(*e) < 0.2 * hs)).collect();
    let skin_finder = Finder::new(&body.p, &lid_t, 0.006 * u.max(0.5));
    let tone = Noise::new(0.09 * hs, seed + 41, 2);
    let roots = Noise::long(0.012 * hs, 0.12 * hs, seed + 43, 2);
    let hairs = Noise::long(0.004 * hs, 0.05 * hs, seed + 42, 2);
    let ly = q_of(lips);
    // The line between the lips: where they are joined to the inside of the mouth.
    let seam: (Vec<Vec3>, Vec<f32>) = {
        let mut inner = vec![false; part.end];
        for f in &d.faces {
            if f.iter().any(|&i| (i as usize) < part.end && d.mark("inside-mouth", i as usize) > 0.5) { f.iter().filter(|&&i| (i as usize) < part.end).for_each(|&i| inner[i as usize] = true); }
        }
        let on: Vec<Vec3> = part.clone().filter(|&i| inner[i] && d.mark("lips", i) > 0.5 && d.mark("inside-mouth", i) < 0.5).map(|i| q_of(body.p[i])).collect();
        // Its height at eleven places across.
        (0..11).map(|k| {
            let x = (k as f32 - 5.0) / 5.0 * 0.125;
            let (y, w) = on.iter().fold((0.0, 0.0), |(y, w), q| { let s = bump(q.x, x, 0.02); (y + q.y * s, w + s) });
            let z = on.iter().fold(0.0, |z, q| z + q.z * bump(q.x, x, 0.02));
            (vec3(x, if w > 1e-6 { y / w } else { ly.y }, w), if w > 1e-6 { z / w } else { ly.z })
        }).unzip::<Vec3, f32, Vec<Vec3>, Vec<f32>>()
    };
    let (seam, seam_z) = seam;
    let (seam_l, seam_r) = seam.iter().filter(|s| s.z > 0.05).fold((0.0f32, 0.0f32), |(a, b), s| (a.min(s.x), b.max(s.x)));
    let seam_at = |x: f32| { let t = ((x / 0.125 + 1.0) * 5.0).clamp(0.0, 9.999); let i = t as usize; seam[i].y + (seam[i + 1].y - seam[i].y) * (t - i as f32) };
    // The lips part along that line: no triangle joins the upper to the lower one, and both end on it. So a mouth
    // can open, and no point falls into the slit between them.
    // The two points along a cut would be taken for one when the file is written, but for a breath of color.
    const TWIN: Vec3 = Vec3::new(0.996, 1.0, 1.0);
    let uncut = sheet.p.len();
    if !k.gas_mask && !k.portrait && (mouth_in || side_px >= 512) {
        // The lower lip is what goes down with the jaw.
        let mut jaw = vec![0.0f32; body.p.len()];
        d.shape("face:jawOpen", |i, m| if i < jaw.len() { jaw[i] = m.length() });
        let half = part.clone().filter(|&i| d.mark("lips", i) > 0.5).map(|i| jaw[i]).fold(0.0, f32::max) * 0.5;
        let upper = |t: &[u32; 3]| t.iter().map(|&i| jaw[i as usize]).sum::<f32>() / 3.0 < half;
        // Each lip holds its own edge.
        let lip_t: [Vec<[u32; 3]>; 2] = [true, false].map(|up| head_t.iter().copied().filter(|t| upper(t) == up).collect());
        let lip_f = [0, 1].map(|k| Finder::new(&body.p, &lip_t[k], 0.012 * u));
        let hold = |p: Vec3, up: bool| { let k = if up { 0 } else { 1 }; lip_f[k].nearest(&body.p, &lip_t[k], p).map(|(t, s, _)| (lip_t[k][t], s)) };
        // On which side of the line a point lies, where the line is.
        let firsts: Vec<usize> = (0..sheet.p.len()).map(|i| sheet.first(i)).collect();
        let sides = |above: f32| -> Vec<Option<bool>> { sheet.p.iter().map(|&p| { let q = q_of(p); (q.x > seam_l + 0.012 && q.x < seam_r - 0.012 && q.z > 0.0 && (q.y - seam_at(q.x)).abs() < 0.035).then(|| q.y >= seam_at(q.x) + above) }).collect() };
        // The cut runs through the points nearest to the line: half a triangle above it they still count as below.
        let rough = sides(0.0);
        let high: Vec<f32> = head_tris.iter().filter(|t| { let s = t.map(|i| rough[firsts[i as usize]]); s.contains(&Some(true)) && s.contains(&Some(false)) }).map(|t| { let y = t.map(|i| q_of(sheet.p[i as usize]).y); y[0].max(y[1]).max(y[2]) - y[0].min(y[1]).min(y[2]) }).collect();
        let side = sides(high.iter().sum::<f32>() / (high.len().max(1) as f32) * 0.5);
        let side = |i: u32| side[firsts[i as usize]];
        // The lowest points of the triangles that cross the line come to lie on it, and each becomes two:
        // one for the triangles above, which is the upper lip's, one for those below.
        let mut twin: Vec<Option<u32>> = vec![None; sheet.p.len()];
        let crossing: Vec<bool> = head_tris.iter().map(|t| { let s = t.map(side); s.contains(&Some(true)) && s.contains(&Some(false)) }).collect();
        for (t, _) in head_tris.iter().zip(&crossing).filter(|(_, c)| **c) {
            for &i in t.iter().filter(|&&i| side(i) == Some(false)) {
                let f = firsts[i as usize];
                if twin[f].is_some() { continue }
                let q = q_of(sheet.p[f]);
                let k = ((q.x / 0.125 + 1.0) * 5.0).clamp(0.0, 9.999);
                let z = seam_z[k as usize] + (seam_z[k as usize + 1] - seam_z[k as usize]) * (k - (k as usize) as f32);
                let at = sheet.p[f] + vec3(0.0, seam_at(q.x) - q.y, (z - q.z).clamp(-0.015, 0.0)) * hs;
                sheet.p[f] = at;
                if let Some(on) = hold(at, false) { on_body[f] = on; }
                twin[f] = Some(sheet.twin(f) as u32);
                on_body.push(hold(at, true).unwrap_or(on_body[f]));
            }
        }
        for (t, _) in head_tris.iter_mut().zip(&crossing).filter(|(_, c)| **c) {
            for i in t.iter_mut() { if let Some(new) = twin[firsts[*i as usize]] { *i = new; } }
        }
        for i in 0..firsts.len() {
            if firsts[i] != i { sheet.p[i] = sheet.p[firsts[i]]; on_body[i] = on_body[firsts[i]]; continue }
            // Whatever lies on one side of the line goes with the lip of that side.
            if twin[i].is_none() { if let Some(on) = side(i as u32).filter(|&up| upper(&on_body[i].0) != up).and_then(|up| hold(sheet.p[i], up)) { on_body[i] = on; } }
        }
    }
    let young = matches!(k.age, Age::Baby | Age::Child);
    let wash = lin("#75766c");
    let blood = lin("#3a100b");
    // The lids of both eyes: for places from the nose outwards, the heights between which the ball is free of skin, all as
    // parts of the way out of the ball. A body has only a few points there, so the lines are evened out.
    const LIDS: usize = 41;
    let lid_lines: Vec<(Vec<Vec3>, f32, f32)> = if k.gas_mask { vec![] } else { eye.iter().zip([1.0f32, -1.0]).map(|(e, x)| {
        let line: Vec<Vec3> = (0..LIDS).map(|i| {
            let ux = (i as f32 / (LIDS - 1) as f32 * 2.0 - 1.0) * 0.96;
            // Of all open rows the one where the ball lies freest: folds beside the lids can be open too, but only by a hair.
            let (mut best, mut row) = (Vec3::ZERO, vec3(9.0, 0.0, 0.0));
            for j in 0..=50 {
                let v = j as f32 * 0.018 - 0.60;
                let deep = 1.0 - ux * ux - v * v;
                let free = if deep < 0.02 || j == 50 { 0.0 } else {
                    let way = vec3(ux * x, v, deep.sqrt());
                    let out = (way + Vec3::Z * 0.7).normalize();
                    [0.3f32, 0.9, 1.5, 2.1, 2.7, 3.5, 4.5].iter().map(|t| skin_finder.nearest(&body.p, &lid_t, *e + way * eye_r + out * t * 0.001 * (hs / 0.21)).map_or(1.0, |f| f.2)).fold(1.0, f32::min) / (hs / 0.21)
                };
                if free > 0.0003 { row = vec3(row.x.min(v), v, row.z + free.min(0.0015)); } else { if row.z > best.z { best = row; } row = vec3(9.0, 0.0, 0.0); }
            }
            best.with_z(if best.z > 0.0025 { 1.0 } else { 0.0 })
        }).collect();
        let at = |i: usize| (i as f32 / (LIDS - 1) as f32 * 2.0 - 1.0) * 0.96;
        // The longest row of open places.
        let (mut ends, mut from) = ((0, 0), None);
        for i in 0..=LIDS { if i < LIDS && line[i].z > 0.0 { from.get_or_insert(i); } else if let Some(a) = from.take() { if i - a > ends.1 - ends.0 { ends = (a, i); } } }
        let smooth: Vec<Vec3> = (0..LIDS).map(|i| {
            let (s, w) = (ends.0..ends.1).fold((Vec3::ZERO, 1e-9), |(s, w), j| { let k = line[j].z * bump(at(i), at(j), 0.17) + 1e-6; (s + line[j] * k, w + k) });
            s / w
        }).collect();
        (smooth, at(ends.0) - 0.06, at(ends.1.max(1) - 1) + 0.06)
    }).collect() };
    // The upper and the lower lid at a place, and how far it is from the corners.
    let lids = |n: usize, ux: f32| -> (f32, f32, f32) {
        let (line, a, b) = &lid_lines[n];
        let t = ((ux / 0.96 + 1.0) * 0.5 * (LIDS - 1) as f32).clamp(0.0, LIDS as f32 - 1.001);
        let l = line[t as usize].lerp(line[t as usize + 1], t.fract());
        // Awake: an eye that the shape of a face nearly closes is opened a little.
        let (mid, half) = ((l.x + l.y) * 0.5, ((l.y - l.x) * 0.5).max(if rot > 0.0 { 0.0 } else { 0.24 }));
        let taper = (ux - a).min(b - ux);
        let wide = (taper / 0.42).clamp(0.0, 1.0);
        let wide = (wide * (2.0 - wide)).sqrt();
        (mid + half * wide, mid - half * wide, taper)
    };
    // Skin at a place of the head; the eyes come on top.
    let fresh = k.portrait;
    // Two nets of noise at an angle to each other, so that no squares show.
    let blotch = |cell: f32, salt: u32| { let (a, b) = (Noise::new(cell * hs, seed + salt, 2), Noise::new(cell * 1.3 * hs, seed + salt + 100, 2)); move |x: f32, y: f32| (a.at(x * 0.8 + y * 0.6 + 3.0, y * 0.8 - x * 0.6 + 3.0) + b.at(x * 0.95 - y * 0.31 + 5.0, y * 0.95 + x * 0.31 + 5.0)) * 0.5 };
    let (blush, mottle) = (blotch(0.10, 51), blotch(0.030, 52));
    // Freckles: round, each of its own size, on some light faces.
    let freckled = if fresh && bright > 0.6 && !baby { let mut r = Rng::new(kin_seed, 57); let red = hair.x / (hair.y + 0.004); if r.chance(if red > 2.6 { 0.8 } else { 0.18 }) { r.range(0.35, 0.8) } else { 0.0 } } else { 0.0 };
    let freckle = |x: f32, y: f32| -> f32 {
        let (x, y) = (x / (0.017 * hs), y / (0.017 * hs));
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        (0..9).map(|k| { let (a, b) = (i + k % 3 - 1, j + k / 3 - 1); let c = vec2(a as f32 + hash(a, b, seed + 81), b as f32 + hash(a, b, seed + 82)); let size = 0.10 + 0.20 * hash(a, b, seed + 83); step_at(1.3, 0.5, vec2(x, y).distance(c) / size) * hash(a, b, seed + 84) }).fold(0.0, f32::max)
    };
    // Moles, few and never on the lips.
    let moles: Vec<(Vec2, f32)> = if fresh && !baby { let mut r = Rng::new(seed, 54); (0..r.below(6)).map(|_| (vec2(r.about(0.30), r.range(-0.55, 0.25)), r.range(0.004, 0.0085))).collect() } else { vec![] };
    // Metres round the head: patterns laid by it are nowhere drawn out, as they would be by x or z alone.
    let round_it = |p: Vec3| { let q = q_of(p); libm::atan2f(q.x, q.z + 0.42) * 0.46 * hs };
    let skin_at = |uv: Vec2, (p, n): (Vec3, Vec3)| -> Vec3 {
        let q = q_of(p);
        let (ear, light) = (sheet.mix(&ear_l, uv.x, uv.y), sheet.mix(&shade_l, uv.x, uv.y));
        let mut c = skin * (0.95 + 0.10 * tone.at(p.x + p.z * 0.7 + 7.0, p.y + 7.0));
        let front = step_at(-0.38, -0.22, q.z) * step_at(chin - 0.04 * hs, chin, p.y);
        // Warm where the blood is near: cheeks, nose, ears.
        let warm = (0.5 * bump(q.x.abs(), ex * 1.25, 0.10) * bump(q.y, -0.20, 0.09) + 0.55 * bump(q.x, 0.0, 0.07) * bump(q.y, -0.20, 0.08)) * front + 0.5 * ear;
        c = c.lerp(c * vec3(1.10, 0.72, 0.66), warm * (1.0 - rot));
        if fresh && rot == 0.0 {
            // Skin is never one color: red patches, sallow ones, blue below the eyes where it is thin.
            let (a, b) = (blush(round_it(p), p.y) - 0.5, mottle(round_it(p), p.y) - 0.5);
            c *= Vec3::ONE + vec3(0.10, -0.10, -0.13) * a + vec3(0.06, -0.06, -0.07) * b;
            let below_eye = bump(q.x.abs(), ex * 0.92, 0.075) * bump(q.y, -0.062, 0.026) * front;
            c = c.lerp(c * vec3(0.80, 0.74, 0.84), below_eye * if k.age == Age::Old { 0.65 } else if young { 0.2 } else { 0.42 });
            c = c.lerp(c * vec3(1.12, 0.66, 0.60), 0.5 * bump(q.x.abs(), 0.045, 0.022) * bump(q.y, -0.245, 0.022) * front);
            if freckled > 0.0 { c = c.lerp(c * vec3(0.74, 0.52, 0.40), freckled * freckle(round_it(p), p.y) * front * (bump(q.y, -0.13, 0.13) + 0.35).min(1.0) * step_at(0.35, 0.2, q.x.abs())); }
            for (at, size) in &moles { c = c.lerp(c * vec3(0.42, 0.30, 0.26), 0.8 * step_at(1.2, 0.6, vec2(q.x - at.x, q.y - at.y).length() / size) * front); }
        }
        // A shade in the corners of the eyes.
        let socket = bump(q.x.abs(), ex, 0.10) * bump(q.y, 0.0, 0.06) * front;
        c *= 1.0 - (if woman { 0.05 } else { 0.09 } + 0.60 * rot) * socket;
        let lips_on = if rims[0].len() > 3 && q.z > 0.0 && q.x > lip_ends.0 && q.x < lip_ends.1 && (q.y - ly.y).abs() < 0.12 {
            // Both lines run together in the corners.
            let (mid, wide) = (seam_at(q.x), ((q.x - lip_ends.0).min(lip_ends.1 - q.x) / 0.045).clamp(0.0, 1.0).sqrt());
            let (top, low) = (mid + (rim_at(0, q.x) - mid).max(0.0) * wide, mid + (rim_at(1, q.x) - mid).min(0.0) * wide);
            step_at(-0.004, 0.006, (top - q.y).min(q.y - low))
        } else { 0.0 };
        if beard != Beard::None && grown {
            let m = q.y - ly.y;
            let area = step_at(0.13, 0.06, m - (q.x.abs() - 0.1).max(0.0) * 1.2) * step_at(-0.45, -0.25, q.z) * step_at(-0.42, -0.30, m) * (1.0 - lips_on);
            c = c.lerp(c * 0.45 + hair * 0.25, area * if beard == Beard::Stubble { 0.50 } else { 0.35 } * (0.85 + 0.3 * tone.at(p.x * 3.0 + 3.0, p.y * 3.0 + 3.0)));
        }
        // Under a beard the skin has its color, so that no edge shows.
        // Single hairs reach beyond it.
        let reach = 0.0045 * (hairs.at(p.x + p.z + 9.0, p.y * 0.5 + 9.0) - 0.5);
        c = c.lerp(hair * 0.86, 0.94 * step_at(-0.0105, -0.002, beard_thick(p, false) + reach) * (1.0 - lips_on));
        c = c.lerp(if woman && grown && rot == 0.0 { lip_red } else { skin * vec3(0.80, 0.52, 0.48) }, lips_on * if fresh { if woman { 0.55 } else { 0.50 } } else if woman { 0.78 } else { 0.62 });
        if k.age == Age::Old && q.z > 0.0 {
            // What the years drew: from the nose past the mouth, bags under the eyes, crow's feet and the forehead.
            let (x, fine_) = (q.x.abs(), if side_px >= 512 { 0.0085 } else { 0.017 });
            let line = |a: Vec2, b: Vec2, bow: f32| {
                let (v, d) = (vec2(x, q.y) - a, b - a);
                let t = (v.dot(d) / d.length_squared()).clamp(0.0, 1.0);
                let off = v.perp_dot(d) / d.length() - bow * 4.0 * t * (1.0 - t);
                bump(if t > 0.0 && t < 1.0 { off } else { v.length().min((v - d).length()) }, 0.0, fine_) * step_at(0.0, 0.25, t) * step_at(1.0, 0.7, t)
            };
            let mut deep = 0.9 * line(vec2(0.075, -0.155), vec2(0.165, ly.y - 0.03), -0.012) + 0.6 * line(vec2(0.135, ly.y - 0.03), vec2(0.150, ly.y - 0.15), 0.004);
            deep += 0.7 * line(vec2(ex - 0.085, -0.050), vec2(ex + 0.095, -0.045), 0.030) + 0.35 * line(vec2(ex - 0.070, -0.085), vec2(ex + 0.070, -0.090), 0.030);
            for foot in [vec2(0.075, 0.045), vec2(0.085, 0.0), vec2(0.075, -0.045)] { deep += 0.55 * line(vec2(ex + 0.105, 0.005) + foot * 0.1, vec2(ex + 0.105, 0.005) + foot, 0.004); }
            for (i, y) in [0.165f32, 0.205, 0.245].into_iter().enumerate() {
                let wave = (tone.at(p.x * 0.7 + i as f32 * 9.0 + 3.0, 5.0) - 0.5) * 0.025;
                deep += 0.55 * bump(q.y, y + wave - x * x * 0.7, fine_ * 0.9) * step_at(0.19, 0.10, x);
            }
            deep += 0.5 * bump(x, 0.022, fine_) * bump(q.y, 0.075, 0.035);
            c *= 1.0 - 0.42 * deep.min(1.0) * if side_px >= 512 { 1.0 } else { 0.7 };
        }
        // The line between the lips.
        c *= 1.0 - 0.62 * bump(q.y, seam_at(q.x), 0.0065) * step_at(lip_ends.0 - 0.006, lip_ends.0 + 0.030, q.x) * step_at(lip_ends.1 + 0.006, lip_ends.1 - 0.030, q.x) * step_at(0.0, 0.05, q.z);
        if let Some((full, slant, arch, high)) = brows {
            let t = (q.x.abs() - ex + 0.073) / 0.180;
            let thick = full * (0.55 + 0.9 * t * (1.0 - t) * 2.0 - 0.5 * t * t).max(0.12);
            let y = high + slant * (t - 0.5) + arch * (1.0 - (t - 0.55) * (t - 0.55) * 2.4);
            // Short hairs that lean outwards over a soft ground, thinning out at both ends.
            let streak = hairs.at((p.x.abs() - (q.y - y) * hs * (0.5 + t)) + 2.0, p.y * 0.3 + 2.0) - 0.5;
            let off = (q.y - y).abs() / thick + 0.5 * streak;
            let on = step_at(1.45, 0.45, off) * step_at(-0.10, 0.10, t + 0.10 * streak) * step_at(1.10, 0.78, t) * step_at(0.0, 0.1, q.z);
            c = c.lerp(brow_color, (on * (0.90 + 0.28 * streak)).clamp(0.0, 0.92) * if fresh { 0.55 } else { 1.0 });
        }
        // Where hair grows, the scalp has its color: the hair itself begins a little further in.
        if has_hair || baby {
            let root = q.y - hair_low(p) + (roots.at(p.x + p.z * 0.6 + 5.0, p.y + 5.0) - 0.5) * if tight_curls { 0.008 } else { 0.028 };
            let much = if baby { 0.4 * step_at(0.28, 0.42, q.y - 0.3 * (q.z + 0.3).min(0.0)) } else if hood { 0.0 } else { step_at(-0.015, if fresh && !tight_curls { 0.11 } else { 0.045 }, root) * (1.0 - bare_top(q)) * (1.0 - ear) * (1.0 - under_hat(q)) };
            c = c.lerp(hair * 0.62, much * 0.94);
        }
        if rot > 0.0 {
            let grey = (c.x + c.y + c.z) / 3.0;
            c = c.lerp(wash * (0.35 + 1.3 * grey), 0.6 + 0.35 * rot);
            // Dark veins under thin skin.
            let vein = (creases.at(p.x * 2.3 + 40.0, p.y * 1.7 + p.z * 2.0 + 40.0) - 0.5).abs();
            c *= 1.0 - 0.35 * rot * step_at(0.05, 0.0, vein);
            let sore = step_at(0.68 - 0.12 * rot, 0.80 - 0.1 * rot, fine.at(p.x * 0.7 + 21.0, p.y * 0.7 + p.z * 0.5 + 21.0));
            if !young { c = c.lerp(lin("#4a1c14"), sore * 0.8); }
            let round = vec3(q.x / 0.17, (p.y - lips.y + 0.05 * hs) / hs / 0.19, 0.0).length();
            if !young { c = c.lerp(blood, front * step_at(-0.1, 0.0, q.z) * step_at(1.1, 0.5, round + 0.6 * (fine.at(p.x + 11.0, p.y + 11.0) - 0.5)) * 0.85); }
        }
        // The neck stays close to the tone of the face, or the face looks put on.
        let least = 0.45 + 0.30 * step_at(neck.y - 0.02 * u, neck.y + 0.02 * u, p.y) * (1.0 - 0.6 * rot);
        // Dirt lies on a face as a dull tone, not in spots.
        c = c.lerp(grime, k.dirt * 0.16 * (0.6 + 0.8 * tone.at(p.x + 17.0, p.y + p.z + 17.0))) * (least + (1.0 - least) * light);
        // Under the chin and the nose less light arrives.
        c *= 1.0 - 0.14 * step_at(-0.2, -0.9, n.y);
        // An eye, between the lines of its two lids.
        for (n, (e, x)) in eye.into_iter().zip([1.0f32, -1.0]).enumerate() {
            let r = p - e;
            if k.gas_mask || r.length() > eye_r * 1.4 || r.z < 0.0 { continue }
            let way = r.normalize();
            let (ux, v) = (way.x * x, way.y);
            let (top, low, taper) = lids(n, ux);
            let edge = if side_px >= 512 { 0.035 } else { 0.08 };
            let open = if taper > 0.0 { step_at(-edge, edge, (top - v).min(v - low)) } else { 0.0 };
            if fresh {
                // Lids are thin: darker and redder towards their edge, with a trace of lashes at the root.
                // Only on the lid itself: a fold of old skin may hang over its corner.
                let near = step_at(-0.04, 0.12, taper) * step_at(1.20, 1.08, r.length() / eye_r);
                c = c.lerp(c * vec3(0.86, 0.66, 0.62), near * (bump(v, top + 0.05, 0.10).max(0.8 * bump(v, low - 0.04, 0.07))));
                c = c.lerp(lin("#2a1b15"), near * 0.75 * step_at(0.07, 0.0, (v - top).abs()) * (1.0 - rot));
                continue;
            }
            if side_px >= 256 {
                // The lid folds a little above its edge; lashes darken the edge itself, below only a trace of them.
                let near = step_at(-0.04, 0.12, taper);
                c *= 1.0 - 0.30 * near * (1.0 - open) * bump(v, top + 0.24, 0.05);
                let lash = if woman && grown { (0.085, 0.92) } else { (0.055, 0.72) };
                let dark = near * (lash.1 * step_at(lash.0, lash.0 * 0.4, (v - top).abs()) + 0.22 * bump(v, low - 0.02, 0.05)).min(1.0) * (1.0 - rot);
                c = c.lerp(lin("#1d1410"), dark * (1.0 - open * 0.6));
            }
            if open <= 0.0 { continue }
            let look = vec3(x * 0.03, { let (a, b, _) = lids(n, 0.03); a * 0.55 + b * 0.45 }, 1.0).normalize();
            let a = libm::acosf(way.dot(look).clamp(-1.0, 1.0));
            // From afar one sees mostly the iris.
            let iris = if side_px < 256 { 0.56 } else { 0.48 };
            let mut ball = eye_white * (0.98 - 0.30 * (a - 0.5).max(0.0));
            let rim = step_at(iris - 0.10, iris, a);
            let ring = eye_color * (1.10 - 0.60 * rim) * (0.94 + 0.12 * sin(libm::atan2f(way.y, way.x) * 11.0 + seed as f32));
            ball = ball.lerp(ring, step_at(iris + 0.035, iris - 0.015, a));
            ball = ball.lerp(if rot > 0.0 { eye_white * 0.4 } else { Vec3::splat(0.006) }, step_at(0.215, 0.165, a));
            // A small light in it, and the shade of the upper lid.
            let spark = (way - (look + vec3(0.17, 0.15, 0.0)).normalize()).length();
            if rot == 0.0 { ball = ball.lerp(Vec3::splat(0.35 + 0.40 * bright), 0.8 * step_at(0.085, 0.045, spark)); }
            ball *= 1.0 - 0.5 * step_at(0.30, 0.0, top - v);
            c = c.lerp(ball * (0.75 + 0.25 * light), open);
        }
        c
    };
    let to_file = |c: Vec3| Vec3::from_array((c * 1.0).to_array().map(|v| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * powf(v, 1.0 / 2.4) - 0.055 }));
    let s_px = side_px as f32;
    let head_rows = (band * high_px as f32) as usize;
    // Every place of the picture lies where its triangle shows it, so that what is painted sits right on few triangles too.
    let mut shown: Vec<Option<(Vec3, Vec3)>> = vec![None; side_px * head_rows];
    for t in &head_tris {
        let at = t.map(|i| sheet.uv(i as usize) * vec2(s_px, head_rows as f32) - 0.5);
        let (lo, hi) = (at[0].min(at[1]).min(at[2]).floor().max(Vec2::ZERO), at[0].max(at[1]).max(at[2]).ceil());
        let area = (at[1] - at[0]).perp_dot(at[2] - at[0]);
        if area.abs() < 1e-9 { continue }
        for y in lo.y as usize..=(hi.y as usize).min(head_rows - 1) {
            for x in lo.x as usize..=(hi.x as usize).min(side_px - 1) {
                let q = vec2(x as f32, y as f32);
                let w = [(at[1] - q).perp_dot(at[2] - q) / area, (at[2] - q).perp_dot(at[0] - q) / area, (at[0] - q).perp_dot(at[1] - q) / area];
                if w.iter().any(|w| *w < -0.002) { continue }
                let mix = |of: &[Vec3]| (0..3).map(|k| of[t[k] as usize] * w[k]).sum::<Vec3>();
                shown[y * side_px + x] = Some((mix(&sheet.p), mix(&sheet.n).normalize_or(Vec3::Y)));
            }
        }
    }
    let mut picture: Vec<Vec3> = by_rows(side_px, head_rows, |x, y| {
        let uv = vec2((x as f32 + 0.5) / s_px, (y as f32 + 0.5) / head_rows as f32);
        skin_at(uv, shown[y * side_px + x].unwrap_or_else(|| sheet.at(uv.x, uv.y)))
    });
    let (coarse, thin) = (Noise { cell: vec2(1.0 / 9.0, 0.9), seed: seed + 18, octaves: 3, wrap: 9 }, Noise { cell: vec2(1.0 / 37.0, 0.6), seed: seed + 19, octaves: 2, wrap: 37 });
    // Curls and strands as fine as the picture can show them.
    let sharp = side_px >= 512;
    let (n, m) = if sharp { (84, 190) } else { (32, 62) };
    let tuft = Noise { cell: vec2(1.0 / n as f32, 1.28 / n as f32), seed: seed + 32, octaves: 1, wrap: n };
    let coil = Noise { cell: vec2(1.0 / m as f32, 1.3 / m as f32), seed: seed + 31, octaves: 1, wrap: m };
    let strand = Noise { cell: vec2(1.0 / 170.0, 0.5), seed: seed + 33, octaves: 1, wrap: 170 };
    // On light hair every furrow shows more.
    let calm = 1.0 - 0.55 * hair.dot(vec3(0.3, 0.6, 0.1)).sqrt().min(1.0);
    let single = Noise { cell: vec2(1.0 / 420.0, 0.35), seed: seed + 34, octaves: 1, wrap: 420 };
    // Between head and hair a portrait has its eyes: one with an iris, one without, and a place for what is colored by its points.
    let patch = (strip - band) * high_px as f32 * 0.5;
    let patch_at = |k: usize| vec2(patch * (1.0 + 2.0 * k as f32), band * high_px as f32 + patch);
    // How many times the size of an iris fits into its patch.
    const ROUND: [f32; 2] = [1.25, 3.4];
    let (mut gloss, mut relief): (Vec<f32>, Vec<Vec3>) = Default::default();
    if fresh {
        // Pores, the fine net of lines between them, creases of the lips and what the years folded, in metres.
        let mm = hs / 0.21;
        let (pore, lump) = (Noise::new(0.0010 * mm, seed + 71, 1), blotch(0.026, 74));
        // Each layer lies at another angle, or the squares of the noise would show as a weave.
        let turned = |n: &Noise, x: f32, y: f32, a: f32| n.at(x * cos(a) + y * sin(a) + 2.0, y * cos(a) - x * sin(a) + 2.0);
        let crease = Noise::long(0.0013 * mm, 0.010 * mm, seed + 75, 2);
        let wave = Noise::new(0.05 * mm, seed + 76, 2);
        let worn = if young { 0.0 } else { ((years - 24.0) / 42.0).clamp(0.02, 1.0) * if woman { 0.75 } else { 1.0 } };
        let fold = |x: f32, y: f32| -> f32 {
            // The same lines that old age paints, felt before they are seen.
            let bow = (wave.at(x * hs + 1.0, 2.0) - 0.5) * 0.030;
            let forehead = [0.150f32, 0.190, 0.232].iter().map(|h| bump(y, h + bow - x * x * 0.6, 0.006)).sum::<f32>() * step_at(0.20, 0.10, x);
            let frown = bump(x, 0.024 + (y - 0.075) * 0.10, 0.0045) * bump(y, 0.078, 0.030);
            let nose = { let t = ((y + 0.165) / (ly.y - 0.01 + 0.165)).clamp(0.0, 1.0); bump(x, 0.080 + 0.082 * t - 0.018 * sin(PI * t), 0.008) * step_at(-0.150, -0.185, y) * step_at(ly.y - 0.05, ly.y + 0.03, y) };
            let feet = [0.32f32, 0.0, -0.30].iter().map(|a| { let v = vec2(x - ex - 0.100, y - 0.002); let (along, off) = (v.x * cos(*a) + v.y * sin(*a), v.y * cos(*a) - v.x * sin(*a)); bump(off, 0.0, 0.0045) * step_at(0.0, 0.02, along) * step_at(0.085, 0.045, along) }).sum::<f32>();
            let bag = bump(y, -0.058 - 0.25 * (x - ex) * (x - ex) * 4.0 + 0.012, 0.0055) * step_at(0.095, 0.05, (x - ex).abs());
            0.55 * forehead + 0.8 * frown + 0.9 * nose + 0.5 * feet + 0.55 * bag
        };
        let place: Vec<Vec3> = by_rows(side_px, head_rows, |x, y| sheet.at((x as f32 + 0.5) / s_px, (y as f32 + 0.5) / head_rows as f32).0);
        let (height, on_lips): (Vec<f32>, Vec<f32>) = by_rows(side_px, head_rows, |x, y| {
            let p = place[y * side_px + x];
            let q = q_of(p);
            let (a, b) = (round_it(p), p.y);
            let front = step_at(-0.25, 0.0, q.z);
            let lip = if rims[0].len() > 3 && q.z > 0.0 && q.x > lip_ends.0 && q.x < lip_ends.1 && (q.y - ly.y).abs() < 0.12 { step_at(-0.006, 0.010, (rim_at(0, q.x) - q.y).min(q.y - rim_at(1, q.x))) } else { 0.0 };
            let large = 0.6 + 0.8 * bump(q.x.abs(), 0.05, 0.12) * bump(q.y, -0.18, 0.12);
            let skin = -0.000030 * large * (step_at(0.62, 0.90, turned(&pore, a, b, 0.5)) + step_at(0.62, 0.90, turned(&pore, a, b, 1.35))) + 0.00016 * (lump(a, b) - 0.5) * (0.5 + worn);
            let old = -0.00075 * worn * fold(q.x.abs(), q.y) * front;
            let mouth = -0.00016 * crease.at(a + 4.0, b + 4.0);
            ((skin * if young { 0.4 } else { 1.0 } * (1.0 - lip) + old + mouth * lip) * mm, lip)
        }).into_iter().unzip();
        for y in 0..head_rows {
            for x in 0..side_px {
                let at = |x: usize, y: usize| y * side_px + x;
                let (l, r, t, b) = (at((x + side_px - 1) % side_px, y), at((x + 1) % side_px, y), at(x, y.max(1) - 1), at(x, (y + 1).min(head_rows - 1)));
                let slope = |a: usize, b: usize| ((height[b] - height[a]) / place[a].distance(place[b]).max(0.0001)).clamp(-0.8, 0.8);
                relief.push(vec3(-slope(l, r), slope(t, b), 1.0).normalize());
                let q = q_of(place[at(x, y)]);
                // Forehead, nose and chin shine a little, lips more, cheeks and ears hardly.
                let oily = step_at(0.10, 0.03, q.x.abs()).max(bump(q.x, 0.0, 0.16) * step_at(0.08, 0.16, q.y)) * step_at(-0.1, 0.1, q.z);
                gloss.push((0.62 - 0.12 * oily + 0.10 * k.dirt) * (1.0 - on_lips[at(x, y)]) + 0.40 * on_lips[at(x, y)]);
            }
        }
        for y in head_rows..high_px {
            for x in 0..side_px {
                let eyes = (y as f32) < strip * high_px as f32 && (x as f32) < patch * 4.0;
                relief.push(Vec3::Z);
                gloss.push(if eyes { if rot > 0.0 { 0.35 } else { 0.07 } } else if (y as f32) < strip * high_px as f32 { match x * 100 / side_px { 0..92 => 2.0, 92..96 => 1.35, _ => 0.75 } } else if tight_curls { 0.95 } else { 0.55 });
            }
        }
    }
    picture.extend(by_rows(side_px, high_px - head_rows, |x, y| {
            let y = y + head_rows;
            if fresh && (y as f32) < strip * high_px as f32 {
                let at = vec2(x as f32 + 0.5, y as f32 + 0.5);
                let n = if at.x < patch * 2.0 { 0 } else if at.x < patch * 4.0 { 1 } else { return Vec3::ONE };
                let r = (at - patch_at(n)) / patch * ROUND[n];
                let white = eye_white * 1.05;
                return if n == 0 { portrait::iris(r, eye_color, white, seed).0 } else { portrait::iris(r.normalize_or(Vec2::X) * r.length().max(1.2), eye_color, white, seed).0 };
            }
            let (a, v) = ((x as f32 + 0.5) / s_px, (y as f32 + 0.5) / high_px as f32);
            if v < strip { Vec3::ONE } else {
                let w = (v - strip) / (1.0 - strip);
                hair * if tight_curls {
                    // Coils: bright specks with dark between them. Plaited rows have a dark parting and a bend every few millimetres.
                    let speck = 0.45 * step_at(0.35, 0.70, coil.at(a, w + 5.0)) + 0.55 * step_at(0.35, 0.65, tuft.at(a, w + 9.0));
                    let row = if style == Hair::Rows { let t = (a * 20.0).fract(); (0.45 + 0.75 * sin(t * PI)) * (0.85 + 0.25 * sin(w * 90.0 + (t - 0.5).abs() * 5.0)) } else { 1.0 };
                    (0.45 + 1.25 * speck) * row
                } else {
                    1.0 + calm * ((0.80 + 0.24 * coarse.at(a, w) + 0.16 * thin.at(a, w * 1.7 + 3.0)) * if sharp { 0.84 + 0.16 * strand.at(a + 0.004 * sin(w * 5.0), w * 0.8) + 0.16 * single.at(a + 0.002 * sin(w * 9.0), w * 0.6) } else { 1.0 } - 1.0)
                }
            }
    }));
    let picture: Vec<Vec3> = picture.into_iter().map(|c| to_file(c * weave)).collect();

    // The points of the head, each with its place in the picture.
    let (mut hv, mut hw, mut hfrom): (Vec<Vertex>, Vec<([u8; 4], [f32; 4])>, Vec<([u32; 3], [f32; 3])>) = Default::default();
    // How much a point goes along with the shapes of the face: the eyeball stays where it is when the lids close.
    let mut hstill: Vec<f32> = vec![];
    type On = ([u32; 3], [f32; 3]);
    let mut hlids: Vec<Option<(On, On, f32)>> = vec![];
    let none = ([0u32; 3], [0.0f32; 3]);
    let bone_of = |t: [u32; 3], s: [f32; 3]| {
        let mut w = [0.0f32; 64];
        for (v, s) in t.into_iter().zip(s) { (0..4).for_each(|j| w[to_bone[d.joints[v as usize][j] as usize]] += s * d.weights[v as usize][j]); }
        four(&w[..count])
    };
    let mut hon: Vec<Hold> = vec![];
    let white = if fresh { vec2(0.97, (band + strip) * 0.5) } else { vec2(0.5, (band + strip) * 0.5) };
    if let Some(head) = &live {
        let cell = |t: usize| { let (r, c) = (t / 2 / sheet.cols, t / 2 % sheet.cols); let [a, b, c, d] = [sheet.id(c, r), sheet.id(c + 1, r), sheet.id(c + 1, r + 1), sheet.id(c, r + 1)]; if t % 2 == 0 { [a, b, c] } else { [a, c, d] } };
        let net: Vec<[u32; 3]> = (0..sheet.rows * sheet.cols * 2).map(|t| cell(t).map(|i| i as u32)).collect();
        let finder = Finder::new(&sheet.p, &net, 0.012 * u);
        let place: Vec<Vec2> = head.p.iter().map(|&p| finder.nearest(&sheet.p, &net, p).filter(|f| f.1.iter().all(|s| s.is_finite())).map_or_else(|| {
            let i = (0..(sheet.cols + 1) * (sheet.rows + 1)).min_by(|&a, &b| sheet.p[a].distance_squared(p).total_cmp(&sheet.p[b].distance_squared(p))).unwrap_or(0);
            sheet.uv(i)
        }, |(t, s, _)| { let c = cell(t); (0..3).map(|k| sheet.uv(c[k]) * s[k]).sum() })).collect();
        let weight = |s: &portrait::Stencil| {
            let mut w = [0.0f32; 64];
            for &(v, s) in s { (0..4).for_each(|j| w[to_bone[d.joints[v as usize][j] as usize]] += s * d.weights[v as usize][j]); }
            four(&w[..count])
        };
        let w: Vec<([u8; 4], [f32; 4])> = head.stencil.iter().map(weight).collect();
        let inner: Vec<f32> = head.stencil.iter().map(|s| s.iter().map(|&(i, w)| d.mark("inside-mouth", i as usize) * w).sum()).collect();
        // Close folds are dark: nostrils, the corners of the eyes, the inside of an ear.
        let deep: Vec<f32> = head.p.iter().zip(&head.n).map(|(&p, &n)| 1.0 - [(0.0022f32, 0.22f32), (0.0045, 0.26), (0.008, 0.20)].iter().map(|&(far, k)| k * (1.0 - (face.at(p + n * far * u) / (far * u)).clamp(0.0, 1.0))).sum::<f32>()).collect();
        for t in &head.tris {
            let t = t.map(|i| i as usize);
            let mouth = t.iter().all(|&i| inner[i] > 0.5);
            let seam = { let x = t.map(|i| place[i].x); x[0].max(x[1]).max(x[2]) - x[0].min(x[1]).min(x[2]) > 0.5 };
            // The lining of the mouth is seen from both sides.
            for i in if mouth { vec![t[0], t[1], t[2], t[0], t[2], t[1]] } else { t.to_vec() } {
                let uv = place[i];
                hv.push(Vertex { p: head.p[i], n: head.n[i], uv: if mouth { vec2(0.90, white.y) } else { vec2(uv.x + if seam && uv.x < 0.5 { 1.0 } else { 0.0 }, uv.y * head_rows as f32 / high_px as f32) }, c: if mouth { lin("#5a211e") * 0.10 / weave } else { Vec3::splat(deep[i]) } });
                hw.push(w[i]);
                hon.push(Hold::Point(i as u32));
            }
        }
        let still = four(&{ let mut w = [0.0f32; 64]; w[to_bone[hb]] = 1.0; w }[..count]);
        for (n, (e, x)) in eye.into_iter().zip([1.0f32, -1.0]).enumerate() {
            if k.gas_mask { break }
            // The light that reaches the ball between its lids.
            let light = |way: Vec3| {
                let (top, low, taper) = lids(n, way.x * x);
                let near = |a: f32, wide: f32| exp(-(a.max(0.0)) / wide);
                (1.0 - 0.60 * near(top - way.y, 0.15) - 0.22 * near(way.y - low, 0.09)).max(0.2) * (0.62 + 0.38 * step_at(-0.05, 0.35, taper))
            };
            let look = vec3(x * 0.02, { let (a, b, _) = lids(n, 0.02); a * 0.52 + b * 0.48 }, 1.0).normalize();
            const IRIS: f32 = 0.45;
            for (kind, pole, rings, around, end) in [(1usize, Vec3::Z, 14usize, 40usize, 3.2f32), (0, look, 12, 40, 1.14)] {
                let (right, up) = { let r = Vec3::Y.cross(pole).normalize(); (r, pole.cross(r)) };
                let point = |i: usize, j: usize| {
                    let (r, a) = (end * i as f32 / rings as f32, j as f32 / around as f32 * TAU);
                    let far = r * IRIS;
                    let way = pole * cos(far) + (right * cos(a) + up * sin(a)) * sin(far);
                    // The clear front of an eye stands out a little.
                    let out = if kind == 0 { 1.004 + 0.060 * step_at(1.08, 0.35, r) } else { 1.0 };
                    let uv = (patch_at(kind) + vec2(cos(a), sin(a)) * r / ROUND[kind] * patch) / vec2(s_px, high_px as f32);
                    let pink = if kind == 1 { let (_, _, taper) = lids(n, way.x * x); step_at(0.16, 0.02, taper) } else { 0.0 };
                    (e + way * eye_r * out, uv, (Vec3::splat(light(way)) * Vec3::ONE.lerp(vec3(1.0, 0.62, 0.56), pink)).min(Vec3::ONE), way)
                };
                let turn = |i: usize, j: usize| {
                    let (a, b) = (point(i.max(1) - 1, j).0, point(i + 1, j).0);
                    let (l, r) = (point(i.max(1), j + around - 1).0, point(i.max(1), j + 1).0);
                    if i == 0 { pole } else { (b - a).cross(r - l).normalize_or(pole) }
                };
                for i in 0..rings { for j in 0..around {
                    for c in [[(i, j), (i + 1, j), (i + 1, j + 1)], [(i, j), (i + 1, j + 1), (i, j + 1)]] {
                        if c[0] == c[2] || i == 0 && c[2].0 == 0 { continue }
                        for (a, b) in c {
                            let (p, uv, c, _) = point(a, b % around);
                            hv.push(Vertex { p, n: turn(a, b % around), uv, c });
                            hw.push(still);
                            hon.push(if kind == 0 { Hold::Eye(n) } else { Hold::Still });
                        }
                    }
                } }
            }
        }
        // Single hairs: thin blades that end in a point, seen from both sides.
        let near = head.finder(0.006 * u.max(0.5));
        let mut hairlet = |line: &[(Vec3, f32)], wide: f32, side: Vec3, n: Vec3, c: Vec3, on: ([u32; 3], [f32; 3]), both: bool| {
            let w = w[on.0[0] as usize];
            let m = line.len() - 1;
            let edge = |i: usize, s: f32| { let t = i as f32 / m as f32; (line[i].0 + side * (wide * 0.5 * s * (1.0 - t * t)), line[i].1) };
            let mut one = |t: [(Vec3, f32); 3]| {
                let flip = (t[1].0 - t[0].0).cross(t[2].0 - t[0].0).dot(n) < 0.0;
                let t = if flip { [t[0], t[2], t[1]] } else { t };
                for t in if both { vec![t, [t[0], t[2], t[1]]] } else { vec![t] } {
                    for (p, far) in t {
                        hv.push(Vertex { p, n, uv: white, c });
                        hw.push(w);
                        hon.push(Hold::Skin(on.0, on.1, far));
                    }
                }
            };
            for i in 0..m {
                let (a, b, c, d) = (edge(i, -1.0), edge(i, 1.0), edge(i + 1, 1.0), edge(i + 1, -1.0));
                one([a, b, c]);
                if i + 1 < m { one([a, c, d]); }
            }
        };
        let mut r = Rng::new(seed, 55);
        let mm = 0.001 * hs / 0.21;
        if !k.gas_mask {
            let dark = brow_color.lerp(lin("#140d0a"), if woman { 0.75 } else { 0.5 }) / weave;
            for (n, (e, x)) in eye.into_iter().zip([1.0f32, -1.0]).enumerate() {
                let (_, a, b) = &lid_lines[n];
                for (upper, many, long) in [(true, if woman { 64 } else { 48 }, if woman { 8.2 } else { 6.0 }), (false, 30, 3.0)] {
                    for i in 0..many {
                        let t = (i as f32 + r.unit()) / many as f32;
                        let ux = a + 0.10 + (b - a - 0.13) * t;
                        let (top, low, _) = lids(n, ux);
                        let v = if upper { top + 0.03 } else { low - 0.03 };
                        let deep = (1.0 - ux * ux - v * v).max(0.02).sqrt();
                        let way = vec3(ux * x, v, deep);
                        let root = e + way * eye_r * 1.05;
                        let Some((f, s, _)) = near.nearest(&head.p, &head.tris, root) else { continue };
                        let f = head.tris[f];
                        let root: Vec3 = (0..3).map(|k| head.p[f[k] as usize] * s[k]).sum();
                        let len = long * mm * (0.55 + 0.45 * sin(PI * (0.12 + 0.80 * t))) * r.range(0.75, 1.1);
                        let fan = x * ((t - 0.35) * 1.1 + r.about(0.10));
                        let (out, end) = if upper { (vec3(fan, 0.05, 1.0).normalize(), vec3(fan * 1.1, 1.05, 0.75).normalize()) } else { (vec3(fan, -0.45, 1.0).normalize(), vec3(fan, -0.9, 0.5).normalize()) };
                        let line = [(root - out * 0.3 * mm, 0.0), (root + out * len * 0.42, 0.45), (root + out * len * 0.42 + out.lerp(end, 0.6) * len * 0.33, 0.75), (root + out * len * 0.42 + out.lerp(end, 0.6) * len * 0.33 + end * len * 0.30, 1.0)];
                        hairlet(&line, if upper { 0.42 } else { 0.24 } * mm, Vec3::X, way, dark * r.range(0.8, 1.2), (f, s), true);
                    }
                }
            }
        }
        if let Some((full, slant, arch, high)) = brows {
            let front = portrait::Front::new(head, vec2(between.x - 0.34 * hs, between.y - 0.05 * hs), vec2(between.x + 0.34 * hs, between.y + 0.30 * hs), 0.0022 * hs);
            for x in [1.0f32, -1.0] {
                for _ in 0..if k.age == Age::Child { 260 } else if woman { 380 } else { 460 } {
                    let t = r.range(-0.02, 1.02);
                    let thick = full * (0.55 + 0.9 * t * (1.0 - t) * 2.0 - 0.5 * t * t).max(0.12);
                    let off = r.about(0.72) * thick * (0.35 + 0.65 * step_at(-0.02, 0.16, t));
                    let y = high + slant * (t - 0.5) + arch * (1.0 - (t - 0.55) * (t - 0.55) * 2.4) + off;
                    let at = vec2(x * (t * 0.180 + ex - 0.073), y);
                    // Upwards beside the nose, outwards further on, both sides leaning to the middle line.
                    let way = vec2(x * (0.55 + 1.3 * t), 0.75 - 1.25 * t - 16.0 * off + r.about(0.12)).normalize();
                    let len = r.range(3.2, 5.6) * mm * (1.0 - 0.35 * t) / hs;
                    let mut line = vec![];
                    let mut on = None;
                    for i in 0..=2 {
                        let a = at + way * len * i as f32 / 2.0;
                        let Some((f, s)) = front.find(between.x + a.x * hs, between.y + a.y * hs) else { break };
                        let f = head.tris[f];
                        let (p, n) = (0..3).fold((Vec3::ZERO, Vec3::ZERO), |(p, n), k| (p + head.p[f[k] as usize] * s[k], n + head.n[f[k] as usize] * s[k]));
                        on.get_or_insert((f, s, n.normalize_or(Vec3::Z)));
                        line.push((p + n * mm * [0.0, 0.40, 0.45][i], 0.0));
                    }
                    let Some((f, s, n)) = on.filter(|_| line.len() == 3) else { continue };
                    let side = n.cross(line[2].0 - line[0].0).normalize_or(Vec3::X);
                    hairlet(&line, r.range(0.18, 0.32) * mm, side, n, brow_color.lerp(skin, 0.10) * r.range(0.75, 1.3) / weave, (f, s), false);
                }
            }
        }
    }
    let sheet_w: Vec<([u8; 4], [f32; 4])> = on_body.iter().map(|&(t, s)| bone_of(t, s)).collect();
    for i in head_tris.iter().flatten().filter(|_| !fresh).map(|&i| i as usize) {
        let uv = sheet.uv(i);
        // Few triangles of hair cut corners, so the skull below it gives way.
        let under = if k.triangles < 4000 { 0.012 * u * step_at(0.0, -0.007 * u, hair_at(sheet.p[i])) } else { 0.0 };
        hv.push(Vertex { p: sheet.p[i] - sheet.n[i] * under, n: sheet.n[i], uv: vec2(uv.x, uv.y * head_rows as f32 / high_px as f32), c: if i < uncut { Vec3::ONE } else { TWIN } });
        hw.push(sheet_w[i]);
        hfrom.push(on_body[i]);
        let p = sheet.p[i];
        let ball = eye.iter().any(|e| ((p - *e).length() - eye_r).abs() < 0.0004 * (hs / 0.21));
        let free = if ball && !k.gas_mask { skin_finder.nearest(&body.p, &lid_t, p).map_or(1.0, |f| f.2) / (hs / 0.21) } else { 0.0 };
        hstill.push(1.0 - step_at(0.0003, 0.0010, free));
        // Such a point hangs between the edges of the two lids, so that the eye closes with them.
        let lid = |way: f32| (1..14).find_map(|k| skin_finder.nearest(&body.p, &lid_t, p + Vec3::Y * way * k as f32 * 0.0007 * (hs / 0.21)).filter(|f| f.2 < 0.0008 * (hs / 0.21)).map(|(t, s, _)| ((lid_t[t], s), k as f32)));
        hlids.push(if k.faces && free > 0.0003 { lid(1.0).zip(lid(-1.0)).map(|((up, a), (low, b))| (up, low, b / (a + b))) } else { None });
    }
    // Teeth and tongue, for a mouth that opens.
    for t in &inner_t {
        if d.part(1).contains(&(t[0] as usize)) || k.gas_mask || !mouth_in { continue }
        let t = t.map(|i| i as usize);
        for i in if fresh { vec![t[0], t[1], t[2], t[0], t[2], t[1]] } else { t.to_vec() } {
            let c = if d.part(3).contains(&i) { lin("#8a3f3a") } else { lin(if rot > 0.0 { "#8f8258" } else { "#d8cfb8" }) } * if fresh { 0.45 } else { 0.7 };
            hv.push(Vertex { p: body.p[i], n: body.n[i], uv: vec2(if fresh { 0.94 } else { white.x }, white.y), c: c / weave });
            hw.push(bone_of([i as u32; 3], [1.0, 0.0, 0.0]));
            hfrom.push(([i as u32; 3], [1.0, 0.0, 0.0]));
            hon.push(Hold::Body(i as u32));
        }
    }
    // Hair and beard: skins of their own over their shapes, cut off cleanly where they come out of the head.
    let hair_e = fe;
    // A skin over the body and a shape together; what of it lies on the body, or under `over`, is cut away afterwards.
    let skin_of = |field: &Field, under: &dyn Fn(Vec3) -> f32, over: &dyn Fn(Vec3) -> f32, but: usize, keys: [(f32, f32, f32); 5], size: (usize, usize), most: usize, coarse: f32, soften: usize| {
        let f = |p: Vec3| field(p);
        let both = |p: Vec3| f(p).min(under(p));
        let soft = |p: Vec3| f(p).min(on_soft(p)).min(under(p) + 0.004 * u);
        let far = spread(keys, &both, &soft, 0.015 * u, &|_| 1.0);
        let mut sheet = Sheet::new(size.0, size.1, |a, b| land(&both, &soft, ray_to(keys, even(a), row_of(&far, b)), 0.015 * u));
        sheet.relax(2, 0.5, &|p| settle(&both, p, hair_e, 0.0));
        // Hair has no creases: it is evened out without minding its shape.
        sheet.relax(soften, 0.5, &|p| p);
        // Long hair lies on coat and collar, not in them.
        if style == Hair::Long && soften > 0 && but == hat_piece.unwrap_or(usize::MAX) {
            let worn = |p: Vec3| pieces.iter().enumerate().filter(|(i, g)| *i != but && p.cmpge(g.lo).all() && p.cmple(g.hi).all()).map(|(_, g)| (g.f)(p)).fold(1.0, f32::min);
            let lift = |p: Vec3| if q_of(p).y < -0.30 && worn(p) < 0.006 * u && f(p) < under(p) { settle(&worn, p, fe, 0.006 * u) } else { p };
            sheet.p.iter_mut().for_each(|p| *p = lift(*p));
            sheet.relax(2, 0.4, &lift);
        }
        // Below its ends there is no hair, also where the skin hangs over from them to the shoulders.
        let keep = |p: Vec3| (under(p) - f(p) - 0.0004 * u).min(over(p)).min(if waves && soften > 0 { (q_of(p).y - hair_end) * hs } else { 1.0 });
        let lost = |p: Vec3| hidden(p, 0.010 * u, but) || keep(p) <= 0.0;
        let gone: Vec<bool> = sheet.p.iter().map(|&p| lost(p)).collect();
        let mut tris = fit(&sheet, &gone, &lost, most, &|p, much| hs * much * coarse * (0.45 + 0.55 * step_at(0.0, 0.03 * hs, keep(p))) * (0.7 + 0.7 * step_at(0.2, -0.8, q_of(p).z) + 0.25 * q_of(p).x.abs()));
        sheet.trim(&mut tris, &keep, &|p| if soften > 0 { p } else { settle(&both, p, hair_e, 0.0) });
        if waves && soften > 0 { let low = between.y + hair_end * hs; sheet.p.iter_mut().for_each(|p| p.y = p.y.max(low)); }
        sheet.smooth_normals(2);
        // Where its edge stands off the body, it is closed down to it: a lock of hair has a side, a brim a rim.
        sheet.hem(&mut tris, &|p| (!(waves && soften > 0 && q_of(p).y < hair_end + 0.02) && under(p) > 0.002 * u && over(p) > 0.003 * u && !hidden(p, 0.004 * u, but)).then(|| settle(under, p, fe, -0.001 * u)));
        (sheet, tris)
    };
    let bare = |p: Vec3| on_face(p).min(s1.at(p) + 0.001 * u);
    // A hat that is no cloth is such a skin too, and hair ends a little way inside it.
    let hat_at = |p: Vec3| hat_piece.map_or(1.0, |g| (pieces[g].f)(p));
    let brimmed = hat_piece.is_some() && k.hat_style == HatStyle::Brim;
    // A brim: two rings of points above each other, from inside the crown to the edge, where it dips in front and
    // curls up at the sides. Its points are known, so it is whole with any number of triangles.
    let brim: Vec<[(Vec3, Vec3); 3]> = if brimmed {
        let (round, steps) = if k.triangles >= 4000 { (40usize, 4usize) } else if k.triangles >= 1500 { (24, 2) } else { (14, 1) };
        let (w, l, mid) = (wide / hs, long / hs, (skull - between) / hs);
        let at = |a: usize, k: usize, side: f32| {
            let (t, a) = (k as f32 / steps as f32, a as f32 / round as f32 * TAU);
            let (x, z) = (mid.x + sin(a) * (w + 0.05 + 0.26 * t), mid.z + cos(a) * (l + 0.045 + 0.255 * t));
            let y = 0.012 + 0.06 * step_at(0.35, 1.0, t) * (x.abs() * 2.0 - 0.5) + side * (0.020 - 0.010 * t);
            between + vec3(x, y + (0.20 + 0.16 * (z + 0.35)).clamp(0.08, 0.30), z) * hs
        };
        // The way out of the surface, from the points around.
        let out = |a: usize, k: usize, side: f32| {
            let (k0, k1) = (k.max(1) - 1, (k + 1).min(steps));
            let n = (at(a, k1, side) - at(a, k0, side)).cross(at(a + 1, k, side) - at(a + round - 1, k, side)).normalize_or(Vec3::Y);
            n * n.y.signum() * side
        };
        let mut t = vec![];
        for a in 0..round {
            for side in [1.0f32, -1.0] {
                for k in 0..steps {
                    let c = [(a, k), (a, k + 1), (a + 1, k + 1), (a + 1, k)].map(|(a, k)| (at(a, k, side), out(a, k, side)));
                    for f in [[c[0], c[1], c[2]], [c[0], c[2], c[3]]] { t.push(if (f[1].0 - f[0].0).cross(f[2].0 - f[0].0).y * side > 0.0 { f } else { [f[0], f[2], f[1]] }); }
                }
            }
            // The rim.
            let c = [(a, 1.0), (a, -1.0), (a + 1, -1.0), (a + 1, 1.0)].map(|(a, side)| { let p = at(a, steps, side); (p, ((p - skull) * vec3(1.0, 0.0, 1.0)).normalize_or(Vec3::Z)) });
            for f in [[c[0], c[1], c[2]], [c[0], c[2], c[3]]] { t.push(if (f[1].0 - f[0].0).cross(f[2].0 - f[0].0).dot(f[0].1) > 0.0 { f } else { [f[0], f[2], f[1]] }); }
        }
        t
    } else { vec![] };
    let hat_skin = hat_piece.map(|g| {
        let keys = [(0.0f32, 90.0f32, 0.0f32), (0.35, 10.0, 0.0), (0.60, -35.0, 0.0), (0.85, -35.0, 0.25 * hs), (1.0, -35.0, 0.45 * hs)];
        skin_of(&pieces[g].f, &|p| bare(p).min(hair_at(p)), &|_| 1.0, g, keys, if k.triangles >= 4000 { (128, 64) } else { (64, 48) }, (all * if brimmed { 0.07 } else { 0.10 }) as usize, 0.045, 2)
    });
    let hair_skin = hair_field.as_ref().map(|f| {
        let end = if waves { if style == Hair::Long { 1.10 } else { 0.80 } } else { 0.50 } * hs;
        let keys = [(0.0f32, 90.0f32, 0.0f32), (0.30, 20.0, 0.0), (0.50, -25.0, 0.0), (0.75, -25.0, end * 0.5), (1.0, -25.0, end)];
        (skin_of(f, &bare, &|p| hat_at(p) + 0.004 * u, hat_piece.unwrap_or(usize::MAX), keys, if k.triangles >= 18000 { (224, 128) } else if k.triangles >= 4000 { (128, 80) } else { (64, 48) }, (all * if waves { 0.16 } else { 0.12 } * if !fresh && all >= 2000.0 { 0.48 } else { 1.0 }) as usize, 0.05, if waves { 8 } else { 2 }), if waves { Hang::Skin(12) } else { Hang::Bone(hb) }, Vec3::ONE)
    });
    let beard_skin = beard_field.as_ref().map(|f| {
        let keys = [(0.0f32, 90.0f32, 0.0f32), (0.08, 0.0, 0.0), (0.30, -30.0, 0.0), (0.85, -30.0, 0.5 * hs), (1.0, -30.0, 0.62 * hs)];
        (skin_of(f, &bare, &|_| 1.0, usize::MAX, keys, if k.triangles >= 18000 { (176, 112) } else { (96, 64) }, (all * 0.06) as usize, 0.035, 1), Hang::Bone(hb), Vec3::splat(0.9))
    });
    let mut strands = Rng::new(seed, 56);
    // Single hairs of the head: a mesh of their own, because no face moves them and their shadows are not worth it.
    let mut loose: (Vec<Vertex>, Vec<([u8; 4], [f32; 4])>) = Default::default();
    let still_head = four(&{ let mut w = [0.0f32; 64]; w[to_bone[hb]] = 1.0; w }[..count]);
    let locked = fresh || k.triangles >= 2000;
    // Whole locks lie over the smooth shape, which is only the dark between them. Those of a beard go along with the chin.
    let mut locks: [(Vec<Vertex>, Vec<([u8; 4], [f32; 4])>, Vec<Hold>); 2] = Default::default();
    let mut which = if hair_skin.is_some() { 0 } else { 1 };
    let ride = live.as_ref().map(|h| h.finder(0.02 * u));
    let mut head_used = if fresh { 0 } else { hv.len() / 3 } + hat_skin.as_ref().map_or(0, |h| h.1.len()) + brim.len();
    for ((sheet, tris), hang, tint) in hair_skin.into_iter().chain(beard_skin) {
        let mut hung = vec![0.0f32; sheet.p.len() * count];
        match hang {
            Hang::Bone(b) => (0..sheet.p.len()).for_each(|i| hung[i * count + b] = 1.0),
            _ => {
                for (i, p) in sheet.p.iter().enumerate() {
                    let t = skin_t[near.tri(*p)];
                    let s = shares(*p, t.map(|i| body.p[i as usize]));
                    for (v, s) in t.into_iter().zip(s) {
                        (0..4).for_each(|j| hung[i * count + to_bone[d.joints[v as usize][j] as usize]] += s * d.weights[v as usize][j]);
                    }
                }
                // Hair swings as one: every point takes after its neighbours.
                for _ in 0..10 {
                    let old = hung.clone();
                    for r in 1..sheet.rows {
                        for c in 0..sheet.cols {
                            let (i, near) = (sheet.id(c, r), [sheet.id((c + sheet.cols - 1) % sheet.cols, r), sheet.id(c + 1, r), sheet.id(c, r - 1), sheet.id(c, r + 1)]);
                            for b in 0..count { hung[i * count + b] = old[i * count + b] * 0.4 + near.iter().map(|v| old[v * count + b]).sum::<f32>() * 0.15; }
                        }
                    }
                    for r in 0..=sheet.rows { let (a, b) = (sheet.id(0, r), sheet.id(sheet.cols, r)); for k in 0..count { hung[b * count + k] = hung[a * count + k]; } }
                }
                for i in 0..sheet.p.len() { let l = sheet.like(i); if l != i { for k in 0..count { hung[i * count + k] = hung[l * count + k]; } } }
            }
        }
        let cap_from = hv.len();
        // On the shoulders there are only locks.
        let brow_free = |t: &[u32; 3]| locked && which == 0 && hat_piece.is_some() && !hood && t.iter().all(|&i| under_hat(q_of(sheet.p[i as usize])) > 0.95)
            || fresh && which == 0 && waves && t.iter().all(|&i| { let q = q_of(sheet.p[i as usize]); q.y < -0.40 && q.z > -0.34 });
        for i in tris.iter().filter(|t| !brow_free(t) && !(fresh && which == 1 && t.iter().all(|&i| q_of(sheet.p[i as usize]).y > -0.27)) && !(locked && which == 0 && waves && t.iter().all(|&i| q_of(sheet.p[i as usize]).y < if fresh { -0.46 } else if k.triangles >= 8000 { -0.74 } else { -9.0 }))).flatten().map(|&i| i as usize) {
            let uv = sheet.uv(i);
            let (sunk, tint) = if locked && (style != Hair::Rows || which == 1) {
                let (p, q) = (sheet.p[i], q_of(sheet.p[i]));
                // Over the forehead it goes back to the skin, or its edge is seen as that of a cap.
                let most = if tight_curls && which == 0 { 0.0035 } else { 0.0075 } + if fresh && which == 0 && !tight_curls && !hood { 0.022 * step_at(-0.20, 0.0, q.z) * step_at(0.10, 0.16, q.y) * step_at(0.42, 0.34, q.y) } else { 0.0 }
                    + if which == 1 { 0.02 * step_at(-0.30, -0.18, q.y) } else { 0.0 }
                    + if which == 0 && matches!(style, Hair::Side | Hair::Waves | Hair::Long) { 0.008 * bump(q.x, -0.11, 0.07) * step_at(0.28, 0.36, q.y) * step_at(-0.55, -0.45, q.z) } else { 0.0 };
                // A headscarf shows so little of it that it stays a whole, or the skin comes through in pieces.
                let most = if hood && which == 0 { if fresh { 0.003 } else { 0.0 } } else { most };
                let sunk = (if which == 0 { scalp.at(p) } else { face_at.at(p) } - 0.0004 * u).clamp(0.0, most * u);
                let sunk = if which == 0 { let k = under_hat(q); sunk + ((scalp.at(p) + 0.002 * u).clamp(0.0, 0.05 * u) - sunk) * step_at(0.0, 0.5, k) } else { sunk };
                // Below the cloth it goes into the head: cloth of few triangles cuts its corners there.
                let sunk = if hood && which == 0 && hidden(p, 0.002 * u, usize::MAX) { (scalp.at(p) + 0.003 * u).max(sunk) } else { sunk };
                (if !hood && hidden(p - sheet.n[i] * sunk, 0.0, hat_piece.unwrap_or(usize::MAX)) || which == 0 && q.y < -0.6 { 0.0 } else { sunk }, tint * (0.45 + 0.6 * hair.element_sum() / 3.0).min(0.72))
            } else { (0.0, tint) };
            hv.push(Vertex { p: sheet.p[i] - sheet.n[i] * sunk, n: sheet.n[i], uv: vec2(uv.x * if tight_curls { 1.0 } else { 2.0 }, strip + (1.0 - strip) * if tight_curls { 0.06 + 0.88 * uv.y } else { 0.30 + 0.60 * uv.y }), c: tint });
            hw.push(four(&hung[i * count..(i + 1) * count]));
            // A beard goes along with the chin.
            hon.push(if which == 1 { live.as_ref().zip(ride.as_ref()).and_then(|(h, f)| f.nearest(&h.p, &h.tris, sheet.p[i]).map(|(t, s, _)| Hold::Skin(h.tris[t], s, 0.0))).unwrap_or(Hold::Still) } else { Hold::Still });
        }
        // Between long hair and neck one looks at its inside.
        if fresh && which == 0 && waves {
            for t in (cap_from..hv.len()).step_by(3).filter(|t| (0..3).any(|k| q_of(hv[t + k].p).y < 0.05)).collect::<Vec<_>>() {
                for i in [t, t + 2, t + 1] { let v = hv[i]; hv.push(Vertex { c: v.c * 0.7, ..v }); hw.push(hw[i]); hon.push(hon[i]); }
            }
        }
        if fresh {
            // Single strands over the smooth shape, which run on beyond its edge, so that hair ends in hairs.
            let bearded = which == 1;
            let field = if bearded { &beard_field } else { &hair_field };
            let at_hair = |p: Vec3| field.as_ref().map_or(1.0, |f| f(p));
            let areas: Vec<f32> = tris.iter().scan(0.0, |sum, t| { let [a, b, c] = t.map(|i| sheet.p[i as usize]); *sum += (b - a).cross(c - a).length(); Some(*sum) }).collect();
            let total = areas.last().copied().unwrap_or(0.0);
            let (many, long, steps) = if bearded { (260, 0.016, 3) } else if tight_curls || hood { (0, 0.0, 1) } else if waves { (420, 0.060, 5) } else { (420, 0.028, 4) };
            let flow = Noise { cell: vec2(1.0, 1.0), seed: seed + 58, octaves: 2, wrap: 6 };
            let on_mouth = |p: Vec3| { let q = q_of(p); q.z > 0.0 && q.x > lip_ends.0 - 0.004 && q.x < lip_ends.1 + 0.004 && q.y < rim_at(0, q.x) + 0.004 && q.y > rim_at(1, q.x) - 0.004 };
            for one in 0..if tris.is_empty() { 0 } else { many * 2 } {
                let want = strands.unit() * total;
                let t = tris[areas.partition_point(|a| *a < want).min(tris.len() - 1)].map(|i| i as usize);
                let (mut a, mut b) = (strands.unit(), strands.unit());
                if a + b > 1.0 { (a, b) = (1.0 - a, 1.0 - b); }
                let uvs = t.map(|i| sheet.uv(i));
                if (uvs[0].x - uvs[1].x).abs().max((uvs[0].x - uvs[2].x).abs()) > 0.5 { continue }
                let start = uvs[0] + (uvs[1] - uvs[0]) * a + (uvs[2] - uvs[0]) * b;
                // Every other one stands at the edge, where hair is seen to end.
                let e = 0.013 * u;
                let edge_near = || { let (p, n) = sheet.at(start.x, start.y); let side = n.cross(Vec3::Y).normalize_or(Vec3::X); let up = side.cross(n); [side, -side, -up, (side - up).normalize(), (-side - up).normalize()].iter().any(|w| at_hair(p + *w * e - n * 0.002 * u) > 0.0008 * u) };
                if one % 2 == 0 && !edge_near() { continue }
                let len = long * u * strands.range(0.6, 1.3);
                let bend = strands.about(0.07) + (flow.at(start.x * 6.0, start.y * 3.0) - 0.5) * 0.7;
                let lift = strands.range(0.0003, 0.0014) * u;
                let (mut at, mut line, mut over) = (start, vec![], 0.0);
                for i in 0..=steps {
                    let (p, n) = sheet.at(at.x, at.y);
                    let k = i as f32 / steps as f32;
                    if hat_at(p) < 0.003 * u || !bearded && under_hat(q_of(p)) > 0.1 || hidden(p + n * 0.002 * u, 0.0, hat_piece.unwrap_or(usize::MAX)) { break }
                    if line.last().is_some_and(|l: &(Vec3, Vec3)| l.0.distance(p) > 2.2 * len / steps as f32 || l.1.dot(n) < 0.5) || !bearded && waves && q_of(p).y < hair_end + 0.012 { break }
                    if on_mouth(p) { break }
                    if at_hair(p) > 0.002 * u { over += 1.0; if over > if bearded { 1.0 } else { 1.5 } { break } }
                    line.push((p + n * (lift * (0.15 + 0.85 * sin(PI * (0.15 + 0.6 * k))) + if bearded { 0.0035 * u * k * k } else { 0.0 }), n));
                    // The way down over the shape, measured in metres.
                    let e = 1.0 / sheet.rows as f32;
                    let (down, right) = (sheet.at(at.x, (at.y + e).min(1.0)).0.distance(p).max(1e-4), sheet.at(at.x + e, at.y).0.distance(p).max(1e-4));
                    let go = len / steps as f32;
                    at += vec2(sin(bend * (0.6 + k)) * go / right * e, cos(bend * (0.6 + k)) * go / down * e);
                    if at.y >= 0.999 { break }
                }
                if line.len() < 3 { continue }
                let m = line.len() - 1;
                let wide = strands.range(0.0005, 0.0012) * u * if waves { 1.4 } else { 1.0 };
                let shadey = tint * strands.range(0.78, 1.0);
                let on = if bearded { live.as_ref().zip(ride.as_ref()).and_then(|(h, f)| f.nearest(&h.p, &h.tris, line[0].0).map(|(t, s, _)| Hold::Skin(h.tris[t], s, 0.0))).unwrap_or(Hold::Still) } else { Hold::Still };
                let w = four(&hung[t[0] * count..(t[0] + 1) * count]);
                let v0 = strip + (1.0 - strip) * strands.range(0.1, 0.5);
                let edge = |i: usize, s: f32| {
                    let way = line[(i + 1).min(m)].0 - line[i.max(1) - 1].0;
                    let side = line[i].1.cross(way).normalize_or(Vec3::X);
                    let k = i as f32 / m as f32;
                    (line[i].0 + side * wide * 0.5 * s * (1.0 - 0.9 * k * k) * (0.45 + 0.55 * (k * 4.0).min(1.0)), (line[i].1 + side * 0.45 * s).normalize_or(line[i].1), vec2(start.x * 2.0 + 0.002 * s, v0 + (1.0 - strip) * 0.4 * k))
                };
                for i in 0..m {
                    let (a, b, c, d) = (edge(i, -1.0), edge(i, 1.0), edge(i + 1, 1.0), edge(i + 1, -1.0));
                    for t in [[a, b, c], [a, c, d]] {
                        let flip = (t[1].0 - t[0].0).cross(t[2].0 - t[0].0).dot(line[i].1) < 0.0;
                        for (p, n, uv) in if flip { [t[0], t[2], t[1]] } else { t } {
                            let v = Vertex { p, n, uv, c: shadey };
                            if bearded {
                                hv.push(v);
                                hw.push(w);
                                hon.push(on);
                            } else {
                                loose.0.push(v);
                                loose.1.push(w);
                            }
                        }
                    }
                }
            }
        }
        if locked && !tris.is_empty() && !(which == 0 && (style == Hair::Rows || hood && !fresh)) {
            let bearded = which == 1;
            let field = if bearded { &beard_field } else { &hair_field };
            let cut = if bearded { if beard == Beard::Full { cut_hair::Cut::Beard } else { cut_hair::Cut::Moustache } } else {
                match style { _ if hood => cut_hair::Cut::Parted, Hair::Short => cut_hair::Cut::Short, Hair::Side => cut_hair::Cut::Side, Hair::Waves => cut_hair::Cut::Waves, Hair::Long => cut_hair::Cut::Long, Hair::Bun => cut_hair::Cut::Bun, Hair::Coils => cut_hair::Cut::Coils, Hair::Curls => cut_hair::Cut::Curls, _ => cut_hair::Cut::Thin }
            };
            let areas: Vec<f32> = tris.iter().scan(0.0, |sum, t| { let [a, b, c] = t.map(|i| sheet.p[i as usize]); *sum += (b - a).cross(c - a).length() * 0.5; Some(*sum) }).collect();
            let total = areas.last().copied().unwrap_or(0.0);
            let large = if fresh { 1.0 } else if k.triangles >= 8000 { 1.9 } else { 3.0 };
            let mut left = (total / (0.005 * u * 0.005 * u) * 4.0 / (large * large)) as usize;
            let mut dice = Rng::new(seed, 59 + which as u32);
            let mut places = || {
                left = left.checked_sub(1)?;
                let want = dice.unit() * total;
                let t = tris[areas.partition_point(|a| *a < want).min(tris.len() - 1)].map(|i| i as usize);
                let (mut a, mut b) = (dice.unit(), dice.unit());
                if a + b > 1.0 { (a, b) = (1.0 - a, 1.0 - b); }
                let mix = |v: &[Vec3]| v[t[0]] * (1.0 - a - b) + v[t[1]] * a + v[t[2]] * b;
                Some((mix(&sheet.p), mix(&sheet.n).normalize_or(Vec3::Y)))
            };
            let on_lips = |p: Vec3| { let q = q_of(p); bearded && q.z > 0.0 && q.x > lip_ends.0 && q.x < lip_ends.1 && q.y < rim_at(0, q.x) + 0.002 && q.y > rim_at(1, q.x) - 0.002 };
            let ground = cut_hair::Ground {
                hair: &|p| field.as_ref().map_or(1.0, |f| f(p)),
                head: &|p| if bearded { face_at.at(p) } else { face_at.at(p).min(s1.at(p)) },
                // Locks may begin below a hat, where nobody sees it.
                over: &|p| hat_at(p) < -0.010 * u || !bearded && under_hat(q_of(p)) > 0.5 || on_lips(p) || hidden(p, if hood { 0.010 * u } else { 0.0 }, hat_piece.unwrap_or(usize::MAX)),
                cloth: &|p| pieces.iter().enumerate().filter(|(i, g)| Some(*i) != hat_piece && p.cmpge(g.lo).all() && p.cmple(g.hi).all()).map(|(_, g)| (g.f)(p)).fold(1.0, f32::min),
                to_head: &q_of, u, part: parting, end: if !bearded && waves { hair_end } else { -9.0 },
                knot: vec3(0.0, 0.08, (skull.z - between.z - long) / hs - 0.10),
            };
            let near_by = 0.015 * u;
            let cell = |p: Vec3| (p / near_by).floor().to_array().map(|v| v as i32);
            let mut there: std::collections::HashMap<[i32; 3], Vec<usize>> = Default::default();
            for (i, p) in sheet.p.iter().enumerate() { there.entry(cell(*p)).or_default().push(i); }
            // Along the parting one sees the scalp.
            if fresh && !bearded && matches!(style, Hair::Side | Hair::Waves | Hair::Long) && !hidden(skull + Vec3::Y * 0.5 * hs, 0.0, hat_piece.unwrap_or(usize::MAX)) && hat_piece.is_none() {
                let place = |z: f32| {
                    let x = between.x + (-0.11 + 0.010 * sin(z * 9.0 + seed as f32)) * hs;
                    let mut p = vec3(x, between.y + 0.9 * hs, between.z + z * hs);
                    for _ in 0..60 { let far = face_at.at(p).min(s1.at(p)); p.y -= far.clamp(-0.01 * u, 0.02 * u); }
                    p
                };
                let row: Vec<(Vec3, f32)> = (0..=22).map(|i| { let k = i as f32 / 22.0; let z = -0.02 - 0.50 * k; (place(z), sin(PI * k.clamp(0.04, 1.0)).max(0.0) * 0.0030 * u) }).filter(|(p, _)| q_of(*p).y > hair_low(*p) + 0.01).collect();
                let lit = lin("#ffffff") * skin.lerp(hair, 0.45) * 0.62 / weave / 0.98;
                for w in row.windows(2) {
                    let c = [(0usize, -1.0f32), (0, 1.0), (1, 1.0), (1, -1.0)].map(|(i, s)| w[i].0 + Vec3::X * w[i].1 * s + Vec3::Y * 0.0042 * u);
                    for t in [[0, 1, 2], [0, 2, 3]] {
                        let up = (c[t[1]] - c[t[0]]).cross(c[t[2]] - c[t[0]]).y > 0.0;
                        for i in if up { t } else { [t[0], t[2], t[1]] } {
                            hv.push(Vertex { p: c[i], n: (c[i] - skull).normalize_or(Vec3::Y), uv: white, c: lit });
                            hw.push(still_head);
                            hon.push(Hold::Still);
                        }
                    }
                }
            }
            let most = if fresh { usize::MAX } else { k.triangles as usize / if bearded { 20 } else { 9 } };
            // Curls stand up. A corner of one that comes out through the side of a hat: the hat lies between it and the head.
            let through = |p: Vec3| which == 0 && matches!(style, Hair::Coils | Hair::Curls) && hat_piece.is_some() && hat_at(p) > -0.001 * u && {
                let inward = vec3(skull.x - p.x, 0.0, skull.z - p.z).normalize_or(Vec3::Z);
                (1..=4).any(|i| hat_at(p + inward * i as f32 * 0.006 * u) < -0.001 * u)
            };
            let mut used = 0;
            for lock in cut_hair::locks(cut, &ground, &mut places, large, seed + which as u32) {
                if lock.tris.iter().flatten().any(|c| through(c.p)) { continue }
                used += lock.tris.len();
                if used > most { break }
                if !fresh { head_used += lock.tris.len(); }
                let on = if bearded { live.as_ref().zip(ride.as_ref()).and_then(|(h, f)| f.nearest(&h.p, &h.tris, lock.tris[0][0].p).map(|(t, s, _)| Hold::Skin(h.tris[t], s, 0.0))).unwrap_or(Hold::Still) } else { Hold::Still };
                let mut last = 0;
                for mut c in lock.tris.into_iter().flatten() {
                    // Close below a hat it is darker.
                    if fresh && hatted && !bearded { c.shade *= 0.5 + 0.5 * step_at(-0.004 * u, 0.034 * u, hat_at(c.p)); }
                    if matches!(hang, Hang::Skin(_)) {
                        let at = cell(c.p);
                        last = (0..27).filter_map(|i| there.get(&[at[0] + i % 3 - 1, at[1] + i / 3 % 3 - 1, at[2] + i / 9 - 1])).flatten().copied().min_by(|&a, &b| sheet.p[a].distance_squared(c.p).total_cmp(&sheet.p[b].distance_squared(c.p))).unwrap_or(last);
                    }
                    if !fresh {
                        hv.push(Vertex { p: c.p, n: c.n, uv: vec2(0.5, strip + (1.0 - strip) * 0.6), c: tint * c.shade });
                        hw.push(four(&hung[last * count..(last + 1) * count]));
                        hon.push(on);
                        continue;
                    }
                    locks[which].0.push(Vertex { p: c.p, n: c.n, uv: c.uv, c: tint * c.shade });
                    locks[which].1.push(four(&hung[last * count..(last + 1) * count]));
                    locks[which].2.push(on);
                }
            }
        }
        which += 1;
        head_used += tris.len();
    }
    hfrom.resize(hv.len(), none);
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

    // Round glasses: two rims, a bridge, and arms that end at the ears. The lenses are left out, as nobody sees them.
    if let Some(color) = k.glasses.as_deref().filter(|_| !k.gas_mask) {
        let color = lin(color);
        let few = k.triangles < 1500;
        let (around, sides, thick) = if few { (8, 3, 0.013) } else { (20, 5, 0.0095) };
        // The skin that is farthest forward beside an eye, and the widest place of the head at the height of the eyes.
        let skin = |keep: &dyn Fn(Vec3) -> bool| part.clone().map(|i| q_of(body.p[i])).filter(|q| keep(*q)).collect::<Vec<_>>();
        let reach = 0.112;
        let mut tube = |line: &[Vec3], closed: bool| {
            let first = ps.len() as u32;
            let n = line.len();
            for i in 0..n {
                let (a, b) = if closed { (line[(i + n - 1) % n], line[(i + 1) % n]) } else { (line[i.saturating_sub(1)], line[(i + 1).min(n - 1)]) };
                let way = (b - a).normalize_or(Vec3::X);
                let side = way.cross(if way.z.abs() > 0.8 { Vec3::Y } else { Vec3::Z }).normalize_or(Vec3::Y);
                let up = way.cross(side);
                for s in 0..sides {
                    let t = s as f32 / sides as f32 * TAU;
                    let out = side * cos(t) + up * sin(t);
                    ps.push(between + (line[i] + out * thick) * hs);
                    ns.push(out);
                    cs.push(color * (0.75 + 0.25 * out.y));
                    care.push(40.0);
                    ws.push(([to_bone[hb] as u8, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
                    from_skin.push(u32::MAX);
                }
            }
            for i in 0..if closed { n } else { n - 1 } {
                for s in 0..sides {
                    let v = |i: usize, s: usize| first + (i % n * sides + s % sides) as u32;
                    tris.extend([[v(i, s), v(i, s + 1), v(i + 1, s + 1)], [v(i, s), v(i + 1, s + 1), v(i + 1, s)]]);
                }
            }
        };
        let mut inner = [Vec3::ZERO; 2];
        for (n, e) in eye.iter().enumerate() {
            let q = q_of(*e);
            let x = q.x.signum();
            let at = vec3(q.x * 1.02, q.y - 0.015, 0.0);
            // A cheek is farther forward than a temple, so the rim leans back a little to the side.
            let front = |to: f32| skin(&|p| (p.x - (at.x + x * to)).abs() < 0.05 && (p.y - at.y).abs() < reach && p.z > 0.0).iter().fold(q.z, |a, p| a.max(p.z));
            let z = front(0.0).max(front(0.06)) + 0.035;
            let lean = 0.28;
            let rim = |t: f32| { let (dx, dy) = (cos(t) * reach, sin(t) * reach * 0.96); at + vec3(dx, dy, z - lean * (dx * x + 0.02)) };
            tube(&(0..around).map(|i| rim(i as f32 / around as f32 * TAU)).collect::<Vec<_>>(), true);
            inner[n] = rim(if x > 0.0 { PI - 0.45 } else { 0.45 });
            let hinge = rim(if x > 0.0 { 0.35 } else { PI - 0.35 });
            let side = |z: f32| skin(&|p| p.x * x > 0.0 && (p.z - z).abs() < 0.07 && (p.y - hinge.y).abs() < 0.05).iter().fold(hinge.x.abs(), |a, p| a.max(p.x.abs())) + 0.012;
            let ear = -0.40;
            tube(&(0..=5).map(|i| { let z = hinge.z + (ear - hinge.z) * i as f32 / 5.0; vec3(x * if i == 0 { hinge.x.abs() } else { side(z).min(0.35) }, hinge.y, z) }).collect::<Vec<_>>(), false);
        }
        let over = (inner[0] + inner[1]) * 0.5;
        let nose = skin(&|p| p.x.abs() < 0.03 && (p.y - over.y).abs() < 0.05).iter().fold(over.z, |a, p| a.max(p.z + 0.012));
        tube(&[inner[0], vec3(0.0, over.y + 0.02, nose), inner[1]], false);
    }

    // Clothes.
    for (g, piece) in pieces.iter().enumerate() {
        if hat_piece == Some(g) { continue }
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
        // Cloth spans the hollows of the trunk, so there its edges look to the front or the back, whatever the body below does.
        let trunk = |p: Vec3| if p.y > waist - 0.1 * u && p.y < neck.y && p.x.abs() < edge + 0.02 * u { ((p.z - chest.z) / (0.06 * u)).clamp(-1.0, 1.0) } else { 0.0 };
        let mut normals: Vec<Vec3> = points.iter().zip(&edges).map(|(&p, e)| match e {
            Some([a, b]) => { let w = away(p).normalize_or(Vec3::Y) + Vec3::Z * 2.0 * trunk(p); let good = |n: &Vec3| n.dot(w) + 0.6 * n.y; if good(a) > good(b) { *a } else { *b } }
            None => normal(p),
        }).collect();
        // Right beside such an edge the shape already turns into the cut; the cloth does not.
        for i in 0..points.len() {
            let t = trunk(points[i]);
            if edges[i].is_none() && normals[i].z * t < 0.45 * t.abs() && next[i].iter().any(|v| *v != u32::MAX && edges[*v as usize].is_some()) {
                normals[i] = (normals[i] + Vec3::Z * 1.5 * t).normalize_or(normals[i]);
            }
        }
        for _ in 0..if piece.step > hair_step { 5 } else if piece.step < 0.4 * step { 14 } else { 3 } {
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
        // The arm holes of a waistcoat are cut clean: teeth in them show against a light sleeve.
        for _ in 0..if g == vest_piece { 12 } else { 0 } {
            let old = points.clone();
            for i in (0..old.len()).filter(|&i| edges[i].is_some()) {
                let on: Vec<Vec3> = next[i].iter().filter(|v| **v != u32::MAX && edges[**v as usize].is_some()).map(|v| old[*v as usize]).collect();
                if on.len() == 2 { points[i] = old[i] * 0.5 + (on[0] + on[1]) * 0.25; }
            }
        }
        // What is left of a shirt below it lies deeper the further in it is, or a corner that sticks out comes through.
        if g == shirt_piece && waistcoat {
            for p in &mut points { *p -= slope(&piece.f, *p, 0.004 * u) * 0.012 * u * step_at(0.001 * u, 0.014 * u, in_vest(*p)); }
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
                // Below the armpit an arm does not pull the cloth of the trunk along, or it hangs like a tent from the elbow and
                // what is worn below comes through. One rule for all that is worn there, so that they stay on each other.
                let chest_bone = to_bone[d.bone("UpperChest")];
                let side = edge.max(torso) + if has_jacket { 0.030 } else { 0.012 } * u;
                for (i, p) in points.iter().enumerate() {
                    let much = step_at(0.03 * u, -0.03 * u, p.x.abs() - side) * step_at(pit + 0.05 * u, pit - 0.04 * u, p.y);
                    if much == 0.0 { continue }
                    let own = &mut hung[i * count..(i + 1) * count];
                    let taken: f32 = (0..count).filter(|&j| on_arm[j]).map(|j| { let w = own[j] * much; own[j] -= w; w }).sum();
                    own[chest_bone] += taken;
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
                        // The sides go with their own thigh: cloth then lies outside the legs of somebody sitting or astride.
                        let side = step_at(0.07 * u, 0.17 * u, p.x.abs()) * step_at(hips.y, hips.y - 0.14 * u, p.y);
                        let thigh = thigh + (0.92 - thigh).max(0.0) * side;
                        // Beside and behind it goes with the shin as well, or a leg that swings back comes out through the cloth.
                        let shin = (0.45 * step_at(knee + 0.02 * u, ankle, p.y)).max(0.7 * side.max(0.8 * (1.0 - front)) * step_at(knee + 0.05 * u, knee - 0.07 * u, p.y));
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
        let under: Vec<bool> = points.iter().map(|&p| if g == shirt_piece && waistcoat {
            // Not up to the edge of the waistcoat: fewer triangles would leave a gap there.
            in_vest(p) > if k.triangles >= 10000 { 0.016 } else { 0.025 } * u && below(p, 0.003 * u, g, &bands)
        } else { well_under(p, 0.003 * u, g)
            // A shirt ends right under a waistcoat and inside a sleeve: a bent back or arm would push it through.
            // Of a waistcoat below a jacket one only sees what the open front shows.
            || g == vest_piece && has_jacket && [-0.02, 0.02].iter().all(|x| below(along_cloth(p, *x, 0.0, g), 0.003 * u, g, &bands))
            || g == shirt_piece && has_jacket && [(-0.03, 0.0), (0.0, 0.0), (0.03, 0.0)].iter().all(|&(x, y)| below(along_cloth(p, x, y, g), 0.003 * u, g, &bands)) }).collect();
        for (i, &p) in points.iter().enumerate() {
            let n = normals[i];
            let mut c = piece.color * (piece.paint)(p) * (0.94 + 0.12 * fine.at(p.x + p.z + 7.0, p.y + 7.0));
            if cloth { c = bloody(p, dirty(p, c, k.dirt)); }
            ps.push(p);
            ns.push(n);
            cs.push(if under[i] { c * 0.6 } else if matches!(piece.hang, Hang::Bone(_)) || p.y > chin { c * (0.6 + 0.4 * shade(p, n)) } else { c * (0.30 + 0.70 * shade(p, n)) });
            care.push(if p.y > chin { if rough { 0.7 } else { 1.6 } } else { 1.0 } * if edges[i].is_some() && !far_off { if g == vest_piece { 5.0 } else { 3.0 } } else { 1.0 });
            let mut w = four(&hung[i * count..(i + 1) * count]);
            if matches!(piece.hang, Hang::Skirt) && p.y < hips.y + 0.15 * u {
                // What hangs behind has bones of its own, so that a move can spread it over the back of a horse. It
                // begins above the seat, where a saddle is high.
                let back = step_at(0.10 * u, -0.08 * u, p.z - hips.z);
                let over = back * step_at(hips.y + 0.15 * u, hips.y + 0.02 * u, p.y);
                w = lay_behind(w, ["Hips", "LeftUpperLeg", "RightUpperLeg"].map(|n| to_bone[d.bone(n)]), count, [over, back, step_at(hips.y - 0.03 * u, hips.y - 0.20 * u, p.y)]);
            }
            ws.push(w);
            from_skin.push(u32::MAX);
        }
        tris.extend(net::cut(&points, &quads).into_iter().filter(|t| !t.iter().all(|&i| under[i as usize])).map(|t| t.map(|i| i + first)));
    }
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
    simplify(&ps, &cs, &care, &mut tris, k.triangles.saturating_sub(head_used + hand_tris.len()).max(k.triangles / 3));
    let first_hand = ps.len() as u32;
    for (p, n, c, w) in hands {
        ps.push(p);
        ns.push(n);
        cs.push(c);
        ws.push(w);
        from_skin.push(u32::MAX);
    }
    tris.extend(hand_tris.iter().map(|t| t.map(|i| i + first_hand)));
    if let (Some(g), Some((sheet, hat_tris))) = (hat_piece, &hat_skin) {
        let first = ps.len() as u32;
        for (&p, &n) in sheet.p.iter().zip(&sheet.n) {
            ps.push(p);
            ns.push(n);
            cs.push(pieces[g].color * (pieces[g].paint)(p) * (0.94 + 0.12 * fine.at(p.x + p.z + 7.0, p.y + 7.0)) * (0.6 + 0.4 * shade(p, n)));
            ws.push(([to_bone[hb] as u8, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
            from_skin.push(u32::MAX);
        }
        tris.extend(hat_tris.iter().map(|t| t.map(|i| i + first)));
        for t in &brim {
            let first = ps.len() as u32;
            for &(p, n) in t {
                ps.push(p);
                ns.push(n);
                cs.push(pieces[g].color * (0.94 + 0.12 * fine.at(p.x + p.z + 7.0, p.y + 7.0)) * (0.6 + 0.4 * shade(p, n)));
                ws.push(([to_bone[hb] as u8, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
                from_skin.push(u32::MAX);
            }
            tris.push([first, first + 1, first + 2]);
        }
    }

    // Writing it down.
    let mut mesh = Mesh::default();
    let (mut joints, mut weights, mut ids) = (vec![], vec![], vec![]);
    let kept: Vec<usize> = (0..count).filter(|&i| to_bone[i] == i).collect();
    let short = |b: u8| if b as usize >= count { kept.len() + b as usize - count } else { kept.iter().position(|&k| k == b as usize).unwrap_or(0) } as u8;
    for i in tris.iter().flatten().map(|&i| i as usize) {
        let p = ps[i];
        mesh.v.push(Vertex { p, n: ns[i], uv: vec2(p.x + p.z, p.y), c: cs[i] });
        joints.push(ws[i].0.map(short));
        weights.push(ws[i].1);
        ids.push(from_skin[i]);
    }
    let (mut faces, mut bends) = (vec![], vec![]);
    let mut beard_moves: (Vec<(String, Vec<Vec3>)>, Vec<Vec<Vec3>>) = Default::default();
    if let Some(head) = &live {
        let moved = |name: &str| {
            let mut all = vec![Vec3::ZERO; body.p.len()];
            d.shape(&format!("face:{name}"), |i, m| if i < all.len() { all[i] = m * (hs / 0.23) });
            all
        };
        for m in portrait::moves(head, &hv, &hon, &moved, eye, eye_r) {
            faces.push((m.name.to_string(), m.p));
            bends.push(m.n);
        }
        if !locks[1].0.is_empty() {
            for m in portrait::moves(head, &locks[1].0, &locks[1].2, &moved, eye, eye_r) {
                beard_moves.0.push((m.name.to_string(), m.p));
                beard_moves.1.push(m.n);
            }
        }
    } else if k.faces {
        for name in d.face_shapes() {
            let mut all = vec![Vec3::ZERO; body.p.len()];
            // Shapes were made for a head of 23 cm.
            d.shape(&format!("face:{name}"), |i, m| if i < all.len() { all[i] = m * (hs / 0.23) });
            let by = |(t, s): &On| (0..3).map(|k| all[t[k] as usize] * s[k]).sum::<Vec3>();
            faces.push((name.to_string(), hfrom.iter().enumerate().map(|(i, on)| {
                let (still, lids) = (hstill.get(i).copied().unwrap_or(1.0), hlids.get(i).copied().flatten());
                by(on) * still + lids.map_or(Vec3::ZERO, |(up, low, t)| by(&low).lerp(by(&up), t) * (1.0 - still))
            }).collect()));
        }
    }
    let _ = ids;
    let mut s = Scene::default();
    let look = s.look(Look { name: "person", metres: 0.8, paint: Some(paint::detail("cloth", 128, 0.8)), light: k.light, ..Look::default() });
    let root = s.node("person", None, Mat4::IDENTITY, None);
    let first = root + 1;
    let names: Vec<(&str, Option<usize>)> = d.bones().collect();
    for &i in &kept {
        let parent = names[i].1;
        let from = parent.map_or(Vec3::ZERO, |p| body.rest[p]);
        let node = s.node(names[i].0, Some(parent.map_or(root, |p| first + short(p as u8) as usize)), Mat4::from_translation(body.rest[i] - from), None);
        if names[i].0.ends_with("UpperArm") { s.spread(node, away); }
    }
    let mut binds: Vec<Mat4> = kept.iter().map(|&i| Mat4::from_quat(body.turn[i]) * Mat4::from_translation(-body.head[i])).collect();
    if pieces.iter().any(|p| matches!(p.hang, Hang::Skirt)) {
        for (name, parent, at) in BEHIND {
            let parent = match BEHIND.iter().position(|b| b.0 == parent) { Some(i) => kept.len() + i, None => short(to_bone[d.bone(parent)] as u8) as usize };
            s.node(name, Some(first + parent), Mat4::from_translation(at * u), None);
            binds.push(Mat4::from_translation(-at * u) * binds[parent]);
        }
    }
    let m = s.mesh("body", vec![(mesh, look)]);
    s.node("body", Some(root), Mat4::IDENTITY, Some(m));
    let painted = paint::Painted { w: side_px, h: high_px, color: picture, height: vec![], rough: vec![], metal: 0.0, alpha: None, per_metre: 1.0, wraps: true };
    let head_look = s.look(Look { name: "head", paint: Some(painted), plain: true, light: k.light, skin: (!relief.is_empty()).then_some((relief, gloss)), ..Look::default() });
    let head_mesh = s.mesh("head", vec![(Mesh { v: hv }, head_look)]);
    s.node("head", Some(root), Mat4::IDENTITY, Some(head_mesh));
    let mut also = vec![Hung { mesh: head_mesh, bones: hw.iter().map(|w| w.0.map(short)).collect(), weights: hw.iter().map(|w| w.1).collect(), faces, bends }];
    if !loose.0.is_empty() {
        let mesh = s.mesh("strands", vec![(Mesh { v: loose.0 }, head_look)]);
        let node = s.node("strands", Some(root), Mat4::IDENTITY, Some(mesh));
        s.casts_none(node);
        also.push(Hung { mesh, bones: loose.1.iter().map(|w| w.0.map(short)).collect(), weights: loose.1.iter().map(|w| w.1).collect(), faces: vec![], bends: vec![] });
    }
    let mut beard_faces = Some(beard_moves);
    let lock_look = (!locks[0].0.is_empty() || !locks[1].0.is_empty()).then(|| s.look(Look { name: "hair", paint: Some(cut_hair::picture(1024, hair, tight_curls, 0.0, seed)), light: k.light, rough: if tight_curls { 0.85 } else { 0.6 }, double: true, ..Look::default() }));
    for (n, (v, w, _)) in locks.into_iter().enumerate() {
        if v.is_empty() { continue }
        let name = ["hair", "beard"][n];
        let mesh = s.mesh(name, vec![(Mesh { v }, lock_look.expect("made for them"))]);
        let node = s.node(name, Some(root), Mat4::IDENTITY, Some(mesh));
        if n == 1 { s.casts_none(node); }
        let (faces, bends) = if n == 1 { beard_faces.take().unwrap_or_default() } else { Default::default() };
        also.push(Hung { mesh, bones: w.iter().map(|w| w.0.map(short)).collect(), weights: w.iter().map(|w| w.1).collect(), faces, bends });
    }
    s.skin = Some(Skin { joints: (0..binds.len()).map(|i| first + i).collect(), bones: joints, weights, binds, faces: vec![], also });
    Ok(s)
}

/// A picture worked out on several cores, but not on all: a game may be running beside it.
fn by_rows<T: Send>(wide: usize, high: usize, at: impl Fn(usize, usize) -> T + Sync) -> Vec<T> {
    let row = |y: usize| (0..wide).map(|x| at(x, y)).collect::<Vec<T>>();
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2)).min(6);
    if hands < 2 || wide * high < 100_000 { return (0..high).flat_map(row).collect(); }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut rows: Vec<(usize, Vec<T>)> = std::thread::scope(|s| {
        let work = || std::iter::from_fn(|| Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).filter(|y| *y < high).map(|y| (y, row(y)))).collect::<Vec<_>>();
        let others: Vec<_> = (1..hands).map(|_| s.spawn(work)).collect();
        let mut all = work();
        for o in others { all.extend(o.join().expect("painting does not fail")); }
        all
    });
    rows.sort_unstable_by_key(|r| r.0);
    rows.into_iter().flat_map(|r| r.1).collect()
}

/// 0 at `a`, 1 at `b`, whichever is larger.
fn step_at(a: f32, b: f32, x: f32) -> f32 { step(a, b, x) }
