//! How long the picture of a land takes: `jumps <recipe> [seed]`.
use mote_core::glam::Vec3;
use mote_land::{draw::View, ground::Land, recipe::Recipe};
use std::{sync::Arc, time::Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let land = Arc::new(Land::new(Recipe::parse(&std::fs::read_to_string(&args[1]).expect("recipe")).expect("recipe"), args.get(2).map_or(7, |s| s.parse().expect("seed"))));
    let mut view = View::default();
    let (felled, hidden) = Default::default();
    let mut look = |name: &str, eye: Vec3, frames: usize| {
        let mut slowest = 0.0f32;
        let start = Instant::now();
        let mut last = 0;
        for f in 0..frames {
            let t = Instant::now();
            for part in ["ground", "water", "houses", "trees", "plants", "rocks"] {
                view.draw(&land, &felled, &hidden, part, 2.0, 1.0, eye, &mut vec![]);
            }
            slowest = slowest.max(t.elapsed().as_secs_f32() * 1000.0);
            std::thread::sleep(std::time::Duration::from_millis(10));
            if view.is_waiting() {
                last = f + 1;
            }
        }
        println!("{name}: {last} pictures, slowest {slowest:.0} ms, all {:.0} ms", start.elapsed().as_secs_f32() * 1000.0);
    };
    let at = |x: f32, z: f32| Vec3::new(x, land.height(mote_core::glam::DVec2::new(x as f64, z as f64)) + 60.0, z);
    look("start", at(0.0, 0.0), 200);
    look("jump 5 km", at(5000.0, 0.0), 200);
    look("jump 300 m", at(5300.0, 0.0), 200);
    look("jump 150 m", at(5300.0, 150.0), 200);
    let mut slow = vec![];
    for i in 0..600 {
        let t = Instant::now();
        for part in ["ground", "trees", "plants"] {
            view.draw(&land, &felled, &hidden, part, 2.0, 1.0, at(5300.0 + i as f32 * 0.7, 150.0), &mut vec![]);
        }
        slow.push(t.elapsed().as_secs_f32() * 1000.0);
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    slow.sort_by(f32::total_cmp);
    println!("moving 40 m/s: median {:.2} ms, 95 % {:.1}, slowest {:.0}", slow[300], slow[570], slow[599]);
}
