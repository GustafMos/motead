use mote_core::input::InputEvent;
use mote_core::scene::SceneDoc;
use mote_core::world::{Callback, Level, ScriptClass};
use mote_core::*;
use serde_json::json;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

const MAIN: &str = r##"
[Node2D] Level
  [Timer] Clock
    wait_time = 0.5
    autostart = true
    on timeout -> ../Hero.hide
  [Node2D] Hero
    position = [10, 0]
    rotation_degrees = 90
    [Node2D] Hand
      position = [5, 0]
      groups = ["parts"]
  [AnimationPlayer] Anim
    autoplay = "go"
    animations = {"go": {"loop": true, "tracks": [
      {"path": "Target:position", "keys": [[0, [0, 0]], [1, [60, 0]]]},
      {"path": "Target", "calls": [[0.5, "add_to_group", ["half"]]]}]}}
  [Marker2D] Target
  [part.scene] P
    Inner.modulate = "#f00"
"##;
const PART: &str = "[Node2D] Part\n  z_index = 3\n  [Node2D] Inner\n    visible = false\n";

fn world(extra: &[(&str, &str)]) -> World {
    let mut files = vec![("main.scene", MAIN), ("part.scene", PART)];
    files.retain(|f| !extra.iter().any(|e| e.0 == f.0));
    files.extend(extra);
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&files)));
    w.start().unwrap();
    w
}
fn at(w: &World, p: &str) -> NodeId {
    w.find(w.scene_root(), p).unwrap_or_else(|| panic!("{p}"))
}
fn errors(w: &World) -> Vec<String> {
    w.log.iter().filter(|l| l.level == Level::Error).map(|l| l.message.clone()).collect()
}
fn close(v: Value, x: f32, y: f32) {
    assert!(v.as_vec2().distance(glam::Vec2::new(x, y)) < 1e-3, "{v:?}");
}

#[test]
fn scene_transforms_instances_and_timers() {
    let mut w = world(&[]);
    assert_eq!(errors(&w), Vec::<String>::new());
    close(w.get(at(&w, "Hero/Hand"), "global_position").unwrap(), 10.0, 5.0);
    let inner = at(&w, "P/Inner");
    assert_eq!(w.get(inner, "modulate").unwrap().to_json(), json!("#ff0000"));
    assert_eq!(w.get(inner, "visible"), Some(Value::Bool(false)));
    assert_eq!(w.get(at(&w, "P"), "z_index"), Some(Value::Int(3)));
    assert_eq!(w.node(at(&w, "P")).origins.len(), 2);
    for _ in 0..29 {
        w.step(vec![]);
    }
    assert!(w.get(at(&w, "Hero"), "visible").unwrap().as_bool());
    w.step(vec![]);
    assert!(!w.get(at(&w, "Hero"), "visible").unwrap().as_bool(), "timer fires on tick 30");
    close(w.get(at(&w, "Target"), "position").unwrap(), 30.0, 0.0);
    w.step(vec![]);
    assert!(w.in_group(at(&w, "Target"), "half"));
}

#[test]
fn mistakes_are_explained_and_do_not_stop_the_scene() {
    let w = world(&[("main.scene", "[Node2D] A\n  positon = [1, 2]\n  [Sprite2D] B\n    hframes = 0\n    texture = \"a.txt\"\n    frame = 2\n  [Sprit2D] C\n  [Timer] D\n    on timeout -> ../Nope.show\n")]);
    let e = errors(&w).join("\n");
    assert!(e.contains("Did you mean `position`?"), "{e}");
    assert!(e.contains("line 4") && e.contains("between 1 and 4096"), "{e}");
    assert!(e.contains("png"), "{e}");
    assert!(e.contains("Did you mean `Sprite2D`?"), "{e}");
    assert!(e.contains("no node `../Nope`"), "{e}");
    assert_eq!(w.get(at(&w, "B"), "frame"), Some(Value::Int(2)));
}

