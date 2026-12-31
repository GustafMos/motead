//! Meshes for the camera. The land is cut into squares that get larger with the distance, each with the
//! same number of points, so the horizon costs little more than the foreground. A few are made in each
//! picture; until one is ready, the coarser one that covers it stays.
//!
//! Vertices carry measures of the place, and the material's shader makes colors of them:
//!
//! | Part | `uv` | `color` | `custom.x` |
//! |---|---|---|---|
//! | ground | metres to the edge of the road, kind of road (0 track, 1 road, 2 rails) or below 0 wet; far away how much of the point is road and water | stony up to 0.5 and paved up to 1, woods, crop, edge of the field at 0.5 | metres between points |
//! | water | depth, metres from the bank or from what stands in the sea; for foam on it see `breakers`, `collars` | direction it runs along x and z, 0.5 for none; how fast; in the sea how freely waves come in | metres between points |
//! | houses | metres along and above the floor | color, kind of surface | |
//! | trees, with bushes | across and along the leaf or stem; for needles see `bough` | color, kind of surface | `custom.y`: metres up to which a fir has lost its branches; `custom.z`: how marked its place is |
//! | plants, rocks | see `plants.rs` | | `custom.y`: metres from which they are left out |

use crate::floor::young;
use crate::ground::{For, Land, Surface, TreeAt, CHUNK};
use crate::noise::{lerp, smoothstep, Rng};
use crate::old_town::{LineKind, TRACKS};
use crate::ways::{Ways, RISES};
use crate::plants::{bushes, plants, stones, turf};
use mote_core::draw::{Made, Placed};
use mote_core::glam::{DVec2, Vec2, Vec3, Vec4};
use mote_model::{Mesh, Vertex};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Squares along a side of a tile.
const CELLS: usize = 32;
/// Metres along the smallest and the largest tile.
const LEAF: i32 = 64;
/// Parts of a side of a square with a road in it.
const PARTS: usize = 4;
const ROOT: i32 = 65536;
/// Largest tile with single trees, with trees at all, and with houses.
const TREES_NEAR: i32 = 128;
const TREES: i32 = 512;
/// Metres from the camera, at detail 1, from which a single tree is only its picture on two cards.
const PICTURES: f32 = 170.0;
/// Metres from the camera up to which trees have their full shape at detail 1. Above that detail it is the smallest tile.
const FULL: f32 = 75.0;
/// Largest tile with cards of whole groves instead.
const GROVES: i32 = 4096;
const HOUSES: i32 = 2048;
/// Largest tile in which single houses can be left out.
const HIDING: i32 = 256;
/// Metres from the camera within which houses are drawn with the recipe's own meshes, at a node's detail of 1, and the
/// largest tile there. A slow computer sees them as far, in simpler shapes that the renderer picks.
const MODELS: f32 = 300.0;
const MODELED: i32 = 256;
/// Largest tile with boulders.
const ROCKS: i32 = 256;
/// Metres between two rows of vines.
pub(crate) const VINES: f64 = 1.9;
/// Metres by which bushes with half their leaves, larger ones, and with few, are off.
const THINNER: [f32; 2] = [0.02, 0.07];
/// Metres from the camera to the last grass.
const GRASS: f32 = 290.0;
/// Squares of fine grass, metres to the last of it, and how many are made in one picture while others are there.
const TURF: i32 = 8;
const TURF_REACH: f32 = 24.0;
const TURF_MOST: usize = 4;
/// Within so many metres modelled wild plants have their finest shapes. They would be most of the memory of a wide view.
const WILD_NEAR: f32 = 48.0;
/// Above this distance between points, roads and rivers are given as shares.
const FINE: f64 = 4.0;
/// Within so many metres of the camera, at detail 1, no picture shows the land less finely than it should. It waits instead, which happens after a jump.
const NEAR: f32 = 110.0;
/// Pieces made in one picture where there are no other threads to make them.
const MOST: usize = 4;
/// Shapes of each kind of tree.
const SHAPES: usize = 3;

/// Kinds of surface in `color.a`.
pub mod kind {
    pub const WALL: f32 = 0.0;
    /// The wall with the door.
    pub const FRONT: f32 = 0.2;
    pub const ROOF: f32 = 0.4;
    pub const FLAT: f32 = 0.6;
    pub const STONE: f32 = 0.8;
    pub const METAL: f32 = 1.0;
    /// Walls of stones laid on one another without mortar.
    pub const DRY: f32 = 0.9;
    /// Large slabs and hewn blocks of quays.
    pub const SLAB: f32 = 0.95;
    /// Rough stone that stands in water, `uv.y` metres above it: footings, boulders, the lowest steps.
    pub const WET: f32 = 0.85;
    /// Masonry like `STONE` that stands in water, `uv.y` metres above it.
    pub const PIER: f32 = 0.87;

    pub const STEM: f32 = 0.0;
    /// Limbs and branches inside the leaves.
    pub const BRANCH: f32 = 0.1;
    /// A card with the thin twigs at the end of a branch, for trees that have lost their leaves. It lies along the branch.
    pub const TWIGS: f32 = 0.35;
    pub const NEEDLES: f32 = 0.25;
    pub const LEAVES: f32 = 0.5;
    pub const FAR_POINTED: f32 = 0.75;
    pub const FAR_ROUND: f32 = 1.0;
}

struct Tile {
    ground: Arc<Mesh>,
    water: Option<Arc<Mesh>>,
    houses: Option<Arc<Mesh>>,
    /// The same for close by, without the houses that have meshes of their own.
    works: Option<Arc<Mesh>>,
    plants: Option<Arc<Mesh>>,
    rocks: Option<Arc<Mesh>>,
    /// Lowest and highest ground.
    low: f32,
    high: f32,
}
impl Tile {
    fn mark(&mut self, k: Key, marks: &Marks) {
        [Some(&mut self.ground), self.plants.as_mut(), self.rocks.as_mut()].into_iter().flatten().for_each(|m| write_marks(m, k, marks));
    }
    /// Metres from the camera.
    fn away(&self, k: Key, eye: Vec3) -> f32 {
        away(k, (self.low, self.high), eye)
    }
}
/// Metres from the camera to a tile with ground between two heights.
fn away(k: Key, (low, high): (f32, f32), eye: Vec3) -> f32 {
    let half = k.0 as f32 / 2.0;
    let middle = Vec3::new((k.1 as f32 + 0.5) * k.0 as f32, (low + high) / 2.0, (k.2 as f32 + 0.5) * k.0 as f32);
    ((eye - middle).abs() - Vec3::new(half, (high - low) / 2.0, half)).max(Vec3::ZERO).length()
}
struct Woods {
    /// Many trees in one mesh, for those far away.
    all: Option<Arc<Mesh>>,
    single: Vec<(usize, Placed)>,
}
impl Woods {
    fn mark(&mut self, k: Key, marks: &Marks) {
        self.all.iter_mut().for_each(|m| write_marks(m, k, marks));
        for (_, t) in &mut self.single {
            t.custom[2] = mark_at(marks, DVec2::new(t.position.x as f64, t.position.z as f64));
        }
    }
}

type Key = (i32, i32, i32);

/// What a game has marked, by square of `MARK` metres.
pub(crate) type Marks = Arc<HashMap<(i32, i32), u8>>;
/// Metres along a square that can be marked.
pub(crate) const MARK: f64 = 64.0;

/// How marked a place is, 0 to 1: the squares flow into each other between their middles.
pub(crate) fn mark_at(marks: &Marks, at: DVec2) -> f32 {
    let q = at / MARK - 0.5;
    let (c, f) = (q.floor(), (q - q.floor()).as_vec2());
    let of = |x: i32, z: i32| marks.get(&(c.x as i32 + x, c.y as i32 + z)).map_or(0.0, |v| *v as f32 / 255.0);
    lerp(lerp(of(0, 0), of(1, 0), f.x), lerp(of(0, 1), of(1, 1), f.x), f.y)
}
/// The second byte of the shade is what is left without a mark, so that everything else has none. In low plants it is
/// their height (`Field::stands`), so there the mark is added to the handedness, which mesh.wgsl takes apart again.
fn write_marks(mesh: &mut Arc<Mesh>, k: Key, marks: &Marks) {
    let corner = DVec2::new(k.1 as f64, k.2 as f64) * k.0 as f64;
    let marked = |v: &Vertex| {
        let mark = mark_at(marks, corner + DVec2::new(v.position[0] as f64, v.position[2] as f64));
        let mut v = *v;
        if v.shade[2..] == [255; 2] { v.shade[1] = 255 - byte(mark) } else { v.tangent[3] = 1.0 + mark }
        v
    };
    if mesh.vertices.iter().all(|v| marked(v) == *v) {
        return;
    }
    let vertices = mesh.vertices.iter().map(marked).collect();
    // A mesh of its own, or the graphics card would keep the old one.
    let mut own = Mesh::new(vertices, mesh.indices.clone());
    own.chunks = mesh.chunks.clone();
    *mesh = Arc::new(own);
}
/// A marked tree stands without leaves and needles, but for some that got away.
fn is_bare(custom: &[f32; 4]) -> bool {
    custom[2] > 0.03 + custom[3] * SPARED
}
const SPARED: f32 = 0.35;

/// Houses that are not drawn as they were built.
#[derive(Clone, Copy)]
struct Gone<'a> {
    /// The game shows these itself.
    hidden: &'a BTreeSet<u32>,
    /// Of these only broken walls are left.
    down: &'a BTreeSet<u32>,
}

/// A tile to make, and whether it is the trees on it.
type Job = (Key, bool);
enum Piece {
    Tile(Tile),
    Woods(Woods),
}
/// What the pieces depend on besides the land.
#[derive(Default)]
struct Now {
    stamp: u64,
    hidden: BTreeSet<u32>,
    down: BTreeSet<u32>,
    marks: Marks,
    mown: Vec<Mown>,
    thin: Thin,
    felled: BTreeSet<i64>,
}
impl Now {
    fn make(&self, land: &Land, (k, trees): Job) -> Piece {
        let mut piece = if trees { Piece::Woods(woods(land, &self.felled, &self.mown, k)) } else { Piece::Tile(tile(land, k, Gone { hidden: &self.hidden, down: &self.down }, &self.mown, &self.thin)) };
        if !self.marks.is_empty() {
            match &mut piece {
                Piece::Tile(t) => t.mark(k, &self.marks),
                Piece::Woods(w) => w.mark(k, &self.marks),
            }
        }
        piece
    }
}
#[derive(Default)]
struct Jobs {
    /// The most urgent is the last.
    open: Vec<Job>,
    busy: Vec<Job>,
    done: Vec<(Job, u64, Piece)>,
    now: Arc<Now>,
    stop: bool,
}
/// Threads that make tiles while the game goes on.
struct Makers {
    land: Arc<Land>,
    jobs: Mutex<Jobs>,
    /// There is something to make, or it is time to stop.
    work: Condvar,
    /// Something was made.
    ready: Condvar,
}
impl Makers {
    fn new(land: &Arc<Land>) -> Arc<Makers> {
        let me = Arc::new(Makers { land: land.clone(), jobs: Mutex::default(), work: Condvar::new(), ready: Condvar::new() });
        // Browsers have none.
        let threads = if cfg!(target_family = "wasm") { 0 } else { std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, 6) };
        for i in 0..threads {
            let me = me.clone();
            // Without the thread the picture makes the tiles itself, only later.
            let _ = std::thread::Builder::new().name(format!("land {i}")).spawn(move || me.run());
        }
        me
    }
    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn run(&self) {
        let mut jobs = self.lock();
        while !jobs.stop {
            let Some(job) = jobs.open.pop() else {
                jobs = self.work.wait(jobs).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            jobs.busy.push(job);
            let now = jobs.now.clone();
            drop(jobs);
            let piece = now.make(&self.land, job);
            jobs = self.lock();
            jobs.busy.retain(|b| *b != job);
            jobs.done.push((job, now.stamp, piece));
            self.ready.notify_all();
        }
    }
}

#[derive(Default)]
pub struct View {
    /// Houses left out of the meshes, as they are now.
    hidden: BTreeSet<u32>,
    /// How worn houses are, 1 to 255, and those of them that came down.
    worn: BTreeMap<u32, u8>,
    down: BTreeSet<u32>,
    marks: Marks,
    /// Places without plants: middle and radius.
    mown: Vec<Mown>,
    thin: Thin,
    /// Tiles that are drawn as they were until new ones are made.
    stale: BTreeSet<Key>,
    tiles: HashMap<Key, (u64, Tile)>,
    woods: HashMap<Key, (u64, Woods)>,
    /// Fine grass close by and the land it was made for, by square.
    turf: BTreeMap<(i32, i32), Option<Arc<Mesh>>>,
    turf_of: u64,
    /// The plants of the squares close by with the finest wild ones, where there are modelled ones.
    close: BTreeMap<Key, Option<Arc<Mesh>>>,
    /// Full and simple shapes of trees and their pictures on cards, by kind, for each of `Dress::PARTS`.
    shapes: Vec<[[Arc<Mesh>; 3]; 3]>,
    /// Meshes of houses close by, by kind; none for kinds without.
    models: Option<Vec<Vec<Arc<Mesh>>>>,
    /// The same for `was`.
    before: Vec<Vec<Arc<Mesh>>>,
    /// Which tiles were chosen for the last eye.
    chosen: Vec<Key>,
    chosen_for: Option<(Vec3, f32)>,
    /// Some tiles still wait to be made.
    waiting: bool,
    /// The part that is drawn first in each picture.
    first: String,
    frame: u64,
    makers: Option<Arc<Makers>>,
    /// Counts what makes pieces outdated that are being made.
    stamp: u64,
}
impl Drop for View {
    fn drop(&mut self) {
        if let Some(m) = &self.makers {
            m.lock().stop = true;
            m.work.notify_all();
        }
    }
}

impl View {
    /// Are some tiles of the last picture still missing?
    pub fn is_waiting(&self) -> bool {
        self.waiting
    }
    /// Pieces that are being made or wait for it.
    pub fn making(&self) -> usize {
        self.makers.as_ref().map_or(0, |m| {
            let jobs = m.lock();
            jobs.open.len() + jobs.busy.len()
        })
    }
    pub fn forget_trees(&mut self, id: Option<i64>) {
        self.stamp += 1;
        match id {
            None => {
                self.chosen_for = None;
                self.woods.clear();
            }
            Some(id) => {
                let c = [(id >> 18 & 0x3ff) as i32 - 512, (id >> 8 & 0x3ff) as i32 - 512].map(|c| c * CHUNK);
                self.chosen_for = None;
                self.woods.retain(|(size, x, z), _| c[0] + CHUNK <= x * size || c[1] + CHUNK <= z * size || c[0] >= (x + 1) * size || c[1] >= (z + 1) * size);
            }
        }
    }

    /// Leave out what grows this near to a point, with `stubble` where grain stood. With 0 it grows there again.
    pub fn mow(&mut self, at: DVec2, radius: f64, stubble: bool) {
        let radius = if radius > 0.0 {
            if self.mown.contains(&(at, radius, stubble)) {
                return;
            }
            self.mown.push((at, radius, stubble));
            radius
        } else {
            let was = self.mown.iter().filter(|m| m.0 == at).map(|m| m.1).fold(0.0, f64::max);
            if was == 0.0 {
                return;
            }
            self.mown.retain(|m| m.0 != at);
            was
        };
        self.stamp += 1;
        let size = LEAF as f64;
        self.stale.extend(self.tiles.keys().filter(|k| k.0 == LEAF && { let corner = DVec2::new(k.1 as f64, k.2 as f64) * size; at.clamp(corner, corner + size).distance(at) <= radius }));
        // Bushes are made with the trees.
        self.woods.retain(|k, _| k.0 > TREES_NEAR || { let corner = DVec2::new(k.1 as f64, k.2 as f64) * k.0 as f64; at.clamp(corner, corner + k.0 as f64).distance(at) > radius + 2.0 });
        self.chosen_for = None;
    }

    /// Draw only this share of a patch of wild plants, because somebody picked the rest.
    pub fn thin(&mut self, land: &Land, id: i64, left: f32) {
        let left = left.clamp(0.0, 1.0);
        let was = if left < 1.0 { self.thin.insert(id, left) } else { self.thin.remove(&id) };
        if was.unwrap_or(1.0) == left {
            return;
        }
        let Some(p) = land.patch_of(id) else { return };
        self.stamp += 1;
        let size = LEAF as f64;
        self.stale.extend(self.tiles.keys().filter(|k| k.0 == LEAF && { let corner = DVec2::new(k.1 as f64, k.2 as f64) * size; p.at.clamp(corner, corner + size).distance(p.at) <= p.radius as f64 }));
        self.chosen_for = None;
    }

    /// The land is another one within these boxes. What is drawn there now is made again at once, so that
    /// nothing coarse is seen in between.
    pub fn renew(&mut self, land: &Land, felled: &BTreeSet<i64>, areas: &[(DVec2, DVec2)]) {
        // What threads are making now is of the land before.
        self.stamp += 1;
        let touched = |k: &Key, margin: f64| {
            let corner = DVec2::new(k.1 as f64, k.2 as f64) * k.0 as f64;
            areas.iter().any(|(lo, hi)| lo.cmple(corner + k.0 as f64 + margin).all() && hi.cmpge(corner - margin).all())
        };
        let shown = |k: &Key, frame: u64| k.0 <= TREES && frame + 1 >= self.frame;
        for (k, (frame, t)) in &mut self.tiles {
            // Normals and plants look a little over the edge.
            if touched(k, 4.0) && shown(k, *frame) {
                *t = tile(land, *k, Gone { hidden: &self.hidden, down: &self.down }, &self.mown, &self.thin);
                t.mark(*k, &self.marks);
            }
        }
        for (k, (frame, t)) in &mut self.woods {
            if touched(k, 4.0) && shown(k, *frame) {
                *t = woods(land, felled, &self.mown, *k);
                t.mark(*k, &self.marks);
            }
        }
        // Squares that are not in the picture can wait until they are.
        self.tiles.retain(|k, t| k.0 > TREES || t.0 + 1 >= self.frame || !touched(k, 4.0));
        self.close.retain(|k, _| !touched(k, 4.0));
        self.woods.retain(|k, t| t.0 + 1 >= self.frame || !touched(k, 4.0));
    }

    /// Mark squares, given by a place in each, 0 to 1. What is drawn already gets it at once.
    pub fn mark(&mut self, squares: impl IntoIterator<Item = (DVec2, f32)>) {
        let marks = Arc::make_mut(&mut self.marks);
        let mut changed = BTreeSet::new();
        for (at, much) in squares {
            let c = (at / MARK).floor();
            let c = (c.x as i32, c.y as i32);
            let was = match byte(much) { 0 => marks.remove(&c), v => marks.insert(c, v) };
            if was.unwrap_or(0) != byte(much) {
                changed.insert(c);
            }
        }
        if changed.is_empty() {
            return;
        }
        self.stamp += 1;
        let marks = self.marks.clone();
        // A mark reaches to the middles of the squares around it.
        let touched = |k: &Key| {
            let [x, z] = [k.1, k.2].map(|i| (i * k.0) as f64 / MARK);
            let wide = k.0 as f64 / MARK;
            let near = |c: &(i32, i32)| c.0 as f64 + 1.5 >= x && c.0 as f64 - 0.5 <= x + wide && c.1 as f64 + 1.5 >= z && c.1 as f64 - 0.5 <= z + wide;
            changed.iter().any(near)
        };
        self.tiles.iter_mut().filter(|(k, _)| touched(k)).for_each(|(k, t)| t.1.mark(*k, &marks));
        self.woods.iter_mut().filter(|(k, _)| touched(k)).for_each(|(k, t)| t.1.mark(*k, &marks));
        self.close.retain(|k, _| !touched(k));
    }
    pub fn marked(&self, at: DVec2) -> f32 {
        mark_at(&self.marks, at)
    }

    /// Say how worn houses are, 0 to 1. At 1 only broken walls are left.
    pub fn wear(&mut self, land: &Land, houses: impl IntoIterator<Item = (u32, f32)>) {
        let mut changed = vec![];
        for (i, much) in houses {
            match byte(much) { 0 => self.worn.remove(&i), v => self.worn.insert(i, v) };
            if if byte(much) == 255 { self.down.insert(i) } else { self.down.remove(&i) } {
                changed.extend(land.houses.get(i as usize).map(|h| h.at));
            }
        }
        self.rebuilt(land, &changed);
    }

    /// Read the meshes of houses close by. Without this call all houses are simple.
    pub fn load_models(&mut self, land: &Land, read: impl Fn(&str) -> Option<Arc<Mesh>>) {
        if self.models.is_none() {
            self.models = Some(land.recipe.houses.iter().map(|h| h.near.iter().map_while(|f| read(f)).collect()).collect());
            self.before = land.recipe.houses.iter().map(|h| h.was.iter().map_while(|f| read(f)).collect()).collect();
        }
    }

