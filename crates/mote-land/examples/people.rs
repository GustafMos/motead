//! What a full region costs: `cargo run --release -q -p mote-land --example people -- path/to/region.json`
//! Somebody walks 2.5 km out of the largest city among 30,000 people, five times faster than anyone can.
use mote_core::glam::Vec3;
use mote_core::{MemoryAssets, Settings, Value, World};
use std::{rc::Rc, time::Instant};

fn main() {
    let text = std::fs::read_to_string(std::env::args().nth(1).expect("a recipe file")).unwrap();
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node3D] Root\n"), ("land.json", &text)])));
    w.add_module(Box::new(mote_land::Lands::new()));
    w.add_module(Box::new(mote_crowd::Crowd::new()));
    w.start().unwrap();
    let call = |w: &mut World, f: &str, a: &[Value]| w.call_global(f, a).unwrap();
    let t = Instant::now();
    call(&mut w, "land.open", &["land.json".into(), 7.into()]);
    println!("land: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    let kinds = serde_json::json!([{"team": 1, "speed": 0.7, "wanders": 0.3}, {"team": 2, "speed": 1.4, "wanders": 0.05}, {"team": 3, "ghost": true}]);
    call(&mut w, "folk.set_kinds", &[Value::from_json(&kinds)]);
    for (k, n) in [(0, 24_000), (1, 2_000), (2, 4_000)] {
        call(&mut w, "folk.scatter", &[k.into(), n.into()]);
    }
    let city = call(&mut w, "land.places", &["".into()]).as_list().iter().max_by_key(|p| p.field("people").as_i64()).unwrap().clone();
    let at = city.field("position").as_vec3();
    let t = Instant::now();
    call(&mut w, "land.load_now", &[at.into(), 384.0.into()]);
    println!("first ground at {}: {:.0} ms", city.field("name").as_str(), t.elapsed().as_secs_f64() * 1e3);
    let me = call(&mut w, "crowd.add", &[at.into(), 0.into()]);
    call(&mut w, "land.watch", &[vec![me.clone()].into()]);
    let mut times = vec![];
    let (mut most, mut saves) = (0, vec![]);
    for i in 0..60 * 360 {
        let p = at + Vec3::new(0.0, 0.0, -(i as f32) * 7.0 / 60.0);
        call(&mut w, "crowd.place", &[me.clone(), p.into()]);
        if i % 1200 == 600 {
            call(&mut w, "folk.noise", &[p.into(), 1500.0.into(), 1.into()]);
        }
        let t = Instant::now();
        w.step(vec![]);
        times.push(t.elapsed().as_secs_f64() * 1e3);
        most = most.max(call(&mut w, "crowd.count", &[]).as_i64());
        if i % 3600 == 0 {
            let t = Instant::now();
            let s = w.save_snapshot().len();
            saves.push(format!("{} KB in {:.1} ms", s / 1000, t.elapsed().as_secs_f64() * 1e3));
        }
    }
    let worst = times.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
    println!("slowest tick {:.1} ms, number {}", worst.1, worst.0);
    times.sort_by(f64::total_cmp);
    let at = |q: f64| times[(times.len() as f64 * q) as usize];
    println!("ticks: middle {:.2} ms, 99 % below {:.2}, 99.9 % below {:.2}; at most {most} units", at(0.5), at(0.99), at(0.999));
    println!("groups {}, people {:?}, snapshots {saves:?}", call(&mut w, "folk.bands", &[]).as_list().len(), call(&mut w, "folk.count", &[]).as_list());
}
