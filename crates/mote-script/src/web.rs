//! Browser: .NET is a second wasm module on the page. `csharp/web/mote-script.js` copies the
//! payloads between the two memories. The import is named like a file next to the generated
//! page script, so wasm-bindgen output resolves it without an import map.

use crate::bridge::Bridge;
use std::alloc::{alloc, dealloc, Layout};

#[link(wasm_import_module = "./mote-script.js")]
unsafe extern "C" {
    fn script_dispatch(op: i32, input: *const u8, len: i32, out: *mut u8, cap: i32) -> i32;
}

pub struct BrowserBridge(());

impl BrowserBridge {
    /// Call after the page has awaited `startScripts` from `mote-script.js`.
    pub fn new() -> BrowserBridge {
        BrowserBridge(())
    }
}
impl Default for BrowserBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl Bridge for BrowserBridge {
    unsafe fn dispatch(&self, op: i32, input: &[u8], out: *mut u8, cap: i32) -> i32 {
        unsafe { script_dispatch(op, input.as_ptr(), input.len() as i32, out, cap) }
    }
}

/// Memory for payloads coming from C#.
#[unsafe(no_mangle)]
extern "C" fn mote_script_alloc(size: usize) -> *mut u8 {
    unsafe { alloc(Layout::from_size_align(size.max(1), 8).expect("size")) }
}
#[unsafe(no_mangle)]
extern "C" fn mote_script_free(p: *mut u8, size: usize) {
    unsafe { dealloc(p, Layout::from_size_align(size.max(1), 8).expect("size")) }
}
