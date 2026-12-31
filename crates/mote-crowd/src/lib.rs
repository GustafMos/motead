//! Crowds: thousands of units on foot that share paths, walk around each other and can be asked
//! who sees whom. Units are not nodes. They live in this module and are moved and queried in bulk
//! through `crowd.*`; `CrowdInstance3D` nodes draw them.
//!
//! | File | Job |
//! |---|---|
//! | `grid.rs` | what the ground is like, in tiles that load and unload |
//! | `field.rs` | one path search per goal, shared by all units that go there |
//! | `agents.rs` | the units and their tick |
//! | `globals.rs` | the functions for scripts and tools |

#![forbid(unsafe_code)]

mod agents;
mod field;
mod globals;
mod grid;

pub use agents::{state, Agent, Agents, Goal, Id};
pub use grid::{blocks_sight, Cell, Floor, Given, Grid, Kind, HEIGHTS, SOLID, STEP, TILE, WATER};

use mote_core::draw::{Placed, Touch, TouchOn};
use mote_core::glam::Vec3;
use mote_core::world::{Args, CallResult, GlobalDef, Phase};
use mote_core::{Module, World};

#[derive(Default)]
pub struct Crowd {
    pub agents: Agents,
    pub grid: Grid,
    fields: field::Fields,
    near: agents::Hash,
    /// Large squares for questions about sight, built when somebody asks.
    far: agents::Hash,
    far_fresh: bool,
}

impl Crowd {
    pub fn new() -> Crowd {
        Crowd::default()
    }
}

impl Module for Crowd {
    fn name(&self) -> &'static str {
        "crowd"
    }
    fn tick(&mut self, w: &mut World, phase: Phase, dt: f64) {
        if phase == Phase::Physics && !self.agents.is_empty() && !w.still() {
            agents::tick(&mut self.agents, &self.grid, &mut self.fields, &mut self.near, dt as f32);
            self.far_fresh = false;
        }
    }
    fn placed(&self, w: &World, alpha: f32, out: &mut Vec<Placed>) {
        use std::f32::consts::{PI, TAU};
        // While the game is paused, units stay at the last tick.
        let alpha = if w.paused { 1.0 } else { alpha };
        let dt = 1.0 / w.settings.tick_rate as f32;
        let now = self.agents.tick;
        out.extend(self.agents.iter().map(|a| {
            // A longer step than any walk is a teleport.
            let from = if a.before.distance_squared(a.at) < 1.0 { a.before } else { a.at };
            let p = grid::on_level(from.lerp(a.at, alpha as f64), 0);
            let height = if from == a.at { a.height } else { a.height_before + (a.height - a.height_before) * alpha };
            let air = if a.state & agents::state::THROWN == 0 { 0.0 } else { self.agents.flights.iter().find(|f| f.id == a.id).map_or(0.0, |f| f.up_before + (f.up - f.up_before) * alpha) };
            let turn = (a.yaw - a.yaw_before + PI).rem_euclid(TAU) - PI;
            Placed {
                position: Vec3::new(p.x as f32, height + air, p.y as f32),
                yaw: a.yaw_before + turn * alpha,
                scale: a.scale,
                color: a.color,
                custom: [a.phase - (p.distance(a.spot()) as f32).min(a.phase), a.velocity.length(), a.pose, a.seed],
                id: a.id,
                look: a.look,
                pose_age: if a.pose_at == 0 { f32::INFINITY } else { ((now.saturating_sub(a.pose_at)) as f32 - 1.0 + alpha).max(0.0) * dt },
                feeling: self.agents.feelings.get(&a.id).copied().unwrap_or_default(),
            }
        }));
    }
    fn watches(&self, out: &mut Vec<(i64, mote_core::draw::Watch)>) {
        out.extend(self.agents.watches.iter().map(|(k, v)| (*k, *v)));
    }
    fn touches(&self, w: &World, alpha: f32, out: &mut Vec<Touch>) {
        let alpha = if w.paused { 1.0 } else { alpha };
        out.extend(self.agents.touches.iter().map(|((unit, hand), t)| Touch {
            unit: *unit,
            hand: *hand,
            on: match &t.on {
                agents::On::Unit(other, place) => TouchOn::Unit(*other, place.as_str().into()),
                // A longer way than a hand makes in a tick is another place.
                agents::On::Point { at, before, out } => TouchOn::Point(if at.distance_squared(*before) < 0.25 { before.lerp(*at, alpha) } else { *at }, *out),
            },
            fingers: t.fingers,
        }));
    }
    fn globals(&self) -> &'static [GlobalDef] {
        globals::GLOBALS
    }
    fn global(&mut self, _w: &mut World, func: &str, args: Args) -> CallResult {
        self.call(func, args)
    }
    fn shared(&self) -> bool {
        true
    }
    fn save(&self) -> Vec<u8> {
        let mut data = bincode::serialize(&(&self.agents, self.grid.save(), &self.agents.flights)).expect("plain data");
        // Older engines do not know this and read only what is before it.
        let touches = &self.agents.touches;
        if self.grid.flat || self.grid.has_floors() || !touches.is_empty() {
            data.extend(bincode::serialize(&self.grid.save_floors()).expect("plain data"));
        }
        if !touches.is_empty() {
            data.extend(bincode::serialize(touches).expect("plain data"));
        }
        data
    }
    fn load(&mut self, _w: &World, data: &[u8]) -> Result<(), String> {
        let bad = || "damaged crowd snapshot".to_string();
        let mut data = data;
        let (agents, grid) = bincode::deserialize_from(&mut data).map_err(|_| bad())?;
        self.agents = agents;
        // Older saves end here.
        self.agents.flights = if data.is_empty() { vec![] } else { bincode::deserialize_from(&mut data).map_err(|_| bad())? };
        self.far_fresh = false;
        self.grid.load(grid).ok_or_else(bad)?;
        self.grid.load_floors(if data.is_empty() { Default::default() } else { bincode::deserialize_from(&mut data).map_err(|_| bad())? });
        self.agents.touches = if data.is_empty() { Default::default() } else { bincode::deserialize_from(&mut data).map_err(|_| bad())? };
        Ok(())
    }
    fn format(&self) -> u32 {
        3
    }
    fn reset(&mut self, _w: &World) {
        *self = Crowd::new();
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
