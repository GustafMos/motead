//! What stands on the fields. Nobody has worked them for two years: they were sown in rows, but by now what came up from its
//! own seed stands where it fell, in clumps and gaps, tall on good soil and low on poor, with weeds between and rain-beaten
//! places, and thins out raggedly to its edges. The larger plants have a stem, leaves and heads of triangles instead of cards.
//!
//! Vertices of such modelled plants have numbers from [`MODELLED`] on in `uv.x`, which are the same for a whole plant. The rest
//! of `uv.x` is the place across a part from 0 to 1, and `uv.y` how high it is on the plant, for the wind. Red of the color
//! times 15 is the [`part`], green the place along it, and blue how far it has withered.

use crate::draw::{byte, Build};
use crate::ground::{Land, Surface};
use crate::noise::{lerp, noise, smoothstep, Rng};
use crate::plants::{colored, ink, sort, Field};
use mote_core::glam::{DVec2, Vec2, Vec3};
use mote_model::{Chunk, Level, Mesh};
use std::sync::Arc;

/// Plants from this number on are modelled.
pub const MODELLED: u32 = 1024;

/// Parts of a modelled plant, in red.
pub mod part {
    pub const STEM: u8 = 0;
    /// Broad as a heart, on a stalk of its own.
    pub const LEAF: u8 = 1;
    /// The front of a flower head; across and along are its two directions, 0.5 in the middle and the tips of the petals
    /// [`super::HEAD`] times 0.5 from it.
    pub const FACE: u8 = 2;
    pub const BACK: u8 = 3;
    /// A long leaf of a weed.
    pub const BLADE: u8 = 4;
    /// Seeds on a weed.
    pub const SPIKE: u8 = 5;
    /// A leaf of beet with its thick rib.
    pub const BEET: u8 = 6;
    /// The dappled shade and dead leaves on the ground around a foot.
    pub const SHADE: u8 = 7;
}
/// The petals of a head end at this share of the square that its face is drawn in.
pub const HEAD: f32 = 0.88;
/// Metres by which the three simpler versions are off.
const ERRORS: [f32; 3] = [0.006, 0.018, 0.05];
/// Corners around a head.
const SIDES: usize = 7;

/// One modelled plant while it is put together.
struct Plant {
    foot: Vec3,
    right: Vec3,
    up: Vec3,
    ahead: Vec3,
    high: f32,
    rise: Vec2,
    own: f32,
    sort: u8,
}
impl Plant {
    fn at(&self, p: Vec3) -> Vec3 {
        self.right * p.x + self.up * p.y + self.ahead * p.z
    }
}

/// A leaf: where it leaves the stem, where to, how long and wide, how steeply it rises and how far its tip falls below that,
/// how far its sides are folded up, and how withered it is.
struct Leaf {
    from: Vec3,
    turn: f32,
    long: f32,
    wide: f32,
    lift: f32,
    droop: f32,
    fold: f32,
    dry: f32,
}

