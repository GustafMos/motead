//! Wild plants by name: each kind grows in patches where the ground suits it, and in its part of the year.
//!
//! The land is divided into squares of [`CELL`] metres, and each square may hold one patch. Where it lies and what
//! grows there follows from the seed and the ground, so what is drawn and what `land.flora` tells is the same.

use crate::floor::{needles, passage};
use crate::ground::{Land, Surface};
use crate::noise::{lerp, noise, smoothstep, Rng};
use mote_core::glam::DVec2;
use serde::Deserialize;

/// Metres from one place for a patch to the next.
pub const CELL: f64 = 14.0;
/// No patch reaches farther than this.
pub const WIDEST: f32 = 6.0;

/// What a plant wants around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    /// Open grass.
    Meadow,
    /// The strip beside a field.
    Field,
    /// Beside roads and tracks.
    Road,
    /// Close to houses, but not between paving stones.
    House,
    /// Under trees with leaves.
    Woods,
    /// Under conifers.
    Conifers,
    /// Where a wood begins or thins out.
    Glade,
    /// Near a river.
    Water,
    /// Between bare stones.
    Stony,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Species {
    pub name: String,
    /// Where it grows, with weights.
    pub on: Vec<(Spot, f32)>,
    /// Lowest and highest place in metres above the sea.
    #[serde(default = "Species::anywhere")]
    pub heights: (f32, f32),
    /// When it can be seen, in quarters of a year as the game counts them, 0 to 4. The end may lie before the beginning:
    /// `[3.2, 0.9]` goes over the turn of the year. The shader hides it for the rest.
    #[serde(default = "Species::always")]
    pub season: (f32, f32),
    /// Smallest and largest patch.
    #[serde(default = "Species::radius")]
    pub radius: (f32, f32),
    /// How many plants stand on 10 square metres.
    #[serde(default = "Species::dense")]
    pub dense: f32,
    /// Metres high, smallest and largest, and how wide against that.
    pub high: (f32, f32),
    #[serde(default = "Species::wide")]
    pub wide: f32,
    /// It lies on the ground like a cushion; `high` is then how far it reaches across.
    #[serde(default)]
    pub flat: bool,
}
impl Species {
    fn anywhere() -> (f32, f32) {
        (0.0, 5000.0)
    }
    fn always() -> (f32, f32) {
        (0.0, 4.0)
    }
    fn radius() -> (f32, f32) {
        (1.2, 3.2)
    }
    fn dense() -> f32 {
        10.0
    }
    fn wide() -> f32 {
        1.0
    }
}

/// The file that a recipe names with `flora`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flora {
    /// Share of the places for a patch that have one, where the ground suits something well.
    pub share: f32,
    /// Their order is their number in the shader, so new ones belong at the end.
    pub species: Vec<Species>,
    /// A JSON file beside the recipe with modelled plants, see [`Shape`]: lists of them by the name of the species. A species
    /// without any is drawn as cards.
    #[serde(default)]
    pub shapes: String,
    /// What that file holds, by the number of the species.
    #[serde(skip)]
    pub forms: Vec<Vec<Shape>>,
}

/// A modelled plant, one unit high, which stands on 0 with y up.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// Eight whole numbers for each: its place times 1000, its normal times 100, a number for the shader from 0 to 99 that
    /// tells what it is a part of, and how much light comes there, 0 to 100.
    pub vertices: Vec<i16>,
    /// Triangles close by, a little farther off, farther off, and for far away. A file may leave out the second.
    pub levels: Vec<Vec<u32>>,
    /// The vertices that the last two levels need, and those levels with them, for squares that are farther off.
    #[serde(skip)]
    pub far: (Vec<i16>, [Vec<u32>; 2]),
}
impl Shape {
    fn part(&mut self) {
        if self.levels.len() == 3 {
            self.levels.insert(1, self.levels[0].clone());
        }
        let used: std::collections::BTreeSet<u32> = self.levels[2..].iter().flatten().copied().collect();
        let new: std::collections::BTreeMap<u32, u32> = used.iter().zip(0..).map(|(i, n)| (*i, n)).collect();
        let vertices = used.iter().flat_map(|i| self.vertices[*i as usize * 8..][..8].iter().copied()).collect();
        self.far = (vertices, [2, 3].map(|k| self.levels[k].iter().map(|i| new[i]).collect()));
    }
}
impl Flora {
    pub fn read(bytes: &[u8]) -> Result<Flora, String> {
        let f: Flora = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if f.species.len() > 255 {
            return Err("at most 255 species".into());
        }
        for s in &f.species {
            if s.radius.1 > WIDEST || s.radius.0 <= 0.0 || s.radius.0 > s.radius.1 {
                return Err(format!("{}: radius must be more than 0 and at most {WIDEST}, the smaller first", s.name));
            }
            if ![s.season.0, s.season.1].iter().all(|v| (0.0..=4.0).contains(v)) {
                return Err(format!("{}: season must be from 0 to 4", s.name));
            }
        }
        Ok(f)
    }
    /// Take the modelled plants from the file `shapes` names.
    pub fn shape(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut all: std::collections::BTreeMap<String, Vec<Shape>> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        for (name, shapes) in &all {
            for s in shapes {
                let many = s.vertices.len() / 8;
                if !(3..=4).contains(&s.levels.len()) {
                    return Err(format!("{name}: `levels` must be three or four lists of triangles, not {}", s.levels.len()));
                }
                if s.vertices.len() % 8 != 0 || s.levels.iter().any(|l| l.len() % 3 != 0 || l.iter().any(|i| *i as usize >= many)) {
                    return Err(format!("{name}: every vertex has 8 numbers, and every triangle 3 vertices that exist"));
                }
                if s.vertices.chunks_exact(8).any(|v| !(0..100).contains(&v[6]) || !(0..=100).contains(&v[7])) {
                    return Err(format!("{name}: the part must be from 0 to 99 and the light from 0 to 100"));
                }
            }
        }
        all.values_mut().flatten().for_each(Shape::part);
        self.forms = self.species.iter().map(|s| all.remove(&s.name).unwrap_or_default()).collect();
        match all.into_keys().next() {
            Some(name) => Err(format!("there is no species {name}")),
            None => Ok(()),
        }
    }
}

