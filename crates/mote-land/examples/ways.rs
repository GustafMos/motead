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
}
