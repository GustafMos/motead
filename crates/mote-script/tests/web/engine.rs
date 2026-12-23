//! A minimal game page: the world and the scripts, driven by exports. Used by tests/web.rs.
#![cfg(target_arch = "wasm32")]

#[path = "../common/mod.rs"]
mod common;

use common::*;
use mote_core::{Value, World};
use mote_script::{BrowserBridge, CSharpHost};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static WORLD: RefCell<Option<World>> = const { RefCell::new(None) };
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}
#[link(wasm_import_module = "page")]
unsafe extern "C" {
    fn fail(p: *const u8, n: usize);
}

fn game(scene: &str) -> World {
    std::panic::set_hook(Box::new(|p| {
        let s = p.to_string();
        unsafe { fail(s.as_ptr(), s.len()) }
    }));
    start(Rc::new(CSharpHost::new(BrowserBridge::new()).unwrap()), Some(scene))
}

/// Everything the other hosts are tested for; a panic goes to `page.fail`.
#[unsafe(no_mangle)]
extern "C" fn check() {
    rewind(&mut game(BAG));
    let mut w = game("[Node] Root\n  [Node] Bad\n    script = \"Faulty\"\n  [Node] W\n    script = \"Waiter\"\n");
    let (bad, waiter) = (at(&w, "Bad"), at(&w, "W"));
    call(&mut w, waiter, "Run", &[]);
    steps(&mut w, 40);
    assert_eq!(field(&w, waiter, "Trace").as_list().len(), 3);
    let e = errors(&w).join("\n");
    assert!(e.contains("NullReferenceException in Faulty._Process"), "{e}");
    assert!(w.call(bad, "Divide", &[Value::Int(1), Value::Int(0)]).unwrap_err().contains("DivideByZeroException in Faulty.Divide"));
    // An answer larger than any buffer.
    let big = "x".repeat(1_000_000);
    w.set(bad, "doc", big.as_str().into()).unwrap();
    assert_eq!(call(&mut w, bad, "ReadDoc", &[Value::Str(big.as_str().into())]), Value::Int(2_000_000));
}

#[unsafe(no_mangle)]
extern "C" fn bench_start() {
    let mut scene = "[Node] Root\n  [Node2D] B\n    script = \"Bench\"\n    [Node2D] Child\n  [Node] Many\n".to_string();
    (0..1000).for_each(|i| scene += &format!("    [Node2D] T{i}\n      script = \"Ticker\"\n"));
    WORLD.set(Some(game(&scene)));
}
#[unsafe(no_mangle)]
extern "C" fn bench(kind: usize, n: i32) {
    WORLD.with_borrow_mut(|w| {
        let w = w.as_mut().unwrap();
        let b = at(w, "B");
        match ["Gets", "Sets", "Calls"].get(kind) {
            Some(m) => { call(w, b, m, &[Value::Int(n as i64)]); }
            None => steps(w, n as usize),
        }
    });
}