    /// `wide` is the node's own detail, `fine` what the picture settings make of it.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, land: &Arc<Land>, felled: &BTreeSet<i64>, hidden: &BTreeSet<u32>, part: &str, wide: f32, fine: f32, eye: Vec3, out: &mut Vec<Made>) {
        let detail = wide * fine;
        self.hide(land, hidden);
        if part == "turf" {
            return self.turf(land, detail, eye, out);
        }
        self.choose(land, felled, part, detail, eye);
        let on_isle = |k: Key| { let m = DVec2::new(k.1 as f64 + 0.5, k.2 as f64 + 0.5) * k.0 as f64; land.relief.isles.iter().any(|i| i.touches(m, m)) as u8 as f32 };
        let made = |mesh: &Arc<Mesh>, k: Key| Made { mesh: mesh.clone(), at: Placed { position: Vec3::new((k.1 * k.0) as f32, 0.0, (k.2 * k.0) as f32), yaw: 0.0, scale: 1.0, color: Vec4::ONE, custom: [k.0 as f32 / CELLS as f32, 0.0, on_isle(k), 0.0], id: 0, look: 0, pose_age: f32::INFINITY, feeling: Default::default() }, solid: None, era: 0 };
        let close = |k: &Key, t: &Tile| k.0 <= MODELED && t.away(*k, eye) < MODELS * wide;
        if part == "near_houses" {
            let Some(models) = &self.models else { return };
            for k in self.chosen.iter().filter(|k| close(k, &self.tiles[k].1)) {
                let corner = DVec2::new(k.1 as f64, k.2 as f64) * k.0 as f64;
                for i in land.near_houses.within(corner, corner + k.0 as f64) {
                    let h = &land.houses[i as usize];
                    if hidden.contains(&i) || self.down.contains(&i) || h.at.cmplt(corner).any() || h.at.cmpge(corner + k.0 as f64).any() {
                        continue;
                    }
                    let (color, tone) = walls(&land.recipe.houses[h.kind], &mut looks(h));
                    let color = (mote_core::value::parse_color(color).unwrap_or(Vec4::ONE) * tone.sqrt()).with_w(1.0);
                    let at = Placed { position: Vec3::new(h.at.x as f32, h.y, h.at.y as f32), yaw: h.quarter as f32 * std::f32::consts::FRAC_PI_2, scale: 1.0, color, custom: [self.worn.get(&i).map_or(0.0, |w| *w as f32 / 255.0), 0.0, 0.0, 0.0], id: i as i64, look: 0, pose_age: f32::INFINITY, feeling: Default::default() };
                    let r = &land.recipe.houses[h.kind];
                    // The whole house at once, with the first of its meshes.
                    let mut solid = r.solid.map(|high| [Vec3::new(-r.width / 2.0, 0.0, -r.depth / 2.0), Vec3::new(r.width / 2.0, high, r.depth / 2.0)]);
                    let was = &self.before[h.kind];
                    out.extend(models[h.kind].iter().map(|m| Made { mesh: m.clone(), at, solid: solid.take(), era: !was.is_empty() as u32 }));
                    out.extend(was.iter().map(|m| Made { mesh: m.clone(), at, solid: None, era: 2 }));
                }
            }
            return;
        }
        if part == "plants" {
            self.closest(land, eye);
        }
        let Some(dress) = Dress::PARTS.iter().position(|(name, _)| *name == part) else {
            for k in &self.chosen {
                let t = &self.tiles[k].1;
                let mesh = match part { "water" => t.water.as_ref(), "houses" if self.models.is_some() && close(k, t) => t.works.as_ref(), "houses" => t.houses.as_ref(), "plants" => self.close.get(k).filter(|_| t.away(*k, eye) < WILD_NEAR).map_or(t.plants.as_ref(), |m| m.as_ref()), "rocks" => t.rocks.as_ref(), _ => Some(&t.ground) };
                let Some(mut m) = mesh.map(|m| made(m, *k)) else { continue };
                if part == "plants" {
                    // Tiles with plants reach at least so far.
                    m.at.custom[1] = GRASS.min(LEAF as f32 * 3.0 * detail);
                    if t.away(*k, eye) > m.at.custom[1] {
                        continue;
                    }
                }
                out.push(m);
            }
            return;
        };
        if self.shapes.is_empty() {
            self.shapes = land.recipe.trees.iter().enumerate().flat_map(|(i, t)| (0..SHAPES).map(move |s| Dress::PARTS.map(|(_, dress)| { let shape = |full| Arc::new(tree(t, (i * 31 + s) as u64, full, dress)); [shape(true), shape(false), Arc::new(picture(t, i, s, dress))] }))).collect();
        }
        for k in self.chosen.iter().filter(|k| k.0 <= GROVES) {
            let Some(w) = self.woods.get(k) else { continue };
            if part != "branches" {
                out.extend(w.1.all.iter().map(|m| made(m, *k)));
            }
            // Each tree by itself: the full shape close by, a simple one, and in the end its picture.
            let shape = |at: &Placed| {
                let away = Vec2::new(at.position.x - eye.x, at.position.z - eye.z).length();
                if k.0 != LEAF && away > PICTURES * detail { 2 } else if k.0 != LEAF || detail <= 1.0 && away > FULL { 1 } else { 0 }
            };
            out.extend(w.1.single.iter().filter_map(|(s, at)| {
                // What a mark has taken the leaves from shows its branches in every season, all in one shape.
                let dress = if !is_bare(&at.custom) { dress } else if part == "branches" { return None } else { BARE };
                Some((&self.shapes[*s][dress][shape(at)], at))
            }).filter(|(m, _)| !m.indices.is_empty()).map(|(m, at)| Made { mesh: m.clone(), at: *at, solid: None, era: 0 }));
        }
    }

    /// Make the plants of the squares around the camera with their finest shapes: one in a picture, or all after a jump.
    fn closest(&mut self, land: &Land, eye: Vec3) {
        if !land.recipe.wild.as_ref().is_some_and(|w| w.forms.iter().any(|f| !f.is_empty())) {
            return;
        }
        let away = |k: &Key| self.tiles.get(k).map_or(f32::MAX, |t| t.1.away(*k, eye));
        let mut near: Vec<Key> = self.chosen.iter().filter(|k| k.0 == LEAF && away(k) < WILD_NEAR).copied().collect();
        near.sort_by(|a, b| away(a).total_cmp(&away(b)));
        let gone: Vec<Key> = self.close.keys().filter(|k| away(k) > WILD_NEAR * 1.5).copied().collect();
        gone.iter().for_each(|k| drop(self.close.remove(k)));
        let most = if near.iter().any(|k| self.close.contains_key(k)) { 1 } else { usize::MAX };
        near.retain(|k| !self.close.contains_key(k));
        for k in near.into_iter().take(most) {
            let (size, step) = (LEAF as f64, LEAF as f64 / CELLS as f64);
            let corner = DVec2::new(k.1 as f64, k.2 as f64) * size;
            let s = land.surface(corner - step, step, CELLS + 3, For::Sight);
            let mut mesh = plants(land, &s, corner, size, &self.mown, &self.thin, true);
            if !self.marks.is_empty() {
                mesh.iter_mut().for_each(|m| write_marks(m, k, &self.marks));
            }
            self.close.insert(k, mesh);
        }
    }

    /// Fine grass right around the camera. A slow computer goes without it.
    fn turf(&mut self, land: &Arc<Land>, detail: f32, eye: Vec3, out: &mut Vec<Made>) {
        if detail < 0.7 {
            return self.turf.clear();
        }
        if self.turf_of != self.stamp {
            self.turf.clear();
            self.turf_of = self.stamp;
        }
        let size = TURF as f32;
        let middle = (eye.x / size, eye.z / size);
        let away = |k: &(i32, i32)| Vec2::new((k.0 as f32 + 0.5) * size - eye.x, (k.1 as f32 + 0.5) * size - eye.z).abs().map(|v| (v - size / 2.0).max(0.0)).length();
        let round = (TURF_REACH / size).ceil() as i32;
        let (x, z) = (middle.0.floor() as i32, middle.1.floor() as i32);
        let mut near: Vec<_> = (z - round..=z + round).flat_map(|z| (x - round..=x + round).map(move |x| (x, z))).filter(|k| away(k) < TURF_REACH).collect();
        near.sort_by(|a, b| away(a).total_cmp(&away(b)));
        self.turf.retain(|k, _| away(k) < TURF_REACH * 2.0);
        let mut most = if near.iter().any(|k| self.turf.contains_key(k)) { TURF_MOST } else { usize::MAX };
        for k in near {
            if !self.turf.contains_key(&k) {
                if most == 0 {
                    continue;
                }
                most -= 1;
                let corner = DVec2::new(k.0 as f64, k.1 as f64) * TURF as f64;
                self.turf.insert(k, turf(land, corner, TURF as f64, &self.mown).done());
            }
            let Some(mesh) = &self.turf[&k] else { continue };
            let at = Placed { position: Vec3::new((k.0 * TURF) as f32, 0.0, (k.1 * TURF) as f32), yaw: 0.0, scale: 1.0, color: Vec4::ONE, custom: [0.0, TURF_REACH, 0.0, 0.0], id: 0, look: 0, pose_age: f32::INFINITY, feeling: Default::default() };
            out.push(Made { mesh: mesh.clone(), at, solid: None, era: 0 });
        }
    }

    /// Make the houses of those tiles again in which some came or went.
    fn hide(&mut self, land: &Land, hidden: &BTreeSet<u32>) {
        if self.hidden == *hidden {
            return;
        }
        let changed: Vec<DVec2> = self.hidden.symmetric_difference(hidden).filter_map(|i| land.houses.get(*i as usize)).map(|h| h.at).collect();
        self.hidden = hidden.clone();
        self.rebuilt(land, &changed);
    }
    /// Houses at these places look different now: at once close by, and farther away as soon as a thread has time.
    fn rebuilt(&mut self, land: &Land, changed: &[DVec2]) {
        if changed.is_empty() {
            return;
        }
        self.stamp += 1;
        for (k, (_, t)) in self.tiles.iter_mut().filter(|(k, _)| k.0 <= HOUSES) {
            let corner = DVec2::new(k.1 as f64, k.2 as f64) * k.0 as f64;
            if !changed.iter().any(|p| p.cmpge(corner).all() && p.cmplt(corner + k.0 as f64).all()) {
                continue;
            }
            if k.0 > HIDING {
                self.stale.insert(*k);
                continue;
            }
            let gone = Gone { hidden: &self.hidden, down: &self.down };
            t.houses = houses(land, *k, corner, gone, false);
            t.works = (k.0 <= MODELED).then(|| houses(land, *k, corner, gone, true)).flatten();
        }
        self.chosen_for = None;
    }

    /// Decide which tiles cover the land, once for each picture.
    fn choose(&mut self, land: &Arc<Land>, felled: &BTreeSet<i64>, part: &str, detail: f32, eye: Vec3) {
        // The parts of one picture share what was made for it.
        if self.chosen_for == Some((eye, detail)) && !(self.waiting && self.first == part) {
            return;
        }
        if self.chosen_for != Some((eye, detail)) {
            self.first = part.into();
        }
        self.chosen_for = Some((eye, detail));
        self.frame += 1;
        if self.makers.as_ref().is_none_or(|m| !Arc::ptr_eq(&m.land, land)) {
            self.makers = Some(Makers::new(land));
        }
        let makers = self.makers.clone().expect("made above");
        let mut jobs = makers.lock();
        if jobs.now.stamp != self.stamp || self.frame == 1 {
            jobs.now = Arc::new(Now { stamp: self.stamp, hidden: self.hidden.clone(), down: self.down.clone(), marks: self.marks.clone(), mown: self.mown.clone(), thin: self.thin.clone(), felled: felled.clone() });
        }
        let now = jobs.now.clone();
        self.take(&mut jobs);
        let roots = [(-1, -1), (0, -1), (-1, 0), (0, 0)].map(|(x, z)| (ROOT / 2, x, z));
        for k in roots {
            if !self.has((k, false)) {
                self.keep((k, false), now.make(land, (k, false)));
            }
        }
        // What is needed at once, and what may come later.
        let mut lists = [vec![], vec![]];
        for k in roots {
            self.plan(k, (0.0, 0.0), eye, detail, &mut lists);
        }
        lists[1].extend(self.stale.iter().filter_map(|k| self.tiles.get(k).filter(|t| t.0 == self.frame).map(|t| (t.1.away(*k, eye), (*k, false)))));
        let [mut at_once, mut later] = lists.map(|mut l| {
            l.sort_by(|a, b| b.0.total_cmp(&a.0));
            l.into_iter().map(|j| j.1).collect::<Vec<Job>>()
        });
        jobs.open = later.iter().chain(&at_once).filter(|j| !jobs.busy.contains(j)).copied().collect();
        if !jobs.open.is_empty() {
            makers.work.notify_all();
        }
        while !at_once.is_empty() {
            // This thread helps.
            let mine = jobs.open.last().copied().filter(|j| at_once.contains(j));
            if let Some(job) = mine {
                jobs.open.pop();
                drop(jobs);
                self.keep(job, now.make(land, job));
                jobs = makers.lock();
            } else if at_once.iter().any(|j| jobs.busy.contains(j)) && jobs.done.is_empty() {
                jobs = makers.ready.wait(jobs).unwrap_or_else(PoisonError::into_inner);
            }
            self.take(&mut jobs);
            at_once.retain(|j| !self.has(*j));
            // One that was begun before something changed is made again.
            for j in &at_once {
                if !jobs.busy.contains(j) && !jobs.open.contains(j) {
                    jobs.open.push(*j);
                }
            }
        }
        if Arc::strong_count(&makers) <= 2 {
            // No threads.
            for _ in 0..MOST {
                let Some(job) = jobs.open.pop() else { break };
                self.keep(job, now.make(land, job));
            }
        }
        drop(jobs);
        later.retain(|j| !self.has(*j) || !j.1 && self.stale.contains(&j.0));
        self.waiting = !later.is_empty();
        self.chosen.clear();
        for k in roots {
            self.visit(k, eye, detail);
        }
        if self.tiles.len() > 900 {
            let old = self.frame.saturating_sub(200);
            self.tiles.retain(|k, t| t.0 >= old || k.0 == ROOT / 2);
            self.stale.retain(|k| self.tiles.contains_key(k));
            self.woods.retain(|_, t| t.0 >= old);
        }
    }
    fn take(&mut self, jobs: &mut Jobs) {
        for (job, stamp, piece) in jobs.done.drain(..) {
            if stamp == self.stamp {
                self.keep(job, piece);
            }
        }
    }
    fn keep(&mut self, (k, _): Job, piece: Piece) {
        match piece {
            Piece::Tile(t) => {
                self.stale.remove(&k);
                self.close.remove(&k);
                self.tiles.insert(k, (self.frame, t));
            }
            Piece::Woods(w) => drop(self.woods.insert(k, (self.frame, w))),
        }
    }
    fn has(&self, (k, trees): Job) -> bool {
        if trees { self.woods.contains_key(&k) } else { self.tiles.contains_key(&k) }
    }

    /// List what is missing below a tile. Its own ground lies between the heights of the one above, until it is made.
    fn plan(&mut self, k: Key, heights: (f32, f32), eye: Vec3, detail: f32, lists: &mut [Vec<(f32, Job)>; 2]) {
        let heights = self.tiles.get(&k).map_or(heights, |t| (t.1.low, t.1.high));
        let far = away(k, heights, eye);
        if k.0 == LEAF || far >= k.0 as f32 * 1.5 * detail {
            return;
        }
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let b = (k.0 / 2, k.1 * 2 + x, k.2 * 2 + z);
            for trees in [false, true] {
                let there = match trees {
                    false => self.tiles.get_mut(&b).map(|t| t.0 = self.frame).is_some(),
                    true => b.0 > GROVES || self.woods.get_mut(&b).map(|t| t.0 = self.frame).is_some(),
                };
                if !there {
                    lists[(far > NEAR * detail) as usize].push((away(b, heights, eye), (b, trees)));
                }
            }
            self.plan(b, heights, eye, detail, lists);
        }
    }

    /// The finest tiles that are there.
    fn visit(&mut self, k: Key, eye: Vec3, detail: f32) {
        if k.0 > LEAF && self.tiles[&k].1.away(k, eye) < k.0 as f32 * 1.5 * detail {
            let below = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, z)| (k.0 / 2, k.1 * 2 + x, k.2 * 2 + z));
            if below.iter().all(|b| self.has((*b, false)) && (b.0 > GROVES || self.has((*b, true)))) {
                below.into_iter().for_each(|b| self.visit(b, eye, detail));
                return;
            }
        }
        self.chosen.push(k);
    }
}

pub(crate) fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}
pub(crate) fn vertex(position: Vec3, normal: Vec3, uv: Vec2, color: [u8; 4]) -> Vertex {
    Vertex { position: position.into(), normal: normal.into(), tangent: [1.0, 0.0, 0.0, 1.0], uv: uv.into(), color, shade: [255; 4] }
}

/// Where nothing grows any more: a place, how far around it, and whether stubble is left of the grain.
pub(crate) type Mown = (DVec2, f64, bool);
/// Which share of a patch of wild plants still stands, by its number, where that is not all of it.
pub(crate) type Thin = BTreeMap<i64, f32>;

/// The points of a square with a road in it, as finely as the road needs. Its corners are `v`, and at its sides it lies as
/// they do, because wheels wear the ground down only where the squares are small.
fn worn(v: [Vertex; 4], ways: &Ways, corner: DVec2, size: f64) -> Vec<Vertex> {
    let part = size / PARTS as f64;
    let wide = PARTS + 3;
    // One more point on each side for the normals.
    let spots: Vec<_> = (0..wide * wide).map(|i| ways.at(corner + (DVec2::new((i % wide) as f64, (i / wide) as f64) - 1.0) * part)).collect();
    let rise = |i: usize| spots[i].map_or(0.0, |s| s.rise);
    let [a, b, c, d] = v;
    (0..(PARTS + 1) * (PARTS + 1)).map(|i| {
        let (x, z) = (i % (PARTS + 1), i / (PARTS + 1));
        let here = x + 1 + (z + 1) * wide;
        let (u, w) = (x as f32 / PARTS as f32, z as f32 / PARTS as f32);
        let mix = |a: f32, b: f32, c: f32, d: f32| if u >= w { a + u * (b - a) + w * (d - b) } else { a + w * (c - a) + u * (d - c) };
        let mut v = a;
        for k in 0..3 {
            v.position[k] = mix(a.position[k], b.position[k], c.position[k], d.position[k]);
            v.normal[k] = mix(a.normal[k], b.normal[k], c.normal[k], d.normal[k]);
        }
        for k in 0..4 {
            v.color[k] = mix(a.color[k] as f32, b.color[k] as f32, c.color[k] as f32, d.color[k] as f32).round() as u8;
        }
        v.uv = [0, 1].map(|k| mix(a.uv[k], b.uv[k], c.uv[k], d.uv[k]));
        if let Some(s) = spots[here] {
            v.uv[0] = s.edge.clamp(-6.0, 30.0);
            if s.edge < 3.0 {
                v.uv[1] = s.kind;
            }
            let soft = crate::ground::soft(v.color[0] as f32 / 255.0);
            v.position[1] += s.rise * soft;
            let up = v.normal[1].max(0.05);
            let lean = |k: usize, step: usize| v.normal[k] / up + (rise(here - step) - rise(here + step)) * soft / (2.0 * part as f32);
            v.normal = Vec3::new(lean(0, 1), 1.0, lean(2, wide)).normalize().to_array();
        }
        v
    }).collect()
}
/// Walls hanging down from the sides of a tile hide the cracks beside coarser tiles. Their tops are the points the ground
/// has there: where it is worn down, a wall left at the old height would stand up out of the road.
fn skirts(v: &mut Vec<Vertex>, idx: &mut Vec<u32>, fine_at: &BTreeMap<(usize, usize), u32>, deep: f32) {
    let (n, last, row) = (CELLS + 1, CELLS, PARTS + 1);
    for side in 0..4 {
        for i in 0..CELLS {
            // The square along this side, its two corners, and where the points between them are if it is cut finer.
            let at = |i: usize| match side {
                0 => i,
                1 => (last - i) + last * n,
                2 => (last - i) * n,
                _ => last + i * n,
            };
            let square = match side {
                0 => (i, 0),
                1 => (last - 1 - i, last - 1),
                2 => (0, last - 1 - i),
                _ => (last - 1, i),
            };
            let tops: Vec<usize> = match fine_at.get(&square) {
                Some(first) => (0..row).map(|k| *first as usize + match side {
                    0 => k,
                    1 => (PARTS - k) + PARTS * row,
                    2 => (PARTS - k) * row,
                    _ => PARTS + k * row,
                }).collect(),
                None => vec![at(i), at(i + 1)],
            };
            let first = v.len() as u32;
            for top in &tops {
                let mut p = v[*top];
                p.position[1] -= deep;
                v.push(p);
            }
            for (k, pair) in tops.windows(2).enumerate() {
                let (a, b, c) = (pair[0] as u32, pair[1] as u32, first + k as u32);
                idx.extend([a, b, c, b, c + 1, c]);
            }
        }
    }
}
/// 1 at the wall of a house, 0 seven metres from any.
fn near_wall(land: &Land, p: DVec2) -> f32 {
    let d = land.near_houses.at(p).iter().map(|h| land.houses[*h as usize].distance(p)).fold(7.0, f32::min);
    1.0 - d.max(0.0) / 7.0
}
fn tile(land: &Land, k: Key, gone: Gone, mown: &[Mown], thin: &Thin) -> Tile {
    let step = k.0 as f64 / CELLS as f64;
    let corner = DVec2::new(k.1 as f64, k.2 as f64) * k.0 as f64;
    // One more point on each side for the normals.
    let s = land.surface(corner - step, step, CELLS + 3, For::Sight);
    let n = CELLS + 1;
    let at = |x: usize, z: usize| x + 1 + (z + 1) * s.n;
    let fine = step <= FINE;
    // Woods far away are a layer of tops on the ground.
    let canopy = |i: usize| if step * CELLS as f64 > TREES as f64 { s.woods[i] * 9.0 } else { 0.0 };
    let height = |i: usize| s.height[i] + canopy(i);
    let ways = if fine { land.ways(corner, corner + k.0 as f64, true) } else { Ways::default() };
    let mut v = Vec::with_capacity(n * n + n * 4);
    for z in 0..n {
        for x in 0..n {
            let i = at(x, z);
            let normal = Vec3::new(height(i - 1) - height(i + 1), 2.0 * step as f32, height(i - s.n) - height(i + s.n)).normalize();
            let wide = step as f32;
            let uv = if fine {
                // Clear where it matters, and small enough to be exact.
                let wet = -(1.0 - s.river[i].min(-0.2 + s.height[i].max(0.0) * 1.5) / 4.0).clamp(0.0, 1.0);
                Vec2::new(s.road[i].clamp(-6.0, 30.0), if s.road[i] < 3.0 || wet == 0.0 { s.road_kind[i] } else { wet })
            } else {
                let share = |d: f32, whole: f32| (1.0 - d.max(0.0) / wide).clamp(0.0, 1.0) * (whole / wide).min(1.0);
                Vec2::new(share(s.road[i], 7.0), -share(s.river[i], 22.0))
            };
            let stony = lerp(s.stony[i] * 0.5, 1.0, s.paved[i]);
            // No field lies in a town, so there the last one tells how near a wall is.
            let edge = if fine && s.paved[i] > 0.5 { near_wall(land, corner + DVec2::new(x as f64, z as f64) * step) * 0.35 } else { 0.5 + s.hedge[i] / 16.0 };
            let color = [stony, s.woods[i], s.crop[i], edge].map(byte);
            v.push(vertex(Vec3::new(x as f32 * wide, height(i), z as f32 * wide), normal, uv, color));
        }
    }
    let (low, high) = v.iter().map(|v| v.position[1]).fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
    let mut idx: Vec<u32> = Vec::with_capacity((CELLS * CELLS + CELLS * 4) * 6);
    // Squares cut finer for a road, by the number of their first point.
    let mut fine_at: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for z in 0..CELLS {
        for x in 0..CELLS {
            let a = (x + z * n) as u32;
            let (b, c, d) = (a + 1, a + n as u32, a + n as u32 + 1);
            let mut q = [a, b, c, d];
            // All of a square has the crop of the field it reaches into.
            let points = [at(x, z), at(x + 1, z), at(x, z + 1), at(x + 1, z + 1)];
            if points.iter().any(|p| s.crop[*p] != s.crop[points[0]]) {
                let best = points.into_iter().max_by(|a, b| s.hedge[*a].total_cmp(&s.hedge[*b])).unwrap_or(points[0]);
                for (q, p) in q.iter_mut().zip(points).filter(|(_, p)| s.crop[*p] != s.crop[best]) {
                    let mut copy = v[*q as usize];
                    copy.color[2] = byte(s.crop[best]);
                    // The other field is not this one.
                    copy.color[3] = byte(0.5 + s.hedge[p].min(-s.hedge[p].abs()) / 16.0);
                    *q = v.len() as u32;
                    v.push(copy);
                }
            }
            let near = points.iter().map(|p| s.road[*p]).fold(f32::MAX, f32::min);
            if fine && near < RISES + step as f32 * 0.75 {
                let first = v.len() as u32;
                fine_at.insert((x, z), first);
                v.extend(worn(q.map(|q| v[q as usize]), &ways, corner + DVec2::new(x as f64, z as f64) * step, step));
                let row = PARTS as u32 + 1;
                for k in (0..row * (row - 1)).filter(|k| k % row < row - 1) {
                    let [a, b, c, d] = [k, k + 1, k + row, k + row + 1].map(|k| first + k);
                    idx.extend([a, d, b, a, c, d]);
                }
                continue;
            }
            // Split as the crowd's ground is.
            let [a, b, c, d] = q;
            idx.extend([a, d, b, a, c, d]);
        }
    }
    skirts(&mut v, &mut idx, &fine_at, step as f32 * 1.2 + 0.5);
    let size = k.0 as f64;
    let plants = (k.0 == LEAF).then(|| plants(land, &s, corner, size, mown, thin, false)).flatten();
    let rocks = (k.0 <= ROCKS).then(|| stones(land, &s, corner, size, k.0 == LEAF).done()).flatten();
    Tile { plants, rocks, ground: Arc::new(Mesh::new(v, idx)), water: water(land, &s, step, |b| if k.0 <= HIDING { breakers(land, corner, size, b); collars(land, &s, corner, size, b) }), houses: (k.0 <= HOUSES).then(|| houses(land, k, corner, gone, false)).flatten(), works: (k.0 <= MODELED).then(|| houses(land, k, corner, gone, true)).flatten(), low, high }
}

