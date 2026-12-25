//! Voice chat: `mic.rs` microphones · `speech.rs` packets · `talk.rs` the thread that runs it all · `live.rs` how sound
//! gets from there into the mixer. It has a thread of its own, so the game neither waits for it nor holds it up; the
//! game only carries packets between it and the network. Nothing is kept: sound is played and forgotten.

pub mod live;
#[cfg(not(target_arch = "wasm32"))]
pub mod mic;
#[cfg(not(target_arch = "wasm32"))]
pub mod speech;
#[cfg(not(target_arch = "wasm32"))]
pub mod talk;
