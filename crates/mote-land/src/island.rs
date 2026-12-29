//! Islands that somebody has drawn, laid into the open sea. A picture gives their shape, another one what grows there,
//! and a plan everything that people have built. See `islands` in `docs/LAND.md`.

use crate::bins::{to_line, Bins};
use crate::heights::HeightMap;
use crate::noise::{lerp, smoothstep};
use crate::recipe::{Island, Road};
use mote_core::glam::{DVec2, DVec3};
use serde::Deserialize;
use std::sync::Arc;

/// Metres at the edge of the plan over which the sea around it goes over into its own.
const SHELF: f64 = 260.0;

/// Everything about an island besides the band it belongs to. Places are metres from its middle.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Metres that the pictures cover along x and z.
    pub size: (f64, f64),
    pub heights: crate::recipe::Heights,
    /// A colored picture: red bare stone, green woods, blue fields.
    pub cover: String,
    #[serde(default)]
    pub sites: Vec<PlanSite>,
    #[serde(default)]
    pub roads: Vec<PlanRoad>,
    /// Paved streets inside places.
    #[serde(default)]
    pub streets: Vec<Strip>,
    /// Level strips of masonry: quays and moles.
    #[serde(default)]
    pub levels: Vec<Strip>,
    /// Alleys between walls that climb: where they do, steps lead from `a` to `b`, or down.
    #[serde(default)]
    pub steps: Vec<Strip>,
    #[serde(default)]
    pub vines: Vec<Vineyard>,
    /// Kind, x, z, quarter turns as in [`crate::town::House`], and number of the site.
    #[serde(default)]
    pub houses: Vec<(String, f64, f64, u8, usize)>,
    /// Dry stone walls as lines of points.
    #[serde(default)]
    pub walls: Vec<Vec<(f64, f64)>>,
    /// Where no boulders lie, for example around boats on a beach: x, z and metres around it. Quays and moles have none anyway.
    #[serde(default)]
    pub clear: Vec<(f64, f64, f64)>,
    #[serde(skip)]
    pub ground: Vec<[u8; 3]>,
}
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSite {
    /// Kind of place, with the layout `laid`.
    pub kind: String,
    pub name: String,
    pub at: (f64, f64),
    pub radius: f32,
    pub people: u32,
}
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanRoad {
    pub kind: Road,
    pub points: Vec<(f64, f64)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strip {
    pub a: (f64, f64),
    pub b: (f64, f64),
    /// Half of its width.
    pub half: f32,
    /// Height of its surface.
    #[serde(default)]
    pub y: f32,
}
/// Quays, moles and jetties that lie near each other, in metres from a middle.
pub struct Masonry {
    pub at: DVec2,
    pub strips: Vec<Strip>,
    near: Bins,
    lo: DVec2,
    hi: DVec2,
}

impl Masonry {
    pub fn new(at: DVec2, strips: Vec<Strip>) -> Masonry {
        let mut near = Bins::default();
        let (mut lo, mut hi) = (at, at);
        for (k, s) in strips.iter().enumerate() {
            let (a, b) = (at + DVec2::from(s.a), at + DVec2::from(s.b));
            near.add_line(a, b, s.half as f64 + 6.0, k);
            (lo, hi) = (lo.min(a.min(b) - s.half as f64 - 6.0), hi.max(a.max(b) + s.half as f64 + 6.0));
        }
        Masonry { at, strips, near, lo, hi }
    }
    pub fn touches(&self, lo: DVec2, hi: DVec2) -> bool {
        self.hi.cmpge(lo).all() && self.lo.cmple(hi).all()
    }
    /// The strips whose squares a box touches.
    pub fn within(&self, lo: DVec2, hi: DVec2) -> Vec<u32> {
        self.near.within(lo, hi)
    }
    /// Metres to the edge of the nearest quay or mole, negative on it, and its height.
    pub fn level(&self, p: DVec2) -> Option<(f32, f32)> {
        self.near.at(p).iter().map(|k| {
            let s = &self.strips[*k as usize];
            (to_line(p, self.at + DVec2::from(s.a), self.at + DVec2::from(s.b)).0 - s.half, s.y)
        }).min_by(|a, b| a.0.total_cmp(&b.0))
    }
    /// Whether a quay or a mole lies between two places in the water.
    pub fn between(&self, p: DVec2, q: DVec2) -> bool {
        self.touches(p.min(q), p.max(q)) && self.near.within(p.min(q), p.max(q)).into_iter().any(|k| {
            let s = &self.strips[k as usize];
            let (a, b) = (self.at + DVec2::from(s.a), self.at + DVec2::from(s.b));
            let side = |a: DVec2, b: DVec2, p: DVec2| (b - a).perp_dot(p - a);
            side(a, b, p) * side(a, b, q) < 0.0 && side(p, q, a) * side(p, q, b) < 0.0
        })
    }
}

/// Rows of vines on a turned rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vineyard {
    pub at: (f64, f64),
    pub half: (f64, f64),
    /// Degrees; the rows run along its second side.
    pub turn: f64,
}
impl Vineyard {
    /// Its directions: across the rows and along them.
    pub fn axes(&self) -> (DVec2, DVec2) {
        let (sin, cos) = libm::sincos(self.turn.to_radians());
        (DVec2::new(cos, sin), DVec2::new(-sin, cos))
    }
    /// Metres to its edge, positive inside. `p` from the middle of the island.
    pub fn inside(&self, p: DVec2) -> f64 {
        let ((across, along), q) = (self.axes(), p - DVec2::from(self.at));
        (self.half.0 - q.dot(across).abs()).min(self.half.1 - q.dot(along).abs())
    }
}