#[test]
fn rewind_gives_the_same_future() {
    let mut w = world(&[]);
    w.settings = Rc::new(Settings { input: BTreeMap::from([("jump".into(), vec!["key:Space".into()])]), ..Settings::default() });
    let hero = at(&w, "Hero");
    w.call(hero, "tween", &["position".into(), glam::Vec2::new(100.0, 50.0).into(), 1.0.into(), "out_elastic".into()]).unwrap();
    for _ in 0..20 {
        w.step(vec![]);
    }
    let snap = w.save_snapshot();
    let run = |w: &mut World| {
        let mut hashes = vec![];
        for i in 0..60 {
            if i == 10 {
                let root = w.scene_root();
                let p = glam::Vec2::splat(w.randf() as f32);
                w.instantiate("part.scene", root, "Late", &[("position".into(), p.into())]).unwrap();
            }
            if i == 20 {
                w.queue_free(at(w, "P"));
            }
            w.step(if i == 5 { vec![InputEvent::Key { key: "Space".into(), pressed: true }] } else { vec![] });
            hashes.push(w.state_hash());
        }
        hashes
    };
    let first = run(&mut w);
    let before = w.readable_state();
    w.load_snapshot(&snap).unwrap();
    assert_eq!(w.tick, 20);
    assert_eq!(run(&mut w), first);
    assert_eq!(snapshot::diff(&before, &w.readable_state()), json!({"added": [], "removed": [], "changed": {}}));
    // Damaged data is refused and changes nothing.
    let h = w.state_hash();
    for cut in [0, 3, 40, snap.len() / 2, snap.len() - 1] {
        assert!(w.load_snapshot(&snap[..cut]).is_err());
    }
    assert_eq!(w.state_hash(), h);
}

#[test]
fn stale_handles_never_alias() {
    let mut w = world(&[]);
    let p = at(&w, "P");
    w.queue_free(p);
    w.step(vec![]);
    assert!(!w.alive(p));
    let root = w.scene_root();
    let q = w.create("Node2D", "New", root).unwrap();
    assert_ne!(p, q);
    assert!(w.set(p, "position", Value::Nil).is_err());
    assert!(w.call(p, "show", &[]).is_err());
}

#[test]
fn reparent_keeps_the_place_and_refuses_loops() {
    let mut w = world(&[]);
    let (hand, target, hero) = (at(&w, "Hero/Hand"), at(&w, "Target"), at(&w, "Hero"));
    w.reparent(hand, target, true).unwrap();
    close(w.get(hand, "global_position").unwrap(), 10.0, 5.0);
    assert!(w.reparent(hero, hero, true).is_err());
    let root = w.scene_root();
    assert!(w.reparent(root, hand, true).is_err());
}

#[test]
fn scene_change_and_pause() {
    let mut w = world(&[]);
    w.call_global("tree.set_paused", &[true.into()]).unwrap();
    for _ in 0..60 {
        w.step(vec![]);
    }
    assert!(w.get(at(&w, "Hero"), "visible").unwrap().as_bool());
    assert_eq!(w.time, 0.0);
    w.call_global("tree.change_scene", &["part.scene".into()]).unwrap();
    assert!(w.call_global("tree.change_scene", &["prt.scene".into()]).unwrap_err().contains("part.scene"));
    w.step(vec![]);
    assert_eq!(&*w.node(w.scene_root()).name, "Part");
    assert_eq!(w.node_count(), 3);
}

