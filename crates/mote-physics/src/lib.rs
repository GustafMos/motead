//! 2D and 3D physics, navigation and picking.
//!
//! [`Physics`] is the engine module. It holds one [`d2::space::Space`] and one
//! [`d3::space::Space`], which are the same source files compiled for each dimension:
//!
//! | File | Job |
//! |---|---|
//! | `d2.rs`, `d3.rs` | what differs: types, shapes, joints, tile maps, ground |
//! | `space.rs` | state of a space, snapshots |
//! | `sync.rs` | node changes into the solver |
//! | `step.rs` | the tick, signals, ray nodes, body methods |
//! | `query.rs`, `sweep.rs` | rays and overlaps; exact movement of shapes |
//! | `character.rs` | `move_and_slide`, platforms, steps |
//! | `nav.rs`, `agent.rs` | path search; navigation agents |
//! | `globals.rs`, `pick.rs` | `physics2d.*` and `physics3d.*`; mouse events, spring arms |

#![forbid(unsafe_code)]
// Shared files are compiled for both dimensions; `!(x > 0)` is meant to catch NaN.
#![allow(clippy::duplicate_mod, clippy::type_complexity, clippy::neg_cmp_op_on_partial_ord)]

pub mod d2;
pub mod d3;
mod globals;
mod pick;

use mote_core::glam::{Vec2, Vec3};
use mote_core::world::{Args, CallResult, GlobalDef, Phase};
use mote_core::{Module, NodeId, Settings, Value, World};

pub struct Physics {
    pub two: d2::space::Space,
    pub three: d3::space::Space,
}

fn new_two(s: &Settings) -> d2::space::Space {
    d2::space::Space::new(s.physics.pixels_per_meter.clamp(0.01, 1e5), Vec2::from(s.physics.gravity_2d))
}
fn new_three(s: &Settings) -> d3::space::Space {
    d3::space::Space::new(1.0, Vec3::from(s.physics.gravity_3d))
}

impl Physics {
    pub fn new(settings: &Settings) -> Physics {
        Physics { two: new_two(settings), three: new_three(settings) }
    }
}

impl Module for Physics {
    fn name(&self) -> &'static str {
        "physics"
    }
    fn tick(&mut self, w: &mut World, phase: Phase, dt: f64) {
        match phase {
            Phase::Input => self.pick(w),
            Phase::Physics => {
                self.two.step(w, dt as f32);
                self.three.step(w, dt as f32);
            }
            Phase::Late => {
                self.two.carry_characters(w);
                self.three.carry_characters(w);
                self.two.tick_agents(w);
                self.three.tick_agents(w);
                self.spring_arms(w);
            }
        }
    }
    fn method(&mut self, w: &mut World, node: NodeId, method: &str, args: Args) -> Option<CallResult> {
        self.two.method(w, node, method, args).or_else(|| self.three.method(w, node, method, args))
    }
    fn globals(&self) -> &'static [GlobalDef] {
        globals::GLOBALS
    }
    fn global(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        self.call(w, func, args)
    }
    fn save(&self) -> Vec<u8> {
        let two = self.two.save();
        let mut out = (two.len() as u64).to_le_bytes().to_vec();
        out.extend(two);
        out.extend(self.three.save());
        out
    }
    fn load(&mut self, w: &World, data: &[u8]) -> Result<(), String> {
        let split = || {
            let (len, rest) = data.split_at_checked(8)?;
            rest.split_at_checked(u64::from_le_bytes(len.try_into().ok()?) as usize)
        };
        let (two, three) = split().ok_or("damaged physics snapshot")?;
        self.two.load(w, two, new_two(&w.settings))?;
        self.three.load(w, three, new_three(&w.settings))
    }
    fn reset(&mut self, w: &World) {
        *self = Physics::new(&w.settings);
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
