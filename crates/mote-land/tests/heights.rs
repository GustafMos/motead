use mote_core::glam::DVec2;
use mote_land::ground::{For, Land};
use mote_land::heights::HeightMap;
use mote_land::recipe::Recipe;

const RECIPE: &str = r#"{"size": 6000, "heights": {"file": "h.png", "low": LOW, "high": HIGH}, "bands": [{"name": "hills", "at": 0.5, "height": 100}]}"#;

fn land(map: &HeightMap) -> Land {
    let (png, low, high) = map.to_png().unwrap();
    let mut r = Recipe::parse(&RECIPE.replace("LOW", &low.to_string()).replace("HIGH", &high.to_string())).unwrap();
    r.load(|f| (f == "h.png").then_some(png.clone())).unwrap();
    Land::new(r, 3)
}

#[test]
fn a_land_has_the_shape_of_its_height_map() {
    // A slope down to the sea with a round hill, finer than the grid of 100 m.
    const N: usize = 601;
    let shape = |x: f64, z: f64| (90.0 - z * 0.04 + 60.0 * (-((x - 800.0).powi(2) + (z + 900.0).powi(2)) / 9000.0).exp()) as f32;
    let place = |k: usize| k as f64 * 10.0 - 3000.0;
    let map = HeightMap { wide: N, high: N, metres: (0..N * N).map(|i| shape(place(i % N), place(i / N))).collect() };
    let (png, low, high) = map.to_png().unwrap();
    let back = HeightMap::from_png(&png, low, high).unwrap();
    assert!(back.metres.iter().zip(&map.metres).all(|(a, b)| (a - b).abs() < 0.01), "sixteen bits are kept");

    let l = land(&map);
    assert!((l.relief.base(DVec2::new(800.0, -900.0)) - shape(800.0, -900.0)).abs() < 6.0, "the hill is there: {}", l.relief.base(DVec2::new(800.0, -900.0)));
    assert!(l.height(DVec2::new(0.0, 2800.0)) < 0.0, "below 0 is the sea");
    // The same again from its own heights.
    let s = l.surface(DVec2::splat(-3000.0), 10.0, N, For::Sight);
    let again = land(&HeightMap { wide: N, high: N, metres: s.height.clone() });
    let off: f32 = (0..N * N).step_by(97).map(|i| (again.relief.base(DVec2::new(place(i % N), place(i / N))) - s.height[i]).abs()).sum::<f32>() / (N * N / 97) as f32;
    assert!(off < 3.0, "{off} m off in the middle");
}

#[test]
fn mistakes_are_named() {
    let mut r = Recipe::parse(&RECIPE.replace("LOW", "0").replace("HIGH", "10")).unwrap();
    assert!(r.load(|_| None).unwrap_err().contains("h.png"));
    assert!(r.load(|_| Some(vec![1, 2, 3])).is_err());
    assert!(Recipe::parse(&RECIPE.replace("LOW", "10").replace("HIGH", "10")).unwrap_err().contains("high"));
}
