use mote_core::glam::Vec3;
use mote_core::{MemoryAssets, Settings, Value, World};
use mote_crowd::Crowd;
use std::rc::Rc;

fn world() -> World {
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node3D] Root\n")])));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    w
}
fn call(w: &mut World, f: &str, a: &[Value]) -> Value {
    w.call_global(&format!("crowd.{f}"), a).unwrap_or_else(|e| panic!("{e}"))
}
fn v(x: f32, z: f32) -> Value {
    Vec3::new(x, 0.0, z).into()
}
fn ground(w: &mut World, rows: &[&str]) {
    let rows: Vec<Value> = rows.iter().map(|r| (*r).into()).collect();
    call(w, "set_cells", &[v(0.0, 0.0), rows.into()]);
}
/// Streets 8 m wide around blocks of 22 m.
fn city(w: &mut World, size: usize) {
    let rows: Vec<String> = (0..size).map(|z| (0..size).map(|x| if x % 30 >= 8 && z % 30 >= 8 { '#' } else { '0' }).collect()).collect();
    ground(w, &rows.iter().map(|r| &**r).collect::<Vec<_>>());
}
fn at(w: &mut World, id: &Value) -> Vec3 {
    call(w, "position", &[id.clone()]).as_vec3()
}
fn state(w: &mut World, id: &Value) -> i64 {
    call(w, "states", &[vec![id.clone()].into()]).as_list()[0].as_i64()
}

#[test]
fn a_crowd_crosses_a_city_and_repeats_exactly() {
    let mut w = world();
    city(&mut w, 158);
    let ids: Vec<Value> = (0..400).map(|i| {
        let id = call(&mut w, "add", &[v(1.0 + (i % 8) as f32 * 0.8, 1.0 + (i / 8) as f32 * 0.8), 1.into(), 2.0.into()]);
        call(&mut w, "move_to", &[id.clone(), v(151.0 + (i % 10) as f32 * 0.6, 100.0 + (i / 10) as f32 * 0.8), v(154.0, 124.0), true.into()]);
        id
    }).collect();
    let mut saved = None;
    for t in 0..60 * 180 {
        w.step(vec![]);
        if t == 1500 {
            saved = Some(w.save_snapshot());
        }
        if t % 50 == 0 {
            for p in call(&mut w, "positions", &[ids.clone().into()]).as_list() {
                let p = p.as_vec3();
                assert!(p.x as usize % 30 < 8 || p.z as usize % 30 < 8, "in a building at {p}");
            }
        }
    }
    let states = call(&mut w, "states", &[ids.clone().into()]);
    let arrived = states.as_list().iter().filter(|s| s.as_i64() & 2 != 0).count();
    assert_eq!(arrived, 400);
    // Nobody stands in somebody else.
    let p: Vec<Vec3> = call(&mut w, "positions", &[ids.into()]).as_list().iter().map(|p| p.as_vec3()).collect();
    let near = p.iter().enumerate().flat_map(|(i, a)| p[i + 1..].iter().map(|b| a.distance(*b))).fold(f32::MAX, f32::min);
    assert!(near > 0.45, "two units are {near} m apart");

    let (hash, tick) = (w.state_hash(), w.tick);
    w.load_snapshot(&saved.unwrap()).unwrap();
    while w.tick < tick {
        w.step(vec![]);
    }
    assert_eq!(w.state_hash(), hash);
}

#[test]
fn walls_stop_and_can_be_broken() {
    let mut w = world();
    ground(&mut w, &["##########", "#000w0000#", "#000w0000#", "##########"]);
    let id = call(&mut w, "add", &[v(1.5, 1.5)]);
    assert_eq!(call(&mut w, "distance", &[v(1.5, 1.5), v(8.5, 1.5)]), Value::Float(-1.0));
    call(&mut w, "move_to", &[id.clone(), v(8.5, 1.5)]);
    for _ in 0..200 {
        w.step(vec![]);
    }
    assert_eq!(state(&mut w, &id) & 6, 6, "no way, and gives up");
    call(&mut w, "move_to", &[id.clone(), v(8.5, 1.5), v(0.0, 0.0), false.into(), true.into()]);
    for _ in 0..200 {
        w.step(vec![]);
    }
    assert_eq!(state(&mut w, &id) & 8, 8, "stands at the wall");
    let wall = call(&mut w, "wall_of", &[id.clone()]);
    assert_eq!(wall.as_vec3().x, 4.5);
    assert!(!call(&mut w, "sight", &[v(1.5, 1.5), v(8.5, 1.5)]).as_bool());
    call(&mut w, "set_cell", &[wall, "2".into()]);
    for _ in 0..400 {
        w.step(vec![]);
    }
    assert!(at(&mut w, &id).x > 8.0);
}

