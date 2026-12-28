//! What ends a land and divides it, and that every place can be reached all the same.
use mote_core::glam::DVec2;
use mote_land::ground::Land;
use mote_land::recipe::{BarrierKind, Recipe};
use std::sync::OnceLock;

const RECIPE: &str = r##"{
  "size": 16000, "river_from": 6,
  "bands": [
    {"name": "peaks", "at": 0.1, "height": 500, "relief": 500, "woods": 0.3, "stony": 0.6, "trees": [["spruce", 1]]},
    {"name": "hills", "at": 0.35, "height": 220, "relief": 120, "woods": 0.4, "fields": 0.6, "trees": [["spruce", 1]]},
    {"name": "plain", "at": 0.6, "height": 80, "relief": 15, "rough": 0.5, "woods": 0.1, "fields": 0.9, "trees": [["spruce", 1]]},
    {"name": "coast", "at": 0.85, "height": 25, "relief": 60, "trees": [["spruce", 1]]},
    {"name": "sea", "at": 0.97, "height": -30, "relief": 60}
  ],
  "edge": {"inset": 900, "river_half": 50, "bridges": 2, "wall": 900, "climbs": 2, "refuge": "hut"},
  "forests": [{"names": ["Deep Wood"], "count": 1, "radius": [700, 900], "bands": ["hills"]}],
  "barriers": [{"kind": "wall", "between": ["hills", "plain"], "breaches": 3000}, {"kind": "mines", "between": ["plain", "coast"], "width": 160}],
  "bridges_down": 0.6,
  "houses": [{"name": "cottage", "width": 9, "depth": 7, "height": 4}],
  "trees": [{"name": "spruce", "height": 15, "width": 5, "color": "#2f4a2e"}],
  "places": [
    {"kind": "village", "count": 16, "layout": "along", "radius": 120, "people": 100, "apart": 1200, "bands": ["hills", "plain", "coast"], "houses": [["cottage", 1]]},
    {"kind": "hut", "count": 0, "layout": "yard", "radius": 20, "people": 2, "apart": 500, "once": ["cottage"]}
  ]
}"##;

fn land() -> &'static Land {
    static LAND: OnceLock<Land> = OnceLock::new();
    LAND.get_or_init(|| Land::new(Recipe::parse(RECIPE).unwrap(), 5))
}
fn villages(l: &Land) -> Vec<DVec2> {
    l.network.sites.iter().filter(|s| s.radius > 100.0).map(|s| s.at).collect()
}

#[test]
fn every_place_can_be_reached_and_no_way_swims() {
    let l = land();
    let v = villages(l);
    assert!(v.len() > 8, "{} villages", v.len());
    let mut longer = vec![];
    for to in &v[1..] {
        let way = l.network.route(&l.relief, v[0], *to).unwrap_or_else(|| panic!("no way to {to}"));
        longer.push(way.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() / v[0].distance(*to));
        for w in way.windows(2) {
            // Through a wall only where there is a gap in it.
            for line in l.relief.lines.iter().filter(|b| b.kind == BarrierKind::Wall && (b.off(w[0]) > 0.0) != (b.off(w[1]) > 0.0)) {
                let gap = l.network.gaps.iter().map(|g| g.0.distance((w[0] + w[1]) / 2.0)).fold(f64::MAX, f64::min);
                assert!(gap < 160.0, "{gap} m from a gap at {}, line {:?}", w[0], line.kind);
            }
        }
    }
    longer.sort_by(f64::total_cmp);
    assert!(longer[longer.len() - 1] > 1.15, "something is in the way: {longer:?}");
}

#[test]
fn one_can_walk_down_to_the_bank_of_a_border_river() {
    let l = land();
    let v = villages(l)[0];
    let (mut there, mut all) = (0, 0);
    for rim in &l.relief.rims {
        for p in rim.iter().step_by(7).filter(|p| p.level > 1.0) {
            let bank = p.at - DVec2::X * p.at.x.signum() * (p.half as f64 * 1.3 + 12.0);
            if l.edge(bank) != "" || l.mines(bank) > 0.0 {
                continue;
            }
            all += 1;
            there += l.network.route(&l.relief, v, bank).is_some() as i32;
            assert!(l.network.route(&l.relief, v, p.at).is_none(), "a way into the river at {}", p.at);
        }
    }
    assert!(all > 10 && there * 10 >= all * 9, "{there} of {all} places");
}

#[test]
fn nobody_gets_out_at_the_sides_or_over_the_wall() {
    let l = land();
    let v = villages(l)[0];
    for (x, z) in [(-7900.0, 0.0), (7900.0, 0.0), (0.0, -7900.0)] {
        let p = DVec2::new(x, z);
        assert_ne!(l.edge(p), "", "{p}");
        assert!(l.network.route(&l.relief, v, p).is_none(), "a way out to {p}");
    }
    assert_eq!(l.relief.rims.iter().filter(|r| r.len() > 50).count(), 2);
    assert_eq!(l.network.climbs.len(), 2);
    for c in &l.network.climbs {
        assert!(l.height(c.end) > l.height(c.foot) + 100.0, "it goes up");
        assert_eq!((c.refuge.is_some(), l.edge(c.end - DVec2::Y * 400.0)), (true, "wall"));
    }
}