/// Minimal host that records what the engine asks of scripts.
#[derive(Default)]
struct Probe {
    seen: RefCell<Vec<String>>,
    speed: RefCell<BTreeMap<NodeId, Value>>,
}
impl ScriptHost for Probe {
    fn classes(&self) -> Vec<ScriptClass> {
        vec![]
    }
    fn has_class(&self, n: &str) -> bool {
        n == "Probe"
    }
    fn attach(&self, _: &mut World, n: NodeId, class: &str) -> Result<(), String> {
        if class != "Probe" {
            return Err(format!("no class {class}"));
        }
        self.speed.borrow_mut().insert(n, 1.into());
        Ok(())
    }
    fn detach(&self, _: &mut World, n: NodeId) {
        self.speed.borrow_mut().remove(&n);
    }
    fn callback(&self, w: &mut World, nodes: &[NodeId], cb: Callback, _: f64) {
        for n in nodes {
            if w.alive(*n) {
                self.seen.borrow_mut().push(format!("{cb:?} {}", w.node(*n).name));
                // Scripts may free nodes, themselves included, at any time.
                if cb == Callback::Process {
                    w.queue_free(*n);
                }
            }
        }
    }
    fn has_method(&self, _: &World, _: NodeId, m: &str) -> bool {
        m == "Hit"
    }
    fn call(&self, w: &mut World, n: NodeId, m: &str, a: &[Value]) -> Result<Value, String> {
        self.seen.borrow_mut().push(format!("{m}{}", serde_json::Value::from(a.iter().map(Value::to_json).collect::<Vec<_>>())));
        w.call(n, "hide", &[])
    }
    fn get(&self, _: &World, n: NodeId, name: &str) -> Option<Value> {
        (name == "speed").then(|| self.speed.borrow()[&n].clone())
    }
    fn set(&self, _: &mut World, n: NodeId, name: &str, v: Value) -> Option<Result<(), String>> {
        (name == "speed").then(|| {
            self.speed.borrow_mut().insert(n, v);
            Ok(())
        })
    }
    fn state(&self, _: &World, _: NodeId) -> BTreeMap<String, Value> {
        BTreeMap::new()
    }
    fn save(&self, _: &World) -> Vec<u8> {
        vec![]
    }
    fn load(&self, _: &mut World, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn script_lifecycle_exports_and_signals() {
    let files = [("main.scene", "[Node2D] Root\n  script = \"Probe\"\n  speed = 7\n  [Node2D] Kid\n    script = \"Probe\"\n    bogus = 1\n    on hit -> ..Hit(\"extra\")\n  [Node2D] Bad\n    script = \"Nope\"\n")];
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&files)));
    let host = Rc::new(Probe::default());
    w.set_host(Some(host.clone()));
    w.start().unwrap();
    assert_eq!(*host.seen.borrow(), ["EnterTree Root", "EnterTree Kid", "Ready Kid", "Ready Root"]);
    let (root, kid) = (w.scene_root(), at(&w, "Kid"));
    assert_eq!(w.get(root, "speed"), Some(Value::Int(7)));
    let e = errors(&w).join("\n");
    assert!(e.contains("`bogus`") && e.contains("no class Nope"), "{e}");
    w.emit(kid, "hit", &[Value::Int(2)]);
    assert_eq!(host.seen.borrow().last().unwrap(), "Hit[2,\"extra\"]");
    host.seen.borrow_mut().clear();
    w.step(vec![]);
    assert_eq!(*host.seen.borrow(), ["PhysicsProcess Root", "PhysicsProcess Kid", "Process Root", "Process Kid", "ExitTree Bad", "ExitTree Kid", "ExitTree Root"].iter().filter(|s| !s.contains("Bad")).map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(!w.alive(root) && host.speed.borrow().is_empty());
}

#[test]
fn input_taps_within_one_tick_count_once() {
    let mut w = world(&[]);
    w.input.bindings.insert("jump".into(), vec!["key:Space".into(), "pad:south".into()]);
    let key = |p| InputEvent::Key { key: "Space".into(), pressed: p };
    w.step(vec![key(true), key(false)]);
    assert!(w.input.just_pressed("jump") && !w.input.pressed("jump") && w.input.just_released("jump"));
    w.step(vec![]);
    assert!(!w.input.just_pressed("jump"));
    w.step(vec![InputEvent::Action { action: "jump".into(), strength: 1.0 }]);
    assert!(w.input.just_pressed("jump") && w.input.pressed("jump"));
    w.step(vec![InputEvent::ReleaseAll]);
    assert!(w.input.just_released("jump"));
}

#[test]
fn values_round_trip() {
    let mut w = world(&[]);
    let id = at(&w, "Hero");
    for (k, v) in [("modulate", json!("#12345678")), ("position", json!([0.1, -2])), ("meta", json!({"a": [1, null, {"b": 2.5}]}))] {
        w.set(id, k, Value::from_json(&v)).unwrap();
        let got = w.get(id, k).unwrap();
        assert_eq!(got.to_json(), v);
        let mut bin = vec![];
        got.encode(&mut bin);
        assert_eq!(value::Reader::new(&bin).value().unwrap(), got);
    }
    assert!(SceneDoc::parse(MAIN).unwrap().text().contains("Inner.modulate"));
}

