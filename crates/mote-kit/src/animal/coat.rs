//! Fur, hoofs, noses and what death does to them, painted by rules.

use super::form::{Part, Tint};
use super::shape::Species;
use crate::maths::*;
use crate::paint::rgb;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Marks {
    /// One color, lighter below.
    Plain,
    /// Dark lower legs, mane and tail.
    Points,
    /// Pale rings on grey.
    Dapples,
    /// Large white fields.
    Pinto,
    /// A dark back on a tan animal.
    Saddle,
    /// Dark hair tips above, pale below, as wolves have.
    Wolf,
    /// Black with white and rust-red.
    Three,
    /// Stripes, also for brindled dogs.
    Stripes,
    /// Fields of black and red on white.
    Calico,
    /// Large fields on a white animal, the head and the legs white.
    Fields,
    /// Rust above, white below and at the tip of the tail, black feet.
    Fox,
    /// A dark line along the back, dark legs and face.
    Chamois,
    /// Red-brown with a pale rump and belly; fawns have spots.
    Deer,
    /// Dark bristles with pale tips; the young have stripes from head to tail.
    Boar,
    /// Head and legs dark, a paler cape on the shoulders.
    Bison,
    /// Dark legs, a paler face and shoulders.
    Bear,
    /// Dark hairs with pale tips, a white belly, black tips on the ears.
    Hare,
}

/// The colors of one animal.
#[derive(Clone)]
pub struct Coat {
    pub base: Vec3,
    pub dark: Vec3,
    pub light: Vec3,
    pub marks: Marks,
    pub mane: Vec3,
    /// How far white rises: feet, chest, belly, face. 0 none .. 1 nearly all.
    pub white: f32,
    /// Width of the white line down the face, 0 none.
    pub blaze: f32,
    /// White on each foot, up to this height: left front, right front, left back, right back.
    pub socks: [f32; 4],
    pub nose: Vec3,
    pub iris: Vec3,
    pub hoof: Vec3,
    /// Length of the hair, 0 smooth .. 1 shaggy.
    pub shag: f32,
    /// 1 = curls of wool instead of hair, except on face and feet.
    pub wool: f32,
}

/// What the painter knows about a point of the skin.
pub struct Spot {
    pub p: Vec3,
    pub n: Vec3,
    pub part: Part,
    pub tint: Tint,
    /// Along its form, 0..1, and -1 back or below .. 1 front or top.
    pub t: f32,
    pub side: f32,
    /// Seen from the head: sideways, up, along.
    pub head: Vec3,
    /// 0 deep in a fold .. 1 open.
    pub open: f32,
    /// Roundness of a short-haired skin, broad and fine: above 0 a ridge, below a hollow.
    pub curve: [f32; 2],
    /// Distance to the eye in its radius.
    pub eye: f32,
    pub mouth: bool,
    /// Height of the back, for legs of any length.
    pub back: f32,
}

pub struct Painter<'a> {
    pub species: Species,
    pub coat: &'a Coat,
    pub seed: u32,
    pub dead: bool,
    /// Wounds are shown.
    pub wounds: bool,
    pub dirt: f32,
    pub gaunt: f32,
    pub old: f32,
    pub young: bool,
    /// The coat lies so close that muscles show.
    pub sleek: bool,
}

/// Soft noise in space, 0..1.
pub fn cloud(p: Vec3, seed: u32) -> f32 {
    let f = p.floor();
    let t = p - f;
    let t = t * t * (3.0 - 2.0 * t);
    let h = |x: i32, y: i32, z: i32| hash(f.x as i32 + x + (f.z as i32 + z) * 157, f.y as i32 + y, seed);
    let line = |y, z| h(0, y, z) + (h(1, y, z) - h(0, y, z)) * t.x;
    let sheet = |z| line(0, z) + (line(1, z) - line(0, z)) * t.y;
    sheet(0) + (sheet(1) - sheet(0)) * t.z
}
fn clouds(p: Vec3, seed: u32) -> f32 { (cloud(p, seed) + cloud(p * 2.1 + 5.0, seed + 1) * 0.5 + cloud(p * 4.3 + 9.0, seed + 2) * 0.25) / 1.75 }

/// Which way hair lies: backwards on the body, down on the legs, away from the nose on the head.
/// On the cheeks it turns down and back: `lift` is the height above the middle of the head.
pub fn flow(part: Part, lift: f32) -> Vec3 {
    if matches!(part, Part::Head | Part::Jaw) { return vec3(0.0, 0.35 - 0.95 * step(0.0, -0.08, lift), -0.94) }
    match part { Part::Fore | Part::Hind => vec3(0.0, -0.91, -0.41), Part::Neck => vec3(0.0, -0.76, -0.65), Part::Ear | Part::Head | Part::Jaw => Vec3::Y, Part::Tail => vec3(0.0, -0.8, -0.6), Part::Trunk => vec3(0.0, -0.45, -0.89) }
}

