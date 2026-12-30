//! The finished land, and what the ground is like at any place and at any fineness.
//!
//! Everything about a place follows from the recipe, the seed and the place alone. So a chunk is the
//! same whoever asks for it, when, and in which order, and its edges fit those of its neighbours.

use crate::bins::{to_line, Bins};
use crate::built::{Built, Works, BANKS, BLEND, SHORE};
use crate::network::Network;
use crate::old_town::Line;
use crate::noise::{fbm, hash, lerp, noise, smoothstep, Rng};
use crate::recipe::{BarrierKind, Copses, Layout, Recipe};
use crate::relief::{blend, mix, Relief, BANK};
use crate::town::{paved, woods, House, Street, Towns};
use crate::ways::{Piece, Ways, BESIDE};
use mote_core::glam::{DVec2, Vec2};
use std::sync::{Arc, PoisonError, RwLock};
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
    /// Open squares of towns: middle and half size.
    pub squares: Vec<(DVec2, DVec2)>,
    /// Open blocks with trees in them, the same way.
    pub parks: Vec<(DVec2, DVec2)>,
    /// Trams and underground lines.
    pub lines: Vec<Line>,
    pub houses: Vec<House>,
    pub near_roads: Bins,
    /// Pieces of roads as (road, point).
    pub road_pieces: Vec<(u32, u32)>,
    pub near_streets: Bins,
    /// Trodden ways from doors to the road.
    pub paths: Vec<Vec<DVec2>>,
    /// Pieces of them as (path, point).
    path_pieces: Vec<(u32, u32)>,
    near_paths: Bins,
    /// Which roads and streets go on as one: the smallest number among them.
    one_road: Vec<u32>,
    one_street: Vec<u32>,
    pub near_rails: Bins,
    pub near_houses: Bins,
    near_sites: Bins,
    /// What was built on it since.
    /// Behind a lock, because threads that make tiles keep the land while something is built on it.
    works: RwLock<Arc<Works>>,
}

