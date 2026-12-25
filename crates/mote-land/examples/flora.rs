//! How much of each wild plant grows in some squares of a land, and how long asking takes:
//! `cargo run --release -p mote-land --example flora -- <recipe.json> <seed> [x z]`

use mote_core::glam::DVec2;
use mote_land::{ground::Land, recipe::Recipe};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let folder = std::path::Path::new(&a[0]).parent().unwrap();
    let mut r = Recipe::parse(&std::fs::read_to_string(&a[0]).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    r.load(|f| std::fs::read(folder.join(f)).ok()).unwrap_or_else(|e| panic!("{e}"));
    let seed = a[1].parse().unwrap();
    r.berth(seed);
    let l = Land::new(r, seed);
    let wild = l.recipe.wild.clone().expect("the recipe names a flora");
    let half = l.half();
    let given = a.get(3).map(|_| DVec2::new(a[2].parse().unwrap(), a[3].parse().unwrap()));
    // Rows of the land from north to south, or one place.
    let rows: Vec<Vec<DVec2>> = given.map_or_else(|| (0..12).map(|z| (0..6).map(|x| DVec2::new((x as f64 + 0.5) / 6.0 - 0.5, (z as f64 + 0.5) / 12.0 - 0.5) * half * 1.9).collect()).collect(), |p| vec![vec![p]]);
    let wide = if given.is_some() { 1000.0 } else { 600.0 };
    let began = std::time::Instant::now();
    let mut all = vec![vec![0; rows.len()]; wild.species.len()];
    let mut plants = 0;
    for (k, row) in rows.iter().enumerate() {
        for p in row {
            for q in l.flora(*p - wide / 2.0, *p + wide / 2.0) {
                all[q.kind][k] += 1;
                plants += q.plants;
            }
        }
    }
    let area = rows.iter().map(|r| r.len()).sum::<usize>() as f64 * wide * wide / 1e6;
    println!("patches on {area:.1} square km, by row from north to south; {:.1} ms a square km, {:.0} plants a hectare", began.elapsed().as_secs_f64() * 1000.0 / area, plants as f64 / area / 100.0);
    for (s, n) in wild.species.iter().zip(&all) {
        println!("{:20} {:6}  {}", s.name, n.iter().sum::<i32>(), n.iter().map(|v| format!("{v:5}")).collect::<String>());
    }
}
