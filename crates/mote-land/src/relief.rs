//! Mountains, hills, plains and the rivers between them, on a grid of 100 m.
//!
//! Land is pushed up and water cuts into it until both are in balance. So valleys join each other,
//! every river reaches the sea, and nothing has to be painted by hand.

use crate::bins::{to_line, Bins};
use crate::heights::HeightMap;
use crate::island::Isle;
use crate::noise::{fbm, lerp, noise, smoothstep};
use crate::recipe::{Band, BarrierKind, Edge, Recipe};
use mote_core::glam::DVec2;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

/// Metres between two points of the grid.
pub const CELL: f64 = 100.0;
const STEPS: usize = 24;
/// Metres beside a river that belong to its bank.
pub const BANK: f64 = 100.0;
/// Metres of the wall that can still be walked up.
const FOOT: f32 = 380.0;
/// Steepest slope that stands, rise over run.
const REPOSE: f32 = 0.85;

pub struct River {
    pub points: Vec<RiverPoint>,
}
#[derive(Clone, Copy, Debug)]
pub struct RiverPoint {
    pub at: DVec2,
    /// Height of the water.
    pub level: f32,
    /// Half of the width.
    pub half: f32,
    /// How fast it runs, 1 for what sweeps everybody away.
    pub rush: f32,
}

/// A wall or a minefield from one side of the land to the other.
pub struct Line {
    pub kind: BarrierKind,
    seed: u64,
    middle: f64,
    sway: f64,
    /// Half of its width.
    pub half: f64,
}
impl Line {
    /// Where it runs.
    pub fn z(&self, x: f64) -> f64 {
        self.middle + (fbm(self.seed, x, 0.5, 9000.0, 3) as f64) * self.sway + noise(self.seed ^ 1, x / 640.0, 0.5) as f64 * 70.0
    }
    /// Metres from it, positive on the +z side.
    pub fn off(&self, p: DVec2) -> f64 {
        let (z, next) = (self.z(p.x), self.z(p.x + 2.0));
        let steep = (next - z) / 2.0;
        (p.y - z) / (1.0 + steep * steep).sqrt()
    }
}

pub struct Relief {
    pub seed: u64,
    /// Points along each side.
    pub n: usize,
    pub half: f64,
    pub height: Vec<f32>,
    /// Square kilometres that drain through each point.
    pub area: Vec<f32>,
    /// Water of the river at a point, or NaN.
    pub water: Vec<f32>,
    pub rivers: Vec<River>,
    /// Where the land ends for everybody, by point: 0 inside, 1 the river, 2 beyond. Empty without an edge.
    pub border: Vec<u8>,
    /// The rivers at the -x and +x sides, from their springs to the sea.
    pub rims: Vec<Vec<RiverPoint>>,
    edge: Option<Edge>,
    /// Walls and minefields.
    pub lines: Vec<Line>,
    /// On which side of each line a point lies, as bits; the highest bit is set in a minefield.
    pub sides: Vec<u8>,
    /// Points from which one can walk to most others. Empty without an edge.
    main: Vec<bool>,
    /// Shallow places in rivers.
    pub fords: Vec<DVec2>,
    /// A height map and its values on the grid: what it has between them comes on top.
    fine: Option<(Arc<HeightMap>, Vec<f32>)>,
    /// Islands from plans.
    pub isles: Vec<Isle>,
    /// Harbours of the mainland, set once the towns stand.
    pub havens: Vec<crate::havens::Haven>,
    /// Pieces of rivers by place, as (river, point).
    pieces: Vec<(u32, u32)>,
    near: Bins,
}