#[test]
fn chase_sense_and_stale_ids() {
    let mut w = world();
    ground(&mut w, &["00000000000", "00000000000", "00000#00000", "00000000000"]);
    let a = call(&mut w, "add", &[v(1.5, 2.5), 0.into()]);
    let b = call(&mut w, "add", &[v(9.5, 2.5), 1.into()]);
    let one = |w: &mut World, sight: bool| call(w, "nearest", &[vec![a.clone()].into(), 2.into(), 20.0.into(), sight.into()]).as_list()[0].clone();
    assert_eq!(one(&mut w, true), Value::Int(0), "the pillar hides");
    assert_eq!(one(&mut w, false), b);
    call(&mut w, "chase", &[a.clone(), b.clone(), 0.3.into()]);
    for _ in 0..600 {
        w.step(vec![]);
    }
    let d = at(&mut w, &a).distance(at(&mut w, &b));
    assert!((0.6..1.0).contains(&d), "{d}");
    assert!((call(&mut w, "walked", &[a.clone()]).as_f32() - (8.0 - d)).abs() < 0.1);
    assert_eq!(state(&mut w, &a) & 2, 2);
    assert_eq!(call(&mut w, "near", &[v(9.5, 2.5), 3.0.into()]).as_list(), [b.clone(), a.clone()]);
    call(&mut w, "stop", &[a.clone()]);
    call(&mut w, "face", &[a.clone(), v(9.5, 2.5)]);
    for _ in 0..60 {
        w.step(vec![]);
    }
    let yaw = call(&mut w, "yaw", &[a.clone()]).as_f32();
    let way = (v(9.5, 2.5).as_vec3() - at(&mut w, &a)).normalize();
    assert!(way.dot(Vec3::new(-yaw.sin(), 0.0, -yaw.cos())) > 0.99, "{yaw} {way}");
    call(&mut w, "remove", &[b.clone()]);
    let c = call(&mut w, "add", &[v(9.5, 0.5), 1.into()]);
    assert_ne!(b, c);
    assert!(w.call_global("crowd.position", &[b]).unwrap_err().contains("no unit"));
    w.step(vec![]);
}

#[test]
fn far_from_the_origin_and_unloading() {
    let mut w = world();
    let rows: Vec<Value> = (0..64).map(|_| "0".repeat(64).as_str().into()).collect();
    call(&mut w, "set_cells", &[v(30016.0, -29984.0), rows.into()]);
    let id = call(&mut w, "add", &[v(30020.0, -29980.0)]);
    call(&mut w, "move_to", &[id.clone(), v(30070.0, -29930.0)]);
    for _ in 0..60 * 60 {
        w.step(vec![]);
    }
    assert!(at(&mut w, &id).distance(Vec3::new(30070.0, 0.0, -29930.0)) < 0.3);
    call(&mut w, "unload_cells", &[v(30016.0, -29984.0), Vec3::new(32.0, 0.0, 32.0).into()]);
    assert_eq!(call(&mut w, "get_cell", &[v(30020.0, -29980.0)]).as_str(), "");
    assert_eq!(call(&mut w, "get_cell", &[v(30070.0, -29930.0)]).as_str(), "0");
}

#[test]
fn gates_open_for_some_and_ghosts_are_ignored() {
    let mut w = world();
    ground(&mut w, &["##########", "#000g0000#", "#000g0000#", "#000g0000#", "##########"]);
    let ours = call(&mut w, "add", &[v(1.5, 1.5)]);
    let theirs = call(&mut w, "add", &[v(2.5, 3.5)]);
    let body = call(&mut w, "add", &[v(6.5, 1.5)]);
    call(&mut w, "set_ghost", &[body.clone(), true.into()]);
    call(&mut w, "set_opens", &[ours.clone(), true.into()]);
    call(&mut w, "move_to", &[ours.clone(), v(8.0, 1.5)]);
    call(&mut w, "move_to", &[theirs.clone(), v(8.0, 3.5)]);
    for _ in 0..600 {
        w.step(vec![]);
    }
    assert!(at(&mut w, &ours).x > 7.5);
    assert!(at(&mut w, &theirs).x < 4.0);
    assert_eq!(at(&mut w, &body).x, 6.5);
}

