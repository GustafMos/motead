//! Draw a land from above: `cargo run --release -p mote-land --example map -- <recipe.json> <seed> <out.png> [x z metres]`.

use mote_core::glam::DVec2;
use mote_land::ground::{For, Land};
use mote_land::recipe::Recipe;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut r = Recipe::parse(&std::fs::read_to_string(&a[0]).expect("the recipe")).unwrap_or_else(|e| panic!("{e}"));
    let folder = std::path::Path::new(&a[0]).parent().expect("a file").to_path_buf();
    r.load(|f| std::fs::read(folder.join(f)).ok()).unwrap_or_else(|e| panic!("{e}"));
    let t = Instant::now();
    let l = Land::new(r, a[1].parse().expect("a seed"));
    let n = &l.network;
    println!("{:.2} s, {} rivers, {} places, {} houses, {:.0} km of roads, {:.0} km of rails", t.elapsed().as_secs_f32(), l.relief.rivers.len(), n.sites.len(), l.houses.len(), n.roads.iter().map(|r| r.length).sum::<f32>() / 1000.0, n.rails.len() as f32 * 0.015);
    println!("{} bridges broken, {} left, {} gaps in walls, {} fords, {} climbs, {} forests", n.broken.len(), n.roads.iter().map(|w| w.points.windows(2).filter(|p| !p[0].free && p[1].free).count()).sum::<usize>() - n.broken.len(), n.gaps.len(), l.relief.fords.len(), n.climbs.len(), n.forests.len());
    for i in &l.recipe.islands {
        println!("island {} at {:.0} {:.0}", i.name, i.at.x, i.at.y);
    }
    let v: Vec<f64> = a[3..].iter().map(|x| x.parse().expect("a number")).collect();
    let (at, across) = if v.len() == 3 { (DVec2::new(v[0], v[1]), v[2]) } else { (DVec2::ZERO, l.half() * 2.0) };
    if v.is_empty() {
        for s in n.sites.iter().filter(|s| s.radius > 160.0) {
            println!("  {} {} at {:.0} {:.0}, {}{}", l.recipe.places[s.place].kind, s.name, s.at.x, s.at.y, l.recipe.bands[s.band].name, if n.stations.iter().any(|t| std::ptr::eq(&n.sites[t.0], s)) { ", station" } else { "" });
        }
    }
    const SIZE: usize = 1400;
    let step = across / SIZE as f64;
    let t = Instant::now();
    let s = l.surface(at - across / 2.0, step, SIZE, For::Sight);
    println!("{:.2} us for each point", t.elapsed().as_secs_f64() * 1e6 / (SIZE * SIZE) as f64);
    let mut img = image::RgbImage::new(SIZE as u32, SIZE as u32);
    for i in 0..SIZE * SIZE {
        let h = s.height[i];
        let up = if i > SIZE { s.height[i - SIZE - 1] } else { h };
        let light = ((up - h) / step as f32 * -1.1 + 0.8).clamp(0.2, 1.3);
        let k = (h / 1700.0).clamp(0.0, 1.0);
        let mut c = [110.0 + 100.0 * k, 135.0 + 50.0 * k, 75.0 + 110.0 * k];
        if s.crop[i] > 0.0 && s.hedge[i] > 0.0 {
            c = [150.0 + 70.0 * s.crop[i], 150.0 + 30.0 * s.crop[i], 80.0];
        }
        let w = s.woods[i];
        c = [c[0] * (1.0 - w) + 45.0 * w, c[1] * (1.0 - w) + 75.0 * w, c[2] * (1.0 - w) + 45.0 * w];
        if s.paved[i] > 0.5 {
            c = [150.0, 145.0, 135.0];
        }
        if s.road[i] < step as f32 * 0.5 {
            c = [[190.0, 160.0, 110.0], [235.0, 215.0, 160.0], [30.0, 30.0, 30.0]][s.road_kind[i] as usize];
        }
        if h < 0.0 || h < s.water[i] || s.river[i] < step as f32 * 0.3 {
            c = [60.0, 95.0, 130.0];
        }
        let p = s.at + DVec2::new((i % SIZE) as f64, (i / SIZE) as f64) * step;
        if s.wall[i] < step as f32 * 0.8 {
            c = [230.0, 230.0, 240.0];
        } else if l.mines(p) > 0.3 && (i % SIZE + i / SIZE) % 3 == 0 {
            c = [220.0, 60.0, 40.0];
        }
        img.put_pixel((i % SIZE) as u32, (i / SIZE) as u32, image::Rgb(c.map(|c| (c * light) as u8)));
    }
    // Bridges that are gone in red, gaps in walls and fords in yellow.
    let left = n.roads.iter().flat_map(|w| w.points.windows(2)).filter(|p| !p[0].free && p[1].free).map(|p| (p[1].at, [40, 255, 60]));
    for (p, c) in left.chain(n.broken.iter().map(|b| (b.end, [255, 30, 30]))).chain(n.gaps.iter().map(|g| (g.0, [255, 230, 0]))).chain(l.relief.fords.iter().map(|f| (*f, [120, 255, 255]))) {
        let q = (p - s.at) / step;
        for k in 0..25 {
            let (x, y) = (q.x as i64 + k % 5 - 2, q.y as i64 + k / 5 - 2);
            if (0..SIZE as i64).contains(&x) && (0..SIZE as i64).contains(&y) {
                img.put_pixel(x as u32, y as u32, image::Rgb(c));
            }
        }
    }
    for h in &l.houses {
        let (lo, hi) = ((h.at - h.half - s.at) / step, (h.at + h.half - s.at) / step);
        for y in lo.y.max(0.0) as usize..(hi.y.max(-1.0) + 1.0) as usize {
            for x in lo.x.max(0.0) as usize..(hi.x.max(-1.0) + 1.0) as usize {
                if x < SIZE && y < SIZE {
                    img.put_pixel(x as u32, y as u32, image::Rgb([165, 70, 50]));
                }
            }
        }
    }
    // Trams in green, the underground in blue, with their stops.
    for l in &l.lines {
        let c = if l.kind == mote_land::old_town::LineKind::Tram { [20, 160, 60] } else { [40, 90, 240] };
        let dots = l.points.windows(2).flat_map(|w| { let n = w[0].distance(w[1]).ceil().max(1.0); (0..n as usize).map(move |i| (w[0].lerp(w[1], i as f64 / n), 1)) }).chain(l.stops.iter().map(|s| (s.0, 5)));
        for (p, wide) in dots {
            let q = (p - s.at) / step;
            for k in 0..wide * wide {
                let (x, y) = (q.x as i64 + k % wide - wide / 2, q.y as i64 + k / wide - wide / 2);
                if (0..SIZE as i64).contains(&x) && (0..SIZE as i64).contains(&y) {
                    img.put_pixel(x as u32, y as u32, image::Rgb(c));
                }
            }
        }
    }
    img.save(&a[2]).unwrap();
}
