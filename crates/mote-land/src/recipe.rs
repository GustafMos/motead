//! What a landscape is made from: a JSON file in the project. See `docs/LAND.md`.

use crate::heights::HeightMap;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// Metres from edge to edge. The middle of the land is the middle of the world.
    pub size: f32,
    /// Kinds of country from the -z edge to the +z edge.
    pub bands: Vec<Band>,
    /// The land's shape from a picture. The bands then only say what grows and stands where.
    #[serde(default)]
    pub heights: Option<Heights>,
    /// Land that a river needs above it before it is drawn, in square kilometres.
    #[serde(default = "Recipe::river_from")]
    pub river_from: f32,
    #[serde(default)]
    pub places: Vec<Place>,
    #[serde(default)]
    pub railway: Option<Railway>,
    /// What houses exist; places pick from them by name.
    #[serde(default)]
    pub houses: Vec<House>,
    /// Kinds of trees; bands pick from them by name.
    #[serde(default)]
    pub trees: Vec<Tree>,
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
    /// Names for places here. A name is used once; then numbers are added.
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Blocks with houses along every street, and a square.
    Streets,
    /// Houses along the roads that come through.
    Along,
    /// One yard with houses around it.
    Yard,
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
    /// Along the street and away from it.
    pub width: f32,
    pub depth: f32,
    /// To the eaves; only for the simple shape that is drawn far away.
    pub height: f32,
    /// Mesh files of the project that together are the house near the camera, its front along -z and the middle of
    /// its floor at the origin. The part `near_houses` draws them; walls get their color through the instance.
    #[serde(default)]
    pub near: Vec<String>,
    /// The simple roof slopes to all four sides and is so high.
    #[serde(default)]
    pub hip: Option<f32>,
    /// Flat for ruins and factories.
    #[serde(default)]
    pub flat: bool,
    #[serde(default = "white")]
    pub walls: Vec<String>,
    #[serde(default = "tiles")]
    pub roof: String,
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
    fn river_from() -> f32 {
        9.0
    }
    pub fn parse(json: &str) -> Result<Recipe, String> {
        let r: Recipe = serde_json::from_str(json).map_err(|e| e.to_string())?;
        r.check()?;
        Ok(r)
    }
    /// Read the height map, if the recipe has one. `read` gets names beside the recipe.
    pub fn load(&mut self, read: impl FnOnce(&str) -> Option<Vec<u8>>) -> Result<(), String> {
        if let Some(h) = &mut self.heights {
            let bytes = read(&h.file).ok_or_else(|| format!("heights: there is no file {} beside the recipe", h.file))?;
            h.map = Some(Arc::new(HeightMap::from_png(&bytes, h.low, h.high).map_err(|e| format!("heights: {}: {e}", h.file))?));
        }
        Ok(())
    }
    fn check(&self) -> Result<(), String> {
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
        for t in self.bands.iter().flat_map(|b| &b.trees) {
            known("tree", &t.0, self.trees.iter().map(|t| &*t.name).collect())?;
        }
        for p in &self.places {
            for b in &p.bands {
                known("band", b, self.bands.iter().map(|b| &*b.name).collect())?;
            }
            for h in p.houses.iter().map(|h| &h.0).chain(&p.once) {
                known("house", h, self.houses.iter().map(|h| &*h.name).collect())?;
            }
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
    pub fn tree(&self, name: &str) -> usize {
        self.trees.iter().position(|t| t.name == name).expect("checked")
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
