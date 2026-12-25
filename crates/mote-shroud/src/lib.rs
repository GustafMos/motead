//! Fog of war. Each side sees what its people see, keeps what it has seen, and may remember places that it has not
//! seen in this game. A `Shroud3D` node lays that over the picture; `shroud.*` tells it and asks. See `docs/SHROUD.md`.

#![forbid(unsafe_code)]

mod layer;
mod sight;

pub use layer::{Bodies, Body, Eye, Layer, Seen, Shape};
pub use sight::see;

use mote_core::draw::Shrouded;
use mote_core::glam::{DVec2, Vec3, Vec3Swizzles};
use mote_core::nodes::Shroud3D;
use mote_core::sig::bind;
use mote_core::world::{Args, CallResult, GlobalDef, Phase};
use mote_core::{Module, NodeId, Value, World};
use mote_crowd::{Cell, Crowd};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Metres along the side of a cell.
pub const CELL: f64 = 2.0;
/// Cells along the side of the part that is drawn, and how far that moves at once.
const SIZE: i32 = 320;
const STEP: i32 = 16;

pub static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "shroud.look", sig: "(side: Int, eyes: List, spots: List = [])", doc: "Who of a side looks around now, a few times a second. Each eye is `[x, z, radius]` or `[x, z, radius, far]`: walls of the crowd's ground end the view, and up to `far` metres one makes out the land but not who is on it. Each spot is `[x, z, radius]`: in sight for another reason, walls or not. All of it counts as seen from then on." },
    GlobalDef { name: "shroud.set_bodies", sig: "(bodies: List)", doc: "Things that are seen as a whole as soon as a part of them is, such as houses: `[x, z, width, depth]` each. Replaces those from before." },
    GlobalDef { name: "shroud.mark", sig: "(side: Int, point: Vec3, radius: Float)", doc: "A side knows a place as if it had been there: from a map, or from a tower." },
    GlobalDef { name: "shroud.remember", sig: "(side: Int, name: Str, shapes: List)", doc: "Places a side remembers without having seen them in this game. Each shape is a box `[x, z, width, depth, strength]` or a disc that fades outwards `[x, z, radius, strength]`; strength is 0 to 1. The same name replaces what was there. For the picture only: not saved, so tell it again after loading." },
    GlobalDef { name: "shroud.forget", sig: "(side: Int, name: Str = \"\")", doc: "Take a memory away again; without a name all of a side." },
    GlobalDef { name: "shroud.state", sig: "(side: Int, point: Vec3) -> Int", doc: "3 in sight, 2 seen before, 1 only remembered, 0 unknown. Remembering belongs to the picture of one computer, so in a shared game ask only whether it is 2 or more." },
    GlobalDef { name: "shroud.states", sig: "(side: Int, points: List) -> List", doc: "The same for many points at once." },
    GlobalDef { name: "shroud.sheet", sig: "(side: Int, corner: Vec3, metres: Float, cells: Int) -> List", doc: "A square of the land as rows of characters, `0` to `3` as in `state`, for maps." },
    GlobalDef { name: "shroud.share", sig: "(from: Int, to: Int)", doc: "`to` learns all that `from` has seen." },
    GlobalDef { name: "shroud.clear", sig: "(side: Int = -1)", doc: "Forget everything of a side, or of all." },
];

/// What the picture shows, moving calmly to what is true.
struct Shown {
    side: i64,
    corner: (i32, i32),
    /// In sight, seen, remembered, 0 to 255, and a byte that is free.
    now: Arc<Vec<u8>>,
    want: Vec<u8>,
    version: u64,
    settled: bool,
}

