//! What one side knows: cells it sees now, cells it has seen, and places it remembers without having seen them.

use crate::sight::see;
use crate::CELL;
use mote_core::glam::DVec2;
use mote_crowd::{Cell, Grid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Cells of a tile along one side.
pub const SIDE: i32 = 32;
type At = (i32, i32);

/// A whole number for each cell, in tiles that exist only where one is not 0.
#[derive(Clone)]
pub struct Sheet(HashMap<At, Box<[u8; (SIDE * SIDE) as usize]>>);
impl Default for Sheet {
    fn default() -> Self {
        Sheet(HashMap::new())
    }
}
impl Sheet {
    fn place((x, z): At) -> (At, usize) {
        ((x.div_euclid(SIDE), z.div_euclid(SIDE)), (x.rem_euclid(SIDE) + z.rem_euclid(SIDE) * SIDE) as usize)
    }
    pub fn get(&self, c: At) -> u8 {
        let (t, i) = Self::place(c);
        self.0.get(&t).map_or(0, |t| t[i])
    }
    pub fn raise(&mut self, c: At, to: u8) {
        if to > 0 {
            let (t, i) = Self::place(c);
            let v = &mut self.0.entry(t).or_insert_with(|| Box::new([0; (SIDE * SIDE) as usize]))[i];
            *v = to.max(*v);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Cells that were seen once: a bit for each two by two cells, so that a long walk stays small in a saved game.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Seen(BTreeMap<At, [u16; 16]>);
impl Seen {
    fn place((x, z): At) -> (At, usize, u16) {
        let (x, z) = (x.div_euclid(2), z.div_euclid(2));
        ((x.div_euclid(16), z.div_euclid(16)), z.rem_euclid(16) as usize, 1 << x.rem_euclid(16))
    }
    pub fn get(&self, c: At) -> bool {
        let (t, row, bit) = Self::place(c);
        self.0.get(&t).is_some_and(|t| t[row] & bit != 0)
    }
    pub fn set(&mut self, c: At) {
        let (t, row, bit) = Self::place(c);
        self.0.entry(t).or_default()[row] |= bit;
    }
    pub fn add(&mut self, o: &Seen) {
        for (t, rows) in &o.0 {
            let own = self.0.entry(*t).or_default();
            for (a, b) in own.iter_mut().zip(rows) {
                *a |= b;
            }
        }
    }
}

/// A box on the ground: middle and half of its size, in metres.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Body {
    pub at: [f64; 2],
    pub half: [f64; 2],
}
impl Body {
    /// Cells it touches.
    fn cells(&self) -> impl Iterator<Item = At> {
        let (lo, hi) = (|i: usize| ((self.at[i] - self.half[i] + 0.01) / CELL).floor() as i32, |i: usize| ((self.at[i] + self.half[i] - 0.01) / CELL).floor() as i32);
        let (x0, x1, z0, z1) = (lo(0), hi(0), lo(1), hi(1));
        (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| (x, z)))
    }
}
/// Things that are seen as a whole as soon as a part of them is.
#[derive(Clone, Default)]
pub struct Bodies {
    pub list: Vec<Body>,
    by_cell: HashMap<At, Vec<u32>>,
}
impl Bodies {
    pub fn new(list: Vec<Body>) -> Bodies {
        let mut by_cell: HashMap<At, Vec<u32>> = HashMap::new();
        for (i, b) in list.iter().enumerate() {
            b.cells().for_each(|c| by_cell.entry(c).or_default().push(i as u32));
        }
        Bodies { list, by_cell }
    }
}

/// Somebody who looks around. `far`: up to there they make out the land without seeing who is on it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Eye {
    pub at: Cell,
    pub radius: i32,
    pub far: i32,
}
pub(crate) struct View {
    eye: Eye,
    ground: u64,
    /// Cells with how well they are seen; 0 is only the land.
    cells: Vec<(At, u8)>,
}

/// A place that is remembered. Discs fade towards their edge.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    pub body: Body,
    pub round: bool,
    pub strength: f32,
}

#[derive(Default)]
pub struct Layer {
    pub seen: Seen,
    pub now: Sheet,
    pub memories: BTreeMap<String, Vec<Shape>>,
    pub remembered: Sheet,
    pub(crate) views: Vec<View>,
}

