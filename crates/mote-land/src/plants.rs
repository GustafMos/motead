//! Low plants and stones near the camera: grass, flowers, ferns, reeds, crops in rows, bushes, boulders.
//!
//! Each plant is one or two upright cards. Vertices of plants carry in `uv.y` the height along the card and
//! in `uv.x` a number of its own times two plus the place across the card. `color.a` times 15 is one of
//! [`sort`], and the color is that of its blossom, grain or leaves; grass is given the color of the ground
//! by its shader. Numbers from 512 on are stiff: stubble, mushrooms, dead branches, vines on their wire. The last three
//! values of `shade` say how high a plant is and how the ground rises under it, for `bent` in a shader. Stones have moss in
//! `color.a`.

use crate::floor::{deadwood, needles, passage};
use crate::draw::{byte, kind, paint, vertex, Build};
use crate::ground::{Land, Surface, CHUNK};
use crate::noise::{lerp, noise, smoothstep, Rng};
use crate::relief::mix;
use mote_core::glam::{DVec2, Vec2, Vec3};

/// Sorts of plants in `color.a`.
pub mod sort {
    pub const GRASS: u8 = 0;
    pub const FLOWER: u8 = 1;
    pub const FERN: u8 = 2;
    pub const GRAIN: u8 = 3;
    pub const REED: u8 = 4;
    pub const LEAFY: u8 = 5;
    pub const SUNFLOWER: u8 = 6;
    /// They come in autumn.
    pub const MUSHROOM: u8 = 7;
    /// A dead branch that lies on the ground.
    pub const BRANCH: u8 = 8;
    /// A low shrub with small leaves, such as bilberries.
    pub const SHRUB: u8 = 9;
    pub const VINE: u8 = 10;
    /// A wild plant with a name, see `flora.rs`: red is its number in the file, green and blue when it begins and ends to be
    /// seen, in quarters of a year times 60.
    pub const WILD: u8 = 11;
}

/// A stone too large to be overlooked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RockAt {
    pub at: DVec2,
    pub y: f32,
    /// Half its width, height and depth.
    pub half: Vec3,
    pub turn: f32,
    pub seed: u64,
}

/// Squares for boulders, in metres.
const ROCK: i32 = 6;

impl Land {
    /// Boulders of a chunk. `s` is its surface at any fineness.
    pub fn rocks(&self, c: (i32, i32), s: &Surface) -> Vec<RockAt> {
        let built = self.built();
        let many = CHUNK / ROCK;
        let corner = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        let mut out = vec![];
        for k in 0..many * many {
            let mut rng = Rng::new(self.seed ^ 311, (c.0 * many + k % many) as i64, (c.1 * many + k / many) as i64);
            let at = corner + (DVec2::new((k % many) as f64, (k / many) as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * ROCK as f64;
            let (chance, size) = (rng.f(), rng.f());
            let y = s.value(&s.height, at);
            let (river, stony) = (s.value(&s.river, at), s.value(&s.stony, at));
            if y < -1.5 || s.value(&s.road, at) < 1.5 || s.value(&s.paved, at) > 0.2 || s.value(&s.hedge, at) > 0.0 && s.value(&s.crop, at) > 0.0 {
                continue;
            }
            let steep = s.slope(at);
            // They lie together, below cliffs and where the soil is thin.
            let heap = smoothstep(0.05, 0.6, noise(self.seed ^ 312, at.x / 46.0, at.y / 46.0));
            let shore = smoothstep(6.0, 1.5, y.abs()) * stony;
            let bank = smoothstep(9.0, 0.0, river.abs()) * 0.35;
            let want = (0.02 + heap * (stony * 0.75 + smoothstep(0.25, 0.7, steep) * 0.5 + smoothstep(1100.0, 1700.0, y) * 0.3)).max(shore * 0.5 * (0.3 + heap)).max(bank);
            if chance > want || self.near_houses.at(at).iter().any(|h| self.houses[*h as usize].distance(at) < 3.5) || built.is_near(at, 3.5) || self.relief.isles.iter().any(|i| i.keeps_clear(at)) || self.relief.havens.iter().any(|h| h.ground(at, 1.0).is_some_and(|g| g.1 > 0.0) || h.masonry.level(at).is_some_and(|(d, _)| d < 5.0)) {
                continue;
            }
            // Many small ones, few as large as a cart.
            let large = lerp(0.38, 1.4 + stony * 1.3 + steep.min(1.0) * 1.8, size * size * size) * if river < 6.0 && y > 3.0 { 0.7 } else { 1.0 };
            if large > 0.7 && self.network.shelves.iter().any(|c| c.0.distance(at) < c.1 as f64 + 4.0) {
                continue;
            }
            let half = Vec3::new(large * rng.range(0.8, 1.35), large * rng.range(0.55, 1.0), large * rng.range(0.75, 1.1));
            out.push(RockAt { at, y: y - half.y * 0.25, half, turn: rng.range(0.0, 6.28), seed: rng.next() });
        }
        out
    }
}

fn colored(color: Vec3, sort: u8) -> [u8; 4] {
    [byte(color.x), byte(color.y), byte(color.z), sort * 17]
}
fn ink(color: &str, tone: f32, sort: u8) -> [u8; 4] {
    let c = paint(color, tone, 0.0);
    [c[0], c[1], c[2], sort * 17]
}

struct Field<'a> {
    b: Build,
    s: &'a Surface,
    corner: DVec2,
}
impl Field<'_> {
    /// Two cards from one root that lean apart, so that they are seen from above too.
    fn pair(&mut self, at: DVec2, turn: f32, wide: f32, high: f32, lean: f32, color: [u8; 4], own: u32) {
        self.card(at, turn, wide, high, lean, color, own);
        self.card(at, turn, wide * 0.92, high * 0.9, -lean * 0.85, color, own + 1);
    }
    /// A card that stands on the ground, from its middle, its direction, its width and its height.
    fn card(&mut self, at: DVec2, turn: f32, wide: f32, high: f32, lean: f32, color: [u8; 4], own: u32) {
        let (sin, cos) = libm::sincosf(turn);
        let side = DVec2::new(cos as f64, sin as f64) * wide as f64 / 2.0;
        let back = Vec3::new(-sin, 0.0, cos) * lean * high;
        let foot = |p: DVec2| Vec3::new((p.x - self.corner.x) as f32, self.s.value(&self.s.height, p) - 0.05, (p.y - self.corner.y) as f32);
        let (p, q) = (foot(at - side), foot(at + side));
        // What leans uphill leans less, or it would lie in the slope.
        let rise = self.s.rise(at);
        let up = back + Vec3::Y * (high + rise.dot(Vec2::new(back.x, back.z)).max(0.0));
        // Grass spreads from its root. Reeds do so in their shader, where stalks stay straight.
        let (l, r) = if color[3] / 17 <= sort::FLOWER { (p.lerp(q, 0.36), p.lerp(q, 0.64)) } else { (p, q) };
        let kind = color[3] / 17;
        let stiff = kind == sort::MUSHROOM || kind == sort::VINE || kind == sort::GRAIN && high < 0.3;
        let u = (own % 512 + if stiff { 512 } else { 0 }) as f32 * 2.0;
        // They are lit as the ground is, on both sides.
        let normal = (Vec3::Y + back.normalize_or(Vec3::ZERO) * 0.25).normalize();
        self.b.quad_with([normal; 4], [l, r, q + up, p + up], [Vec2::new(u, 0.0), Vec2::new(u + 1.0, 0.0), Vec2::new(u + 1.0, 1.0), Vec2::new(u, 1.0)], color, [0.75, 0.75, 1.0, 1.0]);
        self.stands(4, high, rise);
    }
    /// Tell the shader how high the plant of the last vertices is, and how the ground rises under it, so that it can bend
    /// (`bent` in mesh.wgsl): a byte for 4 metres of height, and one each for a rise of -2 to 2 along x and z.
    fn stands(&mut self, vertices: usize, high: f32, rise: Vec2) {
        let first = self.b.v.len() - vertices;
        for v in &mut self.b.v[first..] {
            v.shade[1..].copy_from_slice(&[byte(high / 4.0), byte((rise.x * 0.25) + 128.0 / 255.0), byte((rise.y * 0.25) + 128.0 / 255.0)]);
        }
    }
    /// One frond of a fern: up from the root, and over.
    fn frond(&mut self, at: DVec2, turn: f32, long: f32, color: [u8; 4], own: u32) {
        let (sin, cos) = libm::sincosf(turn);
        let rise = self.s.rise(at);
        let (out, side) = (Vec3::new(cos, 0.0, sin), Vec3::new(-sin, rise.dot(Vec2::new(-sin, cos)), cos) * long * 0.17);
        let foot = Vec3::new((at.x - self.corner.x) as f32, self.s.value(&self.s.height, at) - 0.03, (at.y - self.corner.y) as f32);
        let uphill = rise.dot(Vec2::new(cos, sin)).max(0.0);
        let bow = [(0.0, 0.0), (0.5, 0.52), (1.0, 0.42)].map(|(o, u)| foot + (out * o + Vec3::Y * (u + uphill * o)) * long);
        let u = (own % 512) as f32 * 2.0;
        for (i, lean) in [0.75, -0.1].into_iter().enumerate() {
            let (p, q, v) = (bow[i], bow[i + 1], i as f32 * 0.5);
            let normal = (Vec3::Y - out * lean * 0.4).normalize();
            self.b.quad_with([normal; 4], [p - side, p + side, q + side, q - side], [Vec2::new(u, v), Vec2::new(u + 1.0, v), Vec2::new(u + 1.0, v + 0.5), Vec2::new(u, v + 0.5)], color, [0.45 + v, 0.45 + v, 0.75 + v * 0.5, 0.75 + v * 0.5]);
        }
        self.stands(8, 0.42 * long, rise);
    }
    fn fern(&mut self, at: DVec2, turn: f32, long: f32, fronds: usize, color: [u8; 4], own: u32) {
        for i in 0..fronds {
            let k = own.wrapping_add(i as u32 * 7);
            self.frond(at, turn + (i as f32 + (k % 5) as f32 * 0.09) * std::f32::consts::TAU / fronds as f32, long * (0.75 + (k % 7) as f32 * 0.06), color, k);
        }
    }
    /// A card that lies on the ground.
    fn lying(&mut self, at: DVec2, turn: f32, long: f32, wide: f32, color: [u8; 4], own: u32) {
        let (sin, cos) = libm::sincosf(turn);
        let (along, side) = (DVec2::new(cos as f64, sin as f64) * long as f64 / 2.0, DVec2::new(-sin as f64, cos as f64) * wide as f64 / 2.0);
        let on = |p: DVec2| Vec3::new((p.x - self.corner.x) as f32, self.s.value(&self.s.height, p) + 0.06, (p.y - self.corner.y) as f32);
        let p = [on(at - along - side), on(at - along + side), on(at + along + side), on(at + along - side)];
        let u = (own % 512 + 512) as f32 * 2.0;
        self.b.quad_with([Vec3::Y; 4], p, [Vec2::new(u, 0.0), Vec2::new(u + 1.0, 0.0), Vec2::new(u + 1.0, 1.0), Vec2::new(u, 1.0)], color, [1.0; 4]);
    }
}