impl Field<'_> {
    fn plant(&self, at: DVec2, turn: f32, high: f32, lies: f32, sort: u8, own: u32) -> Plant {
        let (sin, cos) = libm::sincosf(turn);
        let rise = self.s.rise(at);
        let flat = |x: f32, z: f32| Vec3::new(x, rise.dot(Vec2::new(x, z)) * lies, z);
        let (right, ahead) = (Vec3::new(-sin, 0.0, cos), flat(cos, sin).normalize());
        let (s, c) = libm::sincosf(lies * 1.45);
        // What fell lies along `ahead`.
        let up = (Vec3::Y * c + ahead * s).normalize();
        let foot = Vec3::new((at.x - self.corner.x) as f32, self.s.value(&self.s.height, at) - 0.04, (at.y - self.corner.y) as f32);
        Plant { foot, right, up, ahead: up.cross(right).normalize(), high, rise, own: ((own % MODELLED + MODELLED) * 2) as f32, sort }
    }
    /// A point of it: where, its normal, across and along the part, how withered, and how much light comes there.
    fn point(&mut self, p: &Plant, (at, normal): (Vec3, Vec3), (across, along): (f32, f32), part: u8, dry: f32, light: f32) -> u32 {
        let at = p.at(at);
        let up = (at.y / p.high).clamp(0.0, 1.0);
        let color = [part * 17, byte(along), byte(dry), p.sort * 17];
        let mut v = crate::draw::vertex(p.foot + at, p.at(normal).normalize_or(Vec3::Y), Vec2::new(p.own + across.clamp(0.0, 1.0), up), color);
        // It is dark down between the leaves.
        v.shade[0] = byte(light * lerp(0.42, 1.0, smoothstep(0.0, 0.75, up)));
        self.b.v.push(v);
        self.stands(1, p.high, p.rise);
        self.b.v.len() as u32 - 1
    }
    /// Triangles between vertices counted from `first`: all of them, those of a simpler shape, and of one for far away.
    fn tris(&mut self, first: u32, [full, less, least]: [&[u32]; 3]) {
        self.b.idx.extend(full.iter().map(|i| first + i));
        self.simple[0].extend(full.iter().map(|i| first + i));
        self.simple[1].extend(less.iter().map(|i| first + i));
        self.simple[2].extend(least.iter().map(|i| first + i));
    }
    /// As `tris`, with the simpler shape already a little farther off.
    fn tris_soon(&mut self, first: u32, [full, less, least]: [&[u32]; 3]) {
        self.b.idx.extend(full.iter().map(|i| first + i));
        self.simple[0].extend(less.iter().map(|i| first + i));
        self.simple[1].extend(less.iter().map(|i| first + i));
        self.simple[2].extend(least.iter().map(|i| first + i));
    }
    /// A stem with three sides through these places, each with its thickness.
    fn stem(&mut self, p: &Plant, line: &[(Vec3, f32)], dry: f32) {
        let first = self.b.v.len() as u32;
        for (i, (at, thick)) in line.iter().enumerate() {
            let along = (line[(i + 1).min(line.len() - 1)].0 - line[i.max(1) - 1].0).normalize_or(Vec3::Y);
            let x = along.cross(Vec3::Z).normalize_or(Vec3::X);
            let z = along.cross(x);
            for k in 0..3 {
                let (s, c) = libm::sincosf(k as f32 * std::f32::consts::TAU / 3.0);
                let out = x * c + z * s;
                self.point(p, (*at + out * *thick, out), (k as f32 / 3.0, i as f32 / (line.len() - 1) as f32), part::STEM, dry, 0.9);
            }
        }
        for i in 0..line.len() as u32 - 1 {
            for k in 0..3 {
                let (a, b) = (first + i * 3 + k, first + i * 3 + (k + 1) % 3);
                self.b.idx.extend([a, a + 3, b, b, a + 3, b + 3]);
            }
        }
        // Without its lower bend, and as one flat strip.
        self.tris_soon(first, [&[], &[0, 6, 1, 1, 6, 7, 1, 7, 2, 2, 7, 8, 2, 8, 0, 0, 8, 6, 6, 9, 7, 7, 9, 10, 7, 10, 8, 8, 10, 11, 8, 11, 6, 6, 11, 9], &[0, 6, 1, 1, 6, 7]]);
    }
    /// The shade around its foot, as low plants throw none of their own.
    fn shade(&mut self, p: &Plant, at: DVec2, wide: f32) {
        let first = self.b.v.len() as u32;
        for (x, z) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let q = at + DVec2::new(x as f64 - 0.5, z as f64 - 0.5) * wide as f64;
            let on = Vec3::new((q.x - self.corner.x) as f32, self.s.value(&self.s.height, q) + 0.05, (q.y - self.corner.y) as f32);
            let mut v = crate::draw::vertex(on, Vec3::Y, Vec2::new(p.own + x, 0.0), [part::SHADE * 17, byte(z), 0, p.sort * 17]);
            v.shade[0] = 128;
            self.b.v.push(v);
        }
        self.stands(4, p.high, p.rise);
        let both = [0, 2, 1, 0, 3, 2];
        self.tris(first, [&both, &both, &[]]);
    }
    /// `fine` leaves have eight triangles and bend twice, others four.
    fn leaf(&mut self, p: &Plant, l: &Leaf, part: u8, fine: bool) {
        let (sin, cos) = libm::sincosf(l.turn);
        let (out, side) = (Vec3::new(cos, 0.0, sin), Vec3::new(-sin, 0.0, cos));
        let (s, c) = libm::sincosf(l.lift);
        let half = l.long * 0.5;
        let elbow = l.from + (out * c + Vec3::Y * s) * half;
        let (s, c) = libm::sincosf(l.lift - l.droop);
        let tip = elbow + (out * c + Vec3::Y * s) * half;
        let rib = [l.from, elbow, tip];
        let rows: &[(usize, f32)] = if fine { &[(0, 0.5), (1, 1.0), (2, 0.28)] } else { &[(0, 0.0), (1, 1.0), (2, 0.0)] };
        let first = self.b.v.len() as u32;
        for &(i, wide) in rows {
            let along = (rib[(i + 1).min(2)] - rib[i.max(1) - 1]).normalize_or(out);
            let up = along.cross(-side).normalize_or(Vec3::Y);
            let up = if up.y < 0.0 && l.droop < 1.2 { -up } else { up };
            for k in if wide > 0.0 { &[-1.0f32, 0.0, 1.0][..] } else { &[0.0][..] } {
                // The two halves face a little away from each other.
                let at = rib[i] + (side + up * l.fold) * (*k * wide * l.wide * 0.5);
                let normal = up - side * (*k * l.fold);
                self.point(p, (at, normal), (0.5 + 0.5 * k * wide, i as f32 / 2.0), part, l.dry, lerp(0.62, 1.0, i as f32 / 2.0));
            }
        }
        // Also as four triangles, soon, and as two.
        let tris: [&[u32]; 3] = if fine { [&[0, 1, 3, 1, 4, 3, 1, 2, 4, 2, 5, 4, 3, 4, 6, 4, 7, 6, 4, 5, 7, 5, 8, 7], &[1, 4, 3, 1, 5, 4, 3, 4, 7, 4, 5, 7], &[1, 5, 3, 3, 5, 7]] } else { [&[0, 2, 1, 0, 3, 2, 1, 2, 4, 2, 3, 4], &[0, 3, 1, 1, 3, 4], &[]] };
        self.tris_soon(first, tris);
    }
    /// A head of petals and seeds. `to` is where it looks, `flare` how far its petals stand forward, or below 0 back.
    fn head(&mut self, p: &Plant, neck: Vec3, to: Vec3, wide: f32, flare: f32, dry: f32, own: u32) {
        let to = to.normalize_or(Vec3::Y);
        let x = to.cross(Vec3::Y).normalize_or(Vec3::X);
        let y = x.cross(to);
        let around = |k: usize| { let (s, c) = libm::sincosf(k as f32 * std::f32::consts::TAU / SIDES as f32); (x * c + y * s, c, s) };
        let middle = neck + to * wide * 0.2;
        let face = self.point(p, (middle + to * wide * 0.13, to), (0.5, 0.5), part::FACE, dry, 1.0);
        for k in 0..SIDES {
            let (out, c, s) = around(k);
            self.point(p, (middle + to * wide * 0.07 + out * wide * 0.5, to + out * 0.35), (0.5 + 0.25 * c, 0.5 + 0.25 * s), part::FACE, dry, 1.0);
        }
        for k in 0..SIDES {
            let (out, c, s) = around(k);
            // No two petals bend the same way.
            let wave = ((own.wrapping_mul(31).wrapping_add(k as u32 * 77) >> 2) % 16) as f32 / 16.0 - 0.5;
            self.point(p, (middle + to * wide * (flare + 0.24 * wave) + out * wide, to + out * (0.25 - flare)), (0.5 + 0.5 * c, 0.5 + 0.5 * s), part::FACE, dry, 1.0);
        }
        let n = SIDES as u32;
        for k in 0..n {
            let (a, b) = (face + 1 + k, face + 1 + (k + 1) % n);
            let all = [face, a, b, a, a + n, b, b, a + n, b + n];
            self.b.idx.extend(all);
            // The ring of petals stays longest, it is what one sees of a field.
            self.simple[0].extend(all);
            for simple in &mut self.simple[1..] {
                simple.extend([face, a + n, b + n]);
            }
        }
        // Thick and green behind.
        let back = self.point(p, (neck - to * wide * 0.12, -to), (0.5, 0.5), part::BACK, dry, 0.8);
        for k in 0..SIDES {
            let (out, c, s) = around(k);
            self.point(p, (middle + to * wide * 0.03 + out * wide * 0.6, out - to * 0.5), (0.5 + 0.3 * c, 0.5 + 0.3 * s), part::BACK, dry, 0.85);
        }
        for k in 0..n {
            let cone = [0, 1 + (k + 1) % n, 1 + k];
            self.tris(back, [&cone, &cone, &[]]);
        }
    }

    /// A sunflower. `age` is 0 for a bud, 0.3 in full bloom, 0.65 heavy with seeds, and 1 when it has dried up. `east` is where
    /// most of the field looks.
    pub(crate) fn sunflower(&mut self, at: DVec2, high: f32, age: f32, east: f32, lies: f32, rng: &mut Rng) {
        let own = rng.next() as u32;
        let dead = smoothstep(0.78, 0.95, age);
        let looks = if lies > 0.0 { rng.range(0.0, 6.28) } else { east + rng.range(-1.2, 1.2) + if rng.f() < 0.15 { 2.5 } else { 0.0 } };
        // Along `ahead` it leans, and its head hangs.
        let p = self.plant(at, looks, if lies > 0.0 { 0.45 } else { high * 1.05 }, lies, sort::SUNFLOWER, own);
        let size = high / 1.6;
        let thick = lerp(0.021, 0.028, rng.f()) * size.max(0.6) * lerp(1.0, 0.8, dead);
        // It bows forward under its head, a little sideways too, and some old ones have snapped.
        let snapped = dead > 0.5 && rng.f() < 0.3;
        let (lean, aside) = (rng.range(0.02, 0.14) + 0.1 * age, rng.range(-0.12, 0.12));
        let heavy = smoothstep(0.35, 0.85, age);
        let bend = if snapped { rng.range(0.5, 0.75) } else { lerp(0.93, 0.87, heavy) };
        if lies == 0.0 {
            self.shade(&p, at, high * lerp(0.9, 0.5, dead));
        }
        let line = |t: f32| Vec3::new(aside * libm::sinf(t * 3.0) * high, t * high, -lean * t * t * high);
        let hook = lerp(0.06, 0.16, heavy) * size + if snapped { 0.12 } else { 0.0 };
        let crest = line(bend);
        let neck = crest + Vec3::new(rng.range(-0.05, 0.05), if snapped { -0.3 } else { lerp(0.09, -0.03, heavy) } * size, -hook);
        self.stem(&p, &[(line(0.0), thick * 1.25), (line(0.5 * bend), thick), (crest, thick * 0.85), (neck, thick * 0.7)], dead.max(0.25 * age));
        // Up while it blooms, level later, and at the end it looks at the ground.
        let nod = if snapped { -1.3 } else { lerp(0.95, -0.95, smoothstep(0.05, 1.0, age)) + rng.range(-0.3, 0.3) };
        let (sin, cos) = libm::sincosf(nod);
        let to = Vec3::new(rng.range(-0.25, 0.25), sin, -cos);
        let wide = size.max(0.7) * rng.range(0.2, 0.27) * if age < 0.1 { 0.6 } else { lerp(1.0, 0.8, dead) };
        self.head(&p, neck, to, wide, lerp(0.22, -0.16, smoothstep(0.1, 0.6, age)), age, own);

        let many = if dead > 0.5 { 5 } else { 8 };
        let start = rng.range(0.0, 6.28);
        for i in 0..many {
            let t = (i as f32 + rng.range(0.1, 0.9)) / many as f32;
            // The lowest wither first and hang; the ones near the head are small.
            let dry = (dead * rng.range(0.75, 1.0)).max(smoothstep(0.42, 0.0, t) * rng.range(0.2, 1.0) * (0.4 + age));
            let long = size * lerp(0.62, 0.32, (t - 0.3).max(0.0) / 0.7) * rng.range(0.8, 1.15) * lerp(1.0, 0.8, dry);
            let limp = smoothstep(0.35, 0.9, dry);
            self.leaf(&p, &Leaf {
                from: line(lerp(0.1, 0.9, t) * bend),
                turn: start + i as f32 * 2.4 + rng.range(-0.35, 0.35),
                long,
                wide: long * rng.range(0.92, 1.12) * lerp(1.0, 0.55, limp),
                lift: lerp(rng.range(0.25, 0.7), -0.75, limp),
                droop: lerp(rng.range(0.6, 1.15), 0.6, limp),
                fold: rng.range(0.12, 0.3) + 0.4 * limp,
                dry,
            }, part::LEAF, dead < 0.5 && i + 2 < many || i % 2 == 1);
        }
    }
    /// A weed as high as a knee, such as dock: long leaves from one root, and some have a stalk of rusty seeds.
    pub(crate) fn dock(&mut self, at: DVec2, high: f32, dry: f32, rng: &mut Rng) {
        let own = rng.next() as u32;
        let p = self.plant(at, rng.range(0.0, 6.28), high, 0.0, sort::LEAFY, own);
        let many = 5 + rng.below(3);
        let start = rng.range(0.0, 6.28);
        for i in 0..many {
            let long = high * rng.range(0.6, 1.0);
            self.leaf(&p, &Leaf { from: Vec3::Y * 0.02, turn: start + (i as f32 + rng.range(-0.25, 0.25)) * std::f32::consts::TAU / many as f32, long, wide: long * rng.range(0.44, 0.6), lift: rng.range(0.7, 1.2), droop: rng.range(0.7, 1.3), fold: rng.range(0.2, 0.4), dry: (dry * rng.range(0.3, 1.3)).min(1.0) }, part::BLADE, false);
        }
        if rng.f() < 0.45 {
            let tip = Vec3::new(rng.range(-0.12, 0.12), 1.0, rng.range(-0.12, 0.12)) * high;
            let first = self.b.v.len() as u32;
            for (t, r) in [(0.3, 0.012), (0.55, 0.045), (1.0, 0.006)] {
                for k in 0..3 {
                    let (s, c) = libm::sincosf(k as f32 * 2.0944);
                    let out = Vec3::new(c, 0.0, s);
                    self.point(&p, (tip * t + out * r, out + Vec3::Y * 0.3), (k as f32 / 3.0, t), part::SPIKE, dry, 1.0);
                }
            }
            for a in 0..6 {
                let b = a / 3 * 3 + (a + 1) % 3;
                let side = [a, a + 3, b, b, a + 3, b + 3];
                self.tris(first, [&side, &side, if a % 3 == 0 { &side } else { &[] }]);
            }
        }
    }
    /// A root crop that has shot up: five or six leaves with thick ribs around one crown.
    fn beet(&mut self, at: DVec2, size: f32, dry: f32, rng: &mut Rng) {
        let own = rng.next() as u32;
        let p = self.plant(at, 0.0, 0.4 * size, 0.0, sort::LEAFY, own);
        let many = 5 + rng.below(2);
        let start = rng.range(0.0, 6.28);
        for i in 0..many {
            let long = size * rng.range(0.36, 0.56);
            self.leaf(&p, &Leaf { from: Vec3::Y * 0.03, turn: start + (i as f32 + rng.range(-0.3, 0.3)) * std::f32::consts::TAU / many as f32, long, wide: long * rng.range(0.75, 0.95), lift: rng.range(0.65, 1.2), droop: rng.range(0.5, 1.1), fold: rng.range(0.15, 0.4), dry: if rng.f() < 0.15 { 0.8 } else { dry * rng.f() } }, part::BEET, false);
        }
    }
}

