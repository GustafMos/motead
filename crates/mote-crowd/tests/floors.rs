//! Houses with storeys: stairs, who meets whom, who sees whom, and saved moments.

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
fn v(x: f32, y: f32, z: f32) -> Value {
    Vec3::new(x, y, z).into()
}
fn rows(r: &[&str]) -> Value {
    r.iter().map(|r| (*r).into()).collect::<Vec<Value>>().into()
}
fn at(w: &mut World, id: &Value) -> Vec3 {
    call(w, "position", &[id.clone()]).as_vec3()
}
fn level(w: &mut World, id: &Value) -> i64 {
    call(w, "levels", &[vec![id.clone()].into()]).as_list()[0].as_i64()
}
fn sees(w: &mut World, a: Value, b: Value) -> bool {
    call(w, "sight", &[a, b]).as_bool()
}
/// A house of 10 x 6 m in a field, its door at (14, 5). Stairs run along its back wall towards +x, over the cells
/// (12..16, 8), and come out at (16, 8). The window above the door is broken.
fn house(ground: f32) -> World {
    let mut w = world();
    call(&mut w, "set_flat", &[true.into()]);
    let mut field = vec!["0".repeat(30); 20];
    for z in 5..11 {
        for x in 10..20 {
            if z == 5 || z == 10 || x == 10 || x == 19 {
                field[z].replace_range(x..=x, if (x, z) == (14, 5) { "0" } else { "#" });
            } else if z == 9 && (12..16).contains(&x) {
                field[z].replace_range(x..=x, "~");
            }
        }
    }
    let field: Vec<&str> = field.iter().map(|r| &**r).collect();
    call(&mut w, "set_cells", &[v(0.0, 0.0, 0.0), rows(&field)]);
    call(&mut w, "lay_floor", &[v(12.0, ground, 9.0), rows(&["0000"]), 1.into(), 0.4.into(), v(0.8, 0.0, 0.0)]);
    call(&mut w, "lay_floor", &[v(10.0, ground, 5.0), rows(&["####0#####", "#00000000#", "#00000000#", "#00000000#", "#0    000#", "##########"]), 2.into(), 3.2.into()]);
    call(&mut w, "link", &[v(11.0, 0.0, 9.0), 0.into(), v(12.0, 0.0, 9.0), 1.into()]);
    call(&mut w, "link", &[v(15.0, 0.0, 9.0), 1.into(), v(16.0, 0.0, 9.0), 2.into()]);
    w
}

#[test]
fn up_the_stairs_and_down_again() {
    let mut w = house(0.0);
    let id = call(&mut w, "add", &[v(14.5, 0.0, 1.0), 1.into(), 2.0.into()]);
    let up = v(12.5, 3.2, 6.5);
    let long = call(&mut w, "distance", &[v(14.5, 0.0, 1.0), up.clone()]).as_f32();
    assert!((16.0..30.0).contains(&long), "{long}");
    call(&mut w, "move_to", &[id.clone(), up]);
    let mut last = at(&mut w, &id);
    let mut through = vec![];
    for _ in 0..60 * 25 {
        w.step(vec![]);
        let p = at(&mut w, &id);
        assert!(p.distance(last) < 0.12, "jumps from {last} to {p}");
        assert!(p.y < 0.5 || p.y > 3.1 || p.z > 9.0, "beside the stairs at {p}");
        last = p;
        let l = level(&mut w, &id);
        if through.last() != Some(&l) {
            through.push(l);
        }
    }
    assert_eq!(through, [0, 1, 2]);
    assert!(last.distance(Vec3::new(12.5, 3.2, 6.5)) < 0.4, "{last}");
    call(&mut w, "move_to", &[id.clone(), v(3.0, 0.0, 3.0)]);
    for _ in 0..60 * 25 {
        w.step(vec![]);
    }
    assert!(at(&mut w, &id).distance(Vec3::new(3.0, 0.0, 3.0)) < 0.4);
}