impl Plan {
    pub fn read(json: &[u8], read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<Plan, String> {
        let mut p: Plan = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let mut file = |f: &str| read(f).ok_or_else(|| format!("there is no file {f} beside the recipe"));
        let map = HeightMap::from_png(&file(&p.heights.file)?, p.heights.low, p.heights.high).map_err(|e| format!("{}: {e}", p.heights.file))?;
        p.ground = colors(&file(&p.cover)?, (map.wide, map.high)).map_err(|e| format!("{}: {e}", p.cover))?;
        p.heights.map = Some(Arc::new(map));
        if let Some(h) = p.houses.iter().find(|h| h.4 >= p.sites.len()) {
            return Err(format!("a house belongs to site {}, and there are {}", h.4, p.sites.len()));
        }
        if p.roads.iter().any(|r| r.points.len() < 2) {
            return Err("a road needs two points".into());
        }
        Ok(p)
    }
    fn map(&self) -> &HeightMap {
        self.heights.map.as_ref().expect("read with the plan")
    }
}

fn colors(bytes: &[u8], (wide, high): (usize, usize)) -> Result<Vec<[u8; 3]>, String> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let mut data = vec![0; r.output_buffer_size().ok_or("the picture is too large")?];
    let i = r.next_frame(&mut data).map_err(|e| e.to_string())?;
    if (i.width as usize, i.height as usize) != (wide, high) || i.color_type.samples() < 3 {
        return Err(format!("needs colors and the size of the heights, {wide} x {high}"));
    }
    let step = i.color_type.samples();
    Ok((0..wide * high).map(|k| { let p = k / wide * i.line_size + k % wide * step; [data[p], data[p + 1], data[p + 2]] }).collect())
}

/// An island where it lies.
pub struct Isle {
    pub plan: Arc<Plan>,
    /// Its middle.
    pub at: DVec2,
    /// Its band in the recipe.
    pub band: usize,
    /// How rough the ground is between the points of its picture.
    pub rough: f32,
    /// Pieces of dry stone walls, in the world.
    pub walls: Vec<(DVec2, DVec2)>,
    pub near_walls: Bins,
    pub near_vines: Bins,
    pub masonry: Masonry,
    pub near_steps: Bins,
}