/// Blossoms of a neighbourhood: mostly one color, some of another.
const BLOSSOMS: [[&str; 3]; 5] = [["#f4f1e6", "#f2d64b", "#f4f1e6"], ["#f0cf3a", "#f0cf3a", "#e8edf4"], ["#8a63b8", "#c987c4", "#f4f1e6"], ["#d8402c", "#d8402c", "#5b7fd0"], ["#5f86d8", "#f4f1e6", "#e9a0c0"]];

/// Fine grass between the tufts of `plants`, for a camera so near the ground that one sees the earth between them.
pub(crate) fn turf(land: &Land, corner: DVec2, size: f64, mown: &[crate::draw::Mown]) -> Build {
    let seed = land.seed;
    let step = 2.0;
    let s = &land.surface(corner - step, step, (size / step) as usize + 3, crate::ground::For::Sight);
    let mut f = Field { b: Build::default(), s, corner };
    let houses: Vec<_> = land.near_houses.within(corner, corner + size).into_iter().map(|i| land.houses[i as usize]).collect();
    let works = land.built();
    let built = |p: DVec2| mown.iter().any(|m| m.0.distance(p) < m.1) || houses.iter().any(|h| h.distance(p) < 0.4) || works.has_floor(p, 0.4);
    let ways = land.ways(corner, corner + size, true);
    const CELL: f64 = 0.25;
    let many = (size / CELL) as i64;
    let first = (corner / CELL).floor();
    for k in 0..many * many {
        let (x, z) = (first.x as i64 + k % many, first.y as i64 + k / many);
        let mut rng = Rng::new(seed ^ 341, x, z);
        let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * CELL;
        let y = s.value(&s.height, at);
        let (river, paved) = (s.value(&s.river, at), s.value(&s.paved, at));
        if river < 0.3 || y < 1.4 || y > 1900.0 || s.value(&s.crop, at) > 0.0 && s.value(&s.hedge, at) > 0.0 {
            continue;
        }
        let road = s.value(&s.road, at);
        let road = if road < 6.0 { ways.at(at).map_or(road, |w| w.edge) } else { road };
        let patch = noise(seed ^ 322, at.x / 23.0, at.y / 23.0) * 0.5 + 0.5;
        let bare = smoothstep(0.55, 0.9, s.slope(at)).max(paved * 2.2).max(smoothstep(1500.0, 1850.0, y)).max(s.value(&s.stony, at) * smoothstep(0.6, 0.3, patch));
        // Thin beside roads and in the shade of woods, with small gaps everywhere.
        let gaps = 0.62 + 0.5 * noise(seed ^ 342, at.x / 1.7, at.y / 1.7);
        let want = gaps * (1.0 - bare) * smoothstep(0.1, 1.6, road) * lerp(1.0, 0.06, smoothstep(0.15, 0.5, s.value(&s.woods, at)));
        if rng.f() > want || built(at) {
            continue;
        }
        let own = rng.next() as u32;
        let tall = lerp(0.6, 1.15, smoothstep(0.35, 0.8, patch)) * lerp(0.6, 1.0, smoothstep(0.5, 4.0, road));
        let high = tall * rng.range(0.16, 0.42);
        let tone = rng.range(0.42, 0.6);
        let bloom = noise(seed ^ 323, at.x / 37.0, at.y / 37.0);
        let color = if rng.f() < smoothstep(-0.2, 0.4, bloom) * 0.09 {
            let sorts = &BLOSSOMS[(noise(seed ^ 324, at.x / 160.0, at.y / 160.0) * 2.4 + 2.5).clamp(0.0, 4.99) as usize];
            ink(sorts[rng.below(3)], rng.range(0.85, 1.1), sort::FLOWER)
        } else {
            colored(Vec3::new(tone * rng.range(0.92, 1.15), tone, tone * 0.9), sort::GRASS)
        };
        f.card(at, rng.range(0.0, 6.28), rng.range(0.4, 0.75), high, rng.range(-0.5, 0.5), color, own);
    }
    f.b
}