impl Painter<'_> {
    /// sRGB, height in metres of a withers-high animal, roughness.
    pub fn at(&self, s: &Spot) -> (Vec3, f32, f32) {
        let (c, seed) = (self.coat, self.seed);
        let horse = self.species == Species::Horse;
        let h = s.p.y / s.back;
        let (face, leg) = (matches!(s.part, Part::Head | Part::Jaw), matches!(s.part, Part::Fore | Part::Hind));
        let warp = cloud(s.p * 8.0 + 20.0, seed + 3) * 0.7 - 0.35;
        // Fur lies in locks and strands; the short coat of a horse shows only fine hairs.
        let lie = flow(s.part, s.head.y).normalize();
        let q = s.p + (cloud(s.p * 13.0 + 5.0, seed + 12) - 0.5) * 0.02;
        let (off, along) = if s.part == Part::Tail { (vec3(q.x, s.side * 0.05, 0.0), s.t * 0.62) } else { (q - lie * q.dot(lie), q.dot(lie)) };
        // Hair is no longer on a large animal than on a small one.
        let large = if matches!(self.species, Species::Cow | Species::Bison) { 0.6 } else if self.species == Species::Bear { 0.75 } else if self.species == Species::Hare { 0.62 } else { 1.0 };
        // On the faces of animals with hoofs it is finer and much shorter.
        let (large, long) = if face && self.species.hoofed() { (large * 0.62, 0.42) } else { (large, 1.0) };
        let fine = { let w = if horse { 0.006 } else { (0.0052 + 0.0018 * c.shag) * large }; cloud(off / w + lie * (along / (w * 7.0 * long)) + 50.0, seed + 11) };
        let hair = if horse { 0.15 + 0.45 * fine + 0.25 * cloud(off / 0.02 + lie * (along / 0.11) + 90.0, seed + 13) } else {
            let w = (0.016 + 0.010 * c.shag) * large;
            let broad = cloud(off / w + lie * (along / (w * 4.5 * long)) + 90.0, seed + 13);
            let much = 0.28 + 0.22 * step(0.2, 0.6, c.shag);
            step(0.12, 0.88, (1.0 - much) * fine + much * broad)
        };
        let wool = c.wool * if face || s.part == Part::Ear { 0.0 } else if leg { step(0.30, 0.38, h) } else { 1.0 };
        let hair = hair + (step(0.25, 0.75, 0.6 * cloud(s.p / 0.030 + 7.0, seed + 14) + 0.4 * cloud(s.p / 0.013 + 3.0, seed + 15)) - hair) * wool;
        // Seen from its tip, a hair is only a dot.
        let hair = if horse { hair } else { hair + (0.5 - hair) * 0.75 * step(0.55, 0.95, s.n.dot(lie).abs()) };

        // How dark, from 0 light to 1 dark, by pattern.
        let below = step(0.15, -0.75, s.n.y + warp * 0.7) * if leg { step(0.42, 0.58, h) } else { 1.0 };
        let inner = if leg { step(0.2, -0.8, s.n.x * s.p.x.signum()) * step(0.62, 0.50, h) } else { 0.0 };
        let mut col = c.base;
        match c.marks {
            Marks::Plain => col = col.lerp(c.light, (0.6 * below + 0.35 * inner).min(1.0)),
            Marks::Points => {
                col = col.lerp(c.light, 0.45 * below);
                if leg { col = col.lerp(c.dark, step(0.40, 0.30, h + warp * 0.10)) }
                if face { col = col.lerp(c.dark, 0.75 * step(0.24, 0.40, s.head.z + warp * 0.06)) }
                if s.part == Part::Ear { col = col.lerp(c.dark, 0.6 * step(0.3, 0.9, s.t)) }
            }
            Marks::Dapples => {
                // Pale cells with dark nets between them.
                let q = s.p * 13.0;
                let cell = q.floor();
                let mut near = [9.0f32; 2];
                for i in 0..27 {
                    let o = cell + vec3((i % 3) as f32 - 1.0, (i / 3 % 3) as f32 - 1.0, (i / 9) as f32 - 1.0);
                    let r = |k| hash(o.x as i32 + 31 * o.z as i32, o.y as i32, seed + 40 + k);
                    let d = (o + vec3(r(0), r(1), r(2)) - q).length();
                    if d < near[0] { near = [d, near[0]] } else if d < near[1] { near[1] = d }
                }
                let ring = step(0.0, 0.42, near[1] - near[0]);
                let much = if matches!(s.part, Part::Trunk | Part::Hind | Part::Fore) { step(0.45, 0.65, h) } else { 0.15 };
                col = c.base.lerp(c.light, 0.35 + 0.3 * below).lerp(c.base.lerp(c.light, ring), much);
                if leg { col = col.lerp(c.dark, 0.85 * step(0.48, 0.22, h)) }
                if face { col = col.lerp(c.dark, 0.7 * step(0.26, 0.4, s.head.z)) }
            }
            Marks::Pinto => col = col.lerp(c.light, 0.3 * below),
            Marks::Saddle => {
                let up = if leg || s.part == Part::Trunk { step(0.655, 0.695, h + warp * 0.22 - 0.1 * step(0.35, 0.6, s.p.z)) } else if s.part == Part::Neck { step(-0.08, 0.12, s.side + warp * 0.8) } else if s.part == Part::Tail { step(0.2, -0.05, s.side + warp) } else { 0.0 };
                col = c.base.lerp(c.light, 0.55 * below + 0.4 * inner).lerp(c.dark, up);
                if face { col = col.lerp(c.dark, (if self.young { step(0.150, 0.230, s.head.z + warp * 0.12) } else { step(0.165, 0.195, s.head.z + warp * 0.08) } * 0.9).max(0.55 * step(0.03, 0.07, s.head.y + warp * 0.05))) }
                if s.part == Part::Ear { col = c.base.lerp(c.dark, 0.85) }
            }
            Marks::Wolf => {
                let up = { let k = step(-0.45, 0.6, s.n.y + warp * 1.1 + (h - 0.8) * 0.9); if leg { 0.15 + (k - 0.15) * step(0.46, 0.68, h) } else { k } };
                let tips = step(0.25, 0.75, hair + 0.25 * warp);
                col = c.light.lerp(c.base, (0.35 + up).min(1.0)).lerp(c.dark, up * (0.35 + 0.35 * tips)).lerp(c.light, 0.6 * below + 0.35 * inner);
                if face { col = c.base.lerp(c.light, step(0.02, -0.045, s.head.y + warp * 0.03)).lerp(c.dark, 0.35 * step(0.03, 0.065, s.head.y) + 0.4 * step(0.045, 0.0, s.head.x) * step(0.1, 0.2, s.head.z)) }
                if s.part == Part::Tail { col = col.lerp(c.dark, step(0.78, 0.95, s.t)) }
            }
            Marks::Three => {
                col = c.dark;
                let rust = if leg && h < 0.52 { step(0.50, 0.40, h + warp * 0.12) } else if face { step(0.0, -0.035, s.head.y + warp * 0.03) * step(0.012, 0.04, s.head.x) } else { 0.0 };
                col = col.lerp(c.base, rust);
                // The dot above each eye.
                if face { col = col.lerp(c.base, step(0.022, 0.014, (vec2(s.head.x, s.head.z) - vec2(0.040, 0.150)).length()) * step(0.02, 0.035, s.head.y)) }
            }
            Marks::Stripes => {
                let (along, thick) = match s.part {
                    Part::Trunk | Part::Neck | Part::Fore | Part::Hind => (s.p.z + (h - 0.8) * 0.2, if self.species == Species::Cat { 0.056 } else { 0.070 }),
                    Part::Tail => (s.t, 0.095),
                    _ => (s.head.x.abs() * 1.0 + s.head.y * 0.25, if self.species == Species::Cat { 0.027 } else { 0.034 }),
                };
                let bend = warp * 1.7 + (cloud(s.p * 3.0 + 3.0, seed + 60) - 0.5) * 1.6;
                let wave = |along: f32, thick: f32| 0.5 + 0.5 * cos((along / thick + bend) * TAU);
                // Around the legs, along the flanks.
                let low = if leg { step(0.68, 0.52, h) } else { 0.0 };
                let wave = wave(along, thick) * (1.0 - low) + wave(s.p.y, 0.075) * low;
                let much = match s.part { Part::Head => step(0.21, 0.13, s.head.z) * step(-0.05, 0.03, s.head.y), Part::Jaw => 0.0, Part::Ear => 0.0, _ => step(-0.75, 0.0, s.n.y) };
                col = c.base.lerp(c.light, 0.75 * below + 0.4 * inner);
                col = col.lerp(c.dark, step(0.42, 1.0, wave + (hair - 0.5) * 0.75) * 0.80 * (0.15 + 0.85 * step(0.36, 0.60, cloud(s.p * 8.0 + 13.0, seed + 61))) * (0.65 + 0.35 * step(-0.2, 0.6, s.n.y)) * much);
                // A dark line along the back.
                if matches!(s.part, Part::Trunk | Part::Tail) { col = col.lerp(c.dark, if s.part == Part::Tail { 0.45 } else { 0.8 } * step(0.035, 0.012, s.p.x.abs()) * step(0.3, 0.8, s.n.y)) }
                if face {
                    col = col.lerp(c.light, 0.9 * step(-0.05, -0.080, s.head.y + warp * 0.02));
                    if self.species == Species::Cat {
                        // Pale around the eyes; two soft bands bend from their corner down over the cheek, broken up by hair.
                        col = col.lerp(c.light, 0.75 * step(2.0, 1.45, s.eye));
                        let back = 0.150 - s.head.z;
                        for (from, bend, wide, much) in [(0.006, 4.2, 0.011, 0.78), (0.040, 3.0, 0.008, 0.55)] {
                            let line = (s.head.y + from + back * back * bend + warp * 0.022).abs() + (hair - 0.5) * 0.012;
                            let broken = step(0.30, 0.62, cloud(s.p * 26.0 + 31.0, seed + 62));
                            col = col.lerp(c.dark, much * (0.35 + 0.65 * broken) * step(wide + 0.007, wide - 0.006, line) * step(0.070, 0.095, s.head.x) * step(0.12, 0.03, back));
                        }
                    }
                }
            }
            Marks::Fields | Marks::Fox | Marks::Chamois | Marks::Deer | Marks::Boar | Marks::Bison | Marks::Bear | Marks::Hare => {}
            Marks::Calico => {
                let a = clouds(s.p * 3.6 + 40.0, seed + 70);
                let b = clouds(s.p * 3.1 + 80.0, seed + 71);
                col = c.light.lerp(c.base, step(0.50, 0.54, a + (h - 0.7) * 0.35)).lerp(c.dark, step(0.54, 0.57, b + (h - 0.75) * 0.35));
            }
        }

        if horse && !face {
            // No horse is of one colour: paler where the hair is thin, in the flanks and behind the elbows, and clouded all over.
            let thin = step(0.78, 0.60, h) * step(0.45, 0.60, h) * (step(-0.34, -0.20, s.p.z) * step(0.02, -0.10, s.p.z)).max(step(0.12, 0.20, s.p.z) * step(0.34, 0.26, s.p.z)) * if leg { 0.5 } else { 1.0 };
            col = col.lerp(c.light, 0.22 * thin) * (0.93 + 0.14 * cloud(s.p * 3.2 + 7.0, seed + 97));
        }
        let col0 = self.wild(s, h, warp, hair, below, inner);
        if let Some(v) = col0 { col = v }

        // White, with a slightly frayed edge.
        let snow = rgb("#cfc4ac");
        let mut white: f32 = 0.0;
        let frayed = warp * 0.09 + (hair - 0.5) * 0.06;
        if c.marks == Marks::Pinto { white = step(0.51, 0.53, clouds(s.p * 2.3 + 11.0, seed + 80) + (hair - 0.5) * 0.02 + if face { -0.3 } else { 0.0 } + if leg && h < 0.45 { 0.4 } else { 0.0 }) }
        if c.marks == Marks::Fields {
            white = step(0.545, 0.57, clouds(s.p * vec3(2.4, 2.0, 2.4) + 11.0, seed + 80) + (hair - 0.5) * 0.02 + 0.25 * step(0.35, 0.75, below) * step(-0.52, -0.44, s.p.z));
            if leg { white = white.max(step(0.50, 0.42, h + frayed)) }
            // A white face with color around eyes and ears.
            if face { white = step(0.056, 0.036, s.head.x - 0.6 * step(0.10, 0.23, s.head.z + 1.6 * warp * 0.09 - 0.5 * s.head.y) + frayed * 0.6).max(step(-0.055, -0.075, s.head.y + frayed * 0.3)) * step(0.0, 0.03, s.head.z) }
            if s.part == Part::Tail { white = step(0.45, 0.6, s.t) }
            if s.part == Part::Ear { white = 0.0 }
        }
        if leg {
            let i = if s.part == Part::Fore { 0 } else { 2 } + (s.p.x < 0.0) as usize;
            if c.socks[i] > 0.0 { white = white.max(step(0.012, -0.012, h - c.socks[i] + frayed * 0.6)) }
        }
        if face && c.blaze > 0.0 {
            let w = c.blaze * (0.035 + 0.035 * step(0.12, 0.02, s.head.z) + if horse { 0.008 } else { 0.03 } * step(0.22, 0.32, s.head.z)) * (1.0 + warp);
            white = white.max(step(w + 0.004, w - 0.004, s.head.x + (hair - 0.5) * 0.006) * step(-0.045, -0.02, s.head.y) * step(0.02, 0.05, s.head.z));
        }
        if c.white > 0.0 {
            let w = c.white;
            let chest = if matches!(s.part, Part::Trunk | Part::Neck | Part::Fore) { step(0.05, 0.40, s.p.z) } else { 0.0 };
            let line = 0.44 + 0.42 * w;
            let line = line + (0.50 + 0.67 * w * step(-0.3, 0.6, s.n.z + 0.3 * s.side.min(0.0).abs()) - line) * chest;
            let v = match s.part {
                Part::Head | Part::Jaw => step(0.006, -0.006, s.head.y + 0.075 - 0.085 * w - 0.05 * w * step(0.16, 0.24, s.head.z) + frayed * 0.25),
                Part::Neck => step(0.05, -0.05, s.side + 1.0 - 1.7 * w + frayed * 2.0),
                Part::Tail => if w > 0.45 { step(0.86, 0.9, s.t + frayed) } else { 0.0 },
                Part::Ear => 0.0,
                _ => {
                    let body = step(0.03, -0.03, h - line + 0.06 + frayed * 1.4);
                    if leg { let foot = step(0.012, -0.012, h - 0.10 - 0.45 * w * w - 0.08 * w + frayed); foot + (body - foot) * step(0.44, 0.60, h) } else { body }
                }
            };
            white = white.max(v);
        }
        col = col.lerp(snow * 1.0, white);

        // Hair catches light in strands; long hair more.
        let deep = if horse { 0.30 } else { 0.34 + 0.12 * c.shag };
        col *= 1.0 - deep * 0.5 + deep * hair + 0.10 * warp;
        let mut z = hair * if horse { 0.0004 } else { 0.0022 + 0.002 * c.shag };
        let mut rough = if horse { 0.90 } else { 0.95 };
        // Grey around the muzzle and eyes with age.
        if face { col = col.lerp(rgb("#b9b3a8"), self.old * 0.7 * (step(0.18, 0.30, s.head.z) + step(3.0, 1.4, s.eye)).min(1.0) * (0.6 + 0.4 * hair)) }

        // Bare skin.
        let skin = c.nose;
        let hoofed = self.species.hoofed();
        if hoofed && !horse && face && s.tint != Tint::Nose { let k = step(-0.008, 0.012, s.head.z - self.species.bare() + warp * 0.015 + 0.35 * (s.head.y + 0.045)); col = col.lerp(skin * (0.9 + 0.2 * cloud(s.p * 60.0, seed)), 0.9 * k); rough -= 0.3 * k }
        if horse && face { let b = self.species.bare(); let k = step(b, b + 0.04, s.head.z + warp * 0.02) * 0.65; col = col.lerp(skin, k * (1.0 - 0.6 * white)); col = col.lerp(skin * 0.55, step(0.62, 0.35, s.open) * step(b - 0.045, b - 0.015, s.head.z) * step(0.008, 0.016, s.head.x)) }
        // The hair of the tail begins on its bone.
        if horse && s.part == Part::Tail { col = col.lerp(c.mane, step(0.10, 0.28, s.t + frayed)) }
        if !hoofed && face {
            // Lips, and the line from the nose to the mouth.
            let lip = step(0.45, 0.2, s.open) * if self.species == Species::Cat { step(0.17, 0.21, s.head.z) } else { step(0.1, 0.16, s.head.z) };
            let lip = if self.species == Species::Cat && s.part == Part::Jaw { lip.max(step(0.1, 0.6, s.n.y) * step(0.16, 0.19, s.head.z)) } else { lip };
            col = col.lerp(skin * if self.species == Species::Cat { 0.45 } else { 0.7 }, lip.max(if s.part == Part::Head && s.head.z > 0.225 && s.head.x < 0.0035 && s.head.y < if self.species == Species::Cat { -0.066 } else { -0.03 } { 0.7 } else { 0.0 }));
        }
        if s.tint == Tint::Nose { let skin = if s.part == Part::Trunk { rgb("#a3786a") } else { skin }; (col, z, rough) = (skin * (0.85 + 0.2 * cloud(s.p * 60.0, seed)), 0.0, 0.55) }
        if s.tint == Tint::Hoof {
            let rings = 0.5 + 0.5 * sin(s.p.y * 160.0 + warp * 6.0);
            (col, z, rough) = (c.hoof.lerp(rgb("#a08c6c"), 0.6 * white.max(c.socks[if s.p.z > 0.0 { 0 } else { 2 } + (s.p.x < 0.0) as usize].min(1.0))) * (0.92 + 0.06 * rings), 0.0, 0.85);
        } else if hoofed && leg && s.p.y < 0.078 {
            col *= 0.72 + 0.28 * step(0.062, 0.078, s.p.y);
        }
        if s.part == Part::Ear {
            // Inside the shell.
            let into = step(0.72, 0.35, s.open) * step(0.98, 0.7, s.t);
            let pink = if horse { col * 0.5 } else { rgb("#8f6558").lerp(col * 0.7, 0.35) };
            col = col.lerp(pink, into * 0.85);
        }
        // Lids are dark and bare.
        if face { col = col.lerp(rgb("#1c1512"), if horse { step(1.75, 1.2, s.eye) * 0.92 } else if self.sleek { step(1.50, 1.12, s.eye) * 0.92 } else { step(1.34, 1.16, s.eye) * 0.9 }) }
        if s.mouth { (col, z, rough) = (rgb("#5a2c28") * (0.5 + 0.5 * s.open), 0.0, 0.4) }
        // Toes.
        if !hoofed && leg && s.p.y < 0.06 && s.n.y < 0.8 && s.n.z > -0.2 {
            let v = (s.p.x.abs() - if s.part == Part::Hind { 0.088 } else if self.species == Species::Cat { 0.067 } else { 0.093 }) / 0.020;
            let gap = step(0.13, 0.03, ((v + 0.5) - (v + 0.5).round()).abs()) * step(1.6, 1.3, v.abs());
            col *= 1.0 - 0.6 * gap * step(-0.2, 0.3, s.n.z);
        }

        // Bones under a starved hide.
        if self.gaunt > 0.0 && matches!(s.part, Part::Trunk | Part::Fore) && h > 0.52 {
            let there = step(-0.24, -0.12, s.p.z) * step(0.30, 0.2, s.p.z) * step(0.95, 0.86, h) * step(0.52, 0.62, h) * self.gaunt * if matches!(self.species, Species::Bear | Species::Bison) { 0.45 } else { 1.0 };
            let rib = 0.5 + 0.5 * sin((s.p.z * 1.0 + (h - 0.7) * 0.35) * TAU / 0.062);
            z += there * rib * 0.010;
            col *= 1.0 - there * 0.42 * (1.0 - rib);
        }
        if self.dead { (col, z, rough) = self.rot(s, col, z, rough, warp, hair) }

        // Mud from the feet up.
        let mud = rgb("#4a3b29");
        let k = self.dirt * (step(0.42, 0.04, h + warp * 0.3) * 0.75 + 0.45 * step(0.55, 0.8, clouds(s.p * 5.0 + 60.0, seed + 90)));
        col = col.lerp(mud * (0.8 + 0.3 * hair), k.min(0.8));
        // Matt and muted, uneven as cloth is: animals and people belong to one picture.
        let grey = Vec3::splat(col.dot(vec3(0.35, 0.5, 0.15)));
        col = grey.lerp(col, 0.62) * (0.94 + 0.12 * cloud(s.p * 22.0 + 90.0, seed + 96)) * 0.86;
        // Shade in folds and below.
        col *= (0.34 + 0.66 * step(0.0, 0.95, s.open)) * if horse || self.sleek { self.modelled(s) } else { 0.93 + 0.07 * s.n.y };
        (col, z, rough)
    }

    /// Light and shade of a short coat, as a painter sets them: from above and a little from the front, lighter on
    /// every muscle and darker between them.
    fn modelled(&self, s: &Spot) -> f32 {
        let lit = s.n.dot(vec3(0.0, 0.87, 0.49));
        let [broad, fine] = s.curve;
        // The forms of the head are small.
        let (b, f) = if matches!(s.part, Part::Head | Part::Jaw) { (0.10, 0.22) } else { (0.24, 0.05) };
        (0.90 + 0.20 * lit) * (1.0 + b * ((broad - 0.10) / 0.16).clamp(-1.0, 1.0) + f * ((fine - 0.03) / 0.10).clamp(-1.0, 1.0))
    }

    /// The patterns of wild animals and those near to them.
    fn wild(&self, s: &Spot, h: f32, warp: f32, hair: f32, below: f32, inner: f32) -> Option<Vec3> {
        let c = self.coat;
        let (face, leg) = (matches!(s.part, Part::Head | Part::Jaw), matches!(s.part, Part::Fore | Part::Hind));
        let tail = s.part == Part::Tail;
        Some(match c.marks {
            Marks::Fox => {
                let mut v = c.base.lerp(c.base * 0.72, 0.6 * step(0.2, 0.9, s.n.y + warp * 0.5)).lerp(c.light, below * 0.85);
                if matches!(s.part, Part::Neck | Part::Trunk) { v = v.lerp(c.light, step(0.25, 0.75, s.n.z - s.n.y * 0.6 + warp * 0.4) * step(0.35, 0.5, s.p.z)) }
                if leg { v = v.lerp(c.dark, 0.92 * step(0.40, 0.24, h + warp * 0.12)) }
                if face { v = c.base.lerp(c.light, step(-0.018, -0.040, s.head.y + warp * 0.02 - 0.35 * (s.head.x - 0.05).max(0.0))) }
                if s.part == Part::Ear { v = c.base.lerp(c.dark, step(0.45, 0.7, s.t)) }
                if tail { v = v.lerp(c.dark, 0.45 * hair * step(0.4, 0.7, s.t)).lerp(c.light, step(0.80, 0.86, s.t + warp * 0.08)) }
                v
            }
            Marks::Chamois => {
                let spine = step(0.035, 0.018, s.p.x.abs() + warp * 0.02) * step(0.3, 0.7, s.n.y);
                let mut v = c.base.lerp(c.light, 0.3 * inner).lerp(c.dark, if leg { step(0.44, 0.34, h + warp * 0.1) } else { spine.max(0.85 * below) });
                if face { v = c.base.lerp(c.dark, step(0.032, 0.020, s.head.x + warp * 0.01).max(step(0.20, 0.24, s.head.z)).max(step(-0.05, -0.07, s.head.y))) }
                if tail { v = c.dark }
                v
            }
            Marks::Deer => {
                let mut v = c.base.lerp(c.dark, 0.35 * step(0.4, 0.95, s.n.y + warp * 0.4)).lerp(c.light, 0.75 * below + 0.4 * inner);
                if s.part == Part::Neck { v = v.lerp(c.dark, 0.45 * step(-0.3, 0.4, s.n.z + warp)) }
                if leg { v = v.lerp(c.dark, 0.35 * step(0.5, 0.3, h)) }
                // The mirror around the tail.
                let rump = step(0.17, 0.13, (s.p - vec3(0.0, s.back - 0.14, -0.50)).length() + warp * 0.05);
                v = v.lerp(c.light, 0.9 * rump);
                if face { v = v.lerp(c.dark, 0.5 * step(0.035, 0.01, s.head.x) * step(0.02, 0.05, s.head.y)).lerp(c.light, 0.6 * step(-0.055, -0.085, s.head.y + warp * 0.03) + 0.45 * step(0.255, 0.290, s.head.z + warp * 0.03) * step(0.322, 0.305, s.head.z)).lerp(c.light, 0.22 * step(2.6, 1.6, s.eye)) }
                if self.young && matches!(s.part, Part::Trunk | Part::Hind | Part::Fore) && h > 0.6 {
                    let q = vec2(s.p.z / 0.075, h / 0.062);
                    let q = vec2(q.x + if (q.y.floor() as i32) & 1 == 0 { 0.5 } else { 0.0 }, q.y);
                    let dot = (q - q.floor() - 0.5 - 0.55 * vec2(hash(q.x.floor() as i32, q.y.floor() as i32, 5) - 0.5, hash(q.x.floor() as i32, q.y.floor() as i32, 6) - 0.5)).length() + 0.25 * hash(q.x.floor() as i32, q.y.floor() as i32, 7).powi(3);
                    v = v.lerp(c.light, 0.85 * step(0.30, 0.18, dot) * step(0.95, 0.85, h));
                }
                v
            }
            Marks::Boar => {
                let tips = step(0.45, 0.9, hair + 0.2 * warp);
                let mut v = c.base.lerp(c.dark, 0.35 + 0.4 * step(0.0, 0.8, s.n.y)).lerp(c.light, if face { 0.15 } else { 0.45 } * tips);
                if leg { v = v.lerp(c.dark, 0.9 * step(0.42, 0.25, h)) }
                if face { v = v.lerp(c.light, 0.35 * step(0.10, 0.24, s.head.z)).lerp(c.dark, 0.6 * step(0.30, 0.36, s.head.z)) }
                if s.part == Part::Ear { v = c.dark }
                if self.young && !leg && !face && !tail { v = c.base.lerp(c.light, 0.3).lerp(c.dark, 0.75 * step(0.42, 0.58, 0.5 + 0.5 * sin((h + warp * 0.05) * TAU / 0.125))) }
                v
            }
            Marks::Bison => {
                let cape = step(0.05, 0.30, s.p.z + warp * 0.12) * step(0.50, 0.72, h + warp * 0.10);
                let mut v = c.base.lerp(c.dark, 0.45 * below + 0.25 * hair).lerp(c.light, 0.70 * cape * (0.55 + 0.45 * hair));
                if leg { v = v.lerp(c.dark, 0.88 * step(0.58, 0.40, h + warp * 0.12)) }
                if s.part == Part::Neck { v = v.lerp(c.dark, 0.9 * step(0.50, 0.66, s.p.z + warp * 0.10).max(step(0.74, 0.60, h + warp * 0.10))) }
                if face || s.part == Part::Ear { v = c.dark.lerp(c.base, 0.25 * hair) }
                // The lips are pale.
                if face { v = v.lerp(c.light, 0.55 * step(0.325, 0.350, s.head.z + warp * 0.02)) }
                if tail { v = v.lerp(c.dark, step(0.4, 0.7, s.t)) }
                v
            }
            Marks::Bear => {
                let tips = step(0.35, 0.85, hair + 0.3 * warp);
                let front = step(0.05, 0.35, s.p.z + warp * 0.15) * step(0.55, 0.75, h);
                let mut v = c.base.lerp(c.dark, 0.40 * below + 0.20).lerp(c.light, (0.22 + 0.30 * front) * tips);
                if leg { v = v.lerp(c.dark, 0.80 * step(0.62, 0.34, h + warp * 0.14)) }
                if face { v = c.base.lerp(c.light, 0.35 + 0.35 * step(0.17, 0.24, s.head.z + warp * 0.04)).lerp(c.dark, 0.35 * step(2.4, 1.5, s.eye)) }
                if s.part == Part::Ear { v = c.base.lerp(c.dark, 0.4) }
                v
            }
            Marks::Hare => {
                // Every hair is dark with a pale tip: grizzled on the back, plain on the legs, white below.
                let mut v = c.base.lerp(c.dark, 0.50 * step(0.1, 0.9, s.n.y + warp * 0.5) * step(0.75, 0.25, hair)).lerp(c.light, 0.26 * step(0.55, 0.90, hair));
                let white = step(-0.25, -0.65, s.n.y + warp * 0.25);
                if matches!(s.part, Part::Trunk) { v = v.lerp(c.light * 1.12, 0.85 * white * step(0.55, 0.40, h)) }
                if leg { v = v.lerp(c.base * vec3(1.18, 1.0, 0.86), 0.55 * step(0.45, 0.25, h)).lerp(c.light, 0.6 * inner) }
                if face { v = v.lerp(c.light, 0.60 * step(2.0, 1.45, s.eye) + 0.7 * step(-0.075, -0.100, s.head.y + warp * 0.03)) }
                if s.part == Part::Ear {
                    let long = (s.head.y - 0.05) / 0.42;
                    v = v.lerp(c.light, 0.25).lerp(c.dark * 0.6, 0.95 * step(0.74, 0.84, long + warp * 0.10));
                }
                if s.part == Part::Tail { v = (c.light * 1.15).lerp(c.dark * 0.6, step(-0.1, 0.35, s.n.y + warp * 0.3)) }
                v
            }
            _ => return None,
        })
    }

    fn rot(&self, s: &Spot, mut col: Vec3, mut z: f32, mut rough: f32, warp: f32, hair: f32) -> (Vec3, f32, f32) {
        let seed = self.seed;
        let grey = Vec3::splat(col.element_sum() / 3.0);
        col = col.lerp(grey * vec3(0.95, 1.0, 0.86), 0.55) * 0.88;
        if matches!(s.tint, Tint::Hoof | Tint::Nose) { return (col, z, rough) }
        // Hair has fallen out in fields.
        let shaggy = matches!(self.species, Species::Bear | Species::Bison);
        let from = if shaggy { 0.59 } else { 0.55 };
        let bald = step(from, from + 0.05, clouds(s.p * 4.2 + 100.0, seed + 100) + warp * 0.12 + (hair - 0.5) * 0.05);
        let hide = rgb("#8a7d6c").lerp(rgb("#6d6a60"), cloud(s.p * 14.0, seed + 101)) * (0.85 + 0.25 * cloud(s.p * 60.0, seed + 102));
        col = col.lerp(hide, 0.85 * bald);
        z -= 0.002 * bald;
        // Veins on the bare parts.
        let vein = step(0.035, 0.01, (clouds(s.p * 11.0 + 7.0, seed + 103) - 0.5).abs()) * bald;
        col = col.lerp(rgb("#4d4448"), 0.5 * vein);
        if self.wounds {
            let w = clouds(s.p * 5.2 + 140.0, seed + 104) + 0.06 * (cloud(s.p * 40.0, seed + 105) - 0.5);
            let open = step(0.745, 0.765, w);
            let rim = step(0.69, 0.745, w);
            col = col.lerp(rgb("#3b1512"), 0.8 * rim).lerp(rgb("#4f1a15") * (0.55 + 0.6 * cloud(s.p * 70.0, seed + 106)), open);
            z -= 0.006 * open;
            rough = rough + (0.42 - rough) * open;
            // Old blood around the mouth and down the chest.
            let chin = if matches!(s.part, Part::Head | Part::Jaw) { step(0.17, 0.27, s.head.z + warp * 0.12) * step(0.02, -0.06, s.head.y + warp * 0.10) } else { 0.0 };
            let chest = if matches!(s.part, Part::Neck | Part::Trunk | Part::Fore) { step(0.28, 0.42, s.p.z) * step(0.52, 0.66, clouds(vec3(s.p.x * 16.0, s.p.y * 2.5, s.p.z * 4.0) + 30.0, seed + 107)) * step(0.0, 0.6, s.n.z) } else { 0.0 };
            col = col.lerp(rgb("#34110d"), (0.88 * chin).max(0.7 * chest));
        }
        (col, z, rough)
    }

    /// The ball of the eye; `q` from -1 to 1 across it, up is up.
    pub fn eye(&self, q: Vec2) -> Vec3 {
        let r = q.length();
        let c = self.coat;
        let white = rgb("#4a3c32");
        let iris = c.iris * (0.75 + 0.5 * step(-0.6, 0.6, -q.y)) * (0.9 + 0.2 * hash((atan(q) * 9.0) as i32, 3, self.seed));
        let pupil = match self.species {
            Species::Sheep | Species::Goat => vec2(q.x / 0.62, q.y / 0.22).length(),
            Species::Pig => r / 0.5,
            Species::Horse | Species::Cow | Species::Deer | Species::Bison => vec2(q.x / 0.52, q.y / 0.30).length(),
            Species::Dog | Species::Bear | Species::Hare => r / 0.52,
            Species::Cat => vec2(q.x / 0.34, q.y / 0.66).length(),
        };
        let large = if self.species == Species::Cat { 0.90 } else { 0.78 };
        let mut col = iris.lerp(rgb("#0d0a09"), step(1.06, 0.94, pupil));
        col = col.lerp(rgb("#120d0a"), step(large - 0.14, large, r) * 0.8).lerp(white, step(large, large + 0.08, r));
        if self.dead { return rgb("#a9ab9a").lerp(rgb("#7d8474"), step(0.2, 0.8, r)) * (0.9 + 0.15 * cloud(vec3(q.x * 4.0, q.y * 4.0, 0.0) + 9.0, self.seed)) }
        // A little window of light.
        col.lerp(rgb("#dfe6ea"), 0.55 * step(0.12, 0.06, (q - vec2(-0.26, 0.34)).length()))
    }
}
fn atan(q: Vec2) -> f32 { libm::atan2f(q.y, q.x) }