#[derive(Default)]
pub struct Shroud {
    layers: BTreeMap<i64, Layer>,
    bodies: Bodies,
    shown: Option<Shown>,
    dirty: bool,
    versions: u64,
    wait: f64,
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_list().iter().map(|n| n.as_f32() as f64).collect()
}
fn finite(func: &str, n: Vec<f64>, least: usize, form: &str) -> Result<Vec<f64>, String> {
    if n.len() >= least && n.iter().all(|x| x.is_finite()) { Ok(n) } else { Err(format!("{func}: expected {form}, got {n:?}")) }
}
fn cell(p: DVec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

impl Shroud {
    pub fn new() -> Shroud {
        Shroud::default()
    }
    fn state(&self, side: i64, c: (i32, i32)) -> i64 {
        let Some(l) = self.layers.get(&side) else { return 0 };
        if l.now.get(c) > 100 { 3 } else if l.seen.get(c) { 2 } else if l.remembered.get(c) > 50 { 1 } else { 0 }
    }
    fn call(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        let def = GLOBALS.iter().find(|g| g.name == func).ok_or("unknown global")?;
        let a = bind(func, def.sig, args)?;
        let flat = |v: &Value| v.as_vec3().xz().as_dvec2();
        self.dirty |= !matches!(func, "shroud.state" | "shroud.states" | "shroud.sheet");
        match func {
            "shroud.look" => {
                let mut eyes = vec![];
                for e in a[1].as_list() {
                    let n = finite(func, numbers(e), 3, "[x, z, radius]")?;
                    let metres = |x: f64| x.clamp(0.0, 400.0) as i32;
                    eyes.push(Eye { at: Cell::at(DVec2::new(n[0], n[1])), radius: metres(n[2]), far: n.get(3).map_or(0, |x| metres(*x)) });
                }
                let mut spots = vec![];
                for s in a[2].as_list() {
                    let n = finite(func, numbers(s), 3, "[x, z, radius]")?;
                    spots.push((DVec2::new(n[0], n[1]), n[2].clamp(0.0, 400.0)));
                }
                let layer = self.layers.entry(a[0].as_i64()).or_default();
                w.with_module::<Crowd, _>(|_, crowd| layer.look(&crowd.grid, &self.bodies, &eyes, &spots)).ok_or_else(|| format!("{func} needs the crowd module"))?;
            }
            "shroud.set_bodies" => {
                let mut list = vec![];
                for b in a[0].as_list() {
                    let n = finite(func, numbers(b), 4, "[x, z, width, depth]")?;
                    list.push(Body { at: [n[0], n[1]], half: [n[2].clamp(0.0, 400.0) / 2.0, n[3].clamp(0.0, 400.0) / 2.0] });
                }
                self.bodies = Bodies::new(list);
            }
            "shroud.mark" => self.layers.entry(a[0].as_i64()).or_default().mark(flat(&a[1]), (a[2].as_f32() as f64).clamp(0.0, 2000.0)),
            "shroud.remember" => {
                let mut shapes = vec![];
                for s in a[2].as_list() {
                    let n = finite(func, numbers(s), 4, "[x, z, width, depth, strength] or [x, z, radius, strength]")?;
                    let round = n.len() == 4;
                    let half = if round { [n[2].clamp(0.0, 2000.0); 2] } else { [n[2].clamp(0.0, 2000.0) / 2.0, n[3].clamp(0.0, 2000.0) / 2.0] };
                    shapes.push(Shape { body: Body { at: [n[0], n[1]], half }, round, strength: n[n.len() - 1] as f32 });
                }
                let l = self.layers.entry(a[0].as_i64()).or_default();
                l.memories.insert(a[1].as_str().to_string(), shapes);
                l.recall();
            }
            "shroud.forget" => {
                if let Some(l) = self.layers.get_mut(&a[0].as_i64()) {
                    if a[1].as_str().is_empty() { l.memories.clear() } else { l.memories.remove(a[1].as_str()); }
                    l.recall();
                }
            }
            "shroud.state" => return Ok(self.state(a[0].as_i64(), cell(flat(&a[1]))).into()),
            "shroud.states" => return Ok(a[1].as_list().iter().map(|p| self.state(a[0].as_i64(), cell(flat(p))).into()).collect::<Vec<Value>>().into()),
            "shroud.sheet" => {
                let (corner, many) = (flat(&a[1]), a[3].as_i64().clamp(1, 1024));
                let step = a[2].as_f32() as f64 / many as f64;
                let row = |z: i64| (0..many).map(|x| (b'0' + self.state(a[0].as_i64(), cell(corner + DVec2::new(x as f64 + 0.5, z as f64 + 0.5) * step)) as u8) as char).collect::<String>();
                return Ok((0..many).map(|z| row(z).as_str().into()).collect::<Vec<Value>>().into());
            }
            "shroud.share" => {
                if let Some(seen) = self.layers.get(&a[0].as_i64()).map(|l| l.seen.clone()) {
                    self.layers.entry(a[1].as_i64()).or_default().seen.add(&seen);
                }
            }
            "shroud.clear" => match a[0].as_i64() {
                -1 => self.layers.clear(),
                side => drop(self.layers.remove(&side)),
            },
            _ => return Err(format!("{func} is not implemented")),
        }
        Ok(Value::Nil)
    }

    /// What should be on the picture around a place.
    fn wanted(&self, side: i64, corner: (i32, i32)) -> Vec<u8> {
        let mut out = vec![0; (SIZE * SIZE * 4) as usize];
        let Some(l) = self.layers.get(&side) else { return out };
        for (i, o) in out.chunks_exact_mut(4).enumerate() {
            let c = (corner.0 + i as i32 % SIZE, corner.1 + i as i32 / SIZE);
            let seen = l.seen.get(c);
            o[0] = if seen { l.now.get(c) } else { 0 };
            o[1] = seen as u8 * 255;
            o[2] = l.remembered.get(c);
        }
        out
    }
    fn draw(&mut self, side: i64, at: Vec3, dt: f64) {
        let corner = |x: f32| ((x as f64 / CELL / STEP as f64).round() as i32) * STEP - SIZE / 2;
        let corner = (corner(at.x), corner(at.z));
        let same = self.shown.as_ref().is_some_and(|s| s.side == side && s.corner == corner);
        if self.dirty || !same {
            self.dirty = false;
            let want = self.wanted(side, corner);
            match self.shown.as_mut().filter(|s| s.side == side) {
                Some(s) => {
                    if !same {
                        // What was on the picture keeps its state, and what comes in from the side is as it is.
                        let mut moved = want.clone();
                        for (i, o) in moved.chunks_exact_mut(4).enumerate() {
                            let (x, z) = (corner.0 + i as i32 % SIZE - s.corner.0, corner.1 + i as i32 / SIZE - s.corner.1);
                            if (0..SIZE).contains(&x) && (0..SIZE).contains(&z) {
                                let k = ((x + z * SIZE) * 4) as usize;
                                o.copy_from_slice(&s.now[k..k + 4]);
                            }
                        }
                        self.versions += 1;
                        (s.now, s.corner, s.version) = (Arc::new(moved), corner, self.versions);
                    }
                    s.settled = *s.now == want;
                    s.want = want;
                }
                None => {
                    self.versions += 1;
                    self.shown = Some(Shown { side, corner, now: Arc::new(want.clone()), want, version: self.versions, settled: true });
                }
            }
        }
        self.wait += dt;
        let Some(s) = self.shown.as_mut().filter(|s| !s.settled) else { return };
        if self.wait < 0.03 {
            return;
        }
        // Light comes quickly and goes slowly.
        let (up, down) = ((self.wait * 260.0).min(255.0) as u8, (self.wait * 120.0).min(255.0) as u8);
        self.wait = 0.0;
        let mut settled = true;
        for (n, w) in Arc::make_mut(&mut s.now).iter_mut().zip(&s.want) {
            let to = if *n < *w { n.saturating_add(up).min(*w) } else { n.saturating_sub(down).max(*w) };
            settled &= to == *w;
            *n = to;
        }
        self.versions += 1;
        (s.settled, s.version) = (settled, self.versions);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    seen: Vec<(i64, Seen)>,
    bodies: Vec<Body>,
}

impl Module for Shroud {
    fn name(&self) -> &'static str {
        "shroud"
    }
    fn tick(&mut self, w: &mut World, phase: Phase, dt: f64) {
        if phase != Phase::Late || w.unseen {
            return;
        }
        if let Some(id) = w.of_type(Shroud3D::ID).into_iter().next() {
            let (side, at) = (w.node(id).i64(Shroud3D::side), w.node(id).v(mote_core::nodes::Node3D::position).as_vec3());
            self.draw(side, at, dt);
        }
    }
    fn shrouded(&self, w: &World, node: NodeId) -> Option<Shrouded> {
        let s = self.shown.as_ref().filter(|s| s.side == w.node(node).i64(Shroud3D::side))?;
        Some(Shrouded { corner: Vec3::new((s.corner.0 as f64 * CELL) as f32, 0.0, (s.corner.1 as f64 * CELL) as f32), cell: CELL as f32, size: SIZE as u32, cells: s.now.clone(), version: s.version })
    }
    fn globals(&self) -> &'static [GlobalDef] {
        GLOBALS
    }
    fn global(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        self.call(w, func, args)
    }
    fn shared(&self) -> bool {
        true
    }
    fn save(&self) -> Vec<u8> {
        if self.layers.is_empty() && self.bodies.list.is_empty() {
            return vec![];
        }
        let seen = self.layers.iter().filter(|(_, l)| l.seen != Seen::default()).map(|(s, l)| (*s, l.seen.clone())).collect();
        bincode::serialize(&Saved { seen, bodies: self.bodies.list.clone() }).expect("plain data")
    }
    fn load(&mut self, _w: &World, data: &[u8]) -> Result<(), String> {
        // Memories were told by a script that still knows them; going back in time keeps them.
        let mut memories: BTreeMap<i64, Layer> = std::mem::take(&mut self.layers);
        let mut saved = Saved { seen: vec![], bodies: vec![] };
        if !data.is_empty() {
            saved = bincode::deserialize(data).map_err(|_| "damaged shroud snapshot".to_string())?;
        }
        self.bodies = Bodies::new(saved.bodies);
        self.layers = saved.seen.into_iter().map(|(s, seen)| (s, Layer { seen, ..Default::default() })).collect();
        for (side, l) in std::mem::take(&mut memories) {
            let new = self.layers.entry(side).or_default();
            (new.memories, new.remembered) = (l.memories, l.remembered);
        }
        (self.shown, self.dirty) = (None, true);
        Ok(())
    }
    fn reset(&mut self, _w: &World) {
        *self = Shroud { versions: self.versions, ..Shroud::new() };
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
