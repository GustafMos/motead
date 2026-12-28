//! What a game says before it makes the player wait. The loading screen of a window comes then and only then: a single
//! slow picture in play is over sooner than a screen that hides it would be read.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static LOADS: AtomicU64 = AtomicU64::new(0);

/// Something is about to be loaded: a scene, a saved game, another part of a great land.
pub fn expect_load() {
    LOADS.fetch_add(1, Relaxed);
}

/// Grows with every [`expect_load`].
pub fn loads() -> u64 {
    LOADS.load(Relaxed)
}
