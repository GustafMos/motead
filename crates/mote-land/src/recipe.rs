//! What a landscape is made from: a JSON file in the project. See `docs/LAND.md`.

use crate::heights::HeightMap;
use serde::Deserialize;
use mote_core::glam::DVec2;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// Metres from edge to edge. The middle of the land is the middle of the world.
    pub size: f32,
    /// Kinds of country from the -z edge to the +z edge.
    pub bands: Vec<Band>,
    /// How far the borders between them bend to and fro, against the size of the land.
    #[serde(default = "Recipe::wander")]
    pub wander: f32,
    /// The land's shape from a picture. The bands then only say what grows and stands where.
    #[serde(default)]
    pub heights: Option<Heights>,
    /// Land that a river needs above it before it is drawn, in square kilometres.
    #[serde(default = "Recipe::river_from")]
    pub river_from: f32,
    /// Metres over which a river grows from a brook at its spring to its width. 0: it has its width from the first point.
    #[serde(default)]
    pub river_head: f32,
    #[serde(default)]
    pub places: Vec<Place>,
    /// Great dense forests, whose trees stand twice as close as in other woods.
    #[serde(default)]
    pub forests: Vec<Forest>,
    /// Lines from one side of the land to the other that can only be passed at some places.
    #[serde(default)]
    pub barriers: Vec<Barrier>,
    /// Share of the bridges that are broken. Every place can still be reached.
    #[serde(default)]
    pub bridges_down: f32,
    #[serde(default)]
    pub railway: Option<Railway>,
    /// What nobody gets past at the sides of the land.
    #[serde(default)]
    pub edge: Option<Edge>,
    /// What houses exist; places pick from them by name.
    #[serde(default)]
    pub houses: Vec<House>,
    /// Kinds of trees; bands pick from them by name.
    #[serde(default)]
    pub trees: Vec<Tree>,
    /// Flat ground out of everybody's way, for cellars and tunnels that a script opens.
    #[serde(default)]
    pub floors: Vec<Floor>,
    /// Islands that somebody has drawn, each laid into the open sea where it fits best.
    #[serde(default)]
    pub islands: Vec<Island>,
    /// A JSON file beside the recipe with the wild plants that have names, see [`crate::flora::Flora`].
    #[serde(default)]
    pub flora: String,
    #[serde(skip)]
    pub wild: Option<Arc<crate::flora::Flora>>,
    /// Small woods, belts of trees and single old trees in open country, so that no wide stretch of it is without anything.
    #[serde(default)]
    pub copses: Option<Copses>,
}

/// Where trees stand in the open. They change what grows, never where places, roads or houses are.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Copses {
    /// The open land is thought of in squares of this many metres, each with one copse at most.
    pub apart: f32,
    /// Share of the squares that have one.
    pub share: f32,
    /// Smallest and largest half width of a copse in metres.
    pub radius: (f32, f32),
    /// Share of the copses that are long narrow belts.
    pub belts: f32,
    /// Share of the squares of half that size with a single old tree.
    pub lone: f32,
}