/// Plants of one kind that stand together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    /// The same for ever: its square.
    pub id: i64,
    pub kind: usize,
    pub at: DVec2,
    pub y: f32,
    pub radius: f32,
    pub plants: u32,
}
impl Patch {
    fn id_of(x: i64, z: i64) -> i64 {
        (x + (1 << 20)) << 21 | (z + (1 << 20))
    }
    fn cell_of(id: i64) -> (i64, i64) {
        ((id >> 21) - (1 << 20), (id & ((1 << 21) - 1)) - (1 << 20))
    }
    /// Where its plants stand, the same ones first however many are asked for, and a source of numbers for each.
    pub fn stand(self, seed: u64) -> impl Iterator<Item = (DVec2, Rng)> {
        let (x, z) = Patch::cell_of(self.id);
        (0..self.plants).map(move |i| {
            let mut rng = Rng::new(seed ^ 371 ^ (i as u64) << 20, x, z);
            // Thick in the middle, and single ones at the edge.
            let (turn, far) = (rng.range(0.0, std::f32::consts::TAU), rng.f().powf(0.62) * self.radius);
            let (sin, cos) = libm::sincosf(turn);
            (self.at + DVec2::new((cos * far) as f64, (sin * far * 0.8) as f64), rng)
        })
    }
}

/// How well the ground at the first point of `s` suits each kind of spot.
fn suits(land: &Land, s: &Surface, p: DVec2, spot: Spot) -> f32 {
    let (woods, river, road, stony) = (s.woods[0], s.river[0], s.road[0], s.stony[0]);
    let field = s.crop[0] > 0.0;
    let open = smoothstep(0.24, 0.1, woods);
    match spot {
        Spot::Meadow => open * smoothstep(3.0, 7.0, road) * (1.0 - stony * 0.6),
        Spot::Field => if field { smoothstep(-5.0, -2.5, s.hedge[0]) * open } else { 0.0 },
        Spot::Road => smoothstep(7.0, 3.0, road) * open,
        Spot::House => {
            let near = land.near_houses.within(p - 14.0, p + 14.0).into_iter().map(|i| land.houses[i as usize].distance(p)).fold(f32::MAX, f32::min);
            smoothstep(14.0, 6.0, near)
        }
        Spot::Woods => smoothstep(0.35, 0.55, woods) * (1.0 - needles(land, p)),
        Spot::Conifers => smoothstep(0.35, 0.55, woods) * needles(land, p),
        Spot::Glade => smoothstep(0.08, 0.2, woods) * smoothstep(0.5, 0.32, woods),
        Spot::Water => smoothstep(24.0, 9.0, river),
        Spot::Stony => smoothstep(0.35, 0.7, stony) * open,
    }
}

