//! What a game or its makers built on the land: ways, level floors, cleared ground.
//!
//! The land around them follows as it does around the roads and houses of the recipe. Nothing is changed
//! for good: the land is asked with a list of what stands there now, and without it is as it was.

use crate::bins::{to_line, Bins};
use crate::noise::{hash, lerp, noise};
use mote_core::glam::{DVec2, Vec3Swizzles};
use mote_core::Value;
use serde::{Deserialize, Serialize};

/// Metres around a floor in which the ground comes back to its own height.
pub(crate) const BLEND: f64 = 5.0;
/// Metres around a pond in which its bank goes over into the land.
pub(crate) const SHORE: f64 = 9.0;
/// Metres beside a way that it can shape.
pub(crate) const BANKS: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Built {
    /// A piece of a road or a track, its middle from `a` to `b`. `kind` is 0 for a track and 1 for a road; pieces with the
    /// same `line` are one bent road.
    Way { a: DVec2, b: DVec2, half: [f32; 2], kind: [f32; 2], line: u64 },
    /// Level ground of this height, for a house. `along` is the direction of its width.
    Floor { at: DVec2, half: DVec2, along: DVec2, y: f32 },
    /// No trees, boulders and crops of the land. `paved` as in a town.
    Clear { at: DVec2, half: DVec2, along: DVec2, paved: bool },
    /// Still water as high as `level`, roughly oval, with an uneven bank.
    Pond { at: DVec2, half: DVec2, along: DVec2, level: f32 },
    /// A bridge of the game's own at this height: ground for feet, while the land is drawn as it lies below.
    Deck { at: DVec2, half: DVec2, along: DVec2, y: f32 },
}

impl Built {
    /// From what a script gives. A road along many points is as many pieces.
    pub fn read(v: &Value) -> Result<Vec<Built>, String> {
        let point = |k: &str, p: &Value| -> Result<DVec2, String> {
            let p = if matches!(p, Value::Vec3(_)) { p.as_vec3() } else { return Err(format!("`{k}` must be a position")) };
            if p.is_finite() { Ok(p.xz().as_dvec2()) } else { Err(format!("`{k}` is not a number")) }
        };
        let place = |k: &str| point(k, &v.field(k));
        let kind = v.field("kind").as_str().to_string();
        match kind.as_str() {
            "road" | "track" => {
                let points = match v.field("points") {
                    Value::Nil => vec![place("from")?, place("to")?],
                    list => list.as_list().iter().map(|p| point("points", p)).collect::<Result<_, _>>()?,
                };
                let widths: Vec<f32> = match v.field("widths") {
                    Value::Nil => vec![v.field("width").as_f32(); points.len()],
                    list => list.as_list().iter().map(Value::as_f32).collect(),
                };
                if points.len() < 2 || widths.len() != points.len() {
                    return Err(format!("a {kind} needs two or more `points`, and as many `widths` if it has some"));
                }
                if !widths.iter().all(|w| (0.0..=40.0).contains(w)) || !widths.iter().any(|w| *w >= 0.5) {
                    return Err(format!("a {kind} needs a `width` of 0.5 to 40 metres"));
                }
                let line = points.iter().fold(points.len() as u64, |h, p| hash(h, (p.x * 100.0) as i64, (p.y * 100.0) as i64));
                // Where it gets narrow, wheels have left less of it.
                let widest = widths.iter().copied().fold(0.0, f32::max);
                let sort = |w: f32| if kind == "road" { (w / widest * 1.6 - 0.2).clamp(0.0, 1.0) } else { 0.0 };
                Ok((1..points.len()).map(|i| Built::Way { a: points[i - 1], b: points[i], half: [widths[i - 1] / 2.0, widths[i] / 2.0], kind: [sort(widths[i - 1]), sort(widths[i])], line }).collect())
            }
            "floor" | "clear" | "paved" | "pond" | "deck" => {
                let at = place("position")?;
                let size = v.field("size").as_vec3();
                if !size.is_finite() || size.x <= 0.0 || size.z <= 0.0 || size.x.max(size.z) > 200.0 {
                    return Err(format!("a {kind} needs a `size` of up to 200 metres"));
                }
                let (s, c) = libm::sincos((v.field("turn").as_f32() as f64).to_radians());
                let (half, along) = (size.xz().as_dvec2() / 2.0, DVec2::new(c, -s));
                let y = v.field("position").as_vec3().y;
                if kind == "pond" {
                    // Lower than this it would be the sea.
                    if y < 1.0 || size.x.min(size.z) < 6.0 {
                        return Err("a pond needs a `position` whose height, that of the water, is 1 metre or more, and a `size` of 6 metres or more".into());
                    }
                    return Ok(vec![Built::Pond { at, half, along, level: y }]);
                }
                if kind == "deck" {
                    return Ok(vec![Built::Deck { at, half, along, y }]);
                }
                Ok(vec![if kind == "floor" { Built::Floor { at, half, along, y } } else { Built::Clear { at, half, along, paved: kind == "paved" } }])
            }
            _ => Err(format!("`kind` is \"road\", \"track\", \"floor\", \"clear\", \"paved\", \"pond\" or \"deck\", not {kind:?}")),
        }
    }