/// The low plants of a square with this corner.
pub(crate) fn plants(land: &Land, s: &Surface, corner: DVec2, size: f64, mown: &[crate::draw::Mown], thin: &crate::draw::Thin) -> Build {
    let seed = land.seed;
    let mut f = Field { b: Build::default(), s, corner };
    let houses: Vec<_> = land.near_houses.within(corner, corner + size).into_iter().map(|i| land.houses[i as usize]).collect();
    let mown: Vec<_> = mown.iter().filter(|m| m.0.clamp(corner, corner + size).distance(m.0) < m.1).collect();
    let works = land.built();
    let reaped = |p: DVec2| mown.iter().any(|m| m.2 && m.0.distance(p) < m.1);
    let covered = |p: DVec2| mown.iter().any(|m| !m.2 && m.0.distance(p) < m.1) || houses.iter().any(|h| h.distance(p) < 0.7) || works.has_floor(p, 0.7);
    // Nothing grows out of a quay.
    let built = |p: DVec2| reaped(p) || covered(p) || land.relief.havens.iter().any(|h| h.masonry.level(p).is_some_and(|(d, _)| d < 0.5));
    let warm = { let m = mix(&land.recipe, seed, corner + size / 2.0); let b = &land.recipe.bands[if m.2 < 0.5 { m.0 } else { m.1 }]; (b.stony > 0.6, b.relief < 60.0) };
    let isle = land.relief.isles.iter().any(|i| i.touches(corner + size / 2.0, corner + size / 2.0));
    let ways = land.ways(corner, corner + size, true);
    let cool = if warm.0 { 0.0 } else { needles(land, corner + size / 2.0) };
    const CELL: f64 = 1.15;
    let many = (size / CELL) as i64;
    let first = (corner / CELL).floor();
    for k in 0..many * many {
        let (x, z) = (first.x as i64 + k % many, first.y as i64 + k / many);
        let mut rng = Rng::new(seed ^ 321, x, z);
        let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * CELL;
        let y = s.value(&s.height, at);
        let (road, river, paved) = (s.value(&s.road, at), s.value(&s.river, at), s.value(&s.paved, at));
        if river < -1.2 || y < 1.3 || y > 1900.0 {
            continue;
        }
        // Between the points of the surface a path would be missed.
        let spot = (road < 6.0).then(|| ways.at(at)).flatten();
        let road = spot.map_or(road, |s| s.edge);
        // Nobody steps between the ruts of a track.
        if spot.is_some_and(|s| s.kind < 0.5 && s.edge < -1.15) {
            if rng.f() < 0.55 && !built(at) {
                let tone = rng.range(0.42, 0.56);
                f.pair(at, rng.range(0.0, 6.28), rng.range(0.4, 0.8), rng.range(0.12, 0.3), rng.range(0.5, 0.9), colored(Vec3::new(tone, tone, tone * 0.9), sort::GRASS), rng.next() as u32);
            }
            continue;
        }
        // The edge of a road is no line: grass comes in from the side in tufts, in towns out of the joints along the kerb.
        if road < 0.7 && (road < 0.25 || paved > 0.2) {
            let creeps = smoothstep(-0.25, 0.15, noise(seed ^ 325, at.x / 8.0, at.y / 8.0)) * smoothstep(-1.1, -0.2, road);
            if rng.f() < creeps * lerp(0.75, 0.6, paved) && !built(at) {
                let tone = rng.range(0.42, 0.6);
                let high = rng.range(0.24, 0.6) * lerp(1.0, 0.85, paved);
                f.pair(at, rng.range(0.0, 6.28), rng.range(0.5, 1.1), high, rng.range(0.4, 0.8), colored(Vec3::new(tone, tone, tone * 0.9), sort::GRASS), rng.next() as u32);
            }
            continue;
        }
        let (woods, stony, hedge) = (s.value(&s.woods, at), s.value(&s.stony, at), s.value(&s.hedge, at));
        if hedge > 0.0 && s.value(&s.crop, at) > 0.0 || built(at) {
            continue;
        }
        let steep = s.slope(at);
        let patch = noise(seed ^ 322, at.x / 23.0, at.y / 23.0) * 0.5 + 0.5;
        let own = rng.next() as u32;
        let turn = rng.range(0.0, 6.28);
        let dice = rng.f();
        if river < 4.0 && y > 1.5 && patch > 0.35 && steep < 0.9 {
            // They stand in beds with open bank between them, the tallest in the middle.
            let bed = smoothstep(-0.12, 0.25, noise(seed ^ 330, at.x / 5.0, at.y / 5.0));
            if dice < lerp(0.12, 0.96, bed) {
                let high = rng.range(1.1, 1.6) * lerp(0.75, 1.3, bed);
                for i in 0..2 + (bed * 2.4) as u32 {
                    let q = at + DVec2::from_angle((turn + i as f32 * 2.2) as f64) * if i == 0 { 0.0 } else { 0.38 };
                    let lean = rng.range(0.1, 0.34) * if i % 2 == 0 { 1.0 } else { -1.0 };
                    f.card(q, turn + i as f32 * 1.35, rng.range(1.25, 1.55), high * rng.range(0.8, 1.05), lean, ink("#7d8a45", rng.range(0.8, 1.2), sort::REED), own.wrapping_add(i));
                }
            }
            continue;
        }
        let bare = smoothstep(0.55, 0.9, steep).max(paved * 2.2).max(smoothstep(1500.0, 1850.0, y)).max(stony * smoothstep(0.6, 0.3, patch));
        if dice < bare * 0.95 {
            continue;
        }
        if woods > 0.22 {
            let dark = smoothstep(0.25, 0.6, woods);
            // Ferns stand together in the damp, with nothing between one group and the next.
            let damp = noise(seed ^ 326, at.x / 9.0, at.y / 9.0) + 0.5 * (patch - 0.5);
            let low = noise(seed ^ 327, at.x / 12.0, at.y / 12.0);
            if !warm.0 && damp > 0.3 && !passage(seed, at) {
                if dice < 0.62 {
                    let near = smoothstep(0.3, 0.55, damp);
                    f.fern(at, turn, rng.range(0.45, 0.72) * lerp(0.75, 1.25, near), 5 + rng.below(3), ink("#4d6b34", rng.range(0.7, 1.15), sort::FERN), own);
                }
            } else if cool > 0.35 && low > 0.12 && dice < 0.8 * smoothstep(0.12, 0.3, low) * dark {
                // Bilberries cover the ground under firs.
                f.pair(at, turn, rng.range(1.0, 1.5), rng.range(0.26, 0.46), 0.9, ink("#4a6330", rng.range(0.7, 1.1), sort::SHRUB), own);
            } else if dice < lerp(0.5, 0.05, dark) {
                f.card(at, turn, rng.range(1.0, 1.6), rng.range(0.25, 0.5), 0.9, colored(Vec3::splat(rng.range(0.4, 0.55)), sort::GRASS), own);
            } else if dice > 0.93 && dark > 0.5 {
                f.lying(at, turn, rng.range(0.8, 2.6), rng.range(0.4, 1.0), ink("#544638", rng.range(0.5, 1.0), sort::BRANCH), own);
            }
            // Mushrooms in rings and rows, and single ones.
            let spawn = noise(seed ^ 328, at.x / 5.0, at.y / 5.0);
            if rng.f() < 0.015 + 0.6 * smoothstep(0.42, 0.55, spawn) {
                let cap = ["#8a5a30", "#a8743c", "#7a4a2a", "#a5301a", "#b98a44"][(noise(seed ^ 329, at.x / 40.0, at.y / 40.0) * 2.5 + 2.5).clamp(0.0, 4.99) as usize];
                f.card(at + DVec2::new(0.3, -0.2), rng.range(-0.5, 0.5), rng.range(0.5, 0.75), rng.range(0.24, 0.34), 0.35, ink(cap, rng.range(0.85, 1.15), sort::MUSHROOM), own + 5);
            }
            continue;
        }
        // High where nobody mows, low beside roads and houses.
        let tall = lerp(0.55, 1.1, smoothstep(0.35, 0.8, patch)) * lerp(0.7, 1.0, smoothstep(0.5, 4.0, road)) * lerp(1.0, 0.6, smoothstep(700.0, 1500.0, y));
        let tone = rng.range(0.42, 0.62);
        f.pair(at, turn, rng.range(1.1, 1.9), tall * rng.range(0.7, 1.2), rng.range(0.4, 0.85), colored(Vec3::new(tone * rng.range(0.95, 1.12), tone, tone * 0.92), sort::GRASS), own);
        let bloom = noise(seed ^ 323, at.x / 37.0, at.y / 37.0);
        if bloom > -0.05 && rng.f() < smoothstep(-0.05, 0.4, bloom) * 0.8 * if isle { 1.0 - 0.85 * smoothstep(0.35, 0.8, stony) } else { 1.0 } {
            let sorts = &BLOSSOMS[(noise(seed ^ 324, at.x / 160.0, at.y / 160.0) * 2.4 + 2.5).clamp(0.0, 4.99) as usize];
            f.pair(at + DVec2::new(0.4, 0.3), turn + 1.0, rng.range(0.9, 1.5), tall * rng.range(0.85, 1.2) + 0.12, rng.range(0.6, 1.0), ink(sorts[rng.below(3)], rng.range(0.85, 1.1), sort::FLOWER), own + 7);
        } else if rng.f() < 0.07 + 0.16 * smoothstep(3.0, 0.5, hedge.abs()) {
            let high = rng.range(0.4, 0.9);
            f.card(at, turn + 1.2, high * 1.9, high * 0.7, 1.15, ink("#5e7d35", rng.range(0.8, 1.2), sort::LEAFY), own + 3);
            f.card(at, turn + 1.2 + std::f32::consts::PI, high * 1.9, high * 0.7, 1.15, ink("#5e7d35", rng.range(0.8, 1.2), sort::LEAFY), own + 4);
        }
    }

    if let Some(wild) = &land.recipe.wild {
        let reach = crate::flora::WIDEST as f64;
        for p in land.flora(corner - reach, corner + size + reach) {
            let kind = &wild.species[p.kind];
            let ink = [p.kind as u8, (kind.season.0 * 60.0) as u8, (kind.season.1 * 60.0) as u8, sort::WILD * 17];
            let left = (p.plants as f32 * thin.get(&p.id).copied().unwrap_or(1.0)).round() as usize;
            for (at, mut rng) in p.stand(seed).take(left) {
                let q = at - corner;
                if q.min_element() < 0.0 || q.max_element() >= size || built(at) || s.value(&s.road, at) < 0.3 || s.value(&s.river, at) < 0.4 {
                    continue;
                }
                let high = rng.range(kind.high.0, kind.high.1);
                if kind.flat {
                    f.lying(at, rng.range(0.0, 6.28), high * kind.wide, high, ink, rng.next() as u32);
                } else {
                    f.pair(at, rng.range(0.0, 6.28), high * kind.wide, high, rng.range(0.2, 0.45), ink, rng.next() as u32);
                }
            }
        }
    }

    // Crops stand in rows, each field in its own direction; the shader of the ground has the same.
    for crop in [1, 3, 4, 5, 6] {
        if !s.crop.iter().any(|c| (c * 6.0 + 0.5) as i32 == crop) {
            continue;
        }
        let (sin, cos) = libm::sincosf(crop as f32 * 1.7 + 0.4);
        let (across, along) = (DVec2::new(cos as f64, sin as f64), DVec2::new(-sin as f64, cos as f64));
        let sunny = crop == 5 && warm.1;
        let (gap, long) = match crop { 1 => (0.78, 2.7), 5 if !sunny => (0.95, 2.7), 5 => (1.35, 1.7), 3 => (1.0, 1.1), 4 => (1.25, 2.9), _ => (2.3, 2.3) };
        let middle = corner + size / 2.0;
        let (row, step) = (middle.dot(across) / gap, middle.dot(along) / long);
        let (rows, steps) = ((size * 0.71 / gap) as i64 + 1, (size * 0.71 / long) as i64 + 1);
        for i in -rows..=rows {
            for j in -steps..=steps {
                let (i, j) = (row.floor() as i64 + i, step.floor() as i64 + j);
                let at = across * i as f64 * gap + along * (j as f64 + (i & 1) as f64 * 0.5) * long;
                let q = at - corner;
                if q.min_element() < 0.0 || q.max_element() >= size || s.other_crop(at, crop) || s.value(&s.hedge, at) < 0.35 || covered(at) {
                    continue;
                }
                let mut rng = Rng::new(seed ^ 330 ^ crop as u64, i, j);
                // Trampled and thin places.
                if rng.f() < 0.04 + smoothstep(0.45, 0.8, noise(seed ^ 331, at.x / 19.0, at.y / 19.0)) * if crop == 1 { 0.45 } else { 0.7 } {
                    continue;
                }
                let own = rng.next() as u32;
                // Nobody sows with a ruler: anywhere along the row, a little beside it, and weeds stand where they like.
                let (aside, ahead) = match crop { 1 => (0.26, 1.2), 5 if sunny => (0.2, 0.6), 5 => (0.08, 1.2), 4 => (0.16, 1.4), 3 => (0.14, 0.55), _ => (1.1, 1.1) };
                let at = at + across * rng.range(-aside, aside) as f64 + along * rng.range(-ahead, ahead) as f64;
                let turn = libm::atan2f(along.y as f32, along.x as f32) + if crop == 1 { rng.range(-0.3, 0.3) } else { rng.range(-0.08, 0.08) };
                let tone = rng.range(0.86, 1.14);
                let cut = reaped(at);
                match crop {
                    // Straws a hand high in close rows, and what fell beside the scythe.
                    1 | 5 if cut => {
                        let straw = |tone: f32| ink("#cfb377", tone, sort::GRAIN);
                        let many = (gap / 0.38).round();
                        for n in 0..many as i32 {
                            let at = at + across * ((n as f64 + 0.5) / many - 0.5) * gap + across * rng.range(-0.06, 0.06) as f64;
                            f.pair(at, turn, long as f32 * rng.range(0.7, 1.15), rng.range(0.15, 0.27), 0.35, straw(tone), own + n as u32 * 5);
                        }
                        if rng.f() < 0.55 {
                            // Almost flat on the ground.
                            f.card(at + across * 0.3, turn + rng.range(-0.9, 0.9), rng.range(0.7, 1.6), 0.09, rng.range(5.0, 9.0), straw(tone * 1.08), own + 11);
                        }
                    }
                    _ if cut => {}
                    1 => f.pair(at, turn, long as f32 * 1.15, rng.range(0.82, 1.08), rng.range(0.28, 0.5), ink("#c4a766", tone, sort::GRAIN), own),
                    5 if sunny => f.pair(at, turn, long as f32, rng.range(1.2, 1.6), rng.range(0.35, 0.6), ink("#f2bd22", tone, sort::SUNFLOWER), own),
                    5 => f.pair(at, turn, long as f32 * 1.15, rng.range(0.6, 0.8), rng.range(0.2, 0.4), ink("#8a9550", tone, sort::GRAIN), own),
                    4 => f.pair(at, turn, long as f32 * rng.range(0.45, 1.05), rng.range(0.14, 0.27), 0.4, ink("#b89f68", tone, sort::GRAIN), own),
                    3 => {
                        // Roots of every size, not quite in line; some never came up.
                        if rng.f() < 0.2 {
                            continue;
                        }
                        let green = ink("#5a7238", tone * rng.range(0.8, 1.15), sort::LEAFY);
                        let at = at + DVec2::new(rng.range(-0.22, 0.22) as f64, rng.range(-0.22, 0.22) as f64);
                        let (turn, size) = (rng.range(0.0, 6.28), rng.range(0.6, 1.2));
                        f.card(at, turn, 1.15 * size, 0.36 * size, 1.1, green, own);
                        f.card(at, turn + rng.range(2.4, 3.8), 1.15 * size, 0.36 * size, 1.1, green, own + 1);
                    }
                    _ => match rng.below(5) {
                        0 => f.card(at, turn + rng.range(0.0, 3.0), 1.2, rng.range(0.4, 0.7), 0.1, ink(["#d8402c", "#5b7fd0"][rng.below(2)], 1.0, sort::FLOWER), own),
                        1 | 2 => f.card(at, turn + rng.range(0.0, 3.0), 1.2, rng.range(0.4, 0.8), 0.3, ink("#6f8038", tone, sort::LEAFY), own),
                        _ => f.card(at, turn + rng.range(0.0, 3.0), 1.5, rng.range(0.3, 0.6), 0.2, colored(Vec3::splat(0.5), sort::GRASS), own),
                    },
                }
            }
        }
    }
    for isle in land.relief.isles.iter().filter(|i| i.touches(corner, corner + size)) {
        for k in isle.near_vines.within(corner, corner + size) {
            vines(&mut f, isle, k as usize, seed, size, &built);
        }
    }
    f.b
}

