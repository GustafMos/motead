//! Scripts on CoreCLR, the way they run during development. One test, because the parts share a build.

mod common;
use common::*;
use mote_core::glam::Vec2;
use mote_core::input::InputEvent;
use mote_core::world::Level;
use mote_core::Value;
use mote_script::{CSharpHost, CoreClr};
use serde_json::json;
use std::rc::Rc;

#[test]
fn scripts_run_on_coreclr() {
    let Some(dir) = project("coreclr") else { return };
    let dll = build(&dir);
    let host = || Rc::new(CSharpHost::new(CoreClr::load(&dll).unwrap()).unwrap());
    lifecycle(host());
    spawning(host());
    freeing(host());
    #[cfg(unix)]
    room_for_signals(host());
    waiting(host());
    speed(host(), "CoreCLR");
    rewind(&mut start(host(), Some(BAG)));
    other_process(host(), host());
    loot(host());
}

fn lifecycle(host: Rc<CSharpHost>) {
    let mut w = start(host, None);
    assert_eq!(errors(&w), Vec::<String>::new());
    let hero = at(&w, "Hero");
    assert_eq!(log(&w), ["level ready, hero says: enter ready:2 "]);
    // Exports from the scene, in any spelling.
    assert_eq!(field(&w, hero, "_health"), Value::Int(50));
    for (k, v) in [("max_health", json!(50)), ("MaxHealth", json!(50)), ("mode", json!("Run")), ("tint", json!("#ff0000")), ("points", json!([[1, 2], [3, 4]])), ("secret", json!("s"))] {
        assert_eq!(w.get(hero, k).unwrap().to_json(), v, "{k}");
    }
    assert_eq!(w.get(hero, "target"), Some(Value::Node(at(&w, "Goal"))));
    let e = w.set(hero, "max_health", Value::Int(500)).unwrap_err();
    assert!(e.contains("between 1 and 100"), "{e}");
    let e = w.set(hero, "mode", "fly".into()).unwrap_err();
    assert!(e.contains("Idle, Walk, Run"), "{e}");
    // What tools see.
    let c = w.host().unwrap().classes().into_iter().find(|c| c.name == "Hero").unwrap();
    assert_eq!((c.base.as_str(), c.doc.as_str(), c.file.as_str()), ("Node2D", "What the player controls.", "scripts/Hero.cs"));
    let m = c.exports.iter().find(|e| e.name == "max_health").unwrap();
    assert_eq!((m.ty.as_str(), m.doc.as_str(), &m.default), ("int 1..100", "Hit points at the start.", &json!(10)));
    assert_eq!(c.signals[0].ty, "(damage: int, by: Node2D)");
    assert!(c.methods.iter().any(|m| m.name == "TakeDamage" && m.ty == "(damage: int, by: Node2D = null) -> int"), "{:?}", c.methods);

    w.step(vec![InputEvent::Key { key: "A".into(), pressed: true }]);
    steps(&mut w, 14);
    let trace = field(&w, hero, "Trace");
    assert_eq!(trace.as_str(), "enter ready:2 key:A clock lambda ");
    assert!((w.get(hero, "position").unwrap().as_vec2().x - (10.0 + 2.5 * 0.25)).abs() < 1e-3);
    // Scene -> C#, C# -> C#, C# -> engine, and calls with converted and missing arguments.
    assert_eq!(call(&mut w, hero, "take_damage", &[Value::Int(20)]), Value::Int(30));
    let goal = at(&w, "Goal");
    assert_eq!(call(&mut w, hero, "TakeDamage", &[Value::Float(30.0), Value::Node(goal)]), Value::Int(0));
    let counter = at(&w, "Counter");
    assert_eq!((field(&w, counter, "Hits"), field(&w, counter, "Sum")), (Value::Int(2), Value::Int(50)));
    assert_eq!(w.get(at(&w, "Goal"), "visible"), Some(Value::Bool(false)));
    assert!(field(&w, hero, "Trace").as_str().ends_with("hurt:20:Hero hurt:30:Goal "));
    assert_eq!(call(&mut w, hero, "Summary", &["idle".into()]).to_json()["mode"], json!("Idle"));
    let nothing = Value::Nil;
    assert_eq!(["Seen", "Count"].map(|m| call(&mut w, hero, m, &[true.into()])), [Vec2::new(3.0, 4.0).into(), Value::Int(7)]);
    assert_eq!(["Seen", "Count"].map(|m| call(&mut w, hero, m, &[false.into()])), [nothing.clone(), nothing]);
    assert_eq!(call(&mut w, hero, "Gaps", &[]).to_json(), json!([1, null]));
    assert_eq!(call(&mut w, hero, "Held", &["asker".into()]).as_str(), "asker");
    assert_eq!(call(&mut w, hero, "Held", &[]), Value::Int(1));
    // Extra arguments are still left unused, by the one that takes the most.
    assert_eq!(call(&mut w, hero, "Held", &["a".into(), "b".into()]).as_str(), "a");
    assert_eq!(call(&mut w, hero, "Looks", &[]).as_str(), format!("16 {}", 16 + (1i64 << 40)));
    let e = w.call(hero, "TakeDamage", &["x".into()]).unwrap_err();
    assert!(e.contains("argument 1") && e.contains("whole number") || e.contains("expected"), "{e}");
}