fn water(land: &Land, s: &Surface, step: f64, on_it: impl FnOnce(&mut Build)) -> Option<Arc<Mesh>> {
    let n = CELLS + 1;
    let at = |x: usize, z: usize| x + 1 + (z + 1) * s.n;
    // Level of the surface at each point, also a little inland, where the ground hides it.
    let level = |i: usize| if s.river[i] < 3.0 + step as f32 * 1.5 && s.water[i] > 0.4 { Some(s.water[i]) } else if s.height[i] < 0.5 + step as f32 { Some(0.0) } else { None };
    let mut number = vec![u32::MAX; n * n];
    let (mut v, mut idx) = (vec![], vec![]);
    let mut open = None;
    for z in 0..CELLS {
        for x in 0..CELLS {
            let c = [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)];
            let l = c.map(|(x, z)| level(at(x, z)));
            let Some(any) = l.iter().flatten().copied().reduce(f32::min) else { continue };
            if !c.iter().zip(l).any(|((x, z), l)| l.is_some_and(|l| l > s.height[at(*x, *z)])) {
                continue;
            }
            let q = c.map(|(x, z)| {
                let k = &mut number[x + z * n];
                if *k == u32::MAX {
                    *k = v.len() as u32;
                    let i = at(x, z);
                    let y = level(i).unwrap_or(any);
                    let sea = y <= 0.4;
                    let bank = if sea { to_shore(land, s, i) } else { -s.river[i] };
                    // How freely the waves come in from outside.
                    let free = if sea && step <= 8.0 { open.get_or_insert_with(|| Open::new(land, s)).at(land, s, i) } else { 0.4 };
                    // Which way it runs, from 0 over 0.5 to 1, and how fast.
                    let (f, fast) = (s.flow[i].normalize_or_zero() * 0.5 + 0.5, if y > 0.4 { s.flow[i].length() } else { 0.0 });
                    v.push(vertex(Vec3::new(x as f32 * step as f32, y, z as f32 * step as f32), Vec3::Y, Vec2::new((y - s.height[i]).clamp(-20.0, 60.0), bank), [byte(f.x), byte(f.y), byte(fast), if sea { byte(free) } else { 255 }]));
                }
                *k
            });
            idx.extend([q[0], q[3], q[1], q[0], q[2], q[3]]);
        }
    }
    let mut b = Build { v, idx, ..Build::default() };
    if !b.idx.is_empty() {
        on_it(&mut b);
    }
    b.done()
}

/// Metres from a point of the sea to the shore or to a wall, whichever is nearer, 60 at most. On land it is below 0.
fn to_shore(land: &Land, s: &Surface, i: usize) -> f32 {
    let p = |i: usize| s.at + DVec2::new((i % s.n) as f64, (i / s.n) as f64) * s.step;
    let wall = |p: DVec2| land.relief.masonry().filter_map(|m| m.level(p)).map(|l| l.0).fold(60.0, f32::min);
    let here = s.height[i];
    // The bed goes on beside a wall as if the wall were not there.
    let slope = |ways: [isize; 2]| ways.iter().filter_map(|w| i.checked_add_signed(*w).filter(|j| *j < s.height.len() && wall(p(*j)) > 0.3).map(|j| (s.height[j] - here).abs())).fold((0.0, 0.0f32), |(sum, n), d| (sum + d, n + 1.0));
    let along = [slope([-1, 1]), slope([-(s.n as isize), s.n as isize])].map(|(sum, n)| sum / n.max(1.0) / s.step as f32);
    // Where it is deep no wave feels the ground.
    let beach = -here / along[0].hypot(along[1]).clamp(0.04, 0.45) + (-here - 1.6).max(0.0) * 8.0;
    // A wall stands on a footing.
    beach.min(wall(p(i)) - 0.35).clamp(-20.0, 60.0)
}
/// From how many sides waves reach a point: not over land, and not over a mole.
struct Open {
    /// Metres without land in each direction for some points of the tile, as shares of what a wave needs.
    free: Vec<[f32; Open::WAYS]>,
}
impl Open {
    const WAYS: usize = 12;
    const EACH: usize = 8;
    const REACH: f64 = 280.0;
    fn way(k: usize) -> DVec2 {
        let (sin, cos) = libm::sincos(k as f64 / Self::WAYS as f64 * std::f64::consts::TAU + 0.2);
        DVec2::new(cos, sin)
    }
    fn new(land: &Land, s: &Surface) -> Open {
        let many = s.n.div_ceil(Self::EACH) + 1;
        let free = (0..many * many).map(|j| {
            let p = s.at + DVec2::new((j % many) as f64, (j / many) as f64) * Self::EACH as f64 * s.step;
            std::array::from_fn(|k| [25.0, 55.0, 95.0, 145.0, 205.0, Self::REACH].into_iter().find(|far| land.relief.base(p + Self::way(k) * *far) > 0.2).map_or(1.0, |far| smoothstep(60.0, Self::REACH as f32, far as f32)))
        }).collect();
        Open { free }
    }
    fn at(&self, land: &Land, s: &Surface, i: usize) -> f32 {
        let many = s.n.div_ceil(Self::EACH) + 1;
        let (x, z) = (i % s.n, i / s.n);
        let (j, u, w) = (x / Self::EACH + z / Self::EACH * many, (x % Self::EACH) as f32 / Self::EACH as f32, (z % Self::EACH) as f32 / Self::EACH as f32);
        let p = s.at + DVec2::new(x as f64, z as f64) * s.step;
        let mut sum = 0.0;
        for k in 0..Self::WAYS {
            let f = |j: usize| self.free[j][k];
            let q = p + Self::way(k) * Self::REACH;
            let behind = land.relief.masonry().any(|m| m.between(p, q));
            if !behind {
                sum += lerp(lerp(f(j), f(j + 1), u), lerp(f(j + many), f(j + many + 1), u), w);
            }
        }
        // Half of all sides is a straight open shore.
        smoothstep(0.14, 0.42, sum / Self::WAYS as f32)
    }
}
/// How many leaves a bush or a young tree has.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Leaves {
    All,
    Half,
    Few,
}