impl Land {
    /// The patch in one square, if something grows there.
    fn patch(&self, x: i64, z: i64) -> Option<Patch> {
        let flora = self.recipe.wild.as_ref()?;
        let mut rng = Rng::new(self.seed ^ 370, x, z);
        // Most squares end here, before anything is asked of the ground.
        let luck = rng.f();
        if luck >= flora.share {
            return None;
        }
        let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * CELL;
        let s = self.surface(at, 2.0, 2, crate::ground::For::Sight);
        let y = s.height[0];
        // Not in water, on roads, in streets or in the corn.
        if s.river[0] < 1.0 || y < 1.4 || s.road[0] < 0.9 || s.paved[0] > 0.12 || s.slope(at) > 0.85 || s.crop[0] > 0.0 && s.hedge[0] > 0.0 {
            return None;
        }
        if s.woods[0] > 0.4 && passage(self.seed, at) || self.built().has_floor(at, 1.0) {
            return None;
        }
        let weigh = |k: usize| {
            let kind = &flora.species[k];
            let edge = 40.0;
            let high = smoothstep(kind.heights.0 - edge, kind.heights.0 + edge, y) * smoothstep(kind.heights.1 + edge, kind.heights.1 - edge, y);
            if high <= 0.0 {
                return 0.0;
            }
            let ground: f32 = kind.on.iter().map(|(spot, w)| suits(self, &s, at, *spot) * w).sum();
            // Every kind has valleys where it is common, and others where one looks for it in vain.
            let here = smoothstep(-0.45, 0.45, noise(self.seed ^ 372 ^ (k as u64) << 12, at.x / 620.0, at.y / 620.0));
            high * ground * lerp(0.06, 1.7, here)
        };
        let weights: Vec<f32> = (0..flora.species.len()).map(weigh).collect();
        let all: f32 = weights.iter().sum();
        // Where little grows well, little grows.
        if all < 0.02 || luck >= flora.share * (all * 1.4).min(1.0) {
            return None;
        }
        let kind = rng.weighted(weights.iter().copied());
        let of = &flora.species[kind];
        let radius = rng.range(of.radius.0, of.radius.1);
        let plants = (radius * radius * 2.5 * of.dense / 10.0 * rng.range(0.7, 1.2)).round().max(1.0) as u32;
        Some(Patch { id: Patch::id_of(x, z), kind, at, y, radius, plants })
    }
    /// All patches whose middle lies in a box.
    pub fn flora(&self, lo: DVec2, hi: DVec2) -> Vec<Patch> {
        if self.recipe.wild.is_none() {
            return vec![];
        }
        let (a, b) = ((lo / CELL).floor(), (hi / CELL).floor());
        (a.y as i64..=b.y as i64).flat_map(|z| (a.x as i64..=b.x as i64).map(move |x| (x, z))).filter_map(|(x, z)| self.patch(x, z)).filter(|p| p.at.cmpge(lo).all() && p.at.cmplt(hi).all()).collect()
    }
    /// The patch with this number.
    pub fn patch_of(&self, id: i64) -> Option<Patch> {
        let (x, z) = Patch::cell_of(id);
        self.patch(x, z).filter(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flora() -> Flora {
        Flora::read(br#"{"share": 0.5, "shapes": "shapes.json", "species": [{"name": "yarrow", "on": [["meadow", 1]], "season": [0, 4], "high": [0.4, 0.7]}, {"name": "mint", "on": [["water", 1]], "season": [0, 4], "high": [0.2, 0.4]}]}"#).unwrap()
    }
    const CORNERS: &str = "0,0,0, 0,0,100, 12,60, 100,0,0, 0,0,100, 12,60, 0,1000,0, 0,0,100, 40,100";

    #[test]
    fn modelled_plants_go_to_their_species() {
        let mut f = flora();
        f.shape(format!(r#"{{"mint": [{{"vertices": [{CORNERS}], "levels": [[0,1,2],[0,1,2],[]]}}]}}"#).as_bytes()).unwrap();
        assert!(f.forms[0].is_empty());
        assert_eq!(f.forms[1][0].vertices.len(), 24);
        f.shape(format!(r#"{{"mint": [{{"vertices": [{CORNERS}, {CORNERS}], "levels": [[0,1,2],[3,4,5],[]]}}]}}"#).as_bytes()).unwrap();
        assert_eq!(f.forms[1][0].levels, [vec![0, 1, 2], vec![0, 1, 2], vec![3, 4, 5], vec![]], "without a second one the first stays a little longer");
        let far = &f.forms[1][0].far;
        assert_eq!((far.0.len(), &far.1[0]), (24, &vec![0, 1, 2]), "only what is seen from afar");
    }

    #[test]
    fn a_wrong_file_of_shapes_says_what_is_wrong() {
        let say = |name: &str, vertices: &str, near: &str| flora().shape(format!(r#"{{"{name}": [{{"vertices": [{vertices}], "levels": [[{near}],[],[]]}}]}}"#).as_bytes()).unwrap_err();
        assert!(say("nettle", CORNERS, "0,1,2").contains("no species nettle"));
        assert!(say("mint", CORNERS, "0,1,3").contains("vertices that exist"));
        let short = format!(r#"{{"mint": [{{"vertices": [{CORNERS}], "levels": [[0,1,2],[]]}}]}}"#);
        assert!(flora().shape(short.as_bytes()).unwrap_err().contains("three or four lists"));
        assert!(say("mint", "0,0,0, 0,0,100, 100,60", "").contains("from 0 to 99"));
    }
}