/// The finished mesh of a square. With modelled plants in it, it is cut into `cuts` times `cuts` pieces, each with simpler versions
/// for farther away that the renderer picks by itself.
pub(crate) fn mesh(b: Build, simple: [Vec<u32>; 3], size: f64, cuts: usize) -> Option<Arc<Mesh>> {
    if b.idx.is_empty() {
        return None;
    }
    let mut m = Mesh::new(b.v, b.idx);
    if simple[1].is_empty() {
        return Some(Arc::new(m));
    }
    let cell = |v: f32| ((v as f64 / size * cuts as f64) as usize).min(cuts - 1);
    let piece = |i: u32| { let p = m.vertices[i as usize].position; cell(p[0]) + cuts * cell(p[2]) };
    let mut chunks = vec![Chunk { indices: vec![], levels: ERRORS.map(|error| Level { error, indices: vec![] }).into() }; cuts * cuts];
    for t in m.indices.chunks_exact(3) {
        let c = &mut chunks[piece(t[0])];
        c.indices.extend(t);
        // Cards are the same in all of them.
        if m.vertices[t[0] as usize].uv[0] < (MODELLED * 2) as f32 {
            c.levels.iter_mut().for_each(|l| l.indices.extend(t));
        }
    }
    for (i, tris) in simple.iter().enumerate() {
        tris.chunks_exact(3).for_each(|t| chunks[piece(t[0])].levels[i].indices.extend(t));
    }
    chunks.retain(|c| !c.indices.is_empty());
    // Where no plant has a shape between.
    chunks.iter_mut().filter(|c| c.levels[0].indices.len() == c.indices.len()).for_each(|c| drop(c.levels.remove(0)));
    m.chunks = chunks;
    Some(Arc::new(m))
}

