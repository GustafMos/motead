//! The test game in `tests/game`, copied to a scratch folder and built there.
#![allow(dead_code)]

use mote_core::world::Level;
use mote_core::{MemoryAssets, NodeId, ScriptHost, Settings, Value, World};
#[cfg(not(target_arch = "wasm32"))]
pub use on_disk::*;
use std::rc::Rc;

/// The main scene plus a node that holds every kind of state.
pub const BAG: &str = concat!(include_str!("../game/main.scene"), "  [Node] Bag\n    script = \"Bag\"\n");

pub fn start(host: Rc<dyn ScriptHost>, scene: Option<&str>) -> World {
    let files = [("main.scene", scene.unwrap_or(include_str!("../game/main.scene"))), ("bullet.scene", include_str!("../game/bullet.scene"))];
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&files)));
    w.set_host(Some(host));
    w.start().unwrap();
    w
}

pub fn at(w: &World, p: &str) -> NodeId {
    w.find(w.scene_root(), p).unwrap_or_else(|| panic!("no node {p}"))
}
pub fn steps(w: &mut World, n: usize) {
    (0..n).for_each(|_| w.step(vec![]));
}
pub fn log(w: &World) -> Vec<String> {
    w.log.iter().map(|l| l.message.clone()).collect()
}
pub fn errors(w: &World) -> Vec<String> {
    w.log.iter().filter(|l| l.level == Level::Error).map(|l| l.message.clone()).collect()
}
pub fn call(w: &mut World, n: NodeId, m: &str, args: &[Value]) -> Value {
    w.call(n, m, args).unwrap_or_else(|e| panic!("{m}: {e}"))
}
/// A field of a script, private ones included.
pub fn field(w: &World, n: NodeId, name: &str) -> Value {
    let s = w.host().unwrap().state(w, n);
    s.get(name).unwrap_or_else(|| panic!("no field {name} in {:?}", s.keys())).clone()
}

/// Rewind to a snapshot must give the same future, tick by tick.
pub fn rewind(w: &mut World) {
    steps(w, 45);
    let snap = w.save_snapshot();
    let run = |w: &mut World| -> (Vec<u64>, String) {
        let h = (0..60).map(|_| { w.step(vec![]); w.state_hash() }).collect();
        let bag = at(w, "Bag");
        (h, call(w, bag, "Text", &[]).as_str().to_string())
    };
    let first = run(w);
    assert_ne!(first.0[0], first.0[1]);
    for _ in 0..2 {
        w.load_snapshot(&snap).unwrap();
        let again = run(w);
        assert_eq!(first.1, again.1, "{:?}", log(w));
        let bad = first.0.iter().zip(&again.0).position(|(a, b)| a != b);
        assert_eq!(bad, None, "the hash differs from this tick after the rewind on");
    }
    assert!(first.1.ends_with("True True"), "{}", first.1);
    assert_eq!(errors(w), Vec::<String>::new());
}

/// Speed of the bridge; the numbers are printed, and only clear failures are errors.
pub fn speed(host: Rc<dyn ScriptHost>, name: &str) {
    let mut scene = "[Node] Root\n  [Node2D] B\n    script = \"Bench\"\n    [Node2D] Child\n  [Node] G\n    script = \"Garbage\"\n  [Node] Many\n".to_string();
    (0..1000).for_each(|i| scene += &format!("    [Node2D] T{i}\n      script = \"Ticker\"\n"));
    let mut w = start(host, Some(&scene));
    let (b, g) = (at(&w, "B"), at(&w, "G"));
    for (m, n) in [("Gets", 3_000_000), ("VectorGets", 3_000_000), ("Sets", 3_000_000), ("Calls", 300_000), ("Finds", 300_000)] {
        call(&mut w, b, m, &[Value::Int(1000)]);
        let t = std::time::Instant::now();
        call(&mut w, b, m, &[Value::Int(n)]);
        println!("{name}: {m} {:.1} M/s", n as f64 / t.elapsed().as_secs_f64() / 1e6);
    }
    steps(&mut w, 100);
    let before = call(&mut w, g, "Bytes", &[]).as_i64();
    let t = std::time::Instant::now();
    steps(&mut w, 600);
    let per = t.elapsed().as_secs_f64() * 1e6 / 600.0;
    let bytes = (call(&mut w, g, "Bytes", &[]).as_i64() - before) / 600;
    println!("{name}: a tick with 1000 _Process callbacks that turn a node takes {per:.0} us and allocates {bytes} bytes");
    assert!(bytes < 200, "ticks allocate {bytes} bytes");
    // The first one compiles the code for it.
    let s = w.save_snapshot();
    w.load_snapshot(&s).unwrap();
    let t = std::time::Instant::now();
    let s = w.save_snapshot();
    let saved = t.elapsed();
    w.load_snapshot(&s).unwrap();
    println!("{name}: snapshot of 1000 scripts {} KB, saved in {saved:?}, loaded in {:?}", s.len() / 1024, t.elapsed() - saved);
}

#[cfg(not(target_arch = "wasm32"))]
mod on_disk {
    use std::path::{Path, PathBuf};

    /// Copy of the test game; `None` with a message when .NET is missing.
    pub fn project(name: &str) -> Option<PathBuf> {
        if mote_script::project::dotnet_root().is_none() {
            eprintln!("SKIPPED: the .NET 10 SDK is not installed");
            return None;
        }
        let dir = Path::new(option_env!("CARGO_TARGET_TMPDIR").unwrap_or("target/tmp")).join(name);
        let _ = std::fs::remove_dir_all(dir.join("scripts"));
        copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/game"), &dir);
        Some(dir)
    }
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let (from, to) = (e.path(), to.join(e.file_name()));
            if from.is_dir() {
                copy(&from, &to);
                continue;
            }
            // Read and written, not `fs::copy`: on macOS that clones the file, and while tests cloned these files side
            // by side it once failed with "permission denied" on a runner of GitHub.
            std::fs::read(&from).and_then(|b| std::fs::write(&to, b)).unwrap_or_else(|e| panic!("{} -> {}: {e}", from.display(), to.display()));
        }
    }

    pub fn build(dir: &Path) -> PathBuf {
        let r = mote_script::build(dir).unwrap();
        assert!(r.ok, "{:#?}", r.diagnostics);
        r.assembly
    }
}
