//! How many places of a land can be reached on foot, how much longer than straight that is, and how long it takes to find out.
//! `cargo run --release -p mote-land --example ways -- <recipe.json> <seed>`
use mote_land::{ground::Land, recipe::Recipe};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let recipe = Recipe::parse(&std::fs::read_to_string(&a[0]).expect("recipe")).expect("recipe");
    let t = Instant::now();
    let land = Land::new(recipe, a[1].parse().expect("seed"));
    println!("made in {:.1} s", t.elapsed().as_secs_f32());
    let sites = &land.network.sites;
    let from = sites.iter().min_by(|a, b| a.at.length().total_cmp(&b.at.length())).expect("a place").at;
    let (mut missing, mut longer, mut slow) = (vec![], vec![], 0.0f32);
    for s in sites.iter().step_by(7) {
        let t = Instant::now();
        let way = land.network.route(&land.relief, from, s.at);
        slow = slow.max(t.elapsed().as_secs_f32());
        match way {
            Some(w) => longer.push(w.windows(2).map(|p| p[0].distance(p[1])).sum::<f64>() / from.distance(s.at).max(1.0)),
            None => missing.push((s.name.clone(), s.at)),
        }
    }
    longer.sort_by(f64::total_cmp);
    println!("{} ways, {} missing {:?}; {:.2} times as long as straight in the middle, {:.2} at most; the slowest took {:.0} ms", longer.len(), missing.len(), missing, longer[longer.len() / 2], longer[longer.len() - 1], slow * 1000.0);

    // The same for those who keep off the roads: how much of the way is on or close by a road, its length and the time.
    let near_road = |p: mote_core::glam::DVec2| land.network.roads.iter().any(|r| r.points.windows(2).any(|w| {
        let ab = w[1].at - w[0].at;
        let k = ((p - w[0].at).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
        p.distance(w[0].at + ab * k) < 25.0
    }));
    for roads in [1.0f32, 0.0] {
        let (mut on, mut all, mut length, mut time, mut slow, mut ways) = (0usize, 0usize, 0.0, 0.0f32, 0.0f32, 0);
        for s in sites.iter().filter(|s| s.at.distance(from) > 800.0 && s.at.distance(from) < 8000.0) {
            let t = Instant::now();
            let way = land.network.route_keeping(&land.relief, from, s.at, roads);
            let took = t.elapsed().as_secs_f32();
            (time, slow) = (time + took, slow.max(took));
            let Some(mut w) = way else { continue };
            w.insert(0, from);
            ways += 1;
            for l in w.windows(2) {
                length += l[0].distance(l[1]);
                for k in 0..10 {
                    all += 1;
                    on += near_road(l[0].lerp(l[1], k as f64 / 10.0)) as usize;
                }
            }
        }
        println!("roads {roads}: {ways} ways, {:.0} km, {:.0} % within 25 m of a road; {:.1} ms a way, {:.0} ms the slowest", length / 1000.0, on as f64 / all as f64 * 100.0, time * 1000.0 / ways as f32, slow * 1000.0);
    }
}
