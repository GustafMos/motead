//! Mountains, hills, plains and the rivers between them, on a grid of 100 m.
//!
//! Land is pushed up and water cuts into it until both are in balance. So valleys join each other,
//! every river reaches the sea, and nothing has to be painted by hand.

use crate::bins::{to_line, Bins};
use crate::heights::HeightMap;
use crate::noise::{fbm, lerp, noise, smoothstep};
use crate::recipe::{Band, Recipe};
use mote_core::glam::DVec2;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

/// Metres between two points of the grid.
pub const CELL: f64 = 100.0;
const STEPS: usize = 24;
/// Metres beside a river that belong to its bank.
pub const BANK: f64 = 100.0;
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
    /// A height map and its values on the grid: what it has between them comes on top.
    fine: Option<(Arc<HeightMap>, Vec<f32>)>,
    /// Pieces of rivers by place, as (river, point).
    pieces: Vec<(u32, u32)>,
    near: Bins,
}

/// Two bands and how far a place has gone from the first to the second.
pub fn mix(r: &Recipe, seed: u64, p: DVec2) -> (usize, usize, f32) {
    let wander = fbm(seed ^ 11, p.x, p.y, 9000.0, 3) * 0.055;
    let v = (p.y / r.size as f64) as f32 + 0.5 + wander;
    let next = r.bands.iter().position(|b| b.at > v);
    match next {
        Some(0) => (0, 0, 0.0),
        None => (r.bands.len() - 1, r.bands.len() - 1, 0.0),
        Some(i) => (i - 1, i, smoothstep(r.bands[i - 1].at, r.bands[i].at, v)),
    }
}
pub fn blend(r: &Recipe, m: (usize, usize, f32), f: impl Fn(&Band) -> f32) -> f32 {
    lerp(f(&r.bands[m.0]), f(&r.bands[m.1]), m.2)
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
        let mut me = Relief { seed, n, half, height: vec![0.0; n * n], area: vec![1.0; n * n], water: vec![f32::NAN; n * n], rivers: vec![], fine: None, pieces: vec![], near: Bins::default() };
        // Rivers can only run where no band behind them is lower, so what stands higher than the
        // land before it becomes hills with gorges.
        let mut lowest = f32::MAX;
        let bed: Vec<f32> = r.bands.iter().map(|b| { lowest = lowest.min(b.height); lowest }).collect();
        let (mut floor, mut push) = (vec![0.0; n * n], vec![0.0; n * n]);
        for i in 0..n * n {
            let p = me.at(i);
            let m = mix(r, seed, p);
            let relief = blend(r, m, |b| b.relief) + (blend(r, m, |b| b.height) - lerp(bed[m.0], bed[m.1], m.2)).max(0.0);
            let shape = fbm(seed ^ 21, p.x, p.y, 3200.0, 4);
            floor[i] = lerp(bed[m.0], bed[m.1], m.2) + shape * if r.bands[m.1].height < 0.0 { blend(r, m, |b| b.relief) * 0.9 } else { relief * 0.06 };
            // Hard and soft rock.
            let hard = 1.0 + 0.55 * fbm(seed ^ 31, p.x, p.y, 2600.0, 3) + 0.25 * noise(seed ^ 41, p.x / 700.0, p.y / 700.0);
            push[i] = relief / 5.0 * hard.max(0.15);
        }
        let map = r.heights.as_ref().and_then(|h| h.map.clone());
        if let Some(m) = &map {
            floor = (0..n * n).map(|i| m.at(DVec2::new((i % n) as f64, (i / n) as f64) / (n - 1) as f64)).collect();
        }
        let sea: Vec<bool> = floor.iter().map(|h| *h < 0.0).collect();
        let any_sea = sea.iter().any(|s| *s);
        let outlet = |i: usize| if any_sea { sea[i] } else { i % n == 0 || i % n == n - 1 || i / n == 0 || i / n == n - 1 };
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
        me.fine = map.map(|m| (m, me.height.clone()));
        me.drain(&outlet, &mut down, &mut order);
        me.valleys(r, &outlet);
        me.trace(r, &outlet, &down, &order);
        for (i, r) in me.rivers.iter().enumerate() {
            for (k, w) in r.points.windows(2).enumerate() {
                me.near.add_line(w[0].at, w[1].at, w[0].half as f64 + BANK, me.pieces.len());
                me.pieces.push((i as u32, k as u32));
            }
        }
        me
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
            for i in (0..n * n).filter(|i| from[*i].0 < 1.6) {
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
            loop {
                let p = self.at(i);
                // Off the grid, so that it does not show.
                let off = DVec2::new(noise(self.seed ^ 61, p.x / 410.0, p.y / 410.0) as f64, noise(self.seed ^ 62, p.x / 410.0, p.y / 410.0) as f64) * 38.0;
                points.push(RiverPoint { at: p + off, level: level[i], half: (1.3 * self.area[i].sqrt()).clamp(2.0, 45.0) });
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
                points = soften(&points, |a, b, t| RiverPoint { at: a.at.lerp(b.at, t as f64), level: lerp(a.level, b.level, t), half: lerp(a.half, b.half, t) });
            }
            self.rivers.push(River { points });
        }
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
        match &self.fine {
            None => soft(&self.height),
            Some((map, coarse)) => soft(&self.height) + map.at((p + self.half) / (self.half * 2.0)) - soft(coarse),
        }
    }
    /// Rise over run of [`Relief::base`] at a point of the grid.
    pub fn slope(&self, i: usize) -> f32 {
        let h = |d| self.height[self.beside(i, d).unwrap_or(i)];
        let (x, z) = (h((1, 0)) - h((-1, 0)), h((0, 1)) - h((0, -1)));
        (x * x + z * z).sqrt() / (2.0 * CELL as f32)
    }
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
