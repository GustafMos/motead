//! Stands in for a console port in `mote export --check-console`: scripts linked statically, the
//! pack inside the program, no files, no window. A real port has a loop like `desktop.rs` instead.

use mote_player::export::console_main;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Counts what the engine holds. A port would give it one fixed block here.
struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let now = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(now, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

static PACK: &[u8] = include_bytes!(env!("MOTE_CONSOLE_PACK"));

fn main() {
    #[cfg(feature = "static")]
    let host = mote_script::StaticBridge::start().and_then(mote_script::CSharpHost::new).map(|h| Some(std::rc::Rc::new(h)));
    #[cfg(not(feature = "static"))]
    let host = Ok(None);
    let r = host.and_then(|h| console_main(PACK, h, || (NOW.load(Relaxed), PEAK.load(Relaxed))));
    match r {
        Ok(m) => println!("{}", serde_json::to_string(&m).unwrap()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}