#[test]
fn nodes_outside_the_tree_wait_until_they_are_added() {
    let mut w = world(&[]);
    let part = w.instantiate_orphan("part.scene").unwrap();
    let timer = w.create_orphan("Timer", "T").unwrap();
    w.set(timer, "wait_time", 0.1.into()).unwrap();
    w.set(timer, "autostart", true.into()).unwrap();
    w.add_child(part, timer).unwrap();
    for _ in 0..10 {
        w.step(vec![]);
    }
    assert!(!w.in_tree(part) && !w.node(timer).ready && w.of_type(nodes::Timer::ID).len() == 1);
    let snap = w.save_snapshot();
    let root = w.scene_root();
    w.add_child(root, part).unwrap();
    assert!(w.node(timer).ready && w.get(timer, "running").unwrap().as_bool());
    assert!(w.add_child(root, part).unwrap_err().contains("already has a parent"));
    assert_eq!(w.of_type(nodes::Timer::ID).len(), 2);
    w.remove_child(root, part).unwrap();
    assert!(w.alive(timer) && w.of_type(nodes::Timer::ID).len() == 1);
    let kept = w.create("Node", "Music", w.root).unwrap();
    w.call(kept, "add_to_group", &["persistent".into()]).unwrap();
    w.change_scene("part.scene").unwrap();
    w.step(vec![]);
    assert!(w.alive(kept) && w.scene_root() != kept);
    w.load_snapshot(&snap).unwrap();
    assert!(!w.in_tree(part) && w.of_type(nodes::Timer::ID).len() == 1);
    w.free_now(part);
    assert!(!w.alive(timer));
    assert_eq!(errors(&w), Vec::<String>::new());
}

/// A window wider than the design shows more in stretch mode `expand`; picking must follow.
#[test]
fn rays_and_points_follow_the_visible_area() {
    let files = [("mote.toml", ""), ("main.scene", "[Node3D] L\n  [Camera3D] Cam\n    position = [0, 0, 10]\n")];
    let mut w = World::new(Settings::parse("").unwrap(), std::rc::Rc::new(mote_core::MemoryAssets::new(&files)));
    w.start().unwrap();
    let cam = w.find(w.scene_root(), "Cam").unwrap();
    let ask = |w: &mut World, m: &str, v: Value| w.call(cam, m, &[v]).unwrap();
    let mut meter = None;
    for (width, height) in [(1280.0, 720.0), (1600.0, 720.0), (1280.0, 960.0), (800.0, 400.0)] {
        w.step(vec![mote_core::input::InputEvent::Screen { width, height }]);
        let middle = ask(&mut w, "unproject_position", glam::Vec3::ZERO.into()).as_vec3();
        assert_eq!((middle.x, middle.y), (width / 2.0, height / 2.0));
        let p = glam::Vec3::new(2.0, 1.0, 0.0);
        let at = ask(&mut w, "unproject_position", p.into()).as_vec3();
        // More is shown, not everything smaller: a metre stays as large.
        assert!((at.x - middle.x - *meter.get_or_insert(at.x - middle.x)).abs() < 0.01, "{at}");
        let (from, dir) = (ask(&mut w, "project_ray_origin", at.truncate().into()).as_vec3(), ask(&mut w, "project_ray_normal", at.truncate().into()).as_vec3());
        let hit = from + dir * (-from.z / dir.z);
        assert!((hit - p).length() < 0.001, "{hit}");
    }
}

/// A material is written out in the node, or is the name of a file. A saved game keeps both.
#[test]
fn saved_games_keep_resource_files() {
    let files = [
        ("mote.toml", ""),
        ("main.scene", "[Node3D] L\n  [MeshInstance3D] A\n    material = \"red.mat\"\n  [MeshInstance3D] B\n    material = {\"albedo\": \"#ff0000\"}\n"),
        ("red.mat", "{\"albedo\": \"#ff0000\"}"),
    ];
    let mut w = World::new(Settings::parse("").unwrap(), std::rc::Rc::new(mote_core::MemoryAssets::new(&files)));
    w.start().unwrap();
    let before = w.readable_state();
    let save = w.write_save(&mut Default::default());
    w.load_save(&save).unwrap();
    assert_eq!(w.readable_state(), before);
}