/// How a place in a field has fared, each from 0 to 1.
struct Fared {
    /// How well it grows.
    lush: f32,
    /// How much the weeds have taken over.
    weeds: f32,
    /// How bare it is.
    gaps: f32,
    /// How far rain and boars have laid it flat.
    laid: f32,
}
fn fared(seed: u64, p: DVec2) -> Fared {
    let n = |k: u64, wide: f64| noise(seed ^ k, p.x / wide, p.y / wide);
    let small = n(351, 3.1);
    Fared {
        lush: (0.5 + 0.62 * n(350, 24.0) + 0.28 * n(352, 7.0)).clamp(0.0, 1.0),
        weeds: smoothstep(0.08, 0.5, n(331, 21.0) + 0.45 * n(353, 6.0) + 0.12 * small),
        gaps: smoothstep(0.28, 0.58, n(354, 9.0) + 0.55 * small),
        laid: smoothstep(0.26, 0.42, n(355, 13.0) + 0.3 * n(356, 4.0)),
    }
}

/// Crops were sown in rows, each field in its own direction; the shader of the ground has the same.
/// `reaped` are places where somebody has mown, `covered` those where nothing stands at all.
pub(crate) fn crops(f: &mut Field, land: &Land, s: &Surface, size: f64, plain: bool, reaped: &dyn Fn(DVec2) -> bool, covered: &dyn Fn(DVec2) -> bool) {
    let (seed, corner) = (land.seed, f.corner);
    for crop in 1..=6 {
        if !s.crop.iter().any(|c| (c * 6.0 + 0.5) as i32 == crop) {
            continue;
        }
        let (sin, cos) = libm::sincosf(crop as f32 * 1.7 + 0.4);
        let (across, along) = (DVec2::new(cos as f64, sin as f64), DVec2::new(-sin as f64, cos as f64));
        let sunny = crop == 5 && plain;
        let (gap, long) = match crop { 1 => (0.62, 0.9), 5 if !sunny => (0.75, 0.9), 5 => (0.92, 0.92), 3 => (0.9, 0.85), 4 => (1.25, 1.9), _ => (1.7, 1.7) };
        let middle = corner + size / 2.0;
        let (row, step) = (middle.dot(across) / gap, middle.dot(along) / long);
        let (rows, steps) = ((size * 0.71 / gap) as i64 + 2, (size * 0.71 / long) as i64 + 2);
        for i in -rows..=rows {
            for j in -steps..=steps {
                let (i, j) = (row.floor() as i64 + i, step.floor() as i64 + j);
                let at = across * i as f64 * gap + along * (j as f64 + (i & 1) as f64 * 0.5) * long;
                let q = at - corner;
                if q.min_element() < 0.0 || q.max_element() >= size || s.other_crop(at, crop) || covered(at) {
                    continue;
                }
                // Seed fell beyond the last row, and the first rows were thin: the edge comes and goes by metres.
                let inside = s.value(&s.hedge, at);
                if inside < 0.2 {
                    continue;
                }
                let bay = 1.7 + 2.6 * noise(seed ^ 357, at.x / 7.0, at.y / 7.0);
                let mut rng = Rng::new(seed ^ 330 ^ crop as u64, i, j);
                let rim = smoothstep(bay + 1.8, bay - 0.6, inside);
                let fared = fared(seed, at);
                // Old rows still show where it grows well. Elsewhere it has sown itself anywhere.
                let loose = lerp(0.18, 0.62, smoothstep(0.75, 0.3, fared.lush).max(fared.weeds));
                let at = at + across * (rng.range(-loose, loose) * gap as f32 * 0.9) as f64 + along * (rng.range(-0.62, 0.62) * long as f32) as f64;
                let cut = reaped(at);
                let tone = rng.range(0.84, 1.14) * lerp(0.9, 1.08, fared.lush);
                let turn = libm::atan2f(along.y as f32, along.x as f32);
                let dice = rng.f();
                if cut {
                    if (crop == 1 || crop == 5) && dice > 0.05 + 0.6 * fared.gaps.max(rim) {
                        stubble(f, at, across, turn, (gap, long), tone, &mut rng);
                    }
                    continue;
                }
                let grain = crop == 1 || crop == 5 && !sunny;
                if dice < fared.gaps * if grain { 0.6 } else { 0.85 } {
                    // Bare, but for a tuft here and there.
                    match rng.f() {
                        d if d < 0.6 => grass(f, at, rng.range(0.25, 0.65), &mut rng),
                        d if d < 0.72 => weed(f, seed, at, fared.lush, &mut rng),
                        _ => {}
                    }
                    continue;
                }
                if crop != 6 && crop != 2 && rng.f() < fared.weeds * if grain { 0.55 } else { 0.78 } + rim * 0.65 + if crop == 4 { 0.22 } else { 0.04 } {
                    weed(f, seed, at, fared.lush, &mut rng);
                    continue;
                }
                if rng.f() < rim * 0.6 {
                    continue;
                }
                match crop {
                    1 | 5 if !sunny => {
                        let color = if crop == 1 { "#c4a766" } else { "#8a9550" };
                        let tall = if crop == 1 { rng.range(0.85, 1.1) } else { rng.range(0.6, 0.85) } * lerp(0.7, 1.15, fared.lush);
                        let own = rng.next() as u32;
                        if rng.f() < fared.laid * 0.9 {
                            // Laid flat, all roughly one way, and bleached.
                            let way = 6.0 * noise(seed ^ 358, at.x / 9.0, at.y / 9.0) + rng.range(-0.5, 0.5);
                            f.card(at, way, rng.range(1.2, 2.0), tall * 0.34, rng.range(1.9, 2.9), ink(color, tone * 1.06, sort::GRAIN), own);
                            f.card(at + along * 0.4, way + rng.range(-0.7, 0.7), rng.range(1.0, 1.7), tall * 0.45, rng.range(1.3, 2.0), ink(color, tone * 0.98, sort::GRAIN), own + 1);
                        } else {
                            // Tufts that spread from their root, one along the row and others across it.
                            for (i, (aside, lean)) in [(0.0, 0.3), (1.0, -0.35), (2.1, 0.45)].into_iter().enumerate() {
                                let (wide, high) = (rng.range(0.75, 1.35), tall * rng.range(0.82, 1.08));
                                let at = at + along * rng.range(-0.3, 0.3) as f64 + across * rng.range(-0.15, 0.15) as f64;
                                f.card(at, turn + aside + rng.range(-0.45, 0.45), wide, high, lean * rng.range(0.6, 1.6), ink(color, tone * rng.range(0.9, 1.08), sort::GRAIN), own + i as u32 * 3);
                            }
                            if rng.f() < 0.12 {
                                grass(f, at, tall * rng.range(0.5, 0.9), &mut rng);
                            }
                        }
                    }
                    5 => {
                        let tall = lerp(1.0, 2.1, fared.lush * 0.72 + 0.28 * rng.f());
                        // Whole corners of the field are further on than others.
                        let ahead = 0.36 + 0.4 * noise(seed ^ 359, at.x / 17.0, at.y / 17.0) + 0.12 * (1.0 - fared.lush);
                        let age = match rng.f() { d if d < 0.09 => 0.0, d if d < 0.27 => 1.0, _ => (ahead + rng.range(-0.3, 0.3)).clamp(0.12, 0.76) };
                        let lies = if rng.f() < 0.045 + 0.4 * fared.laid { rng.range(0.72, 1.0) } else { 0.0 };
                        let tall = tall * if age == 0.0 { 0.7 } else { 1.0 };
                        f.sunflower(at, tall, if lies > 0.0 { age.max(0.6) } else { age }, -1.25, lies, &mut rng);
                        // Seedlings and grass around its foot.
                        if rng.f() < 0.45 {
                            grass(f, at + DVec2::new(0.35, -0.3), rng.range(0.3, 0.75), &mut rng);
                        }
                    }
                    4 => f.pair(at, turn + rng.range(-0.35, 0.35), long as f32 * rng.range(0.4, 1.1), rng.range(0.12, 0.27) * lerp(0.7, 1.2, fared.lush), rng.range(0.3, 0.6), ink("#b89f68", tone, sort::GRAIN), rng.next() as u32),
                    3 => {
                        if rng.f() > 0.12 {
                            f.beet(at, rng.range(0.8, 1.45) * lerp(0.75, 1.3, fared.lush), 0.7 * (1.0 - fared.lush), &mut rng);
                        }
                    }
                    // Ploughed for the last time, and since then weeds have come up between the clods.
                    2 if rng.f() > 0.25 + 0.55 * fared.weeds => {}
                    _ => weed(f, seed, at, fared.lush, &mut rng),
                }
            }
        }
    }
}

