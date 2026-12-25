//! The ground: one byte per square metre, stored in tiles so that a world can be loaded and
//! unloaded piece by piece. Where no tile is loaded, nobody can walk.

use mote_core::glam::{DVec2, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const TILE: i32 = 32;
const AREA: usize = (TILE * TILE) as usize;
/// Metres between two known heights, and how many of them a tile has along one side.
pub const STEP: i32 = 2;
pub const HEIGHTS: usize = (TILE / STEP + 1) as usize;

/// What a cell holds.
pub type Kind = u8;
pub const SOLID: Kind = b'#';
pub const WATER: Kind = b'~';
/// Can be broken; blocks sight.
pub const WALL: Kind = b'w';
/// Can be broken; can be seen over.
pub const FENCE: Kind = b'f';
/// Opens for some teams and is a wall for the others.
pub const GATE: Kind = b'g';
/// No tile is loaded here.
pub const VOID: Kind = 0;

pub fn walkable(k: Kind) -> bool {
    k.is_ascii_digit()
}
pub fn breakable(k: Kind) -> bool {
    k == WALL || k == FENCE || k == GATE
}
pub fn blocks_sight(k: Kind) -> bool {
    k == SOLID || k == WALL || k == GATE || k == VOID
}
/// How a unit deals with obstacles: a set of these bits.
pub mod way {
    pub const PLAIN: u8 = 0;
    /// Plans through walls, to break them.
    pub const BREAKS: u8 = 1;
    /// Gates open for it.
    pub const OPENS: u8 = 2;
}
/// Can be walked on by someone with these `way` bits, without breaking anything.
pub fn passes(k: Kind, way: u8) -> bool {
    walkable(k) || k == GATE && way & way::OPENS != 0
}
/// Steps cost this much more than on the best ground, in tenths. `None` cannot be entered.
pub fn cost(k: Kind, way: u8) -> Option<u32> {
    match k {
        GATE if way & way::OPENS != 0 => Some(12),
        b'0'..=b'9' => Some(10 + (k - b'0') as u32 * 4),
        // As long as a detour of about 25 m.
        WALL | FENCE | GATE if way & way::BREAKS != 0 => Some(250),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Cell {
    pub x: i32,
    pub z: i32,
}
/// Storeys of a house lie side by side in the grid, this many cells apart along x, so that paths, bodies and walls of one
/// know nothing of the others. Only [`Grid::link`] joins them. More than any world is wide.
const LIFT: i32 = 1 << 22;
/// The highest level: storeys and the flights of stairs between them.
pub const LEVELS: i32 = 40;

/// Which level a place of the grid is on. 0 is the ground.
pub fn level(p: DVec2) -> i32 {
    ((p.x + (LIFT / 2) as f64) / LIFT as f64).floor() as i32
}
/// The same spot on another level.
pub fn on_level(p: DVec2, to: i32) -> DVec2 {
    DVec2::new(p.x + (to - level(p)) as f64 * LIFT as f64, p.y)
}

impl Cell {
    pub fn level(self) -> i32 {
        (self.x + LIFT / 2).div_euclid(LIFT)
    }
    pub fn on_level(self, to: i32) -> Cell {
        Cell { x: self.x + (to - self.level()) * LIFT, z: self.z }
    }
    pub fn new(x: i32, z: i32) -> Cell {
        Cell { x, z }
    }
    pub fn at(p: DVec2) -> Cell {
        Cell { x: p.x.floor() as i32, z: p.y.floor() as i32 }
    }
    pub fn center(self) -> DVec2 {
        DVec2::new(self.x as f64 + 0.5, self.z as f64 + 0.5)
    }
    pub fn tile(self) -> (i32, i32) {
        (self.x.div_euclid(TILE), self.z.div_euclid(TILE))
    }
    pub fn inside(self) -> usize {
        (self.x.rem_euclid(TILE) + self.z.rem_euclid(TILE) * TILE) as usize
    }
}

/// Ground made by somebody who can make it again, such as `mote-land`.
#[derive(Clone)]
pub struct Given {
    pub kinds: Box<[Kind; AREA]>,
    /// Rows along +x, `STEP` metres apart, edges included.
    pub heights: Box<[f32; HEIGHTS * HEIGHTS]>,
}

struct Tile {
    at: (i32, i32),
    kinds: Box<[Kind; AREA]>,
    heights: Option<Box<[f32; HEIGHTS * HEIGHTS]>>,
    /// As it was given, so snapshots leave it out.
    given: bool,
    /// Kept between snapshots, because most tiles never change.
    packed: std::cell::RefCell<Option<Vec<u8>>>,
}

/// From tile position to a number. Costs the same however far apart the tiles are.
#[derive(Clone, Default)]
pub struct Table {
    keys: Vec<(i32, i32)>,
    values: Vec<u32>,
    count: usize,
}
const NONE: u32 = u32::MAX;
impl Table {
    fn home(&self, t: (i32, i32)) -> usize {
        // Neighbours along x get neighbouring places.
        ((t.0 as u32).wrapping_add((t.1 as u32).wrapping_mul(0x9e37_79b1).rotate_left(13))) as usize & (self.keys.len() - 1)
    }
    pub fn get(&self, t: (i32, i32)) -> Option<usize> {
        if self.count == 0 {
            return None;
        }
        let mut i = self.home(t);
        loop {
            let v = self.values[i];
            if v == NONE {
                return None;
            }
            if self.keys[i] == t {
                return Some(v as usize);
            }
            i = (i + 1) & (self.keys.len() - 1);
        }
    }
    pub fn set(&mut self, t: (i32, i32), v: usize) {
        if (self.count + 1) * 2 > self.keys.len() {
            let size = (self.keys.len() * 2).max(16);
            let old = std::mem::replace(self, Table { keys: vec![(0, 0); size], values: vec![NONE; size], count: 0 });
            for (k, v) in old.keys.into_iter().zip(old.values).filter(|(_, v)| *v != NONE) {
                self.set(k, v as usize);
            }
        }
        let mut i = self.home(t);
        while self.values[i] != NONE && self.keys[i] != t {
            i = (i + 1) & (self.keys.len() - 1);
        }
        self.count += (self.values[i] == NONE) as usize;
        (self.keys[i], self.values[i]) = (t, v as u32);
    }
    fn build(tiles: &[Tile]) -> Table {
        let mut t = Table::default();
        for (i, tile) in tiles.iter().enumerate() {
            t.set(tile.at, i);
        }
        t
    }
}

/// What the floor of a cell above the ground is like.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Floor {
    /// Height of the ground that the house stands on.
    pub base: f32,
    /// Metres above that in the middle of the cell.
    pub rise: f32,
    /// Metres it gains with each metre along x and z, on stairs.
    pub slope: Vec2,
}

#[derive(Default)]
pub struct Grid {
    /// Of cells above the ground, walls included.
    floors: BTreeMap<Cell, Floor>,
    /// From the last cell of a level to the first of another, which lies beside it. Both ways.
    links: BTreeMap<Cell, Cell>,
    /// Places given and returned count their height from the ground, see `crowd.set_flat`.
    pub flat: bool,
    tiles: Vec<Tile>,
    pub table: Table,
    /// Tiles where something changed, so that paths there are looked for again. `None` stands for all.
    log: Vec<Option<(i32, i32)>>,
    /// How many entries of the log were thrown away.
    forgotten: u64,
}

impl Grid {
    pub fn get(&self, c: Cell) -> Kind {
        self.table.get(c.tile()).map_or(VOID, |t| self.tiles[t].kinds[c.inside()])
    }
    pub fn kinds(&self, tile: (i32, i32)) -> Option<&[Kind; AREA]> {
        self.table.get(tile).map(|t| &*self.tiles[t].kinds)
    }
    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// Counts changes.
    pub fn version(&self) -> u64 {
        self.forgotten + self.log.len() as u64
    }
    /// Tiles changed since a version, or `None` when that is too long ago or everything changed.
    pub fn changed_since(&self, version: u64) -> Option<&[Option<(i32, i32)>]> {
        let new = self.log.get(usize::try_from(version.checked_sub(self.forgotten)?).ok()?..)?;
        (!new.contains(&None)).then_some(new)
    }
    fn note(&mut self, t: Option<(i32, i32)>) {
        if self.log.len() >= 4096 {
            self.forgotten += self.log.len() as u64;
            self.log.clear();
        }
        self.log.push(t);
    }

    pub fn set(&mut self, c: Cell, k: Kind) {
        if self.get(c) == k {
            return;
        }
        let i = match self.table.get(c.tile()) {
            Some(i) => i,
            None => self.add(Tile { at: c.tile(), kinds: Box::new([VOID; AREA]), heights: None, given: false, packed: Default::default() }),
        };
        self.tiles[i].kinds[c.inside()] = k;
        self.tiles[i].given = false;
        *self.tiles[i].packed.borrow_mut() = None;
        self.note(Some(c.tile()));
        // A path that ended at stairs may go on now.
        let feet: Vec<_> = self.links.range(..).filter(|(_, b)| **b == c).map(|(a, _)| a.tile()).collect();
        feet.into_iter().for_each(|t| self.note(Some(t)));
    }
    fn add(&mut self, t: Tile) -> usize {
        self.table.set(t.at, self.tiles.len());
        self.tiles.push(t);
        self.tiles.len() - 1
    }

    /// Put a whole tile of ground that its maker can make again. Snapshots hold it only once a cell of
    /// it was changed with [`Grid::set`]; after loading one, give the others again. A tile that was
    /// changed keeps its cells and only takes the heights.
    pub fn give(&mut self, at: (i32, i32), g: Given) {
        match self.table.get(at) {
            Some(i) => self.tiles[i].heights = Some(g.heights),
            None => {
                self.add(Tile { at, kinds: g.kinds, heights: Some(g.heights), given: true, packed: Default::default() });
                self.note(Some(at));
            }
        }
    }
    /// New ground for a tile that is there, because water froze or thawed. Of a tile that the game has changed, only cells
    /// become what they are in `g` for which `turns` says so, from their kind now and there.
    pub fn swap(&mut self, at: (i32, i32), g: &Given, turns: impl Fn(Kind, Kind) -> bool) {
        let Some(i) = self.table.get(at) else { return };
        let t = &mut self.tiles[i];
        let (kinds, heights) = (g.kinds.clone(), g.heights.clone());
        if t.given {
            t.kinds = kinds;
        } else {
            t.kinds.iter_mut().zip(kinds.iter()).filter(|(k, new)| turns(**k, **new)).for_each(|(k, new)| *k = *new);
            t.packed.replace(None);
        }
        t.heights = Some(heights);
        self.note(Some(at));
    }
    /// A tile that was changed, packed for [`Grid::restore`]. `None` when it is as it was given.
    pub fn changes(&self, tile: (i32, i32)) -> Option<Vec<u8>> {
        let t = &self.tiles[self.table.get(tile)?];
        (!t.given).then(|| t.packed.borrow_mut().get_or_insert_with(|| pack(&t.kinds)).clone())
    }
    /// Put a tile back as it was changed earlier. Heights come with [`Grid::give`].
    pub fn restore(&mut self, at: (i32, i32), packed: Vec<u8>) {
        let (Some(kinds), false) = (unpack(&packed), self.has(at)) else { return };
        self.add(Tile { at, kinds, heights: None, given: false, packed: Some(packed).into() });
        self.note(Some(at));
    }
    pub fn has(&self, tile: (i32, i32)) -> bool {
        self.table.get(tile).is_some()
    }

    /// Forget all tiles that touch a rectangle of cells.
    pub fn unload(&mut self, from: Cell, to: Cell) {
        let (a, b) = (from.tile(), Cell::new(to.x - 1, to.z - 1).tile());
        let inside = |t: &Tile| t.at.0 >= a.0 && t.at.1 >= a.1 && t.at.0 <= b.0 && t.at.1 <= b.1;
        let gone: Vec<_> = self.tiles.iter().filter(|t| inside(t)).map(|t| t.at).collect();
        self.tiles.retain(|t| !inside(t));
        self.table = Table::build(&self.tiles);
        gone.into_iter().for_each(|t| self.note(Some(t)));
    }

    /// Put floor above the ground. Each cell belongs to one level.
    pub fn lay(&mut self, c: Cell, k: Kind, floor: Floor) {
        self.floors.insert(c, floor);
        self.set(c, k);
    }
    /// Let units step from a cell to one beside it on another level, and back.
    pub fn link(&mut self, a: Cell, b: Cell) {
        self.links.insert(a, b);
        self.links.insert(b, a);
        self.note(Some(a.tile()));
        self.note(Some(b.tile()));
    }
    /// Take away all that is above the ground there.
    pub fn clear_floors(&mut self, from: Cell, to: Cell) {
        let inside = |c: &Cell| {
            let g = c.on_level(0);
            g.x >= from.x && g.z >= from.z && g.x < to.x && g.z < to.z
        };
        let gone: Vec<Cell> = self.floors.keys().filter(|c| inside(c)).copied().collect();
        for c in &gone {
            self.floors.remove(c);
            self.set(*c, VOID);
        }
        let loose: Vec<Cell> = self.links.iter().filter(|(a, b)| inside(a) || inside(b)).map(|(a, _)| *a).collect();
        for c in &loose {
            self.links.remove(c);
            self.note(Some(c.tile()));
        }
        // Tiles in which nothing is left.
        let mut tiles: Vec<_> = gone.iter().map(|c| c.tile()).collect();
        tiles.sort_unstable();
        tiles.dedup();
        tiles.retain(|t| self.kinds(*t).is_some_and(|k| k.iter().all(|k| *k == VOID)));
        if !tiles.is_empty() {
            self.tiles.retain(|t| !tiles.contains(&t.at));
            self.table = Table::build(&self.tiles);
        }
    }
    pub fn has_floors(&self) -> bool {
        !self.floors.is_empty()
    }
    /// Where one comes to from this cell by stepping onto another level.
    pub fn linked(&self, c: Cell) -> Option<Cell> {
        if self.links.is_empty() { None } else { self.links.get(&c).copied() }
    }
    /// One can step from `c` to its neighbour `n` of the same level because there it goes on on another.
    pub fn leads(&self, c: Cell, n: Cell) -> bool {
        self.linked(c).is_some_and(|b| b.on_level(c.level()) == n)
    }
    /// Closed on this level, but one steps onto another one here from beside it.
    pub fn is_mouth(&self, n: Cell) -> bool {
        !self.links.is_empty() && [(1, 0), (0, 1), (-1, 0), (0, -1)].iter().any(|(x, z)| self.leads(Cell::new(n.x + x, n.z + z), n))
    }
    /// Metres above the ground that the house stands on; 0 on the ground itself.
    pub fn rise(&self, p: DVec2) -> f32 {
        if level(p) == 0 { 0.0 } else { self.floor(p).map_or(0.0, |(_, r)| r) }
    }
    /// Height of the ground there and how far the floor is above it.
    fn floor(&self, p: DVec2) -> Option<(f32, f32)> {
        let c = Cell::at(p);
        self.floors.get(&c).map(|f| (f.base, f.rise + f.slope.dot((p - c.center()).as_vec2())))
    }
    /// The place on the level that a height belongs to: that of the floor right below it. `above`: the height counts from the ground.
    pub fn place(&self, p: DVec2, height: f32, above: bool) -> DVec2 {
        if self.floors.is_empty() {
            return p;
        }
        for l in 1..=LEVELS {
            let q = on_level(p, l);
            if let Some((base, rise)) = self.floor(q) {
                let up = height - if above { rise } else { base + rise };
                if (-0.6..2.2).contains(&up) {
                    return q;
                }
            }
        }
        p
    }
    /// Nothing blocks the view from one place to another, whatever levels they are on. Where a house has no floor so high,
    /// the view goes over what is below: from an upper window into the street, or through the hole above the stairs.
    pub fn sight(&self, a: DVec2, b: DVec2) -> bool {
        let (la, lb) = (level(a), level(b));
        let top = la.max(lb);
        if top == 0 {
            return self.line(a, b, blocks_sight);
        }
        let covered = |p: DVec2, l: i32| (l + 1..=top).any(|l| self.get(Cell::at(p).on_level(l)) != VOID);
        if covered(a, la) || covered(b, lb) {
            return false;
        }
        self.cells(on_level(a, 0), on_level(b, 0), |c| {
            let k = (0..=top).rev().map(|l| self.get(c.on_level(l))).find(|k| *k != VOID).unwrap_or(VOID);
            blocks_sight(k)
        })
    }

    /// Height of the ground, as drawn by triangles that split each square from its -x -z corner, or of the floor of a storey.
    pub fn height(&self, p: DVec2) -> Option<f32> {
        let c = Cell::at(p);
        if c.level() != 0 {
            return self.floor(p).map(|(base, rise)| base + rise);
        }
        let h = self.tiles[self.table.get(c.tile())?].heights.as_ref()?;
        let q = Vec2::new((p.x - (c.tile().0 * TILE) as f64) as f32, (p.y - (c.tile().1 * TILE) as f64) as f32) / STEP as f32;
        let (x, z) = ((q.x as usize).min(HEIGHTS - 2), (q.y as usize).min(HEIGHTS - 2));
        let (u, v) = (q.x - x as f32, q.y - z as f32);
        let at = |x: usize, z: usize| h[x + z * HEIGHTS];
        let (a, d) = (at(x, z), at(x + 1, z + 1));
        Some(if u > v { let b = at(x + 1, z); a + (b - a) * u + (d - b) * v } else { let b = at(x, z + 1); a + (b - a) * v + (d - b) * u })
    }

    /// Nearest cell that can be walked on, within 24 m.
    pub fn open(&self, c: Cell) -> Option<Cell> {
        if walkable(self.get(c)) {
            return Some(c);
        }
        for r in 1..=24i32 {
            let mut best: Option<(i32, Cell)> = None;
            for z in -r..=r {
                for x in -r..=r {
                    if x.abs().max(z.abs()) != r {
                        continue;
                    }
                    let n = Cell::new(c.x + x, c.z + z);
                    let d = x * x + z * z;
                    if walkable(self.get(n)) && best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, n));
                    }
                }
            }
            if let Some((_, n)) = best {
                return Some(n);
            }
        }
        None
    }

    /// Follow a line cell by cell; true when `stop` never says so. The first cell is not asked.
    pub fn line(&self, a: DVec2, b: DVec2, mut stop: impl FnMut(Kind) -> bool) -> bool {
        self.cells(a, b, |c| stop(self.get(c)))
    }
    fn cells(&self, a: DVec2, b: DVec2, mut stop: impl FnMut(Cell) -> bool) -> bool {
        let (mut c, end) = (Cell::at(a), Cell::at(b));
        let d = b - a;
        let step = (if d.x > 0.0 { 1 } else { -1 }, if d.y > 0.0 { 1 } else { -1 });
        let inv = DVec2::new(if d.x != 0.0 { 1.0 / d.x.abs() } else { f64::INFINITY }, if d.y != 0.0 { 1.0 / d.y.abs() } else { f64::INFINITY });
        let edge = |p: f64, up: bool| if up { p.floor() + 1.0 - p } else { p - p.floor() };
        let mut t = DVec2::new(if d.x != 0.0 { edge(a.x, d.x > 0.0) * inv.x } else { f64::INFINITY }, if d.y != 0.0 { edge(a.y, d.y > 0.0) * inv.y } else { f64::INFINITY });
        let most = (end.x - c.x).abs() + (end.z - c.z).abs();
        for _ in 0..most {
            if t.x < t.y {
                c.x += step.0;
                t.x += inv.x;
            } else {
                c.z += step.1;
                t.y += inv.y;
            }
            if stop(c) {
                return false;
            }
        }
        true
    }

    /// A walker of some radius can go straight from `a` to `b`.
    pub fn clear(&self, a: DVec2, b: DVec2, radius: f32, way: u8) -> bool {
        let side = (b - a).normalize_or_zero().perp() * radius as f64;
        let closed = |k| !passes(k, way);
        self.line(a + side, b + side, closed) && self.line(a - side, b - side, closed)
    }

    pub fn save_floors(&self) -> (Vec<(Cell, Floor)>, Vec<(Cell, Cell)>, bool) {
        (self.floors.iter().map(|(c, f)| (*c, *f)).collect(), self.links.iter().map(|(a, b)| (*a, *b)).collect(), self.flat)
    }
    pub fn load_floors(&mut self, (floors, links, flat): (Vec<(Cell, Floor)>, Vec<(Cell, Cell)>, bool)) {
        (self.floors, self.links, self.flat) = (floors.into_iter().collect(), links.into_iter().collect(), flat);
        self.note(None);
    }
    pub fn save(&self) -> Vec<((i32, i32), Vec<u8>)> {
        let mut all: Vec<_> = self.tiles.iter().filter_map(|t| Some((t.at, self.changes(t.at)?))).collect();
        // The same ground gives the same bytes, however it came to be here.
        all.sort_unstable_by_key(|t| t.0);
        all
    }
    pub fn load(&mut self, data: Vec<((i32, i32), Vec<u8>)>) -> Option<()> {
        let mut tiles = Vec::with_capacity(data.len());
        for (at, packed) in data {
            tiles.push(Tile { at, kinds: unpack(&packed)?, heights: None, given: false, packed: Some(packed).into() });
        }
        self.tiles = tiles;
        self.table = Table::build(&self.tiles);
        self.note(None);
        Some(())
    }
}

/// Runs of equal cells as (length - 1, kind).
fn pack(k: &[Kind; AREA]) -> Vec<u8> {
    let mut out: Vec<u8> = vec![];
    for c in k {
        let n = out.len();
        if n >= 2 && out[n - 1] == *c && out[n - 2] < 255 {
            out[n - 2] += 1;
        } else {
            out.extend([0, *c]);
        }
    }
    out
}
fn unpack(b: &[u8]) -> Option<Box<[Kind; AREA]>> {
    let v: Vec<u8> = b.chunks_exact(2).flat_map(|r| std::iter::repeat_n(r[1], r[0] as usize + 1)).collect();
    v.into_boxed_slice().try_into().ok()
}
