//! Shared paths. A field holds the walking distance to one goal for every cell around it, so any
//! number of units can go there for the price of one search. It grows only as far as somebody
//! needs it.
//!
//! Fields are a cache without meaning of their own: what [`Fields::step`] answers depends only
//! on the ground, the goal and the cell, never on what was asked before. Snapshots leave them out.

use crate::grid::{cost, passes, Cell, Grid, Table, TILE};
use mote_core::glam::DVec2;
use std::collections::HashMap;

const FAR: u32 = u32::MAX;
const AREA: usize = (TILE * TILE) as usize;
/// More than the most expensive single step.
const RING: usize = 512;
/// Tiles that all fields together may hold, 4 KB each. Counting tiles and not fields lets hundreds of
/// units with goals of their own nearby keep their fields.
const KEEP: usize = 24_000;

const AROUND: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];

struct Field {
    way: u8,
    used: u64,
    table: Table,
    pages: Vec<Box<[u32; AREA]>>,
    /// Cells waiting to be settled, by distance modulo `RING`.
    ring: Vec<Vec<Cell>>,
    now: u32,
    waiting: usize,
}

impl Field {
    fn new(g: &Grid, goal: Cell, way: u8) -> Field {
        let mut f = Field { way, used: 0, table: Table::default(), pages: vec![], ring: vec![vec![]; RING], now: 0, waiting: 0 };
        if g.kinds(goal.tile()).is_some() {
            *f.cell(goal) = 0;
            f.ring[0].push(goal);
            f.waiting = 1;
        }
        f
    }
    fn get(&self, c: Cell) -> u32 {
        self.table.get(c.tile()).map_or(FAR, |p| self.pages[p][c.inside()])
    }
    fn cell(&mut self, c: Cell) -> &mut u32 {
        let p = self.table.get(c.tile()).unwrap_or_else(|| {
            self.pages.push(Box::new([FAR; AREA]));
            self.table.set(c.tile(), self.pages.len() - 1);
            self.pages.len() - 1
        });
        &mut self.pages[p][c.inside()]
    }

    /// Settle all cells up to the distance of `c`. Returns that distance.
    fn reach(&mut self, g: &Grid, c: Cell) -> u32 {
        loop {
            let d = self.get(c);
            // Everything nearer than `now` has its final distance.
            if d < self.now || self.waiting == 0 {
                return d;
            }
            let bucket = self.now as usize % RING;
            while let Some(at) = self.ring[bucket].pop() {
                self.waiting -= 1;
                if self.get(at) == self.now {
                    self.spread(g, at);
                }
            }
            self.now += 1;
        }
    }

    fn spread(&mut self, g: &Grid, at: Cell) {
        if let Some(n) = g.linked(at) {
            if let Some(c) = cost(g.get(n), self.way) {
                let d = self.now + c;
                let old = self.cell(n);
                if d < *old {
                    *old = d;
                    self.ring[d as usize % RING].push(n);
                    self.waiting += 1;
                }
            }
        }
        let i = at.inside();
        let (x, z) = (i as i32 % TILE, i as i32 / TILE);
        if x > 0 && z > 0 && x < TILE - 1 && z < TILE - 1 {
            // All neighbours lie in the same tile, which is most of the work.
            let (Some(kinds), Some(p)) = (g.kinds(at.tile()), self.table.get(at.tile())) else { return };
            let page = &mut self.pages[p];
            let mut open = [None; 8];
            for (k, (dx, dz)) in AROUND.iter().enumerate() {
                if k >= 4 && (open[k - 4].is_none_or(|c| c > 100) || open[(k - 3) % 4].is_none_or(|c| c > 100)) {
                    continue;
                }
                let n = (i as i32 + dx + dz * TILE) as usize;
                open[k] = cost(kinds[n], self.way);
                let Some(c) = open[k] else { continue };
                let d = self.now + if k < 4 { c } else { c * 14 / 10 };
                if d < page[n] {
                    page[n] = d;
                    self.ring[d as usize % RING].push(Cell::new(at.x + dx, at.z + dz));
                    self.waiting += 1;
                }
            }
            return;
        }
        let mut open = [None; 8];
        for (i, (x, z)) in AROUND.iter().enumerate() {
            let n = Cell::new(at.x + x, at.z + z);
            // No cutting of corners.
            if i >= 4 && (open[i - 4].is_none_or(|c| c > 100) || open[(i - 3) % 4].is_none_or(|c| c > 100)) {
                continue;
            }
            open[i] = cost(g.get(n), self.way);
            let Some(c) = open[i] else { continue };
            let d = self.now + if i < 4 { c } else { c * 14 / 10 };
            let old = self.cell(n);
            if d < *old {
                *old = d;
                self.ring[d as usize % RING].push(n);
                self.waiting += 1;
            }
        }
    }
}