/// Straws a hand high in close rows, and what fell beside the scythe.
fn stubble(f: &mut Field, at: DVec2, across: DVec2, turn: f32, (gap, long): (f64, f64), tone: f32, rng: &mut Rng) {
    let straw = |tone: f32| ink("#cfb377", tone, sort::GRAIN);
    let own = rng.next() as u32;
    let many = (gap / 0.38).round();
    for n in 0..many as i32 {
        let at = at + across * (((n as f64 + 0.5) / many - 0.5) * gap + rng.range(-0.06, 0.06) as f64);
        f.pair(at, turn, long as f32 * rng.range(0.8, 1.3), rng.range(0.15, 0.27), 0.35, straw(tone), own + n as u32 * 5);
    }
    if rng.f() < 0.4 {
        // Almost flat on the ground.
        f.card(at + across * 0.3, turn + rng.range(-0.9, 0.9), rng.range(0.7, 1.6), 0.09, rng.range(5.0, 9.0), straw(tone * 1.08), own + 11);
    }
}
fn grass(f: &mut Field, at: DVec2, high: f32, rng: &mut Rng) {
    let tone = rng.range(0.42, 0.6);
    f.pair(at, rng.range(0.0, 6.28), rng.range(0.7, 1.4), high, rng.range(0.4, 0.8), colored(Vec3::new(tone * rng.range(0.95, 1.15), tone, tone * 0.9), sort::GRASS), rng.next() as u32);
}
/// What nobody has sown: grass mostly, docks in groups, and drifts of poppies or cornflowers.
fn weed(f: &mut Field, seed: u64, at: DVec2, lush: f32, rng: &mut Rng) {
    let n = |k: u64, wide: f64| noise(seed ^ k, at.x / wide, at.y / wide);
    let dice = rng.f();
    if dice < 0.1 + 0.5 * smoothstep(0.05, 0.35, n(360, 8.0)) {
        f.dock(at, rng.range(0.45, 1.0) * lerp(0.75, 1.2, lush), 0.6 * rng.f(), rng);
        return;
    }
    grass(f, at, rng.range(0.35, 0.95) * lerp(0.7, 1.2, lush), rng);
    if rng.f() < 0.08 + 0.75 * smoothstep(0.0, 0.3, n(361, 12.0)) {
        let color = if n(362, 30.0) + rng.range(-0.15, 0.15) > 0.0 { "#c4301f" } else { "#5b7fd0" };
        f.pair(at + DVec2::new(0.2, 0.15), rng.range(0.0, 3.0), rng.range(0.7, 1.2), rng.range(0.45, 0.85), rng.range(0.4, 0.8), ink(color, rng.range(0.85, 1.05), sort::FLOWER), rng.next() as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(s: &Surface) -> Field<'_> {
        Field { b: Build::default(), s, corner: DVec2::ZERO, simple: Default::default(), near: true }
    }

    #[test]
    fn a_square_is_cut_without_losing_anything() {
        let s = Surface::level(DVec2::splat(-8.0), 2.0, 40);
        let mut f = field(&s);
        for i in 0..40 {
            let at = DVec2::new((i % 8) as f64 * 8.0 + 2.0, (i / 8) as f64 * 12.0 + 2.0);
            f.sunflower(at, 1.6, (i % 5) as f32 / 4.0, 0.0, if i % 9 == 0 { 0.9 } else { 0.0 }, &mut Rng::new(3, i, 0));
            f.dock(at + 1.0, 0.7, 0.3, &mut Rng::new(4, i, 0));
            f.beet(at - 1.0, 1.0, 0.3, &mut Rng::new(5, i, 0));
            f.pair(at + 2.0, 0.0, 1.0, 0.5, 0.5, colored(Vec3::ONE, sort::GRASS), 7);
        }
        let all = f.b.idx.len();
        let m = mesh(f.b, f.simple, 64.0, 2).unwrap();
        assert_eq!(m.chunks.len(), 4);
        assert_eq!(m.chunks.iter().map(|c| c.indices.len()).sum::<usize>(), all);
        for c in &m.chunks {
            let sizes: Vec<_> = [c.indices.len()].into_iter().chain(c.levels.iter().map(|l| l.indices.len())).collect();
            assert!(sizes.len() == 4 && sizes[1] < sizes[0] * 7 / 10 && sizes[2] < sizes[1] && sizes[3] < sizes[0] * 4 / 10 && sizes[3] > 0, "{sizes:?}");
            assert!(c.indices.iter().chain(c.levels.iter().flat_map(|l| &l.indices)).all(|i| (*i as usize) < m.vertices.len()));
        }
    }

    #[test]
    fn a_sunflower_costs_little_and_stands_up() {
        let s = Surface::level(DVec2::splat(-8.0), 2.0, 9);
        for i in 0..60 {
            let mut f = field(&s);
            f.sunflower(DVec2::ZERO, 1.6, i as f32 / 59.0, 0.0, 0.0, &mut Rng::new(3, i, 0));
            assert!(f.b.idx.len() / 3 <= 120, "{} triangles", f.b.idx.len() / 3);
            let top = f.b.v.iter().map(|v| v.position[1]).fold(0.0, f32::max);
            assert!((0.7..2.1).contains(&top), "{top} m high at {i}");
            // Everything of it is one plant to the wind.
            assert!(f.b.v.iter().all(|v| (v.uv[0] / 2.0) as u32 >= MODELLED && (0.0..=1.0).contains(&v.uv[1])));
        }
    }
}