/// Rows of vines on posts, each stock with its canes and leaves.
fn vines(f: &mut Field, isle: &crate::island::Isle, k: usize, seed: u64, size: f64, built: &dyn Fn(DVec2) -> bool) {
    use crate::draw::VINES;
    let v = isle.plan.vines[k];
    let (across, along) = v.axes();
    let middle = isle.at + DVec2::from(v.at);
    let rows = (v.half.0 * 2.0 / VINES) as i64;
    const APART: f64 = 1.05;
    let stocks = (v.half.1 * 2.0 / APART) as i64;
    let turn = libm::atan2f(along.y as f32, along.x as f32);
    // Some owners never came back.
    let wild = noise(seed ^ 332, v.at.0 / 90.0, v.at.1 / 90.0) * 0.5 + 0.5;
    for r in 0..=rows {
        for j in 0..=stocks {
            let at = middle + across * (r as f64 - rows as f64 / 2.0) * VINES + along * (j as f64 - stocks as f64 / 2.0) * APART;
            let q = at - f.corner;
            if q.min_element() < 0.0 || q.max_element() >= size {
                continue;
            }
            let mut rng = Rng::new(seed ^ 333 ^ k as u64, r, j);
            if built(at) || rng.f() < 0.05 + 0.12 * wild {
                continue;
            }
            let own = rng.next() as u32;
            let at = at + across * rng.range(-0.1, 0.1) as f64;
            let tone = rng.range(0.8, 1.15);
            let high = rng.range(1.0, 1.35) * lerp(1.0, 1.2, wild);
            let green = ink("#6b8339", tone, sort::VINE);
            // Shoots hang to both sides of the wire, so there is a crown to look down on.
            f.card(at, turn + rng.range(-0.15, 0.15), rng.range(1.5, 1.9), high, rng.range(-0.08, 0.08), green, own);
            for (i, side) in [1.0f32, -1.0].into_iter().enumerate() {
                f.card(at - across * (side * 0.12) as f64, turn + rng.range(-0.2, 0.2), rng.range(1.4, 1.8), high * rng.range(0.85, 1.0), side * rng.range(0.4, 0.62), green, own + 1 + i as u32);
            }
            f.card(at, turn + 1.57 + rng.range(-0.4, 0.4), rng.range(0.8, 1.1), high * 0.95, rng.range(-0.2, 0.2), green, own + 3);
        }
    }
}