    /// Metres to its edge; 0 or less on it.
    pub fn distance(&self, p: DVec2) -> f32 {
        match *self {
            Built::Way { a, b, half, .. } => { let (d, t) = to_line(p, a, b); d - lerp(half[0], half[1], t) }
            Built::Floor { at, half, along, .. } | Built::Clear { at, half, along, .. } | Built::Deck { at, half, along, .. } => {
                let d = p - at;
                let q = DVec2::new(d.dot(along), d.dot(along.perp())).abs() - half;
                (q.max(DVec2::ZERO).length() + q.max_element().min(0.0)) as f32
            }
            Built::Pond { at, half, along, .. } => {
                let d = p - at;
                let q = DVec2::new(d.dot(along), d.dot(along.perp())) / half;
                let r = q.length();
                let off = if r > 1e-6 { d.length() * (1.0 - 1.0 / r) } else { -half.min_element() };
                // No two banks alike.
                off.max(-half.min_element()) as f32 + 0.16 * half.min_element() as f32 * noise(977, p.x / 7.0, p.y / 7.0)
            }
        }
    }
    /// The box outside which it changes nothing.
    pub fn reach(&self) -> (DVec2, DVec2) {
        match *self {
            Built::Way { a, b, half, .. } => { let far = half[0].max(half[1]) as f64 + BANKS; (a.min(b) - far, a.max(b) + far) }
            Built::Floor { at, half, .. } | Built::Clear { at, half, .. } | Built::Deck { at, half, .. } => (at - half.length() - BLEND - 1.0, at + half.length() + BLEND + 1.0),
            Built::Pond { at, half, .. } => { let far = half.max_element() * 1.2 + SHORE + 1.0; (at - far, at + far) }
        }
    }
}

/// All of it, with the heights of the ends of the ways.
#[derive(Default)]
pub struct Works {
    pub all: Vec<Built>,
    pub ends: Vec<[f32; 2]>,
    pub(crate) near: Bins,
}
impl Works {
    pub fn new(all: Vec<Built>, height: impl Fn(DVec2) -> f32) -> Works {
        let mut near = Bins::default();
        for (i, b) in all.iter().enumerate() {
            let (lo, hi) = b.reach();
            near.add(lo, hi, i);
        }
        let ends = all.iter().map(|b| if let Built::Way { a, b, .. } = b { [height(*a), height(*b)] } else { [0.0; 2] }).collect();
        Works { all, ends, near }
    }
    /// A floor or cleared ground is this near to a place.
    pub fn is_near(&self, p: DVec2, metres: f32) -> bool {
        self.near.at(p).iter().any(|i| match &self.all[*i as usize] {
            Built::Way { .. } | Built::Deck { .. } => false,
            b @ Built::Floor { .. } => b.distance(p) < metres,
            b @ Built::Clear { .. } => b.distance(p) < 0.0,
            b @ Built::Pond { .. } => b.distance(p) < metres,
        })
    }
    /// The bank of a pond, so many metres wide.
    pub fn is_bank(&self, p: DVec2, metres: f32) -> bool {
        self.near.at(p).iter().any(|i| matches!(&self.all[*i as usize], b @ Built::Pond { .. } if b.distance(p) < metres))
    }
    pub fn has_floor(&self, p: DVec2, metres: f32) -> bool {
        self.near.at(p).iter().any(|i| matches!(&self.all[*i as usize], b @ Built::Floor { .. } if b.distance(p) < metres))
    }
}