/// Two bands and how far a place has gone from the first to the second.
pub fn mix(r: &Recipe, seed: u64, p: DVec2) -> (usize, usize, f32) {
    let wander = fbm(seed ^ 11, p.x, p.y, 9000.0, 3) * r.wander;
    let v = (p.y / r.size as f64) as f32 + 0.5 + wander;
    let bands = r.mainland();
    if let Some(k) = r.islands.iter().position(|i| i.has(p)) {
        return (bands.len() + k, bands.len() + k, 0.0);
    }
    at_share(r, v)
}
fn at_share(r: &Recipe, v: f32) -> (usize, usize, f32) {
    let bands = r.mainland();
    match bands.iter().position(|b| b.at > v) {
        Some(0) => (0, 0, 0.0),
        None => (bands.len() - 1, bands.len() - 1, 0.0),
        Some(i) => (i - 1, i, smoothstep(r.bands[i - 1].at, r.bands[i].at, v)),
    }
}
pub fn blend(r: &Recipe, m: (usize, usize, f32), f: impl Fn(&Band) -> f32) -> f32 {
    lerp(f(&r.bands[m.0]), f(&r.bands[m.1]), m.2)
}

/// Where the sea is before anything has cut into the land.
pub struct Sea<'a> {
    r: &'a Recipe,
    seed: u64,
    bed: Vec<f32>,
}
impl<'a> Sea<'a> {
    pub fn new(r: &'a Recipe, seed: u64) -> Sea<'a> {
        // Rivers can only run where no band behind them is lower, so what stands higher than the
        // land before it becomes hills with gorges.
        let mut lowest = f32::MAX;
        Sea { r, seed, bed: r.bands.iter().map(|b| { lowest = lowest.min(b.height); lowest }).collect() }
    }
    /// Height of the lowest ground, with the bands there and how far hills rise above it.
    fn floor(&self, p: DVec2, m: (usize, usize, f32)) -> (f32, f32) {
        let r = self.r;
        let relief = blend(r, m, |b| b.relief) + (blend(r, m, |b| b.height) - lerp(self.bed[m.0], self.bed[m.1], m.2)).max(0.0);
        let shape = fbm(self.seed ^ 21, p.x, p.y, 3200.0, 4);
        (lerp(self.bed[m.0], self.bed[m.1], m.2) + shape * if r.bands[m.1].height < 0.0 { blend(r, m, |b| b.relief) * 0.9 } else { relief * 0.06 }, relief)
    }
    pub fn is_at(&self, p: DVec2) -> bool {
        let wander = fbm(self.seed ^ 11, p.x, p.y, 9000.0, 3) * self.r.wander;
        self.floor(p, at_share(self.r, (p.y / self.r.size as f64) as f32 + 0.5 + wander)).0 < 0.0
    }
}

pub const AROUND: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];

