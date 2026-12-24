//! The finished land, and what the ground is like at any place and at any fineness.
//!
//! Everything about a place follows from the recipe, the seed and the place alone. So a chunk is the
//! same whoever asks for it, when, and in which order, and its edges fit those of its neighbours.

use crate::bins::{to_line, Bins};
use crate::built::{Built, Works, BANKS, BLEND};
use crate::network::Network;
use crate::noise::{fbm, hash, lerp, noise, smoothstep, Rng};
use crate::recipe::{Layout, Recipe};
use crate::relief::{blend, mix, Relief, BANK};
use crate::town::{paved, woods, House, Street, Towns};
use mote_core::glam::{DVec2, Vec2};
use mote_crowd::{Given, Kind, HEIGHTS, SOLID, STEP, TILE, WATER};

/// Metres along a side of what is loaded at once: 4 x 4 tiles of the crowd.
pub const CHUNK: i32 = TILE * TILES;
pub const TILES: i32 = 4;

pub struct Land {
    pub recipe: Recipe,
    pub seed: u64,
    pub relief: Relief,
    pub network: Network,
    pub streets: Vec<Street>,
    pub houses: Vec<House>,
    pub near_roads: Bins,
    /// Pieces of roads as (road, point).
    pub road_pieces: Vec<(u32, u32)>,
    pub near_streets: Bins,
    pub near_rails: Bins,
    pub near_houses: Bins,
    near_sites: Bins,
    /// What was built on it since.
    pub built: Works,
}

/// Values at `n` x `n` points, `step` metres apart, rows along +x.
pub struct Surface {
    pub at: DVec2,
    pub step: f64,
    pub n: usize,
    pub height: Vec<f32>,
    /// Metres to the edge of the nearest road, street or railway; negative on it.
    pub road: Vec<f32>,
    /// 0 a track of earth, 1 a road, 2 rails.
    pub road_kind: Vec<f32>,
    /// Which road that is, how far from its middle its edge is, and metres from its middle: positive on one side, negative on the other.
    pub road_of: Vec<u32>,
    pub road_half: Vec<f32>,
    pub road_side: Vec<f32>,
    /// Metres to the bank of the nearest river; negative in it.
    pub river: Vec<f32>,
    /// Height of its water.
    pub water: Vec<f32>,
    pub paved: Vec<f32>,
    pub woods: Vec<f32>,
    /// Which crop grows, 0 for none, up to 1.
    pub crop: Vec<f32>,
    /// Metres to the edge of the field.
    pub hedge: Vec<f32>,
    /// Bare stone, 0 to 1.
    pub stony: Vec<f32>,
}

impl Surface {
    /// Flat open ground.
    pub fn level(at: DVec2, step: f64, n: usize) -> Surface {
        let all = n * n;
        Surface {
            at, step, n, height: vec![0.0; all], road: vec![FAR; all], road_kind: vec![0.0; all], road_of: vec![0; all], road_half: vec![0.0; all], road_side: vec![0.0; all], river: vec![FAR; all], water: vec![-FAR; all], paved: vec![0.0; all], woods: vec![0.0; all],
            crop: vec![0.0; all], hedge: vec![0.0; all], stony: vec![0.0; all],
        }
    }
    fn cell(&self, p: DVec2) -> (usize, f32, f32) {
        let q = ((p - self.at) / self.step).clamp(DVec2::ZERO, DVec2::splat(self.n as f64 - 1.001));
        let (x, z) = (q.x as usize, q.y as usize);
        (x + z * self.n, (q.x - x as f64) as f32, (q.y - z as f64) as f32)
    }
    /// One of its values between the points.
    pub fn value(&self, v: &[f32], p: DVec2) -> f32 {
        let (i, u, w) = self.cell(p);
        lerp(lerp(v[i], v[i + 1], u), lerp(v[i + self.n], v[i + self.n + 1], u), w)
    }
    /// Metres up per metre.
    pub fn slope(&self, p: DVec2) -> f32 {
        let (i, ..) = self.cell(p);
        let h = &self.height;
        Vec2::new(h[i + 1] - h[i] + h[i + self.n + 1] - h[i + self.n], h[i + self.n] - h[i] + h[i + self.n + 1] - h[i + 1]).length() / (2.0 * self.step as f32)
    }
    /// Is another crop, or none, nearest to a place inside a field?
    pub fn other_crop(&self, p: DVec2, crop: i32) -> bool {
        let (i, ..) = self.cell(p);
        let best = [i, i + 1, i + self.n, i + self.n + 1].into_iter().max_by(|a, b| self.hedge[*a].total_cmp(&self.hedge[*b])).unwrap_or(i);
        (self.crop[best] * 6.0 + 0.5) as i32 != crop
    }
}