/// Bushes: along fields and rivers, at the edge of the woods, and nearly everywhere in the stony south.
/// They are made of the same leaves as trees. `full` for close by.
pub(crate) fn bushes(land: &Land, s: &Surface, corner: DVec2, size: f64, full: bool, mown: &[crate::draw::Mown], b: &mut Build) {
    const CELL: f64 = 3.2;
    let (seed, built) = (land.seed, land.built());
    let many = (size / CELL) as i64;
    let first = (corner / CELL).floor();
    let warm = { let m = mix(&land.recipe, seed, corner + size / 2.0); land.recipe.bands[if m.2 < 0.5 { m.0 } else { m.1 }].stony > 0.6 };
    let colors: &[&str] = if warm { &["#4d5830", "#5c6335", "#40502c", "#626d47"] } else { &["#42592a", "#4f6530", "#384e2a", "#566430"] };
    for k in 0..many * many {
        let (x, z) = (first.x as i64 + k % many, first.y as i64 + k / many);
        let mut rng = Rng::new(seed ^ 341, x, z);
        let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * CELL;
        let dice = rng.f();
        let y = s.value(&s.height, at);
        let (road, river, woods, hedge) = (s.value(&s.road, at), s.value(&s.river, at), s.value(&s.woods, at), s.value(&s.hedge, at));
        if road < 1.1 || river < 1.0 || y < 1.8 || s.value(&s.paved, at) > 0.35 || road > 3.2 && hedge > 0.0 && s.value(&s.crop, at) > 0.0 || s.slope(at) > 0.85 {
            continue;
        }
        let thicket = smoothstep(0.0, 0.55, noise(seed ^ 342, at.x / 31.0, at.y / 31.0));
        // Some balks are hedges over their whole length, others only grass.
        let row = if s.value(&s.crop, at) > 0.0 || hedge > -2.0 && hedge < 0.0 { smoothstep(-0.25, 0.1, noise(seed ^ 343, at.x / 90.0, at.y / 90.0)) * 0.95 } else { 0.0 };
        let edge = smoothstep(0.04, 0.12, woods) * smoothstep(0.55, 0.25, woods) * 0.6;
        let want = row.max(edge).max(smoothstep(9.0, 2.0, river) * thicket * 0.55).max(if warm { 0.1 + thicket * 0.5 } else { 0.012 + thicket * 0.12 }).max(if woods > 0.3 && !warm { 0.02 } else if woods > 0.3 { 0.09 } else { 0.0 }) * smoothstep(1950.0, 1500.0, y);
        // In places a road runs between bushes, and its edge is not seen at all.
        let beside = smoothstep(4.0, 2.6, road) * smoothstep(-0.08, 0.2, noise(seed ^ 344, at.x / 17.0, at.y / 17.0)) * 0.6;
        let want = if road < 1.6 || hedge > 0.0 && s.value(&s.crop, at) > 0.0 { beside } else { want.max(beside) };
        if dice > want || land.near_houses.at(at).iter().any(|h| land.houses[*h as usize].distance(at) < 1.8) || built.is_near(at, 1.8) {
            continue;
        }
        let r = lerp(0.5, 1.5, rng.f() * rng.range(0.6, 1.0)) * if road < 2.6 { 0.72 } else { 1.0 } * if row > 0.3 { 1.25 } else { 1.0 };
        // Its leaves would hang over what stands there.
        if mown.iter().any(|m| m.0.distance(at) < m.1 + r as f64) {
            continue;
        }
        let high = r * rng.range(0.85, 1.75);
        let base = Vec3::new((at.x - corner.x) as f32, y - 0.15, (at.y - corner.y) as f32);
        let color = colors[rng.below(colors.len())];
        // Hawthorn and elder, wild roses, broom.
        let blossom = ["#f1ecdc", "#f1ecdc", "#e8a9bd", "#e6c22e"][rng.below(4)];
        let bloom = rng.f() < 0.2;
        bush(b, base, r, high, color, bloom.then_some(blossom), full, &mut rng);
    }
}