/// Values at `n` x `n` points, `step` metres apart, rows along +x.
#[derive(Clone)]
pub struct Surface {
    pub at: DVec2,
    pub step: f64,
    pub n: usize,
    pub height: Vec<f32>,
    /// Metres to the edge of the nearest road, street or railway; negative on it.
    pub road: Vec<f32>,
    /// 0 a track of earth, 1 a road, 2 rails.
    pub road_kind: Vec<f32>,
    /// Metres to the bank of the nearest river; negative in it.
    pub river: Vec<f32>,
    /// Height of its water.
    pub water: Vec<f32>,
    /// Metres from the nearest wall, where it stands.
    pub wall: Vec<f32>,
    /// Which way it runs; the length is how fast, 1 at most.
    pub flow: Vec<Vec2>,
    pub paved: Vec<f32>,
    pub woods: Vec<f32>,
    /// Belongs to a great forest, 0 to 1.
    pub forest: Vec<f32>,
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
            at, step, n, height: vec![0.0; all], road: vec![FAR; all], road_kind: vec![0.0; all], river: vec![FAR; all], water: vec![-FAR; all], flow: vec![Vec2::ZERO; all], wall: vec![FAR; all], paved: vec![0.0; all], woods: vec![0.0; all], forest: vec![0.0; all],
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
        self.rise(p).length()
    }
    /// The same along x and along z.
    pub fn rise(&self, p: DVec2) -> Vec2 {
        let (i, ..) = self.cell(p);
        let h = &self.height;
        Vec2::new(h[i + 1] - h[i] + h[i + self.n + 1] - h[i + self.n], h[i + self.n] - h[i] + h[i + self.n + 1] - h[i + 1]) / (2.0 * self.step as f32)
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
/// How far a road sinks in under its wheels, 1 for earth. `stony` is as drawn, 1 for paving, which hardly does.
pub(crate) fn soft(stony: f32) -> f32 {
    1.0 - 0.85 * smoothstep(0.6, 0.9, stony)
}
/// Water that runs faster than this never freezes.
const RUSHES: f32 = 0.6;
/// Ice that carries: ground without anything on it, a little slower than grass.
pub const ICE: Kind = b'3';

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
        let mut recipe = recipe;
        recipe.berth(seed);
        let mut relief = Relief::new(&recipe, seed);
        let mut network = Network::new(&recipe, &relief);
        if recipe.edge.is_some() {
            relief.fords = network.fords(&relief);
        }
        network.mark(&relief);
        let towns = Towns::new(&recipe, &relief, &mut network);
        let (streets, houses, squares, parks, lines) = (towns.streets, towns.houses, towns.squares, towns.parks, towns.lines);
        let mut l = Land { recipe, seed, relief, network, streets, squares, parks, lines, houses, near_roads: Bins::default(), road_pieces: vec![], near_streets: Bins::default(), paths: vec![], path_pieces: vec![], near_paths: Bins::default(), one_road: vec![], one_street: vec![], near_rails: Bins::default(), near_houses: Bins::default(), near_sites: Bins::default(), works: RwLock::default() };
        for (i, s) in l.network.sites.iter().enumerate() {
            l.near_sites.add(s.at - s.radius as f64 * 1.4, s.at + s.radius as f64 * 1.4, i);
        }
        for (i, h) in l.houses.iter().enumerate() {
            l.near_houses.add(h.at - h.half - 13.0, h.at + h.half + 13.0, i);
        }
        // Before roads and streets are filed: the shore is that of the land as it was.
        let (havens, ways) = crate::havens::build(&l);
        l.relief.havens = havens;
        l.streets.extend(ways);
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
        l.join_roads();
        // Floors lie on the ground as roads have left it.
        for i in 0..l.houses.len() {
            let h = l.houses[i];
            let s = l.surface_with(h.at - h.half, h.half.max_element(), 3, For::Sight, false, false);
            l.houses[i].y = s.height.iter().sum::<f32>() / 9.0;
        }
        for i in 0..l.houses.len() {
            if let Some(path) = l.path_from(i) {
                for (k, p) in path.windows(2).enumerate() {
                    l.near_paths.add_line(p[0], p[1], 12.0, l.path_pieces.len());
                    l.path_pieces.push((l.paths.len() as u32, k as u32));
                }
                l.paths.push(path);
            }
        }
        l
    }

    /// What is built on it now.
    pub fn built(&self) -> Arc<Works> {
        self.works.read().unwrap_or_else(PoisonError::into_inner).clone()
    }
    /// Say what is built on it now, instead of what was before. Returns the boxes in which something changed.
    pub fn build(&self, all: Vec<Built>) -> Vec<(DVec2, DVec2)> {
        let now = self.built();
        let changed = |a: &[Built], b: &[Built]| a.iter().filter(|x| !b.contains(x)).map(Built::reach).collect::<Vec<_>>();
        let mut areas = changed(&now.all, &all);
        areas.extend(changed(&all, &now.all));
        if !areas.is_empty() {
            let works = Arc::new(Works::new(all, |p| self.height_of(p, false)));
            *self.works.write().unwrap_or_else(PoisonError::into_inner) = works;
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
        let isles: Vec<_> = l.isles.iter().filter(|i| i.touches(at, end)).collect();
        let mut covers = vec![None; if isles.is_empty() { 0 } else { all }];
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
                if matches!(r.places[c.place].layout, Layout::Streets | Layout::OldTown) {
                    town = town.max(paved(seed, c.at, c.radius, p));
                }
            }
            if let Some(isle) = isles.iter().find(|i| i.touches(p, p)) {
                rough *= isle.rough;
                covers[i] = Some((isle.cover(p), isle.share(p)));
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
            if let Some(Some((c, share))) = covers.get(i) {
                s.stony[i] = lerp(s.stony[i], c[0], *share);
            }
            if let Some(z) = l.wall_z(p.x) {
                s.stony[i] = s.stony[i].max(smoothstep(60.0, 420.0, (z - p.y) as f32) * 0.95);
            }
            mixes.push(m);
        }
        let forests: Vec<_> = self.network.forests.iter().filter(|f| { let far = f.radius as f64 * 1.6; f.at.cmpge(at - far).all() && f.at.cmple(end + far).all() }).collect();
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
            let bank = BANK + (a.half.max(b.half) as f64 - 45.0).max(0.0);
            let flow = (b.at - a.at).normalize_or_zero().as_vec2();
            for i in covered(a.at.min(b.at) - bank, a.at.max(b.at) + bank) {
                let (d, t) = to_line(place(i), a.at, b.at);
                let d = d - lerp(a.half, b.half, t);
                if d < s.river[i] {
                    s.river[i] = d;
                    s.water[i] = lerp(a.level, b.level, t);
                    s.flow[i] = flow * lerp(a.rush, b.rush, t);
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
                    let ford = l.fords.iter().map(|f| f.distance(place(i)) as f32).fold(FAR, f32::min);
                    s.height[i] = level + 0.7 - smoothstep(1.0, -7.0, d) * lerp(1.1, 2.9, smoothstep(9.0, 17.0, ford));
                }
            } else {
                s.water[i] = -FAR;
            }
        }
        for (c, radius, y) in self.network.shelves.iter().filter(|c| { let far = c.1 as f64 * 4.0; c.0.cmpge(at - far).all() && c.0.cmple(end + far).all() }) {
            for i in 0..all {
                let d = c.distance(place(i)) as f32;
                let far = 2.0 + (s.height[i] - y).abs() * 0.55;
                s.height[i] = lerp(*y, s.height[i], smoothstep(*radius, radius + far.min(radius * 3.0), d));
            }
        }
        // Roads and rails cut into slopes and lie on banks.
        let mut target = vec![f32::NAN; all];
        let mut line = |s: &mut Surface, a: &crate::network::WayPoint, b: &crate::network::WayPoint, half: f32, kind: f32| {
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
            let w = &self.network.roads[w as usize];
            line(&mut s, &w.points[k as usize], &w.points[k as usize + 1], w.kind.half(), (w.kind as u32).min(1) as f32);
        }
        for i in self.near_rails.within(at, end) {
            let p = &self.network.rails[i as usize..i as usize + 2];
            line(&mut s, &p[0], &p[1], 2.4, 2.0);
        }
        for i in 0..all {
            if s.road[i] < REACH as f32 && target[i].is_finite() {
                let far = 2.5 + (s.height[i] - target[i]).abs() * 1.5;
                s.height[i] = lerp(target[i], s.height[i], smoothstep(0.6, far.min(REACH as f32 - 1.0), s.road[i]));
            }
        }
        for i in self.near_streets.within(at, end) {
            let t = &self.streets[i as usize];
            for i in covered(t.a.min(t.b) - 20.0, t.a.max(t.b) + 20.0) {
                let d = to_line(place(i), t.a, t.b).0 - t.half;
                if d < s.road[i] {
                    s.road[i] = d;
                    s.road_kind[i] = 1.0;
                }
            }
        }
        let all_built = self.built();
        let works = if built { all_built.near.within(at, end) } else { vec![] };
        for k in self.near_paths.within(at, end) {
            let (a, b) = self.path_piece(k);
            for i in covered(a.min(b) - 12.0, a.max(b) + 12.0) {
                let d = to_line(place(i), a, b).0 - PATH;
                if d < s.road[i] {
                    (s.road[i], s.road_kind[i]) = (d, 0.0);
                }
            }
        }
        // Where several ways are near, the ground lies between their heights, the nearest counting most.
        let mut levels: Vec<(f32, f32, f32)> = vec![(0.0, 0.0, FAR); if works.is_empty() { 0 } else { all }];
        for k in &works {
            let (Built::Way { a, b, half, kind, .. }, ends) = (all_built.all[*k as usize], all_built.ends[*k as usize]) else { continue };
            let (lo, hi) = all_built.all[*k as usize].reach();
            for i in covered(lo, hi) {
                let (d, t) = to_line(place(i), a, b);
                let half = lerp(half[0], half[1], t);
                let d = d - half;
                let weight = 1.0 / (d.max(0.0) + 0.4).powi(3);
                // Where it fades it has not been levelled either.
                let far = d + BANKS as f32 * (1.0 - half.min(1.0));
                let l = &mut levels[i];
                *l = (l.0 + lerp(ends[0], ends[1], t) * weight, l.1 + weight, l.2.min(far));
                if d < s.road[i] {
                    (s.road[i], s.road_kind[i]) = (d, lerp(kind[0], kind[1], t));
                }
            }
        }
        for (i, (sum, weight, d)) in levels.into_iter().enumerate().filter(|l| l.1.1 > 0.0) {
            let level = sum / weight;
            let far = 2.5 + (s.height[i] - level).abs() * 1.5;
            s.height[i] = lerp(level, s.height[i], smoothstep(0.6, far.min(BANKS as f32 - 1.0), d));
        }
        if what == For::Sight && step <= 4.0 {
            // As it is drawn: roads that meet are one surface.
            let ways = self.ways(at, end, built);
            for i in 0..all {
                if let Some(w) = Some(place(i)).filter(|_| s.road[i] < BESIDE as f32).and_then(|p| ways.at(p)) {
                    (s.road[i], s.road_kind[i]) = (w.edge, w.kind);
                }
            }
        }
        for w in l.lines.iter().filter(|w| w.kind == BarrierKind::Wall && [at.x, (at.x + end.x) / 2.0, end.x].iter().any(|x| { let z = w.z(*x); z > at.y - 300.0 && z < end.y + 300.0 })) {
            for i in 0..all {
                let p = place(i);
                let d = w.off(p).abs() as f32;
                if d < 40.0 && s.river[i] > 1.0 && s.height[i] > 0.8 && !self.network.gaps.iter().any(|g| g.0.distance(p) < g.1 as f64) {
                    s.wall[i] = s.wall[i].min(d);
                }
            }
        }
        for i in 0..all {
            let p = place(i);
            let calm = smoothstep(2.0, 14.0, s.road[i]) * smoothstep(1.0, 12.0, s.river[i]) * smoothstep(3.0, 9.0, s.wall[i]);
            let mut clear: f32 = 1.0;
            for c in &sites {
                clear = clear.min(smoothstep(0.8, 1.2, c.at.distance(p) as f32 / c.radius));
            }
            if s.height[i] > 1.0 {
                let mut w = match covers.get(i) { Some(Some((c, _))) => c[1] * smoothstep(1.5, 5.0, s.height[i]), _ => woods(r, seed, mixes[i], p, s.height[i], slopes[i]) };
                if forests.iter().any(|f| f.at.distance(p) < f.radius as f64 * 1.6) {
                    // None grows in the ice, whatever the map says.
                    let line = crate::relief::blend(r, mixes[i], |b| b.treeline.min(5000.0));
                    s.forest[i] = self.forest(p) * calm * clear * smoothstep(line + 150.0, line, s.height[i]);
                    // Glades, few and small.
                    w = w.max(s.forest[i] * smoothstep(-0.62, -0.5, noise(seed ^ 407, p.x / 75.0, p.y / 75.0)));
                }
                s.woods[i] = w * calm * clear;
            }
            let copse = match &r.copses {
                Some(c) if s.height[i] > 1.5 && slopes[i] < 0.45 => copse(seed, c, p) * calm * clear,
                _ => 0.0,
            };
            s.woods[i] = s.woods[i].max(copse * 0.85);
            let farmed = match covers.get(i) { Some(Some((c, _))) => c[2], _ => blend(r, mixes[i], |b| b.fields) };
            if farmed > 0.0 && slopes[i] < 0.2 && s.height[i] > 2.0 {
                (s.crop[i], s.hedge[i]) = field(seed, p, farmed);
                s.hedge[i] = s.hedge[i].min(s.road[i] - 1.5).min(s.river[i] - 5.0).min((0.2 - slopes[i]) * 120.0).min(if s.woods[i] > 0.1 { -1.0 } else { FAR }).min((0.2 - s.paved[i]) * 40.0);
                // The plough goes round a copse.
                if copse > 0.0 {
                    s.hedge[i] = s.hedge[i].min(1.0 - copse * 12.0);
                }
                // Nobody has ploughed between mines for a long time.
                if s.hedge[i] > 0.0 {
                    let off = |w: &crate::relief::Line| (w.off(p).abs() - w.half) as f32 - 4.0;
                    s.hedge[i] = l.lines.iter().filter(|w| w.kind == BarrierKind::Mines).map(off).fold(s.hedge[i], f32::min);
                }
            }
        }
        if houses {
            for i in self.near_houses.within(at, end) {
                let h = self.houses[i as usize];
                for i in covered(h.at - h.half - 13.0, h.at + h.half + 13.0) {
                    let d = h.distance(place(i));
                    s.height[i] = lerp(h.y, s.height[i], smoothstep(1.2, 5.0, d));
                    // Trodden ground around it, a kitchen garden, and only then what was ploughed.
                    let p = place(i);
                    s.hedge[i] = s.hedge[i].min(d - 7.5 - 3.0 * noise(seed ^ 413, p.x / 11.0, p.y / 11.0));
                }
            }
        }
        for i in 0..covers.len() {
            let p = place(i);
            let Some(isle) = isles.iter().find(|i| i.touches(p, p)) else { continue };
            // Paved up to the walls, and a little trodden earth where a town ends.
            if sites.iter().any(|c| r.places[c.place].paved && c.at.distance(p) < c.radius as f64 * 1.4) {
                let d = self.near_houses.at(p).iter().map(|h| self.houses[*h as usize].distance(p)).fold(FAR, f32::min);
                // Squares too: open ground with houses on three sides, or between the houses and the quay.
                let mut sides = [FAR; 4];
                if d > 2.0 {
                    for h in self.near_houses.within(p - 24.0, p + 24.0) {
                        let h = &self.houses[h as usize];
                        let (way, k) = (h.at - p, h.distance(p));
                        let side = &mut sides[(way.x > way.y) as usize * 2 + (way.x > -way.y) as usize];
                        *side = side.min(k);
                    }
                    if let Some((d, _)) = isle.masonry.level(p).filter(|(_, y)| s.height[i] > y - 0.7) {
                        let far = sides.iter().copied().fold(FAR, f32::min).max(d);
                        sides[0] = sides[0].min(far);
                        sides[1] = sides[1].min(far);
                        sides[2] = sides[2].min(far);
                    }
                    sides.sort_by(f32::total_cmp);
                }
                // Nobody has set stones on a slope that is open. There a narrow strip follows the walls, and the land begins.
                let climb = |way: DVec2| (isle.height(p + way) - isle.height(p - way)).abs() / 8.0;
                let level = if d > 2.0 { smoothstep(0.2, 0.1, climb(DVec2::X * 4.0).max(climb(DVec2::Y * 4.0))) } else { 0.0 };
                let near = (d + 0.8 * noise(seed ^ 415, p.x / 5.0, p.y / 5.0), sides[2] - 14.0 + 1.5 * noise(seed ^ 415, p.x / 5.0, p.y / 5.0));
                // Never below the water of a quay.
                let stones = smoothstep(4.6, 1.2, near.0).max(smoothstep(8.5, 6.0, near.1) * level);
                s.paved[i] = s.paved[i].max(stones * smoothstep(0.7, 1.2, s.height[i]));
                s.woods[i] *= smoothstep(4.0, 12.0, d);
                // Soil has gathered against the walls, and bare rock begins beyond it.
                s.stony[i] *= 0.2 + 0.8 * smoothstep(5.0, 22.0, d);
                s.hedge[i] = s.hedge[i].min(d - 12.0);
            }
            // Tended soil between the rows of vines.
            let vines = isle.vines(p) as f32;
            if vines > -6.0 {
                s.woods[i] *= smoothstep(0.0, -6.0, vines);
                (s.crop[i], s.hedge[i]) = (2.0 / 6.0, (vines + 0.6).min(s.road[i] - 1.5));
                s.stony[i] = s.stony[i].min(0.5);
            }
        }
        let havens: Vec<_> = l.havens.iter().filter(|h| { let far = DVec2::splat(120.0); h.masonry.touches(at - far, end + far) }).collect();
        for h in &havens {
            for i in 0..all {
                let p = place(i);
                let Some((y, paved)) = h.ground(p, s.height[i]) else { continue };
                s.height[i] = y;
                s.paved[i] = s.paved[i].max(paved);
                // Nothing grows or is ploughed on filled ground.
                if y > 0.5 {
                    s.woods[i] *= 1.0 - paved.max(0.6);
                    s.hedge[i] = s.hedge[i].min(-4.0);
                }
            }
        }
        for m in l.masonry().filter(|m| m.touches(at, end)) {
            for i in 0..all {
                let p = place(i);
                let Some((d, y)) = m.level(p) else { continue };
                // The edge of masonry falls off at once, as far as points two metres apart can show it.
                let land = s.height[i];
                s.height[i] = if what == For::Sight && land < y {
                    // Masonry is drawn over it (`on_quays`), and what lies below stays under water.
                    lerp(y - 0.25, land, smoothstep(-2.4, -0.3, d))
                } else {
                    lerp(y, land, smoothstep(0.0, 2.2, d))
                };
                s.paved[i] = s.paved[i].max(smoothstep(0.6, 0.0, d));
                s.stony[i] = s.stony[i].max(smoothstep(6.0, 1.0, d));
            }
        }
        for c in sites.iter().filter(|c| r.places[c.place].yards) {
            let far = c.radius as f64 * 1.4;
            let squares: Vec<_> = self.squares.iter().filter(|q| q.0.distance(c.at) < far).collect();
            for i in covered(c.at - far, c.at + far) {
                let p = place(i);
                if matches!(r.places[c.place].layout, Layout::Streets | Layout::OldTown) {
                    // Flagstones along the streets and in the square, and yards behind the houses.
                    let open = squares.iter().map(|q| { let d = (p - q.0).abs() - q.1; d.x.max(d.y) as f32 }).fold(FAR, f32::min);
                    s.paved[i] *= 1.0 - smoothstep(3.0, 6.5, s.road[i].min(open + 3.0) + 2.0 * noise(seed ^ 411, p.x / 23.0, p.y / 23.0));
                } else {
                    // Trodden between the houses, grass around them, and only then the field.
                    let d = p.distance(c.at) as f32 + 5.0 * noise(seed ^ 412, p.x / 17.0, p.y / 17.0);
                    s.hedge[i] = s.hedge[i].min(d - c.radius * 0.75);
                    s.stony[i] = s.stony[i].max(0.72 * smoothstep(21.0, 11.0, d));
                }
            }
        }
        for f in &r.floors {
            if end.x < f.at.0 - f.size.0 || at.x > f.at.0 + f.size.0 || end.y < f.at.1 - f.size.1 || at.y > f.at.1 + f.size.1 {
                continue;
            }
            for i in 0..all {
                if f.has(place(i)) {
                    s.height[i] = f.height;
                }
            }
        }
        // The green, where a village meets.
        for c in sites.iter().filter(|c| r.places[c.place].green > 0.0) {
            let green = r.places[c.place].green;
            let far = green as f64 + 8.0;
            for i in covered(c.at - far, c.at + far) {
                let p = place(i);
                let d = p.distance(c.at) as f32 + 4.0 * noise(seed ^ 414, p.x / 13.0, p.y / 13.0);
                s.hedge[i] = s.hedge[i].min(d - green);
                s.woods[i] *= smoothstep(green * 0.8, green + 4.0, d);
                s.stony[i] = s.stony[i].max(0.5 * smoothstep(green * 0.6, green * 0.25, d));
            }
        }
        for k in &works {
            let b = all_built.all[*k as usize];
            let (lo, hi) = b.reach();
            for i in covered(lo, hi) {
                let d = b.distance(place(i));
                match b {
                    Built::Way { .. } | Built::Deck { .. } => {}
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
                    Built::Pond { level, half, .. } => {
                        s.hedge[i] = s.hedge[i].min(d - 5.0);
                        s.woods[i] *= smoothstep(0.0, 6.0, d);
                        // From far away nobody would see it, and one point of the ground is wider than it is.
                        if step > 8.0 || d >= s.river[i] {
                            continue;
                        }
                        (s.river[i], s.water[i], s.flow[i]) = (d, level, Vec2::ZERO);
                        let deep = (half.min_element() as f32 * 0.28).clamp(1.2, 2.4);
                        s.height[i] = if d < 1.0 { level + 0.4 - smoothstep(1.0, -5.0, d) * (deep + 0.4) } else { lerp(level + 0.4, s.height[i], smoothstep(1.0, SHORE as f32, d)) };
                    }
                }
            }
        }
        // Over all the rest, as bridges are.
        for b in works.iter().map(|k| all_built.all[*k as usize]).filter(|_| what == For::Feet) {
            let Built::Deck { y, .. } = b else { continue };
            let (lo, hi) = b.reach();
            for i in covered(lo, hi).filter(|i| b.distance(place(*i)) < 0.3) {
                (s.height[i], s.river[i], s.water[i]) = (y, FAR, -FAR);
            }
        }
        s
    }

    fn path_piece(&self, i: u32) -> (DVec2, DVec2) {
        let (path, k) = self.path_pieces[i as usize];
        let path = &self.paths[path as usize];
        (path[k as usize], path[k as usize + 1])
    }

    /// Two roads that end at one place and no third are one, and so are streets that go straight on.
    fn join_roads(&mut self) {
        fn root(of: &[u32], mut i: u32) -> u32 {
            while of[i as usize] != i {
                i = of[i as usize];
            }
            i
        }
        let join = |of: &mut Vec<u32>, a: usize, b: usize| {
            let (a, b) = (root(of, a as u32), root(of, b as u32));
            of[a.max(b) as usize] = a.min(b);
        };
        let mut roads: Vec<u32> = (0..self.network.roads.len() as u32).collect();
        for two in self.network.at_node.iter().filter(|n| n.len() == 2) {
            join(&mut roads, two[0], two[1]);
        }
        let mut streets: Vec<u32> = (0..self.streets.len() as u32).collect();
        for (i, s) in self.streets.iter().enumerate() {
            for k in self.near_streets.at(s.b).iter().map(|k| *k as usize).filter(|k| *k != i) {
                let t = &self.streets[k];
                if t.half == s.half && t.a.distance(s.b) < 0.1 && (t.b - t.a).normalize_or_zero().dot((s.b - s.a).normalize_or_zero()) > 0.99 {
                    join(&mut streets, i, k);
                }
            }
        }
        self.one_road = (0..roads.len() as u32).map(|i| root(&roads, i)).collect();
        self.one_street = (0..streets.len() as u32).map(|i| root(&streets, i)).collect();
    }

    /// All roads, streets, paths and rails that are seen in a box.
    pub fn ways(&self, lo: DVec2, hi: DVec2, built: bool) -> Ways {
        let mut out = Ways::default();
        let near = |a: DVec2, b: DVec2, half: f32| { let far = half as f64 + BESIDE; (a.max(b) + far).cmpge(lo).all() && (a.min(b) - far).cmple(hi).all() };
        for i in self.near_roads.within(lo, hi) {
            let (w, k) = self.road_pieces[i as usize];
            let (road, k) = (&self.network.roads[w as usize], k as usize);
            let (a, b, half) = (road.points[k], road.points[k + 1], road.kind.half());
            if a.free || b.free || a.town && b.town || !near(a.at, b.at, half) {
                continue;
            }
            // A bridge goes on at the height of the road, so there it is not worn.
            let deep = |k: usize| !road.points[k.saturating_sub(1)..(k + 2).min(road.points.len())].iter().any(|p| p.free) as u8 as f32;
            out.add(1 << 60 | self.one_road[w as usize] as u64, Piece { a: a.at, b: b.at, half: [half; 2], kind: [(road.kind as u32).min(1) as f32; 2], deep: [deep(k), deep(k + 1)] });
        }
        for i in self.near_streets.within(lo, hi) {
            let t = &self.streets[i as usize];
            if near(t.a, t.b, t.half) {
                out.add(2 << 60 | self.one_street[i as usize] as u64, Piece { a: t.a, b: t.b, half: [t.half; 2], kind: [1.0; 2], deep: [1.0; 2] });
            }
        }
        for i in self.near_paths.within(lo, hi) {
            let (a, b) = self.path_piece(i);
            if near(a, b, PATH) {
                out.add(3 << 60 | self.path_pieces[i as usize].0 as u64, Piece { a, b, half: [PATH; 2], kind: [0.0; 2], deep: [0.7; 2] });
            }
        }
        for i in self.near_rails.within(lo, hi) {
            let (a, b) = (self.network.rails[i as usize], self.network.rails[i as usize + 1]);
            if !(a.free || b.free) && near(a.at, b.at, 2.4) {
                out.add(4 << 60, Piece { a: a.at, b: b.at, half: [2.4; 2], kind: [2.0; 2], deep: [0.0; 2] });
            }
        }
        if built {
            let works = self.built();
            for i in works.near.within(lo, hi) {
                let it = works.all[i as usize];
                if let Built::Deck { .. } = it {
                    out.decks.push(it);
                }
                let Built::Way { a, b, half, kind, line } = it else { continue };
                if near(a, b, half[0].max(half[1])) {
                    out.add(5 << 60 | line >> 4, Piece { a, b, half, kind, deep: half.map(|h| h.min(1.0)) });
                }
            }
        }
        out
    }

    /// The nearest place on the middle of a road or street of the land, its direction, half its width and its kind.
    pub fn road_near(&self, p: DVec2, radius: f64) -> Option<(DVec2, DVec2, f32, f32)> {
        let mut best: Option<(f32, (DVec2, DVec2, f32, f32))> = None;
        let mut look = |a: DVec2, b: DVec2, half: f32, kind: f32| {
            let (d, t) = to_line(p, a, b);
            if d as f64 <= radius && best.is_none_or(|b| d < b.0) {
                best = Some((d, (a.lerp(b, t as f64), (b - a).normalize_or(DVec2::X), half, kind)));
            }
        };
        for i in self.near_roads.within(p - radius, p + radius) {
            let (w, k) = self.road_pieces[i as usize];
            let (road, k) = (&self.network.roads[w as usize], k as usize);
            let (a, b) = (road.points[k], road.points[k + 1]);
            if !(a.free || b.free || a.town && b.town) {
                look(a.at, b.at, road.kind.half(), (road.kind as u32).min(1) as f32);
            }
        }
        for i in self.near_streets.within(p - radius, p + radius) {
            let t = &self.streets[i as usize];
            look(t.a, t.b, t.half, 1.0);
        }
        best.map(|b| b.1)
    }

    /// People tread a path from a door to the road, past the houses in between. None in towns, where doors open on
    /// the pavement.
    fn path_from(&self, i: usize) -> Option<Vec<DVec2>> {
        let h = self.houses[i];
        let out = crate::town::front(h.quarter);
        let door = h.door() + out * 0.4;
        let (at, along, half, _) = self.road_near(door + out * 4.0, 60.0)?;
        let far = at.distance(door) - half as f64;
        if far < 1.5 || self.network.sites.get(h.site).is_some_and(|s| { let p = &self.recipe.places[s.place]; p.paved || p.layout == Layout::Streets && paved(self.seed, s.at, s.radius, door) > 0.3 }) {
            return None;
        }
        let mut rng = Rng::new(self.seed ^ 330, h.at.x as i64, h.at.y as i64);
        let first = door + out * (1.6 + rng.f() as f64);
        let slide = rng.range(-3.0, 3.0) as f64;
        // Straight on, or some way along the road when a house stands in between.
        for shift in [slide, -slide, 7.0, -7.0, 14.0, -14.0, 22.0, -22.0] {
            // The road may bend until there.
            let Some((end, ..)) = self.road_near(at + along * shift, 15.0) else { continue };
            // Soon, when the door is on the side and looks along the road.
            let ahead = out.dot((end - first).normalize_or(out)).max(0.25);
            let bend = first + out * (far * 0.45).min(9.0) * ahead + along * rng.range(-0.8, 0.8) as f64;
            let n = ((first.distance(end) / 1.8).ceil() as usize).clamp(3, 40);
            let mut path = vec![door];
            path.extend((0..=n).map(|k| {
                let t = k as f64 / n as f64;
                first * (1.0 - t) * (1.0 - t) + bend * 2.0 * t * (1.0 - t) + end * t * t
            }));
            let free = |p: &DVec2| self.near_houses.at(*p).iter().all(|k| *k as usize == i || self.houses[*k as usize].distance(*p) > 1.3) && !self.relief.rivers_at(*p).any(|(w, d, _)| d < w[0].half + 1.5);
            if path.iter().all(free) && path[2..].iter().all(|p| h.distance(*p) > 0.9) {
                return Some(path);
            }
        }
        None
    }

    /// The surface with still water frozen: the ice is ground. Rapids and the sea stay open. `None` where nothing freezes.
    pub fn frozen(&self, s: &Surface) -> Option<Surface> {
        let still = |i: usize| s.river[i] < 2.0 && s.flow[i].length() < RUSHES && s.water[i] > s.height[i];
        if !(0..s.height.len()).any(still) {
            return None;
        }
        let height = (0..s.height.len()).map(|i| if still(i) { s.water[i] } else { s.height[i] }).collect();
        Some(Surface { height, ..s.clone() })
    }

    /// Height and kind of ground for walking in one chunk, as tiles for the crowd. `iced` as [`Land::frozen`] gives it,
    /// where water is ice now.
    pub fn tiles(&self, c: (i32, i32), s: &Surface, iced: Option<&Surface>) -> Vec<((i32, i32), Given)> {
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
                kinds[x + z * size] = if p.x.abs() > half || p.y.abs() > half || self.recipe.floors.iter().any(|f| f.has(p)) {
                    SOLID
                } else if road < 0.0 {
                    b'0'
                } else if deep > 0.0 && iced.is_some() && [i, i + 1, i + n, i + n + 1].iter().all(|k| s.flow[*k].length() < RUSHES) && mid(&s.height, x, z) > -0.15 {
                    ICE
                } else if deep > 0.6 {
                    WATER
                } else if rise > 0.95 || self.relief.is_wall(p) && !self.network.shelves.iter().any(|c| c.0.distance(p) < c.1 as f64 + 2.0) {
                    SOLID
                } else if deep > 0.0 {
                    b'8'
                } else if rise > 0.6 {
                    b'8'
                } else if rise > 0.35 {
                    b'5'
                } else if s.paved[i] > 0.5 {
                    b'1'
                } else if s.forest[i] > 0.4 {
                    b'7'
                } else if s.woods[i] > 0.3 {
                    b'4'
                } else {
                    b'2'
                };
            }
        }
        let (lo, hi) = (corner.x, corner.x + size as f64);
        for w in self.relief.lines.iter().filter(|w| w.kind == BarrierKind::Wall && [lo, (lo + hi) / 2.0, hi].iter().any(|x| { let z = w.z(*x); z > corner.y - 300.0 && z < corner.y + 300.0 + size as f64 })) {
            for i in 0..size * size {
                let p = corner + DVec2::new((i % size) as f64 + 0.5, (i / size) as f64 + 0.5);
                if w.off(p).abs() < 0.8 && kinds[i] != WATER && kinds[i] != ICE && !self.network.gaps.iter().any(|g| g.0.distance(p) < g.1 as f64) {
                    kinds[i] = SOLID;
                }
            }
        }
        for isle in self.relief.isles.iter().filter(|i| i.touches(corner, corner + CHUNK as f64)) {
            for k in isle.near_walls.within(corner, corner + CHUNK as f64) {
                let (a, b) = isle.walls[k as usize];
                let (lo, hi) = ((a.min(b) - corner - 1.0).floor(), (a.max(b) - corner + 1.0).ceil());
                for z in lo.y.max(0.0) as usize..hi.y.clamp(0.0, size as f64) as usize {
                    for x in lo.x.max(0.0) as usize..hi.x.clamp(0.0, size as f64) as usize {
                        if to_line(corner + DVec2::new(x as f64 + 0.5, z as f64 + 0.5), a, b).0 < 0.6 && kinds[x + z * size] != WATER {
                            kinds[x + z * size] = SOLID;
                        }
                    }
                }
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
        // Nobody walks through a trunk; they step over its thin end.
        for t in self.fallen(c, s) {
            for i in 0..=(t.long * 0.7) as i32 {
                let q = t.at + t.way * i as f64 - corner;
                if q.min_element() >= 0.0 && q.max_element() < size as f64 {
                    let k = &mut kinds[q.x as usize + q.y as usize * size];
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
        // Feet stand where a road is drawn, also where wheels have worn it down.
        let ways = self.ways(corner, corner + CHUNK as f64, true);
        let height = |i: usize| {
            let p = corner + DVec2::new((i % n) as f64, (i / n) as f64) * STEP as f64;
            // Floors keep their height, however near the road is.
            let indoors = self.near_houses.at(p).iter().any(|h| self.houses[*h as usize].distance(p) < 0.5) || self.built().has_floor(p, 0.3);
            let worn = ways.at(p).filter(|_| !indoors);
            iced.unwrap_or(s).height[i] + worn.map_or(0.0, |w| w.rise * soft(lerp(s.stony[i] * 0.5, 1.0, s.paved[i])))
        };
        (0..TILES * TILES).map(|t| {
            let (tx, tz) = ((t % TILES) as usize * tile, (t / TILES) as usize * tile);
            let k: Vec<Kind> = (0..tile * tile).map(|i| kinds[tx + i % tile + (tz + i / tile) * size]).collect();
            let heights = std::array::from_fn::<f32, { HEIGHTS * HEIGHTS }, _>(|i| height(tx / 2 + i % HEIGHTS + (tz / 2 + i / HEIGHTS) * n));
            ((c.0 * TILES + t % TILES, c.1 * TILES + t / TILES), Given { kinds: k.into_boxed_slice().try_into().expect("whole tile"), heights: Box::new(heights) })
        }).collect()
    }

    /// The surface of a chunk as feet meet it.
    pub fn walked(&self, c: (i32, i32)) -> Surface {
        self.surface(DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64, STEP as f64, (CHUNK / STEP) as usize + 1, For::Feet)
    }

    /// Where on the green of a place something can stand: beside its roads and before no house. The first two spots have
    /// its large trees.
    pub fn green(&self, site: &crate::network::Site) -> Vec<DVec2> {
        let green = self.recipe.places[site.place].green as f64;
        if green <= 0.0 {
            return vec![];
        }
        let turn = Rng::new(self.seed ^ 331, site.at.x as i64, site.at.y as i64).range(0.0, 1.0) as f64;
        (0..16)
            .map(|i| {
                // Far from one another, not one after the other.
                let (sin, cos) = libm::sincos((turn + (i * 5 % 16) as f64) / 16.0 * std::f64::consts::TAU);
                (site.at + DVec2::new(cos, sin) * green * [0.62, 0.42, 0.75, 0.5][i % 4]).round()
            })
            .filter(|p| {
                self.road_near(*p, 14.0).is_none_or(|(at, _, half, _)| at.distance(*p) > half as f64 + 2.2)
                    && self.near_houses.at(*p).iter().all(|h| { let h = &self.houses[*h as usize]; h.distance(*p) > 3.0 && h.door().distance(*p) > 5.0 })
                    && !self.relief.rivers_at(*p).any(|(w, d, _)| d < w[0].half + 2.0)
            })
            .collect()
    }

    /// Trees of a chunk. `s` is its surface at any fineness.
    pub fn trees(&self, c: (i32, i32), s: &Surface) -> Vec<TreeAt> {
        let mut out = vec![];
        let (r, built) = (&self.recipe, self.built());
        let many = CHUNK / TREE;
        let corner = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        let value = |v: &[f32], p: DVec2| s.value(v, p);
        // In a great forest a second one in each square.
        let twice = s.forest.iter().any(|f| *f > 0.3) as i32;
        let mut large: Vec<DVec2> = self.near_sites.within(corner, corner + CHUNK as f64).into_iter().flat_map(|i| self.green(&self.network.sites[i as usize]).into_iter().take(2)).collect();
        if let Some(c) = &r.copses {
            // Single old trees, away from where people live and from whatever else would be in their way.
            large.extend(lone(self.seed, c, corner).into_iter().filter(|p| {
                value(&s.road, *p) > 7.0 && value(&s.river, *p) > 4.0 && value(&s.paved, *p) < 0.1 && value(&s.wall, *p) > 8.0 && value(&s.height, *p) > 1.5 && s.slope(*p) < 0.45
                    && self.near_sites.within(*p, *p).into_iter().map(|i| &self.network.sites[i as usize]).all(|t| t.at.distance(*p) > t.radius as f64)
            }));
        }
        for (k, more) in (0..=twice).flat_map(|m| (0..many * many).map(move |k| (k, m == 1))) {
            let (x, z) = (k % many, k / many);
            let mut rng = Rng::new(self.seed ^ if more { 304 } else { 301 }, (c.0 * many + x) as i64, (c.1 * many + z) as i64);
            let at = corner + (DVec2::new(x as f64, z as f64) + DVec2::new(rng.range(0.1, 0.9) as f64, rng.range(0.1, 0.9) as f64)) * TREE as f64;
            let square = corner + DVec2::new(x as f64, z as f64) * TREE as f64;
            let old = if more { None } else { large.iter().find(|p| ((**p - square) / TREE as f64).floor() == DVec2::ZERO) };
            let at = old.copied().unwrap_or(at);
            if more && value(&s.forest, at) < 0.3 {
                continue;
            }
            let woods = value(&s.woods, at);
            // Old trees in the parks of towns.
            let park = self.parks.iter().any(|q| (at - q.0).abs().cmplt(q.1).all());
            // Single trees in the open, and rows of them where fields meet.
            let hedge = value(&s.hedge, at);
            let alone = if value(&s.wall, at) < 5.0 || value(&s.paved, at) > 0.3 || value(&s.road, at) < 2.5 || value(&s.river, at) < 1.5 || value(&s.height, at) < 0.8 { 0.0 } else if hedge.abs() < 2.0 && value(&s.crop, at) > 0.0 { 0.32 } else if hedge > 0.0 { 0.0 } else {
                // Groves in the meadows, and company for rivers.
                0.04 + smoothstep(0.3, 0.75, noise(self.seed ^ 303, at.x / 70.0, at.y / 70.0)) * 0.4 + if value(&s.river, at) < 12.0 { 0.3 } else { 0.0 }
            } + if park && value(&s.road, at) > 4.0 { 0.45 } else { 0.0 };
            if rng.f() > (woods * 0.92).max(alone) && old.is_none() {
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
            if !more && rng.f() > (TREE as f32 / r.trees[kind].apart).powi(2) && old.is_none() || self.near_houses.at(at).iter().any(|h| self.houses[*h as usize].distance(at) < 2.5) || built.is_near(at, 2.5) {
                continue;
            }
            // Few trees around a pond, or nobody would see it.
            if built.is_bank(at, 10.0) && rng.f() > 0.13 {
                continue;
            }
            let id = (more as i64) << 28 | (c.0 as i64 + 512) << 18 | (c.1 as i64 + 512) << 8 | k as i64;
            out.push(TreeAt { id, kind, at, y: value(&s.height, at), turn: rng.range(0.0, 360.0), size: if old.is_some() { 1.4 } else { rng.range(0.75, 1.25) * lerp(0.7, 1.0, woods.max(0.4)) } });
        }
        out
    }

    /// Rows of letters for a map, `n` x `n` cells of `step` metres. What is narrow is never lost between cells.
    pub fn sketch(&self, at: DVec2, step: f64, n: usize) -> Vec<String> {
        let s = self.surface(at + step * 0.5, step, n, For::Sight);
        let half = step as f32 * 0.5;
        // Distances are only known up to FAR.
        let hit = |d: f32, most: f32| d < most.min(FAR);
        let mut drawn = vec![0u8; if step > 60.0 { n * n } else { 0 }];
        if step > 60.0 {
            // Points this far apart step over most of a road, so the lines are drawn themselves, the important ones last.
            let mut line = |points: &mut dyn Iterator<Item = DVec2>, c: u8| {
                let mut last: Option<DVec2> = None;
                for p in points {
                    let a = last.unwrap_or(p);
                    let parts = (a.distance(p) / step * 2.0).ceil().max(1.0) as usize;
                    for k in 0..=parts {
                        let q = (a.lerp(p, k as f64 / parts as f64) - at) / step;
                        if q.x >= 0.0 && q.y >= 0.0 && q.x < n as f64 && q.y < n as f64 {
                            drawn[q.y as usize * n + q.x as usize] = c;
                        }
                    }
                    last = Some(p);
                }
            };
            let rivers = |line: &mut dyn FnMut(&mut dyn Iterator<Item = DVec2>, u8), great: bool| {
                for w in self.relief.rivers.iter().filter(|w| (w.points[0].rush > 0.9) == great) {
                    line(&mut w.points.iter().map(|p| p.at), b'~');
                }
            };
            rivers(&mut line, false);
            line(&mut self.network.rails.iter().map(|p| p.at), b'#');
            for w in self.relief.lines.iter().filter(|w| w.kind == BarrierKind::Wall) {
                line(&mut (0..n).map(|x| at.x + (x as f64 + 0.5) * step).map(|x| DVec2::new(x, w.z(x))), b'|');
            }
            // Tracks would cover everything.
            for w in self.network.roads.iter().filter(|w| w.kind as u32 > 0) {
                line(&mut w.points.iter().map(|p| p.at), b'=');
            }
            // No bridge over these is left.
            rivers(&mut line, true);
        }
        let letter = |i: usize| match () {
            _ if drawn.get(i).is_some_and(|c| *c > 0) => drawn[i] as char,
            _ if hit(s.road[i], half - 1.0) => ['-', '=', '#'][s.road_kind[i].round().clamp(0.0, 2.0) as usize],
            _ if hit(s.wall[i], half * 1.1) => '|',
            _ if hit(s.river[i], half - 1.0) && self.relief.fords.iter().any(|f| f.distance(at + DVec2::new((i % n) as f64 + 0.5, (i / n) as f64 + 0.5) * step) < 12.0_f64.max(step * 0.7)) => ',',
            _ if s.height[i] < 0.0 || hit(s.river[i], half - 1.0) => '~',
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
    /// How deep in one of the great forests a place is, 0 to 1.
    pub fn forest(&self, p: DVec2) -> f32 {
        let edge = 1.0 + 0.55 * fbm(self.seed ^ 406, p.x, p.y, 1500.0, 4);
        self.network.forests.iter().map(|f| ((edge - f.at.distance(p) as f32 / f.radius) * 9.0).clamp(0.0, 1.0)).fold(0.0, f32::max)
    }
    /// How thick mines lie, 0 to 1. None on roads.
    pub fn mines(&self, p: DVec2) -> f32 {
        let l = &self.relief;
        let thick = l.lines.iter().filter(|w| w.kind == BarrierKind::Mines).map(|w| smoothstep(0.0, 25.0, (w.half - w.off(p).abs()) as f32)).fold(0.0, f32::max);
        if thick <= 0.0 || l.rivers_at(p).any(|(w, d, _)| d < w[0].half) {
            return 0.0;
        }
        let clear = |a: DVec2, b: DVec2, half: f64| to_line(p, a, b).0 as f64 > half;
        let roads = self.near_roads.at(p).iter().all(|i| { let (w, k) = self.road_pieces[*i as usize]; let w = &self.network.roads[w as usize]; clear(w.points[k as usize].at, w.points[k as usize + 1].at, w.kind.half() as f64 + 1.5) });
        let rails = self.near_rails.at(p).iter().all(|i| { let r = &self.network.rails; clear(r[*i as usize].at, r[*i as usize + 1].at, 4.0) });
        if roads && rails { thick } else { 0.0 }
    }
    /// What ends the land at a place, or "".
    pub fn edge(&self, p: DVec2) -> &'static str {
        let l = &self.relief;
        let beyond = |p: DVec2| (p.x.abs() > self.half() || p.y.abs() > self.half()) || [-1.0, 1.0].iter().any(|side| l.rim_x(*side, p.y).is_some_and(|x| (p.x - x) * side > 0.0));
        if l.rims.iter().enumerate().any(|(i, r)| !r.is_empty() && l.rivers_at(p).any(|(w, d, _)| w[0].rush > 0.9 && d < w[0].half && (w[0].at.x > 0.0) == (i == 1))) {
            "river"
        } else if beyond(p) {
            "beyond"
        } else if l.is_wall(p) {
            "wall"
        } else {
            ""
        }
    }
    pub fn band(&self, p: DVec2) -> &str {
        let m = mix(&self.recipe, self.seed, p);
        &self.recipe.bands[if m.2 < 0.5 { m.0 } else { m.1 }].name
    }
}

/// How far a road changes the ground beside it.
const REACH: f64 = 26.0;
/// Half the width of a path to a door.
const PATH: f32 = 0.65;

/// Half the grass between two fields. Wide enough that no square of the ground reaches into both.
const BALK: f32 = 1.75;

/// How much of a copse is here, from 0 to 1.
fn copse(seed: u64, c: &Copses, p: DVec2) -> f32 {
    let apart = c.apart as f64;
    let here = (p / apart).floor();
    // A ragged edge.
    let wobble = noise(seed ^ 421, p.x / 19.0, p.y / 19.0) * 5.0;
    let mut most: f32 = 0.0;
    for k in 0..9 {
        let (x, z) = (here.x as i64 + k % 3 - 1, here.y as i64 + k / 3 - 1);
        let mut rng = Rng::new(seed ^ 422, x, z);
        if rng.f() >= c.share {
            continue;
        }
        let middle = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.range(0.2, 0.8) as f64, rng.range(0.2, 0.8) as f64)) * apart;
        let belt = rng.f() < c.belts;
        let radius = rng.range(c.radius.0, c.radius.1);
        let (long, wide) = if belt { ((radius * 2.6).min(c.apart * 0.45), (radius * 0.35).max(5.0)) } else { (radius * rng.range(1.0, 1.6), radius * rng.range(0.7, 1.0)) };
        let (sin, cos) = libm::sincos(rng.range(0.0, std::f32::consts::PI) as f64);
        let q = DVec2::new(cos, sin).rotate(p - middle).as_vec2();
        let d = (Vec2::new(q.x / long, q.y / wide).length() - 1.0) * wide + wobble;
        most = most.max(smoothstep(3.0, -4.0, d));
    }
    most
}

/// The places of single old trees whose squares of the tree grid lie in the chunk at `corner`.
fn lone(seed: u64, c: &Copses, corner: DVec2) -> Vec<DVec2> {
    let apart = c.apart as f64 / 2.0;
    let (from, to) = ((corner / apart).floor(), ((corner + CHUNK as f64) / apart).floor());
    let mut out = vec![];
    for z in from.y as i64..=to.y as i64 {
        for x in from.x as i64..=to.x as i64 {
            let mut rng = Rng::new(seed ^ 423, x, z);
            let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.range(0.1, 0.9) as f64, rng.range(0.1, 0.9) as f64)) * apart;
            let q = at - corner;
            if rng.f() < c.lone && q.x >= 0.0 && q.y >= 0.0 && q.x < CHUNK as f64 && q.y < CHUNK as f64 {
                out.push(at);
            }
        }
    }
    out
}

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
