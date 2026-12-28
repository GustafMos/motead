#![forbid(unsafe_code)]
//! Mote's core: a Godot-style node tree in which every bit of state is a declared, readable,
//! saveable property. No rendering, files, clock, threads or operating system calls; those
//! live in other crates that plug in as a [`world::Module`], [`world::ScriptHost`] or
//! [`world::AssetSource`]. Start reading at `nodes.rs` (what exists) and `world.rs` (how it runs).

pub mod anim;
pub mod busy;
pub mod display;
pub mod draw;
pub mod input;
mod live;
pub mod methods;
pub mod net;
pub mod nodes;
pub mod registry;
pub mod resources;
pub mod scene;
pub mod saves;
pub mod settings;
pub mod sig;
pub mod snapshot;
pub mod value;
pub mod world;

pub use glam;
pub use registry::{registry, Hint, NodeType};
pub use settings::Settings;
pub use value::{NodeId, Ty, Value};
pub use world::{AssetSource, Module, ScriptHost, World};

/// Files held in memory: tests, generated content and preloaded web assets.
#[derive(Default)]
pub struct MemoryAssets(pub std::cell::RefCell<std::collections::BTreeMap<String, std::sync::Arc<[u8]>>>);

impl MemoryAssets {
    pub fn new(files: &[(&str, &str)]) -> Self {
        MemoryAssets(std::cell::RefCell::new(files.iter().map(|(k, v)| (k.to_string(), v.as_bytes().into())).collect()))
    }
}

impl AssetSource for MemoryAssets {
    fn read(&self, path: &str) -> Option<std::sync::Arc<[u8]>> {
        self.0.borrow().get(path).cloned()
    }
    fn list(&self) -> Vec<String> {
        self.0.borrow().keys().cloned().collect()
    }
}