/// What a place is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum For {
    /// To be seen: under bridges is water.
    Sight,
    /// To be walked on: bridges are ground.
    Feet,
}

const FAR: f32 = 99.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeAt {
    /// The same for as long as the land exists.
    pub id: i64,
    pub kind: usize,
    pub at: DVec2,
    pub y: f32,
    pub turn: f32,
    pub size: f32,
}

/// Squares for trees, in metres.
const TREE: i32 = 8;

impl Land {
    pub fn new(recipe: Recipe, seed: u64) -> Land {
        let relief = Relief::new(&recipe, seed);
        let mut network = Network::new(&recipe, &relief);
        let towns = Towns::new(&recipe, &relief, &mut network);
        let (streets, houses) = (towns.streets, towns.houses);
        let mut l = Land { recipe, seed, relief, network, streets, houses, near_roads: Bins::default(), road_pieces: vec![], near_streets: Bins::default(), near_rails: Bins::default(), near_houses: Bins::default(), near_sites: Bins::default(), built: Works::default() };
        for (i, w) in l.network.roads.iter().enumerate() {
            for (k, p) in w.points.windows(2).enumerate() {
                l.near_roads.add_line(p[0].at, p[1].at, REACH, l.road_pieces.len());
                l.road_pieces.push((i as u32, k as u32));
            }
        }
        for (i, s) in l.streets.iter().enumerate() {
            l.near_streets.add_line(s.a, s.b, 22.0, i);
        }
        for (i, p) in l.network.rails.windows(2).enumerate() {
            l.near_rails.add_line(p[0].at, p[1].at, REACH, i);
        }
        for (i, s) in l.network.sites.iter().enumerate() {
            l.near_sites.add(s.at - s.radius as f64 * 1.4, s.at + s.radius as f64 * 1.4, i);
        }
        for (i, h) in l.houses.iter().enumerate() {
            l.near_houses.add(h.at - h.half - 6.0, h.at + h.half + 6.0, i);
        }
        // Floors lie on the ground as roads have left it.
        for i in 0..l.houses.len() {
            let h = l.houses[i];
            let s = l.surface_with(h.at - h.half, h.half.max_element(), 3, For::Sight, false, false);
            l.houses[i].y = s.height.iter().sum::<f32>() / 9.0;
        }
        l
    }

    /// Say what is built on it now, instead of what was before. Returns the boxes in which something changed.
    pub fn build(&mut self, all: Vec<Built>) -> Vec<(DVec2, DVec2)> {
        let changed = |a: &[Built], b: &[Built]| a.iter().filter(|x| !b.contains(x)).map(Built::reach).collect::<Vec<_>>();
        let mut areas = changed(&self.built.all, &all);
        areas.extend(changed(&all, &self.built.all));
        if !areas.is_empty() {
            self.built = Works::new(all, |p| self.height_of(p, false));
        }
        areas
    }

    /// Half the size of the region.
    pub fn half(&self) -> f64 {
        self.recipe.size as f64 / 2.0
    }

    pub fn surface(&self, at: DVec2, step: f64, n: usize, what: For) -> Surface {
        self.surface_with(at, step, n, what, step <= 4.0, true)
    }