/// One bush of radius `r`: cards of leaves over a few balls that have grown into each other. No two have the same
/// outline: some are thickets, some stand tall on their rods, some creep along the ground and some lean to one side.
#[allow(clippy::too_many_arguments)]
fn bush(b: &mut Build, base: Vec3, r: f32, high: f32, color: &str, bloom: Option<&str>, full: bool, rng: &mut Rng) {
    // Middle and half size of each ball, in parts of `r` and `high`.
    let mut balls: Vec<(Vec3, Vec3)> = vec![];
    let way = rng.range(0.0, std::f32::consts::TAU);
    let mut ball = |angle: f32, out: f32, up: f32, wide: f32, tall: f32| balls.push((Vec3::new(angle.cos() * out, up, angle.sin() * out), Vec3::new(wide, tall, wide)));
    match rng.below(7) {
        // Creeping: brambles and roses.
        0 | 1 => (0..4).for_each(|i| ball(way + rng.range(-0.5, 0.5), i as f32 * 0.62 - 0.95, 0.0, rng.range(0.42, 0.68), rng.range(0.32, 0.6))),
        // Tall: elder and hazel, with air between the rods below.
        2 | 3 => (0..3).for_each(|i| ball(way + i as f32 * 2.1, rng.range(0.15, 0.5), rng.range(0.3, 0.62), rng.range(0.42, 0.62), rng.range(0.6, 0.85))),
        // Leaning away from the wind.
        4 => (0..3).for_each(|i| ball(way + rng.range(-0.3, 0.3), i as f32 * 0.5 - 0.3, 0.1 * i as f32, 0.72 - i as f32 * 0.13, rng.range(0.85, 1.05) - i as f32 * 0.2)),
        // A thicket: a large one, and smaller ones at its foot.
        _ => {
            ball(way, 0.15, 0.0, rng.range(0.6, 0.78), rng.range(0.75, 1.05));
            (0..3).for_each(|i| ball(way + i as f32 * 1.9 + rng.range(-0.5, 0.5), rng.range(0.5, 0.85), 0.0, rng.range(0.3, 0.52), rng.range(0.3, 0.7)));
        }
    }
    let whole: f32 = balls.iter().map(|(_, h)| h.x * (h.x + h.y)).sum();
    let leaves = if full { 30 } else { 5 };
    let (mut k, mut from, mut upto) = (0, 0.0, balls[0].1.x * (balls[0].1.x + balls[0].1.y) / whole);
    for i in 0..leaves {
        let part = (i as f32 + 0.5) / leaves as f32;
        while part > upto && k + 1 < balls.len() {
            k += 1;
            from = upto;
            upto += balls[k].1.x * (balls[k].1.x + balls[k].1.y) / whole;
        }
        let (middle, half) = balls[k];
        let up = ((part - from) / (upto - from)).clamp(0.02, 0.98);
        let (sin, cos) = libm::sincosf(i as f32 * 2.399_963 + rng.range(-0.4, 0.4));
        let around = (1.0 - up * up).sqrt();
        let out = Vec3::new(cos * around, up, sin * around);
        let at = middle + out * half;
        let p = base + Vec3::new(at.x * r, 0.2 + at.y * high * 0.82, at.z * r);
        let look = (out + Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.3, 1.0), rng.range(-1.0, 1.0)) * 0.8).normalize_or(Vec3::Y);
        let wide = r * if full { 0.2 + half.x * 0.36 } else { 0.55 + half.x * 0.55 } * rng.range(0.8, 1.25);
        let u = look.cross(if look.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize_or(Vec3::X) * wide;
        let v = look.cross(u).normalize_or(Vec3::Y) * wide;
        // Light runs over the whole bush and a little over each part of it.
        let normal = (Vec3::new(out.x * 0.55, out.y + 0.55, out.z * 0.55) + Vec3::new(middle.x, 0.0, middle.z) * 0.45).normalize_or(Vec3::Y);
        let c = if let (Some(blossom), true) = (bloom, up > 0.3 && i % 2 == 0) { paint(blossom, rng.range(0.85, 1.0), kind::LEAVES) } else { paint(color, rng.range(0.7, 1.2), kind::LEAVES) };
        b.quad_with([normal; 4], [p - u - v, p + u - v, p + u + v, p - u + v], [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y], c, [lerp(0.42, 1.0, (at.y * 0.9 + up * 0.3).min(1.0)); 4]);
    }
    // Its rods, from the ground outwards, for when it has no leaves.
    let rods = if full { 11 } else { 3 };
    for i in 0..rods {
        let (sin, cos) = libm::sincosf(i as f32 * 2.399_963 + rng.range(-0.4, 0.4));
        let lean = 0.25 + 0.7 * ((i as f32 + 0.5) / rods as f32).sqrt();
        let foot = base + Vec3::new(cos, 0.0, sin) * r * 0.12;
        let tip = base + Vec3::new(cos * r * lean, 0.1 + high * (1.12 - lean * 0.45) * rng.range(0.8, 1.05), sin * r * lean);
        crate::draw::twigs(b, foot, tip, r * if full { 0.75 } else { 1.3 }, paint("#5a4a3a", 1.0, kind::TWIGS), i as f32);
    }
}

