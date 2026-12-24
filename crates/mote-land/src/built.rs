//! What a game or its makers built on the land: ways, level floors, cleared ground.
//!
//! The land around them follows as it does around the roads and houses of the recipe. Nothing is changed
//! for good: the land is asked with a list of what stands there now, and without it is as it was.

use crate::bins::{to_line, Bins};
use mote_core::glam::{DVec2, Vec3Swizzles};
use mote_core::Value;
use serde::{Deserialize, Serialize};

/// Metres around a floor in which the ground comes back to its own height.
pub(crate) const BLEND: f64 = 5.0;
/// Metres beside a way that it can shape.
pub(crate) const BANKS: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Built {
    /// A road or a track, its middle from `a` to `b`.
    Way { a: DVec2, b: DVec2, half: f32, road: bool },
    /// Level ground of this height, for a house. `along` is the direction of its width.
    Floor { at: DVec2, half: DVec2, along: DVec2, y: f32 },
    /// No trees, boulders and crops of the land.
    Clear { at: DVec2, half: DVec2, along: DVec2 },
}

impl Built {
    /// From what a script gives.
    pub fn read(v: &Value) -> Result<Built, String> {
        let place = |k: &str| -> Result<DVec2, String> {
            let p = v.field(k);
            let p = if matches!(p, Value::Vec3(_)) { p.as_vec3() } else { return Err(format!("`{k}` must be a position")) };
            if p.is_finite() { Ok(p.xz().as_dvec2()) } else { Err(format!("`{k}` is not a number")) }
        };
        let kind = v.field("kind").as_str().to_string();
        match kind.as_str() {
            "road" | "track" => {
                let width = v.field("width").as_f32();
                if !(0.5..=40.0).contains(&width) {
                    return Err(format!("a {kind} needs a `width` of 0.5 to 40 metres"));
                }
                Ok(Built::Way { a: place("from")?, b: place("to")?, half: width / 2.0, road: kind == "road" })
            }
            "floor" | "clear" => {
                let at = place("position")?;
                let size = v.field("size").as_vec3();
                if !size.is_finite() || size.x <= 0.0 || size.z <= 0.0 || size.x.max(size.z) > 200.0 {
                    return Err(format!("a {kind} needs a `size` of up to 200 metres"));
                }
                let (s, c) = libm::sincos((v.field("turn").as_f32() as f64).to_radians());
                let (half, along) = (size.xz().as_dvec2() / 2.0, DVec2::new(c, -s));
                Ok(if kind == "floor" { Built::Floor { at, half, along, y: v.field("position").as_vec3().y } } else { Built::Clear { at, half, along } })
            }
            _ => Err(format!("`kind` is \"road\", \"track\", \"floor\" or \"clear\", not {kind:?}")),
        }
    }

    /// Metres to its edge; 0 or less on it.
    pub fn distance(&self, p: DVec2) -> f32 {
        match *self {
            Built::Way { a, b, half, .. } => to_line(p, a, b).0 - half,
            Built::Floor { at, half, along, .. } | Built::Clear { at, half, along } => {
                let d = p - at;
                let q = DVec2::new(d.dot(along), d.dot(along.perp())).abs() - half;
                (q.max(DVec2::ZERO).length() + q.max_element().min(0.0)) as f32
            }
        }
    }
    /// The box outside which it changes nothing.
    pub fn reach(&self) -> (DVec2, DVec2) {
        match *self {
            Built::Way { a, b, half, .. } => (a.min(b) - half as f64 - BANKS, a.max(b) + half as f64 + BANKS),
            Built::Floor { at, half, .. } | Built::Clear { at, half, .. } => (at - half.length() - BLEND - 1.0, at + half.length() + BLEND + 1.0),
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
            Built::Way { .. } => false,
            b @ Built::Floor { .. } => b.distance(p) < metres,
            b @ Built::Clear { .. } => b.distance(p) < 0.0,
        })
    }
    pub fn has_floor(&self, p: DVec2, metres: f32) -> bool {
        self.near.at(p).iter().any(|i| matches!(&self.all[*i as usize], b @ Built::Floor { .. } if b.distance(p) < metres))
    }
}