    fn surface_with(&self, at: DVec2, step: f64, n: usize, what: For, houses: bool, built: bool) -> Surface {
        let all = n * n;
        let mut s = Surface::level(at, step, n);
        let (l, r, seed) = (&self.relief, &self.recipe, self.seed);
        let end = at + step * (n - 1) as f64;
        let sites: Vec<_> = self.near_sites.within(at, end).into_iter().map(|i| &self.network.sites[i as usize]).collect();
        let place = |i: usize| at + DVec2::new((i % n) as f64, (i / n) as f64) * step;
        let mut slopes = vec![0.0; all];
        let mut mixes = Vec::with_capacity(all);
        for i in 0..all {
            let p = place(i);
            let m = mix(r, seed, p);
            let h = l.base(p);
            let slope = ((l.base(p + DVec2::X * 12.0) - h).powi(2) + (l.base(p + DVec2::Y * 12.0) - h).powi(2)).sqrt() / 12.0;
            let mut rough = blend(r, m, |b| b.rough);
            let mut town: f32 = 0.0;
            for c in &sites {
                rough *= smoothstep(0.75, 1.35, c.at.distance(p) as f32 / c.radius).max(0.12);
                if r.places[c.place].layout == Layout::Streets {
                    town = town.max(paved(seed, c.at, c.radius, p));
                }
            }
            // Nothing smaller than the points can show.
            let octaves = if step > 40.0 { 2 } else if step > 12.0 { 3 } else { 5 };
            let bumps = fbm(seed ^ 201, p.x, p.y, 170.0, octaves);
            // Crests of rock where it is steep.
            let crests = (1.0 - fbm(seed ^ 202, p.x, p.y, 210.0, octaves).abs() * 2.4) * smoothstep(0.28, 0.7, slope);
            s.height[i] = h + rough * (bumps * (0.9 + slope.min(0.9) * 22.0) + crests * 13.0);
            slopes[i] = slope;
            s.paved[i] = town;
            s.stony[i] = blend(r, m, |b| b.stony);
            mixes.push(m);
        }
        // Which points a box covers.
        let covered = |lo: DVec2, hi: DVec2| {
            let (a, b) = (((lo - at) / step).ceil().max(DVec2::ZERO), ((hi - at) / step).floor().min(DVec2::splat((n - 1) as f64)));
            let (xs, zs) = (a.x as i64..b.x as i64 + 1, a.y as i64..b.y as i64 + 1);
            let xs = if b.x < 0.0 { 0..0 } else { xs };
            let zs = if b.y < 0.0 { 0..0 } else { zs };
            zs.flat_map(move |z| xs.clone().map(move |x| (x + z * n as i64) as usize))
        };
        for w in l.rivers_within(at, end) {
            let (a, b) = (w[0], w[1]);
            for i in covered(a.at.min(b.at) - BANK, a.at.max(b.at) + BANK) {
                let (d, t) = to_line(place(i), a.at, b.at);
                let d = d - lerp(a.half, b.half, t);
                if d < s.river[i] {
                    s.river[i] = d;
                    s.water[i] = lerp(a.level, b.level, t);
                }
            }
        }
        for i in 0..all {
            let d = s.river[i];
            if s.water[i] < 0.4 && d < 12.0 {
                // Where it meets the sea there are no banks left.
                let bed = -smoothstep(12.0, -7.0, d) * 2.4;
                s.height[i] = s.height[i].min(bed.max(s.height[i] - 6.0));
            } else if d < BANK as f32 - 45.0 {
                let level = s.water[i];
                let bank = (7.0 + (s.height[i] - level).abs() * 1.5).min(BANK as f32 - 46.0);
                s.height[i] = lerp(level + 0.7, s.height[i], smoothstep(1.0, bank, d)).max(level + 0.5 - (d - 20.0).max(0.0) * 0.1);
                if d < 1.0 {
                    // A shallow edge, then a bed.
                    s.height[i] = level + 0.7 - smoothstep(1.0, -7.0, d) * 2.9;
                }
            } else {
                s.water[i] = -FAR;
            }
        }
        // Roads and rails cut into slopes and lie on banks.
        let mut target = vec![f32::NAN; all];
        let mut line = |s: &mut Surface, a: &crate::network::WayPoint, b: &crate::network::WayPoint, half: f32, kind: f32, of: u32| {
            let free = a.free || b.free;
            if a.town && b.town {
                return;
            }
            if free && what == For::Sight {
                return;
            }
            let reach = if free { half as f64 } else { REACH };
            for i in covered(a.at.min(b.at) - reach, a.at.max(b.at) + reach) {
                let (d, t) = to_line(place(i), a.at, b.at);
                let d = d - half;
                if d < s.road[i] && (!free || d < 0.3) {
                    s.road[i] = d;
                    s.road_kind[i] = kind;
                    (s.road_of[i], s.road_half[i], s.road_side[i]) = (of, half, side(place(i), a.at, b.at));
                    target[i] = lerp(a.y, b.y, t);
                    if free {
                        // A deck ends where it ends.
                        s.height[i] = target[i];
                        s.river[i] = FAR;
                        s.water[i] = -FAR;
                    }
                }
            }
        };
        for i in self.near_roads.within(at, end) {
            let (w, k) = self.road_pieces[i as usize];
            let (way, w) = (w, &self.network.roads[w as usize]);
            line(&mut s, &w.points[k as usize], &w.points[k as usize + 1], w.kind.half(), (w.kind as u32).min(1) as f32, 3 * way);
        }
        for i in self.near_rails.within(at, end) {
            let p = &self.network.rails[i as usize..i as usize + 2];
            line(&mut s, &p[0], &p[1], 2.4, 2.0, 1);
        }
        for i in 0..all {
            if s.road[i] < REACH as f32 && target[i].is_finite() {
                let far = 2.5 + (s.height[i] - target[i]).abs() * 1.5;
                s.height[i] = lerp(target[i], s.height[i], smoothstep(0.6, far.min(REACH as f32 - 1.0), s.road[i]));
            }
        }
        for i in self.near_streets.within(at, end) {
            let (way, t) = (i, &self.streets[i as usize]);
            for i in covered(t.a.min(t.b) - 20.0, t.a.max(t.b) + 20.0) {
                let d = to_line(place(i), t.a, t.b).0 - t.half;
                if d < s.road[i] {
                    s.road[i] = d;
                    s.road_kind[i] = 1.0;
                    (s.road_of[i], s.road_half[i], s.road_side[i]) = (3 * way + 2, t.half, side(place(i), t.a, t.b));
                }
            }
        }
        let works = if built { self.built.near.within(at, end) } else { vec![] };
        for k in &works {
            let (Built::Way { a, b, half, road }, ends) = (self.built.all[*k as usize], self.built.ends[*k as usize]) else { continue };
            for i in covered(a.min(b) - half as f64 - BANKS, a.max(b) + half as f64 + BANKS) {
                let (d, t) = to_line(place(i), a, b);
                let d = d - half;
                if d < s.road[i] {
                    s.road[i] = d;
                    s.road_kind[i] = road as u8 as f32;
                    (s.road_of[i], s.road_half[i], s.road_side[i]) = (u32::MAX - self.built.line[*k as usize], half, side(place(i), a, b));
                    let level = lerp(ends[0], ends[1], t);
                    let far = 2.5 + (s.height[i] - level).abs() * 1.5;
                    s.height[i] = lerp(level, s.height[i], smoothstep(0.6, far.min(BANKS as f32 - 1.0), d));
                }
            }
        }
        for i in 0..all {
            let p = place(i);
            let calm = smoothstep(2.0, 14.0, s.road[i]) * smoothstep(1.0, 12.0, s.river[i]);
            let mut clear: f32 = 1.0;
            for c in &sites {
                clear = clear.min(smoothstep(0.8, 1.2, c.at.distance(p) as f32 / c.radius));
            }
            if s.height[i] > 1.0 {
                s.woods[i] = woods(r, seed, mixes[i], p, s.height[i], slopes[i]) * calm * clear;
            }
            let farmed = blend(r, mixes[i], |b| b.fields);
            if farmed > 0.0 && slopes[i] < 0.2 && s.height[i] > 2.0 {
                (s.crop[i], s.hedge[i]) = field(seed, p, farmed);
                s.hedge[i] = s.hedge[i].min(s.road[i] - 1.5).min(s.river[i] - 5.0).min((0.2 - slopes[i]) * 120.0).min(if s.woods[i] > 0.1 { -1.0 } else { FAR }).min((0.2 - s.paved[i]) * 40.0);
            }
        }
        if houses {
            for i in self.near_houses.within(at, end) {
                let h = self.houses[i as usize];
                for i in covered(h.at - h.half - 5.0, h.at + h.half + 5.0) {
                    let d = h.distance(place(i));
                    s.height[i] = lerp(h.y, s.height[i], smoothstep(1.2, 5.0, d));
                    // Trodden ground around it.
                    s.hedge[i] = s.hedge[i].min(d - 4.0);
                }
            }
        }
        for k in works {
            let b = self.built.all[k as usize];
            let (lo, hi) = b.reach();
            for i in covered(lo, hi) {
                let d = b.distance(place(i));
                match b {
                    Built::Way { .. } => {}
                    Built::Floor { y, .. } => {
                        if houses {
                            s.height[i] = lerp(y, s.height[i], smoothstep(1.2, BLEND as f32, d));
                        }
                        s.hedge[i] = s.hedge[i].min(d - 4.0);
                        s.woods[i] *= smoothstep(1.0, BLEND as f32, d);
                    }
                    Built::Clear { paved, .. } => {
                        if paved {
                            s.paved[i] = s.paved[i].max(smoothstep(1.6, 0.1, d));
                        }
                        s.hedge[i] = s.hedge[i].min(d);
                        s.woods[i] *= smoothstep(0.0, 4.0, d);
                    }
                }
            }
        }
        s
    }