impl Default for Copses {
    fn default() -> Self {
        Copses { apart: 150.0, share: 0.7, radius: (10.0, 26.0), belts: 0.35, lone: 0.4 }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Island {
    pub name: String,
    /// A JSON file beside the recipe with everything about it, see [`crate::island::Plan`].
    pub plan: String,
    /// Where its middle may lie: from and to, along x and along z.
    pub x: (f64, f64),
    pub z: (f64, f64),
    /// What grows on it and how people build. Its `at`, `height`, `relief`, `woods`, `fields` and `stony` do not count.
    pub band: Band,
    /// Bumps between the points of its picture: 1 is usual.
    #[serde(default = "Island::rough")]
    pub rough: f32,
    #[serde(skip)]
    pub laid: Option<Arc<crate::island::Plan>>,
    /// Its middle, once the seed is known.
    #[serde(skip)]
    pub at: DVec2,
}
impl Island {
    fn rough() -> f32 {
        0.35
    }
    pub fn has(&self, p: DVec2) -> bool {
        self.laid.as_ref().is_some_and(|l| { let d = (p - self.at).abs(); d.x < l.size.0 / 2.0 && d.y < l.size.1 / 2.0 })
    }
}

/// A level rectangle, best far out in the sea. Nobody can walk there until a script writes cells into the crowd's ground.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Floor {
    /// Its middle, and metres from side to side, along x and z.
    pub at: (f64, f64),
    pub size: (f64, f64),
    pub height: f32,
}
impl Floor {
    pub fn has(&self, p: mote_core::glam::DVec2) -> bool {
        (p.x - self.at.0).abs() <= self.size.0 / 2.0 && (p.y - self.at.1).abs() <= self.size.1 / 2.0
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forest {
    pub names: Vec<String>,
    pub count: usize,
    /// Smallest and largest.
    pub radius: (f32, f32),
    /// Bands it may lie in; empty means all.
    #[serde(default)]
    pub bands: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Barrier {
    pub kind: BarrierKind,
    /// The two neighbouring bands it lies between.
    pub between: (String, String),
    /// Metres across, for mines.
    #[serde(default = "Barrier::width")]
    pub width: f32,
    /// Metres between two breaches in a wall, about; roads always lead through.
    #[serde(default = "Barrier::breaches")]
    pub breaches: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarrierKind {
    /// Of concrete, higher than a person. Closed except for gates and breaches.
    Wall,
    /// Ground that kills. Only its edge can be seen, and roads are clear.
    Mines,
}

/// Rivers too fast to swim at the -x and +x sides, and a wall of rock at the -z side. The +z side is
/// left to the last band, which is usually the sea.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    /// Metres from the end of the land to the middle of the rivers, about, and half of their width.
    #[serde(default = "Edge::inset")]
    pub inset: f32,
    #[serde(default = "Edge::half")]
    pub river_half: f32,
    /// Broken bridges over each river, with a road to each.
    #[serde(default)]
    pub bridges: usize,
    /// How high the wall rises above the country before it.
    #[serde(default = "Edge::wall")]
    pub wall: f32,
    /// Trails that go up the wall and end there.
    #[serde(default)]
    pub climbs: usize,
    /// Kind of place halfway up each trail; it should have no `count` of its own.
    #[serde(default)]
    pub refuge: Option<String>,
}

/// A height map from another program. It covers the whole land; below 0 is the sea.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heights {
    /// A 16-bit PNG, beside the recipe.
    pub file: String,
    /// Metres where it is black, and where it is white.
    #[serde(default)]
    pub low: f32,
    pub high: f32,
    #[serde(skip)]
    pub map: Option<Arc<HeightMap>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub name: String,
    /// Where it is purest: 0 at the -z edge, 1 at the +z edge. Between two bands one turns into the other.
    pub at: f32,
    /// Height above the sea in metres, before water has cut into it.
    pub height: f32,
    /// How far hills rise above valleys.
    #[serde(default)]
    pub relief: f32,
    /// Bumps and rocks that are too small for the map: 1 is usual.
    #[serde(default = "one")]
    pub rough: f32,
    /// Share covered by woods.
    #[serde(default)]
    pub woods: f32,
    /// Share of the open, level ground that is farmed.
    #[serde(default)]
    pub fields: f32,
    /// Trees with weights.
    #[serde(default)]
    pub trees: Vec<(String, f32)>,
    /// No trees above this height.
    #[serde(default = "Band::treeline")]
    pub treeline: f32,
    /// Bare stone between the plants, 0 to 1.
    #[serde(default)]
    pub stony: f32,
    /// How people build here: for a kind of house another one, such as `{"cottage": "mud_house"}`.
    #[serde(default)]
    pub houses: BTreeMap<String, String>,
    /// Names for places here. A name is used once; then numbers are added.
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Blocks with houses along every street, and a square.
    Streets,
    /// An old centre of closed blocks around a market square, and streets around it. See `old_town.rs`.
    OldTown,
    /// Houses along the roads that come through.
    Along,
    /// One yard with houses around it.
    Yard,
    /// As the plan of an island says.
    Laid,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub kind: String,
    pub count: usize,
    pub layout: Layout,
    pub radius: f32,
    /// Bands it may lie in; empty means all.
    #[serde(default)]
    pub bands: Vec<String>,
    /// Metres to the next place that is at least as large.
    pub apart: f32,
    /// People who live or lived in one, before the seed varies it.
    #[serde(default)]
    pub people: u32,
    /// Lies at the sea.
    #[serde(default)]
    pub harbour: bool,
    /// Gets a quay, a mole and jetties where its shore takes them, see `havens.rs`.
    #[serde(default)]
    pub quay: bool,
    /// Houses with weights.
    #[serde(default)]
    pub houses: Vec<(String, f32)>,
    /// Houses that stand once in each such place, the first ones in its middle.
    #[serde(default)]
    pub once: Vec<String>,
    /// Main road, side road or track that leads here.
    #[serde(default)]
    pub road: Road,
    /// Share of a street's length that is built up.
    #[serde(default = "Place::dense")]
    pub dense: f32,
    /// Grass and trees behind the houses instead of paving or crops up to the walls.
    #[serde(default)]
    pub yards: bool,
    /// For `old_town`: share of the radius that is the old centre.
    #[serde(default = "Place::core")]
    pub core: f32,
    /// Two boulevards that cross, and a wide ring road around the centre. Without it all streets are narrow.
    #[serde(default)]
    pub ring: bool,
    /// Tram lines along the boulevard from north to south and around the ring.
    #[serde(default)]
    pub tram: bool,
    /// An underground line below the boulevard from west to east.
    #[serde(default)]
    pub metro: bool,
    /// Smallest and largest side of the market square, between the middles of its streets.
    #[serde(default = "Place::market")]
    pub market: (f32, f32),
    /// Houses with weights that stand wall to wall around the blocks, those at the corners (as deep as wide; their
    /// second front is on the left of the first), and those around the square. All need `row`.
    /// The first of `once` is the church in the square, the second the town hall that looks at it.
    #[serde(default)]
    pub rows: Vec<(String, f32)>,
    #[serde(default)]
    pub corners: Vec<(String, f32)>,
    #[serde(default)]
    pub around_market: Vec<(String, f32)>,
    /// The same for what faces the boulevards and the ring, where it differs: rows and corners.
    #[serde(default)]
    pub avenue: Vec<(String, f32)>,
    #[serde(default)]
    pub avenue_corners: Vec<(String, f32)>,
    /// Rows outside of the ring, up to three quarters of the way out. Without them houses stand by themselves there.
    #[serde(default)]
    pub outer: Vec<(String, f32)>,
    /// For `old_town`: toward the edge, a house of `houses` named on the left gives way to the one on the right, more
    /// often the farther out, as a town passes into the country. Where both are the same in a band, nothing changes.
    /// A house that gave way never stands near one more than three times as high.
    #[serde(default)]
    pub outskirts: BTreeMap<String, String>,
    /// Houses that stand once each on the boulevards, in the middle of a side, the first ones nearest to the centre.
    #[serde(default)]
    pub grand: Vec<String>,
    /// Metres of pavement beside boulevards. From 5 on there is room for a row of trees.
    #[serde(default = "Place::pavement")]
    pub pavement: f32,
    /// How many metres lanes of the old centre bend aside at most. The houses follow in steps of a metre.
    #[serde(default)]
    pub bends: f32,
    /// In narrow blocks the row at the wider street is built first, so that boulevards have houses on both sides.
    #[serde(default)]
    pub fronts: bool,
    /// Share of the houses `along` a road that show it their gable, with the door on the side to a long yard. They also
    /// stand less in line then, with some set far back.
    #[serde(default)]
    pub gables: f32,
    /// What stands in the yards behind the houses `along` a road, with weights: barns, stables.
    #[serde(default)]
    pub behind: Vec<(String, f32)>,
    /// Metres from the middle of a place `along` a road that stay open, with grass and two large trees. 0: nothing.
    #[serde(default)]
    pub green: f32,
    /// For `laid`: stones on the ground between its houses.
    #[serde(default)]
    pub paved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Road {
    Track,
    #[default]
    Side,
    Main,
}
impl Road {
    pub const ALL: [Road; 3] = [Road::Track, Road::Side, Road::Main];
    /// Half of the width in metres.
    pub fn half(self) -> f32 {
        match self {
            Road::Track => 1.6,
            Road::Side => 2.6,
            Road::Main => 3.6,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Railway {
    /// Kinds of places with a station. The line runs through them from -z to +z.
    pub stations: Vec<String>,
    /// Most places on the line.
    #[serde(default = "Railway::most")]
    pub most: usize,
    /// House beside the line at each station.
    #[serde(default)]
    pub house: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct House {
    pub name: String,
    /// Another house that this is a variety of: scripts get that name as its kind, and this one as its style.
    #[serde(default)]
    pub like: Option<String>,
    /// Along the street and away from it.
    pub width: f32,
    pub depth: f32,
    /// To the eaves; only for the simple shape that is drawn far away.
    pub height: f32,
    /// Mesh files of the project that together are the house near the camera, its front along -z and the middle of
    /// its floor at the origin. The part `near_houses` draws them; walls get their color through the instance.
    #[serde(default)]
    pub near: Vec<String>,
    /// Mesh files of the same house as it stood before, for one that is a ruin now. Where a `Shroud3D` shows only a memory
    /// of the place they are drawn instead of `near`.
    #[serde(default)]
    pub was: Vec<String>,
    /// The simple roof slopes to all four sides and is so high.
    #[serde(default)]
    pub hip: Option<f32>,
    /// How steep the simple roof is: metres up for each to the ridge. Without it each house has its own, about 0.75 to 1.
    #[serde(default)]
    pub pitch: Option<f32>,
    /// The ridge runs back from the street, so the front has the gable.
    #[serde(default)]
    pub gabled: bool,
    /// Nobody can see through the house up to so many metres above its floor. What stands wholly behind it is not drawn.
    #[serde(default)]
    pub solid: Option<f32>,
    /// Flat for ruins and factories.
    #[serde(default)]
    pub flat: bool,
    /// The roof has fallen in: walls broken off unevenly around rubble.
    #[serde(default)]
    pub open: bool,
    /// Towers of the simple shape, so that a town keeps its outline from far away.
    #[serde(default)]
    pub towers: Vec<Tower>,
    /// Stands wall to wall with its neighbours: no windows at its sides, and the ridge runs along the street.
    #[serde(default)]
    pub row: bool,
    #[serde(default = "white")]
    pub walls: Vec<String>,
    #[serde(default = "tiles")]
    pub roof: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tower {
    /// From the middle of the house whose front looks along -z.
    pub at: (f32, f32),
    pub width: f32,
    pub height: f32,
    /// The roof over it, round as an onion or pointed.
    pub cap: f32,
    #[serde(default)]
    pub pointed: bool,
    /// Round from the ground up, as turrets at corners are.
    #[serde(default)]
    pub round: bool,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    pub name: String,
    pub height: f32,
    pub width: f32,
    /// Pointed at the top, as a spruce is.
    #[serde(default)]
    pub pointed: bool,
    /// Keeps its leaves in winter, so its branches are never seen and not made.
    #[serde(default)]
    pub evergreen: bool,
    /// Only beside rivers, as a willow.
    #[serde(default)]
    pub wet: bool,
    pub color: String,
    /// Standing at most this near to each other, on average.
    #[serde(default = "Tree::apart")]
    pub apart: f32,
}

fn one() -> f32 {
    1.0
}
fn white() -> Vec<String> {
    vec!["#d8cbb4".into()]
}
fn tiles() -> String {
    "#8a4a34".into()
}
impl Recipe {
    fn wander() -> f32 {
        0.055
    }
    fn river_from() -> f32 {
        9.0
    }
    pub fn parse(json: &str) -> Result<Recipe, String> {
        let r: Recipe = serde_json::from_str(json).map_err(|e| e.to_string())?;
        r.check()?;
        Ok(r)
    }
    /// Read the height map and the plans of islands, if the recipe has some. `read` gets names beside the recipe.
    pub fn load(&mut self, mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<(), String> {
        if let Some(h) = &mut self.heights {
            let bytes = read(&h.file).ok_or_else(|| format!("heights: there is no file {} beside the recipe", h.file))?;
            h.map = Some(Arc::new(HeightMap::from_png(&bytes, h.low, h.high).map_err(|e| format!("heights: {}: {e}", h.file))?));
        }
        if !self.flora.is_empty() {
            let bytes = read(&self.flora).ok_or_else(|| format!("flora: there is no file {} beside the recipe", self.flora))?;
            let mut flora = crate::flora::Flora::read(&bytes).map_err(|e| format!("flora: {}: {e}", self.flora))?;
            if !flora.shapes.is_empty() {
                let bytes = read(&flora.shapes).ok_or_else(|| format!("flora: there is no file {} beside the recipe", flora.shapes))?;
                flora.shape(&bytes).map_err(|e| format!("flora: {}: {e}", flora.shapes))?;
            }
            self.wild = Some(Arc::new(flora));
        }
        for k in 0..self.islands.len() {
            let i = &self.islands[k];
            let wrong = |e: String| format!("islands: {}: {e}", i.plan);
            let bytes = read(&i.plan).ok_or_else(|| wrong("there is no such file beside the recipe".into()))?;
            let plan = crate::island::Plan::read(&bytes, &mut read).map_err(wrong)?;
            for s in &plan.sites {
                if !self.places.iter().any(|p| p.kind == s.kind && p.layout == Layout::Laid) {
                    return Err(wrong(format!("place `{}` is not declared with the layout `laid`", s.kind)));
                }
            }
            if let Some(h) = plan.houses.iter().find(|h| !self.houses.iter().any(|o| o.name == h.0)) {
                return Err(wrong(format!("house `{}` is not declared", h.0)));
            }
            // Behind all others, where no place on the mainland ever comes to.
            self.bands.push(Band { at: 100.0 + k as f32, height: 0.0, relief: 0.0, ..i.band.clone() });
            self.islands[k].laid = Some(Arc::new(plan));
        }
        Ok(())
    }
    /// The bands of the land itself, without those of islands.
    pub fn mainland(&self) -> &[Band] {
        &self.bands[..self.bands.len() - self.islands.iter().filter(|i| i.laid.is_some()).count()]
    }
    /// Find the place in the sea for each island. The same seed always gives the same.
    pub fn berth(&mut self, seed: u64) {
        for k in 0..self.islands.len().min(self.bands.len() - self.mainland().len()) {
            let sea = crate::relief::Sea::new(self, seed);
            let size = self.size as f64 / 2.0;
            let taken = |lo: DVec2, hi: DVec2| {
                let hits = |a: DVec2, b: DVec2| lo.cmple(b).all() && hi.cmpge(a).all();
                lo.min_element() < -size + 60.0 || hi.max_element() > size - 60.0 || self.floors.iter().any(|f| { let (m, h) = (DVec2::from(f.at), DVec2::from(f.size) / 2.0 + 100.0); hits(m - h, m + h) })
                    || self.islands[..k].iter().any(|i| { let h = DVec2::from(i.laid.as_ref().map_or((0.0, 0.0), |l| l.size)) / 2.0; hits(i.at - h, i.at + h) })
            };
            let at = crate::island::berth(&self.islands[k], |p| sea.is_at(p), taken);
            self.islands[k].at = at;
        }
    }
    fn check(&self) -> Result<(), String> {
        if let Some(c) = &self.copses {
            // A copse is looked for in its own square and the ones around it, so it must not reach farther.
            if !(c.apart >= 40.0 && c.radius.0 > 0.0 && c.radius.1 >= c.radius.0 && c.radius.1 * 2.6 < c.apart) {
                return Err("copses: apart is at least 40, and the largest radius less than apart / 2.6".into());
            }
        }
        let known = |what: &str, name: &str, all: Vec<&str>| {
            if all.contains(&name) { Ok(()) } else { Err(format!("{what} `{name}` is not declared; there are {}", all.join(", "))) }
        };
        if !(1000.0..=60_000.0).contains(&self.size) {
            return Err(format!("size must be 1000 to 60000 metres, got {}", self.size));
        }
        if self.heights.as_ref().is_some_and(|h| h.high <= h.low) {
            return Err("heights: `high` must be more than `low`".into());
        }
        if self.bands.is_empty() {
            return Err("bands: at least one is needed".into());
        }
        if self.bands.windows(2).any(|b| b[0].at >= b[1].at) {
            return Err("bands: `at` must grow from one band to the next".into());
        }
        for t in self.bands.iter().chain(self.islands.iter().map(|i| &i.band)).flat_map(|b| &b.trees) {
            known("tree", &t.0, self.trees.iter().map(|t| &*t.name).collect())?;
        }
        for p in &self.places {
            for b in &p.bands {
                known("band", b, self.bands.iter().map(|b| &*b.name).collect())?;
            }
            for h in p.houses.iter().chain(&p.rows).chain(&p.corners).chain(&p.around_market).chain(&p.avenue).chain(&p.avenue_corners).chain(&p.outer).map(|h| &h.0).chain(&p.once).chain(&p.grand).chain(p.outskirts.iter().flat_map(|(a, b)| [a, b])) {
                known("house", h, self.houses.iter().map(|h| &*h.name).collect())?;
            }
            for h in p.rows.iter().chain(&p.corners).chain(&p.around_market).chain(&p.avenue).chain(&p.avenue_corners).chain(&p.outer) {
                // What stands there by the custom of a band has to fit as well.
                for h in std::iter::once(&h.0).chain(self.bands.iter().filter_map(|b| b.houses.get(&h.0))) {
                    let h = &self.houses[self.houses.iter().position(|o| o.name == *h).ok_or_else(|| format!("house `{h}` is not declared"))?];
                    if !h.row || h.width % 2.0 != 0.0 || h.depth % 2.0 != 0.0 {
                        return Err(format!("house `{}` stands in a row: it needs `row`, and an even width and depth", h.name));
                    }
                }
            }
            for h in p.corners.iter().chain(&p.avenue_corners).map(|h| &self.houses[self.house(&h.0)]).filter(|h| h.width != h.depth) {
                return Err(format!("house `{}` stands at corners: it must be as deep as it is wide", h.name));
            }
            if p.layout == Layout::OldTown && (p.rows.is_empty() || p.houses.is_empty()) {
                return Err(format!("place `{}`: an old town needs `rows` and `houses`", p.kind));
            }
        }
        for h in self.bands.iter().chain(self.islands.iter().map(|i| &i.band)).flat_map(|b| b.houses.iter().flat_map(|(a, b)| [a, b])).chain(self.houses.iter().filter_map(|h| h.like.as_ref())) {
            known("house", h, self.houses.iter().map(|h| &*h.name).collect())?;
        }
        if let Some(e) = &self.edge {
            if self.heights.is_some() {
                return Err("edge: only without `heights`, a picture has its own edges".into());
            }
            if e.inset < e.river_half * 4.0 || e.inset * 6.0 > self.size || !(10.0..=120.0).contains(&e.river_half) || !(0.0..=3000.0).contains(&e.wall) {
                return Err("edge: `river_half` must be 10 to 120, `inset` at least four times that and at most a sixth of the size, `wall` up to 3000".into());
            }
        }
        for s in self.edge.iter().filter_map(|e| e.refuge.as_ref()) {
            known("place", s, self.places.iter().map(|p| &*p.kind).collect())?;
        }
        for b in &self.barriers {
            for n in [&b.between.0, &b.between.1] {
                known("band", n, self.bands.iter().map(|b| &*b.name).collect())?;
            }
        }
        if !(0.0..=1.0).contains(&self.bridges_down) {
            return Err("bridges_down: a share, 0 to 1".into());
        }
        for b in self.forests.iter().flat_map(|f| &f.bands) {
            known("band", b, self.bands.iter().map(|b| &*b.name).collect())?;
        }
        if !self.islands.is_empty() && self.heights.is_some() {
            return Err("islands: only without `heights`, a picture has its own".into());
        }
        for s in self.railway.iter().flat_map(|r| &r.stations) {
            known("place", s, self.places.iter().map(|p| &*p.kind).collect())?;
        }
        if let Some(h) = self.railway.as_ref().and_then(|r| r.house.as_ref()) {
            known("house", h, self.houses.iter().map(|h| &*h.name).collect())?;
        }
        for c in self.houses.iter().flat_map(|h| h.walls.iter().chain([&h.roof])).chain(self.trees.iter().map(|t| &t.color)) {
            mote_core::value::parse_color(c).ok_or_else(|| format!("`{c}` is no color"))?;
        }
        Ok(())
    }
    pub fn house(&self, name: &str) -> usize {
        self.houses.iter().position(|h| h.name == name).expect("checked")
    }
    /// What is built in a band where a place asks for some kind of house.
    pub fn house_in(&self, band: usize, kind: usize) -> usize {
        self.bands[band].houses.get(&self.houses[kind].name).map_or(kind, |h| self.house(h))
    }
    pub fn tree(&self, name: &str) -> usize {
        self.trees.iter().position(|t| t.name == name).expect("checked")
    }
}
impl Barrier {
    fn width() -> f32 {
        180.0
    }
    fn breaches() -> f32 {
        4000.0
    }
}
impl Edge {
    fn inset() -> f32 {
        1100.0
    }
    fn half() -> f32 {
        60.0
    }
    fn wall() -> f32 {
        1000.0
    }
}
impl Band {
    fn treeline() -> f32 {
        1e9
    }
}
impl Place {
    fn dense() -> f32 {
        0.85
    }
    fn core() -> f32 {
        0.6
    }
    fn pavement() -> f32 {
        3.4
    }
    fn market() -> (f32, f32) {
        (56.0, 70.0)
    }
}
impl Railway {
    fn most() -> usize {
        8
    }
}
impl Tree {
    fn apart() -> f32 {
        7.0
    }
}
