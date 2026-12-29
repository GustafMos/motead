//! Old towns: closed blocks around a square, with lines of trams and one below the ground.
use mote_core::glam::DVec2;
use mote_land::ground::{For, Land};
use mote_land::old_town::LineKind;
use mote_land::recipe::Recipe;
use std::sync::OnceLock;

const RECIPE: &str = r##"{
  "size": 12000, "river_from": 6,
  "bands": [
    {"name": "hills", "at": 0.1, "height": 220, "relief": 80, "woods": 0.4, "fields": 0.6, "trees": [["spruce", 1]]},
    {"name": "plain", "at": 0.4, "height": 80, "relief": 15, "rough": 0.5, "woods": 0.1, "fields": 0.9, "trees": [["spruce", 1]]},
    {"name": "sea", "at": 0.9, "height": -30, "relief": 60}
  ],
  "houses": [
    {"name": "terrace", "width": 10, "depth": 12, "height": 9.6, "row": true},
    {"name": "corner", "width": 14, "depth": 14, "height": 9.6, "row": true, "hip": 4, "towers": [{"at": [-6, -6], "width": 4, "height": 10, "cap": 8, "color": "#416a56"}]},
    {"name": "church", "width": 14, "depth": 24, "height": 9},
    {"name": "hall", "width": 24, "depth": 16, "height": 9.6, "row": true},
    {"name": "cottage", "width": 9, "depth": 7, "height": 4}
  ],
  "trees": [{"name": "spruce", "height": 15, "width": 5, "color": "#2f4a2e"}],
  "places": [
    {"kind": "city", "count": 1, "layout": "old_town", "radius": 600, "core": 0.5, "ring": true, "tram": true, "metro": true, "market": [84, 96], "people": 5000, "apart": 4000, "bands": ["plain"],
     "once": ["church", "hall"], "rows": [["terrace", 1]], "corners": [["corner", 1]], "around_market": [["terrace", 1]], "houses": [["cottage", 1]], "yards": true},
    {"kind": "village", "count": 4, "layout": "along", "radius": 120, "people": 100, "apart": 1200, "bands": ["hills", "plain"], "houses": [["cottage", 1]]}
  ],
  "floors": [{"at": [0, 5700], "size": [600, 200], "height": -30}, {"at": [0, 5700], "size": [600, 40], "height": -29.5}]
}"##;

fn land() -> &'static Land {
    static LAND: OnceLock<Land> = OnceLock::new();
    LAND.get_or_init(|| Land::new(Recipe::parse(RECIPE).unwrap(), 5))
}
fn city(l: &Land) -> (usize, DVec2) {
    let i = l.network.sites.iter().position(|s| s.radius > 500.0).expect("a city");
    (i, l.network.sites[i].at)
}

#[test]
fn houses_stand_wall_to_wall_and_never_in_each_other() {
    let l = land();
    let (site, _) = city(l);
    let mine: Vec<_> = l.houses.iter().filter(|h| h.site == site).collect();
    assert!(mine.len() > 200, "{} houses", mine.len());
    let mut touch = 0;
    for (i, a) in mine.iter().enumerate() {
        for b in &mine[i + 1..] {
            let d = (a.at - b.at).abs();
            let (x, z) = (d.x - (a.half.x + b.half.x), d.y - (a.half.y + b.half.y));
            assert!(x > -0.01 || z > -0.01, "houses at {} and {} overlap", a.at, b.at);
            if x.max(z) < 0.01 { touch += 1; }
        }
    }
    assert!(touch > 100, "only {touch} walls touch");
}

#[test]
fn rails_run_in_streets_and_never_through_houses() {
    let l = land();
    let (site, _) = city(l);
    let trams: Vec<_> = l.lines.iter().filter(|t| t.kind == LineKind::Tram).collect();
    assert!(!trams.is_empty() && trams.iter().any(|t| t.round), "a line along the boulevard and one around the centre");
    for t in &trams {
        assert!(t.stops.len() > 1);
        for w in t.points.windows(2) {
            let n = (w[0].distance(w[1]) / 2.0).ceil() as usize;
            for k in 0..=n {
                let p = w[0].lerp(w[1], k as f64 / n.max(1) as f64);
                for h in l.houses.iter().filter(|h| h.site == site) {
                    let d = (h.at - p).abs() - h.half;
                    assert!(d.x.max(d.y) > 2.9, "a house {} m from the middle of the rails at {p}", d.x.max(d.y));
                }
            }
        }
    }
    let metro: Vec<_> = l.lines.iter().filter(|t| t.kind == LineKind::Metro).collect();
    assert_eq!(metro.len(), 1);
    assert!(metro[0].stops.len() > 1);
}

