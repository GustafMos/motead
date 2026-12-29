//! A place by the sea that asks for a quay gets one, and the land elsewhere stays as it was.
use mote_core::glam::DVec2;
use mote_land::ground::{For, Land};
use mote_land::heights::HeightMap;
use mote_land::recipe::Recipe;

const RECIPE: &str = r##"{
  "size": 6000,
  "heights": {"file": "h.png", "low": LOW, "high": HIGH},
  "bands": [{"name": "coast", "at": 0.5, "height": 10, "trees": [["pine", 1]]}],
  "houses": [{"name": "cottage", "width": 8, "depth": 8, "height": 4}],
  "trees": [{"name": "pine", "height": 15, "width": 5, "color": "#2f4a2e"}],
  "places": [{"kind": "port", "count": 1, "layout": "streets", "radius": 200, "people": 500, "apart": 1000, "harbour": true, "quay": QUAY, "houses": [["cottage", 1]]}]
}"##;

/// Land that falls to the sea towards +z, with its shore across the middle.
fn land(quay: bool, seed: u64) -> Land {
    const N: usize = 61;
    let map = HeightMap { wide: N, high: N, metres: (0..N * N).map(|i| (-((i / N) as f32 - 30.0) * 100.0 * 0.02).clamp(-20.0, 20.0)).collect() };
    let (heights, low, high) = map.to_png().unwrap();
    let mut r = Recipe::parse(&RECIPE.replace("LOW", &low.to_string()).replace("HIGH", &high.to_string()).replace("QUAY", &quay.to_string())).unwrap();
    r.load(|f| (f == "h.png").then(|| heights.clone())).unwrap();
    Land::new(r, seed)
}

#[test]
fn a_port_gets_a_quay_at_its_shore() {
    let l = land(true, 4);
    let h = l.relief.havens.first().expect("a harbour");
    assert!(h.out.y > 0.9, "the sea lies to +z: {}", h.out);
    assert!(h.quay.len() >= 3 && h.jetties.len() == 2);
    for w in h.quay.windows(2) {
        let m = w[0].lerp(w[1], 0.5);
        assert!((l.height(m) - 1.7).abs() < 0.05, "one stands on the quay");
        assert!((l.height(m - h.out * 8.0) - 1.7).abs() < 0.3, "the ground behind it is filled up");
        assert!(l.height(m + h.out * 14.0) < 0.2 || h.masonry.level(m + h.out * 14.0).is_some_and(|d| d.0 < 0.0), "and the sea lies before it");
    }
    for tip in h.jetties.iter().chain([&h.head]) {
        assert!((l.height(*tip - h.out * 1.0) - 1.7).abs() < 0.1, "jetties and the mole carry people");
    }
}

#[test]
fn without_a_quay_the_land_is_as_it_was_and_far_from_one_too() {
    let (with, without) = (land(true, 4), land(false, 4));
    assert!(without.relief.havens.is_empty());
    let h = &with.relief.havens[0];
    assert_eq!(with.houses.len(), without.houses.len(), "no house moves");
    for k in 0..400 {
        let p = DVec2::new((k % 20) as f64 * 220.0 - 2100.0, (k / 20) as f64 * 220.0 - 2100.0);
        if h.masonry.level(p).is_none() && p.distance(h.quay[h.quay.len() / 2]) > 400.0 {
            let (a, b) = (with.surface(p, 2.0, 2, For::Sight), without.surface(p, 2.0, 2, For::Sight));
            assert_eq!(a.height, b.height, "at {p}");
        }
    }
}
