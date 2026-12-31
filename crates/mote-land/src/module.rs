//! The module: which chunks are loaded, and the functions for scripts and tools.
//!
//! What is loaded follows from where the watched units are, never from the camera, so the game goes the
//! same way whoever looks. The land itself is not saved: the recipe, the seed and what was changed are.

use crate::built::Built;
use crate::draw::View;
use crate::folk::{to_chunk, Event, Folk, Kind, Person};
use crate::ground::{Land, CHUNK, TILES, TreeAt};
use crate::old_town::LineKind;
use crate::recipe::Recipe;
use mote_core::glam::{DVec2, Vec3, Vec3Swizzles};
use mote_core::sig::bind;
use mote_core::world::{Args, CallResult, GlobalDef, Phase};
use mote_core::draw::{Made, Placed};
use mote_core::nodes::LandMesh3D;
use mote_core::{Module, NodeId, Value, World};
use mote_crowd::{Cell, Crowd, Given, WATER};
use crate::ground::ICE;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::cell::RefCell;
use std::sync::Arc;

type At = (i32, i32);

pub static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "land.open", sig: "(recipe: Str, seed: Int = 1)", doc: "Make the landscape of a recipe file, see LAND.md. Takes about a second; people and changes of an earlier one are dropped." },
    GlobalDef { name: "land.watch", sig: "(units: List, reach: Float = 384)", doc: "The units of the crowd around whom the world runs in full detail, so far in metres. The ground there is loaded piece by piece; call again when the list changes." },
    GlobalDef { name: "land.load_now", sig: "(point: Vec3, radius: Float = 200)", doc: "Load the ground around a point at once, before units are put there. For starts and jumps; it can take a moment." },
    GlobalDef { name: "land.is_loaded", sig: "(point: Vec3) -> Bool", doc: "Units can walk there now." },
    GlobalDef { name: "land.height", sig: "(point: Vec3) -> Float", doc: "Height of the ground anywhere, loaded or not." },
    GlobalDef { name: "land.info", sig: "(point: Vec3) -> Map", doc: "`country`: name of the band of the recipe, `place`: name of the town, village or farm there or \"\", `loaded`, `edge`: \"river\", \"wall\", \"beyond\" or \"\", `forest`: name of the great forest there, `woods`: 0 to 1, `water`: \"river\", \"rapids\", \"sea\" or \"\", `level`: height of that water, 0 where there is none." },
    GlobalDef { name: "land.set_ice", sig: "(on: Bool)", doc: "Rivers and lakes carry people from now on, or are water again: the ground there is as high as the water, of kind `3`. Rapids and the sea never freeze. Loaded ground follows chunk by chunk within some seconds, and whoever stands on ice that goes has to be moved by the game. `land.height` always tells the bed." },
    GlobalDef { name: "land.size", sig: "() -> Float", doc: "Metres from edge to edge." },
    GlobalDef { name: "land.mines", sig: "(point: Vec3) -> Float", doc: "How thick mines lie there, 0 to 1. Never on roads." },
    GlobalDef { name: "land.forests", sig: "() -> List", doc: "The great forests as maps: name, position, radius." },
    GlobalDef { name: "land.edges", sig: "() -> List", doc: "What ends or divides the land, as maps with `kind`. \"river\": `points` on the water in the direction it runs, `half` of the width at each. \"bridge\": `bank`, `end` (both on the deck; the way over is gone), `last` (at the side of the land). \"gap\": a way through a wall, `position`, `half` of its width, `road` leads through. \"ford\": `position`. \"climb\": `foot`, `points`, `iron` (point from where it is steep), `refuge` (position of the place on it, or null), `end`." },
    GlobalDef { name: "land.bridges", sig: "() -> List", doc: "Bridges of roads and tracks that lead across, each a list of points on the deck from the ground before it to the ground behind it. What is left of broken ones is in `edges`." },
    GlobalDef { name: "land.lines", sig: "() -> List", doc: "Lines of public transport in old towns, as maps: kind (\"tram\" or \"metro\"), place (name of the town), points of the middle, round (it ends where it begins), stops as maps with position and along (which way it runs there). Trams have a track 1.55 m to each side of the middle." },
    GlobalDef { name: "land.streets", sig: "(point: Vec3, radius: Float) -> List", doc: "Streets of towns that come that near, as maps: from, to, width, pavement (metres of it on both sides up to the houses, 0 where the town plans none). A lane that bends is several short ones." },
    GlobalDef { name: "land.squares", sig: "(point: Vec3, radius: Float) -> List", doc: "Open blocks of towns whose middle is that near, as maps: kind (\"market\" or \"park\"), position, size." },
    GlobalDef { name: "land.sketch", sig: "(corner: Vec3, metres: Float, cells: Int) -> List", doc: "A square of the land for a map, from its corner with the smallest x and z: rows of letters, `~` water, `=` road, `-` track, `#` rails, `p` paved, `w` woods, `f` field, `r` bare rock, `|` wall, `,` ford, `.` meadow. At most 256 cells wide." },
    GlobalDef { name: "land.places", sig: "(kind: Str = \"\") -> List", doc: "Towns, villages and farms as maps: name, kind, position, radius, people. `kind` is a name of the recipe's `places`." },
    GlobalDef { name: "land.quays", sig: "() -> List", doc: "Harbours of the mainland (places with `quay`), as maps: place (its name), points (middle line of the quay, 8 m wide), out (direction to the open sea), head (end of the mole), jetties (their outer ends)." },
    GlobalDef { name: "land.houses", sig: "(point: Vec3, radius: Float) -> List", doc: "Houses as maps: id, kind, style (kind of the recipe, which can be a variety of another), position (middle of the floor), size, quarter (front along -z, -x, +z, +x), door, color of the walls." },
    GlobalDef { name: "land.show_house", sig: "(id: Int, visible: Bool = true)", doc: "Leave a house out of the picture near the camera, because the game shows its rooms or a model instead." },
    GlobalDef { name: "land.mow", sig: "(point: Vec3, radius: Float, stubble: Bool = false)", doc: "No grass, flowers, bushes or crops are drawn this near to a point any more, because something stands there, or with `stubble` because grain was cut. Only for the picture and not part of saves: call it again when what stands there is shown again. A radius of 0 takes back what was called for that very point." },
    GlobalDef { name: "land.wear", sig: "(houses: List, much: List)", doc: "How worn houses are, 0 to 1, one number for each id: the shader of `near_houses` reads it as `custom.x`, for cracks and fallen plaster. At 1 the house came down, and near and far only broken walls around rubble are drawn. Only for the picture and not part of saves: call it again after loading." },
    GlobalDef { name: "land.mark", sig: "(squares: List, much: List)", doc: "Mark squares of 64 m, each given by a point in it, with a number from 0 to 1, such as how badly a fire has burnt them. Neighbours flow into each other. Shaders of ground, plants, rocks and trees read it as `in.mark` (single trees as `custom.z`), and most marked trees stand without leaves, see LAND.md. Only for the picture and not part of saves: call it again after loading." },
    GlobalDef { name: "land.build", sig: "(works: List)", doc: "What the game built on the land, all of it: the list takes the place of the one before, and where nothing stands any more the land is as it was. Maps with `kind`: \"road\" or \"track\" with `points` along its middle and `width`, or `widths` at the points (towards 0 it fades into the ground); roads that meet become one surface, also with those of the land; \"floor\" with `position`, `size` and `turn` in degrees, level ground for a house at the height of the position; \"clear\" with the same, where no trees, boulders and crops are; \"paved\" too, set with stones as in a town; \"pond\" with the same, still water as high as the position, with an uneven oval bank: rivers and ponds are one water for everything else, from ice to `land.sketch`; \"deck\" with the same, a bridge that the game draws itself: feet and `land.height` find it at that height, and the land below is drawn as it is. Part of saves." },
    GlobalDef { name: "land.road_near", sig: "(point: Vec3, radius: Float) -> Map", doc: "The nearest place on the middle of a road or street of the land itself, not of what was built: `position`, `along` (its direction), `width`, `kind` (\"road\" or \"track\"). Empty when there is none so near." },
    GlobalDef { name: "land.trees", sig: "(point: Vec3, radius: Float) -> List", doc: "Trees as maps: id, kind, position, size. Felled ones are left out." },
    GlobalDef { name: "land.flora", sig: "(point: Vec3, radius: Float) -> List", doc: "Patches of the wild plants with names whose middle is that near, as maps: id, kind, position, radius, plants (how many stand there), season (from and to, in quarters of a year). All of them, in every season and also picked ones." },
    GlobalDef { name: "land.thin", sig: "(patch: Int, left: Float)", doc: "Draw only this share of a patch of `land.flora`, 0 to 1, because somebody picked the rest. Only for the picture and not part of saves: call it again after loading." },
    GlobalDef { name: "land.remove", sig: "(id: Int)", doc: "Fell a tree for good." },
    GlobalDef { name: "land.route", sig: "(from: Vec3, to: Vec3, roads: Float = 1) -> List", doc: "A way on foot as points about 100 m apart, along roads where that is not much longer. With `roads` below 1, down to 0, the way keeps off them: beside them, across where it must. Empty when there is none." },
    GlobalDef { name: "folk.set_kinds", sig: "(kinds: List)", doc: "What kinds of people there are, as maps: team, speed, look, looks (list; each person has one of them besides), pose, colors (list), ghost, size (smallest and largest, as a list), wanders (how often in an hour one at rest sets out), roads (list, as `roads` of `land.route`: each person has one of them when setting out alone). The numbers of the list are the kinds elsewhere." },
    GlobalDef { name: "folk.add", sig: "(position: Vec3, kind: Int = 0) -> Int", doc: "One more person. People are never removed; a dead one is another kind. Near watched units they become units of the crowd by themselves." },
    GlobalDef { name: "folk.scatter", sig: "(kind: Int, count: Int, seed: Int = 0, towns: Float = 0.7, inside: Float = 0)", doc: "Put many people where people lived: a share of them (`towns`) at houses, the others on roads and in the open. `inside` is the share of those at houses who are between the walls, for games that open houses." },
    GlobalDef { name: "folk.count", sig: "() -> List", doc: "How many people of each kind exist, wherever they are." },
    GlobalDef { name: "folk.set_kind", sig: "(person: Int, kind: Int)", doc: "Turn a person into another kind where they are. They leave their group." },
    GlobalDef { name: "folk.kind", sig: "(person: Int) -> Int", doc: "Kind of a person." },
    GlobalDef { name: "folk.positions", sig: "(people: List) -> List", doc: "Where people are, whatever moves them." },
    GlobalDef { name: "folk.units", sig: "(people: List) -> List", doc: "The unit of the crowd each person is now, or 0 for those who are far away." },
    GlobalDef { name: "folk.people", sig: "(units: List) -> List", doc: "The person behind each unit, or -1." },
    GlobalDef { name: "folk.wake", sig: "(people: List) -> List", doc: "Make people units of the crowd now and return the units, for those who will be watched. Others wake by themselves." },
    GlobalDef { name: "folk.send", sig: "(people: List, to: Vec3, roads: Float = 1) -> Int", doc: "Send people somewhere as one group, near or far; `roads` as in `land.route`. Returns the group, or 0 when there is no way." },
    GlobalDef { name: "folk.place", sig: "(person: Int, position: Vec3)", doc: "Put a person somewhere at once. They leave their group." },
    GlobalDef { name: "folk.stop", sig: "(people: List)", doc: "Leave the group and stay. Do this before giving orders to the units of a group." },
    GlobalDef { name: "folk.near", sig: "(point: Vec3, radius: Float, kinds: Int = -1, limit: Int = 64) -> List", doc: "People around a point in whatever state, nearest first. `kinds` is a set of bits, 1 << kind." },
    GlobalDef { name: "folk.noise", sig: "(point: Vec3, radius: Float, kinds: Int) -> Int", doc: "A loud sound. People of these kinds who are far from everybody come in groups to look; the farther away, the fewer. Units are left to scripts. Returns how many come." },
    GlobalDef { name: "folk.bands", sig: "() -> List", doc: "Groups on the way as maps: id, kind, count, position, to, near (its members are units)." },
    GlobalDef { name: "folk.members", sig: "(group: Int) -> List", doc: "People of a group." },
    GlobalDef { name: "folk.events", sig: "() -> List", doc: "What happened in this tick, as maps with `event` and `people`: \"woke\" (became units; `to` is where they were going, if anywhere), \"slept\" (units no longer), \"arrived\" (with `group`), \"met\" (the group came upon these people of another team, far from everybody; said once a second)." },
];