#[test]
fn floors_are_flat_and_closed() {
    let l = land();
    let s = l.surface(DVec2::new(-100.0, 5640.0), 10.0, 21, For::Feet);
    assert_eq!(s.height[0], -30.0);
    assert_eq!(s.height[10 + 6 * 21], -29.5, "the later one counts");
    let beside = l.surface(DVec2::new(-900.0, 5640.0), 10.0, 21, For::Feet);
    assert!(beside.height.iter().any(|h| *h != -30.0 && *h != -29.5));
}

#[test]
fn lanes_bend_and_the_houses_follow_them() {
    let bent = RECIPE.replace(r#""around_market""#, r#""bends": 3, "pavement": 6, "outer": [["terrace", 1]], "around_market""#);
    let l = Land::new(Recipe::parse(&bent).unwrap(), 5);
    let (site, _) = city(&l);
    let slanted: Vec<_> = l.streets.iter().filter(|s| s.walk > 0.0 && (s.a - s.b).abs().min_element() > 0.05).collect();
    assert!(slanted.len() > 20, "only {} pieces of lanes bend", slanted.len());
    let (mut close, mut mine) = (0, 0);
    for h in l.houses.iter().filter(|h| h.site == site) {
        mine += 1;
        for s in &slanted {
            let far = (0..=6).map(|k| h.distance(s.a.lerp(s.b, k as f64 / 6.0))).fold(f32::MAX, f32::min);
            assert!(far > s.half + 0.5, "a house at {} stands {far} m from the middle of a lane", h.at);
            if far < s.half + 3.5 { close += 1; }
        }
    }
    assert!(close > slanted.len(), "{close} walls along {} bent pieces", slanted.len());
    assert!(mine > 300, "{mine} houses");
}

/// Metres of the wide streets, inside the ring, that have no wall beside them, on average of a few towns.
fn bare(recipe: &str) -> usize {
    [5u64, 6, 7].iter().map(|&seed| {
        let l = Land::new(Recipe::parse(recipe).unwrap(), seed);
        let (site, at) = city(&l);
        let mine: Vec<_> = l.houses.iter().filter(|h| h.site == site).collect();
        let mut bare = 0;
        for w in l.streets.iter().filter(|w| w.half > 5.0 && w.a.distance(at) < 300.0 && w.b.distance(at) < 300.0) {
            let d = (w.b - w.a).normalize_or_zero();
            for out in [DVec2::new(-d.y, d.x), DVec2::new(d.y, -d.x)] {
                for k in 0..w.a.distance(w.b) as usize {
                    let q = w.a + d * k as f64 + out * (w.half + w.walk + 4.0) as f64;
                    if mine.iter().all(|h| h.distance(q) > 1.5) { bare += 1; }
                }
            }
        }
        bare
    }).sum::<usize>() / 3
}
#[test]
fn boulevards_have_houses_on_both_sides() {
    let closed = RECIPE.replace(r#""around_market""#, r#""fronts": true, "around_market""#);
    let (before, after) = (bare(RECIPE), bare(&closed));
    assert!(after < before, "{before} m bare without, {after} m with `fronts`");
}

#[test]
fn a_town_passes_into_the_country_but_never_beside_a_high_house() {
    let recipe = RECIPE
        .replace(r##"{"name": "cottage", "width": 9, "depth": 7, "height": 4}"##, r##"{"name": "cottage", "width": 9, "depth": 7, "height": 3}, {"name": "tiled", "width": 9, "depth": 7, "height": 3}"##)
        .replace(r##""houses": [["cottage", 1]], "yards": true}"##, r##""houses": [["tiled", 1]], "outskirts": {"tiled": "cottage"}, "yards": true}"##);
    let l = Land::new(Recipe::parse(&recipe).unwrap(), 5);
    let (site, at) = city(&l);
    let named = |n: &str| l.houses.iter().filter(|h| h.site == site && l.recipe.houses[h.kind].name == n).collect::<Vec<_>>();
    let (country, town) = (named("cottage"), named("tiled"));
    assert!(!country.is_empty() && !town.is_empty(), "{} of the country, {} of the town", country.len(), town.len());
    for c in country {
        assert!(c.at.distance(at) > 0.5 * 600.0, "one of the country {} m from the middle", c.at.distance(at));
        let high = l.houses.iter().find(|h| l.recipe.houses[h.kind].height > 9.0 && h.at.distance(c.at) < 26.0);
        assert!(high.is_none(), "a high house beside the one at {}", c.at);
    }
}
