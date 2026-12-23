//! Shipped desktop games: scripts compiled by NativeAOT into a shared library.

use crate::bridge::{engine_call, Bridge, EngineCall};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) type StartFn = unsafe extern "C" fn(EngineCall) -> i32;
pub(crate) type DispatchFn = unsafe extern "C" fn(i32, *const u8, i32, *mut u8, i32) -> i32;

/// NativeAOT keeps the script state in statics, so a process has at most one.
static IN_USE: AtomicBool = AtomicBool::new(false);

pub struct NativeLibrary {
    dispatch: DispatchFn,
}

impl NativeLibrary {
    /// Load a library made by [`crate::project::publish_native`].
    pub fn load(path: &Path) -> Result<NativeLibrary, String> {
        if IN_USE.swap(true, Ordering::SeqCst) {
            return Err("compiled scripts can run only one game per process".into());
        }
        crate::signals::make_room();
        let r = (|| unsafe {
            let lib = libloading::Library::new(path).map_err(|e| format!("cannot load the game scripts: {e}"))?;
            let bad = |e| format!("{} is not a Mote game library: {e}", path.display());
            let start = *lib.get::<StartFn>(b"mote_script_start\0").map_err(bad)?;
            let dispatch = *lib.get::<DispatchFn>(b"mote_script_dispatch\0").map_err(bad)?;
            // NativeAOT libraries cannot be unloaded.
            std::mem::forget(lib);
            match start(engine_call) {
                0 => Ok(NativeLibrary { dispatch }),
                _ => Err(format!("{}: the scripts failed to start", path.display())),
            }
        })();
        if r.is_err() {
            IN_USE.store(false, Ordering::SeqCst);
        }
        r
    }
}

impl Bridge for NativeLibrary {
    unsafe fn dispatch(&self, op: i32, input: &[u8], out: *mut u8, cap: i32) -> i32 {
        crate::signals::make_room();
        unsafe { (self.dispatch)(op, input.as_ptr(), input.len() as i32, out, cap) }
    }
}

impl Drop for NativeLibrary {
    fn drop(&mut self) {
        IN_USE.store(false, Ordering::SeqCst);
    }
}