    /// Height and kind of ground for walking in one chunk, as tiles for the crowd.
    pub fn tiles(&self, c: (i32, i32), s: &Surface) -> Vec<((i32, i32), Given)> {
        let corner = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        let n = s.n;
        let mut kinds = vec![b'2'; (CHUNK * CHUNK) as usize];
        // Between four points of the surface.
        let mid = |v: &[f32], x: usize, z: usize| {
            let (i, u, w) = (x / 2 + z / 2 * n, if x % 2 == 0 { 0.25 } else { 0.75 }, if z % 2 == 0 { 0.25 } else { 0.75 });
            lerp(lerp(v[i], v[i + 1], u), lerp(v[i + n], v[i + n + 1], u), w)
        };
        let (half, size) = (self.half(), CHUNK as usize);
        for z in 0..size {
            for x in 0..size {
                let p = corner + DVec2::new(x as f64 + 0.5, z as f64 + 0.5);
                let i = x / 2 + z / 2 * n;
                let h = mid(&s.height, x, z);
                let deep = if s.river[i] < 2.0 { mid(&s.water, x, z) - h } else { -1.0 }.max(-0.15 - h);
                let rise = (s.height[i + 1] - s.height[i]).abs().max((s.height[i + n] - s.height[i]).abs()).max((s.height[i + n + 1] - s.height[i]).abs() * 0.7) / STEP as f32;
                let road = mid(&s.road, x, z);
                kinds[x + z * size] = if p.x.abs() > half || p.y.abs() > half {
                    SOLID
                } else if road < 0.0 {
                    b'0'
                } else if deep > 0.6 {
                    WATER
                } else if rise > 0.95 {
                    SOLID
                } else if deep > 0.0 {
                    b'8'
                } else if rise > 0.6 {
                    b'8'
                } else if rise > 0.35 {
                    b'5'
                } else if s.paved[i] > 0.5 {
                    b'1'
                } else if s.woods[i] > 0.3 {
                    b'4'
                } else {
                    b'2'
                };
            }
        }
        for r in self.rocks(c, s).into_iter().filter(|r| r.half.x > 0.8) {
            let (q, half) = (r.at - corner, r.half.x as f64 * 0.8);
            let from = |v: f64| (v - half).max(0.0) as usize..((v + half).ceil().clamp(0.0, size as f64)) as usize;
            for z in from(q.y) {
                for x in from(q.x) {
                    let k = &mut kinds[x + z * size];
                    if k.is_ascii_digit() {
                        *k = b'9';
                    }
                }
            }
        }
        for t in self.trees(c, s) {
            let q = t.at - corner;
            let k = &mut kinds[q.x as usize + q.y as usize * size];
            if k.is_ascii_digit() {
                *k = b'9';
            }
        }
        for i in self.near_houses.within(corner, corner + CHUNK as f64) {
            let h = &self.houses[i as usize];
            let (lo, hi) = ((h.at - h.half - corner).round(), (h.at + h.half - corner).round());
            for z in lo.y.max(0.0) as usize..hi.y.clamp(0.0, size as f64) as usize {
                for x in lo.x.max(0.0) as usize..hi.x.clamp(0.0, size as f64) as usize {
                    kinds[x + z * size] = SOLID;
                }
            }
        }
        let tile = TILE as usize;
        (0..TILES * TILES).map(|t| {
            let (tx, tz) = ((t % TILES) as usize * tile, (t / TILES) as usize * tile);
            let k: Vec<Kind> = (0..tile * tile).map(|i| kinds[tx + i % tile + (tz + i / tile) * size]).collect();
            let heights = std::array::from_fn::<f32, { HEIGHTS * HEIGHTS }, _>(|i| s.height[tx / 2 + i % HEIGHTS + (tz / 2 + i / HEIGHTS) * n]);
            ((c.0 * TILES + t % TILES, c.1 * TILES + t / TILES), Given { kinds: k.into_boxed_slice().try_into().expect("whole tile"), heights: Box::new(heights) })
        }).collect()
    }