#[derive(Default)]
pub struct Fields {
    all: HashMap<(Cell, u8), Field>,
    version: u64,
    clock: u64,
}

impl Fields {
    /// Drop the fields that have come to one of these tiles or next to one. The others have settled
    /// nothing yet that the change could make nearer.
    fn forget(&mut self, tiles: &[Option<(i32, i32)>]) {
        let mut last = None;
        for t in tiles {
            if *t == last {
                continue;
            }
            last = *t;
            let Some((x, z)) = *t else { continue };
            self.all.retain(|_, f| !(-1..=1).any(|dz| (-1..=1).any(|dx| f.table.get((x + dx, z + dz)).is_some())));
        }
    }

    fn find(&mut self, g: &Grid, goal: Cell, way: u8) -> &mut Field {
        if self.version != g.version() {
            match g.changed_since(self.version) {
                Some(tiles) => self.forget(tiles),
                None => self.all.clear(),
            }
            self.version = g.version();
        }
        self.clock += 1;
        let (clock, key) = (self.clock, (goal, way));
        if !self.all.contains_key(&key) {
            if self.all.values().map(|f| f.pages.len() + 1).sum::<usize>() > KEEP {
                // Drop the older half at once, so this does not happen for every new goal.
                let mut used: Vec<u64> = self.all.values().map(|f| f.used).collect();
                used.sort_unstable();
                let middle = used[used.len() / 2];
                self.all.retain(|_, f| f.used > middle);
            }
        }
        let f = self.all.entry(key).or_insert_with(|| Field::new(g, goal, way));
        f.used = clock;
        f
    }

    /// Metres of walking to the goal on good ground, or `None` without a way.
    pub fn distance(&mut self, g: &Grid, from: Cell, goal: Cell, way: u8) -> Option<f32> {
        let d = self.find(g, goal, way).reach(g, from);
        (d != FAR).then_some(d as f32 / 10.0)
    }

    /// Point to walk to next on the way to the goal, a few cells ahead where the way is free.
    /// `None` when there is no way.
    pub fn step(&mut self, g: &Grid, from: DVec2, goal: Cell, way: u8, radius: f32) -> Option<DVec2> {
        let f = self.find(g, goal, way);
        let mut c = Cell::at(from);
        if f.reach(g, c) == FAR {
            // Pushed into a closed cell: leave through the nearest open one.
            c = g.open(c)?;
            if f.reach(g, c) == FAR {
                return None;
            }
        }
        let mut best = c.center();
        for ahead in 0..6 {
            let mut next = c;
            let mut d = f.get(c);
            for (i, (x, z)) in AROUND.iter().enumerate() {
                let n = Cell::new(c.x + x, c.z + z);
                let free = |x, z| passes(g.get(Cell::new(c.x + x, c.z + z)), way);
                let v = f.get(n);
                if v < d && (i < 4 || free(*x, 0) && free(0, *z)) {
                    (d, next) = (v, n);
                }
            }
            if let Some(n) = g.linked(c).filter(|n| f.get(*n) < d) {
                // On to another level: walk towards the spot beside this cell, where it begins.
                if ahead == 0 {
                    best = n.on_level(c.level()).center();
                }
                break;
            }
            if next == c {
                break;
            }
            c = next;
            if ahead > 0 && !g.clear(from, c.center(), radius, way) {
                break;
            }
            best = c.center();
        }
        Some(best)
    }
}
