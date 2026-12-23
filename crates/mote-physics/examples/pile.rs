//! Measures the cost of a tick: `cargo run --release -p mote-physics --example pile`.

use mote_core::glam::{vec2, vec3};
use mote_core::{MemoryAssets, NodeId, Settings, Value, World};
use mote_physics::Physics;
use std::rc::Rc;
use std::time::Instant;

fn add(w: &mut World, ty: &str, parent: NodeId, props: &[(&str, Value)]) -> NodeId {
    let id = w.create(ty, "", parent).unwrap();
    for (k, v) in props {
        w.set(id, k, v.clone()).unwrap();
    }
    w.enter(id);
    id
}

fn measure(name: &str, w: &mut World, ticks: usize) {
    let mut times: Vec<f64> = (0..ticks)
        .map(|_| {
            let t = Instant::now();
            w.step(vec![]);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / ticks as f64;
    println!("{name:<34} mean {mean:6.2} ms   median {:6.2}   99% {:6.2}   max {:6.2}", times[ticks / 2], times[ticks * 99 / 100], times[ticks - 1]);
}

fn world() -> World {
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node] Main\n")])));
    let p = Physics::new(&w.settings);
    w.add_module(Box::new(p));
    w.start().unwrap();
    w
}

fn main() {
    let mut w = world();
    let root = w.scene_root();
    // A bowl of 5000 separate static boxes, of which most are far from the pile.
    for i in 0..5000i64 {
        let (x, y) = if i < 200 { (i * 16 - 1600, 0) } else if i < 400 { ((i % 2) * 1400 - 700, -(i - 200) / 2 * 16) } else { ((i % 100) * 40 - 2000, 200 + i / 100 * 40) };
        let b = add(&mut w, "StaticBody2D", root, &[("position", vec2(x as f32, y as f32).into())]);
        add(&mut w, "CollisionShape2D", b, &[("size", vec2(16.0, 16.0).into())]);
    }
    for i in 0..1000 {
        let at = vec2((i % 40) as f32 * 30.0 - 585.0 + (i / 40 % 2) as f32 * 7.0, -30.0 - (i / 40) as f32 * 26.0);
        // Never asleep, so that every tick has all of them.
        let b = add(&mut w, "RigidBody2D", root, &[("position", at.into()), ("can_sleep", false.into())]);
        let shape = if i % 2 == 0 { "rect" } else { "circle" };
        add(&mut w, "CollisionShape2D", b, &[("shape", shape.into()), ("size", vec2(20.0, 20.0).into()), ("radius", 10.0.into())]);
    }
    println!("{} nodes", w.node_count());
    measure("first tick", &mut w, 1);
    measure("1000 active in 2D, falling", &mut w, 120);
    measure("1000 active in 2D, piled", &mut w, 600);
    let t = Instant::now();
    let save = w.save_snapshot();
    let saved = t.elapsed();
    let t = Instant::now();
    w.state_hash();
    let hashed = t.elapsed();
    let t = Instant::now();
    let physics = w.with_module::<Physics, _>(|_, p| mote_core::Module::save(p).len()).unwrap();
    println!("physics part of saving {:.1?}", t.elapsed());
    w.with_module::<Physics, _>(|_, p| {
        let s = &p.two.sim;
        for (n, l) in [("bodies", bincode::serialized_size(&s.bodies)), ("colliders", bincode::serialized_size(&s.colliders)), ("broad", bincode::serialized_size(&s.broad_phase)), ("narrow", bincode::serialized_size(&s.narrow_phase)), ("islands", bincode::serialized_size(&s.islands)), ("nodes", bincode::serialized_size(&p.two.bodies))] { println!("  {n} {}", l.unwrap()); }
    });
    let t = Instant::now();
    w.load_snapshot(&save).unwrap();
    println!("snapshot {} KB ({} KB physics)   save {saved:.1?}   hash {hashed:.1?}   load {:.1?}", save.len() / 1024, physics / 1024, t.elapsed());
    measure("after loading", &mut w, 60);
    for id in w.of_type(mote_core::nodes::RigidBody2D::ID) {
        w.set(id, "can_sleep", true.into()).unwrap();
    }
    for _ in 0..600 {
        w.step(vec![]);
    }
    measure("the same, allowed to sleep", &mut w, 200);

    let mut w = world();
    let root = w.scene_root();
    let ground = add(&mut w, "StaticBody3D", root, &[("position", vec3(0.0, -0.5, 0.0).into())]);
    add(&mut w, "CollisionShape3D", ground, &[("size", vec3(200.0, 1.0, 200.0).into())]);
    for i in 0..500 {
        let at = vec3((i % 8) as f32 * 1.2, 1.0 + (i / 64) as f32 * 1.3, (i / 8 % 8) as f32 * 1.2);
        let b = add(&mut w, "RigidBody3D", root, &[("position", at.into()), ("can_sleep", false.into())]);
        add(&mut w, "CollisionShape3D", b, &[("shape", ["box", "sphere", "capsule", "cylinder"][i % 4].into()), ("height", 1.4.into())]);
    }
    measure("500 active in 3D", &mut w, 400);
    let mut w = world();
    let root = w.scene_root();
    let rows: Vec<Value> = (0..100).map(|y| (0..200).map(|x| if y % 10 == 9 || x % 40 == 0 { 'X' } else { '.' }).collect::<String>().into()).collect();
    let set = Value::from_json(&serde_json::json!({"tile_size": [16, 16], "tiles": {"wall": {"solid": true}}, "legend": {"X": "wall"}}));
    let map = add(&mut w, "TileMapLayer", root, &[("tile_set", set), ("rows", rows.into())]);
    let heroes: Vec<NodeId> = (0..200)
        .map(|i| {
            let c = add(&mut w, "CharacterBody2D", root, &[("position", vec2(40.0 + (i % 20) as f32 * 150.0, 100.0 + (i / 20) as f32 * 160.0).into())]);
            add(&mut w, "CollisionShape2D", c, &[("size", vec2(12.0, 20.0).into())]);
            c
        })
        .collect();
    let run = |w: &mut World, turn: usize| {
        for (i, h) in heroes.iter().enumerate() {
            let vx = if (turn / 60 + i).is_multiple_of(2) { 120.0 } else { -120.0 };
            w.set(*h, "velocity", vec2(vx, 200.0).into()).unwrap();
            w.call(*h, "move_and_slide", &[]).unwrap();
        }
    };
    w.step(vec![]);
    let t = Instant::now();
    for i in 0..300 {
        run(&mut w, i);
        w.step(vec![]);
    }
    println!("{:<34} mean {:6.2} ms", "200 characters on tiles", t.elapsed().as_secs_f64() * 1e3 / 300.0);
    let t = Instant::now();
    for i in 0..60 {
        w.call(map, "set_cell", &[Value::Int(5), Value::Int(i % 8), "wall".into()]).unwrap();
        w.step(vec![]);
    }
    println!("{:<34} mean {:6.2} ms", "one tile of 20000 changed per tick", t.elapsed().as_secs_f64() * 1e3 / 60.0);
}