    /// The surface of a chunk as feet meet it.
    pub fn walked(&self, c: (i32, i32)) -> Surface {
        self.surface(DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64, STEP as f64, (CHUNK / STEP) as usize + 1, For::Feet)
    }

    /// Trees of a chunk. `s` is its surface at any fineness.
    pub fn trees(&self, c: (i32, i32), s: &Surface) -> Vec<TreeAt> {
        let mut out = vec![];
        let r = &self.recipe;
        let many = CHUNK / TREE;
        let corner = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        let value = |v: &[f32], p: DVec2| s.value(v, p);
        for k in 0..many * many {
            let (x, z) = (k % many, k / many);
            let mut rng = Rng::new(self.seed ^ 301, (c.0 * many + x) as i64, (c.1 * many + z) as i64);
            let at = corner + (DVec2::new(x as f64, z as f64) + DVec2::new(rng.range(0.1, 0.9) as f64, rng.range(0.1, 0.9) as f64)) * TREE as f64;
            let woods = value(&s.woods, at);
            // Single trees in the open, and rows of them where fields meet.
            let hedge = value(&s.hedge, at);
            let alone = if value(&s.paved, at) > 0.3 || value(&s.road, at) < 2.5 || value(&s.river, at) < 1.5 || value(&s.height, at) < 0.8 { 0.0 } else if hedge.abs() < 2.0 && value(&s.crop, at) > 0.0 { 0.32 } else if hedge > 0.0 { 0.0 } else {
                // Groves in the meadows, and company for rivers.
                0.04 + smoothstep(0.3, 0.75, noise(self.seed ^ 303, at.x / 70.0, at.y / 70.0)) * 0.4 + if value(&s.river, at) < 12.0 { 0.3 } else { 0.0 }
            };
            if rng.f() > (woods * 0.92).max(alone) {
                continue;
            }
            let m = mix(r, self.seed, at);
            let band = &r.bands[if rng.f() < m.2 { m.1 } else { m.0 }];
            if band.trees.is_empty() || value(&s.height, at) > band.treeline + 60.0 {
                continue;
            }
            // Kinds stand in groups.
            let group = noise(self.seed ^ 302, at.x / 130.0, at.y / 130.0) * 0.5 + 0.5;
            let wet = value(&s.river, at) < 13.0 && band.trees.iter().any(|t| r.trees[r.tree(&t.0)].wet) && rng.f() < 0.75;
            let fits = || band.trees.iter().filter(|t| r.trees[r.tree(&t.0)].wet == wet);
            let total: f32 = fits().map(|t| t.1).sum();
            let mut want = (group * 0.7 + rng.f() * 0.3).clamp(0.0, 0.999) * total;
            let Some((name, _)) = fits().find(|t| { want -= t.1; want < 0.0 }).or_else(|| fits().next()) else { continue };
            let kind = r.tree(name);
            if rng.f() > (TREE as f32 / r.trees[kind].apart).powi(2) || self.near_houses.at(at).iter().any(|h| self.houses[*h as usize].distance(at) < 2.5) || self.built.is_near(at, 2.5) {
                continue;
            }
            let id = (c.0 as i64 + 512) << 18 | (c.1 as i64 + 512) << 8 | k as i64;
            out.push(TreeAt { id, kind, at, y: value(&s.height, at), turn: rng.range(0.0, 360.0), size: rng.range(0.75, 1.25) * lerp(0.7, 1.0, woods.max(0.4)) });
        }
        out
    }

