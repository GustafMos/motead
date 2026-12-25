//! Playing together over a network. Every computer runs the whole game; only what players order travels.
//! See docs/MULTIPLAYER.md.

#[cfg(feature = "internet")]
pub mod internet;
pub mod lan;
pub mod local;
pub mod message;
pub mod session;
pub mod wire;

pub use session::{Identity, Session, Stats};
pub use wire::{HostOptions, Lane, Peer, Wire, WireEvent};
