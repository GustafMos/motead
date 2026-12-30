use mote_core::glam::Vec3;
use mote_core::{MemoryAssets, Settings, Value, World};
use mote_crowd::Crowd;
use mote_land::Lands;
use std::rc::Rc;

/// A small land, so that tests start quickly.
const RECIPE: &str = r##"{
  "size": 8000,
  "bands": [
    {"name": "hills", "at": 0.2, "height": 300, "relief": 200, "woods": 0.4, "fields": 0.6, "trees": [["spruce", 1]], "names": ["Upper", "Lower", "Inner"]},
    {"name": "plain", "at": 0.7, "height": 60, "relief": 15, "rough": 0.5, "woods": 0.1, "fields": 0.9, "trees": [["spruce", 1]], "names": ["East", "West", "North"]}
  ],
  "houses": [{"name": "cottage", "width": 9, "depth": 7, "height": 4}],
  "trees": [{"name": "spruce", "height": 15, "width": 5, "color": "#2f4a2e"}],
  "places": [{"kind": "village", "count": 8, "layout": "along", "radius": 130, "people": 150, "apart": 900, "houses": [["cottage", 1]]}]
}"##;

fn world() -> World {
    let files = MemoryAssets::new(&[("main.scene", "[Node3D] Root\n"), ("land.json", RECIPE)]);
    let mut w = World::new(Settings::default(), Rc::new(files));
    w.add_module(Box::new(Lands::new()));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    call(&mut w, "land.open", &["land.json".into(), 7.into()]);
    let kind = |team: i64, speed: f64| Value::from_json(&serde_json::json!({"team": team, "speed": speed, "colors": ["#ffffff", "#808080"]}));
    call(&mut w, "folk.set_kinds", &[vec![kind(1, 1.4), kind(2, 0.8)].into()]);
    w
}
fn call(w: &mut World, f: &str, a: &[Value]) -> Value {
    w.call_global(f, a).unwrap_or_else(|e| panic!("{e}"))
}
fn field(v: &Value, k: &str) -> Value {
    v.field(k).clone()
}
fn villages(w: &mut World) -> Vec<Vec3> {
    call(w, "land.places", &["village".into()]).as_list().iter().map(|p| field(p, "position").as_vec3()).collect()
}
fn positions(w: &mut World, who: &Value) -> Vec<Vec3> {
    call(w, "folk.positions", &[who.clone()]).as_list().iter().map(|p| p.as_vec3()).collect()
}
/// Somebody around whom the world runs in full detail.
fn watcher(w: &mut World, at: Vec3, reach: f64) -> Value {
    call(w, "land.load_now", &[at.into(), 100.0.into()]);
    let u = call(w, "crowd.add", &[at.into(), 0.into()]);
    call(w, "land.watch", &[vec![u.clone()].into(), reach.into()]);
    u
}
fn flat(a: Vec3, b: Vec3) -> f32 {
    ((a.x - b.x).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

#[test]
fn a_band_goes_in_and_out_of_detail_a_thousand_times_and_stays_the_same() {
    let mut w = world();
    let v = villages(&mut w);
    let (a, b) = (v[0], *v[1..].iter().min_by(|p, q| flat(**p, v[0]).total_cmp(&flat(**q, v[0]))).unwrap());
    let who: Value = (0..23).map(|i| call(&mut w, "folk.add", &[(a + Vec3::new((i % 5) as f32 * 1.3, 0.0, (i / 5) as f32 * 1.3)).into(), if i < 20 { 0.into() } else { 1.into() }])).collect::<Vec<_>>().into();
    let far = Vec3::new(-a.x.signum() * 3500.0, 0.0, -a.z.signum() * 3500.0);
    let u = watcher(&mut w, far, 200.0);
    let (mut goal, mut changes, mut arrived) = (b, 0, 0);
    assert_ne!(call(&mut w, "folk.send", &[who.clone(), goal.into()]), Value::Int(0));
    let mut before = positions(&mut w, &who);
    let (mut worst, mut near, mut since) = (0.0f32, false, 0);
    while changes < 1000 || arrived < 2 {
        w.step(vec![]);
        since += 1;
        let now = positions(&mut w, &who);
        let mut changed = false;
        for e in call(&mut w, "folk.events", &[]).as_list().iter() {
            match field(e, "event").as_str() {
                "woke" | "slept" => {
                    assert_eq!(field(e, "people").as_list().len(), 23, "a group changes as one");
                    changed = true;
                    changes += 1;
                }
                "arrived" => {
                    let far: Vec<f32> = now.iter().map(|p| flat(*p, goal)).filter(|d| *d > 14.0).collect();
                    assert!(far.len() <= 4, "arrived elsewhere, {far:?} m away");
                    goal = if goal == b { a } else { b };
                    arrived += 1;
                    assert_ne!(call(&mut w, "folk.send", &[who.clone(), goal.into()]), Value::Int(0));
                }
                other => panic!("{other}"),
            }
        }
        // Nobody jumps, whether they change or not.
        let step = now.iter().zip(&before).map(|(p, q)| flat(*p, *q)).fold(0.0, f32::max);
        worst = worst.max(step);
        assert!(step < 0.8, "{step} m in one tick, {}", if changed { "at a change" } else { "on the way" });
        before = now;
        let units = call(&mut w, "folk.units", &[who.clone()]);
        let full = units.as_list().iter().filter(|u| u.as_i64() != 0).count();
        assert!(full == 0 || full == 23);
        assert_eq!(call(&mut w, "crowd.count", &[]).as_i64(), full as i64 + 1);
        if (full > 0) != near || since > 2000 {
            assert!(since <= 2000, "never changed");
            (near, since) = (full > 0, 0);
        }
        if since == 40 {
            // The watcher jumps away, or to the band.
            let to = if near { far } else { before[0] + Vec3::new(60.0, 0.0, 0.0) };
            call(&mut w, "crowd.place", &[u.clone(), to.into()]);
        }
    }
    assert_eq!(call(&mut w, "folk.count", &[]).as_list(), [Value::Int(20), Value::Int(3)]);
    assert!(arrived >= 1, "they get on: {} m from {goal}, {} m apart, in {} s", flat(before[0], goal), flat(a, b), w.tick / 60);
    println!("largest step in a tick {worst} m, arrived {arrived} times");
}

#[test]
fn going_back_in_time_repeats_exactly() {
    let mut w = world();
    call(&mut w, "folk.scatter", &[1.into(), 3000.into()]);
    call(&mut w, "folk.scatter", &[0.into(), 200.into()]);
    let v = villages(&mut w);
    let u = watcher(&mut w, v[2], 250.0);
    let door = field(&call(&mut w, "land.houses", &[v[2].into(), 100.0.into()]).as_list()[0], "door").as_vec3();
    call(&mut w, "crowd.set_cell", &[door.into(), "f".into()]);
    let mut saves = vec![];
    let mut hashes = vec![];
    let play = |w: &mut World, t: u64| {
        if t % 200 == 50 {
            call(w, "folk.noise", &[v[(t / 200 % 3) as usize].into(), 700.0.into(), 2.into()]);
        }
        if t % 300 == 100 {
            // There and back, so the changed fence is unloaded and loaded again.
            call(w, "crowd.place", &[u.clone(), v[if t % 600 < 300 { 3 } else { 2 }].into()]);
        }
        w.step(vec![]);
    };
    for t in 0..1500 {
        if t % 130 == 0 {
            saves.push((t, w.save_snapshot()));
        }
        play(&mut w, t);
        hashes.push(w.state_hash());
    }
    assert!(call(&mut w, "folk.bands", &[]).as_list().len() > 3);
    assert_eq!(call(&mut w, "folk.count", &[]).as_list(), [Value::Int(200), Value::Int(3000)]);
    for (t, s) in saves.into_iter().rev() {
        w.load_snapshot(&s).unwrap();
        for k in t..(t + 260).min(1500) {
            play(&mut w, k);
            assert_eq!(w.state_hash(), hashes[k as usize], "tick {k} after going back to {t}");
        }
    }
    call(&mut w, "crowd.place", &[u.clone(), v[2].into()]);
    call(&mut w, "land.load_now", &[v[2].into(), 200.0.into()]);
    assert_eq!(call(&mut w, "crowd.get_cell", &[door.into()]).as_str(), "f", "changes stay");
}

#[test]
fn sounds_gather_the_dead_and_groups_become_one() {
    let mut w = world();
    let v = villages(&mut w);
    let who: Vec<Value> = (0..200).map(|i| {
        let d = Vec3::new(((i * 37) % 600) as f32 - 300.0, 0.0, ((i * 91) % 600) as f32 - 300.0);
        call(&mut w, "folk.add", &[(v[0] + d).into(), 1.into()])
    }).collect();
    let who: Value = who.into();
    let mean = |w: &mut World| positions(w, &who).iter().map(|p| flat(*p, v[0])).sum::<f32>() / 200.0;
    let before = mean(&mut w);
    let heard = call(&mut w, "folk.noise", &[v[0].into(), 500.0.into(), 2.into()]).as_i64();
    assert!((80..200).contains(&heard), "{heard}");
    let groups = call(&mut w, "folk.bands", &[]).as_list().len();
    for _ in 0..60 * 600 {
        w.step(vec![]);
    }
    let after = mean(&mut w);
    assert!(after < before * 0.6, "{before} to {after} m");
    assert!(groups > 20);
    assert_eq!(call(&mut w, "folk.count", &[]).as_list()[1], Value::Int(200));
}

#[test]
fn the_same_place_is_the_same_whoever_asks_and_edges_fit() {
    use mote_land::ground::{For, Land, CHUNK};
    let recipe = || mote_land::recipe::Recipe::parse(RECIPE).unwrap();
    let (a, b) = (Land::new(recipe(), 7), Land::new(recipe(), 7));
    assert_eq!(a.houses.len(), b.houses.len());
    assert!(a.houses.len() > 40);
    for c in [(0, 0), (-9, 12), (20, -25), (-30, -30)] {
        let (s, t, right) = (a.walked(c), b.walked(c), b.walked((c.0 + 1, c.1)));
        assert_eq!(s.height, t.height);
        for z in 0..s.n {
            assert_eq!(s.height[z * s.n + s.n - 1], right.height[z * s.n]);
        }
        assert_eq!(a.trees(c, &s), b.trees(c, &t));
        // What is drawn far away has the same points.
        let at = mote_core::glam::DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        let (fine, coarse) = (a.surface(at, 2.0, 65, For::Sight), a.surface(at, 16.0, 9, For::Sight));
        let half = a.surface(at, 4.0, 33, For::Sight);
        assert!((0..33 * 33).all(|i| half.height[i] == fine.height[i % 33 * 2 + i / 33 * 2 * 65]));
        // Farther away the smallest bumps are left out.
        for i in 0..81 {
            let d = (coarse.height[i] - fine.height[i % 9 * 8 + i / 9 * 8 * 65]).abs();
            assert!(d < 1.5, "{d} m at {i} of {c:?}");
        }
    }
    let other = Land::new(recipe(), 8);
    assert_ne!(other.network.sites[0].at, a.network.sites[0].at);
}

#[test]
fn trees_lie_in_the_woods_and_never_on_a_road() {
    use mote_core::glam::DVec2;
    use mote_land::ground::{For, Land, CHUNK};
    let land = Land::new(mote_land::recipe::Recipe::parse(RECIPE).unwrap(), 7);
    let mut many = 0;
    for c in (-6..6).flat_map(|x| (-6..6).map(move |z| (x, z))) {
        let at = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        let fine = land.surface(at, 2.0, CHUNK as usize / 2 + 1, For::Sight);
        let fallen = land.fallen(c, &fine);
        assert_eq!(fallen, land.fallen(c, &land.walked(c)));
        for t in fallen {
            many += 1;
            for i in 0..=(t.long as i32) {
                let s = land.surface(t.at + t.way * i as f64, 1.0, 2, For::Sight);
                assert!(s.road[0] > 0.5 && s.woods[0] > 0.1, "{t:?}");
            }
        }
    }
    assert!(many > 5, "{many}");
}

#[test]
fn mistakes_are_explained() {
    let mut w = world();
    let e = |w: &mut World, f: &str, a: &[Value]| w.call_global(f, a).unwrap_err();
    assert!(e(&mut w, "land.open", &["none.json".into()]).contains("there is no file none.json"));
    assert!(e(&mut w, "folk.add", &[Vec3::ZERO.into(), 5.into()]).contains("no kind 5"));
    assert!(e(&mut w, "folk.positions", &[vec![Value::Int(3)].into()]).contains("no person 3"));
}

#[test]
fn drawing_covers_the_land_and_changes_nothing() {
    let files = MemoryAssets::new(&[("main.scene", "[Node3D] Root\n  [LandMesh3D] Ground\n  [LandMesh3D] Trees\n    part = \"trees\"\n  [LandMesh3D] Branches\n    part = \"branches\"\n  [LandMesh3D] Turf\n    part = \"turf\"\n  [CrowdInstance3D] People\n"), ("land.json", RECIPE)]);
    let mut w = World::new(Settings::default(), Rc::new(files));
    w.add_module(Box::new(Lands::new()));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    call(&mut w, "land.open", &["land.json".into(), 7.into()]);
    call(&mut w, "folk.set_kinds", &[vec![Value::from_json(&serde_json::json!({"team": 1, "speed": 1.0}))].into()]);
    let v = villages(&mut w)[0];
    for i in 0..30 {
        call(&mut w, "folk.add", &[(v + Vec3::new(100.0 + i as f32 * 20.0, 0.0, 0.0)).into()]);
    }
    watcher(&mut w, v, 300.0);
    let find = |w: &World, name: &str| w.subtree(w.root).into_iter().find(|n| w.path_of(*n).ends_with(name)).unwrap();
    let (ground, trees, people) = (find(&w, "Ground"), find(&w, "Trees"), find(&w, "People"));
    let before = w.state_hash();
    // While the camera flies, coarse squares stand in for fine ones, but never leave a gap.
    for i in 0..60 {
        let eye = v + Vec3::new(i as f32 * 30.0, 80.0, 0.0);
        let area: f64 = w.made(ground, eye, 1.0).iter().map(|m| (m.at.custom[0] as f64 * 32.0).powi(2)).sum();
        assert_eq!(area, 65536.0f64.powi(2), "picture {i}");
    }
    // Fine grass is only for a camera near the ground, and not for a slow computer.
    let turf = find(&w, "Turf");
    let eye = v + Vec3::new(0.0, 3.0, 260.0);
    let grass = w.made(turf, eye, 1.0);
    assert!(grass.len() > 3 && grass.iter().all(|m| m.at.custom[1] < 30.0), "{} squares", grass.len());
    assert!(w.made(turf, eye, 0.5).is_empty());
    assert_eq!(w.state_hash(), before);
    // Everyone is drawn once, near or far.
    for _ in 0..200 {
        assert_eq!(w.placed(people, 1.0).len(), 31);
        w.step(vec![]);
    }
    assert!(call(&mut w, "crowd.count", &[]).as_i64() > 3);
    // A felled tree is gone from the picture and stays gone.
    let tree = call(&mut w, "land.trees", &[v.into(), 300.0.into()]).as_list()[0].clone();
    let at = field(&tree, "position").as_vec3();
    let stands = |w: &World| w.made(trees, v, 1.0).iter().any(|m| flat(m.at.position, at) < 0.01);
    assert!(stands(&w));
    // Its branches are a part of their own.
    let branches = find(&w, "Branches");
    let under = |w: &World| w.made(branches, v, 1.0).iter().any(|m| flat(m.at.position, at) < 0.01);
    assert!(under(&w));
    call(&mut w, "land.remove", &[field(&tree, "id")]);
    assert!(!stands(&w) && !under(&w));
    let s = w.save_snapshot();
    w.load_snapshot(&s).unwrap();
    assert!(!stands(&w));
}

#[test]
fn evergreens_have_no_branches_to_show() {
    let recipe = RECIPE.replace(r#""name": "spruce", "#, r#""name": "spruce", "evergreen": true, "#);
    let files = MemoryAssets::new(&[("main.scene", "[Node3D] Root\n  [LandMesh3D] Trees\n    part = \"trees\"\n  [LandMesh3D] Branches\n    part = \"branches\"\n"), ("land.json", &recipe)]);
    let mut w = World::new(Settings::default(), Rc::new(files));
    w.add_module(Box::new(Lands::new()));
    w.start().unwrap();
    call(&mut w, "land.open", &["land.json".into(), 7.into()]);
    let v = villages(&mut w)[0];
    let find = |w: &World, name: &str| w.subtree(w.root).into_iter().find(|n| w.path_of(*n).ends_with(name)).unwrap();
    assert!(!w.made(find(&w, "Trees"), v, 1.0).is_empty());
    let branches = find(&w, "Branches");
    assert!(w.made(branches, v, 1.0).is_empty());
    let all = w.made(find(&w, "Trees"), v, 1.0).len();
    w.set(branches, "part", "bare_trees".into()).unwrap();
    assert_eq!(w.made(branches, v, 1.0).len(), all);
}

#[test]
fn a_game_can_open_a_house() {
    let files = MemoryAssets::new(&[("main.scene", "[Node3D] Root\n  [LandMesh3D] Houses\n    part = \"houses\"\n"), ("land.json", RECIPE)]);
    let mut w = World::new(Settings::default(), Rc::new(files));
    w.add_module(Box::new(Lands::new()));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    call(&mut w, "land.open", &["land.json".into(), 7.into()]);
    call(&mut w, "folk.set_kinds", &[vec![Value::from_json(&serde_json::json!({"team": 1, "speed": 1.0}))].into()]);
    // All of them live between walls.
    call(&mut w, "folk.scatter", &[0.into(), 300.into(), 1.into(), 1.0.into(), 1.0.into()]);
    let all: Value = (0..300i64).map(Value::from).collect::<Vec<_>>().into();
    let homes = call(&mut w, "folk.positions", &[all]).as_list().iter().map(|p| p.as_vec3()).collect::<Vec<_>>();
    for p in &homes {
        assert!(!call(&mut w, "land.houses", &[(*p).into(), 0.0.into()]).as_list().is_empty(), "{p} is in no house");
    }
    let at = homes[0];
    let house = call(&mut w, "land.houses", &[at.into(), 0.0.into()]).as_list()[0].clone();
    call(&mut w, "land.load_now", &[at.into(), 200.0.into()]);
    assert_eq!(call(&mut w, "crowd.get_cell", &[at.into()]).as_str(), "#");
    let (m, size) = (field(&house, "position").as_vec3(), field(&house, "size").as_vec3());
    let rows: Vec<Value> = (0..size.z as i32 - 2).map(|_| "1".repeat(size.x as usize - 2).as_str().into()).collect();
    call(&mut w, "crowd.set_cells", &[(m - Vec3::new(size.x / 2.0 - 1.0, 0.0, size.z / 2.0 - 1.0)).into(), rows.into()]);
    // Whoever lives there wakes where they are.
    let unit = call(&mut w, "folk.wake", &[vec![Value::from(0i64)].into()]).as_list()[0].clone();
    assert!(flat(call(&mut w, "crowd.position", &[unit]).as_vec3(), at) < 0.01);
    // The point on the floor is as high as the floor.
    let open = call(&mut w, "crowd.open_point", &[Vec3::new(m.x, 0.0, m.z).into()]).as_vec3();
    assert!((open.y - m.y).abs() < 0.2, "{open} {m}");

    let node = w.subtree(w.root).into_iter().find(|n| w.path_of(*n).ends_with("Houses")).unwrap();
    let eye = m + Vec3::new(0.0, 30.0, 0.0);
    let corners = |w: &World| -> usize { (0..40).map(|_| w.made(node, eye, 1.0).iter().filter(|p| p.at.custom[0] < 8.5).map(|p| p.mesh.downcast_ref::<mote_model::Mesh>().unwrap().vertices.len()).sum()).last().unwrap() };
    let before = corners(&w);
    call(&mut w, "land.show_house", &[field(&house, "id"), false.into()]);
    let without = corners(&w);
    assert!(without < before);
    let s = w.save_snapshot();
    call(&mut w, "land.show_house", &[field(&house, "id"), true.into()]);
    assert_eq!(corners(&w), before);
    w.load_snapshot(&s).unwrap();
    assert_eq!(corners(&w), without);
}

#[test]
fn ground_that_a_game_wrote_stays_when_a_snapshot_is_loaded() {
    let mut w = world();
    let v = villages(&mut w)[0];
    let _u = watcher(&mut w, v, 200.0);
    // Every digit is the game's to use, also 3, which is what the land calls ice.
    let cells: Vec<Value> = (0..40).map(|i| Value::from(v + Vec3::new(i as f32 + 0.5, 0.0, 0.5))).collect();
    for c in &cells {
        call(&mut w, "crowd.set_cell", &[c.clone(), "3".into()]);
    }
    let s = w.save_snapshot();
    w.load_snapshot(&s).unwrap();
    for c in &cells {
        assert_eq!(call(&mut w, "crowd.get_cell", &[c.clone()]).as_str(), "3");
    }
}

#[test]
fn a_sketch_shows_roads_and_a_placed_person_is_there() {
    let mut w = world();
    let at = villages(&mut w)[0];
    let corner = at - Vec3::new(200.0, 0.0, 200.0);
    let rows = call(&mut w, "land.sketch", &[corner.into(), 400.0.into(), 50.into()]);
    let rows: Vec<String> = rows.as_list().iter().map(|r| r.as_str().to_string()).collect();
    assert!(rows.len() == 50 && rows.iter().all(|r| r.len() == 50), "{rows:?}");
    assert!(rows.iter().any(|r| r.contains(['-', '='])), "a village lies on a road: {rows:#?}");
    assert!(w.call_global("land.sketch", &[corner.into(), 400.0.into(), 5000.into()]).is_err());

    let who = call(&mut w, "folk.add", &[at.into(), 0.into()]);
    let there = at + Vec3::new(900.0, 0.0, 300.0);
    call(&mut w, "folk.place", &[who.clone(), there.into()]);
    assert!(flat(positions(&mut w, &vec![who].into())[0], there) < 1.0);
    let house = call(&mut w, "land.houses", &[at.into(), 300.0.into()]).as_list()[0].clone();
    assert!(field(&house, "color").as_str().starts_with('#'));
}

#[test]
fn what_is_built_shapes_the_land_and_can_be_taken_back() {
    let files = MemoryAssets::new(&[("main.scene", "[Node3D] Root\n  [LandMesh3D] Ground\n    part = \"ground\"\n"), ("land.json", RECIPE)]);
    let mut w = World::new(Settings::default(), Rc::new(files));
    w.add_module(Box::new(Lands::new()));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    call(&mut w, "land.open", &["land.json".into(), 7.into()]);
    // Somewhere steep with trees, far from every road.
    let height = |w: &mut World, x: f32, z: f32| call(w, "land.height", &[Vec3::new(x, 0.0, z).into()]).as_f32();
    let steep = |w: &mut World, p: Vec3| (height(w, p.x + 12.0, p.z) - height(w, p.x - 12.0, p.z)).abs();
    let at = (0..3600).map(|i| Vec3::new((i % 60) as f32 * 100.0 - 3000.0, 0.0, (i / 60) as f32 * 60.0 - 3000.0)).find(|p| {
        steep(&mut w, *p) > 2.0 && call(&mut w, "land.trees", &[(*p).into(), 12.0.into()]).as_list().len() > 1 && call(&mut w, "land.sketch", &[(*p - Vec3::new(60.0, 0.0, 60.0)).into(), 120.0.into(), 30.into()]).as_list().iter().all(|r| !r.as_str().contains(['=', '-', '~']))
    }).unwrap();
    call(&mut w, "land.load_now", &[at.into(), 100.0.into()]);
    let trees = |w: &mut World| call(w, "land.trees", &[at.into(), 14.0.into()]).as_list().len();
    let look = |w: &World, h: f32| -> usize {
        let node = w.subtree(w.root).into_iter().find(|n| w.path_of(*n).ends_with("Ground")).unwrap();
        w.made(node, at + Vec3::Y * 200.0, 1.0).iter().flat_map(|m| { let o = m.at.position; m.mesh.downcast_ref::<mote_model::Mesh>().unwrap().vertices.iter().map(move |v| Vec3::from(v.position) + o).collect::<Vec<_>>() }).filter(|v| (v.x - at.x).abs() < 5.0 && (v.z - at.z).abs() < 4.0 && (v.y - h).abs() < 0.01).count()
    };
    let y = height(&mut w, at.x, at.z);
    let (wood, before, bare) = (trees(&mut w), look(&w, y), w.save_snapshot());
    // Changed by the game, and still so afterwards.
    let own = at + Vec3::new(30.0, 0.0, 0.0);
    call(&mut w, "crowd.set_cell", &[own.into(), "~".into()]);

    let floor = Value::from_json(&serde_json::json!({"kind": "floor", "position": 0, "size": 0, "turn": 90}));
    let with = |v: &Value, more: Vec<(&str, Value)>| { let mut m = v.as_map().unwrap().clone(); for (k, x) in more { m.insert(k.into(), x); } Value::Map(std::sync::Arc::new(m)) };
    let floor = with(&floor, vec![("position", Vec3::new(at.x, y, at.z).into()), ("size", Vec3::new(8.0, 0.0, 12.0).into())]);
    let (a, b) = (at + Vec3::new(-30.0, 0.0, 20.0), at + Vec3::new(30.0, 0.0, 20.0));
    let ends = (height(&mut w, a.x, a.z), height(&mut w, b.x, b.z));
    // It runs out at one end.
    let road = with(&Value::from_json(&serde_json::json!({"kind": "road", "widths": [6, 6, 6, 0]})), vec![("points", Value::List(vec![a.into(), ((a + b) / 2.0).into(), b.into(), (b + Vec3::X * 20.0).into()].into()))]);
    call(&mut w, "land.build", &[vec![floor.clone(), road.clone()].into()]);
    for (dx, dz) in [(0.0, 0.0), (5.0, 3.0), (-5.0, -3.0)] {
        assert!((height(&mut w, at.x + dx, at.z + dz) - y).abs() < 0.02);
        let feet = call(&mut w, "crowd.height", &[(at + Vec3::new(dx, 0.0, dz)).into()]).as_f32();
        assert!((feet - y).abs() < 0.02, "{feet} {y}");
    }
    assert!(trees(&mut w) < wood && look(&w, y) > before);
    let middle = (a + b) / 2.0;
    assert!((height(&mut w, middle.x, middle.z) - (ends.0 + ends.1) / 2.0).abs() < 0.3);
    assert_eq!(call(&mut w, "crowd.get_cell", &[middle.into()]).as_str(), "0");
    assert_eq!(call(&mut w, "crowd.get_cell", &[own.into()]).as_str(), "~");
    assert!(call(&mut w, "land.sketch", &[(middle - Vec3::new(8.0, 0.0, 8.0)).into(), 16.0.into(), 4.into()]).as_list().iter().any(|r| r.as_str().contains('=')));

    // A pond is water like any other: it is on the map, nobody walks through it, and it freezes.
    let lies = at + Vec3::new(-24.0, 0.0, -30.0);
    let level = height(&mut w, lies.x, lies.z) + 0.2;
    let pond = with(&Value::from_json(&serde_json::json!({"kind": "pond"})), vec![("position", Vec3::new(lies.x, level, lies.z).into()), ("size", Vec3::new(30.0, 0.0, 20.0).into())]);
    let low = with(&pond, vec![("position", Vec3::new(lies.x, 0.2, lies.z).into())]);
    assert!(w.call_global("land.build", &[vec![low].into()]).is_err());
    call(&mut w, "land.build", &[vec![floor.clone(), road.clone(), pond.clone()].into()]);
    let info = call(&mut w, "land.info", &[lies.into()]);
    assert_eq!((info.field("water").as_str(), info.field("level").as_f32()), ("river", level));
    assert_eq!(call(&mut w, "land.info", &[(lies + Vec3::X * 26.0).into()]).field("level").as_f32(), 0.0);
    assert!((1.0..2.6).contains(&(level - height(&mut w, lies.x, lies.z))));
    assert!(call(&mut w, "land.sketch", &[(lies - Vec3::new(4.0, 0.0, 4.0)).into(), 8.0.into(), 4.into()]).as_list().iter().all(|r| r.as_str() == "~~~~"));
    assert_eq!(call(&mut w, "crowd.get_cell", &[lies.into()]).as_str(), "~");
    // A bridge over it is ground for feet, and nothing of it is drawn.
    let deck = with(&Value::from_json(&serde_json::json!({"kind": "deck"})), vec![("position", Vec3::new(lies.x, level + 1.0, lies.z).into()), ("size", Vec3::new(8.0, 0.0, 30.0).into())]);
    call(&mut w, "land.build", &[vec![deck, floor.clone(), road.clone(), pond.clone()].into()]);
    assert_eq!(height(&mut w, lies.x, lies.z), level + 1.0);
    assert_eq!(call(&mut w, "crowd.height", &[lies.into()]).as_f32(), level + 1.0);
    assert_ne!(call(&mut w, "crowd.get_cell", &[lies.into()]).as_str(), "~");
    assert_eq!(call(&mut w, "crowd.get_cell", &[(lies + Vec3::X * 9.0).into()]).as_str(), "~");
    assert_eq!(look(&w, level + 1.0), 0);
    call(&mut w, "land.build", &[vec![floor, road].into()]);

    // It is part of a save, and one from before it has none.
    let built = w.save_snapshot();
    w.load_snapshot(&bare).unwrap();
    assert_eq!((trees(&mut w), look(&w, y)), (wood, before));
    w.load_snapshot(&built).unwrap();
    assert!((height(&mut w, at.x + 5.0, at.z) - y).abs() < 0.02);
    assert_eq!(call(&mut w, "crowd.get_cell", &[middle.into()]).as_str(), "0");
    call(&mut w, "land.build", &[Value::List(vec![].into())]);
    assert_eq!((trees(&mut w), look(&w, y)), (wood, before));
    assert_ne!(call(&mut w, "crowd.get_cell", &[middle.into()]).as_str(), "0");
    assert!(w.call_global("land.build", &[vec![Value::from_json(&serde_json::json!({"kind": "road"}))].into()]).is_err());
}

#[test]
fn roads_are_one_surface_and_lead_to_doors() {
    use mote_core::glam::DVec2;
    let l = mote_land::ground::Land::new(mote_land::recipe::Recipe::parse(RECIPE).unwrap(), 7);
    // Every path begins at a door and ends on a road, past all houses.
    assert!(!l.paths.is_empty());
    for path in &l.paths {
        assert!(l.houses.iter().any(|h| h.door().distance(path[0]) < 0.5));
        let end = path[path.len() - 1];
        let (at, along, half, _) = l.road_near(end, 30.0).unwrap();
        assert!(at.distance(end) < half as f64 + 3.0 && along.length() > 0.99, "{end}");
        assert!(path[2..].iter().all(|p| l.houses.iter().all(|h| h.distance(*p) > 0.5)));
    }
    // What is built beside a road of the land melts into it, and wheels have worn both.
    let road = l.network.roads.iter().find(|r| r.points.len() > 12 && r.points[4..9].iter().all(|p| !p.free && !p.town)).unwrap();
    let (at, along) = (road.points[6].at, (road.points[7].at - road.points[6].at).normalize());
    let across = along.perp();
    l.build(vec![mote_land::built::Built::Way { a: at, b: at + across * 40.0, half: [2.0; 2], kind: [1.0; 2], line: 1 }]);
    let ways = l.ways(at - 50.0, at + 50.0, true);
    let corner = at + across * (road.kind.half() as f64 + 0.3) + along * 2.3;
    assert!(ways.at(corner).unwrap().edge < 0.0, "the corner is round");
    assert!(ways.at(at + across * 20.0).unwrap().rise < -0.1);
    let jump = (0..200).map(|i| at + across * (i as f64 * 0.05) + DVec2::new(0.7, 0.3)).map(|p| ways.at(p).unwrap().edge).collect::<Vec<_>>();
    assert!(jump.windows(2).all(|w| (w[0] - w[1]).abs() < 0.06));
}

#[test]
fn a_village_is_not_laid_out_with_a_ruler() {
    let text = RECIPE.replacen(r#""layout": "along","#, r#""layout": "along", "gables": 0.7, "behind": [["barn", 1]], "green": 16,"#, 1).replacen(r#""houses": ["#, r#""houses": [{"name": "barn", "width": 8, "depth": 12, "height": 4}, "#, 1);
    let l = mote_land::ground::Land::new(mote_land::recipe::Recipe::parse(&text).unwrap(), 7);
    let site = &l.network.sites[0];
    let barn = l.recipe.house("barn");
    let (homes, barns): (Vec<&mote_land::town::House>, Vec<_>) = l.houses.iter().partition(|h| h.kind != barn);
    assert!(barns.len() * 6 > homes.len(), "{} barns, {} houses", barns.len(), homes.len());
    // Some look at the road and more along it, and all have room before their doors.
    let gables = homes.iter().filter(|h| l.road_near(h.at, 60.0).unwrap().1.dot(mote_land::town::front(h.quarter)).abs() > 0.72).count();
    assert!(gables * 2 > homes.len() && gables < homes.len(), "{gables} of {}", homes.len());
    for h in &l.houses {
        let yard = h.door() + mote_land::town::front(h.quarter) * 2.0;
        assert!(l.houses.iter().all(|o| o.distance(yard) > 0.5), "{}", h.at);
    }
    // The middle is open, but for two large trees.
    assert!(l.houses.iter().filter(|h| h.site == 0).all(|h| h.distance(site.at) > 8.0));
    let green = l.green(site);
    assert!(green.len() > 2, "{}", green.len());
    let old = green[0];
    let c = ((old.x / 128.0).floor() as i32, (old.y / 128.0).floor() as i32);
    let s = l.walked(c);
    assert!(l.trees(c, &s).iter().any(|t| t.at == old && t.size > 1.3));
}

#[test]
fn whoever_keeps_off_the_roads_gets_there_beside_them() {
    let mut w = world();
    let v = villages(&mut w);
    // Metres of a way that lie on or close by a road or street, of so many.
    let way = |w: &mut World, from: Vec3, to: Vec3, roads: f32| {
        let mut last = from;
        let (mut on, mut all) = (0, 0);
        for p in call(w, "land.route", &[from.into(), to.into(), roads.into()]).as_list().iter().map(|p| p.as_vec3()) {
            for k in 0..10 {
                let q = last.lerp(p, k as f32 / 10.0);
                all += 1;
                on += call(w, "land.road_near", &[q.into(), 20.0.into()]).as_map().is_some_and(|m| !m.is_empty()) as i32;
            }
            last = p;
        }
        assert!(all > 0 && flat(last, to) < 1.0, "no way from {from} to {to}");
        (on, all)
    };
    let (mut taken, mut kept_off) = ((0, 0), (0, 0));
    for to in &v[1..] {
        let (a, b) = (way(&mut w, v[0], *to, 1.0), way(&mut w, v[0], *to, 0.0));
        taken = (taken.0 + a.0, taken.1 + a.1);
        kept_off = (kept_off.0 + b.0, kept_off.1 + b.1);
    }
    let share = |(on, all): (i32, i32)| on as f32 / all as f32;
    assert!(share(kept_off) < share(taken) * 0.5, "{kept_off:?} against {taken:?}");
}
