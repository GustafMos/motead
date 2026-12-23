//! Scripts together with a real engine module: the typed physics functions and body signals.

mod common;
use common::*;
use mote_core::input::InputEvent;
use mote_core::{MemoryAssets, Settings, Value, World};
use mote_script::{CSharpHost, CoreClr};
use std::rc::Rc;

const SCENE: &str = r#"
[Node2D] Level
  [StaticBody2D] Ground
    position = [0, 100]
    [CollisionShape2D] S
      size = [2000, 20]
  [CharacterBody2D] Runner
    script = "Runner"
    position = [0, 60]
    [CollisionShape2D] S
      size = [16, 16]
  [Area2D] Coin
    groups = ["coins"]
    position = [120, 75]
    [CollisionShape2D] S
      shape = "circle"
      radius = 8
"#;

#[test]
fn a_character_runs_jumps_and_collects() {
    let Some(dir) = project("physics") else { return };
    let mut settings = Settings::default();
    settings.input = [("jump", "key:Space"), ("left", "key:A"), ("right", "key:D")].map(|(a, k)| (a.to_string(), vec![k.to_string()])).into();
    let mut w = World::new(settings.clone(), Rc::new(MemoryAssets::new(&[("main.scene", SCENE)])));
    w.add_module(Box::new(mote_physics::Physics::new(&settings)));
    w.set_host(Some(Rc::new(CSharpHost::new(CoreClr::load(&build(&dir)).unwrap()).unwrap())));
    w.start().unwrap();
    let r = at(&w, "Runner");
    let key = |k: &str, pressed| InputEvent::Key { key: k.into(), pressed };
    steps(&mut w, 60);
    assert_eq!(errors(&w), Vec::<String>::new());
    let y = w.get(r, "position").unwrap().as_vec2().y;
    assert!((y - 82.0).abs() < 1.0, "stands on the ground: {y}");
    assert_eq!(field(&w, r, "Below").as_str(), "Ground");
    assert_eq!(field(&w, r, "Struck").as_vec2().y, -1.0);
    assert_eq!(call(&mut w, r, "Around", &[]), Value::Int(1));
    let snap = w.save_snapshot();
    let run = |w: &mut World| {
        w.step(vec![key("D", true), key("Space", true)]);
        steps(w, 60);
        (w.state_hash(), field(w, r, "Coins"), field(w, r, "Highest").as_f64(), w.get(r, "position").unwrap().as_vec2().x)
    };
    let first = run(&mut w);
    assert_eq!(first.1, Value::Int(1));
    assert!(first.2 < 60.0 && first.3 > 150.0, "{first:?}");
    w.load_snapshot(&snap).unwrap();
    assert_eq!(run(&mut w), first);
}