/// Stones of a square: all of them, with gravel between, for close by, or only the large ones.
pub(crate) fn stones(land: &Land, s: &Surface, corner: DVec2, size: f64, full: bool) -> Build {
    let mut b = Build::default();
    let first = (corner / CHUNK as f64).floor();
    let many = (size / CHUNK as f64).ceil() as i32;
    let inside = |p: DVec2| (p - corner).min_element() >= 0.0 && (p - corner).max_element() < size;
    for i in 0..many * many {
        let c = (first.x as i32 + i % many, first.y as i32 + i / many);
        for r in land.rocks(c, s).into_iter().filter(|r| inside(r.at) && (full || r.half.x > 0.55)) {
            stone(&mut b, &r, corner, if !full || r.half.x < 0.5 { 0 } else if r.half.x < 0.9 { 1 } else { 2 });
        }
    }
    deadwood(land, s, corner, size, full, &mut b);
    if full {
        const CELL: f64 = 1.9;
        let many = (size / CELL) as i64;
        let first = (corner / CELL).floor();
        for k in 0..many * many {
            let (x, z) = (first.x as i64 + k % many, first.y as i64 + k / many);
            let mut rng = Rng::new(land.seed ^ 351, x, z);
            let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * CELL;
            let y = s.value(&s.height, at);
            let (river, stony) = (s.value(&s.river, at), s.value(&s.stony, at));
            let heap = noise(land.seed ^ 312, at.x / 46.0, at.y / 46.0) * 0.5 + 0.5;
            let want = (0.004 + stony * heap * 0.35 + smoothstep(0.35, 0.8, s.slope(at)) * 0.2).max(smoothstep(3.5, 0.0, river.abs()) * 0.5);
            if rng.f() > want || !inside(at) || s.value(&s.road, at) < 0.3 || s.value(&s.paved, at) > 0.3 || y < -0.8 || s.value(&s.hedge, at) > 0.0 && s.value(&s.crop, at) > 0.0 {
                continue;
            }
            let half = rng.range(0.1, 0.34);
            stone(&mut b, &RockAt { at, y, half: Vec3::new(half * 1.2, half * 0.75, half), turn: rng.range(0.0, 6.28), seed: rng.next() }, corner, 0);
        }
    }
    b
}

/// A ball cut by a few planes, its edges worn. Every step of `fine` has four times the faces.
fn stone(b: &mut Build, r: &RockAt, corner: DVec2, fine: u32) {
    const G: f32 = 1.618_034;
    const POINTS: [[f32; 3]; 12] = [[-1.0, G, 0.0], [1.0, G, 0.0], [-1.0, -G, 0.0], [1.0, -G, 0.0], [0.0, -1.0, G], [0.0, 1.0, G], [0.0, -1.0, -G], [0.0, 1.0, -G], [G, 0.0, -1.0], [G, 0.0, 1.0], [-G, 0.0, -1.0], [-G, 0.0, 1.0]];
    const FACES: [[usize; 3]; 20] = [[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
    let mut rng = Rng::new(r.seed, 1, 1);
    let cuts: [(Vec3, f32); 9] = std::array::from_fn(|_| (Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.5, 1.0), rng.range(-1.0, 1.0)).normalize_or(Vec3::Y), rng.range(0.55, 0.88)));
    let (sin, cos) = libm::sincosf(r.turn);
    let base = Vec3::new((r.at.x - corner.x) as f32, r.y, (r.at.y - corner.y) as f32);
    let place = |p: Vec3| {
        let mut p = p.normalize();
        for (n, d) in cuts {
            p -= n * (p.dot(n) - d).max(0.0);
        }
        // Hollows and lumps, the same for all faces that meet here.
        let at = p * 2.3 + (r.seed % 61) as f32;
        let p = p * (1.0 + 0.07 * (libm::sinf(at.x * 1.7 + at.y) + libm::sinf(at.y * 2.3 - at.z) + libm::sinf(at.z * 1.9 + at.x * 0.7)) / 3.0) * r.half;
        base + Vec3::new(p.x * cos - p.z * sin, p.y + r.half.y * 0.45, p.x * sin + p.z * cos)
    };
    let tone = byte(rng.range(0.42, 0.6));
    let warm = byte(rng.range(0.42, 0.56));
    let color = [tone, warm, 128, byte(rng.f())];
    let mut face = |p: [Vec3; 3]| {
        let q = p.map(place);
        let normal = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or_zero();
        // What lies in the ground nobody sees.
        if normal == Vec3::ZERO || normal.y < -0.55 {
            return;
        }
        let first = b.v.len() as u32;
        for (v, round) in q.into_iter().zip(p) {
            let round = Vec3::new(round.x * cos - round.z * sin, round.y, round.x * sin + round.z * cos).normalize_or(normal);
            let mut v = vertex(v, (normal * 0.62 + round * 0.38).normalize_or(normal), Vec2::new((r.seed % 97) as f32, (v.y - base.y) / r.half.y), color);
            v.shade[0] = byte(0.45 + 0.6 * v.uv[1]);
            b.v.push(v);
        }
        b.idx.extend([first, first + 1, first + 2]);
    };
    for f in FACES {
        let p = f.map(|i| Vec3::from(POINTS[i]));
        let mut faces = vec![p];
        for _ in 0..fine {
            faces = faces
                .into_iter()
                .flat_map(|p| {
                    let (x, y, z) = ((p[0] + p[1]) / 2.0, (p[1] + p[2]) / 2.0, (p[2] + p[0]) / 2.0);
                    [[p[0], x, z], [x, p[1], y], [z, y, p[2]], [x, y, z]].map(|t| t.map(|v| v.normalize() * p[0].length()))
                })
                .collect();
        }
        faces.into_iter().for_each(&mut face);
    }
}