/// The straight line to a place in a house is short, the way to its door is longer.
#[test]
fn nobody_gives_up_behind_the_house_they_want_to_enter() {
    let mut w = world();
    let mut rows = vec!["0".repeat(20); 20];
    for (z, row) in rows.iter_mut().enumerate().skip(6).take(6) {
        let inside = if z == 6 { "##gg##" } else if z == 11 { "######" } else { "#0000#" };
        row.replace_range(6..12, inside);
    }
    ground(&mut w, &rows.iter().map(|r| &**r).collect::<Vec<_>>());
    let id = call(&mut w, "add", &[v(9.0, 14.0), 0.into(), 2.0.into()]);
    call(&mut w, "set_opens", &[id.clone(), true.into()]);
    call(&mut w, "move_to", &[id.clone(), v(9.5, 10.5)]);
    for _ in 0..60 * 15 {
        w.step(vec![]);
    }
    assert!(at(&mut w, &id).distance(Vec3::new(9.5, 0.0, 10.5)) < 0.6, "stopped at {}", at(&mut w, &id));
}

/// The same walk in the middle of the world and 15 km away from it ends at the same place.
#[test]
fn far_from_the_middle_everyone_walks_as_exactly_as_in_it() {
    let walk = |x: f32, z: f32| {
        let mut w = world();
        let rows: Vec<Value> = (0..96).map(|_| "0".repeat(96).as_str().into()).collect();
        call(&mut w, "set_cells", &[v(x, z), rows.into()]);
        // Slow and at a flat angle: 0.05 mm sideways per tick, a twentieth of what 32 bits can hold there.
        let ids: Vec<Value> = (0..20).map(|i| {
            let id = call(&mut w, "add", &[v(x + 4.0, z + 4.0 + i as f32 * 4.0), 0.into(), 0.3.into()]);
            call(&mut w, "move_to", &[id.clone(), v(x + 90.0, z + 5.0 + i as f32 * 4.0)]);
            id
        }).collect();
        for _ in 0..60 * 120 {
            w.step(vec![]);
        }
        w.with_module::<Crowd, _>(|_, c| ids.iter().map(|i| c.agents.get(i.as_i64()).unwrap().at - mote_core::glam::DVec2::new(x as f64, z as f64)).collect::<Vec<_>>()).unwrap()
    };
    for (near, far) in walk(0.0, 0.0).into_iter().zip(walk(14976.0, -14976.0)) {
        assert!(near.x > 30.0);
        assert!(near.distance(far) < 1e-4, "{near} and {far}");
    }
}

/// Loading ground costs a walk nothing when it lies elsewhere, and opens a way when it does not.
#[test]
fn ground_that_loads_only_touches_paths_that_reach_it() {
    let mut w = world();
    let row = "0".repeat(32);
    let block = |w: &mut World, x: f32| { let rows: Vec<Value> = (0..32).map(|_| row.as_str().into()).collect(); call(w, "set_cells", &[v(x, 0.0), rows.into()]); };
    block(&mut w, 0.0);
    block(&mut w, 64.0);
    assert_eq!(call(&mut w, "distance", &[v(1.0, 16.0), v(90.0, 16.0)]), Value::Float(-1.0));
    block(&mut w, 32.0);
    assert!(call(&mut w, "distance", &[v(1.0, 16.0), v(90.0, 16.0)]).as_f32() > 80.0);
    call(&mut w, "unload_cells", &[v(32.0, 0.0), Vec3::new(32.0, 0.0, 32.0).into()]);
    assert_eq!(call(&mut w, "distance", &[v(1.0, 16.0), v(90.0, 16.0)]), Value::Float(-1.0));
    block(&mut w, 32.0);
    call(&mut w, "set_cell", &[v(60.0, 16.0), "#".into()]);
    let around = call(&mut w, "distance", &[v(59.5, 16.5), v(61.5, 16.5)]).as_f32();
    assert!((2.5..4.5).contains(&around), "{around}");
}