#[test]
fn a_hunter_follows_up_and_two_floors_do_not_touch() {
    let mut w = house(0.0);
    let prey = call(&mut w, "add", &[v(12.5, 3.2, 6.5), 1.into()]);
    let hunter = call(&mut w, "add", &[v(12.5, 0.0, 6.5), 2.into(), 2.0.into()]);
    call(&mut w, "chase", &[hunter.clone(), prey.clone(), 0.5.into()]);
    for _ in 0..30 {
        w.step(vec![]);
    }
    // Right below somebody is not beside them.
    assert_eq!(level(&mut w, &hunter), 0);
    assert!(at(&mut w, &prey).distance(Vec3::new(12.5, 3.2, 6.5)) < 0.01);
    for _ in 0..60 * 20 {
        w.step(vec![]);
    }
    assert!(at(&mut w, &hunter).distance(at(&mut w, &prey)) < 1.3);
    assert_eq!(level(&mut w, &hunter), 2);
}

#[test]
fn floors_hide_and_windows_do_not() {
    let mut w = house(0.0);
    // Through the floor, from room to room, and from the top of the stairs down to their foot.
    assert!(!sees(&mut w, v(13.5, 3.2, 7.5), v(13.5, 0.0, 7.5)));
    assert!(sees(&mut w, v(16.5, 3.2, 9.5), v(12.5, 0.4, 9.5)));
    // Out of the window above the door into the street, but not through the wall beside it.
    assert!(sees(&mut w, v(14.5, 3.2, 6.5), v(14.5, 0.0, 0.5)));
    assert!(sees(&mut w, v(14.5, 0.0, 0.5), v(14.5, 3.2, 6.5)));
    assert!(!sees(&mut w, v(17.5, 3.2, 7.5), v(17.5, 0.0, 0.5)));
    // Units: the nearest is asked with walls and floors, and with the height between them.
    let up = call(&mut w, "add", &[v(13.5, 3.2, 7.5), 1.into()]);
    let below = call(&mut w, "add", &[v(13.5, 0.0, 7.5), 2.into()]);
    let seen = |w: &mut World, sight: bool| call(w, "nearest", &[vec![up.clone()].into(), 4.into(), 5.0.into(), sight.into()]).as_list()[0].as_i64();
    assert_eq!(seen(&mut w, true), 0);
    assert_eq!(seen(&mut w, false), below.as_i64());
    let near = |w: &mut World, y: f32| call(w, "near", &[v(13.5, y, 7.5), 2.0.into()]).as_list().len();
    assert_eq!((near(&mut w, 0.0), near(&mut w, 3.2)), (1, 1));
}

#[test]
fn a_saved_moment_on_the_stairs_goes_on_the_same() {
    let mut w = house(7.0);
    let id = call(&mut w, "add", &[v(14.5, 0.0, 1.0), 1.into(), 2.0.into()]);
    call(&mut w, "move_to", &[id.clone(), v(12.5, 3.2, 6.5)]);
    while level(&mut w, &id) != 1 {
        w.step(vec![]);
    }
    let saved = w.save_snapshot();
    let go = |w: &mut World| {
        for _ in 0..240 {
            w.step(vec![]);
        }
        at(w, &id)
    };
    let first = go(&mut w);
    w.load_snapshot(&saved).unwrap();
    assert_eq!(go(&mut w), first);
    assert!(first.y > 3.0);
}

#[test]
fn without_floors_everybody_is_on_the_ground() {
    let mut w = house(0.0);
    let id = call(&mut w, "add", &[v(13.5, 3.2, 7.5), 1.into()]);
    call(&mut w, "clear_floors", &[v(10.0, 0.0, 5.0), v(10.0, 0.0, 6.0)]);
    assert_eq!((level(&mut w, &id), at(&mut w, &id)), (0, Vec3::new(13.5, 0.0, 7.5)));
    assert_eq!(call(&mut w, "get_cell", &[v(13.5, 3.2, 7.5)]).as_str(), "0");
    // Out of a window: from a height, and lying where it ends.
    call(&mut w, "place", &[id.clone(), v(14.5, 0.0, 3.0)]);
    call(&mut w, "throw", &[id.clone(), v(0.0, 0.0, -1.5), 3.2.into()]);
    let mut ticks = 0;
    while call(&mut w, "states", &[vec![id.clone()].into()]).as_list()[0].as_i64() & 16 != 0 {
        w.step(vec![]);
        ticks += 1;
    }
    assert!((45..90).contains(&ticks), "{ticks}");
}