/// For sorting heights in a heap.
#[derive(PartialEq, Clone, Copy)]
pub struct Low(pub f32);
impl Eq for Low {}
impl PartialOrd for Low {
    fn partial_cmp(&self, o: &Low) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Low {
    fn cmp(&self, o: &Low) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

impl Relief {
    pub fn new(r: &Recipe, seed: u64) -> Relief {
        let n = (r.size as f64 / CELL).round() as usize + 1;
        let half = (n - 1) as f64 * CELL / 2.0;
        let mut me = Relief { seed, n, half, height: vec![0.0; n * n], area: vec![1.0; n * n], water: vec![f32::NAN; n * n], rivers: vec![], border: vec![], rims: vec![], edge: r.edge.clone(), lines: vec![], sides: vec![], main: vec![], fords: vec![], fine: None, isles: vec![], havens: vec![], pieces: vec![], near: Bins::default() };
        me.isles = r.islands.iter().filter(|i| i.laid.is_some()).enumerate().map(|(k, i)| Isle::new(i, r.mainland().len() + k)).collect();
        let from = Sea::new(r, seed);
        let bed = &from.bed;
        let (mut floor, mut push) = (vec![0.0; n * n], vec![0.0; n * n]);
        for i in 0..n * n {
            let p = me.at(i);
            let m = mix(r, seed, p);
            let (low, relief) = from.floor(p, m);
            floor[i] = low;
            // Open water, until the island is laid into it.
            for s in me.isles.iter().map(|s| s.share(p)).filter(|s| *s > 0.0) {
                floor[i] = lerp(floor[i].min(-1.0), -28.0, s);
            }
            // Hard and soft rock.
            let hard = 1.0 + 0.55 * fbm(seed ^ 31, p.x, p.y, 2600.0, 3) + 0.25 * noise(seed ^ 41, p.x / 700.0, p.y / 700.0);
            push[i] = relief / 5.0 * hard.max(0.15);
        }
        let map = r.heights.as_ref().and_then(|h| h.map.clone());
        if let Some(m) = &map {
            floor = (0..n * n).map(|i| m.at(DVec2::new((i % n) as f64, (i / n) as f64) / (n - 1) as f64)).collect();
        }
        let sea: Vec<bool> = floor.iter().map(|h| *h < 0.0).collect();
        me.rim(r, bed, &mut floor);
        let any_sea = sea.iter().any(|s| *s) || !me.rims.is_empty();
        let rim: Vec<bool> = me.border.iter().map(|b| *b == 1).collect();
        let outlet = |i: usize| if any_sea { sea[i] || !rim.is_empty() && rim[i] } else { i % n == 0 || i % n == n - 1 || i / n == 0 || i / n == n - 1 };
        let mut rise: Vec<f32> = (0..n * n).map(|i| if map.is_some() || outlet(i) { 0.0 } else { let p = me.at(i); push[i] * (1.0 + noise(seed ^ 51, p.x / 340.0, p.y / 340.0)) }).collect();
        let mut down = vec![u32::MAX; n * n];
        let mut order = Vec::with_capacity(n * n);
        for _ in 0..if map.is_some() { 0 } else { STEPS } {
            for i in 0..n * n {
                me.height[i] = floor[i] + rise[i];
            }
            me.drain(&outlet, &mut down, &mut order);
            for &i in &order {
                let (i, d) = (i as usize, down[i as usize]);
                if d == u32::MAX {
                    continue;
                }
                let d = d as usize;
                let far = if i % n != d % n && i / n != d / n { std::f32::consts::SQRT_2 } else { 1.0 } * CELL as f32;
                // Slopes above the first brook are even.
                let f = me.area[i].max(0.16).sqrt() / (far / 1000.0);
                rise[i] = (rise[i] + push[i] + f * rise[d]) / (1.0 + f);
                // Not steeper than stone can stand, and always a little downhill.
                let below = floor[d] + rise[d];
                rise[i] = (floor[i] + rise[i]).clamp(below + 0.02, below + REPOSE * far) - floor[i];
            }
        }
        for i in 0..n * n {
            me.height[i] = floor[i] + rise[i];
        }
        // Soil creeps: edges get round.
        for _ in 0..if map.is_some() { 0 } else { 2 } {
            let old = me.height.clone();
            for i in 0..n * n {
                if !outlet(i) {
                    let around: f32 = AROUND[..4].iter().map(|d| old[me.beside(i, *d).unwrap_or(i)]).sum();
                    me.height[i] = lerp(old[i], around / 4.0, 0.3);
                }
            }
        }
        for i in 0..n * n {
            me.height[i] += me.rise_of_wall(me.at(i)) * if outlet(i) { 0.0 } else { 1.0 };
        }
        me.fine = map.map(|m| (m, me.height.clone()));
        me.drain(&outlet, &mut down, &mut order);
        me.valleys(r, &outlet);
        me.trace(r, &outlet, &down, &order);
        for i in 0..if me.isles.is_empty() { 0 } else { n * n } {
            let p = me.at(i);
            if let Some((isle, s)) = me.isles.iter().map(|s| (s, s.share(p))).find(|s| s.1 > 0.0) {
                me.height[i] = lerp(me.height[i], isle.height(p), s);
            }
        }
        me.lines = r.barriers.iter().enumerate().map(|(k, b)| {
            let at = |n: &str| r.bands.iter().find(|b| b.name == n).map_or(0.0, |b| b.at) as f64;
            Line { kind: b.kind, seed: seed ^ (0x790 + k as u64 * 16), middle: ((at(&b.between.0) + at(&b.between.1)) / 2.0 - 0.5) * r.size as f64, sway: r.wander as f64 * 0.5 * r.size as f64, half: b.width as f64 / 2.0 }
        }).collect();
        if !me.lines.is_empty() {
            me.sides = (0..n * n).map(|i| {
                me.lines.iter().take(7).enumerate().map(|(k, w)| {
                    let off = w.off(me.at(i));
                    ((off > 0.0) as u8) << k | if w.kind == BarrierKind::Mines && off.abs() < w.half + 40.0 { 128 } else { 0 }
                }).fold(0, |a, b| a | b)
            }).collect();
        }
        if r.edge.is_some() {
            me.connect_land();
        }
        for (i, r) in me.rivers.iter().enumerate() {
            for (k, w) in r.points.windows(2).enumerate() {
                me.near.add_line(w[0].at, w[1].at, w[0].half as f64 + BANK, me.pieces.len());
                me.pieces.push((i as u32, k as u32));
            }
        }
        me
    }

    /// Lay the rivers at the sides, which take in everything that runs towards them.
    fn rim(&mut self, r: &Recipe, bed: &[f32], floor: &mut [f32]) {
        let Some(e) = &r.edge else { return };
        let n = self.n;
        self.border = vec![0; n * n];
        for side in [-1.0, 1.0] {
            let (mut points, mut level) = (vec![], f32::MAX);
            for j in 0..n {
                let z = j as f64 * CELL - self.half;
                let x = self.rim_x(side, z).expect("has an edge");
                // As low as the lowest ground that could lie beside it here.
                let v = (z / r.size as f64) as f32 + 0.5 + r.wander * 1.1;
                let k = r.bands.iter().position(|b| b.at > v).unwrap_or(r.bands.len() - 1);
                let a = k.saturating_sub(1);
                let h = if k == a { bed[k] } else { lerp(bed[a], bed[k], smoothstep(r.bands[a].at, r.bands[k].at, v)) };
                level = level.min(h - 1.0).max(0.8);
                let runs = z >= self.wall_z(x).unwrap_or(f64::MIN) - CELL * 2.0;
                let mid = self.index(DVec2::new(x, z));
                let sea = level <= 0.8 && floor[mid] < -0.5;
                for i in j * n..(j + 1) * n {
                    let past = (self.at(i).x - x) * side;
                    if past.abs() < CELL * 0.95 && runs && !sea {
                        self.border[i] = 1;
                        floor[i] = level;
                    } else if past > 0.0 {
                        self.border[i] = 2;
                    }
                }
                if runs && points.last().is_none_or(|p: &RiverPoint| p.level > 0.02 || !sea) {
                    // Young and narrow where it comes out of the rock.
                    let half = e.river_half * lerp(0.6, 1.0, (points.len() as f32 / 60.0).min(1.0));
                    points.push(RiverPoint { at: DVec2::new(x, z), level: if sea { 0.02 } else { (level - 0.8).max(0.02) }, half, rush: 1.0 });
                    if sea {
                        // Nothing to the sides of its mouth but water.
                        level = 0.8;
                    }
                }
            }
            let end = points.iter().position(|p| p.level <= 0.02 && floor[self.index(p.at)] < -0.5).map_or(points.len(), |i| i + 1);
            points.truncate(end);
            for _ in 0..2 {
                points = soften(&points, between);
            }
            self.rims.push(points);
        }
    }
    /// Find the largest piece of land, in contrast to islands.
    fn connect_land(&mut self) {
        let n = self.n;
        let mut of = vec![0u32; n * n];
        let mut largest = (0, 0);
        for i in 0..n * n {
            if of[i] != 0 || self.height[i] <= 1.0 || self.border_at(i) != 0 {
                continue;
            }
            let (id, mut open, mut count) = (i as u32 + 1, vec![i], 0);
            of[i] = id;
            while let Some(k) = open.pop() {
                count += 1;
                for d in &AROUND[..4] {
                    if let Some(o) = self.beside(k, *d).filter(|o| of[*o] == 0 && self.height[*o] > 1.0 && self.border_at(*o) == 0) {
                        of[o] = id;
                        open.push(o);
                    }
                }
            }
            largest = largest.max((count, id));
        }
        self.main = of.iter().map(|k| *k == largest.1).collect();
    }
    /// Lines between two points of the grid, as bits.
    pub fn between(&self, a: usize, b: usize) -> u8 {
        if self.sides.is_empty() { 0 } else { (self.sides[a] ^ self.sides[b]) & 127 }
    }
    pub fn mined(&self, i: usize) -> bool {
        !self.sides.is_empty() && self.sides[i] & 128 != 0
    }
    /// Not on an island.
    pub fn is_main(&self, i: usize) -> bool {
        self.main.is_empty() || self.main[i]
    }

    /// Middle of the river at the -x (-1) or +x side (1).
    pub fn rim_x(&self, side: f64, z: f64) -> Option<f64> {
        let e = self.edge.as_ref()?;
        let bend = |s: u64, far: f64| noise(self.seed ^ s ^ (side > 0.0) as u64, z / far, 0.5) as f64;
        Some(side * (self.half - e.inset as f64) + (bend(0x710, 2700.0) * 0.36 + bend(0x720, 900.0) * 0.12) * e.inset as f64)
    }
    /// Where the wall begins. It lies at smaller z.
    pub fn wall_z(&self, x: f64) -> Option<f64> {
        let e = self.edge.as_ref().filter(|e| e.wall > 0.0)?;
        let bend = |s: u64, far: f64| noise(self.seed ^ s, x / far, 0.5) as f64;
        Some(-self.half + e.inset as f64 * 1.5 + (bend(0x730, 3100.0) * 0.3 + bend(0x740, 800.0) * 0.12) * e.inset as f64)
    }
    fn rise_of_wall(&self, p: DVec2) -> f32 {
        let (Some(z), Some(e)) = (self.wall_z(p.x), &self.edge) else { return 0.0 };
        let deep = (z - p.y) as f32;
        if deep <= 0.0 {
            return 0.0;
        }
        // First a slope that invites, then rock.
        let up = deep.min(FOOT) * 0.55 + (deep - FOOT).max(0.0) * 1.75;
        let crest = e.wall * (1.0 + 0.3 * fbm(self.seed ^ 0x750, p.x, p.y, 900.0, 3));
        if up < crest { up } else { crest + (up - crest) * 0.12 }
    }
    /// Too steep for everybody, except on a trail.
    pub fn is_wall(&self, p: DVec2) -> bool {
        self.wall_z(p.x).is_some_and(|z| z - p.y > FOOT as f64 + 60.0)
    }
    /// 0 inside, 1 the river at the side, 2 what nobody reaches.
    pub fn border_at(&self, i: usize) -> u8 {
        self.border.get(i).copied().unwrap_or(0)
    }

    /// Pieces of rivers near a point, with the distance from it and the place along the piece.
    pub fn rivers_at(&self, p: DVec2) -> impl Iterator<Item = (&[RiverPoint], f32, f32)> {
        self.near.at(p).iter().map(move |i| {
            let w = self.river(*i);
            let (d, t) = to_line(p, w[0].at, w[1].at);
            (w, d, t)
        })
    }
    pub fn rivers_within(&self, lo: DVec2, hi: DVec2) -> impl Iterator<Item = &[RiverPoint]> {
        self.near.within(lo, hi).into_iter().map(|i| self.river(i))
    }
    fn river(&self, piece: u32) -> &[RiverPoint] {
        let (r, k) = self.pieces[piece as usize];
        &self.rivers[r as usize].points[k as usize..k as usize + 2]
    }

    pub fn at(&self, i: usize) -> DVec2 {
        DVec2::new((i % self.n) as f64, (i / self.n) as f64) * CELL - self.half
    }
    /// The nearest point of the grid.
    pub fn index(&self, p: DVec2) -> usize {
        let q = ((p + self.half) / CELL).round().clamp(DVec2::ZERO, DVec2::splat((self.n - 1) as f64));
        q.x as usize + q.y as usize * self.n
    }
    pub fn beside(&self, i: usize, d: (i32, i32)) -> Option<usize> {
        let (x, z) = ((i % self.n) as i32 + d.0, (i / self.n) as i32 + d.1);
        (x >= 0 && z >= 0 && x < self.n as i32 && z < self.n as i32).then(|| x as usize + z as usize * self.n)
    }

    /// Which way water runs from every point, out of hollows too, and how much comes together.
    fn drain(&mut self, outlet: &impl Fn(usize) -> bool, down: &mut [u32], order: &mut Vec<u32>) {
        let n = self.n;
        let mut open = BinaryHeap::with_capacity(n * 8);
        let mut seen = vec![false; n * n];
        // Heights with every hollow filled up to where it runs over.
        let mut full = self.height.clone();
        for i in 0..n * n {
            down[i] = u32::MAX;
            if outlet(i) {
                seen[i] = true;
                if AROUND.iter().any(|d| self.beside(i, *d).is_some_and(|k| !outlet(k))) {
                    open.push(Reverse((Low(self.height[i]), i as u32)));
                }
            }
        }
        while let Some(Reverse((Low(h), i))) = open.pop() {
            for d in AROUND {
                let Some(k) = self.beside(i as usize, d) else { continue };
                if !seen[k] {
                    seen[k] = true;
                    down[k] = i;
                    full[k] = full[k].max(h);
                    open.push(Reverse((Low(full[k]), k as u32)));
                }
            }
        }
        // The steepest way, where there is one. Level water follows the flood, so no circles form.
        for i in 0..n * n {
            if down[i] == u32::MAX {
                continue;
            }
            let mut best = 0.0;
            for (k, d) in AROUND.iter().enumerate() {
                let Some(o) = self.beside(i, *d) else { continue };
                let s = (full[i] - full[o]) * if k < 4 { 1.0 } else { std::f32::consts::FRAC_1_SQRT_2 };
                if s > best {
                    best = s;
                    down[i] = o as u32;
                }
            }
        }
        // From the outlets upwards along the new ways.
        let mut count = vec![0u8; n * n];
        for d in down.iter().filter(|d| **d != u32::MAX) {
            count[*d as usize] += 1;
        }
        self.area.fill((CELL * CELL / 1e6) as f32);
        let mut ready: Vec<u32> = (0..(n * n) as u32).filter(|i| count[*i as usize] == 0).collect();
        order.clear();
        while let Some(i) = ready.pop() {
            order.push(i);
            let d = down[i as usize];
            if d != u32::MAX {
                self.area[d as usize] += self.area[i as usize];
                count[d as usize] -= 1;
                if count[d as usize] == 0 {
                    ready.push(d);
                }
            }
        }
        order.reverse();
    }

    /// Rivers have carried stones for long: the ground beside them is level.
    fn valleys(&mut self, r: &Recipe, outlet: &impl Fn(usize) -> bool) {
        let n = self.n;
        let mut from: Vec<(f32, f32, f32)> = vec![(f32::MAX, 0.0, 1.0); n * n];
        let mut open = BinaryHeap::new();
        for i in (0..n * n).filter(|i| self.border_at(*i) == 1) {
            from[i] = (0.0, self.height[i], 420.0);
            open.push(Reverse((Low(0.0), i as u32)));
        }
        for i in 0..n * n {
            if self.area[i] >= r.river_from * 0.5 && !outlet(i) {
                from[i] = (0.0, self.height[i], (75.0 * self.area[i].sqrt()).clamp(60.0, 900.0));
                open.push(Reverse((Low(0.0), i as u32)));
            }
        }
        while let Some(Reverse((Low(d), i))) = open.pop() {
            let i = i as usize;
            if d > from[i].0 {
                continue;
            }
            for (k, dir) in AROUND.iter().enumerate() {
                let Some(o) = self.beside(i, *dir) else { continue };
                // Measured in widths of the valley.
                let far = d + CELL as f32 * if k < 4 { 1.0 } else { std::f32::consts::SQRT_2 } / from[i].2;
                if far < 1.6 && far < from[o].0 && !outlet(o) {
                    from[o] = (far, from[i].1, from[i].2);
                    open.push(Reverse((Low(far), o as u32)));
                }
            }
        }
        for i in 0..n * n {
            let (d, h, _) = from[i];
            if d < 1.6 {
                self.height[i] = h + (self.height[i] - h) * lerp(0.1, 1.0, smoothstep(0.3, 1.6, d));
            }
        }
        for _ in 0..4 {
            let old = self.height.clone();
            for i in 0..n * n {
                if from[i].0 >= 1.6 || self.border_at(i) == 1 {
                    continue;
                }
                let around: f32 = AROUND.iter().map(|d| old[self.beside(i, *d).unwrap_or(i)]).sum();
                self.height[i] = lerp(old[i], around / 8.0, 0.6);
            }
        }
    }

    fn trace(&mut self, r: &Recipe, outlet: &impl Fn(usize) -> bool, down: &[u32], order: &[u32]) {
        let wet = |me: &Relief, i: usize| me.area[i] >= r.river_from && !outlet(i);
        // Water never rises on its way.
        let mut level: Vec<f32> = self.height.iter().map(|h| h - 0.8).collect();
        for i in order.iter().rev().map(|i| *i as usize) {
            if down[i] != u32::MAX {
                let d = down[i] as usize;
                level[d] = level[d].min(level[i] - 0.01);
            }
        }
        for l in &mut level {
            *l = l.max(0.02);
        }
        let mut fed = vec![false; self.n * self.n];
        for i in 0..self.n * self.n {
            if wet(self, i) && down[i] != u32::MAX {
                fed[down[i] as usize] = true;
            }
            if wet(self, i) {
                self.water[i] = level[i];
            }
        }
        let mut done = vec![false; self.n * self.n];
        // The longest first, so that small ones end in large ones.
        let mut heads: Vec<usize> = (0..self.n * self.n).filter(|i| wet(self, *i) && !fed[*i]).collect();
        let length = |mut i: usize| { let mut l = 0; while down[i] != u32::MAX && wet(self, i) { i = down[i] as usize; l += 1; } l };
        heads.sort_by_cached_key(|i| (Reverse(length(*i)), *i));
        for h in heads {
            let mut points = vec![];
            let mut i = h;
            let mut run = 0.0;
            loop {
                let p = self.at(i);
                // Off the grid, so that it does not show.
                let off = DVec2::new(noise(self.seed ^ 61, p.x / 410.0, p.y / 410.0) as f64, noise(self.seed ^ 62, p.x / 410.0, p.y / 410.0) as f64) * 38.0;
                let mut half = (1.3 * self.area[i].sqrt()).clamp(2.0, 45.0);
                if r.river_head > 0.0 {
                    if let Some(last) = points.last() {
                        run += (last as &RiverPoint).at.distance(p + off) as f32;
                    }
                    half = lerp(2.0, half, smoothstep(0.0, r.river_head, run));
                }
                points.push(RiverPoint { at: p + off, level: level[i], half, rush: 0.3 });
                if done[i] || down[i] == u32::MAX || outlet(i) {
                    break;
                }
                done[i] = true;
                i = down[i] as usize;
            }
            if points.len() < 2 {
                continue;
            }
            for _ in 0..2 {
                points = soften(&points, between);
            }
            self.rivers.push(River { points });
        }
        for i in (0..self.border.len()).filter(|i| self.border[*i] == 1) {
            self.water[i] = level[i];
        }
        self.rivers.extend(self.rims.iter().map(|p| River { points: p.clone() }));
    }

    /// Height without small bumps, rivers and roads.
    pub fn base(&self, p: DVec2) -> f32 {
        let q = ((p + self.half) / CELL).clamp(DVec2::ZERO, DVec2::splat((self.n - 1) as f64));
        let (x, z) = ((q.x as usize).min(self.n - 2), (q.y as usize).min(self.n - 2));
        let (u, v) = ((q.x - x as f64) as f32, (q.y - z as f64) as f32);
        let beside = |dx: usize, dz: usize| (x + dx).saturating_sub(1).min(self.n - 1) + (z + dz).saturating_sub(1).min(self.n - 1) * self.n;
        // A soft curve through neighbours that does not overshoot much (cubic B-spline mixed with Catmull-Rom).
        let w = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            let c = [(-t3 + 2.0 * t2 - t) / 2.0, (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0, (-3.0 * t3 + 4.0 * t2 + t) / 2.0, (t3 - t2) / 2.0];
            let b = [(1.0 - t).powi(3) / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0];
            std::array::from_fn::<f32, 4, _>(|i| lerp(c[i], b[i], 0.4))
        };
        let (wx, wz) = (w(u), w(v));
        let soft = |h: &[f32]| (0..4).map(|j| wz[j] * (0..4).map(|i| wx[i] * h[beside(i, j)]).sum::<f32>()).sum::<f32>();
        if let Some((isle, s)) = self.isle(p).map(|i| (i, i.share(p))) {
            let own = isle.height(p);
            return if s >= 1.0 { own } else { lerp(soft(&self.height), own, s) };
        }
        match &self.fine {
            None => soft(&self.height),
            Some((map, coarse)) => soft(&self.height) + map.at((p + self.half) / (self.half * 2.0)) - soft(coarse),
        }
    }
    /// All quays, moles and jetties, those of islands and those of harbours.
    pub fn masonry(&self) -> impl Iterator<Item = &crate::island::Masonry> {
        self.isles.iter().map(|i| &i.masonry).chain(self.havens.iter().map(|h| &h.masonry))
    }

    /// The island whose plan covers a place, water around it included.
    pub fn isle(&self, p: DVec2) -> Option<&Isle> {
        self.isles.iter().find(|i| i.touches(p, p))
    }
    /// Rise over run of [`Relief::base`] at a point of the grid.
    pub fn slope(&self, i: usize) -> f32 {
        let h = |d| self.height[self.beside(i, d).unwrap_or(i)];
        let (x, z) = (h((1, 0)) - h((-1, 0)), h((0, 1)) - h((0, -1)));
        (x * x + z * z).sqrt() / (2.0 * CELL as f32)
    }
}

fn between(a: RiverPoint, b: RiverPoint, t: f32) -> RiverPoint {
    RiverPoint { at: a.at.lerp(b.at, t as f64), level: lerp(a.level, b.level, t), half: lerp(a.half, b.half, t), rush: lerp(a.rush, b.rush, t) }
}

/// Cut the corners of a line once; its ends stay.
pub fn soften<T: Copy>(p: &[T], mix: impl Fn(T, T, f32) -> T) -> Vec<T> {
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        out.push(mix(w[0], w[1], 0.25));
        out.push(mix(w[0], w[1], 0.75));
    }
    out.push(p[p.len() - 1]);
    out
}
