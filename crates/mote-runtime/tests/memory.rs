//! What a game holds on to while a window is open for a long time. The allocator counts, so the figures are the
//! same on every computer.

use mote_runtime::{FileStore, Game, Options, Storage};
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size(), Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        System.dealloc(p, l)
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Playing, saving and loading over and over, as during a long test of a game. After the first rounds the
/// memory in use has to stay where it is.
#[test]
fn saving_and_loading_again_and_again_does_not_grow() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("memory");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mote.toml"), "name = \"T\"\n").unwrap();
    std::fs::write(dir.join("main.scene"), "[Node2D] Level\n  [RigidBody2D] Box\n    [CollisionShape2D] Shape\n").unwrap();
    // A large game has megabytes of text.
    std::fs::write(dir.join("towns.json"), format!("\"{}\"", "x".repeat(1 << 20))).unwrap();
    let store = Storage(Rc::new(FileStore::new(dir.join("saves"))));
    let mut g = Game::open(&dir, Options { scripts: false, store, rewind_memory: 1 << 20, ..Default::default() }).unwrap();

    let round = |g: &mut Game| {
        (0..120).for_each(|_| g.step(vec![]));
        g.save_as("again", "Again".into(), Default::default()).unwrap();
        (0..30).for_each(|_| g.step(vec![]));
        g.load("again").unwrap();
    };
    (0..30).for_each(|_| round(&mut g));
    let before = LIVE.load(Ordering::Relaxed);
    (0..30).for_each(|_| round(&mut g));
    let grown = LIVE.load(Ordering::Relaxed).saturating_sub(before);
    assert!(grown < 4 << 20, "30 more rounds of saving and loading kept {} KB", grown >> 10);
}
