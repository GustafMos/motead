//! Wave function collapse. A tile set says which sides fit; the solver fills any shape of cells with it, and
//! tells what may stand in one cell beside what is there. The same question gives the same answer on every
//! system: the seed comes from the caller. See `docs/COLLAPSE.md`.

mod net;
mod set;
mod solve;

pub use net::Net;
pub use set::{opposite, At, Set, Tile, STEPS};
pub use solve::{Ask, Choice, Placed, Stuck};

use mote_core::glam::Vec3;
use mote_core::sig::bind;
use mote_core::world::{Args, CallResult, GlobalDef};
use mote_core::{Module, Value, World};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

pub static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "collapse.solve", sig: "(tiles: Str, cells: List, given: List = [], seed: Int = 0, limits: List = [], counts: List = []) -> Map", doc: "Fill cells with tiles whose sides fit, see COLLAPSE.md. `cells` are whole Vec3 in any shape. `given` are maps with cell, tile, turn: tiles that stay, inside or around. `limits` are maps with cell and tiles (names or tags; `wall@1` is one turn, `!wall` excludes). `counts` are maps with tile, least, most. Returns `placed` (maps with cell, tile, turn), or `stuck` (a cell) and `why`." },
    GlobalDef { name: "collapse.options", sig: "(tiles: Str, cell: Vec3, given: List = [], cells: List = [], limits: List = [], counts: List = []) -> List", doc: "What may stand in one cell beside `given`, likeliest first, as maps with tile, turn, weight. With `cells` only what still lets all of those be filled." },
    GlobalDef { name: "collapse.tiles", sig: "(tiles: Str) -> List", doc: "The tiles of a set as maps: name, model, scene, tags, weight, turns, cell (its size in metres)." },
];

/// Holds the tile sets that were read, and nothing that belongs to a saved game.
#[derive(Default)]
pub struct Collapse {
    sets: HashMap<String, (Arc<[u8]>, Rc<Set>)>,
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    items.into_iter().collect::<Vec<_>>().into()
}
fn map<const N: usize>(items: [(&str, Value); N]) -> Value {
    items.into_iter().map(|(k, v)| (k.to_string(), v)).collect::<BTreeMap<_, _>>().into()
}
fn cell(v: &Value) -> At {
    let v = v.as_vec3();
    [v.x, v.y, v.z].map(|x| (x + 0.5).floor() as i32)
}
fn point(at: At) -> Value {
    Vec3::new(at[0] as f32, at[1] as f32, at[2] as f32).into()
}

impl Collapse {
    pub fn new() -> Self {
        Self::default()
    }
    fn set(&mut self, w: &World, path: &str) -> Result<Rc<Set>, String> {
        let data = w.assets.read(path).ok_or_else(|| format!("there is no file {path:?}"))?;
        if let Some((old, set)) = self.sets.get(path) {
            if Arc::ptr_eq(old, &data) || **old == *data {
                return Ok(set.clone());
            }
        }
        let text = std::str::from_utf8(&data).map_err(|_| format!("{path}: not UTF-8 text"))?;
        let set = Rc::new(Set::parse(text).map_err(|e| format!("{path}: {e}"))?);
        self.sets.insert(path.to_string(), (data, set.clone()));
        Ok(set)
    }
}

fn ask(func: &str, cells: &Value, given: &Value, limits: &Value, counts: &Value) -> Result<Ask, String> {
    let has = |v: &Value, keys: &[&str], what: &str| match keys.iter().find(|k| matches!(v.field(k), Value::Nil)) {
        Some(k) => Err(format!("{func}: each of `{what}` needs `{k}`")),
        None => Ok(()),
    };
    let mut out = Ask { cells: cells.as_list().iter().map(cell).collect(), ..Ask::default() };
    for g in given.as_list() {
        has(g, &["cell", "tile"], "given")?;
        out.given.push(Placed { at: cell(g.field("cell")), tile: g.field("tile").as_str().to_string(), turn: g.field("turn").as_i64().rem_euclid(4) as u8 });
    }
    for l in limits.as_list() {
        has(l, &["cell", "tiles"], "limits")?;
        out.limits.push((cell(l.field("cell")), l.field("tiles").as_list().iter().map(|t| t.as_str().to_string()).collect()));
    }
    for c in counts.as_list() {
        has(c, &["tile"], "counts")?;
        let most = if matches!(c.field("most"), Value::Nil) { u32::MAX } else { c.field("most").as_i64().max(0) as u32 };
        out.counts.push((c.field("tile").as_str().to_string(), c.field("least").as_i64().max(0) as u32, most));
    }
    Ok(out)
}

impl Module for Collapse {
    fn name(&self) -> &'static str {
        "collapse"
    }
    fn globals(&self) -> &'static [GlobalDef] {
        GLOBALS
    }
    fn global(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        let def = GLOBALS.iter().find(|g| g.name == func).ok_or("unknown global")?;
        let a = bind(func, def.sig, args)?;
        let set = self.set(w, a[0].as_str())?;
        Ok(match func {
            "collapse.solve" => {
                let mut ask = ask(func, &a[1], &a[2], &a[4], &a[5])?;
                ask.seed = a[3].as_i64() as u64;
                match set.solve(&ask) {
                    Ok(placed) => map([("placed", list(placed.into_iter().map(|p| map([("cell", point(p.at)), ("tile", p.tile.into()), ("turn", (p.turn as i64).into())]))))]),
                    Err(s) => map([("stuck", point(s.at)), ("why", s.why.into())]),
                }
            }
            "collapse.options" => {
                let ask = ask(func, &a[3], &a[2], &a[4], &a[5])?;
                let found = set.options(cell(&a[1]), &ask).map_err(|s| format!("{func}: {}", s.why))?;
                list(found.into_iter().map(|c| map([("tile", c.tile.into()), ("turn", (c.turn as i64).into()), ("weight", c.weight.into())])))
            }
            _ => list(set.tiles.iter().enumerate().map(|(i, (name, t))| {
                map([
                    ("name", name.into()),
                    ("model", (&t.model).into()),
                    ("scene", (&t.scene).into()),
                    ("tags", list(t.tags.iter().map(Value::from))),
                    ("weight", t.weight.into()),
                    ("turns", list(set.turns(i).map(|t| Value::from(t as i64)))),
                    ("cell", Vec3::from(set.cell).into()),
                ])
            })),
        })
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