/// Single plants, trees and stones as meshes, for scenes that place their own. They need the same shaders.
pub fn singles(recipe: &crate::recipe::Recipe) -> Vec<(String, mote_model::Mesh)> {
    let flat = Surface::level(DVec2::splat(-8.0), 2.0, 9);
    let mut out = vec![];
    let mut low = |name: &str, make: &dyn Fn(&mut Field)| {
        let mut f = Field { b: Build::default(), s: &flat, corner: DVec2::ZERO };
        make(&mut f);
        out.push((name.to_string(), f.b));
    };
    let o = DVec2::ZERO;
    let tuft = |f: &mut Field, at: DVec2, high: f32, own: u32| f.pair(at, own as f32 * 1.7, 1.4, high, 0.6, colored(Vec3::splat(0.5), sort::GRASS), own * 2);
    low("grass_low", &|f| (0..3).for_each(|i| tuft(f, DVec2::from_angle(i as f64 * 2.1) * 0.35, 0.4, i)));
    low("grass_high", &|f| (0..3).for_each(|i| tuft(f, DVec2::from_angle(i as f64 * 2.1) * 0.35, 0.85, i + 5)));
    for (name, color) in [("flowers_white", "#f4f1e6"), ("flowers_yellow", "#f0cf3a"), ("flowers_purple", "#8a63b8"), ("flowers_red", "#d8402c"), ("flowers_blue", "#5b7fd0")] {
        low(name, &|f| {
            tuft(f, o, 0.6, 3);
            f.pair(DVec2::new(0.2, 0.1), 1.0, 1.3, 0.75, 0.8, ink(color, 1.0, sort::FLOWER), 7);
            f.pair(DVec2::new(-0.2, -0.1), 2.6, 1.2, 0.65, 0.8, ink(color, 1.0, sort::FLOWER), 9);
        });
    }
    for (k, kind) in recipe.wild.iter().flat_map(|w| w.species.iter().enumerate()) {
        // A few of each. They are seen in every season, whoever places them knows when.
        low(&format!("wild_{}", kind.name), &|f| (0..5).for_each(|i| {
            let high = lerp(kind.high.0, kind.high.1, (i * 2 % 5) as f32 / 4.0);
            let (at, turn, ink) = (DVec2::from_angle(i as f64 * 1.26) * high as f64 * kind.wide as f64 * if i == 0 { 0.0 } else { 0.42 }, i as f32 * 1.7, [k as u8, 0, 240, sort::WILD * 17]);
            if kind.flat { f.lying(at, turn, high * kind.wide, high, ink, i * 13 + 2) } else { f.pair(at, turn, high * kind.wide, high, 0.3, ink, i * 13 + 2) }
        }));
    }
    let half = std::f32::consts::PI;
    for (name, color, kind, size) in [("weed", "#5e7d35", sort::LEAFY, 0.6)] {
        low(name, &|f| (0..4).for_each(|i| f.card(o, i as f32 * half / 2.0, size * 2.0, size * 0.7, 1.1, ink(color, 1.0, kind), i)));
    }
    low("fern", &|f| f.fern(o, 0.0, 0.8, 7, ink("#4d6b34", 1.0, sort::FERN), 0));
    low("reeds", &|f| (0..3).for_each(|i| f.pair(DVec2::from_angle(i as f64 * 2.1) * 0.3, i as f32 * 1.1, 1.4, 1.6, 0.25, ink("#7d8a45", 1.0, sort::REED), i * 2)));
    low("wheat", &|f| (0..5).for_each(|i| f.pair(DVec2::new(0.0, i as f64 * 0.55 - 1.1), i as f32 * 0.35 - 0.7, 2.4, 0.95, 0.2, ink("#c4a766", 1.0, sort::GRAIN), i * 2)));
    low("sunflowers", &|f| f.pair(o, 0.0, 1.7, 1.5, 0.45, ink("#f2bd22", 1.0, sort::SUNFLOWER), 3));
    for (i, (name, color, bloom)) in [("bush0", "#4b6a2c", None), ("bush1", "#6b7a36", None), ("bush_white", "#4b6a2c", Some("#f1ecdc")), ("bush_rose", "#5d7a33", Some("#e8a9bd"))].into_iter().enumerate() {
        let mut b = Build::default();
        bush(&mut b, Vec3::ZERO, 1.0, 1.3, color, bloom, true, &mut Rng::new(5, i as i64, 0));
        out.push((name.into(), b));
    }
    for (i, half) in [Vec3::new(1.2, 0.8, 1.0), Vec3::new(0.9, 0.9, 0.8), Vec3::new(0.5, 0.35, 0.45), Vec3::new(0.25, 0.18, 0.22)].into_iter().enumerate() {
        let mut b = Build::default();
        stone(&mut b, &RockAt { at: DVec2::ZERO, y: -half.y * 0.25, half, turn: 0.0, seed: 40 + i as u64 }, DVec2::ZERO, if half.x > 0.45 { 2 } else { 1 });
        out.push((format!("rock{i}"), b));
    }
    let mut out: Vec<_> = out.into_iter().map(|(n, b)| (n, mote_model::Mesh::new(b.v, b.idx))).collect();
    use crate::draw::Dress;
    for t in &recipe.trees {
        out.push((t.name.clone(), crate::draw::tree(t, 3, true, Dress::Whole)));
        if !t.evergreen {
            out.push((format!("{}_crown", t.name), crate::draw::tree(t, 3, true, Dress::Leafy)));
            out.push((format!("{}_branches", t.name), crate::draw::tree(t, 3, true, Dress::Branches)));
        }
        out.push((format!("{}_far", t.name), crate::draw::tree(t, 3, false, Dress::Whole)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `bent` of mesh.wgsl at its largest angle.
    fn bent(shade: [u8; 4], way: Vec2, up: f32) -> Vec3 {
        let [high, x, z] = [(shade[1], 0.0), (shade[2], 128.0), (shade[3], 128.0)].map(|(b, none)| (b as f32 - none) / 255.0 * 4.0);
        let a = 1.35 / (1.0 + 1.3 * Vec2::new(x, z).dot(way).max(0.0));
        let aside = (1.0 - libm::cosf(a * up)) / a;
        Vec3::new(way.x * aside, libm::sinf(a * up) / a - up, way.y * aside) * high
    }

    #[test]
    fn no_wind_lays_a_plant_into_the_ground() {
        for rise in [Vec2::ZERO, Vec2::new(0.4, 0.0), Vec2::new(-0.5, 0.6), Vec2::new(0.0, -1.2)] {
            let mut s = Surface::level(DVec2::splat(-8.0), 2.0, 9);
            for i in 0..s.height.len() {
                s.height[i] = rise.dot(Vec2::new((i % s.n) as f32, (i / s.n) as f32) * 2.0 - 8.0);
            }
            let mut f = Field { b: Build::default(), s: &s, corner: DVec2::ZERO };
            for turn in 0..12 {
                f.card(DVec2::new(1.0, -1.0), turn as f32 * 0.52, 0.6, 0.35, 0.85, [128; 4], turn);
                f.frond(DVec2::ZERO, turn as f32 * 0.52, 0.8, [128; 4], turn);
            }
            for (i, v) in f.b.v.iter().enumerate().filter(|(_, v)| v.uv[1] == 1.0) {
                let high = if i % 12 < 4 { 0.35 } else { 0.42 * 0.8 };
                for way in 0..16 {
                    let p = Vec3::from(v.position) + bent(v.shade, Vec2::from_angle(way as f32 * 0.39), 1.0);
                    let over = p.y - rise.dot(Vec2::new(p.x, p.z));
                    assert!(over > high * 0.4, "{over} of {high} m left on a slope of {rise}, wind {way}");
                }
            }
        }
    }
}