fn spawning(host: Rc<CSharpHost>) {
    let mut w = start(host, None);
    let hero = at(&w, "Hero");
    let before = w.node_count();
    call(&mut w, hero, "Fire", &[Value::Int(3)]);
    assert!(field(&w, hero, "Trace").as_str().ends_with("fired fired fired "));
    assert_eq!(w.node_count(), before + 9);
    let b = at(&w, "Bullet");
    assert_eq!(w.get(b, "speed").unwrap().as_f64(), 120.0);
    assert_eq!(w.get(at(&w, "Bullet/Tail"), "visible"), Some(Value::Bool(false)));
    steps(&mut w, 10);
    assert_eq!(field(&w, b, "_notes").to_json(), json!(["/root/Level/Bullet", "fuse"]));
    assert_eq!(w.get(b, "speed").unwrap().as_f64(), 240.0);
    steps(&mut w, 25);
    assert_eq!(w.group("bullets").len(), 0, "each bullet frees itself; {:?}", errors(&w));
}

fn freeing(host: Rc<CSharpHost>) {
    let mut w = start(host, None);
    let counter = at(&w, "Counter");
    let _ = w.call(counter, "FreeEverything", &[]);
    let l = log(&w);
    let text = l[1..].join("\n");
    assert!(text.starts_with("exit Hero\nvalid: False\ncaught: "), "{text}");
    assert!(text.contains("still running, valid: False"), "{text}");
    steps(&mut w, 3);
}

fn exceptions(host: Rc<CSharpHost>) {
    let mut w = start(host, Some("[Node] Root\n  [Node] Bad\n    script = \"Faulty\"\n  [Node] Typo\n    script = \"Falty\"\n  [Timer] Wrong\n    script = \"Hero\"\n"));
    let bad = at(&w, "Bad");
    let e = errors(&w).join("\n");
    assert!(e.contains("Did you mean `Faulty`?") && e.contains("class Hero is for a Node2D, but this node is a Timer"), "{e}");
    let before = w.log.len();
    steps(&mut w, 20);
    assert_eq!(field(&w, bad, "Ticks"), Value::Int(20), "the node keeps running");
    let new: Vec<_> = w.log.iter().skip(before).collect();
    assert_eq!(new.len(), 1, "repeated errors are folded: {new:?}");
    assert_eq!(new[0].level, Level::Error);
    assert!(new[0].message.contains("NullReferenceException in Faulty._Process (Others.cs:"), "{}", new[0].message);
    let e = w.call(bad, "Divide", &[1.into(), 0.into()]).unwrap_err();
    assert!(e.contains("DivideByZeroException in Faulty.Divide (Others.cs:"), "{e}");
    call(&mut w, bad, "Later", &[]);
    steps(&mut w, 2);
    assert!(errors(&w).iter().any(|e| e.contains("InvalidOperationException in Faulty.Later") && e.contains("late")), "{:?}", errors(&w));
}

const WAIT: &str = "[Node] Root\n  [Node] W\n    script = \"Waiter\"\n";

fn waiting(host: Rc<CSharpHost>) {
    let mut w = start(host.clone(), Some(WAIT));
    let n = at(&w, "W");
    call(&mut w, n, "Run", &[]);
    call(&mut w, n, "Plan", &[]);
    steps(&mut w, 10);
    let snap = w.save_snapshot();
    assert_eq!(host.waiting(&w).len(), 1, "{:?}", host.waiting(&w));
    let run = |w: &mut mote_core::World| {
        steps(w, 40);
        call(w, n, "Shout", &["now".into()]);
        steps(w, 5);
        field(w, n, "Trace").to_json()
    };
    let first = run(&mut w);
    assert_eq!(first, json!(["1:tick", "16:plan", "31:half", "36:timer", "50:go now", "53:sub 6"]));
    // The planned call survives any rewind; the `await` has moved on and is reported.
    w.load_snapshot(&snap).unwrap();
    assert!(log(&w).iter().any(|l| l.contains("await") && l.contains("Waiter.Run (Others.cs:")), "{:?}", log(&w));
    assert_eq!(run(&mut w), json!(["1:tick", "16:plan"]));
}

