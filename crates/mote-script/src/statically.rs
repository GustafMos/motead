//! Consoles: scripts compiled by NativeAOT into a static library that is linked into the game.
//! The build script of the executable adds the library made by `project::publish_native` with
//! `static_lib`, and the runtime libraries that .NET's console support names.

use crate::bridge::{engine_call, Bridge, EngineCall};

unsafe extern "C" {
    fn mote_script_start(engine: EngineCall) -> i32;
    fn mote_script_dispatch(op: i32, input: *const u8, len: i32, out: *mut u8, cap: i32) -> i32;
}

pub struct StaticBridge(());

impl StaticBridge {
    pub fn start() -> Result<StaticBridge, String> {
        match unsafe { mote_script_start(engine_call) } {
            0 => Ok(StaticBridge(())),
            _ => Err("the scripts failed to start".into()),
        }
    }
}

impl Bridge for StaticBridge {
    unsafe fn dispatch(&self, op: i32, input: &[u8], out: *mut u8, cap: i32) -> i32 {
        unsafe { mote_script_dispatch(op, input.as_ptr(), input.len() as i32, out, cap) }
    }
}
