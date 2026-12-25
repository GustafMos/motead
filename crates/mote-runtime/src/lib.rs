//! A running game: opens a project folder or a pack, joins the world with all engine modules,
//! records every input, and can rewind, replay and take changes while it runs.
//!
//! Without the feature `view` it has no picture, interface or sound, which is what game servers
//! use; the same project runs in both.
//!
//! Hosts (the player window, the browser page, the agent server, tests) own a [`Game`], call
//! [`Game::step`] once per tick and [`Game::draw`] once per frame.

pub mod assets;
#[cfg(not(target_arch = "wasm32"))]
mod files;
mod game;
#[cfg(all(feature = "net", not(target_arch = "wasm32")))]
pub mod net;
pub mod packs;
#[cfg(not(target_arch = "wasm32"))]
mod reload;
#[cfg(feature = "view")]
pub mod overlay;
mod store;
mod timeline;

#[cfg(all(feature = "view", not(target_arch = "wasm32")))]
pub(crate) use mote_render::Renderer;
/// There is none in a server.
#[cfg(not(feature = "view"))]
pub enum Renderer {}
#[cfg(not(feature = "view"))]
impl Renderer {
    fn invalidate(&mut self, _: &str) {}
}

pub use packs::{build_pack, PackAssets};
pub use game::{Applied, Game, Options, Perf, Storage};
#[cfg(not(target_arch = "wasm32"))]
pub use reload::{Change, ScriptState};
#[cfg(not(target_arch = "wasm32"))]
pub use store::{project_storage, FileStore};
pub use store::{decode_data, encode_data, Begin, MemoryStore, Store, AUTO};
pub use timeline::{resolve, Abandoned, Course, Edit, Replay, ReplayError};