    /// Rows of letters for a map, `n` x `n` cells of `step` metres. What is narrow is never lost between cells.
    pub fn sketch(&self, at: DVec2, step: f64, n: usize) -> Vec<String> {
        let s = self.surface(at + step * 0.5, step, n, For::Sight);
        let half = step as f32 * 0.5;
        let letter = |i: usize| match () {
            _ if s.road[i] < half - 1.0 => ['-', '=', '#'][s.road_kind[i].round().clamp(0.0, 2.0) as usize],
            _ if s.height[i] < 0.0 || s.river[i] < half - 1.0 => '~',
            _ if s.paved[i] > 0.5 => 'p',
            _ if s.woods[i] > 0.35 => 'w',
            _ if s.crop[i] > 0.0 && s.hedge[i] > 0.0 => 'f',
            _ if s.stony[i] > 0.75 => 'r',
            _ => '.',
        };
        (0..n).map(|z| (0..n).map(|x| letter(z * n + x)).collect()).collect()
    }

    /// Height of the ground at one place.
    pub fn height(&self, p: DVec2) -> f32 {
        self.height_of(p, true)
    }
    fn height_of(&self, p: DVec2, built: bool) -> f32 {
        // The same points as a chunk, so the answer is the same as when it is loaded.
        let q = (p / STEP as f64).floor() * STEP as f64;
        let s = self.surface_with(q, STEP as f64, 2, For::Feet, true, built);
        let (u, v) = (((p.x - q.x) / STEP as f64) as f32, ((p.y - q.y) / STEP as f64) as f32);
        let [a, b, c, d] = [s.height[0], s.height[1], s.height[2], s.height[3]];
        if u > v { a + (b - a) * u + (d - b) * v } else { a + (c - a) * v + (d - c) * u }
    }
    pub fn band(&self, p: DVec2) -> &str {
        let m = mix(&self.recipe, self.seed, p);
        &self.recipe.bands[if m.2 < 0.5 { m.0 } else { m.1 }].name
    }
}

