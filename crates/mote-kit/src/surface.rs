//! The materials that all things of the kit share.

use crate::glb::{Look, LookId, Scene};
use crate::maths::*;
use crate::paint;

/// Makes each material on first use.
#[derive(Default)]
pub struct Surfaces {
    made: Vec<(&'static str, LookId)>,
}

impl Surfaces {
    pub fn get(&mut self, s: &mut Scene, name: &'static str) -> LookId {
        if let Some(&(_, id)) = self.made.iter().find(|m| m.0 == name) {
            return id;
        }
        let id = s.look(match name {
            "dark" => Look { name, rough: 1.0, ..Look::default() },
            "glass" => Look { name, rough: 0.12, double: true, ..Look::default() },
            "lit" => Look { name, rough: 1.0, glow: vec3(1.0, 0.52, 0.19), ..Look::default() },
            "ivy" => Look { name, rough: 0.8, double: true, paint: Some(paint::ivy(512)), ..Look::default() },
            "brick" => Look { name, metres: 1.08, paint: Some(paint::detail(name, 256, 1.08)), ..Look::default() },
            "metal" | "copper" => Look { name, metres: 2.0, metal: 0.25, paint: Some(paint::detail(name, 256, 2.0)), ..Look::default() },
            "cloth" => Look { name, metres: 2.0, double: true, paint: Some(paint::detail(name, 256, 2.0)), ..Look::default() },
            _ => Look { name, metres: 2.0, paint: Some(paint::detail(name, 512, 2.0)), ..Look::default() },
        });
        self.made.push((name, id));
        id
    }
}
