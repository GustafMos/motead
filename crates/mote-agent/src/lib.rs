//! How an agent works inside a game. One command protocol (`commands`), reached in process,
//! over MCP, from the command line, and in the browser as `window.mote`.
//!
//! The host owns a [`Session`] and lends it to whoever has a request; a game is never touched
//! from two threads.

pub mod api;
pub mod commands;
#[cfg(not(target_arch = "wasm32"))]
pub mod check;
mod edit;
pub mod expr;
#[cfg(not(target_arch = "wasm32"))]
pub mod film;
#[cfg(not(target_arch = "wasm32"))]
pub mod link;
pub mod mcp;
#[cfg(not(target_arch = "wasm32"))]
pub mod packs;
mod play;
pub mod playtest;
mod project;
mod run;
mod screen;
#[cfg(not(target_arch = "wasm32"))]
pub mod scene_edit;
#[cfg(not(target_arch = "wasm32"))]
pub mod server;
mod session;
#[cfg(not(target_arch = "wasm32"))]
mod shot;
mod show;
mod state;
#[cfg(not(target_arch = "wasm32"))]
mod test;
mod time;
#[cfg(not(target_arch = "wasm32"))]
pub use time::read_replay;
mod ui;
mod view;

pub use session::{Reply, Session};