impl Isle {
    pub fn new(i: &Island, band: usize) -> Isle {
        let plan = i.laid.clone().expect("read with the recipe");
        let at = i.at;
        let walls: Vec<_> = plan.walls.iter().flat_map(|w| w.windows(2)).map(|w| (at + DVec2::from(w[0]), at + DVec2::from(w[1]))).collect();
        let (mut near_walls, mut near_vines, mut near_steps) = (Bins::default(), Bins::default(), Bins::default());
        for (k, w) in walls.iter().enumerate() {
            near_walls.add_line(w.0, w.1, 3.0, k);
        }
        for (k, v) in plan.vines.iter().enumerate() {
            let (m, far) = (at + DVec2::from(v.at), DVec2::from(v.half).length() + 6.0);
            near_vines.add(m - far, m + far, k);
        }
        let masonry = Masonry::new(at, plan.levels.clone());
        for (k, s) in plan.steps.iter().enumerate() {
            near_steps.add_line(at + DVec2::from(s.a), at + DVec2::from(s.b), s.half as f64, k);
        }
        Isle { plan, at, band, rough: i.rough, walls, near_walls, near_vines, masonry, near_steps }
    }
    pub fn half(&self) -> DVec2 {
        DVec2::from(self.plan.size) / 2.0
    }
    pub fn touches(&self, lo: DVec2, hi: DVec2) -> bool {
        (self.at + self.half()).cmpge(lo).all() && (self.at - self.half()).cmple(hi).all()
    }
    /// How much of what is at a place comes from the plan, 0 outside to 1.
    pub fn share(&self, p: DVec2) -> f32 {
        let d = self.half() - (p - self.at).abs();
        smoothstep(0.0, SHELF as f32, d.min_element() as f32)
    }
    /// Place in the pictures.
    fn cell(&self, p: DVec2) -> (usize, usize, f32, f32) {
        let m = self.plan.map();
        let q = ((p - self.at) / DVec2::from(self.plan.size) + 0.5).clamp(DVec2::ZERO, DVec2::ONE) * DVec2::new((m.wide - 1) as f64, (m.high - 1) as f64);
        let (x, z) = ((q.x as usize).min(m.wide - 2), (q.y as usize).min(m.high - 2));
        (x, z, (q.x - x as f64) as f32, (q.y - z as f64) as f32)
    }
    /// Height, rounded between the points of the picture.
    pub fn height(&self, p: DVec2) -> f32 {
        let (x, z, u, v) = self.cell(p);
        let m = self.plan.map();
        let w = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            [(1.0 - t).powi(3) / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0]
        };
        let (wx, wz) = (w(u), w(v));
        (0..4).map(|j| {
            let row = (z + j).saturating_sub(1).min(m.high - 1) * m.wide;
            wz[j] * (0..4).map(|i| wx[i] * m.metres[row + (x + i).saturating_sub(1).min(m.wide - 1)]).sum::<f32>()
        }).sum()
    }
    /// Bare stone, woods and fields, each 0 to 1.
    pub fn cover(&self, p: DVec2) -> [f32; 3] {
        let (x, z, u, v) = self.cell(p);
        let wide = self.plan.map().wide;
        let g = |x: usize, z: usize, k: usize| self.plan.ground[x + z * wide][k] as f32 / 255.0;
        std::array::from_fn(|k| lerp(lerp(g(x, z, k), g(x + 1, z, k), u), lerp(g(x, z + 1, k), g(x + 1, z + 1, k), u), v))
    }
    /// Metres to the edge of the vineyard at a place, positive inside.
    pub fn vines(&self, p: DVec2) -> f64 {
        self.near_vines.at(p).iter().map(|k| self.plan.vines[*k as usize].inside(p - self.at)).fold(-99.0, f64::max)
    }
    /// Whether boulders stay away from here.
    pub fn keeps_clear(&self, p: DVec2) -> bool {
        self.masonry.level(p).is_some_and(|(d, _)| d < 5.0) || (p - self.at).abs().cmplt(self.half()).all() && self.plan.clear.iter().any(|c| DVec2::new(c.0, c.1).distance(p - self.at) < c.2)
    }
    pub fn is_walled(&self, p: DVec2, far: f32) -> bool {
        self.near_walls.at(p).iter().any(|k| { let w = self.walls[*k as usize]; to_line(p, w.0, w.1).0 < far })
    }
}

/// Where an island fits best: over open sea, and not too far out. `sea` says whether there is water at a place.
pub(crate) fn berth(i: &Island, sea: impl Fn(DVec2) -> bool, taken: impl Fn(DVec2, DVec2) -> bool) -> DVec2 {
    let half = DVec2::from(i.laid.as_ref().expect("read with the recipe").size) / 2.0;
    let steps = |(lo, hi): (f64, f64), step: f64| (0..=((hi - lo) / step).max(0.0) as i64).map(move |k| lo + k as f64 * step);
    let mut best = (i64::MAX, DVec3::ZERO);
    for z in steps(i.z, 200.0) {
        for x in steps(i.x, 500.0) {
            let at = DVec2::new(x, z);
            if taken(at - half, at + half) {
                continue;
            }
            // Land in the way counts most, then how long the way over the water is.
            let mut land = 0;
            for v in -10i32..=10 {
                for u in -20i32..=20 {
                    land += !sea(at + (half + 300.0) * DVec2::new(u as f64 / 20.0, v as f64 / 10.0)) as i64;
                }
            }
            let strait = (0..40).find(|k| !sea(at - DVec2::Y * (half.y + *k as f64 * 100.0))).unwrap_or(40);
            let cost = land * 12 + (strait - 8i64).abs();
            if cost < best.0 {
                best = (cost, DVec3::new(x, z, 0.0));
            }
        }
    }
    best.1.truncate()
}