/// A saved game continues in a new run of the program: nothing carries over but the bytes.
fn other_process(a: Rc<CSharpHost>, b: Rc<CSharpHost>) {
    let mut w = start(a, Some(BAG));
    steps(&mut w, 45);
    let snap = w.save_snapshot();
    let run = |w: &mut mote_core::World| -> Vec<u64> { (0..40).map(|_| { w.step(vec![]); w.state_hash() }).collect() };
    let first = run(&mut w);
    let mut w2 = start(b, Some(BAG));
    w2.load_snapshot(&snap).unwrap();
    let second = run(&mut w2);
    // The lambda on Clock.timeout in Hero cannot survive; the clock fires after 15 more ticks.
    let same = first.iter().zip(&second).take_while(|(a, b)| a == b).count();
    assert!(same >= 14, "{same}");
    assert!(errors(&w2).iter().all(|e| e.contains("lambda")), "{:?}", errors(&w2));
}

/// A null reference is a signal first. Handling it takes more room than Rust's threads have for
/// that on some processors, and then the whole game would die instead of one callback.
#[cfg(unix)]
fn room_for_signals(host: Rc<CSharpHost>) {
    let stack = unsafe {
        let mut s: libc::stack_t = std::mem::zeroed();
        assert_eq!(libc::sigaltstack(std::ptr::null(), &mut s), 0);
        std::ptr::write_bytes(s.ss_sp as *mut u8, 0xa5, s.ss_size);
        s
    };
    exceptions(host);
    let used = stack.ss_size - unsafe { std::slice::from_raw_parts(stack.ss_sp as *const u8, stack.ss_size) }.iter().take_while(|b| **b == 0xa5).count();
    // On a Mac .NET takes faults as Mach exceptions on a thread of its own and leaves this stack alone.
    let least = if cfg!(target_os = "macos") { 0 } else { 1000 };
    assert!(used >= least && used * 4 < stack.ss_size, "{used} of {}", stack.ss_size);
}

/// Rarity first, from the top down, then the item. `Looter` has the dice and the rules.
fn loot(host: Rc<CSharpHost>) {
    let files = [
        ("main.scene", "[Node] Main\n  script = \"Looter\"\n"),
        ("chest.loot", r#"{ "legendary": ["crown", "blade"], "rare": { "ring": 1, "map": 3 }, "common": ["bread"] } // the usual tiers"#),
        ("own.loot", r#"{ "tiers": { "top": 0.5, "low": 0.5 }, "top": { "chest.loot": { "count": 2 } }, "low": { "coin": { "weight": 3, "count": [2, 5] }, "nothing": 1 } }"#),
        ("round.loot", r#"{ "common": ["round.loot"] }"#),
        ("typo.loot", r#"{ "legendry": ["crown"] }"#),
        ("weight.loot", r#"{ "common": { "bread": 0 } }"#),
    ];
    let mut w = mote_core::World::new(mote_core::Settings::default(), Rc::new(mote_core::MemoryAssets::new(&files)));
    w.set_host(Some(host));
    w.start().unwrap();
    let main = w.scene_root();
    let mut roll = |method: &str, file: &str, dice: &[f64]| call(&mut w, main, method, &[file.into(), Value::from_json(&json!(dice))]).as_str().to_string();
    // Dice, then what came of it and how many dice were used.
    for (file, dice, want) in [
        ("chest.loot", &[0.0, 0.6][..], "legendary blade 1, 2 rolls"),
        ("chest.loot", &[0.01, 0.09, 0.2], "rare ring 1, 3 rolls"),
        ("chest.loot", &[0.01, 0.09, 0.3], "rare map 1, 3 rolls"),
        ("chest.loot", &[0.5, 0.5], "common bread 1, 2 rolls"),
        ("own.loot", &[0.5, 0.4, 0.0, 0.99], "low coin 5, 4 rolls"),
        ("own.loot", &[0.5, 0.4, 0.8], "nothing, 3 rolls"),
        ("own.loot", &[0.5, 0.5], "nothing, 2 rolls"),
        ("own.loot", &[0.4, 0.0, 0.0], "top crown 2, 3 rolls"),
    ] {
        assert_eq!(roll("Rolls", file, dice), want, "{file} {dice:?}");
    }
    assert_eq!(roll("Lucky", "chest.loot", &[0.015, 0.0]), "legendary crown 1, 2 rolls");
    assert_eq!(roll("Changed", "chest.loot", &[0.9, 0.0]), "legendary crown 1, 2 rolls");
    assert_eq!(roll("Replaced", "chest.loot", &[0.99]), "common bread 1, 1 rolls");
    for (file, want) in [("round.loot", "in a circle"), ("typo.loot", "no tier \"legendry\"; there are legendary, epic"), ("weight.loot", "\"bread\" takes a weight above 0")] {
        let e = roll("Fails", file, &[]);
        assert!(e.contains(file) && e.contains(want), "{e}");
    }
    // Many rolls with the engine's own numbers come out as calculated.
    assert_eq!(roll("Compares", "own.loot", &[]), "");
}