#[derive(Default)]
pub(crate) struct Build {
    pub v: Vec<Vertex>,
    pub idx: Vec<u32>,
    /// Triangles of the bushes and young trees once more, with fewer and larger leaves, and hardly any.
    pub simple: [Vec<u32>; 2],
}
impl Build {
    /// Make something with all its leaves, or `full` not, with few. Close by, the simpler versions come along.
    pub fn leafy(&mut self, full: bool, rng: &mut Rng, make: impl Fn(&mut Build, Leaves, &mut Rng)) {
        if !full {
            return make(self, Leaves::Few, rng);
        }
        for (k, leaves) in [Leaves::Half, Leaves::Few].into_iter().enumerate() {
            let first = self.idx.len();
            make(self, leaves, &mut rng.clone());
            self.simple[k].extend(self.idx.split_off(first));
        }
        make(self, Leaves::All, rng);
    }
    /// Four corners against the clock as seen from outside: below, right below, right above, above.
    fn quad(&mut self, p: [Vec3; 4], uv: [Vec2; 4], color: [u8; 4], shade: [f32; 4]) {
        let normal = (p[1] - p[0]).cross(p[3] - p[0]).normalize_or(Vec3::Y);
        self.quad_with([normal; 4], p, uv, color, shade);
    }
    pub fn quad_with(&mut self, normal: [Vec3; 4], p: [Vec3; 4], uv: [Vec2; 4], color: [u8; 4], shade: [f32; 4]) {
        let first = self.v.len() as u32;
        for i in 0..4 {
            self.v.push(Vertex { shade: [byte(shade[i]), 255, 255, 255], ..vertex(p[i], normal[i], uv[i], color) });
        }
        self.idx.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    fn tri(&mut self, p: [Vec3; 3], uv: [Vec2; 3], color: [u8; 4]) {
        let first = self.v.len() as u32;
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        for i in 0..3 {
            self.v.push(vertex(p[i], normal, uv[i], color));
        }
        self.idx.extend([first, first + 1, first + 2]);
    }
    /// A box from its middle, two half axes on the ground and its lower and upper end. No bottom.
    /// An upright box. Seen from above `b` lies clockwise of `a`, or it is inside out.
    fn block(&mut self, m: Vec3, a: Vec3, b: Vec3, low: f32, high: f32, color: [u8; 4], top: [u8; 4]) {
        let c = [-a - b, a - b, a + b, -a + b];
        for i in 0..4 {
            let (p, q) = (m + c[(i + 1) % 4], m + c[i]);
            let half = p.distance(q) / 2.0;
            let y = |v: Vec3, y: f32| v + Vec3::Y * y;
            self.quad([y(p, low), y(q, low), y(q, high), y(p, high)], [Vec2::new(-half, low), Vec2::new(half, low), Vec2::new(half, high), Vec2::new(-half, high)], color, [0.55, 0.55, 1.0, 1.0]);
        }
        let up = |v: Vec3| m + v + Vec3::Y * high;
        self.quad([up(c[3]), up(c[2]), up(c[1]), up(c[0])], [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::ONE, Vec2::new(-1.0, 1.0)], top, [1.0; 4]);
    }
    /// The top of the block made last is plain stone, without setts.
    fn plain_top(&mut self, own: f32) {
        let n = self.v.len();
        self.v[n - 4..].iter_mut().for_each(|v| v.uv = [own, -60.0]);
    }
    /// All that was made since the vertex `first` stands in water of this level.
    fn wet(&mut self, first: usize, own: f32, level: f32) {
        self.v[first..].iter_mut().for_each(|v| v.uv = [own, v.position[1] - level]);
    }
    /// A round body on `m` from pairs of height and radius, from one end to the other.
    fn lathe(&mut self, m: Vec3, rings: &[(f32, f32)], color: [u8; 4]) {
        const N: usize = 9;
        let up = rings.first().map(|r| r.0) < rings.last().map(|r| r.0);
        let m = m * Vec3::new(1.0, 0.0, 1.0);
        for w in rings.windows(2) {
            let (lo, hi) = if up { (w[0], w[1]) } else { (w[1], w[0]) };
            let slope = (lo.1 - hi.1) / (hi.0 - lo.0).max(0.01);
            let at = |i: usize, r: (f32, f32)| { let (s, c) = (i as f32 * std::f32::consts::TAU / N as f32).sin_cos(); (m + Vec3::new(s * r.1, r.0, c * r.1), Vec3::new(s, slope, c).normalize()) };
            for i in 0..N {
                let c = [at(i, lo), at(i + 1, lo), at(i + 1, hi), at(i, hi)];
                self.quad_with(c.map(|c| c.1), c.map(|c| c.0), [Vec2::ZERO; 4], color, [1.0; 4]);
            }
        }
    }
    /// One squared stone, or a piece of a wall that broke along its joints: flat faces, straight edges, corners a little
    /// chipped. `axes` are its half sizes. `top` is a color for what was built on it, else it is bare all round: then
    /// uv.y lies below -50, and uv.x says which stone it is.
    fn squared(&mut self, m: Vec3, axes: [Vec3; 3], hash: u64, color: [u8; 4], top: Option<[u8; 4]>) {
        let f = |i: u64| (crate::noise::hash(hash, i as i64, 5) & 1023) as f32 / 1023.0 - 0.5;
        let [x, y, z] = axes;
        let corner = |i: u64| {
            let sign = |b: u64| if i >> b & 1 == 1 { 1.0 } else { -1.0 };
            m + x * (sign(0) * (1.0 + 0.1 * f(i * 3))) + y * (sign(1) * (1.0 + if top.is_some() { 0.0 } else { 0.08 * f(i * 3 + 1) })) + z * (sign(2) * (1.0 + 0.1 * f(i * 3 + 2)))
        };
        let own = (hash >> 7 & 63) as f32;
        for (k, corners) in [[2u64, 6, 7, 3], [0, 1, 5, 4], [0, 4, 6, 2], [1, 3, 7, 5], [0, 2, 3, 1], [4, 5, 7, 6]].into_iter().enumerate() {
            let mut c = corners.map(corner);
            let out = (c[0] + c[1] + c[2] + c[3]) / 4.0 - m;
            let mut n = (c[2] - c[0]).cross(c[3] - c[1]).normalize_or(Vec3::Y);
            if n.dot(out) < 0.0 {
                n = -n;
            }
            // Counter-clockwise from outside.
            if (c[1] - c[0]).cross(c[2] - c[0]).dot(out) < 0.0 {
                c.reverse();
            }
            let light = 0.7 + 0.3 * n.y;
            let (color, uv) = match top {
                Some(top) if k == 0 => (top, [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y]),
                _ => (color, [Vec2::new(own + k as f32, -60.0 - own); 4]),
            };
            self.quad_with([n; 4], c, uv, color, [light; 4]);
        }
    }
    /// A broken piece of stone or concrete, never twice the same: a lump of three uneven rings.
    /// `m` is its middle on the ground, `half` its half sizes along `a`, up and across.
    fn chunk(&mut self, m: Vec3, a: Vec3, half: Vec3, hash: u64, color: [u8; 4], fresh: [u8; 4]) {
        const N: usize = 7;
        let across = Vec3::new(-a.z, 0.0, a.x);
        let f = |i: u64| (crate::noise::hash(hash, i as i64, 5) & 1023) as f32 / 1023.0;
        // Corners stand out, so that it is a block that broke and not a pebble.
        let ring = |k: u64, wide: f32, y: f32| -> [Vec3; N] {
            std::array::from_fn(|i| {
                let (s, c) = libm::sincosf((i as f32 + 0.5 * f(k * 31 + i as u64)) / N as f32 * std::f32::consts::TAU);
                let out = wide * (0.72 + 0.4 * f(k * 17 + i as u64 + 3)) / s.abs().max(c.abs()).max(0.78);
                m + a * (c * out * half.x) + across * (s * out * half.z) + Vec3::Y * (y + (f(k * 13 + i as u64 + 9) - 0.5) * 0.35) * half.y
            })
        };
        let rings = [ring(1, 0.95, -0.8), ring(2, 1.05, 0.15), ring(3, 0.7, 0.85)];
        for (k, w) in rings.windows(2).enumerate() {
            for i in 0..N {
                let j = (i + 1) % N;
                let far = w[0][i].distance(w[0][j]);
                let c = if f(k as u64 * 7 + i as u64 + 50) > 0.6 { fresh } else { color };
                self.quad([w[0][j], w[0][i], w[1][i], w[1][j]], [Vec2::ZERO, Vec2::new(far, 0.0), Vec2::new(far, half.y), Vec2::new(0.0, half.y)], c, [0.6, 0.6, 1.0, 1.0]);
            }
        }
        let top = rings[2];
        let middle = top.iter().sum::<Vec3>() / N as f32 + Vec3::Y * half.y * 0.12;
        for i in 0..N {
            self.tri([middle, top[(i + 1) % N], top[i]], [Vec2::ZERO; 3], fresh);
        }
    }
    /// A stone that somebody has laid: a block with no two corners alike, open below.
    fn stone(&mut self, m: Vec3, [a, b, c]: [Vec3; 3], hash: u64, color: [u8; 4]) {
        let off = |i: usize| 1.0 - 0.34 * ((hash >> (i * 4)) & 15) as f32 / 15.0;
        let p: [Vec3; 8] = std::array::from_fn(|i| m + a * if i & 1 == 0 { -off(i) } else { off(i) } + b * if i & 2 == 0 { -off(i + 1) } else { off(i + 1) } + c * if i & 4 == 0 { -1.0 } else { off(i + 2) });
        // Outwards whichever way the axes turn.
        let turned = a.cross(b).dot(c) < 0.0;
        for f in [[4, 5, 7, 6], [0, 1, 5, 4], [1, 3, 7, 5], [3, 2, 6, 7], [2, 0, 4, 6]] {
            let mut q = f.map(|i| p[i]);
            if turned {
                q.reverse();
            }
            self.quad(q, [Vec2::ZERO; 4], color, [0.75, 0.75, 1.0, 1.0]);
        }
    }
    /// A length of wall between two points on the ground, each with the height of its foot; `up` metres high there.
    fn slab(&mut self, [(p, yp), (q, yq)]: [(Vec3, f32); 2], side: Vec3, below: f32, up: f32, color: [u8; 4], top: [u8; 4]) {
        let y = |v: Vec3, y: f32| v + Vec3::Y * y;
        let far = p.distance(q);
        let foot = |foot: f32| if below == 0.0 { foot } else { below };
        for (a, b, s) in [((p, yp), (q, yq), side), ((q, yq), (p, yp), -side)] {
            let uv = [Vec2::new(0.0, foot(a.1)), Vec2::new(far, foot(b.1)), Vec2::new(far, b.1 + up), Vec2::new(0.0, a.1 + up)];
            self.quad([y(a.0 + s, foot(a.1)), y(b.0 + s, foot(b.1)), y(b.0 + s, b.1 + up), y(a.0 + s, a.1 + up)], uv, color, [0.6, 0.6, 1.0, 1.0]);
        }
        self.quad([y(p + side, yp + up), y(q + side, yq + up), y(q - side, yq + up), y(p - side, yp + up)], [Vec2::ZERO, Vec2::new(far, 0.0), Vec2::new(far, 1.0), Vec2::new(0.0, 1.0)], top, [1.0; 4]);
    }
    fn done(self) -> Option<Arc<Mesh>> {
        (!self.idx.is_empty()).then(|| {
            let mut m = Mesh::new(self.v, self.idx);
            if !self.simple[0].is_empty() {
                m.chunks = vec![mote_model::Chunk { indices: vec![], levels: self.simple.into_iter().zip(THINNER).map(|(indices, error)| mote_model::Level { error, indices }).collect() }];
            }
            Arc::new(m)
        })
    }
}

/// Where the large pieces of a broken bridge lie: the place, the level of the water, which way it runs, and a number of its own.
fn fallen_deck<'a>(land: &'a Land, w: &'a crate::network::Broken) -> impl Iterator<Item = (DVec2, f32, DVec2, u64)> + 'a {
    (0..7u64).filter_map(move |i| {
        let h = crate::noise::hash(land.seed ^ 0x7e0 ^ i, w.end.x as i64, w.end.y as i64);
        let f = |s: u32| (h >> s & 255) as f64 / 255.0;
        let q = w.end + w.along * (f(0) * 10.0 - 4.0) + w.along.perp() * (f(8) * 11.0 - 5.5);
        let (level, run) = current(land, q)?;
        Some((q, level, run, h))
    })
}
/// Level of the river at a place in it, and which way it runs.
fn current(land: &Land, q: DVec2) -> Option<(f32, DVec2)> {
    let (r, _, t) = land.relief.rivers_at(q).filter(|r| r.1 < r.0[0].half + 4.0).max_by(|a, b| a.0[0].level.total_cmp(&b.0[0].level))?;
    Some((lerp(r[0].level, r[1].level, t.clamp(0.0, 1.0)), (r[1].at - r[0].at).normalize_or(DVec2::X)))
}
/// Foam where the river breaks on the pieces and piers of a broken bridge: cards on the water. uv is metres across the
/// current, less 100, and metres down it from what stands there; alpha is how wide that is, in quarters of a metre by 255.
fn breakers(land: &Land, corner: DVec2, size: f64, b: &mut Build) {
    let inside = |q: DVec2| { let q = q - corner; q.min_element() >= 0.0 && q.max_element() < size };
    for w in &land.network.broken {
        let pieces = fallen_deck(land, w).map(|p| (p.0, p.1, p.2, 1.05));
        let piers = w.piers.iter().filter_map(|p| current(land, p.0).map(|(level, run)| (p.0 - run * 2.4, level, run, 1.35)));
        for (q, level, run, wide) in pieces.chain(piers).filter(|p| inside(p.0)) {
            let (run, m) = (Vec3::new(run.x as f32, 0.0, run.y as f32), Vec3::new((q.x - corner.x) as f32, level + 0.05, (q.y - corner.y) as f32));
            let side = Vec3::new(-run.z, 0.0, run.x);
            let c = [(-3.0f32, -2.5f32), (3.0, -2.5), (3.0, 8.0), (-3.0, 8.0)];
            let color = [byte(run.x * 0.5 + 0.5), byte(run.z * 0.5 + 0.5), 0, byte(wide / 4.0)];
            b.quad_with([Vec3::Y; 4], c.map(|(x, y)| m + side * x + run * y), c.map(|(x, y)| Vec2::new(x - 100.0, y)), color, [1.0; 4]);
        }
    }
}
/// The blocks that a mole stands on against the waves, along one piece of it with the middle `m`: places from there, how
/// large, and a number of its own. Small jetties and quays have none, and they leave room for stairs.
fn heap(land: &Land, m: DVec2, half: f32, along: DVec2, stairs: bool) -> impl Iterator<Item = (Vec3, f32, u64)> {
    let (seed, d, side) = (land.seed ^ 0x7e3, Vec3::new(along.x as f32, 0.0, along.y as f32), Vec3::new(-along.y as f32, 0.0, along.x as f32));
    (0..if half > 2.0 && half <= 3.5 { 14u64 } else { 0 }).filter_map(move |c| {
        let own = crate::noise::hash(seed, m.x as i64 * 31 + c as i64, m.y as i64);
        let g = |s: u32| (own >> s & 255) as f32 / 255.0;
        let out = if c % 2 == 0 { 1.0 } else { -1.0 } * (half + 0.3 + 2.2 * g(0) * g(8));
        let q = Vec3::Y * (0.7 - 1.1 * (out.abs() - half - 0.3) - 0.4 * g(24)) + side * out + d * (g(32) - 0.5) * 8.6;
        (!(stairs && out < 0.0 && (g(32) - 0.5).abs() * 8.6 < 3.4)).then_some((q, 0.45 + 0.75 * g(16), own))
    })
}
/// Pieces of a quay or mole, and on which one stairs lead down.
fn pieces(far: f64, half: f32) -> (usize, impl Fn(usize) -> bool) {
    let parts = (far / 8.0).ceil().max(1.0) as usize;
    (parts, move |j| half > 2.0 && half <= 3.5 && j % 6 == 5 && j + 1 < parts)
}
/// Foam round boulders that stand in the sea: cards on the water. uv is metres from the middle less 200, blue is half its
/// width in quarters of a metre by 255, and alpha how freely the waves come.
fn collars(land: &Land, s: &Surface, corner: DVec2, size: f64, b: &mut Build) {
    if size > LEAF as f64 || !s.height.iter().any(|h| *h < 0.0) {
        return;
    }
    let first = (corner / crate::ground::CHUNK as f64).floor();
    let many = (size / crate::ground::CHUNK as f64).ceil() as i32;
    let mut open = None;
    let mut around = |p: DVec2, wide: f32, b: &mut Build| {
        let q = p - corner;
        if q.min_element() < 0.0 || q.max_element() >= size {
            return;
        }
        let i = ((p - s.at) / s.step).round();
        let free = open.get_or_insert_with(|| Open::new(land, s)).at(land, s, i.x as usize + i.y as usize * s.n);
        let (m, far) = (Vec3::new(q.x as f32, 0.02, q.y as f32), wide + 1.6);
        let c = [(-far, far), (far, far), (far, -far), (-far, -far)];
        b.quad_with([Vec3::Y; 4], c.map(|(x, z)| m + Vec3::new(x, 0.0, z)), c.map(|(x, z)| Vec2::new(x - 200.0, z)), [128, 128, byte(wide / 4.0), byte(free)], [1.0; 4]);
    };
    for r in (0..many * many).flat_map(|i| land.rocks((first.x as i32 + i % many, first.y as i32 + i / many), s)) {
        if s.value(&s.height, r.at) > -0.05 || s.value(&s.water, r.at) > 0.4 || r.y + r.half.y * 1.3 < 0.05 {
            continue;
        }
        // How wide it is where the water stands.
        let up = ((-r.y - r.half.y * 0.45) / r.half.y).clamp(-0.95, 0.95);
        around(r.at, r.half.x.max(r.half.z) * (1.0 - up * up).sqrt(), b);
    }
    for isle in land.relief.masonry().filter(|m| m.touches(corner, corner + size)) {
        for i in isle.within(corner, corner + size) {
            let l = isle.strips[i as usize];
            let (p, q) = (isle.at + DVec2::from(l.a), isle.at + DVec2::from(l.b));
            let (parts, stairs) = pieces(p.distance(q), l.half);
            for j in 0..parts {
                let m = p.lerp(q, (j as f64 + 0.5) / parts as f64);
                for (o, r, _) in heap(land, m, l.half, (q - p).normalize_or(DVec2::X), stairs(j)).filter(|h| h.0.y + h.1 * 0.7 > 0.05) {
                    let at = m + DVec2::new(o.x as f64, o.z as f64);
                    if (at - corner).min_element() >= 0.0 && (at - corner).max_element() < size && s.value(&s.height, at) < -0.05 {
                        around(at, r * 0.95, b);
                    }
                }
            }
        }
    }
}
/// Steps in an alley as masons lay them: level, straight from wall to wall, with an upright front. Each goes on until the
/// ground has climbed by the height of the next, so where it is nearly level there is a landing.
fn stairs(land: &Land, b: &mut Build, at: &dyn Fn(DVec2, f32) -> Vec3, p: DVec2, q: DVec2, half: f64) {
    const RISE: f32 = 0.17;
    const PART: f64 = 0.2;
    let (p, q) = if land.height(p) <= land.height(q) { (p, q) } else { (q, p) };
    let (far, along) = (p.distance(q), (q - p).normalize_or(DVec2::X));
    let side = along.perp() * half;
    // How high the ground has come up to here, over the whole width.
    let mut top = f32::MIN;
    let ground: Vec<f32> = (0..=(far / PART) as usize).map(|i| {
        let m = p + along * (i as f64 * PART);
        top = [-1.0, -0.5, 0.0, 0.5, 1.0].map(|w| land.height(m + side * w)).into_iter().fold(top, f32::max);
        top
    }).collect();
    let (first, last) = (ground[0], ground[ground.len() - 1]);
    if last - first < RISE * 1.6 {
        return;
    }
    // Front edges, and how high each step is.
    let mut fronts: Vec<(usize, f32)> = vec![];
    let mut now = first + 0.02;
    for (i, g) in ground.iter().enumerate() {
        if *g > now {
            // On steep ground they are higher, not narrower than a foot.
            let ahead = ground[(i + 2).min(ground.len() - 1)];
            now = (now + RISE).max(ahead);
            match fronts.last_mut() {
                Some(l) if i - l.0 < 2 => l.1 = now,
                _ => fronts.push((i, now)),
            }
        }
    }
    let mut below = first;
    for (n, (i, y)) in fronts.iter().enumerate() {
        let from = p + along * (*i as f64 * PART);
        let to = p + along * fronts.get(n + 1).map_or(far, |f| f.0 as f64 * PART);
        let deep = from.distance(to) as f32;
        let run = |a: DVec2| (a - p).dot(along.perp()) as f32 + *y * 37.0;
        let (l, r) = (from - side, from + side);
        let (stone, tread) = (paint("#b4ad9d", 0.9, kind::SLAB), [near_wall(land, l), near_wall(land, r)].map(byte));
        b.quad([at(l, below - 0.25), at(r, below - 0.25), at(r, *y), at(l, *y)], [Vec2::new(run(l), below - 0.25), Vec2::new(run(r), below - 0.25), Vec2::new(run(r), *y), Vec2::new(run(l), *y)], stone, [0.45, 0.45, 0.9, 0.9]);
        let v = b.v.len();
        b.quad([at(r, *y), at(to + side, *y), at(to - side, *y), at(l, *y)], [Vec2::new(run(r), 0.0), Vec2::new(run(r), deep), Vec2::new(run(l), deep), Vec2::new(run(l), 0.0)], paint("#c2bcae", 1.0, kind::SLAB), [1.0; 4]);
        for (k, near) in [1, 1, 0, 0].into_iter().enumerate() {
            b.v[v + k].color[0] = tread[near] / 2;
        }
        below = *y;
    }
}

/// Dry stone walls, quays and moles, and vineyards from far away; close by `plants.rs` has the vines.
fn on_islands(land: &Land, b: &mut Build, k: Key, corner: DVec2) {
    let size = k.0 as f64;
    let inside = |p: DVec2| p.cmpge(corner).all() && p.cmplt(corner + size).all();
    let at = |p: DVec2, y: f32| Vec3::new((p.x - corner.x) as f32, y, (p.y - corner.y) as f32);
    for isle in land.relief.isles.iter().filter(|i| i.touches(corner, corner + size)) {
        for i in isle.near_walls.within(corner, corner + size).into_iter().filter(|_| k.0 <= 1024) {
            let (p, q) = isle.walls[i as usize];
            if !inside((p + q) / 2.0) {
                continue;
            }
            let own = crate::noise::hash(land.seed ^ 0x7e1, p.x as i64, p.y as i64);
            let f = |j: u64| (crate::noise::hash(own, j as i64, 1) & 1023) as f32 / 1023.0;
            let fine = k.0 == LEAF;
            let parts = if fine { (p.distance(q) / 1.5).ceil().max(1.0) as usize } else { 1 };
            let across = (q - p).perp().normalize_or(DVec2::X).as_vec2();
            let across = Vec3::new(across.x, 0.0, across.y);
            // Every piece begins where the last one ended, so its ends depend on the place alone.
            let tall = |e: DVec2| 1.02 + 0.3 * crate::noise::noise(land.seed ^ 0x7e2, e.x / 5.0, e.y / 5.0);
            let mut from = (p, land.height(p));
            for j in 1..=parts {
                let e = p.lerp(q, j as f64 / parts as f64);
                let to = (e, land.height(e));
                let (lo, hi) = (0.36, 0.24);
                let tone = 0.86 + 0.16 * f(j as u64);
                let (stone, top) = (paint("#b9b4a6", tone, kind::DRY), paint("#c4c0b3", tone, kind::DRY));
                let run = from.0.distance(to.0) as f32;
                let foot = [at(from.0, from.1 - 0.5), at(to.0, to.1 - 0.5)];
                let head = [at(from.0, from.1 + tall(from.0)), at(to.0, to.1 + tall(to.0))];
                for s in [1.0f32, -1.0] {
                    let (a, z) = if s > 0.0 { (0, 1) } else { (1, 0) };
                    let uv = |k: usize, up: f32| Vec2::new(if k == 0 { 0.0 } else { run }, up);
                    b.quad([foot[a] + across * lo * s, foot[z] + across * lo * s, head[z] + across * hi * s, head[a] + across * hi * s], [uv(a, -0.5), uv(z, -0.5), uv(z, 1.0), uv(a, 1.0)], stone, [0.55, 0.55, 1.0, 1.0]);
                }
                b.quad([head[0] + across * hi, head[1] + across * hi, head[1] - across * hi, head[0] - across * hi], [Vec2::ZERO, Vec2::new(run, 0.0), Vec2::new(run, 0.5), Vec2::new(0.0, 0.5)], top, [1.0; 4]);
                if fine {
                    // The heaviest ones lie on top, across it, and hold it together.
                    let many = (run / 0.36).round().max(1.0) as u64;
                    for c in 0..many {
                        let own = crate::noise::hash(own, j as i64, c as i64 + 7);
                        let g = |s: u32| (own >> s & 255) as f32 / 255.0;
                        if g(0) < 0.07 {
                            continue;
                        }
                        let t = (c as f32 + 0.5) / many as f32;
                        let along = (head[1] - head[0]) / run.max(0.1);
                        let half = [along * (0.13 + 0.07 * g(8)), across * (0.2 + 0.14 * g(16)), Vec3::Y * (0.05 + 0.09 * g(24))];
                        b.stone(head[0].lerp(head[1], t) + half[2] * 0.7 + across * 0.12 * (g(32) - 0.5), half, own >> 20, paint("#c2beb1", 0.78 + 0.3 * g(40), kind::DRY));
                    }
                }
                from = to;
            }
        }
        for i in isle.near_steps.within(corner, corner + size).into_iter().filter(|_| k.0 <= ROCKS) {
            let s = isle.plan.steps[i as usize];
            let (p, q) = (isle.at + DVec2::from(s.a), isle.at + DVec2::from(s.b));
            if inside((p + q) / 2.0) {
                stairs(land, b, &at, p, q, s.half as f64);
            }
        }
        for i in isle.near_vines.within(corner, corner + size) {
            let v = isle.plan.vines[i as usize];
            let (across, along) = v.axes();
            let rows = (v.half.0 * 2.0 / VINES) as i64;
            for r in 0..=rows {
                const PART: f64 = 13.0;
                if k.0 == LEAF {
                    // The posts between the vines.
                    let posts = (v.half.1 * 2.0 / 4.2).ceil() as i64;
                    for j in 0..=posts {
                        let p = isle.at + DVec2::from(v.at) + across * ((r as f64 - rows as f64 / 2.0) * VINES) + along * (j as f64 / posts as f64 * 2.0 - 1.0) * v.half.1;
                        let own = crate::noise::hash(land.seed ^ 0x7e5, r, j + i as i64 * 97);
                        if inside(p) && own % 9 != 0 {
                            let wood = paint("#80705c", 0.7 + (own >> 8 & 63) as f32 / 150.0, kind::METAL);
                            let y = land.relief.base(p);
                            b.block(at(p, 0.0), Vec3::X * 0.035, Vec3::Z * 0.035, y - 0.4, y + 1.35 + (own >> 16 & 63) as f32 / 200.0, wood, wood);
                        }
                    }
                    continue;
                }
                let parts = (v.half.1 * 2.0 / PART).ceil() as i64;
                for j in 0..parts {
                    let e = |t: f64| isle.at + DVec2::from(v.at) + across * ((r as f64 - rows as f64 / 2.0) * VINES) + along * (t / parts as f64 * 2.0 - 1.0) * v.half.1;
                    let (p, q) = (e(j as f64), e(j as f64 + 1.0));
                    if !inside((p + q) / 2.0) {
                        continue;
                    }
                    let (a, z) = (at(p, land.relief.base(p)), at(q, land.relief.base(q)));
                    let tone = 0.8 + (crate::noise::hash(land.seed ^ 0x7e4, r, j + i as i64 * 97) & 63) as f32 / 150.0;
                    let side = Vec3::new(across.x as f32, 0.0, across.y as f32) * 0.34;
                    b.slab([(a.with_y(0.0), a.y + 0.2), (z.with_y(0.0), z.y + 0.2)], side, 0.0, 1.05, paint("#5a6f34", tone * 0.8, kind::METAL), paint("#6c843d", tone, kind::METAL));
                }
            }
        }
    }
    on_quays(land, b, k, corner);
}

/// Quays, moles and jetties: walls, footings, stairs, the stones on top and the blocks before a mole.
fn on_quays(land: &Land, b: &mut Build, k: Key, corner: DVec2) {
    let size = k.0 as f64;
    let inside = |p: DVec2| p.cmpge(corner).all() && p.cmplt(corner + size).all();
    let at = |p: DVec2, y: f32| Vec3::new((p.x - corner.x) as f32, y, (p.y - corner.y) as f32);
    for isle in land.relief.masonry().filter(|m| m.touches(corner, corner + size)) {
        for i in isle.within(corner, corner + size).into_iter().filter(|_| k.0 <= HOUSES) {
            let s = isle.strips[i as usize];
            let (p, q) = (isle.at + DVec2::from(s.a), isle.at + DVec2::from(s.b));
            let far = p.distance(q);
            let along = (q - p).normalize_or(DVec2::X);
            let (d, side) = (Vec3::new(along.x as f32, 0.0, along.y as f32), Vec3::new(-along.y as f32, 0.0, along.x as f32));
            // Where the next piece goes on in another direction both are cut at the same slant.
            let slant = |e: (f64, f64)| {
                isle.strips.iter().enumerate().filter(|(j, o)| *j != i as usize && o.y == s.y && o.half == s.half).find_map(|(_, o)| {
                    let near = |a: (f64, f64)| (a.0 - e.0).hypot(a.1 - e.1) < 0.11;
                    let way = (DVec2::from(o.b) - DVec2::from(o.a)).normalize_or(DVec2::X);
                    (near(o.a) || near(o.b)).then_some(if way.dot(along) < 0.0 { -way } else { way })
                }).map(|way| { let m = (way + along).normalize_or(along); m.perp() / m.dot(along).max(0.4) })
            };
            let ends = [slant(s.a), slant(s.b)];
            let (parts, has_stairs) = pieces(far, s.half);
            for j in (0..parts).filter(|j| inside(p.lerp(q, (*j as f64 + 0.5) / parts as f64))) {
                let m = p.lerp(q, (j as f64 + 0.5) / parts as f64);
                let grow = s.half.min(1.5) as f64 * 0.5;
                // A cross section at each end of the piece: a place on the middle line, and from there half its width.
                let cut = |j: usize| {
                    let c = p.lerp(q, j as f64 / parts as f64);
                    match if j == 0 { ends[0] } else if j == parts { ends[1] } else { None } {
                        Some(across) => (c, across),
                        None => (c + along * if j == 0 { -grow } else if j == parts { grow } else { 0.0 }, along.perp()),
                    }
                };
                let (from, to) = (cut(j), cut(j + 1));
                let on = |t: f64, w: f64| (from.0 + from.1 * w).lerp(to.0 + to.1 * w, t);
                let half = s.half as f64;
                let run = |a: DVec2| (a - isle.at).dot(along) as f32;
                let wall = paint("#bab4a6", 0.95, kind::SLAB);
                let faces: Vec<_> = [(on(0.0, half), on(1.0, half)), (on(1.0, -half), on(0.0, -half))].into_iter().chain((j == 0 && ends[0].is_none()).then(|| (on(0.0, -half), on(0.0, half)))).chain((j + 1 == parts && ends[1].is_none()).then(|| (on(1.0, half), on(1.0, -half)))).collect();
                for &(a, z) in &faces {
                    let (low, high, long) = (-5.0, s.y + 0.04, a.distance(z) as f32);
                    let begin = if (z - a).dot(along).abs() > 1.0 { run(a) } else { 0.0 };
                    let end = begin + if (z - a).dot(along) < -1.0 { -long } else { long };
                    b.quad([at(a, low), at(z, low), at(z, high), at(a, high)], [Vec2::new(begin, low), Vec2::new(end, low), Vec2::new(end, high), Vec2::new(begin, high)], wall, [0.55, 0.55, 1.0, 1.0]);
                }
                // The wall stands on a footing of rough blocks that looks out of the water, no two of them alike.
                for (a, z) in faces.into_iter().filter(|_| k.0 <= ROCKS) {
                    let (way, long) = ((z - a).normalize_or(DVec2::X), a.distance(z));
                    let out = if way.perp().dot((a + z) / 2.0 - m) > 0.0 { way.perp() } else { -way.perp() };
                    let mut done = 0.0;
                    while done < long {
                        let own = crate::noise::hash(land.seed ^ 0x7e6, ((a.x + way.x * done) * 8.0) as i64, ((a.y + way.y * done) * 8.0) as i64);
                        let g = |s: u32| (own >> s & 255) as f64 / 255.0;
                        let wide = (0.9 + 0.9 * g(0)).min(long - done);
                        let c = a + way * (done + wide / 2.0);
                        done += wide;
                        // One is gone here and there, and on a beach there is none.
                        if g(8) < 0.06 || land.relief.base(c + out * 0.8) > 0.3 {
                            continue;
                        }
                        let turn = way.rotate(DVec2::from_angle((g(16) - 0.5) * 0.07));
                        let v3 = |p: DVec2| Vec3::new(p.x as f32, 0.0, p.y as f32);
                        let (deep, first) = (0.2 + 0.13 * g(24), b.v.len());
                        let c = c + out * (deep * 0.6 - 0.05);
                        b.block(at(c, 0.0), v3(turn * (wide / 2.0 - 0.015)), v3(turn.perp() * deep), -2.0, 0.2 + 0.2 * g(32) as f32, paint("#958c79", 0.75 + 0.4 * g(40) as f32, kind::WET), paint("#a0988a", 0.8 + 0.3 * g(40) as f32, kind::WET));
                        // The sea has worn its upper corners, each in its own way.
                        let (c, high) = (at(c, 0.0), 0.2 + 0.2 * g(32) as f32);
                        for v in b.v[first..].iter_mut().filter(|v| v.position[1] > 0.0) {
                            let p = Vec3::from(v.position) - c;
                            let corner = (p.dot(d) > 0.0) as u32 * 8 + (p.dot(side) > 0.0) as u32 * 16;
                            let front = v3(out);
                            let worn = v3(way) * p.dot(v3(way)) * -0.07 + front * p.dot(front).max(0.0) * -0.4;
                            v.position = (c + p + worn * g(corner + 3) as f32).with_y(high - 0.12 * g(corner + 21) as f32).to_array();
                        }
                        b.wet(first, g(48) as f32 * 40.0, 0.0);
                    }
                }
                // On every sixth piece of a mole stairs lead down to the boats, along the wall.
                let stairs = has_stairs(j);
                if stairs && k.0 <= ROCKS {
                    for i in 0..8 {
                        let (high, first) = (s.y - 0.17 - 0.24 * i as f32, b.v.len());
                        let c = at(m, 0.0) - side * (s.half + 0.5) + d * (i as f32 * 0.34 - 1.4);
                        b.block(c, d * if i == 7 { 0.55 } else { 0.175 }, side * 0.55, -2.0, high, paint("#a89f8d", 0.8 + 0.05 * (i % 3) as f32, kind::WET), paint("#bcb5a5", 0.95 - 0.04 * (i % 3) as f32, kind::WET));
                        b.wet(first, i as f32 * 3.0, 0.0);
                    }
                }
                // On top `uv.y` is how far the water's edge is, where a row of long stones lies, and red how near a wall is.
                let land_side = [1.0, -1.0].map(|w| land.height(on(0.5, w * (half + 2.5))) > s.y - 0.8);
                let rows = (half / 1.2).ceil() as usize * 2;
                let lanes = ((far / parts as f64) / 2.0).ceil() as usize;
                for (u, v) in (0..lanes).flat_map(|u| (0..rows).map(move |v| (u, v))) {
                    let spot = |a: usize, c: usize| (a as f64 / lanes as f64, (c as f64 / rows as f64 * 2.0 - 1.0) * half);
                    let c = [spot(u, v + 1), spot(u + 1, v + 1), spot(u + 1, v), spot(u, v)];
                    let edge = |w: f64| { let e = [half - w, half + w]; (0..2).filter(|k| !land_side[*k]).map(|k| e[k]).fold(9.0, f64::min) as f32 };
                    let first = b.v.len();
                    b.quad(c.map(|(t, w)| at(on(t, w), s.y + 0.04)), c.map(|(t, w)| Vec2::new(run(on(t, w)), edge(w))), paint("#c2bcae", 1.0, kind::SLAB), [1.0; 4]);
                    for (k, (t, w)) in c.into_iter().enumerate() {
                        b.v[first + k].color[0] = byte(near_wall(land, on(t, w)));
                    }
                }
                if k.0 > ROCKS || s.half > 3.5 {
                    continue;
                }
                for (q, r, own) in heap(land, m, s.half, along, stairs) {
                    let g = |s: u32| (own >> s & 255) as f32 / 255.0;
                    let q = q + at(m, 0.0);
                    let turn = Vec3::new(g(40) - 0.5, 0.0, g(48) - 0.5).normalize_or(Vec3::X);
                    let first = b.v.len();
                    b.chunk(q, turn, Vec3::new(r * 1.25, r * 0.8, r), own, paint("#a9a497", 0.75 + 0.2 * g(4), kind::WET), paint("#bdb8ab", 0.9, kind::WET));
                    b.wet(first, g(12) * 40.0, 0.0);
                }
                // Something to tie a boat to.
                let post = at(m, 0.0) + side * (s.half - 0.45);
                b.block(post, Vec3::X * 0.13, Vec3::Z * 0.13, s.y, s.y + 0.5, paint("#3a3632", 1.0, kind::METAL), paint("#4a453f", 1.0, kind::METAL));
            }
        }
        if k.0 > 512 {
            continue;
        }
    }
}

/// Walls across the land with towers beside their gates, and what warns of mines.
fn walls_and_signs(land: &Land, b: &mut Build, k: Key, corner: DVec2) {
    const PIECE: f64 = 8.0;
    let size = k.0 as f64;
    // Concrete, poured in a hurry.
    let stone = |t: f32| paint("#a7a396", t, kind::FLAT);
    let wood = |t: f32| paint("#6d5a45", t, kind::METAL);
    let at = |p: DVec2, y: f32| Vec3::new((p.x - corner.x) as f32, y, (p.y - corner.y) as f32);
    // An iron path: pins in the rock with a cable between them, up to where it was torn off.
    for c in land.network.climbs.iter().filter(|_| k.0 <= 512) {
        let way = &land.network.roads[c.road].points;
        let iron = paint("#4a4540", 0.8, kind::METAL);
        let side = |i: usize| { let d = (way[(i + 1).min(way.len() - 1)].at - way[i - 1].at).normalize_or(DVec2::X).perp(); let d = if land.relief.base(way[i].at + d * 8.0) > land.relief.base(way[i].at - d * 8.0) { d } else { -d }; at(way[i].at + d * 1.9, way[i].y + 1.1) };
        for i in (c.iron + 3..way.len() - 1).filter(|i| way[*i].at.cmpge(corner).all() && way[*i].at.cmplt(corner + size).all()) {
            let (p, q) = (side(i), side(i + 1));
            b.block(p.with_y(0.0), Vec3::X * 0.05, Vec3::Z * 0.05, p.y - 1.6, p.y + 0.1, iron, iron);
            if i + 2 < way.len() {
                for (y, wide) in [(0.0, Vec3::Y * 0.05), (0.0, (q - p).cross(Vec3::Y).normalize_or(Vec3::X) * 0.05)] {
                    let y = Vec3::Y * y;
                    for w in [wide, -wide] {
                        b.quad([p - w + y, q - w + y, q + w + y, p + w + y], [Vec2::ZERO; 4], iron, [1.0; 4]);
                    }
                }
            }
        }
    }
    for w in &land.relief.lines {
        let mines = w.kind == crate::recipe::BarrierKind::Mines;
        if mines && k.0 > 256 {
            continue;
        }
        let near = |z: f64| z > corner.y - w.half - 20.0 && z < corner.y + size + w.half + 20.0;
        for i in 0..(size / PIECE) as i64 {
            let x = corner.x + (i as f64) * PIECE;
            let (p, q) = (DVec2::new(x, w.z(x)), DVec2::new(x + PIECE, w.z(x + PIECE)));
            if !near(p.y) || land.edge((p + q) / 2.0) != "" {
                continue;
            }
            let inside = |p: DVec2| p.y >= corner.y && p.y < corner.y + size;
            let own = crate::noise::hash(land.seed ^ 0x7c0, (x / PIECE) as i64, w.half as i64);
            if mines {
                // Across the belt, which rarely runs straight along x.
                let out = |x: f64| { let d = DVec2::new(PIECE, w.z(x + PIECE) - w.z(x)).normalize(); DVec2::new(-d.y, d.x) };
                for side in [-1.0, 1.0] {
                    let (over, over2) = (out(x) * side, out(x + PIECE) * side);
                    let m = p + over * w.half;
                    // A road goes through here.
                    if !inside(m) || land.mines(m - over * 30.0) <= 0.0 {
                        continue;
                    }
                    let y = land.height(m);
                    b.block(at(m, 0.0), Vec3::X * 0.06, Vec3::Z * 0.06, y - 0.4, y + 1.35, wood(0.7), wood(0.9));
                    if own.is_multiple_of(3) {
                        // A board that points to the danger.
                        let (red, pale) = (paint("#a8382c", 1.0, kind::METAL), paint("#d8cfb8", 1.0, kind::METAL));
                        let (face, lift) = (at(m, 0.0) - Vec3::Z * 0.09 * -side as f32, (own >> 8 & 3) as f32 * 0.04);
                        b.block(face, Vec3::X * 0.46, Vec3::Z * 0.03, y + 0.72 + lift, y + 1.42 + lift, red, red);
                        b.block(face - Vec3::Z * 0.02 * -side as f32, Vec3::X * 0.3, Vec3::Z * 0.02, y + 0.98 + lift, y + 1.16 + lift, pale, pale);
                    }
                    // Two wires to the next post, torn here and there.
                    let m2 = q + over2 * w.half;
                    if own >> 4 & 7 != 0 && land.mines(m2 - over2 * 30.0) > 0.0 && land.mines((m + m2) / 2.0 - over * 30.0) > 0.0 {
                        let wire = paint("#4b4038", 1.0, kind::METAL);
                        for j in 0..4 {
                            let (e, f) = (m.lerp(m2, j as f64 / 4.0), m.lerp(m2, (j + 1) as f64 / 4.0));
                            let (c, along) = ((e + f) / 2.0, (f - e) / 2.0);
                            let y = land.height(c);
                            for h in [0.55, 1.05] {
                                b.block(at(c, 0.0), Vec3::new(along.x as f32, 0.0, along.y as f32), Vec3::Z * 0.018, y + h, y + h + 0.035, wire, wire);
                            }
                        }
                    }
                }
                continue;
            }
            let m = (p + q) / 2.0;
            if !inside(m) {
                continue;
            }
            let gap = land.network.gaps.iter().find(|g| g.0.distance(m) < g.1 as f64 + PIECE * 0.75);
            let (dir, y) = (q - p, land.height(p).min(land.height(q)));
            if dir.length() > PIECE * 6.0 || y < 0.8 || land.relief.rivers_at(m).any(|(w, d, _)| d < w[0].half + 1.0) {
                continue;
            }
            let (along, across) = (Vec3::new(dir.x as f32, 0.0, dir.y as f32) / 2.0, Vec3::new(-dir.y as f32, 0.0, dir.x as f32).normalize() * 0.35);
            if let Some(g) = gap {
                // Whole up to the very edge of the way through.
                for j in 0..24u64 {
                    let e = p.lerp(q, (j as f64 + 0.5) / 24.0);
                    let off = e.distance(g.0) - g.1 as f64;
                    if off < 0.0 {
                        continue;
                    }
                    // Torn down in steps beside a breach.
                    let whole = if g.2 { 1.0 } else { (0.25 + off as f32 / 4.0 + (crate::noise::hash(own, j as i64, 3) & 255) as f32 / 255.0 * 0.26).min(1.0) };
                    let y = land.height(e);
                    b.block(at(e, 0.0), along / 24.0, across * if whole < 1.0 { 0.86 + (own >> (j % 13) & 7) as f32 * 0.03 } else { 1.0 }, y - 1.5, y + 3.5 * whole, stone(0.85), stone(1.0));
                    // Iron rods stick out where it broke.
                    if !g.2 && whole < 0.95 && k.0 <= 256 {
                        let h = crate::noise::hash(own, j as i64, 9);
                        let lean = Vec3::new((h & 15) as f32 / 15.0 - 0.5, 0.0, (h >> 4 & 15) as f32 / 15.0 - 0.5) * 0.5;
                        let (iron, root) = (paint("#5a3626", 0.8, kind::METAL), at(e, y + 3.5 * whole - 0.1) + across * ((h >> 8 & 15) as f32 / 10.0 - 0.7));
                        let tip = root + lean + Vec3::Y * (0.3 + (h >> 12 & 7) as f32 * 0.07);
                        for w in [Vec3::X * 0.018, Vec3::Z * 0.018] {
                            for w in [w, -w] {
                                b.quad([root - w, root + w, tip + w, tip - w], [Vec2::ZERO; 4], iron, [1.0; 4]);
                            }
                        }
                    }
                }
            }
            match gap {
                None => {
                    // Its top follows the ground, so that each piece meets the next.
                    let ends = [p, q].map(|e| (at(e, 0.0), land.height(e)));
                    let tone = 0.86 + (own % 32) as f32 / 260.0;
                    b.slab(ends, across, y - 1.5, 3.5, stone(tone), stone(1.0));
                    b.slab(ends.map(|e| (e.0, e.1 + 3.5)), across * 1.6, 0.0, 0.2, stone(0.72), stone(0.95));
                    // Seams between the casts, and wire along the top.
                    b.block(at(p, 0.0), along.normalize() * 0.14, across * 1.25, y - 1.5, ends[0].1 + 3.45, stone(0.68), stone(0.7));
                    if k.0 <= 256 {
                        for j in 0..2 {
                            let e = p.lerp(q, 0.25 + j as f64 * 0.5);
                            let y = (ends[0].1 + (ends[1].1 - ends[0].1) * (0.25 + j as f32 * 0.5)) + 3.7;
                            b.block(at(e, 0.0), Vec3::X * 0.04, Vec3::Z * 0.04, y, y + 0.55, paint("#4a4540", 0.8, kind::METAL), paint("#4a4540", 0.8, kind::METAL));
                        }
                        for up in [3.95, 4.2] {
                            b.slab(ends.map(|e| (e.0, e.1 + up)), across.normalize() * 0.018, 0.0, 0.03, paint("#5b5650", 0.8, kind::METAL), paint("#5b5650", 0.8, kind::METAL));
                        }
                    }
                }
                Some(g) if g.2 => {
                    // Posts of the gate, and a watchman's box.
                    for e in [p, q].into_iter().filter_map(|e| { let far = e.distance(g.0); (far > g.1 as f64 && far <= g.1 as f64 + PIECE).then(|| g.0 + (e - g.0) * ((g.1 as f64 + 0.3) / far)) }) {
                        let y = land.height(e);
                        b.block(at(e, 0.0), Vec3::X * 0.7, Vec3::Z * 0.7, y - 1.0, y + 4.6, stone(0.75), stone(1.0));
                        b.block(at(e, 0.0), Vec3::X * 0.85, Vec3::Z * 0.85, y + 4.6, y + 4.85, stone(0.9), stone(1.0));
                    }
                    // The barrier: its pole is up for ever, and beside it stands the guards' box.
                    if g.0.x >= p.x && g.0.x < q.x {
                        let (d, out) = (along.normalize(), across.normalize());
                        let post = at(g.0, 0.0) + d * (g.1 - 0.9) + out * 1.6;
                        let y = land.height(g.0 + dir.normalize_or(DVec2::X) * (g.1 as f64 - 0.9));
                        b.block(post, d * 0.16, out * 0.16, y - 0.5, y + 1.3, wood(0.8), wood(0.9));
                        for j in 0..10 {
                            let t = j as f32 * 0.55;
                            let paint = paint(if j % 2 == 0 { "#b03a2c" } else { "#d8d2c2" }, 0.9, kind::METAL);
                            b.block(post - d * t * 0.34, d * 0.09, out * 0.07, y + 1.0 + t * 0.94, y + 1.55 + t * 0.94, paint, paint);
                        }
                        let hut = post + d * 3.4 + out * 1.6;
                        b.block(hut, d * 1.1, out * 1.1, y - 1.0, y + 2.5, wood(0.95), wood(0.6));
                        b.block(hut, d * 1.4, out * 1.4, y + 2.5, y + 2.7, wood(0.6), wood(0.7));
                        b.block(hut - d * 1.12, out * 0.5, d * 0.03, y + 1.1, y + 1.9, paint("#1c1f20", 1.0, kind::METAL), wood(0.6));
                    }
                }
                Some(g) => {
                    for j in 0..if k.0 <= 256 { 46 } else { 9 } {
                        let h = crate::noise::hash(own, j, 11);
                        let f = |s: u32| (h >> s & 255) as f32 / 255.0;
                        let r = g.0 + DVec2::new(f(0) as f64 - 0.5, (f(8) as f64 - 0.5) * (0.4 + 0.6 * f(40) as f64)) * DVec2::new(g.1 as f64 * 2.6, 7.0);
                        let y = land.height(r);
                        // A few large ones, many small.
                        let size = if j < 7 { 0.5 + 0.45 * f(16) } else { 0.1 + 0.28 * f(16) * f(24) };
                        let (s, c) = libm::sincosf(f(32) * std::f32::consts::TAU);
                        let x = Vec3::new(c, (f(48) - 0.5) * 0.7, s).normalize();
                        let up = (Vec3::Y + Vec3::new(f(28) - 0.5, 0.0, f(36) - 0.5) * 0.7).reject_from(x).normalize_or(Vec3::Y);
                        b.squared(at(r, y + size * 0.16), [x * size * (0.8 + 0.6 * f(24)), up * size * 0.4, x.cross(up) * size * 0.75], h, stone(0.72 + 0.2 * f(20)), None);
                    }
                }
            }
            // A watchtower now and then.
            if own % 61 == 0 && gap.is_none() {
                let t = m + DVec2::new(-dir.y, dir.x).normalize_or(DVec2::Y) * 3.4;
                let y = land.height(t);
                b.block(at(t, 0.0), Vec3::X * 1.3, Vec3::Z * 1.3, y - 1.0, y + 7.0, stone(0.8), stone(0.8));
                b.block(at(t, 0.0), Vec3::X * 1.8, Vec3::Z * 1.8, y + 7.0, y + 9.2, stone(0.95), wood(0.7));
            }
        }
    }
}

pub(crate) fn paint(color: &str, tone: f32, kind: f32) -> [u8; 4] {
    let c = mote_model::to_linear(mote_core::value::parse_color(color).unwrap_or(Vec4::ONE)) * tone;
    [byte(c.x), byte(c.y), byte(c.z), byte(kind)]
}

/// Houses, bridges and rails of a tile. With `models`, of a house that has meshes of its own only what reaches into the ground.
/// Rails in the paving, and the wires above them with their poles. `near`: also what is only seen close by.
fn tramways(land: &Land, b: &mut Build, corner: DVec2, size: f64, near: bool) {
    let inside = |p: DVec2| p.cmpge(corner).all() && p.cmplt(corner + size).all();
    let local = |p: DVec2, y: f32| Vec3::new((p.x - corner.x) as f32, y, (p.y - corner.y) as f32);
    let ground = |p: DVec2| land.height(p);
    let (worn, steel, groove, bed) = (paint("#8d8478", 1.0, kind::METAL), paint("#533c2e", 1.0, kind::METAL), paint("#17120e", 1.0, kind::METAL), paint("#4a3b2c", 0.8, kind::METAL));
    let wire = paint("#1d1c1b", 1.0, kind::METAL);
    let iron = paint("#2f3a33", 1.0, kind::METAL);
    for (number, l) in land.lines.iter().enumerate().filter(|l| l.1.kind == LineKind::Tram) {
        let (lo, hi) = l.points.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        if (hi + 30.0).cmplt(corner).any() || (lo - 30.0).cmpgt(corner + size).any() {
            continue;
        }
        // Points no farther apart than those of the ground, each with the direction across the line.
        let mut way: Vec<(DVec2, f64)> = vec![(l.points[0], 0.0)];
        let mut gone = 0.0;
        for w in l.points.windows(2) {
            let d = w[0].distance(w[1]);
            let n = (d / 2.0).ceil().max(1.0) as usize;
            way.extend((1..=n).map(|i| (w[0].lerp(w[1], i as f64 / n as f64), gone + d * i as f64 / n as f64)));
            gone += d;
        }
        let last = way.len() - 1;
        let across = |i: usize| {
            let (a, c) = if l.round { ((i + last - 1) % last, (i + 1) % last) } else { (i.saturating_sub(1), (i + 1).min(last)) };
            (way[c].0 - way[a].0).normalize_or(DVec2::X).perp()
        };
        for i in 0..last {
            if !inside(way[i].0) {
                continue;
            }
            let (p, q, op, oq) = (way[i].0, way[i + 1].0, across(i), across(i + 1));
            let mut strip = |from: f64, to: f64, up: f32, color: [u8; 4]| {
                let c = [(p, op, from), (q, oq, from), (q, oq, to), (p, op, to)].map(|(p, o, d)| { let at = p + o * d; local(at, ground(at) + up) });
                b.quad(c, [Vec2::new(0.0, from as f32), Vec2::new(2.0, from as f32), Vec2::new(2.0, to as f32), Vec2::new(0.0, to as f32)], color, [1.0; 4]);
            };
            for track in [-TRACKS, TRACKS] {
                for rail in [-0.72, 0.72] {
                    let m = track + rail;
                    if near {
                        strip(m + 0.2, m - 0.17, 0.03, bed);
                        strip(m + 0.075, m - 0.075, 0.05, steel);
                        strip(m + 0.06, m + 0.024, 0.056, worn);
                        strip(m + 0.012, m - 0.02, 0.058, groove);
                    } else {
                        strip(m + 0.11, m - 0.11, 0.07, steel);
                    }
                }
            }
        }
        if !near {
            continue;
        }
        // Every 26 m two poles with a wire across the street, which carries those the trams run under. Some came down.
        const SPAN: usize = 13;
        const HIGH: f32 = 5.9;
        let broken = |k: usize| crate::noise::hash(land.seed ^ 0x7f0, number as i64, k as i64) % 7 == 0;
        for k in 0..way.len() / SPAN {
            let i = k * SPAN + SPAN / 2;
            if i > last { break; }
            let next = i + SPAN;
            let straight = |i: usize| { let o = across(i); o.x.abs() > 0.99 || o.y.abs() > 0.99 };
            let y = ground(way[i].0) + HIGH;
            if inside(way[i].0) && straight(i) {
                let o = across(i);
                for s in [-1.0, 1.0] {
                    let foot = way[i].0 + o * s * 6.7;
                    let g = ground(foot);
                    let m = local(foot, 0.0);
                    // Cast iron: a foot in steps, a slender shaft with rings, a ball on top.
                    b.lathe(m, &[(g - 0.3, 0.24), (g + 0.2, 0.24), (g + 0.26, 0.19), (g + 0.8, 0.15), (g + 0.84, 0.19), (g + 0.94, 0.19), (g + 0.98, 0.11), (g + 2.6, 0.095), (g + 2.63, 0.13), (g + 2.72, 0.13), (g + 2.75, 0.085), (y + 0.85, 0.065), (y + 0.9, 0.1), (y + 1.0, 0.1), (y + 1.1, 0.03)], iron);
                    // Every other one carries a lamp over the street, on an arm that bends.
                    if (k + (s > 0.0) as usize) % 2 == 0 {
                        let (o3, h) = (Vec3::new(-(o.x * s) as f32, 0.0, -(o.y * s) as f32), g + 4.3);
                        let arc = |i: usize| { let t = i as f32 / 5.0 * 1.35; m + o3 * (t.sin() * 1.3) + Vec3::Y * (h + (1.0 - t.cos()) * 0.95) };
                        for i in 0..5 { rod(b, arc(i), arc(i + 1), 0.035, iron); }
                        let end = arc(5) * Vec3::new(1.0, 0.0, 1.0);
                        let top = arc(5).y;
                        b.lathe(end, &[(top + 0.05, 0.03), (top - 0.12, 0.07), (top - 0.2, 0.33), (top - 0.23, 0.34)], paint("#3f5148", 1.0, kind::METAL));
                        b.lathe(end, &[(top - 0.2, 0.12), (top - 0.34, 0.09), (top - 0.38, 0.01)], paint("#cfc6a4", 1.0, kind::METAL));
                    }
                }
                if !broken(k) {
                    line(b, local(way[i].0 - o * 6.7, y + 0.55), local(way[i].0, y + 0.1), 0.35, wire);
                    line(b, local(way[i].0, y + 0.1), local(way[i].0 + o * 6.7, y + 0.55), 0.35, wire);
                }
            }
            for track in [-TRACKS, TRACKS] {
                if broken(k) || !inside(way[i].0) {
                    continue;
                }
                let start = way[i].0 + across(i) * track;
                // A broken one hangs down to the street, on both sides of where the poles lost it.
                let hangs = next > last || broken(k + 1);
                if hangs {
                    let to = (i + 5).min(last);
                    let end = way[to].0 + across(to) * track * 1.7;
                    line(b, local(start, y + 0.1), local(end, ground(end) + 0.06), 0.5, wire);
                    continue;
                }
                let mut a = local(start, y + 0.1);
                // Through curves in short pieces.
                let steps = if straight(i) && straight(next) && across(i).dot(across(next)) > 0.99 { vec![next] } else { (1..=6).map(|j| i + (next - i) * j / 6).collect() };
                for j in steps {
                    let e = way[j].0 + across(j) * track;
                    let q = local(e, y + 0.1 + (ground(way[next].0) + HIGH - y) * (j - i) as f32 / (next - i) as f32);
                    line(b, a, q, if j == next && a.distance(q) > 20.0 { 0.22 } else { 0.0 }, wire);
                    a = q;
                }
            }
        }
    }
}
/// A round bar between two points.
fn rod(b: &mut Build, p: Vec3, q: Vec3, r: f32, color: [u8; 4]) {
    let side = (q - p).cross(Vec3::Y).normalize_or(Vec3::X) * r;
    let up = side.cross(q - p).normalize_or(Vec3::Y) * r;
    let ring = |i: usize| { let (s, c) = (i as f32 * std::f32::consts::TAU / 5.0).sin_cos(); side * c + up * s };
    for i in 0..5 {
        let (u, v) = (ring(i), ring(i + 1));
        b.quad([p + u, q + u, q + v, p + v], [Vec2::ZERO; 4], color, [1.0; 4]);
    }
}
/// A thin wire between two points that hangs through.
fn line(b: &mut Build, p: Vec3, q: Vec3, sag: f32, color: [u8; 4]) {
    let n = if sag > 0.0 { 5 } else { 1 };
    let at = |i: usize| { let t = i as f32 / n as f32; p.lerp(q, t) - Vec3::Y * sag * 4.0 * t * (1.0 - t) };
    let side = (q - p).cross(Vec3::Y).normalize_or(Vec3::X) * 0.016;
    for i in 0..n {
        let (a, c) = (at(i), at(i + 1));
        // Three faces, so that it is seen from everywhere.
        let ring = [side - Vec3::Y * 0.01, -side - Vec3::Y * 0.01, Vec3::Y * 0.02];
        for k in 0..3 {
            let (u, v) = (ring[k], ring[(k + 1) % 3]);
            b.quad([a + v, c + v, c + u, a + u], [Vec2::ZERO; 4], color, [1.0; 4]);
        }
    }
}
fn houses(land: &Land, k: Key, corner: DVec2, gone: Gone, models: bool) -> Option<Arc<Mesh>> {
    let size = k.0 as f64;
    let mut b = Build::default();
    let inside = |p: DVec2| p.x >= corner.x && p.y >= corner.y && p.x < corner.x + size && p.y < corner.y + size;
    let local = |p: DVec2, y: f32| Vec3::new((p.x - corner.x) as f32, y, (p.y - corner.y) as f32);
    for i in land.near_houses.within(corner, corner + size) {
        let h = &land.houses[i as usize];
        if inside(h.at) && !(k.0 <= HIDING && gone.hidden.contains(&i)) {
            let kind_ = &land.recipe.houses[h.kind];
            if gone.down.contains(&i) {
                fallen(&mut b, kind_, h, local(h.at, h.y));
            } else if models && !kind_.near.is_empty() {
                let grey = paint("#8a8378", 0.8, kind::STONE);
                b.block(local(h.at, h.y), Vec3::X * (h.half.x as f32 - 0.02), Vec3::Z * (h.half.y as f32 - 0.02), -2.5, 0.02, grey, grey);
            } else {
                house(&mut b, kind_, h, local(h.at, h.y));
            }
        }
    }
    let stone = |t: f32| paint("#a39c8c", t, kind::STONE);
    // Decks of bridges, on piers.
    let deck = |b: &mut Build, p: DVec2, q: DVec2, y: (f32, f32), half: f32, rails: bool| {
        let (lp, lq) = (local(p, y.0), local(q, y.1));
        let along = lq - lp;
        let side = Vec3::new(-along.z, 0.0, along.x).normalize_or(Vec3::X) * half;
        let far = along.length();
        let top = if rails { stone(0.6) } else { stone(0.75) };
        b.quad([lp + side, lq + side, lq - side, lp - side], [Vec2::ZERO, Vec2::new(far, 0.0), Vec2::new(far, half * 2.0), Vec2::new(0.0, half * 2.0)], top, [1.0; 4]);
        for s in [side, -side] {
            let out = s.normalize() * 0.35;
            let (p, q) = if s == side { (lp + s, lq + s) } else { (lq + s, lp + s) };
            let u = |y: f32| Vec3::Y * y;
            let uv = [Vec2::new(0.0, -1.4), Vec2::new(far, -1.4), Vec2::new(far, 0.9), Vec2::new(0.0, 0.9)];
            b.quad([p + out - u(1.4), q + out - u(1.4), q + out + u(0.9), p + out + u(0.9)], uv, stone(0.9), [0.8, 0.8, 1.0, 1.0]);
            let ledge = s.normalize() * 0.5;
            b.quad([p + ledge - u(0.32), q + ledge - u(0.32), q + ledge - u(0.05), p + ledge - u(0.05)], uv, stone(1.0), [0.9, 0.9, 1.0, 1.0]);
            b.quad([p + ledge - u(0.05), q + ledge - u(0.05), q + out - u(0.05), p + out - u(0.05)], uv, stone(1.0), [1.0; 4]);
            b.quad([q + ledge - u(0.32), p + ledge - u(0.32), p + out - u(0.32), q + out - u(0.32)], uv, stone(0.6), [0.6; 4]);
            b.quad([q - u(0.1), p - u(0.1), p + u(0.9), q + u(0.9)], uv, stone(0.9), [0.7, 0.7, 1.0, 1.0]);
            b.quad([p + out + u(0.9), q + out + u(0.9), q + u(0.9), p + u(0.9)], uv, stone(1.0), [1.0; 4]);
        }
        let below = land.relief.base((p + q) / 2.0).min((y.0 + y.1) / 2.0 - 2.0) - 4.0;
        let m = (lp + lq) / 2.0;
        let c = (p + q) / 2.0;
        // In a river it stands on a footing, and what grows there climbs up.
        if let Some(level) = land.relief.rivers_at(c).filter(|r| r.1 < r.0[0].half).map(|(r, _, t)| lerp(r[0].level, r[1].level, t)).reduce(f32::max).filter(|l| *l < m.y - 1.0) {
            let (first, way) = (b.v.len(), along.normalize_or(Vec3::Z));
            b.block(Vec3::new(m.x, 0.0, m.z), way * 0.8, side * 0.9, below, m.y - 1.0, paint("#a39c8c", 0.8, kind::PIER), stone(0.8));
            b.v[first..first + 16].iter_mut().for_each(|v| v.uv[1] -= level);
            let first = b.v.len();
            b.block(Vec3::new(m.x, 0.0, m.z), way * 1.15, side * 0.9 + side.normalize_or(Vec3::X) * 0.4, below, level + 0.18, paint("#8d8778", 0.75, kind::WET), paint("#979080", 0.8, kind::WET));
            b.wet(first, (c.x + c.y).rem_euclid(40.0) as f32, level);
        } else {
            b.block(Vec3::new(m.x, 0.0, m.z), along.normalize_or(Vec3::Z) * 0.8, side * 0.9, below, m.y - 1.0, stone(0.8), stone(0.8));
        }
    };
    for i in land.near_roads.within(corner, corner + size) {
        let (w, j) = land.road_pieces[i as usize];
        let w = &land.network.roads[w as usize];
        let (p, q) = (w.points[j as usize], w.points[j as usize + 1]);
        if (p.free || q.free) && inside((p.at + q.at) / 2.0) {
            deck(&mut b, p.at, q.at, (p.y, q.y), w.kind.half() + 0.4, false);
        }
    }
    walls_and_signs(land, &mut b, k, corner);
    on_islands(land, &mut b, k, corner);
    if k.0 <= HIDING {
        tramways(land, &mut b, corner, size, k.0 <= TREES_NEAR);
    }
    for w in &land.network.broken {
        let along = Vec3::new(w.along.x as f32, 0.0, w.along.y as f32);
        let side = Vec3::new(-along.z, 0.0, along.x);
        for p in w.piers.iter().filter(|p| inside(p.0)) {
            // Broken off unevenly, course by course, on a footing that stands a little out of the water.
            let (h, m) = (crate::noise::hash(land.seed ^ 0x7d0, p.0.x as i64, p.0.y as i64), local(p.0, 0.0));
            let level = land.relief.rivers_at(p.0).map(|r| r.0[0].level).reduce(f32::max).unwrap_or(p.1);
            let first = b.v.len();
            b.block(m, along * 1.35, side * 3.7, level - 0.8, level + 0.16, paint("#8d8778", 0.75, kind::WET), paint("#979080", 0.7, kind::WET));
            b.wet(first, 1.0, level);
            for i in 0..3u64 {
                let up = (p.1 + (h >> (i * 6) & 63) as f32 / 28.0 - 1.0).max(level + 0.5 + (h >> (i * 4) & 7) as f32 * 0.12);
                let at = m + side * (i as f32 - 1.0) * 2.1;
                let first = b.v.len();
                b.block(at, along * 0.86, side * 1.06, level - 0.8, up, paint("#a39c8c", 0.8, kind::PIER), stone(0.65));
                b.plain_top(i as f32 + 2.0);
                b.v[first..first + 16].iter_mut().for_each(|v| v.uv[1] -= level);
                // What is left of the next course.
                for j in 0..6u64 {
                    let own = crate::noise::hash(h, i as i64, j as i64);
                    let f = |s: u32| (own >> s & 255) as f32 / 255.0 - 0.5;
                    if f(24) > 0.05 {
                        continue;
                    }
                    let q = at + side * ((j % 3) as f32 - 1.0) * 0.7 + along * ((j / 3) as f32 - 0.5) * 0.84 + Vec3::Y * (up + 0.18);
                    b.squared(q, [side * (0.34 + 0.03 * f(0)), Vec3::Y * 0.2, along * (0.4 + 0.05 * f(16))], own, stone(0.75), None);
                }
            }
        }
        // Pieces of the deck lie where it broke off. The river has covered all but the large ones.
        for (q, level, _, h) in fallen_deck(land, w).filter(|p| inside(p.0)) {
            let f = |s: u32| (h >> s & 255) as f32 / 255.0;
            let x = Vec3::new(f(16) - 0.5, (f(32) - 0.5) * 0.55, f(24) - 0.5).normalize_or(Vec3::X);
            let y = (Vec3::Y + Vec3::new(f(40) - 0.5, 0.0, f(48) - 0.5) * 0.9).reject_from(x).normalize_or(Vec3::Y);
            let z = x.cross(y);
            let m = local(q, level);
            // It broke along its joints, so its outline runs in steps.
            let (rows, m) = (3 + (h >> 52 & 1), m + Vec3::Y * (0.25 * f(4) - 0.22));
            for r in 0..rows {
                let g = |s: u64| (crate::noise::hash(h, r as i64, s as i64) & 255) as f32 / 255.0;
                let (from, upto) = (-0.75 - 0.9 * g(1), 0.75 + 0.9 * g(2));
                let (mid, half) = ((from + upto) / 2.0, (upto - from) / 2.0);
                let at = m + z * ((r as f32 - (rows - 1) as f32 / 2.0) * 0.62) + x * mid;
                b.squared(at, [x * half, y * 0.17, z * 0.31], h ^ r, stone(0.7), Some(stone(0.6)));
                // The vault below it, stone by stone.
                for j in 0..3 {
                    let k = g(5 + j) * 0.5;
                    b.squared(at - y * (0.36 + 0.04 * k) + x * ((j as f32 - 1.0) * half * 0.62), [x * (half * 0.3), y * (0.19 + 0.1 * k), z * 0.29], h ^ (r * 8 + j + 90), stone(0.55 + 0.4 * k), None);
                }
                // A single stone still lies on it.
                if g(9) < 0.45 {
                    let half = Vec3::new(0.22 + 0.16 * g(10), 0.15, 0.2);
                    b.squared(at + y * (0.17 + half.y) + x * ((g(11) - 0.5) * half.x * 2.0), [x * half.x, y * half.y, z * half.z], h ^ (r + 200), stone(0.65 + 0.2 * g(12)), None);
                }
            }
        }
        // Where the rest of the deck bends down into the water its stones stick out unevenly, and some stand up.
        let bend = w.end - w.along * if w.last { 11.0 } else { 6.0 };
        if inside(bend) && k.0 <= 512 {
            for i in -8i64..=8 {
                for low in 0..2i64 {
                    let h = crate::noise::hash(land.seed ^ 0x7f0, w.end.x as i64 + i, w.end.y as i64 + low);
                    let f = |s: u32| (h >> s & 255) as f32 / 255.0;
                    let half = Vec3::new(0.3 + 0.3 * f(16), 0.2, 0.2);
                    let m = local(bend, w.y - 0.2 - 0.41 * low as f32 + if low == 0 { 0.05 * f(8) } else { 0.0 }) + side * (i as f32 * 0.41) + along * (0.5 * f(0) - 0.15 - 0.2 * low as f32);
                    b.squared(m, [along * half.x, Vec3::Y * half.y, side * half.z], h, stone(0.6 + 0.25 * f(24)), None);
                }
            }
        }
    }
    for i in land.near_rails.within(corner, corner + size) {
        let (p, q) = (land.network.rails[i as usize], land.network.rails[i as usize + 1]);
        let m = (p.at + q.at) / 2.0;
        if !inside(m) {
            continue;
        }
        let ground = land.relief.base(m);
        let y = (p.y + q.y) / 2.0;
        let free = p.free || q.free;
        if free && y > ground - 1.0 {
            deck(&mut b, p.at, q.at, (p.y, q.y), 2.6, true);
        }
        if free && y < ground - 1.0 {
            // The mouth of a tunnel, where one end is still outside.
            for (e, o) in [(p, q), (q, p)].into_iter().filter(|(e, _)| !e.free) {
                let dir = (o.at - e.at).normalize_or(DVec2::X);
                let d = Vec3::new(dir.x as f32, 0.0, dir.y as f32);
                let side = Vec3::new(-d.z, 0.0, d.x);
                let at = local(e.at + dir * 3.0, e.y);
                for s in [-1.0, 1.0] {
                    b.block(at + side * 4.4 * s, side * 1.5, d * 1.0, -2.0, 7.5, stone(0.9), stone(1.0));
                }
                b.block(at, side * 3.0, d * 1.0, 5.4, 7.5, stone(0.9), stone(1.0));
                b.block(at + d * 0.8, side * 3.0, d * 0.1, -1.0, 5.6, stone(0.02), stone(0.02));
            }
            continue;
        }
        if k.0 <= TREES_NEAR * 2 {
            let (lp, lq) = (local(p.at, p.y), local(q.at, q.y));
            let along = lq - lp;
            let far = along.length();
            let dir = along / far.max(0.01);
            let side = Vec3::new(-dir.z, 0.0, dir.x);
            for s in [-0.72, 0.72] {
                b.block((lp + lq) / 2.0 + side * s, dir * far / 2.0, side * 0.05, 0.18, 0.34, paint("#6a5648", 0.8, kind::METAL), paint("#b5b2ac", 1.0, kind::METAL));
            }
            if k.0 <= TREES_NEAR {
                for t in 0..(far / 0.8) as usize {
                    b.block(lp + dir * (t as f32 * 0.8 + 0.4), side * 1.25, dir * 0.13, -0.1, 0.18, paint("#4a3b2e", 1.0, kind::METAL), paint("#5a4a3a", 1.0, kind::METAL));
                }
            }
        }
    }
    b.done()
}

/// What is left of a house that came down: ragged walls, highest at the corners, around a heap of what was above them.
fn fallen(b: &mut Build, kind_: &crate::recipe::House, h: &crate::town::House, at: Vec3) {
    let mut rng = looks(h);
    let (color, tone) = walls(kind_, &mut rng);
    let (hx, hz) = (h.half.x as f32, h.half.y as f32);
    let (wall, inner) = (paint(color, tone * 0.8, kind::FLAT), paint(color, tone * 0.6, kind::STONE));
    let most = (kind_.height * 0.8).min(4.6);
    let corners = [Vec3::new(-hx, 0.0, -hz), Vec3::new(hx, 0.0, -hz), Vec3::new(hx, 0.0, hz), Vec3::new(-hx, 0.0, hz)];
    let high = [(); 4].map(|_| most * rng.range(0.45, 1.0));
    let up = Vec3::Y;
    for i in 0..4 {
        let j = (i + 1) % 4;
        let (p, q) = (corners[i], corners[j]);
        let long = p.distance(q);
        let into = -(q - p).cross(up).normalize_or(Vec3::X) * 0.4;
        let into = if into.dot(-(p + q)) < 0.0 { -into } else { into };
        let many = (long / 1.6).ceil().max(3.0) as usize;
        let mut last = high[i];
        for n in 0..many {
            let (a, z) = (n as f32 / many as f32, (n + 1) as f32 / many as f32);
            // Low in the middle of a side, where nothing held it.
            let dip = (z * 2.0 - 1.0).abs();
            let next = if n + 1 == many { high[j] } else { (lerp(high[i], high[j], z) * (0.25 + 0.75 * dip * dip) + rng.range(-0.5, 0.7)).clamp(0.2, most) };
            let (u, v) = (at + p.lerp(q, a), at + p.lerp(q, z));
            let half = long / 2.0;
            let uv = |t: f32, y: f32| Vec2::new((t * 2.0 - 1.0) * half, y);
            b.quad([v - up * 2.5, u - up * 2.5, u + up * last, v + up * next], [uv(z, -2.5), uv(a, -2.5), uv(a, last), uv(z, next)], wall, [0.35, 0.35, 1.0, 1.0]);
            b.quad([u + into, v + into, v + into + up * next, u + into + up * last], [Vec2::ZERO; 4], inner, [0.5, 0.5, 0.9, 0.9]);
            b.quad([v + up * next, u + up * last, u + into + up * last, v + into + up * next], [Vec2::ZERO; 4], inner, [1.0; 4]);
            last = next;
        }
    }
    // The heap: a grid of a few points, highest somewhere in the middle, with the color of roof and walls mixed.
    const N: usize = 6;
    let peak = Vec2::new(rng.range(-0.3, 0.3), rng.range(-0.3, 0.3));
    let points: Vec<Vec3> = (0..=N * N + 2 * N).map(|i| {
        let q = Vec2::new((i % (N + 1)) as f32, (i / (N + 1)) as f32) / N as f32 * 2.0 - 1.0;
        let y = (1.0 - q.distance(peak) * 0.75).max(0.08) * most * 0.5 + rng.range(-0.18, 0.28);
        at + Vec3::new(q.x * (hx - 0.3), y.max(0.12), q.y * (hz - 0.3))
    }).collect();
    let roof = paint(&kind_.roof, 0.75, kind::STONE);
    for i in 0..N * N {
        let c = i / N * (N + 1) + i % N;
        let color = if rng.f() < 0.4 { roof } else { paint("#8a7f6e", rng.range(0.55, 0.95), kind::STONE) };
        b.quad([c + N + 1, c + N + 2, c + 1, c].map(|i| points[i]), [Vec2::ZERO; 4], color, [0.75; 4]);
    }
}

pub fn looks(h: &crate::town::House) -> Rng {
    Rng::new(h.seed, 5, 5)
}
/// Color of the walls of a house, and how much lighter or darker it is. The first that is drawn from its seed.
pub fn walls<'a>(kind: &'a crate::recipe::House, rng: &mut Rng) -> (&'a str, f32) {
    let tone = rng.range(0.82, 1.05);
    (&kind.walls[rng.below(kind.walls.len())], tone)
}