/// Metres past the reach where chunks are given up.
const SLACK: f64 = 128.0;
/// How far from watched units people are drawn who are not in full detail.
const SEEN: f64 = 1000.0;

#[derive(Serialize, Deserialize)]
struct Saved {
    recipe: String,
    seed: i64,
    loaded: BTreeSet<At>,
    changes: BTreeMap<At, Vec<u8>>,
    felled: BTreeSet<i64>,
    hidden: BTreeSet<u32>,
    folk: Vec<u8>,
}
/// Written behind it, and not there in saves of before.
type SavedWorks = Vec<Built>;
/// Behind that: whether the rivers are frozen, and what is not yet drawn again since.
type SavedIce = (bool, BTreeSet<At>);

struct Chunk {
    used: u64,
    iced: bool,
    tiles: Vec<(At, Given)>,
    trees: Vec<TreeAt>,
}

#[derive(Default)]
pub struct Lands {
    pub land: Option<Arc<Land>>,
    path: String,
    seed: i64,
    loaded: BTreeSet<At>,
    /// Tiles that were changed and are not loaded now.
    changes: BTreeMap<At, Vec<u8>>,
    felled: BTreeSet<i64>,
    /// Houses that the game shows itself.
    hidden: BTreeSet<u32>,
    pub folk: Folk,
    /// Still water is ice that carries. Chunks in `stale` do not know it yet; they follow one by one.
    iced: bool,
    stale: BTreeSet<At>,
    /// Ground and trees made before, by chunk. Never decides anything.
    made: HashMap<At, Chunk>,
    uses: u64,
    /// Meshes for the camera. Never decides anything.
    view: RefCell<View>,
    /// Ground under people far away, by square of 2 m.
    heights: RefCell<HashMap<At, f32>>,
}