#[test]
fn units_stand_on_the_ground_and_given_ground_is_not_saved() {
    use mote_crowd::{Given, HEIGHTS};
    // A slope of one in four along x.
    let give = |w: &mut World| w.with_module::<Crowd, _>(|_, c| {
        for x in 0..2 {
            let heights = std::array::from_fn(|i| (x as f32 * 32.0 + (i % HEIGHTS) as f32 * 2.0) / 4.0);
            c.grid.give((x, 0), Given { kinds: Box::new([b'1'; 1024]), heights: Box::new(heights) });
        }
    }).unwrap();
    let mut w = world();
    let empty = w.save_snapshot().len();
    give(&mut w);
    let id = call(&mut w, "add", &[v(4.0, 8.3)]);
    assert_eq!(at(&mut w, &id).y, 1.0);
    call(&mut w, "move_to", &[id.clone(), v(50.0, 8.3)]);
    for _ in 0..60 * 20 {
        w.step(vec![]);
        let p = at(&mut w, &id);
        assert!((p.y - p.x / 4.0).abs() < 1e-3, "{p}");
    }
    let saved = w.save_snapshot();
    assert!(saved.len() < empty + 400, "{} bytes", saved.len());
    call(&mut w, "set_cell", &[v(40.0, 20.0), "#".into()]);
    let changed = w.save_snapshot();
    let mut w = world();
    w.load_snapshot(&changed).unwrap();
    assert_eq!(call(&mut w, "get_cell", &[v(4.0, 8.0)]).as_str(), "");
    give(&mut w);
    assert_eq!(call(&mut w, "get_cell", &[v(4.0, 8.0)]).as_str(), "1");
    assert_eq!(call(&mut w, "get_cell", &[v(40.0, 20.0)]).as_str(), "#", "what was changed stays");
    assert_eq!(call(&mut w, "height", &[v(40.0, 20.0)]), Value::Float(10.0));
}

/// A pose starts its move when it is set, but not for a unit that came with it.
#[test]
fn poses_know_their_age() {
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node3D] Root\n  [CrowdInstance3D] All\n")])));
    w.add_module(Box::new(mote_crowd::Crowd::new()));
    w.start().unwrap();
    let all = w.find(w.scene_root(), "All").unwrap();
    let id = w.call_global("crowd.add", &[mote_core::glam::Vec3::ZERO.into()]).unwrap();
    let age = |w: &World| w.placed(all, 1.0)[0].pose_age;
    let set = |w: &mut World, pose: f64, again: bool| w.call_global("crowd.set_pose", &[id.clone(), pose.into(), again.into()]).unwrap();
    set(&mut w, 5.0, false);
    w.step(vec![]);
    assert_eq!(age(&w), f32::INFINITY);
    set(&mut w, 2.0, false);
    for _ in 0..30 {
        w.step(vec![]);
    }
    assert!((age(&w) - 0.5).abs() < 0.02, "{}", age(&w));
    set(&mut w, 2.0, false);
    assert!(age(&w) > 0.4);
    set(&mut w, 2.0, true);
    assert_eq!(age(&w), 0.0);
}

#[test]
fn a_blast_throws_units_and_walls_stop_them() {
    let mut w = world();
    let mut rows = vec!["0".repeat(30); 12];
    rows[2] = "#".repeat(30);
    ground(&mut w, &rows.iter().map(|r| &**r).collect::<Vec<_>>());
    let (free, wall, body) = (call(&mut w, "add", &[v(5.5, 8.5)]), call(&mut w, "add", &[v(5.5, 5.5)]), call(&mut w, "add", &[v(9.5, 5.5)]));
    call(&mut w, "set_ghost", &[body.clone(), true.into()]);
    call(&mut w, "move_to", &[free.clone(), v(1.5, 8.5)]);
    call(&mut w, "throw", &[free.clone(), Vec3::new(6.0, 4.0, 0.0).into()]);
    call(&mut w, "throw", &[wall.clone(), Vec3::new(0.0, 3.0, -9.0).into()]);
    call(&mut w, "throw", &[body.clone(), Vec3::new(3.0, 2.0, 0.0).into()]);
    for _ in 0..20 {
        w.step(vec![]);
    }
    assert_eq!(state(&mut w, &free) & 16, 16);
    let saved = w.save_snapshot();
    let hash = |w: &mut World| { for _ in 0..60 { w.step(vec![]) } w.state_hash() };
    let first = hash(&mut w);
    w.load_snapshot(&saved).unwrap();
    assert_eq!(hash(&mut w), first, "a flight goes on after loading");
    let (a, b, c) = (at(&mut w, &free), at(&mut w, &wall), at(&mut w, &body));
    assert!(a.x > 9.0 && a.x < 12.0, "{a}");
    assert!(b.z > 3.2 && b.z < 4.5, "{b}");
    assert!(c.x > 10.5, "{c}");
    // Back on their feet they do what they were told.
    for _ in 0..600 {
        w.step(vec![]);
    }
    assert_eq!(state(&mut w, &free) & 16, 0);
    assert!(at(&mut w, &free).x < 2.0);
}