fn house(b: &mut Build, kind_: &crate::recipe::House, h: &crate::town::House, at: Vec3) {
    let mut rng = looks(h);
    let (color, tone) = walls(kind_, &mut rng);
    let (hx, hz) = (h.half.x as f32, h.half.y as f32);
    let (wall, front) = (paint(color, tone, kind::WALL), paint(color, tone, kind::FRONT));
    // Fire walls have no windows.
    let blank = paint(color, tone * 0.85, kind::FLAT);
    let c = [Vec3::new(-hx, 0.0, -hz), Vec3::new(hx, 0.0, -hz), Vec3::new(hx, 0.0, hz), Vec3::new(-hx, 0.0, hz)].map(|p| p + at);
    let tall = kind_.height;
    let up = Vec3::Y;
    // The walls of a ruin are whole only so far up.
    let whole = if kind_.open { tall * 0.45 } else { tall };
    // The sides look along -z, +x, +z, -x; fronts are numbered -z, -x, +z, +x.
    let front_side = [0, 3, 2, 1][h.quarter as usize % 4];
    for i in 0..4 {
        let (p, q) = (c[(i + 1) % 4], c[i]);
        let half = p.distance(q) / 2.0;
        // Down into the ground, so slopes show no gap.
        b.quad([p - up * 2.5, q - up * 2.5, q + up * whole, p + up * whole], [Vec2::new(-half, -2.5), Vec2::new(half, -2.5), Vec2::new(half, whole), Vec2::new(-half, whole)], if i == front_side { front } else if kind_.row && (i + front_side) % 2 == 1 { blank } else { wall }, [0.35, 0.35, 1.0, 1.0]);
    }
    for t in &kind_.towers {
        let (x, z) = match h.quarter % 4 { 0 => t.at, 1 => (t.at.1, -t.at.0), 2 => (-t.at.0, -t.at.1), _ => (-t.at.1, t.at.0) };
        let (m, half) = (at + Vec3::new(x, 0.0, z), t.width / 2.0);
        // Eight sides, whose middles are as far out as the walls.
        const SIDES: usize = 8;
        let ring = |(r, y): (f32, f32)| -> [Vec3; SIDES] {
            std::array::from_fn(|i| { let (s, c) = libm::sincosf((i as f32 + 0.5) / SIDES as f32 * std::f32::consts::TAU); m + Vec3::new(c * r * half * 1.05, y, s * r * half * 1.05) })
        };
        if t.round {
            let (lo, hi) = (ring((1.0, -2.5)), ring((1.0, t.height)));
            for i in 0..SIDES {
                let j = (i + 1) % SIDES;
                let wide = lo[i].distance(lo[j]) / 2.0;
                b.quad([lo[j], lo[i], hi[i], hi[j]], [Vec2::new(-wide, -2.5), Vec2::new(wide, -2.5), Vec2::new(wide, t.height), Vec2::new(-wide, t.height)], wall, [0.55, 0.55, 1.0, 1.0]);
            }
        } else {
            b.block(m, Vec3::X * half, Vec3::Z * half, 0.0, t.height, wall, wall);
        }
        let sheet = paint(&t.color, 0.8, kind::FLAT);
        let rings: &[(f32, f32)] = if t.pointed { &[(1.2, 0.0), (0.8, 0.22), (0.0, 1.0)] } else { &[(1.12, 0.0), (0.88, 0.14), (1.06, 0.3), (0.26, 0.6), (0.0, 1.0)] };
        for w in rings.windows(2) {
            let (lo, hi) = (ring((w[0].0, t.height + w[0].1 * t.cap)), ring((w[1].0, t.height + w[1].1 * t.cap)));
            for i in 0..SIDES {
                let j = (i + 1) % SIDES;
                let (p, q, r, o) = (lo[j], lo[i], hi[i], hi[j]);
                if w[1].0 == 0.0 { b.tri([p, q, r], [Vec2::ZERO; 3], sheet) } else { b.quad([p, q, r, o], [Vec2::ZERO; 4], sheet, [1.0; 4]) }
            }
        }
    }
    let roof = paint(&kind_.roof, rng.range(0.75, 1.15), kind::ROOF);
    if let Some(rise) = kind_.hip {
        let over = 0.5;
        let e = c.map(|p| p + (p - at).signum() * Vec3::new(over, 0.0, over) + up * tall);
        let (ex, ez) = (hx + over, hz + over);
        let (long, short) = if hx >= hz { (Vec3::X * (ex - ez), ez) } else { (Vec3::Z * (ez - ex), ex) };
        let ridge = [at + up * (tall + rise) - long, at + up * (tall + rise) + long];
        let slope = (rise * rise + short * short).sqrt();
        for i in 0..4 {
            let (p, q) = (e[(i + 1) % 4], e[i]);
            let near = |p: Vec3| if p.distance(ridge[0]) < p.distance(ridge[1]) { ridge[0] } else { ridge[1] };
            let (r, t) = (near(q), near(p));
            let len = p.distance(q);
            let uv = [Vec2::ZERO, Vec2::new(len, 0.0), Vec2::new(len / 2.0, slope), Vec2::new(len / 2.0, slope)];
            if r.distance(t) < 0.01 { b.tri([p, q, r], [uv[0], uv[1], uv[2]], roof) } else { b.quad([p, q, r, t], uv, roof, [0.9, 0.9, 1.0, 1.0]) }
        }
        return;
    }
    if kind_.open {
        let rubble = paint(&kind_.roof, 1.5, kind::STONE);
        b.quad([3, 2, 1, 0].map(|i| c[i] + up * tall * 0.5), [Vec2::ZERO; 4], rubble, [0.7; 4]);
        let brick = paint("#8d5a48", 0.8, kind::STONE);
        for i in 0..4 {
            let (p, q) = (c[(i + 1) % 4], c[i]);
            let half = p.distance(q) / 2.0;
            let mut last = tall;
            // From corner to corner in four pieces, none as high as the one before it.
            for k in 0..4 {
                let (a, z) = (k as f32 / 4.0, (k + 1) as f32 / 4.0);
                let next = if k == 3 { tall } else { tall * rng.range(0.55, 1.05) };
                let (u, v) = (p.lerp(q, a), p.lerp(q, z));
                let foot = tall * 0.45;
                let uv = [Vec2::new(half * (a * 2.0 - 1.0), foot), Vec2::new(half * (z * 2.0 - 1.0), foot), Vec2::new(half * (z * 2.0 - 1.0), next), Vec2::new(half * (a * 2.0 - 1.0), last)];
                b.quad([u + up * foot, v + up * foot, v + up * next, u + up * last], uv, if i == front_side { front } else { wall }, [1.0; 4]);
                b.quad([v + up * foot, u + up * foot, u + up * last, v + up * next], [Vec2::ZERO; 4], brick, [0.6, 0.6, 1.0, 1.0]);
                last = next;
            }
        }
        return;
    }
    if kind_.flat {
        let top = paint(&kind_.roof, 1.0, kind::FLAT);
        // A low wall around the roof.
        for (m, a, z) in [(Vec3::new(0.0, 0.0, -hz + 0.2), hx, 0.2), (Vec3::new(0.0, 0.0, hz - 0.2), hx, 0.2), (Vec3::new(-hx + 0.2, 0.0, 0.0), 0.2, hz - 0.4), (Vec3::new(hx - 0.2, 0.0, 0.0), 0.2, hz - 0.4)] {
            let grey = paint(color, tone * 0.9, kind::FLAT);
            b.block(at + m, Vec3::X * a, Vec3::Z * z, tall - 0.1, tall + 0.7, grey, grey);
        }
        let p = c.map(|p| p + up * tall);
        b.quad([p[3], p[2], p[1], p[0]], [Vec2::new(-hx, hz), Vec2::new(hx, hz), Vec2::new(hx, -hz), Vec2::new(-hx, -hz)], top, [0.8; 4]);
        return;
    }
    // Ridge along the longer side, in a row along the street.
    let (long, wide) = if if kind_.gabled { h.quarter % 2 == 1 } else if kind_.row { h.quarter % 2 == 0 } else { hx >= hz } { (Vec3::X * hx, Vec3::Z * hz) } else { (Vec3::Z * hz, Vec3::X * hx) };
    let own = rng.range(0.75, 1.0);
    let steep = kind_.pitch.unwrap_or(own);
    let rise = wide.length() * steep;
    let over = if kind_.row { 0.02 } else { 0.45 };
    let ridge = at + up * (tall + rise);
    let (l, w) = (long * (1.0 + over / long.length()), wide * (1.0 + over / wide.length()));
    let slope = (rise * rise + wide.length_squared()).sqrt() * (1.0 + over / wide.length());
    for s in [1.0, -1.0] {
        let eave = at + up * (tall - over * steep) + w * s;
        // Against the clock from above on both sides.
        let turn = if long.cross(wide).y * s > 0.0 { 1.0 } else { -1.0 };
        let (p, q) = (eave + l * turn, eave - l * turn);
        let (r, t) = (ridge - l * turn, ridge + l * turn);
        let len = l.length() * 2.0;
        b.quad([p, q, r, t], [Vec2::new(0.0, 0.0), Vec2::new(len, 0.0), Vec2::new(len, slope), Vec2::new(0.0, slope)], roof, [0.9, 0.9, 1.0, 1.0]);
        // Its underside, seen at the eaves and gables.
        b.quad([q - up * 0.12, p - up * 0.12, t - up * 0.12, r - up * 0.12], [Vec2::ZERO; 4], paint("#4a3b2e", 0.7, kind::FLAT), [0.5; 4]);
        // Gable.
        let g = at + long * s;
        let turn = if wide.cross(long).y * s > 0.0 { 1.0 } else { -1.0 };
        let half = wide.length();
        b.tri([g + up * tall + wide * turn, g + up * tall - wide * turn, g + up * (tall + rise)], [Vec2::new(-half, tall), Vec2::new(half, tall), Vec2::new(0.0, tall + rise)], if kind_.row { blank } else { wall });
    }
    if kind_.name == "church" && kind_.towers.is_empty() {
        let front = Vec3::new(crate::town::front(h.quarter).x as f32, 0.0, crate::town::front(h.quarter).y as f32);
        let t = at + front * (long.length() - 2.6);
        let high = tall + rise + 9.0;
        b.block(t, Vec3::X * 2.7, Vec3::Z * 2.7, 0.0, high, wall, wall);
        let e = 3.1;
        let q = [Vec3::new(-e, high, -e), Vec3::new(e, high, -e), Vec3::new(e, high, e), Vec3::new(-e, high, e)].map(|p| p + t);
        for i in 0..4 {
            b.tri([q[(i + 1) % 4], q[i], t + up * (high + 8.5)], [Vec2::new(0.0, 0.0), Vec2::new(6.2, 0.0), Vec2::new(3.1, 9.0)], roof);
        }
    } else if kind_.towers.is_empty() {
        let side = if rng.f() < 0.5 { 0.5 } else { -0.5 };
        let brick = paint("#8d5a48", 0.8, kind::STONE);
        b.block(at + long * side + wide * 0.25, Vec3::X * 0.45, Vec3::Z * 0.45, tall + rise * 0.5, tall + rise + 0.9, brick, paint("#2a2420", 1.0, kind::STONE));
    }
}

