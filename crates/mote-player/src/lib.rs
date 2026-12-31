//! Runs games on real devices and makes releases of them.
//!
//! [`Play`] is the part all systems share: a game, its clock, its input and its picture. What
//! remains per system is a short file that delivers events and calls [`Play::frame`]:
//! `desktop.rs` (Windows, macOS, Linux through winit), `web.rs` with `web/page.js` (browsers),
//! and `export/console.rs` as the model of a console port. docs/PLATFORMS.md has the rest.

mod clock;
mod crash;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod battery;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod desktop;
#[cfg(all(feature = "export", not(target_arch = "wasm32")))]
pub mod export;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod gauge;
mod keys;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod loading;
mod pads;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod photos;
pub mod play;
#[cfg(not(target_arch = "wasm32"))]
mod release;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
mod steam;
#[cfg(feature = "tools")]
mod tools;
#[cfg(target_arch = "wasm32")]
mod web;

pub use clock::Pacer;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub use desktop::run;
pub use pads::PadState;
#[cfg(all(feature = "window", feature = "tools", not(target_arch = "wasm32")))]
pub use steam::report as steam_report;
pub use play::{Play, Scripted, ScriptedReport, Session};
#[cfg(not(target_arch = "wasm32"))]
pub use release::Release;
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub use release::release_main;

/// How to start [`run`].
#[derive(Clone, Debug, Default)]
pub struct PlayOptions {
    /// Start here instead of `main_scene`.
    pub scene: Option<String>,
    pub fullscreen: Option<bool>,
    /// Window size in logical pixels; default from the design size.
    pub size: Option<(u32, u32)>,
    pub mute: bool,
    /// Talk to Claude in the game and write notes about the session; from the start, or when it is
    /// `quiet` once the player presses F1.
    #[cfg(feature = "tools")]
    pub playtest: Option<mote_agent::playtest::PlaytestOptions>,
    /// Play this recording instead of taking input, write a report and quit.
    #[doc(hidden)]
    pub scripted: Option<Scripted>,
}