impl Lands {
    fn saved(&self, hidden: BTreeSet<u32>) -> Vec<u8> {
        if self.path.is_empty() {
            return vec![];
        }
        let folk = self.folk.save();
        let mut out = bincode::serialize(&Saved { recipe: self.path.clone(), seed: self.seed, loaded: self.loaded.clone(), changes: self.changes.clone(), felled: self.felled.clone(), hidden, folk }).expect("plain data");
        let works: SavedWorks = self.land.as_ref().map(|l| l.built().all.clone()).unwrap_or_default();
        let ice: SavedIce = (self.iced, self.stale.clone());
        if !works.is_empty() || ice != SavedIce::default() {
            out.extend(bincode::serialize(&works).expect("plain data"));
            out.extend(bincode::serialize(&ice).expect("plain data"));
        }
        out
    }
}

fn flat(p: Vec3) -> DVec2 {
    p.xz().as_dvec2()
}
fn chunk_of(p: DVec2) -> At {
    let q = (p / CHUNK as f64).floor();
    (q.x as i32, q.y as i32)
}
fn list<T: Into<Value>>(it: impl IntoIterator<Item = T>) -> Value {
    it.into_iter().map(Into::into).collect::<Vec<Value>>().into()
}
fn map<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Map(std::sync::Arc::new(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
}
fn people(v: &Value) -> Vec<Person> {
    v.as_list().iter().filter_map(|p| Person::try_from(p.as_i64()).ok()).collect()
}
fn ids(p: &[Person]) -> Value {
    list(p.iter().map(|p| *p as i64))
}

impl Lands {
    pub fn new() -> Lands {
        Lands::default()
    }
    /// Pieces of the land that the picture still waits for.
    pub fn making(&self) -> usize {
        self.view.borrow().making()
    }
    fn open(&mut self, w: &World, path: &str, seed: i64) -> Result<(), String> {
        let bytes = w.assets.read(path).ok_or_else(|| format!("there is no file {path}"))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| format!("{path} is not UTF-8 text"))?;
        let mut recipe = Recipe::parse(text).map_err(|e| format!("{path}: {e}"))?;
        let folder = path.rsplit_once('/').map_or(String::new(), |(f, _)| format!("{f}/"));
        recipe.load(|f| w.assets.read(&format!("{folder}{f}")).map(|b| b.to_vec())).map_err(|e| format!("{path}: {e}"))?;
        for f in recipe.houses.iter().flat_map(|h| &h.near) {
            if w.assets.read(f).is_none() {
                return Err(format!("{path}: near: there is no file {f}"));
            }
        }
        recipe.berth(seed as u64);
        // Going back in time or loading a game usually stays in the same land.
        if self.land.as_ref().is_none_or(|l| l.seed != seed as u64 || l.recipe != recipe) {
            self.land = Some(Arc::new(Land::new(recipe, seed as u64)));
            self.made.clear();
            *self.view.get_mut() = View::default();
            self.heights.get_mut().clear();
        }
        (self.path, self.seed) = (path.into(), seed);
        Ok(())
    }

    /// `kept`: the crowd's ground is that of a snapshot just loaded, which is the truth: tiles that are there
    /// stay as they are. Else a game that loads would lose what it wrote, and part from those who did not load.
    fn load_chunk(&mut self, crowd: &mut Crowd, c: At, kept: bool) {
        let Some(land) = &self.land else { return };
        self.uses += 1;
        // Only one that was kept from before a change of the ice is loaded as it was.
        let iced = self.iced != self.stale.contains(&c);
        if self.made.get(&c).is_some_and(|m| m.iced != iced) {
            self.made.remove(&c);
        }
        let made = self.made.entry(c).or_insert_with(|| {
            let s = land.walked(c);
            let frozen = if iced { land.frozen(&s) } else { None };
            Chunk { used: 0, iced, tiles: land.tiles(c, &s, frozen.as_ref()), trees: land.trees(c, &s) }
        });
        made.used = self.uses;
        for (at, g) in &made.tiles {
            if !kept && (crowd.grid.has(*at) || self.changes.contains_key(at)) {
                if let Some(changed) = self.changes.remove(at) {
                    crowd.grid.restore(*at, changed);
                }
                // What was changed may come from another season. Games also block dry ground with water; that stays.
                crowd.grid.swap(*at, g, |now, new| now == ICE || now == WATER && new == ICE);
            } else {
                crowd.grid.give(*at, g.clone());
            }
        }
        self.loaded.insert(c);
        if self.made.len() > self.loaded.len() + 64 {
            let mut old: Vec<(u64, At)> = self.made.iter().filter(|(c, _)| !self.loaded.contains(c)).map(|(c, m)| (m.used, *c)).collect();
            old.sort_unstable();
            old.iter().take(32).for_each(|(_, c)| drop(self.made.remove(c)));
        }
    }
    /// Change what is built. Ground that is loaded comes anew, with the cells that were changed on it.
    fn build(&mut self, crowd: Option<&mut Crowd>, all: Vec<Built>) {
        let Some(land) = &self.land else { return };
        let areas = land.build(all);
        if areas.is_empty() {
            return;
        }
        let touched: BTreeSet<At> = areas.iter().flat_map(|(lo, hi)| {
            // A chunk shares the points of its edge.
            let (a, b) = (chunk_of(*lo - 2.0), chunk_of(*hi + 2.0));
            (a.1..=b.1).flat_map(move |z| (a.0..=b.0).map(move |x| (x, z)))
        }).collect();
        self.made.retain(|c, _| !touched.contains(c));
        self.heights.get_mut().clear();
        self.view.get_mut().renew(land, &self.felled, &areas);
        if let Some(crowd) = crowd {
            for c in touched.into_iter().filter(|c| self.loaded.contains(c)).collect::<Vec<_>>() {
                self.drop_chunk(crowd, c);
                self.load_chunk(crowd, c, false);
            }
        }
    }
    fn drop_chunk(&mut self, crowd: &mut Crowd, c: At) {
        for t in (0..TILES * TILES).map(|i| (c.0 * TILES + i % TILES, c.1 * TILES + i / TILES)) {
            if let Some(changed) = crowd.grid.changes(t) {
                self.changes.insert(t, changed);
            }
        }
        crowd.grid.unload(Cell::new(c.0 * CHUNK, c.1 * CHUNK), Cell::new((c.0 + 1) * CHUNK, (c.1 + 1) * CHUNK));
        self.loaded.remove(&c);
        self.stale.remove(&c);
    }
    /// Chunks that touch a circle, nearest first.
    fn around(&self, p: DVec2, radius: f64) -> Vec<(f64, At)> {
        let (lo, hi) = (chunk_of(p - radius), chunk_of(p + radius));
        let mut all: Vec<(f64, At)> = (lo.1..=hi.1).flat_map(|z| (lo.0..=hi.0).map(move |x| (to_chunk(p, (x, z)), (x, z)))).filter(|c| c.0 < radius).collect();
        all.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        all
    }

    /// One chunk at most in a tick, so that no tick takes long.
    fn stream(&mut self, crowd: &mut Crowd, tick: u64) {
        let reach = self.folk.reach as f64;
        // Those who stand together need the same ground.
        let spots: BTreeSet<(i32, i32)> = self.folk.around.iter().filter_map(|u| crowd.agents.get(*u)).map(|a| a.spot()).map(|p| ((p.x / 16.0).round() as i32, (p.y / 16.0).round() as i32)).collect();
        // Where water froze or thawed, one chunk after the other.
        if let Some(c) = self.stale.pop_first() {
            self.load_chunk(crowd, c, false);
        }
        if spots.is_empty() {
            return;
        }
        let spots: Vec<DVec2> = spots.iter().map(|s| DVec2::new(s.0 as f64, s.1 as f64) * 16.0).collect();
        let next = spots.iter().flat_map(|p| self.around(*p, reach)).filter(|(_, c)| !self.loaded.contains(c)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if let Some((_, c)) = next {
            self.load_chunk(crowd, c, false);
        } else if tick % 4 == 0 {
            let gone = self.loaded.iter().copied().find(|c| spots.iter().all(|p| to_chunk(*p, *c) > reach + SLACK));
            if let Some(c) = gone {
                self.drop_chunk(crowd, c);
            }
        }
    }

    fn call(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        let def = GLOBALS.iter().find(|g| g.name == func).ok_or("unknown global")?;
        let a = bind(func, def.sig, args)?;
        let point = |i: usize| {
            let p = a[i].as_vec3();
            if p.is_finite() { Ok(flat(p)) } else { Err(format!("{func}: the position is not a number")) }
        };
        if func == "land.open" {
            self.open(w, a[0].as_str(), a[1].as_i64()).map_err(|e| format!("{func}: {e}"))?;
            w.with_module::<Crowd, _>(|_, crowd| {
                for c in std::mem::take(&mut self.loaded) {
                    self.drop_chunk(crowd, c);
                }
            });
            self.build(None, vec![]);
            self.changes.clear();
            self.felled.clear();
            self.hidden.clear();
            (self.iced, self.stale) = (false, BTreeSet::new());
            self.view.get_mut().forget_trees(None);
            self.folk = Folk::default();
            self.folk.reach = 384.0;
            return Ok(Value::Nil);
        }
        if func == "land.build" {
            if self.land.is_none() {
                return Err(format!("{func}: there is no landscape yet; call land.open first"));
            }
            let all = a[0].as_list().iter().map(Built::read).collect::<Result<Vec<_>, _>>().map_err(|e| format!("{func}: {e}"))?.concat();
            w.with_module::<Crowd, _>(|_, crowd| self.build(Some(crowd), all)).ok_or_else(|| format!("{func} needs the crowd module"))?;
            return Ok(Value::Nil);
        }
        let land = self.land.clone().ok_or_else(|| format!("{func}: there is no landscape yet; call land.open first"))?;
        let ground = |p: DVec2| Vec3::new(p.x as f32, land.height(p), p.y as f32);
        let kind_of = |v: &Value, folk: &Folk| u8::try_from(v.as_i64()).ok().filter(|k| (*k as usize) < folk.kinds.len()).ok_or_else(|| format!("{func}: there is no kind {}; see folk.set_kinds", v.as_i64()));
        let known = |v: &Value, folk: &Folk| -> Result<Vec<Person>, String> {
            let all = people(v);
            match v.as_list().iter().find(|p| Person::try_from(p.as_i64()).map_or(true, |p| !folk.exists(p))) {
                Some(p) => Err(format!("{func}: there is no person {}", p.as_i64())),
                None => Ok(all),
            }
        };
        // Those that need nobody but the land and the records.
        match func {
            "land.watch" => {
                self.folk.around = a[0].as_list().iter().map(|u| u.as_i64()).collect();
                self.folk.reach = a[1].as_f32().clamp(200.0, 1500.0);
                w.with_module::<Crowd, _>(|_, crowd| self.folk.look_around(crowd));
                return Ok(Value::Nil);
            }
            "land.is_loaded" => return Ok(self.loaded.contains(&chunk_of(point(0)?)).into()),
            "land.height" => return Ok(land.height(point(0)?).into()),
            "land.info" => {
                let p = point(0)?;
                let s0 = land.surface(p, 2.0, 2, crate::ground::For::Sight);
                let edge = land.edge(p);
                let forest = if land.forest(p) > 0.5 { land.network.forests.iter().min_by(|a, b| a.at.distance(p).total_cmp(&b.at.distance(p))).map_or("", |f| f.name.as_str()) } else { "" };
                let water = if edge == "river" { "rapids" } else if s0.river[0] < 0.0 { "river" } else if s0.height[0] < 0.0 { "sea" } else { "" };
                let crop = if s0.hedge[0] > 0.0 { ["", "wheat", "ploughed", "beet", "stubble", "green", "fallow"][(s0.crop[0] * 6.0 + 0.5) as usize % 7] } else { "" };
                let s = land.network.sites.iter().find(|s| s.at.distance(p) < s.radius as f64 * 1.1);
                return Ok(map([("country", land.band(p).into()), ("place", s.map_or("", |s| s.name.as_str()).into()), ("loaded", self.loaded.contains(&chunk_of(p)).into()), ("edge", edge.into()), ("forest", forest.into()), ("woods", s0.woods[0].into()), ("water", water.into()), ("level", (if matches!(water, "river" | "rapids") && s0.water[0] > 0.0 { s0.water[0] } else { 0.0 }).into()), ("crop", crop.into())]));
            }
            "land.set_ice" => {
                let on = a[0].as_bool();
                if on != self.iced {
                    self.iced = on;
                    // Those still waiting for the last change are right again.
                    let still: BTreeSet<At> = self.loaded.iter().copied().filter(|c| !self.stale.contains(c)).collect();
                    self.stale = still;
                    self.heights.get_mut().clear();
                }
                return Ok(Value::Nil);
            }
            "land.size" => return Ok((land.half() * 2.0).into()),
            "land.mines" => return Ok(land.mines(point(0)?).into()),
            "land.forests" => return Ok(list(land.network.forests.iter().map(|f| map([("name", f.name.as_str().into()), ("position", ground(f.at).into()), ("radius", f.radius.into())])))),
            "land.edges" => {
                let v = |p: DVec2, y: f32| Vec3::new(p.x as f32, y, p.y as f32);
                let n = &land.network;
                let mut out: Vec<Value> = land.relief.rims.iter().map(|r| map([("kind", "river".into()), ("points", list(r.iter().map(|p| v(p.at, p.level)))), ("half", list(r.iter().map(|p| p.half)))])).collect();
                out.extend(n.broken.iter().map(|b| map([("kind", "bridge".into()), ("bank", v(b.bank, b.y).into()), ("end", v(b.end, b.y).into()), ("last", b.last.into())])));
                out.extend(n.gaps.iter().map(|g| map([("kind", "gap".into()), ("position", ground(g.0).into()), ("half", g.1.into()), ("road", g.2.into())])));
                out.extend(land.relief.fords.iter().map(|f| map([("kind", "ford".into()), ("position", ground(*f).into())])));
                out.extend(n.climbs.iter().map(|c| {
                    let w = &n.roads[c.road].points;
                    map([("kind", "climb".into()), ("foot", v(c.foot, w[0].y).into()), ("points", list(w.iter().map(|p| v(p.at, p.y)))), ("iron", (c.iron as i64).into()), ("refuge", c.refuge.map_or(Value::Nil, |s| ground(n.sites[s].at).into())), ("end", v(c.end, w[w.len() - 1].y).into())])
                }));
                return Ok(list(out));
            }
            "land.bridges" => return Ok(list(land.network.bridges().iter().map(|b| list(b.iter().map(|p| Vec3::new(p.at.x as f32, p.y, p.at.y as f32)))))),
            "land.lines" => {
                let v = |p: DVec2| Value::Vec3(Vec3::new(p.x as f32, land.height(p), p.y as f32));
                return Ok(list(land.lines.iter().map(|l| map([
                    ("kind", if l.kind == LineKind::Tram { "tram" } else { "metro" }.into()),
                    ("place", land.network.sites[l.site].name.as_str().into()),
                    ("points", list(l.points.iter().map(|p| v(*p)))),
                    ("round", l.round.into()),
                    ("stops", list(l.stops.iter().map(|s| map([("position", v(s.0)), ("along", Vec3::new(s.1.x as f32, 0.0, s.1.y as f32).into())])))),
                ]))));
            }
            "land.streets" => {
                let (p, r) = (point(0)?, a[1].as_f64());
                return Ok(list(land.streets.iter().filter(|s| s.a.min(s.b).cmple(p + r).all() && s.a.max(s.b).cmpge(p - r).all()).map(|s| map([
                    ("from", ground(s.a).into()), ("to", ground(s.b).into()), ("width", (s.half * 2.0).into()), ("pavement", s.walk.into()),
                ]))));
            }
            "land.squares" => {
                let (p, r) = (point(0)?, a[1].as_f64());
                let all = land.squares.iter().map(|q| (q, "market")).chain(land.parks.iter().map(|q| (q, "park")));
                return Ok(list(all.filter(|q| q.0.0.distance(p) < r).map(|((at, half), kind)| map([
                    ("kind", kind.into()),
                    ("position", Vec3::new(at.x as f32, land.height(*at), at.y as f32).into()),
                    ("size", Vec3::new(half.x as f32 * 2.0, 0.0, half.y as f32 * 2.0).into()),
                ]))));
            }
            "land.sketch" => {
                let (p, wide, n) = (point(0)?, a[1].as_f64(), a[2].as_i64());
                if !(2..=256).contains(&n) || !(wide > 0.0 && wide <= land.half() * 2.0) {
                    return Err(format!("{func}: 2 to 256 cells and up to {} metres", land.half() * 2.0));
                }
                return Ok(list(land.sketch(p, wide / n as f64, n as usize).into_iter()));
            }
            "land.places" => {
                let kind = |s: &crate::network::Site| land.recipe.places[s.place].kind.as_str();
                let want = a[0].as_str();
                return Ok(list(land.network.sites.iter().filter(|s| want.is_empty() || kind(s) == want).map(|s| {
                    map([("name", s.name.as_str().into()), ("kind", kind(s).into()), ("position", ground(s.at).into()), ("radius", s.radius.into()), ("people", (s.people as i64).into())])
                })));
            }
            "land.quays" => {
                let v = |q: DVec2| Vec3::new(q.x as f32, crate::havens::TOP, q.y as f32);
                return Ok(list(land.relief.havens.iter().map(|h| map([("place", land.network.sites[h.site].name.as_str().into()), ("points", list(h.quay.iter().map(|p| Value::from(v(*p))))), ("out", Vec3::new(h.out.x as f32, 0.0, h.out.y as f32).into()), ("head", v(h.head).into()), ("jetties", list(h.jetties.iter().map(|p| Value::from(v(*p)))))]))));
            }
            "land.houses" => {
                let (p, r) = (point(0)?, a[1].as_f64());
                return Ok(list(land.near_houses.within(p - r, p + r).into_iter().filter(|i| land.houses[*i as usize].distance(p) as f64 <= r).map(|i| {
                    let h = &land.houses[i as usize];
                    let v = |q: DVec2| Vec3::new(q.x as f32, h.y, q.y as f32);
                    let size = Vec3::new(h.half.x as f32 * 2.0, land.recipe.houses[h.kind].height, h.half.y as f32 * 2.0);
                    map([("id", (i as i64).into()), ("kind", land.recipe.houses[h.kind].like.as_ref().unwrap_or(&land.recipe.houses[h.kind].name).as_str().into()), ("style", land.recipe.houses[h.kind].name.as_str().into()), ("position", v(h.at).into()), ("size", size.into()), ("quarter", (h.quarter as i64).into()), ("door", v(h.door()).into()), ("color", crate::draw::walls(&land.recipe.houses[h.kind], &mut crate::draw::looks(h)).0.into())])
                })));
            }
            "land.road_near" => {
                let Some((at, along, half, kind)) = land.road_near(point(0)?, a[1].as_f64().min(400.0)) else { return Ok(map([])) };
                return Ok(map([("position", ground(at).into()), ("along", Vec3::new(along.x as f32, 0.0, along.y as f32).into()), ("width", (half * 2.0).into()), ("kind", if kind > 0.5 { "road" } else { "track" }.into())]));
            }
            "land.trees" => {
                let (p, r) = (point(0)?, a[1].as_f64().min(600.0));
                let mut out = vec![];
                for (_, c) in self.around(p, r) {
                    let fresh;
                    let trees = match self.made.get(&c) {
                        Some(m) => &m.trees,
                        None => { fresh = land.trees(c, &land.walked(c)); &fresh }
                    };
                    out.extend(trees.iter().filter(|t| t.at.distance(p) <= r && !self.felled.contains(&t.id)).map(|t| {
                        map([("id", t.id.into()), ("kind", land.recipe.trees[t.kind].name.as_str().into()), ("position", Vec3::new(t.at.x as f32, t.y, t.at.y as f32).into()), ("size", t.size.into())])
                    }));
                }
                return Ok(list(out));
            }
            "land.flora" => {
                let (p, r) = (point(0)?, a[1].as_f64().clamp(0.0, 600.0));
                let Some(wild) = &land.recipe.wild else { return Ok(list([0i64; 0])) };
                return Ok(list(land.flora(p - r, p + r).into_iter().filter(|q| q.at.distance(p) <= r).map(|q| {
                    let kind = &wild.species[q.kind];
                    map([("id", q.id.into()), ("kind", kind.name.as_str().into()), ("position", Vec3::new(q.at.x as f32, q.y, q.at.y as f32).into()), ("radius", q.radius.into()), ("plants", (q.plants as i64).into()), ("season", list([kind.season.0, kind.season.1]))])
                })));
            }
            "land.thin" => {
                self.view.get_mut().thin(&land, a[0].as_i64(), a[1].as_f32());
                return Ok(Value::Nil);
            }
            "land.show_house" => {
                let id = u32::try_from(a[0].as_i64()).ok().filter(|i| (*i as usize) < land.houses.len()).ok_or_else(|| format!("{func}: there is no house {}", a[0].as_i64()))?;
                if a[1].as_bool() { self.hidden.remove(&id) } else { self.hidden.insert(id) };
                return Ok(Value::Nil);
            }
            "land.wear" => {
                let houses = a[0].as_list().iter().zip(a[1].as_list()).filter_map(|(i, v)| Some((u32::try_from(i.as_i64()).ok().filter(|i| (*i as usize) < land.houses.len())?, v.as_f32())));
                self.view.get_mut().wear(&land, houses);
                return Ok(Value::Nil);
            }
            "land.mark" => {
                self.view.get_mut().mark(a[0].as_list().iter().zip(a[1].as_list()).map(|(p, v)| (flat(p.as_vec3()), v.as_f32())));
                return Ok(Value::Nil);
            }
            "land.mow" => {
                self.view.get_mut().mow(point(0)?, a[1].as_f64(), a[2].as_bool());
                return Ok(Value::Nil);
            }
            "land.remove" => {
                self.felled.insert(a[0].as_i64());
                self.view.get_mut().forget_trees(Some(a[0].as_i64()));
                return Ok(Value::Nil);
            }
            "land.route" => return Ok(list(land.network.route_keeping(&land.relief, point(0)?, point(1)?, a[2].as_f32()).unwrap_or_default().into_iter().map(ground))),
            "folk.set_kinds" => {
                let mut kinds = vec![];
                for k in a[0].as_list() {
                    let f = |name: &str, other: f32| match k.field(name) { Value::Nil => other, v => v.as_f32() };
                    let colors = k.field("colors").as_list().iter().map(|c| c.clone().coerce(mote_core::value::Ty::Color).map(|c| c.as_vec4())).collect::<Result<_, _>>().map_err(|e| format!("{func}: {e}"))?;
                    kinds.push(Kind {
                        team: (f("team", 0.0) as i64).clamp(0, 31) as u8, speed: f("speed", 1.4), look: f("look", 1.0) as i64, looks: k.field("looks").as_list().iter().map(|l| l.as_i64()).collect(), pose: f("pose", 0.0), colors,
                        ghost: k.field("ghost").as_bool(), wanders: f("wanders", 0.0),
                        roads: k.field("roads").as_list().iter().map(|r| r.as_f32()).collect(),
                        size: match k.field("size").as_list() { [a, b] => (a.as_f32(), b.as_f32()), _ => (1.0, 1.0) },
                    });
                }
                if kinds.len() < self.folk.kinds.len() || kinds.len() > 32 {
                    return Err(format!("{func}: give at most 32 kinds, and not fewer than before"));
                }
                self.folk.kinds = kinds;
                return Ok(Value::Nil);
            }
            "folk.add" => {
                let kind = kind_of(&a[1], &self.folk)?;
                return Ok((self.folk.add(point(0)?, kind) as i64).into());
            }
            "folk.scatter" => {
                let kind = kind_of(&a[0], &self.folk)?;
                self.folk.scatter(&land, kind, a[1].as_i64().clamp(0, 1_000_000) as usize, a[2].as_i64() as u64, a[3].as_f32(), a[4].as_f32());
                return Ok(Value::Nil);
            }
            "folk.count" => return Ok(list(self.folk.counts())),
            "folk.kind" => {
                let p = known(&list([a[0].as_i64()]), &self.folk)?[0];
                return Ok((self.folk.kind[p as usize] as i64).into());
            }
            "folk.units" => return Ok(list(known(&a[0], &self.folk)?.into_iter().map(|p| self.folk.unit_of(p)))),
            "folk.people" => return Ok(list(a[0].as_list().iter().map(|u| self.folk.person_of(u.as_i64()).map_or(-1, |p| p as i64)))),
            "folk.stop" => {
                known(&a[0], &self.folk)?.into_iter().for_each(|p| self.folk.quit(p));
                return Ok(Value::Nil);
            }
            "folk.members" => return Ok(self.folk.groups.get(&(a[0].as_i64() as u32)).map_or(list([0i64; 0]), |g| ids(&g.members))),
            "folk.events" => {
                return Ok(list(self.folk.events.iter().map(|e| match e {
                    Event::Woke(p, to) => map([("event", "woke".into()), ("people", ids(p)), ("to", to.map_or(Value::Nil, |q| Vec3::new(q.x as f32, 0.0, q.y as f32).into()))]),
                    Event::Slept(p) => map([("event", "slept".into()), ("people", ids(p))]),
                    Event::Arrived(g, p) => map([("event", "arrived".into()), ("group", (*g as i64).into()), ("people", ids(p))]),
                    Event::Met(g, p) => map([("event", "met".into()), ("group", (*g as i64).into()), ("people", ids(p))]),
                })));
            }
            _ => {}
        }
        w.with_module::<Crowd, _>(|_, crowd| -> CallResult {
            let at = |p: DVec2| Vec3::new(p.x as f32, crowd.grid.height(p).unwrap_or_else(|| land.relief.base(p)), p.y as f32);
            Ok(match func {
                "land.load_now" => {
                    for (_, c) in self.around(point(0)?, a[1].as_f64().clamp(1.0, 1500.0)) {
                        if !self.loaded.contains(&c) {
                            self.load_chunk(crowd, c, false);
                        }
                    }
                    Value::Nil
                }
                "folk.positions" => list(known(&a[0], &self.folk)?.into_iter().map(|p| at(self.folk.place(crowd, p)))),
                "folk.near" => ids(&self.folk.near(crowd, point(0)?, a[1].as_f64(), a[2].as_i64() as u32, a[3].as_i64().max(0) as usize)),
                "folk.bands" => list(self.folk.groups.iter().map(|(id, g)| {
                    let p = if g.near.is_some() { self.folk.place(crowd, g.members[0]) } else { g.place() };
                    map([("id", (*id as i64).into()), ("kind", (g.kind as i64).into()), ("count", (g.members.len() as i64).into()), ("position", at(p).into()), ("to", at(g.way[g.way.len() - 1]).into()), ("near", g.near.is_some().into())])
                })),
                "folk.set_kind" => {
                    let kind = kind_of(&a[1], &self.folk)?;
                    let p = known(&list([a[0].as_i64()]), &self.folk)?[0];
                    self.folk.set_kind(crowd, p, kind);
                    Value::Nil
                }
                "folk.place" => {
                    let p = known(&list([a[0].as_i64()]), &self.folk)?[0];
                    self.folk.put(crowd, p, point(1)?);
                    Value::Nil
                }
                "folk.wake" => {
                    let who = known(&a[0], &self.folk)?;
                    self.folk.rouse(crowd, &who);
                    list(who.into_iter().map(|p| self.folk.unit_of(p)))
                }
                "folk.send" => {
                    let who = known(&a[0], &self.folk)?;
                    (self.folk.send(&land, crowd, &who, point(1)?, a[2].as_f32()).unwrap_or(0) as i64).into()
                }
                "folk.noise" => (self.folk.noise(&land, crowd, point(0)?, a[1].as_f64(), a[2].as_i64() as u32) as i64).into(),
                _ => return Err(format!("{func} is not implemented")),
            })
        }).ok_or_else(|| format!("{func} needs the crowd module"))?
    }
}

impl Module for Lands {
    fn name(&self) -> &'static str {
        "land"
    }
    fn tick(&mut self, w: &mut World, phase: Phase, dt: f64) {
        let Some(land) = self.land.clone().filter(|_| phase == Phase::Input && !w.still()) else { return };
        let tick = w.beat();
        w.with_module::<Crowd, _>(|_, crowd| {
            self.stream(crowd, tick);
            self.folk.tick(&land, crowd, dt);
        });
    }
    fn globals(&self) -> &'static [GlobalDef] {
        GLOBALS
    }
    fn global(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        self.call(w, func, args)
    }
    fn placed(&self, _w: &World, _alpha: f32, out: &mut Vec<Placed>) {
        let Some(land) = &self.land else { return };
        let mut heights = self.heights.borrow_mut();
        if heights.len() > 60_000 {
            heights.clear();
        }
        self.folk.far(SEEN, |p, at, yaw, speed, walked| {
            let k = &self.folk.kinds[self.folk.kind[p as usize] as usize];
            let look = self.folk.look(p);
            let y = *heights.entry(((at.x / 2.0).floor() as i32, (at.y / 2.0).floor() as i32)).or_insert_with(|| land.height(at));
            out.push(Placed { position: Vec3::new(at.x as f32, y, at.y as f32), yaw, scale: look.scale, color: look.color, custom: [walked, speed, k.pose, look.seed], id: -1 - p as i64, look: look.bits, pose_age: f32::INFINITY, feeling: Default::default() });
        });
    }
    fn made(&self, w: &World, node: NodeId, eye: Vec3, fine: f32, out: &mut Vec<Made>) {
        let n = w.node(node);
        let Some(land) = self.land.as_ref().filter(|_| n.is(LandMesh3D::ID)) else { return };
        let part = n.str(LandMesh3D::part);
        let mut view = self.view.borrow_mut();
        if part == "near_houses" {
            view.load_models(land, |path| mote_model::custom(w, path).ok());
        }
        view.draw(land, &self.felled, &self.hidden, part, n.f32(LandMesh3D::detail), fine, eye, out);
    }
    fn shared(&self) -> bool {
        true
    }
    fn save(&self) -> Vec<u8> {
        self.saved(self.hidden.clone())
    }
    /// Which houses are left out of the picture depends on where each player looks.
    fn compared(&self) -> Vec<u8> {
        self.saved(Default::default())
    }
    fn load(&mut self, w: &World, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            self.reset(w);
            return Ok(());
        }
        let bad = || "damaged landscape snapshot".to_string();
        let mut rest = data;
        let s: Saved = bincode::deserialize_from(&mut rest).map_err(|_| bad())?;
        let works: SavedWorks = if rest.is_empty() { vec![] } else { bincode::deserialize_from(&mut rest).map_err(|_| bad())? };
        let ice: SavedIce = if rest.is_empty() { Default::default() } else { bincode::deserialize(rest).map_err(|_| bad())? };
        self.open(w, &s.recipe, s.seed)?;
        self.folk = Folk::load(&s.folk).ok_or_else(bad)?;
        if self.felled != s.felled {
            self.view.get_mut().forget_trees(None);
        }
        (self.loaded, self.changes, self.felled, self.hidden) = (s.loaded, s.changes, s.felled, s.hidden);
        (self.iced, self.stale) = ice;
        self.build(None, works);
        Ok(())
    }
    fn restored(&mut self, w: &mut World) {
        w.with_module::<Crowd, _>(|_, crowd| {
            for c in self.loaded.clone() {
                self.load_chunk(crowd, c, true);
            }
            self.folk.look_around(crowd);
        });
    }
    fn reset(&mut self, _w: &World) {
        self.build(None, vec![]);
        // The land and the ground made so far may be wanted again.
        *self = Lands { land: self.land.take(), made: std::mem::take(&mut self.made), uses: self.uses, ..Lands::default() };
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