#[test]
fn looks_have_64_bits_and_sizes_can_change() {
    let main = "[Node3D] Root\n  [CrowdInstance3D] Low\n    look = 256\n  [CrowdInstance3D] High\n    look = 1099511627776\n  [CrowdInstance3D] Last\n    look = -9223372036854775808\n";
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", main)])));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    let id = call(&mut w, "add", &[v(0.0, 0.0)]);
    let nodes = ["Low", "High", "Last"].map(|n| w.find(w.scene_root(), n).unwrap());
    let scales = |w: &World| nodes.map(|n| w.placed(n, 1.0).iter().map(|p| p.scale).collect::<Vec<_>>());
    // Bit 40 is not mistaken for bit 8.
    for (bit, seen) in [(8, 0), (40, 1), (63, 2)] {
        call(&mut w, "set_look", &[id.clone(), Value::Int(1 << bit), "#ffffff".into()]);
        let all = scales(&w);
        assert!((0..3).all(|i| all[i].len() == usize::from(i == seen)), "bit {bit}: {all:?}");
    }
    call(&mut w, "set_scale", &[id.clone(), 1.25.into()]);
    let saved = w.save_snapshot();
    call(&mut w, "set_scale", &[id.clone(), 0.5.into()]);
    assert_eq!(scales(&w)[2], [0.5]);
    w.load_snapshot(&saved).unwrap();
    assert_eq!(scales(&w)[2], [1.25]);
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(w.call_global("crowd.set_scale", &[id.clone(), bad.into()]).is_err(), "{bad}");
    }
}

#[test]
fn a_mask_reads_bits_of_the_look_as_a_number() {
    let main = "[Node3D] Root\n  [CrowdInstance3D] Five\n    look = 80\n    look_mask = 240\n  [CrowdInstance3D] Four\n    look = 64\n    look_mask = 240\n  [CrowdInstance3D] Bag\n    look = 1\n";
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", main)])));
    w.add_module(Box::new(Crowd::new()));
    w.start().unwrap();
    let id = call(&mut w, "add", &[v(0.0, 0.0)]);
    let nodes = ["Five", "Four", "Bag"].map(|n| w.find(w.scene_root(), n).unwrap());
    for (look, seen) in [(80, [1, 0, 0]), (64 | 1, [0, 1, 1]), (80 | 1 << 20, [1, 0, 0]), (0, [0, 0, 0])] {
        call(&mut w, "set_look", &[id.clone(), Value::Int(look), "#ffffff".into()]);
        assert_eq!(nodes.map(|n| w.placed(n, 1.0).len()), seen, "look {look}");
    }
}

#[test]
fn a_carried_unit_keeps_the_height_it_is_given_until_it_is_placed() {
    let mut w = world();
    ground(&mut w, &["~~~~~~~~", "~~~~~~~~", "00000000"]);
    let id = call(&mut w, "add", &[v(1.5, 2.5)]);
    call(&mut w, "set_ghost", &[id.clone(), true.into()]);
    for i in 0..60 {
        call(&mut w, "carry", &[id.clone(), Vec3::new(1.5 + i as f32 * 0.05, 0.4, 0.5).into(), 1.0.into()]);
        w.step(vec![]);
        assert_eq!(at(&mut w, &id), Vec3::new(1.5 + i as f32 * 0.05, 0.4, 0.5));
    }
    call(&mut w, "set_ghost", &[id.clone(), false.into()]);
    call(&mut w, "place", &[id.clone(), v(4.5, 2.5)]);
    w.step(vec![]);
    assert_eq!(at(&mut w, &id), Vec3::new(4.5, 0.0, 2.5));
}