#[test]
fn bridges_lead_from_ground_to_ground_and_broken_ones_do_not() {
    let l = land();
    let whole = l.network.bridges();
    assert!(!whole.is_empty() && l.network.broken.iter().filter(|b| b.last).count() == 4);
    for b in &whole {
        assert!(b.len() > 2 && !b[0].free && !b[b.len() - 1].free && b[1..b.len() - 1].iter().any(|p| p.free));
    }
    for b in l.network.broken.iter().filter(|b| !b.last) {
        assert!(whole.iter().flatten().all(|p| p.at.distance(b.end) > 3.0), "a whole bridge where one is broken: {}", b.end);
    }
}

#[test]
fn mines_lie_beside_roads_and_never_on_them() {
    let l = land();
    let belt = l.relief.lines.iter().find(|b| b.kind == BarrierKind::Mines).unwrap();
    let mined = (-60..60).filter(|i| l.mines(DVec2::new(*i as f64 * 100.0, belt.z(*i as f64 * 100.0))) > 0.5).count();
    assert!(mined > 60, "{mined} of 120");
    for p in l.network.roads.iter().flat_map(|r| &r.points) {
        assert_eq!(l.mines(p.at), 0.0, "on a road at {}", p.at);
    }
    // Nobody ploughs there.
    for i in -60..60 {
        let p = DVec2::new(i as f64 * 100.0, belt.z(i as f64 * 100.0));
        assert!(l.sketch(p, 2.0, 2).iter().all(|r| !r.contains('f')), "a field at {p}");
    }
}

#[test]
fn a_great_forest_is_where_it_says() {
    let l = land();
    let f = &l.network.forests[0];
    assert_eq!((f.name.as_str(), l.forest(f.at) > 0.9), ("Deep Wood", true));
    assert_eq!(l.forest(f.at + DVec2::X * f.radius as f64 * 2.0), 0.0);
}

#[test]
fn still_water_carries_when_frozen_and_rapids_never() {
    let l = land();
    let (mut ice, mut open, mut joined, mut all) = (0, 0, 0, 0);
    let chunk = |p: DVec2| ((p.x / mote_land::ground::CHUNK as f64).floor() as i32, (p.y / mote_land::ground::CHUNK as f64).floor() as i32);
    let count = |c: (i32, i32)| {
        let s = l.walked(c);
        let frozen = l.frozen(&s);
        let (before, after) = (l.tiles(c, &s, None), l.tiles(c, &s, frozen.as_ref()));
        let of = |t: &[((i32, i32), mote_crowd::Given)], k: u8| t.iter().flat_map(|t| t.1.kinds.iter()).filter(|x| **x == k).count();
        for ((_, a), (_, b)) in before.iter().zip(&after) {
            assert!(a.heights.iter().zip(b.heights.iter()).all(|(a, b)| b >= a), "ice lies on the water");
            // Everything but water stays what it is; a rock sticks out of the ice.
            assert!(a.kinds.iter().zip(b.kinds.iter()).all(|(a, b)| a == b || *b == mote_land::ground::ICE || *b == b'9'));
        }
        (of(&before, mote_crowd::WATER), of(&after, mote_crowd::WATER), of(&after, mote_land::ground::ICE))
    };
    for f in l.relief.rims.iter().flatten().step_by(25) {
        let (before, after, carries) = count(chunk(f.at));
        open += l.walked(chunk(f.at)).river.iter().filter(|d| **d < 0.0).count();
        // Slow rivers run into the fast one, and their last piece may freeze.
        if after != before || carries > 0 {
            joined += 1;
            assert!(l.relief.rivers_at(f.at).any(|(w, _, _)| w[0].rush < 0.5) || carries < 1600, "{carries} cells carry at {}", f.at);
        }
        all += 1;
    }
    for x in -60..60 {
        for z in [0, 7, 19, 31] {
            let (before, after, carries) = count((x, z));
            if carries > before.max(1) / 2 && after == 0 { ice += carries; }
        }
    }
    assert!(joined * 5 < all, "{joined} of {all}");
    assert!(open > 1000, "{open} points in rapids");
    assert!(ice > 300, "{ice} cells of ice");
}

#[test]
fn with_river_head_a_river_begins_as_a_brook() {
    let widths = |head: &str| {
        let r = Recipe::parse(&RECIPE.replace("\"river_from\": 6,", &format!("\"river_from\": 6, {head}"))).unwrap();
        let l = Land::new(r, 5);
        // Where each inland river begins.
        l.relief.rivers.iter().filter(|w| w.points[0].rush < 0.9).map(|w| w.points[0].half).collect::<Vec<_>>()
    };
    assert!(widths("").iter().any(|h| *h > 2.5));
    let grown = widths("\"river_head\": 3000,");
    assert!(!grown.is_empty() && grown.iter().all(|h| (h - 2.0).abs() < 0.1), "{grown:?}");
}