/// The last metres of what somebody sees fade.
const EDGE: f64 = 10.0;

impl Layer {
    /// Who looks around now. `spots` are places in sight for another reason, walls or not.
    pub fn look(&mut self, grid: &Grid, bodies: &Bodies, eyes: &[Eye], spots: &[(DVec2, f64)]) {
        let ground = grid.version();
        let mut old = std::mem::take(&mut self.views);
        for eye in eyes {
            if self.views.iter().any(|v| v.eye == *eye) {
                continue;
            }
            let near = |t: &Option<At>| t.is_none_or(|(x, z)| {
                let away = |tile: i32, at: i32| (tile * mote_crowd::TILE - at).max(at - (tile + 1) * mote_crowd::TILE).max(0);
                away(x, eye.at.x).max(away(z, eye.at.z)) <= eye.far.max(eye.radius)
            });
            let same = old.iter().position(|v| v.eye == *eye && (v.ground == ground || grid.changed_since(v.ground).is_some_and(|l| !l.iter().any(near))));
            let view = match same {
                Some(i) => View { ground, ..old.swap_remove(i) },
                None => View { eye: *eye, ground, cells: cells(grid, *eye) },
            };
            self.views.push(view);
        }
        self.now = Sheet::default();
        let mut whole = std::collections::BTreeMap::new();
        for (c, how) in self.views.iter().flat_map(|v| v.cells.iter().copied()) {
            self.now.raise(c, how);
            self.seen.set(c);
            for b in bodies.by_cell.get(&c).into_iter().flatten() {
                let most = whole.entry(*b).or_insert(0);
                *most = how.max(*most);
            }
        }
        for (b, how) in whole {
            for c in bodies.list[b as usize].cells() {
                self.now.raise(c, how);
                self.seen.set(c);
            }
        }
        for (at, radius) in spots {
            for (c, how) in disc(*at, *radius, 2.0) {
                self.now.raise(c, how);
                self.seen.set(c);
            }
        }
    }
    /// A place that they know as if they had been there.
    pub fn mark(&mut self, at: DVec2, radius: f64) {
        disc(at, radius, 1.0).for_each(|(c, _)| self.seen.set(c));
    }
    pub fn recall(&mut self) {
        self.remembered = Sheet::default();
        for s in self.memories.values().flatten() {
            let most = (s.strength.clamp(0.0, 1.0) * 255.0) as u8;
            if s.round {
                let r = s.body.half[0];
                disc(s.body.at.into(), r, r * 0.6).for_each(|(c, how)| self.remembered.raise(c, (how as f32 * s.strength.clamp(0.0, 1.0)) as u8));
            } else {
                s.body.cells().for_each(|c| self.remembered.raise(c, most));
            }
        }
    }
}

/// How well something `d` metres away is seen by who sees `radius` metres.
fn fading(d: f64, radius: f64, edge: f64) -> u8 {
    (((radius - d) / edge).clamp(0.0, 1.0) * 255.0) as u8
}
fn middle(c: At) -> DVec2 {
    DVec2::new((c.0 as f64 + 0.5) * CELL, (c.1 as f64 + 0.5) * CELL)
}
fn disc(at: DVec2, radius: f64, edge: f64) -> impl Iterator<Item = (At, u8)> {
    let (lo, hi) = (((at - radius) / CELL).floor().as_ivec2(), ((at + radius) / CELL).floor().as_ivec2());
    (lo.y..=hi.y).flat_map(move |z| (lo.x..=hi.x).map(move |x| (x, z))).filter_map(move |c| {
        let how = fading(middle(c).distance(at), radius, edge);
        (how > 0).then_some((c, how))
    })
}
fn cells(grid: &Grid, eye: Eye) -> Vec<(At, u8)> {
    let mut found: HashMap<At, u8> = HashMap::new();
    let two = CELL as i32;
    see(grid, eye.at, eye.radius.max(eye.far), |c| {
        let (x, z) = ((c.x - eye.at.x) as f64, (c.z - eye.at.z) as f64);
        let how = fading((x * x + z * z).sqrt(), eye.radius as f64, EDGE);
        let v = found.entry((c.x.div_euclid(two), c.z.div_euclid(two))).or_insert(0);
        *v = how.max(*v);
    });
    let mut cells: Vec<_> = found.into_iter().collect();
    cells.sort_unstable();
    cells
}
