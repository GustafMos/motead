//! An island that somebody drew: it lies in open sea, looks as in its plan, and changes nothing on the mainland.
use mote_core::glam::DVec2;
use mote_land::ground::{For, Land};
use mote_land::heights::HeightMap;
use mote_land::recipe::Recipe;

const RECIPE: &str = r##"{
  "size": 12000,
  "bands": [
    {"name": "hills", "at": 0.1, "height": 220, "relief": 80, "woods": 0.4, "fields": 0.6, "trees": [["pine", 1]]},
    {"name": "coast", "at": 0.35, "height": 30, "relief": 15, "woods": 0.1, "fields": 0.9, "trees": [["pine", 1]]},
    {"name": "sea", "at": 0.6, "height": -30, "relief": 20}
  ],
  "houses": [{"name": "cottage", "width": 8, "depth": 8, "height": 4}],
  "trees": [{"name": "pine", "height": 15, "width": 5, "color": "#2f4a2e"}],
  "places": [
    {"kind": "village", "count": 3, "layout": "along", "radius": 120, "people": 100, "apart": 1200, "bands": ["hills", "coast"], "houses": [["cottage", 1]]},
    {"kind": "port", "count": 0, "layout": "laid", "radius": 100, "apart": 0, "paved": true}
  ]ISLANDS
}"##;
const ISLANDS: &str = r#", "islands": [{"name": "Skarn", "plan": "skarn.json", "x": [-4000, 4000], "z": [2500, 5000], "band": {"name": "isle", "at": 0, "height": 0, "trees": [["pine", 1]]}}]"#;
const PLAN: &str = r#"{
  "size": [1200, 1200], "heights": {"file": "h.png", "low": LOW, "high": HIGH}, "cover": "c.png",
  "sites": [{"kind": "port", "name": "Skarn", "at": [0, 0], "radius": 80, "people": 40}],
  "houses": [["cottage", 0, 0, 0, 0], ["cottage", 8, 0, 0, 0], ["cottage", 0, 40, 2, 0]],
  "roads": [{"kind": "track", "points": [[0, 20], [-200, 20]]}],
  "levels": [{"a": [0, 330], "b": [0, 470], "half": 3, "y": 1.8}],
  "walls": [[[-60, -100], [60, -100]]],
  "vines": [{"at": [-100, 100], "half": [20, 30], "turn": 0}]
}"#;

fn land(with: bool, seed: u64) -> Land {
    const N: usize = 121;
    // A cone of 40 m that meets the sea about 330 m from its middle.
    let far = |i: usize| ((i % N) as f64 * 10.0 - 600.0).hypot((i / N) as f64 * 10.0 - 600.0);
    let map = HeightMap { wide: N, high: N, metres: (0..N * N).map(|i| (40.0 - far(i) * 0.12).max(-28.0) as f32).collect() };
    let (heights, low, high) = map.to_png().unwrap();
    let mut cover = vec![];
    let mut e = png::Encoder::new(&mut cover, N as u32, N as u32);
    e.set_color(png::ColorType::Rgb);
    e.write_header().unwrap().write_image_data(&[200, 0, 0].repeat(N * N)).unwrap();
    let plan = PLAN.replace("LOW", &low.to_string()).replace("HIGH", &high.to_string());
    let mut r = Recipe::parse(&RECIPE.replace("ISLANDS", if with { ISLANDS } else { "" })).unwrap();
    r.load(|f| match f { "skarn.json" => Some(plan.clone().into_bytes()), "h.png" => Some(heights.clone()), "c.png" => Some(cover.clone()), _ => None }).unwrap();
    Land::new(r, seed)
}

#[test]
fn an_island_finds_a_berth_in_open_sea_and_looks_as_in_its_plan() {
    for seed in [3, 8] {
        let l = land(true, seed);
        let s = l.network.sites.iter().find(|s| s.name == "Skarn").expect("its place");
        let at = s.at;
        assert!((at.x.abs()) <= 4000.0 && (2500.0..=5000.0).contains(&at.y), "within its bounds: {at}");
        for q in [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y] {
            assert!(l.height(at + q * 560.0) < -3.0, "water all around it");
        }
        let top = l.height(at + DVec2::new(0.0, 20.0));
        assert!((top - 38.0).abs() < 6.0, "its hill is there: {top}");
        assert_eq!(l.houses.iter().filter(|h| h.at.distance(at) < 100.0).count(), 3, "the houses of the plan and no others");
        // One walks out on the mole, beside it is water.
        let feet = l.surface(at + DVec2::new(0.0, 440.0), 2.0, 2, For::Feet);
        assert!((feet.height[0] - 1.8).abs() < 0.2, "the mole carries: {}", feet.height[0]);
        assert!(l.surface(at + DVec2::new(12.0, 440.0), 2.0, 2, For::Feet).height[0] < 0.0);
        assert!(l.relief.isles[0].is_walled(at + DVec2::new(10.0, -100.0), 0.5) && !l.relief.isles[0].is_walled(at + DVec2::new(10.0, -110.0), 0.5));
        assert!(l.relief.isles[0].vines(at + DVec2::new(-100.0, 100.0)) > 15.0);
    }
}

#[test]
fn the_mainland_stays_as_it_was_without_the_island() {
    let (with, without) = (land(true, 3), land(false, 3));
    let isle = with.network.sites.iter().find(|s| s.name == "Skarn").unwrap().at;
    let same: Vec<_> = with.houses.iter().filter(|h| h.at.distance(isle) > 600.0).map(|h| (h.at, h.y.to_bits(), h.quarter)).collect();
    assert!(same == without.houses.iter().map(|h| (h.at, h.y.to_bits(), h.quarter)).collect::<Vec<_>>(), "every house");
    for i in 0..60 {
        let p = DVec2::new(i as f64 * 190.0 - 5600.0, (i * 37 % 60) as f64 * 110.0 - 5600.0);
        if p.distance(isle) > 900.0 {
            assert_eq!(with.height(p).to_bits(), without.height(p).to_bits(), "the ground at {p}");
        }
    }
}