/// Metres from the line through two points, positive on one side.
fn side(p: DVec2, a: DVec2, b: DVec2) -> f32 {
    (b - a).normalize_or(DVec2::X).perp_dot(p - a) as f32
}

/// How far a road changes the ground beside it.
const REACH: f64 = 26.0;

/// Half the grass between two fields. Wide enough that no square of the ground reaches into both.
const BALK: f32 = 1.75;

/// Which crop grows somewhere, and how far the edge of its field is.
fn field(seed: u64, p: DVec2, farmed: f32) -> (f32, f32) {
    // Each neighbourhood has ploughed in its own direction.
    const AREA: f64 = 620.0;
    let c = (p / AREA).floor();
    let (mut best, mut second) = ((f64::MAX, 0, 0), f64::MAX);
    for z in -1..=1 {
        for x in -1..=1 {
            let (i, j) = (c.x as i64 + x, c.y as i64 + z);
            let h = hash(seed ^ 401, i, j);
            let q = (DVec2::new(i as f64, j as f64) + DVec2::new((h & 0xffff) as f64, (h >> 16 & 0xffff) as f64) / 65536.0) * AREA;
            let d = q.distance(p);
            if d < best.0 {
                second = best.0;
                best = (d, i, j);
            } else {
                second = second.min(d);
            }
        }
    }
    let h = hash(seed ^ 402, best.1, best.2);
    let mut edge = ((second - best.0) / 2.0) as f32 - 3.0;
    let (sin, cos) = libm::sincos((h % 180) as f64 * std::f64::consts::PI / 180.0);
    let q = DVec2::new(cos, sin).rotate(p);
    let (long, wide) = (120.0 + (h >> 8 & 63) as f64 * 2.0, 34.0 + (h >> 16 & 31) as f64 * 1.6);
    let row = (q.y / wide).floor();
    let shift = (hash(seed ^ 403, row as i64, h as i64) % 97) as f64;
    let part = ((q.x + shift) / long).floor();
    let (u, v) = ((q.x + shift) - part * long, q.y - row * wide);
    edge = edge.min(u.min(long - u).min(v).min(wide - v) as f32 - BALK);
    let own = hash(seed ^ 404 ^ h, part as i64, row as i64);
    let grown = (own & 0xff) as f32 / 255.0;
    // Fields lie together, with meadows between them.
    let open = noise(seed ^ 405, p.x / 900.0, p.y / 900.0) * 0.5 + 0.5;
    if grown > farmed * (0.55 + open * 0.75) {
        return (0.0, -edge - 2.0 * BALK);
    }
    // It is early summer: most of it is green or nearly ripe, little is ploughed.
    const SOWN: [u8; 10] = [1, 1, 1, 3, 3, 4, 5, 5, 6, 2];
    (SOWN[((own >> 8) % SOWN.len() as u64) as usize] as f32 / 6.0, edge)
}
