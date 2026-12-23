//! How much a crowd costs: `cargo run --release -p mote-crowd --example crowd_bench -- 3000`.
//! Units in three groups cross a 600 m city of blocks and meet in its streets.

use mote_core::glam::Vec3;
use mote_core::{MemoryAssets, Settings, Value, World};
use mote_crowd::Crowd;
use std::rc::Rc;
use std::time::Instant;

fn main() {
    let count: usize = std::env::args().nth(1).map_or(3000, |a| a.parse().unwrap());
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node3D] Root\n")])));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    let v = |x: f32, z: f32| Value::from(Vec3::new(x, 0.0, z));
    let rows: Vec<Value> = (0..600).map(|z| (0..600).map(|x| if x % 40 >= 12 && z % 40 >= 12 { '#' } else { '0' }).collect::<String>().as_str().into()).collect();
    w.call_global("crowd.set_cells", &[v(0.0, 0.0), rows.into()]).unwrap();
    let goals = [(565.0, 565.0), (5.0, 565.0), (565.0, 5.0)];
    let starts = [(1.0, 1.0), (561.0, 1.0), (1.0, 561.0)];
    let mut ids = vec![];
    for i in 0..count {
        let (g, k) = (i % 3, i / 3);
        let p = v(starts[g].0 + (k % 14) as f32 * 0.75, starts[g].1 + ((k / 14) % 200) as f32 * if g == 2 { -0.75 } else { 0.75 });
        let id = w.call_global("crowd.add", &[p, (g as i64).into(), (1.2 + (i % 7) as f32 * 0.2).into()]).unwrap();
        w.call_global("crowd.move_to", &[id.clone(), v(goals[g].0, goals[g].1)]).unwrap();
        ids.push(id);
    }
    let mut times = vec![];
    let mut sense = vec![];
    for t in 0..60 * 60 {
        let s = Instant::now();
        w.step(vec![]);
        times.push(s.elapsed().as_secs_f64() * 1000.0);
        if t % 30 == 0 {
            let s = Instant::now();
            w.call_global("crowd.nearest", &[ids.clone().into(), 1.into(), 30.0.into()]).unwrap();
            sense.push(s.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let show = |name: &str, v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        println!("{name}: median {:.2} ms, 99% {:.2} ms, worst {:.2} ms", v[v.len() / 2], v[v.len() * 99 / 100], v[v.len() - 1]);
    };
    println!("{count} units, 600 x 600 m, 60 s of game time");
    show("tick", &mut times);
    show("every unit looks for the nearest enemy within 30 m", &mut sense);
    let s = Instant::now();
    let b = w.save_snapshot();
    println!("snapshot: {:.2} ms, {} KB", s.elapsed().as_secs_f64() * 1000.0, b.len() / 1024);
}
