//! Sound that comes in while it is played: written by one thread, read by another, without locks.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};

pub const RATE: u32 = 48_000;
/// About a third of a second.
pub const ROOM: usize = 1 << 14;

/// A ring of samples of one channel. Whoever is too slow loses the oldest ones.
pub struct Live {
    ring: Vec<AtomicU32>,
    written: AtomicU64,
    read: AtomicU64,
}

impl Default for Live {
    fn default() -> Self {
        Live { ring: (0..ROOM).map(|_| AtomicU32::new(0)).collect(), written: AtomicU64::new(0), read: AtomicU64::new(0) }
    }
}

impl Live {
    pub fn write(&self, samples: impl IntoIterator<Item = f32>) {
        let mut at = self.written.load(Relaxed);
        for s in samples {
            self.ring[at as usize % ROOM].store(s.to_bits(), Relaxed);
            at += 1;
        }
        self.written.store(at, Release);
    }
    /// Samples ever written.
    pub fn written(&self) -> u64 {
        self.written.load(Acquire)
    }
    /// Samples that nobody has read yet.
    pub fn waiting(&self) -> usize {
        self.written().saturating_sub(self.read.load(Acquire)) as usize
    }
    /// Copy what stands at `from`; zeros where there is nothing (yet, or any more).
    pub fn copy(&self, from: i64, out: &mut [f32]) {
        let end = self.written() as i64;
        for (i, o) in out.iter_mut().enumerate() {
            let at = from + i as i64;
            *o = if at < 0 || at >= end || at + (ROOM as i64) < end { 0.0 } else { f32::from_bits(self.ring[at as usize % ROOM].load(Relaxed)) };
        }
    }
    /// Everything before this place has been used.
    pub fn done(&self, to: u64) {
        self.read.fetch_max(to, AcqRel);
    }
}
