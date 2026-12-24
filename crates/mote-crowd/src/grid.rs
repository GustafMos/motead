//! The ground: one byte per square metre, stored in tiles so that a world can be loaded and
//! unloaded piece by piece. Where no tile is loaded, nobody can walk.

use mote_core::glam::{DVec2, Vec2};
use serde::{Deserialize, Serialize};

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
impl Cell {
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

#[derive(Default)]
pub struct Grid {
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
    /// that are one of the kinds in `of` before and after become what they are in `g`. A game may use such a kind for
    /// something of its own, where the land has another.
    pub fn swap(&mut self, at: (i32, i32), g: &Given, of: &[Kind]) {
        let Some(i) = self.table.get(at) else { return };
        let t = &mut self.tiles[i];
        let (kinds, heights) = (g.kinds.clone(), g.heights.clone());
        if t.given {
            t.kinds = kinds;
        } else {
            t.kinds.iter_mut().zip(kinds.iter()).filter(|(k, new)| of.contains(k) && of.contains(new)).for_each(|(k, new)| *k = *new);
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

    /// Height of the ground, as drawn by triangles that split each square from its -x -z corner.
    pub fn height(&self, p: DVec2) -> Option<f32> {
        let c = Cell::at(p);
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
            if stop(self.get(c)) {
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