/// A round piece of wood from `p` to `q`, three sides.
pub(crate) fn limb(b: &mut Build, p: Vec3, q: Vec3, thick: f32, thin: f32, bark: [u8; 4]) {
    limb_of(b, p, q, thick, thin, bark, 3);
}
fn limb_of(b: &mut Build, p: Vec3, q: Vec3, thick: f32, thin: f32, bark: [u8; 4], sides: usize) {
    let color = [bark[0], bark[1], bark[2], byte(kind::BRANCH)];
    let along = (q - p).normalize_or(Vec3::Y);
    let u = along.cross(if along.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize_or(Vec3::X);
    let v = along.cross(u);
    let long = p.distance(q);
    for i in 0..sides {
        let ray = |i: usize| { let (s, c) = libm::sincosf(i as f32 / sides as f32 * std::f32::consts::TAU); u * c + v * s };
        let (m, n) = (ray(i + 1), ray(i));
        b.quad_with([m, n, n, m], [p + m * thick, p + n * thick, q + n * thin, q + m * thin], [Vec2::ZERO, Vec2::X, Vec2::new(1.0, long), Vec2::new(0.0, long)], color, [0.95; 4]);
    }
}

/// A card of twigs that grows from `p` to `q`, turned to the sky as far as its direction allows. uv.y runs along it.
pub(crate) fn twigs(b: &mut Build, p: Vec3, q: Vec3, wide: f32, bark: [u8; 4], own: f32) {
    let color = [bark[0], bark[1], bark[2], byte(kind::TWIGS)];
    let along = (q - p).normalize_or(Vec3::Y);
    let (s, c) = libm::sincosf(own * 2.4);
    let side = along.cross(Vec3::Y + Vec3::new(c, 0.0, s) * 0.7).normalize_or(Vec3::X);
    let face = side.cross(along);
    let face = if face.y < 0.0 { -face } else { face };
    // A step in the number of the card is a whole step in uv.x, by which every card is drawn differently.
    let first = libm::floorf(own * 7.0) * 2.0;
    let w = side * wide * 0.5;
    b.quad_with([face; 4], [p - w, p + w, q + w, q - w], [Vec2::new(first, 0.0), Vec2::new(first + 1.0, 0.0), Vec2::new(first + 1.0, 1.0), Vec2::new(first, 1.0)], color, [0.7, 0.7, 1.0, 1.0]);
}

/// What holds the leaves of a round tree: limbs from the stem into every clump of leaves, branches on those, and twigs.
fn limbs(b: &mut Build, t: &crate::recipe::Tree, seed: u64, clumps: &[(Vec3, f32)], bark: [u8; 4], full: bool) {
    let mut rng = Rng::new(seed, 11, 4);
    let tall = t.height;
    let thick = (tall * 0.018).max(0.12);
    let hangs = if t.name == "willow" { 0.75 } else { 0.0 };
    let mut number = 0.0;
    for (i, (middle, r)) in clumps.iter().enumerate() {
        // Where the limb leaves the stem, and its bend on the way: out first, then up.
        let far = Vec2::new(middle.x, middle.z).length();
        let start = Vec3::Y * if t.pointed { (middle.y - r * 1.5).max(tall * 0.05) } else { (middle.y - far * 0.9 - r * 0.45).clamp(tall * 0.16, tall * 0.62) };
        let bend = start.lerp(*middle, 0.5) + Vec3::new(middle.x, 0.0, middle.z) * 0.12 + Vec3::new(rng.range(-0.1, 0.1), rng.range(-0.05, 0.05), rng.range(-0.1, 0.1)) * *r;
        let on = |f: f32| if f < 0.5 { start.lerp(bend, f * 2.0) } else { bend.lerp(*middle, f * 2.0 - 1.0) };
        // No thicker than the stem is up there, or its end would stick out on the other side.
        let stem = lerp(1.16, 0.3, (start.y / (tall * 0.7)).clamp(0.0, 1.0));
        let w = thick * if far > 0.1 { stem * 0.66 } else { 0.45 };
        if !t.pointed {
            // It is thickest where it leaves the stem.
            let sides = if full { 6 } else { 3 };
            let neck = start.lerp(bend, 0.3);
            if full {
                limb_of(b, start, neck, w, w * 0.86, bark, sides);
            }
            limb_of(b, if full { neck } else { start }, bend, w * 0.86, w * 0.66, bark, sides);
            limb_of(b, bend, *middle, w * 0.66, w * 0.28, bark, sides);
        }
        let many = if full { 9 } else { 4 };
        for k in 0..many {
            let y = 1.0 - 1.45 * (k as f32 + 0.5) / many as f32;
            let (s, c) = libm::sincosf(k as f32 * 2.399_963 + i as f32 + rng.range(-0.3, 0.3));
            let around = (1.0 - y * y).sqrt();
            let out = Vec3::new(c * around, y, s * around);
            let end = *middle + out * *r * rng.range(0.6, 0.8) * if t.pointed { Vec3::new(1.0, 1.7, 1.0) } else { Vec3::ONE };
            let foot = if t.pointed { Vec3::Y * (end.y - r * rng.range(0.9, 1.5)).max(tall * 0.05) } else { on(rng.range(0.45, 0.95)) };
            // Up at first, over the straight line.
            let knee = foot.lerp(end, 0.5) + Vec3::Y * r * if hangs > 0.0 { 0.25 } else { -0.06 };
            let w = w * rng.range(0.2, 0.32);
            if full {
                limb(b, foot, knee, w, w * 0.7, bark);
                limb(b, knee, end, w * 0.7, w * 0.35, bark);
            } else {
                limb(b, foot, end, w, w * 0.35, bark);
            }
            let way = ((end - knee).normalize_or(Vec3::Y) + out * 0.35 + Vec3::Y * (0.22 - hangs * 2.2)).normalize_or(Vec3::Y);
            let long = r * rng.range(0.6, 0.85) * if hangs > 0.0 { 1.5 } else { 1.0 };
            number += 1.0;
            twigs(b, end - way * long * 0.22, end + way * long * 0.8, long * 0.95, bark, number);
            let side = way.cross(Vec3::Y).normalize_or(Vec3::X);
            for (from, turn) in [(0.35, 1.0), (0.7, -1.0)] {
                let at = knee.lerp(end, from);
                let way = (way + side * turn * rng.range(0.6, 1.1) + Vec3::Y * rng.range(-0.1, 0.35)).normalize_or(Vec3::Y);
                let long = long * rng.range(0.65, 0.9);
                number += 1.0;
                if full || turn > 0.0 {
                    twigs(b, at, at + way * long, long * 0.9, bark, number);
                }
            }
        }
    }
}

/// What of a tree is made. An evergreen always has its leaves and never shows its branches.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Dress {
    /// Stem, branches and leaves.
    Whole,
    /// Stem and leaves: the branches cost more than those and are hidden.
    Leafy,
    Branches,
    /// Stem and branches.
    Bare,
}
impl Dress {
    const PARTS: [(&'static str, Dress); 3] = [("trees", Dress::Leafy), ("branches", Dress::Branches), ("bare_trees", Dress::Bare)];
}
/// Place of `bare_trees` in it.
const BARE: usize = 2;

/// uv of a card of needles, from its tip to the stem: [tip 0, tip 1, root 1, root 0]. The whole part of uv.x is twice the
/// height of the branch on its tree in quarters of a metre, and one more if the card is the curtain that hangs from the
/// branch: then 1 is at the branch and 0 at its lower edge. The whole part of uv.y is its length in eighths of a metre.
/// Both 0 is a dark inside without holes.
pub(crate) fn bough(height: f32, long: f32, hangs: bool) -> [Vec2; 4] {
    let (x, y) = (libm::floorf(height * 4.0) * 2.0 + hangs as u8 as f32, libm::floorf(long * 8.0).max(1.0));
    [(0.002, 0.998), (0.998, 0.998), (0.998, 0.002), (0.002, 0.002)].map(|(u, v)| Vec2::new(x + u, y + v))
}

/// The shape of a tree: `full` for close by.
pub(crate) fn tree(t: &crate::recipe::Tree, seed: u64, full: bool, dress: Dress) -> Mesh {
    let stem = dress != Dress::Branches;
    let leaves = stem && (dress != Dress::Bare || t.evergreen);
    let wood = dress != Dress::Leafy && !t.evergreen;
    let mut rng = Rng::new(seed, 11, 3);
    let mut b = Build::default();
    let (tall, half) = (t.height, t.width / 2.0);
    let ink = |tone: f32, kind: f32| paint(&t.color, tone, kind);
    let conifer = t.pointed && t.width / t.height > 0.3;
    // Stem.
    let bare = if conifer { 0.12 } else if t.pointed { 0.06 } else { 0.2 };
    let thick = (tall * 0.018).max(0.12);
    let bark = paint(if t.name == "birch" { "#c9c4b8" } else if crate::floor::is_conifer(t) { "#604a38" } else { "#5a4a3a" }, 1.0, kind::STEM);
    let sides = if full { 9 } else { 3 };
    let (top, tip) = if conifer { (tall * 0.96, 0.08) } else { (tall * 0.7, 0.3) };
    // Close by it spreads into a few roots at its foot. Half widths by height, and how far the roots stand out there.
    let rings: &[(f32, f32, f32)] = if full { &[(-0.6, 1.9, 0.75), (0.12, 1.45, 0.42), (0.75, 1.16, 0.08), (top, tip, 0.0)] } else { &[(-0.6, 1.3, 0.0), (top, tip, 0.0)] };
    let ray = |i: usize, r: &(f32, f32, f32)| {
        let (s, c) = libm::sincosf(i as f32 / sides as f32 * std::f32::consts::TAU);
        let out = Vec3::new(c, 0.0, s);
        let root = [1.0, -0.2, 0.3, 0.9, 0.1, -0.3, 1.1, 0.2, -0.1][(i % sides + seed as usize) % 9];
        (out, out * thick * (r.1 + r.2 * root) + Vec3::Y * r.0)
    };
    for w in rings.windows(2).filter(|_| stem) {
        for i in 0..sides {
            let [(n, a), (m, b_), (_, c), (_, d)] = [ray(i + 1, &w[0]), ray(i, &w[0]), ray(i, &w[1]), ray(i + 1, &w[1])];
            let shade = |y: f32| lerp(0.8, 0.4, (y / top).clamp(0.0, 1.0));
            b.quad_with([n, m, m, n], [a, b_, c, d], [Vec2::new(0.0, w[0].0.max(0.0)), Vec2::new(1.0, w[0].0.max(0.0)), Vec2::new(1.0, w[1].0), Vec2::new(0.0, w[1].0)], bark, [shade(w[0].0), shade(w[0].0), shade(w[1].0), shade(w[1].0)]);
        }
    }
    if conifer {
        // Dark inside, so that nobody sees through to the stem.
        let foot = tall * bare;
        if leaves {
            for i in 0..5 {
                let ray = |i: usize| { let (s, c) = libm::sincosf(i as f32 / 5.0 * std::f32::consts::TAU); Vec3::new(c, 0.0, s) };
                let (p, q, up) = (ray(i + 1), ray(i), Vec3::Y * tall * 0.8);
                let (low, r) = (Vec3::Y * (foot + 0.4), half * 0.22);
                // The middle of a card of needles has no holes.
                b.quad_with([p, q, q, p], [low + p * r, low + q * r, up + q * 0.05, up + p * 0.05], [Vec2::new(0.5, 0.45); 4], ink(0.7, kind::NEEDLES), [0.3, 0.3, 0.6, 0.6]);
            }
        }
        // Arms go round the stem in a loose spiral, some long and some short, so that no two sides are alike.
        let arms = if full { 104 } else { 40 };
        let mut turn = rng.range(0.0, 6.0);
        let lean = rng.range(0.0, 6.0);
        for a in 0..arms {
            let f = ((a as f32 + rng.range(0.0, 1.0)) / arms as f32).powf(0.98);
            let y = lerp(foot, tall * 0.97, f);
            turn += 2.399_963 + rng.range(-0.35, 0.35);
            let (s, c) = libm::sincosf(turn);
            let out = Vec3::new(c, 0.0, s);
            // One side had more light than the other.
            let sunny = 1.0 + 0.12 * libm::cosf(turn - lean);
            let r = (half * (1.0 - f).powf(0.85) * sunny * rng.range(0.7, 1.15) + 0.42).min(half * 1.25);
            let droop = r * lerp(0.6, 0.05, f) * rng.range(0.7, 1.25);
            let (root, tip) = (Vec3::Y * (y + 0.3), out * r + Vec3::Y * (y - droop));
            let wide = (r * if full { 0.42 } else { 0.62 }).max(0.22);
            let side = Vec3::new(-s, 0.0, c) * wide;
            let normal = (out * 0.75 + Vec3::Y).normalize();
            let color = ink(rng.range(0.85, 1.4), kind::NEEDLES);
            if wood && (full || a % 2 == 0) {
                // The arm itself, and what hangs on it.
                let foot = Vec3::Y * (y + 0.1);
                let end = out * r * 0.85 + Vec3::Y * (y - droop * 0.8);
                limb(&mut b, foot, end, 0.035 * (1.0 - f * 0.6), 0.008, bark);
                twigs(&mut b, foot.lerp(end, 0.25), end + (end - foot) * 0.12, r * 0.5, bark, a as f32);
            }
            if !leaves {
                continue;
            }
            let uv = bough(y, r * 1.12, false);
            let inner = (Vec3::Y + out * 0.3).normalize();
            b.quad_with([normal, normal, inner, inner], [tip - side, tip + side, root + side, root - side], uv, color, [1.0, 1.0, 0.35, 0.35]);
            // Twigs hang from it like a curtain: that is what one sees from the side.
            let down = Vec3::Y * wide * if full { 1.05 } else { 1.15 };
            let normal = (out + Vec3::Y * 0.8).normalize();
            b.quad_with([normal, normal, inner, inner], [tip - down, tip, root, root - down], bough(y, r * 1.12, true), color, [0.8, 0.95, 0.35, 0.3]);
        }
    } else {
        // Bunches of leaves on the shell of a few round clumps.
        let round = Vec3::new(half, tall * (1.0 - bare) / 2.0, half);
        let middle = Vec3::Y * (tall * bare + round.y);
        let clumps: Vec<(Vec3, f32)> = if t.pointed {
            (0..5).map(|i| { let f = i as f32 / 4.0; (Vec3::Y * lerp(tall * 0.16, tall * 0.88, f), half * (1.05 - f * 0.55) * 0.95) }).collect()
        } else {
            (0..7).map(|i| {
                let (s, c) = libm::sincosf(i as f32 * 2.4 + rng.range(-0.3, 0.3));
                let r = if i == 0 { 0.0 } else { 0.55 };
                (middle + Vec3::new(c * r * half, rng.range(-0.35, 0.5) * round.y + if i == 0 { round.y * 0.45 } else { 0.0 }, s * r * half), half * rng.range(0.5, 0.68))
            }).collect()
        };
        if wood {
            limbs(&mut b, t, seed, &clumps, bark, full);
        }
        let many = if !leaves { 0 } else if full { if t.pointed { 26 } else { 30 } } else { 11 };
        for (m, r) in clumps {
            for i in 0..many {
                // Evenly over a ball.
                let y = 1.0 - 2.0 * (i as f32 + 0.5) / many as f32;
                let (s, c) = libm::sincosf(i as f32 * 2.399_963 + rng.range(-0.3, 0.3));
                let around = (1.0 - y * y).sqrt();
                let out = Vec3::new(c * around, y, s * around);
                let stretch = if t.pointed { Vec3::new(1.0, 2.0, 1.0) } else { Vec3::new(1.0, 0.85, 1.0) };
                let p = m + out * stretch * r * rng.range(0.72, 1.02);
                let size = r * if full { 0.5 } else { 0.85 } * rng.range(0.8, 1.2);
                // Turned at random, a little towards the outside.
                let look = (out + Vec3::new(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)) * 0.9).normalize_or(Vec3::Y);
                let u = look.cross(if look.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize_or(Vec3::X) * size;
                let v = look.cross(u).normalize_or(Vec3::Y) * size;
                let from = ((p - middle) / round).clamp_length_max(1.2);
                let normal = (from + Vec3::Y * 0.75).normalize_or(Vec3::Y);
                let normal = Vec3::new(normal.x, normal.y.max(0.08), normal.z).normalize();
                let shade = (0.42 + 0.58 * ((from.y * 0.5 + 0.5) * from.length())).clamp(0.3, 1.0);
                b.quad_with([normal; 4], [p - u - v, p + u - v, p + u + v, p - u + v], [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y], ink(rng.range(0.72, 1.25), kind::LEAVES), [shade; 4]);
            }
        }
    }
    Mesh::new(b.v, b.idx)
}

/// A picture of a tree shows so much more than its width and height, because leaves stand out.
pub const AROUND: Vec2 = Vec2::new(1.35, 1.12);
/// Metres that one picture of a grove is high and wide; four of them make a row without an end.
const GROVE: f32 = 20.0;

/// Two upright cards across each other, with a part of a row of pictures. The whole part of uv says which picture: x the
/// side it is seen from, y the row. The normal is that of the card, because the picture has its own.
fn cards(b: &mut Build, foot: Vec3, turn: f32, half: f32, high: f32, (from, to): (f32, f32), row: usize, color: [u8; 4], step: f32) {
    let (s, c) = libm::sincosf(turn);
    for (i, side) in [Vec3::new(c, 0.0, s), Vec3::new(-s, 0.0, c)].into_iter().enumerate() {
        let (side_, up, more) = (side * half, Vec3::Y * high, i as f32 * step);
        let uv = |x: f32, y: f32| Vec2::new(x + more, row as f32 + y);
        // Just inside the picture, so that rounding never reaches the next.
        b.quad_with([Vec3::new(-side.z, 0.0, side.x); 4], [foot - side_, foot + side_, foot + side_ + up, foot - side_ + up], [uv(from + 0.002, 0.002), uv(to - 0.002, 0.002), uv(to - 0.002, 0.998), uv(from + 0.002, 0.998)], color, [1.0; 4]);
    }
}
/// The color of a card: how light it is, up to 1.25, and in blue whether it keeps its leaves in winter. Green runs from 0 to 1
/// along a card with a piece of a grove, so that its ends can be rounded, and stays in the middle for a single tree.
fn tinted(tone: f32, pointed: bool, evergreen: bool) -> [u8; 4] {
    [byte(tone * 0.8), 128, 255 * evergreen as u8, byte(if pointed { kind::FAR_POINTED } else { kind::FAR_ROUND })]
}
/// A single tree as two cards with its picture, for the farther ones among those that are placed one by one.
fn picture(t: &crate::recipe::Tree, kind: usize, shape: usize, dress: Dress) -> Mesh {
    let mut b = Build::default();
    if dress != Dress::Branches {
        let view = (shape % 2 * 2) as f32;
        cards(&mut b, Vec3::Y * -0.1, 0.0, t.width * 0.5 * AROUND.x, t.height * AROUND.y, (view, view + 1.0), kind, tinted(1.0, t.pointed, t.evergreen), 1.0);
    }
    Mesh::new(b.v, b.idx)
}
/// Woods so far away that no tree is seen alone: a card for many of them, wherever the ground knows of woods.
fn groves(land: &Land, k: Key, corner: DVec2) -> Woods {
    let apart = k.0 as f32 * 0.018 + 6.0;
    let many = (k.0 as f32 / apart).ceil() as i32;
    let apart = k.0 as f32 / many as f32;
    let s = land.surface(corner, k.0 as f64 / 64.0, 65, For::Sight);
    let trees = &land.recipe.trees;
    let mut b = Build::default();
    for i in 0..many * many {
        let (x, z) = (i % many, i / many);
        let mut rng = Rng::new(land.seed ^ 311, (k.1 * many + x) as i64, (k.2 * many + z) as i64);
        let q = Vec2::new(x as f32 + rng.range(0.05, 0.95), z as f32 + rng.range(0.05, 0.95)) * apart;
        let at = corner + q.as_dvec2();
        let woods = s.value(&s.woods, at);
        // Where fields meet and in meadows stand rows and single groups.
        let open = if s.value(&s.hedge, at).abs() < apart * 0.2 && s.value(&s.crop, at) > 0.0 { 0.3 } else if s.value(&s.crop, at) > 0.0 { 0.0 } else { 0.07 };
        let y = s.value(&s.height, at);
        if rng.f() > (woods * 1.15).max(open) || y < 0.8 || s.value(&s.paved, at) > 0.3 || s.value(&s.river, at) < 12.0 {
            continue;
        }
        let m = crate::relief::mix(&land.recipe, land.seed, at);
        let band = &land.recipe.bands[if rng.f() < m.2 { m.1 } else { m.0 }];
        if y > band.treeline + 40.0 {
            continue;
        }
        let total: f32 = band.trees.iter().map(|t| t.1).sum();
        let pointed: f32 = band.trees.iter().filter(|t| trees[land.recipe.tree(&t.0)].pointed).map(|t| t.1).sum();
        if total <= 0.0 {
            continue;
        }
        let dark = rng.f() * 0.4 + crate::noise::noise(land.seed ^ 302, at.x / 130.0, at.y / 130.0) * 0.3 + 0.45 < pointed / total;
        let dense = woods > 0.35;
        let (high, wide) = (GROVE * rng.range(0.75, 1.1), if dense { apart * rng.range(1.5, 2.1) } else { apart.min(30.0) * rng.range(0.5, 0.9) });
        let from = rng.range(0.0, 4.0);
        let tone = rng.range(0.78, 1.1);
        let color = tinted(tone, dark, dark);
        cards(&mut b, Vec3::new(q.x, y - 1.0, q.y), rng.range(0.0, 3.2), wide / 2.0, high, (from, from + wide / GROVE), trees.len() + !dark as usize, color, 1.7);
        let ends = b.v.len() - 8;
        for (i, v) in b.v[ends..].iter_mut().enumerate() {
            v.color[1] = if matches!(i % 4, 1 | 2) { 255 } else { 0 };
        }
    }
    Woods { all: b.done(), single: vec![] }
}

fn woods(land: &Land, felled: &BTreeSet<i64>, mown: &[crate::draw::Mown], k: Key) -> Woods {
    let corner = DVec2::new(k.1 as f64, k.2 as f64) * k.0 as f64;
    if k.0 > TREES {
        return groves(land, k, corner);
    }
    let mut found: Vec<TreeAt> = vec![];
    let chunks = (k.0 / CHUNK).max(1);
    let first = [k.1, k.2].map(|i| (i * k.0).div_euclid(CHUNK));
    for c in 0..chunks * chunks {
        let c = (first[0] + c % chunks, first[1] + c / chunks);
        let at = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        // The same trees as the ground knows them, at a coarser look.
        let step = (k.0 as f64 / 64.0).max(2.0);
        let s = land.surface(at, step, (CHUNK as f64 / step) as usize + 1, For::Sight);
        found.extend(land.trees(c, &s).into_iter().filter(|t| {
            let q = t.at - corner;
            q.x >= 0.0 && q.y >= 0.0 && q.x < k.0 as f64 && q.y < k.0 as f64 && !felled.contains(&t.id)
        }));
    }
    if k.0 <= TREES_NEAR {
        let single = found.iter().map(|t| {
            // Where firs stand close, each has lost its lower branches for want of light. At the edge of a wood, and where it
            // stands alone, it is green to the ground.
            let kind = &land.recipe.trees[t.kind];
            let bare = if crate::floor::is_conifer(kind) {
                let near = found.iter().filter(|o| o.at.distance_squared(t.at) < 100.0).count() as f32 - 1.0;
                kind.height * smoothstep(2.0, 6.0, near) * (0.24 + (t.id * 31 % 101) as f32 / 101.0 * 0.2)
            } else { 0.0 };
            let tone = 0.85 + (t.id * 7919 % 97) as f32 / 97.0 * 0.15;
            (t.kind * SHAPES + (t.id % SHAPES as i64) as usize, Placed { position: Vec3::new(t.at.x as f32, t.y, t.at.y as f32), yaw: t.turn.to_radians(), scale: t.size, color: Vec4::new(tone, 1.0, tone * 0.95, 1.0), custom: [0.0, bare, 0.0, (t.id % 1000) as f32 / 1000.0], id: 0, look: 0, pose_age: f32::INFINITY, feeling: Default::default() })
        }).collect();
        let mut b = Build::default();
        let s = land.surface(corner - 2.0, k.0 as f64 / 32.0, 35, For::Sight);
        bushes(land, &s, corner, k.0 as f64, k.0 == LEAF, mown, &mut b);
        young(land, &s, corner, k.0 as f64, k.0 == LEAF, mown, &found, &mut b);
        return Woods { all: b.done(), single };
    }
    let mut b = Build::default();
    let thin = if k.0 > TREES / 2 { 2 } else { 1 };
    for t in found.iter().filter(|t| (t.id ^ t.id >> 8) % thin == 0) {
        let r = &land.recipe.trees[t.kind];
        let tone = 0.8 + (t.id * 7919 % 97) as f32 / 97.0 * 0.4;
        let color = tinted(tone, r.pointed, r.evergreen);
        let p = Vec3::new((t.at.x - corner.x) as f32, t.y - 0.1, (t.at.y - corner.y) as f32);
        let grow = t.size * if thin > 1 { 1.2 } else { 1.0 };
        let view = (t.id % 2 * 2) as f32;
        cards(&mut b, p, t.turn.to_radians(), r.width * 0.5 * AROUND.x * grow, r.height * AROUND.y * grow, (view, view + 1.0), t.kind, color, 1.0);
    }
    Woods { all: b.done(), single: vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Recipe;
    use mote_crowd::{STEP, TILE};

    const SMALL: &str = r##"{"size": 8000, "bands": [{"name": "hills", "at": 0.5, "height": 300, "relief": 150, "woods": 0.5, "trees": [["spruce", 1], ["beech", 1]], "names": ["Upper"]}],
        "houses": [{"name": "hut", "width": 9, "depth": 7, "height": 4}], "trees": [{"name": "spruce", "height": 15, "width": 5, "pointed": true, "evergreen": true, "color": "#2f4a2e"}, {"name": "beech", "height": 14, "width": 8, "color": "#4a6a2f"}],
        "places": [{"kind": "village", "count": 8, "layout": "along", "radius": 130, "people": 150, "apart": 900, "houses": [["hut", 1]]}]}"##;

    /// A mark on low plants leaves their height alone, which the wind needs, and their simpler levels.
    #[test]
    fn a_mark_does_not_shrink_plants() {
        let mut v = vec![vertex(Vec3::ONE, Vec3::Y, Vec2::ZERO, [0; 4]); 2];
        v[1].shade = [255, 30, 128, 128];
        let mut m = Mesh::new(v, vec![0, 1, 1]);
        m.chunks = vec![mote_model::Chunk { indices: vec![0, 1, 1], levels: vec![].into() }];
        let mut m = Arc::new(m);
        let marks: Marks = Arc::new((-2..3).flat_map(|x| (-2..3).map(move |z| ((x, z), 255))).collect());
        write_marks(&mut m, (LEAF, 0, 0), &marks);
        assert_eq!((m.vertices[0].shade[1], m.vertices[0].tangent[3]), (0, 1.0));
        assert_eq!((m.vertices[1].shade[1], m.vertices[1].tangent[3]), (30, 2.0));
        assert_eq!(m.chunks.len(), 1);
    }

    /// Whoever walks on a road stands on it as it is drawn, also where wheels have worn it down.
    #[test]
    fn feet_stand_on_the_worn_road() {
        let land = Land::new(Recipe::parse(SMALL).unwrap(), 7);
        let village = land.network.sites[0].at;
        let chunk = (village / CHUNK as f64).floor();
        let corner = chunk * CHUNK as f64;
        let c = (chunk.x as i32, chunk.y as i32);
        let bare = land.walked(c);
        let feet = land.tiles(c, &bare, None);
        let across = (TILE / STEP) as usize;
        let none = BTreeSet::new();
        let size = CELLS as i32;
        let house = |p: DVec2| land.houses.iter().map(|h| h.distance(p)).fold(f32::MAX, f32::min);
        let (mut worn, mut off, mut indoors) = (0, 0.0f32, 0);
        for i in 0..(CHUNK / size).pow(2) {
            let k = (size, c.0 * CHUNK / size + i % (CHUNK / size), c.1 * CHUNK / size + i / (CHUNK / size));
            let drawn = tile(&land, k, Gone { hidden: &none, down: &none }, &[], &BTreeMap::new()).ground;
            let n = CELLS + 1;
            // The points inside squares cut finer; at the sides of the tile there are walls below the ground.
            for v in &drawn.vertices[n * n..] {
                let [x, y, z] = v.position;
                let at = DVec2::new(k.1 as f64, k.2 as f64) * size as f64 + DVec2::new(x as f64, z as f64);
                let inside = |v: f32| v > 0.5 && v < size as f32 - 0.5 && v % STEP as f32 == 0.0;
                if !inside(x) || !inside(z) {
                    continue;
                }
                let q = at - corner;
                let t = (q / TILE as f64).floor();
                let g = &feet[t.x as usize + t.y as usize * (CHUNK / TILE) as usize].1;
                let r = (q - t * TILE as f64) / STEP as f64;
                assert!(r.x < across as f64 && r.y < across as f64);
                let h = g.heights[r.x as usize + r.y as usize * mote_crowd::HEIGHTS];
                if house(at) < 0.5 {
                    // A floor stays as high as it was, however near the road is.
                    assert_eq!(h, bare.height[q.x as usize / STEP as usize + q.y as usize / STEP as usize * bare.n]);
                    indoors += 1;
                    continue;
                }
                worn += (land.ways(at - 1.0, at + 1.0, true).at(at).map_or(0.0, |s| s.rise) < -0.1) as usize;
                off = off.max((h - y).abs());
            }
        }
        assert!(worn > 20 && indoors > 0, "only {worn} points on worn roads, {indoors} in houses beside them");
        assert!(off < 0.03, "feet are {off} m off the ground");
    }

    /// Nothing of the walls under a tile's sides stands up out of the ground where a road has worn it down.
    #[test]
    fn skirts_stay_under_worn_ground() {
        let n = CELLS + 1;
        let flat = |x: f32, y: f32, z: f32| vertex(Vec3::new(x, y, z), Vec3::Y, Vec2::ZERO, [0; 4]);
        let mut v: Vec<Vertex> = (0..n * n).map(|i| flat((i % n) as f32, 0.0, (i / n) as f32)).collect();
        // The first square is cut finer and worn down in the middle of its sides.
        let row = PARTS + 1;
        let first = v.len() as u32;
        v.extend((0..row * row).map(|i| { let (x, z) = (i % row, i / row); flat(x as f32 / PARTS as f32, if x % PARTS == 0 && z % PARTS == 0 { 0.0 } else { -0.17 }, z as f32 / PARTS as f32) }));
        let ground = v.len();
        let mut idx = vec![];
        skirts(&mut v, &mut idx, &[((0, 0), first)].into(), 2.0);
        for t in idx.chunks(3) {
            for &a in t.iter().filter(|a| (**a as usize) < ground) {
                let p = v[a as usize].position;
                assert!(!(p[0] > 0.0 && p[0] < 1.0 && p[2] == 0.0 || p[2] > 0.0 && p[2] < 1.0 && p[0] == 0.0) || p[1] < -0.1, "{p:?}");
            }
        }
        // Along the worn sides there is a piece of wall for every part.
        assert_eq!(idx.len(), (CELLS * 4 + 2 * (PARTS - 1)) * 6);
    }

    /// Marks flow from square to square, reach what is drawn already and what is made later alike, and can be taken back.
    #[test]
    fn marks_reach_ground_and_trees() {
        let land = Arc::new(Land::new(crate::recipe::Recipe::parse(SMALL).unwrap(), 7));
        let middle = DVec2::new(1000.0, 1000.0);
        let mut view = View::default();
        let mut out = vec![];
        let eye = Vec3::new(1000.0, land.height(middle) + 60.0, 1000.0);
        let ground = |view: &mut View, out: &mut Vec<Made>| {
            out.clear();
            view.draw(&land, &BTreeSet::new(), &BTreeSet::new(), "ground", 1.0, 1.0, eye, out);
            out.iter().flat_map(|m| m.mesh.downcast_ref::<Mesh>().unwrap().vertices.clone()).filter(|v| v.shade[1] < 255).count()
        };
        assert_eq!(ground(&mut view, &mut out), 0);
        view.mark([(middle, 1.0)]);
        assert!(ground(&mut view, &mut out) > 100);
        let c = (middle / MARK).floor() * MARK;
        assert_eq!(view.marked(c + MARK / 2.0), 1.0);
        assert_eq!(view.marked(c + DVec2::new(0.0, MARK / 2.0)), 0.5);
        assert_eq!(view.marked(c + DVec2::new(-MARK, MARK / 2.0)), 0.0);
        let mut other = View::default();
        other.mark([(middle, 1.0)]);
        assert_eq!(ground(&mut other, &mut vec![]), ground(&mut view, &mut out));
        view.mark([(middle, 0.0)]);
        assert_eq!(ground(&mut view, &mut out), 0);
    }

    /// A house that came down is lower than it was, and stands again when it is said to.
    #[test]
    fn copses_add_trees_and_move_nothing() {
        let trees = |l: &Land| {
            let mut all = vec![];
            for z in -6..6 {
                for x in -6..6 {
                    let o = DVec2::new(x as f64, z as f64) * CHUNK as f64;
                    all.extend(l.trees((x, z), &l.surface(o, 4.0, CHUNK as usize / 4 + 1, For::Sight)));
                }
            }
            all
        };
        let bare = Land::new(Recipe::parse(SMALL).unwrap(), 3);
        let with = Land::new(Recipe::parse(&SMALL.replacen(r#""size": 8000,"#, r#""size": 8000, "copses": {},"#, 1)).unwrap(), 3);
        assert_eq!(bare.houses.len(), with.houses.len());
        assert!(bare.houses.iter().zip(&with.houses).all(|(a, b)| a.at == b.at));
        let (before, after) = (trees(&bare), trees(&with));
        assert!(after.len() > before.len() + before.len() / 50, "{} {}", before.len(), after.len());
        assert!(after.iter().all(|t| with.houses.iter().all(|h| h.distance(t.at) >= 2.5)));
    }
    #[test]
    fn a_fallen_house_is_low() {
        let land = Land::new(crate::recipe::Recipe::parse(SMALL).unwrap(), 7);
        let h = &land.houses[0];
        let k = (64, (h.at.x / 64.0).floor() as i32, (h.at.y / 64.0).floor() as i32);
        let corner = DVec2::new(k.1 as f64, k.2 as f64) * 64.0;
        let (none, down) = (BTreeSet::new(), BTreeSet::from([0u32]));
        let top = |down: &BTreeSet<u32>| {
            let mesh = houses(&land, k, corner, Gone { hidden: &none, down }, false).expect("a house");
            let q = h.at - corner;
            mesh.vertices.iter().filter(|v| (DVec2::new(v.position[0] as f64, v.position[2] as f64) - q).abs().cmple(h.half + 0.1).all()).map(|v| v.position[1] - h.y).fold(0.0, f32::max)
        };
        assert!(top(&none) > 5.0 && top(&down) < 4.0 && top(&down) > 1.0, "{} {}", top(&none), top(&down));
    }

    /// Far woods stand where the ground knows of woods, on cards that name a picture that exists.
    #[test]
    fn far_groves_stand_in_the_woods() {
        let land = Land::new(crate::recipe::Recipe::parse(SMALL).unwrap(), 7);
        let (k, none) = ((1024, 0, 0), BTreeSet::new());
        let mesh = woods(&land, &none, &[], k).all.expect("a wood somewhere");
        let (mut dense, mut kinds) = (0, BTreeSet::new());
        let cards = mesh.vertices.chunks(8);
        let many = cards.len();
        for v in cards {
            let foot = (Vec3::from(v[0].position) + Vec3::from(v[1].position)) / 2.0;
            let at = DVec2::new(foot.x as f64, foot.z as f64);
            dense += (land.surface(at, 1.0, 1, For::Sight).woods[0] > 0.2) as usize;
            kinds.insert(v[0].uv[1] as usize);
            assert!(v.iter().all(|v| v.normal[1] == 0.0 && v.uv[1] > 2.0 && v.uv[1] < 4.0));
            assert_eq!(v[0].color[2] == 255, v[0].uv[1] < 3.0, "needles stay in winter");
        }
        assert!(dense * 10 > many * 7, "{dense} of {many} stand in woods");
        assert_eq!(kinds.len(), 2);
        // Single trees, nearer, have the rows of their kinds.
        let mesh = woods(&land, &none, &[], (512, 0, 0)).all.expect("trees");
        assert!(mesh.vertices.iter().filter(|v| v.normal[1] == 0.0 && v.color[3] > 180).all(|v| v.uv[1] < 2.0));
    }
}