/// Arms and clubs reach farther than the body: with room, whoever stands drifts off the wall and off their own side.
#[test]
fn who_stands_with_room_keeps_off_walls_and_each_other() {
    let mut w = world();
    ground(&mut w, &["##########", "#00000000#", "#00000000#", "#00000000#", "##########"]);
    let near_wall = call(&mut w, "add", &[v(3.5, 1.3)]);
    let without = call(&mut w, "add", &[v(7.5, 1.3)]);
    let one = call(&mut w, "add", &[v(3.0, 2.7)]);
    let other = call(&mut w, "add", &[v(3.65, 2.7)]);
    for id in [&near_wall, &one, &other] {
        call(&mut w, "set_room", &[id.clone(), 0.3.into()]);
    }
    for _ in 0..120 {
        w.step(vec![]);
    }
    assert!(at(&mut w, &near_wall).z > 1.55, "{:?}", at(&mut w, &near_wall));
    assert_eq!(at(&mut w, &without).z, 1.3);
    assert!(at(&mut w, &other).x - at(&mut w, &one).x > 0.85);
}

#[test]
fn a_mood_has_to_be_known() {
    let mut w = world();
    let id = call(&mut w, "add", &[v(1.5, 1.5)]);
    call(&mut w, "feel", &[id.clone(), "glad".into(), 0.5.into()]);
    call(&mut w, "feel", &[id.clone(), "calm".into()]);
    let e = w.call_global("crowd.feel", &[id, "gald".into()]).unwrap_err();
    assert!(e.to_string().contains("afraid"), "the error names the moods: {e}");
}

#[test]
fn hands_and_eyes_are_kept_until_they_let_go() {
    use mote_core::draw::{TouchOn, Watch};
    let mut w = world();
    ground(&mut w, &["0000", "0000"]);
    let ids: Vec<Value> = (0..3).map(|i| call(&mut w, "add", &[v(i as f32 + 0.5, 0.5)])).collect();
    let place = |s: &str| Value::from(s);
    call(&mut w, "touch", &[ids[0].clone(), place("LeftHand"), ids[1].clone(), place("RightWaist")]);
    call(&mut w, "reach", &[ids[2].clone(), place("RightHand"), Vec3::new(1.0, 1.0, 1.0).into(), Vec3::Y.into()]);
    call(&mut w, "watch", &[ids[2].clone(), ids[1].clone()]);
    for (args, says) in [([place("LeftFoot"), ids[1].clone(), place("Chest")], "LeftHand"), ([place("LeftHand"), ids[1].clone(), place("Waist")], "LeftWaist"), ([place("LeftHand"), ids[0].clone(), place("Chest")], "itself")] {
        let e = w.call_global("crowd.touch", &[&[ids[0].clone()][..], &args[..]].concat()).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    let saved = w.save_snapshot();
    let t = w.touches(1.0);
    assert_eq!((t.len(), &t[0].on), (2, &TouchOn::Unit(ids[1].as_i64(), "RightWaist".into())));
    assert_eq!(w.watches(), [(ids[2].as_i64(), Watch::Unit(ids[1].as_i64()))]);
    // Between two ticks a hand is between its places.
    call(&mut w, "reach", &[ids[2].clone(), place("RightHand"), Vec3::new(1.2, 1.0, 1.0).into(), Vec3::Y.into()]);
    assert!(matches!(w.touches(0.5)[1].on, TouchOn::Point(p, _) if (p.x - 1.1).abs() < 1e-5));
    // With the other one goes what lay on them.
    call(&mut w, "remove", &[ids[1].clone()]);
    assert_eq!((w.touches(1.0).len(), w.watches().len()), (1, 0));
    call(&mut w, "let_go", &[ids[2].clone()]);
    assert!(w.touches(1.0).is_empty());
    w.load_snapshot(&saved).unwrap();
    assert_eq!(w.touches(1.0).len(), 2);
}

#[test]
fn who_walks_can_look_elsewhere() {
    let mut w = world();
    ground(&mut w, &["0".repeat(20).as_str()]);
    let id = call(&mut w, "add", &[v(2.0, 0.5)]);
    call(&mut w, "move_to", &[id.clone(), v(18.0, 0.5)]);
    for _ in 0..90 {
        call(&mut w, "face", &[id.clone(), v(-100.0, 0.5), true.into()]);
        w.step(vec![]);
    }
    assert!(at(&mut w, &id).x > 3.0);
    let yaw = call(&mut w, "yaw", &[id.clone()]).as_f32();
    // Ahead is -z, so this looks along -x.
    assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 0.05, "{yaw}");
}
