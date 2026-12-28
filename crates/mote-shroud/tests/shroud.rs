use mote_core::glam::Vec3;
use mote_core::{MemoryAssets, Settings, Value, World};
use std::rc::Rc;

fn world(scene: &str) -> World {
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", scene)])));
    w.add_module(Box::new(mote_crowd::Crowd::new()));
    w.add_module(Box::new(mote_shroud::Shroud::new()));
    w.start().unwrap();
    // An open field of 200 m with a wall from north to south at x = 120, that has a gap at z = 100.
    let rows: Vec<Value> = (0..200).map(|z| (0..200).map(|x| if x == 120 && !(98..102).contains(&z) { '#' } else { '0' }).collect::<String>().into()).collect();
    w.call_global("crowd.set_cells", &[Vec3::ZERO.into(), rows.into()]).unwrap();
    w
}
fn call(w: &mut World, f: &str, a: &[Value]) -> Value {
    w.call_global(&format!("shroud.{f}"), a).unwrap_or_else(|e| panic!("{e}"))
}
fn four(a: f32, b: f32, c: f32, d: f32) -> Value {
    vec![a.into(), b.into(), c.into(), Value::from(d)].into()
}
fn look(w: &mut World, side: i64, eyes: Vec<Value>) {
    call(w, "look", &[side.into(), eyes.into()]);
}
fn state(w: &mut World, side: i64, x: f32, z: f32) -> i64 {
    call(w, "state", &[side.into(), Vec3::new(x, 0.0, z).into()]).as_i64()
}
const PLAIN: &str = "[Node3D] Root\n";

#[test]
fn walls_end_the_view_and_what_was_seen_stays() {
    let mut w = world(PLAIN);
    look(&mut w, 0, vec![four(100.0, 60.0, 40.0, 0.0)]);
    assert_eq!(state(&mut w, 0, 85.0, 60.0), 3);
    assert_eq!(state(&mut w, 0, 121.0, 60.0), 3, "the wall itself is seen");
    assert_eq!(state(&mut w, 0, 126.0, 60.0), 0, "and nothing behind it");
    assert_eq!(state(&mut w, 0, 100.0, 110.0), 0, "too far");
    assert_eq!(state(&mut w, 1, 85.0, 60.0), 0, "the other side knows nothing of it");
    look(&mut w, 0, vec![four(30.0, 160.0, 20.0, 0.0)]);
    assert_eq!(state(&mut w, 0, 85.0, 60.0), 2);
    // Through the gap one sees what lies behind.
    look(&mut w, 0, vec![four(112.0, 100.0, 40.0, 0.0)]);
    assert_eq!(state(&mut w, 0, 132.0, 100.0), 3);
}

#[test]
fn the_land_is_made_out_farther_than_people() {
    let mut w = world(PLAIN);
    look(&mut w, 0, vec![four(60.0, 100.0, 30.0, 55.0)]);
    assert_eq!([80.0, 105.0, 118.0].map(|x| state(&mut w, 0, x, 100.0)), [3, 2, 0]);
}

#[test]
fn a_house_is_seen_as_a_whole() {
    let mut w = world(PLAIN);
    // It stands behind the wall, and reaches to it.
    call(&mut w, "set_bodies", &[vec![four(130.0, 60.0, 20.0, 12.0)].into()]);
    look(&mut w, 0, vec![four(100.0, 60.0, 40.0, 0.0)]);
    assert_eq!(state(&mut w, 0, 138.0, 60.0), 3);
    assert_eq!(state(&mut w, 0, 144.0, 60.0), 0);
}

#[test]
fn memories_are_told_and_taken_away() {
    let mut w = world(PLAIN);
    let place = vec![four(50.0, 50.0, 20.0, 1.0), vec![90.0f32.into(), 50.0f32.into(), 10.0f32.into(), 6.0f32.into(), Value::from(0.8f32)].into()];
    call(&mut w, "remember", &[0.into(), "Anna".into(), place.into()]);
    call(&mut w, "remember", &[0.into(), "Ben".into(), vec![four(50.0, 50.0, 10.0, 1.0)].into()]);
    assert_eq!([50.0, 62.0, 90.0, 75.0].map(|x| state(&mut w, 0, x, 50.0)), [1, 1, 1, 0]);
    look(&mut w, 0, vec![four(92.0, 52.0, 12.0, 0.0)]);
    look(&mut w, 0, vec![]);
    call(&mut w, "forget", &[0.into(), "Anna".into()]);
    assert_eq!([50.0, 62.0, 90.0].map(|x| state(&mut w, 0, x, 50.0)), [1, 0, 2], "Ben still knows the middle, and what was seen is known to all");
    let points: Vec<Value> = [50.0, 90.0].iter().map(|x| Vec3::new(*x, 0.0, 50.0).into()).collect();
    assert_eq!(call(&mut w, "states", &[0.into(), points.into()]).as_list().iter().map(|v| v.as_i64()).collect::<Vec<_>>(), [1, 2]);
    let sheet = call(&mut w, "sheet", &[0.into(), Vec3::new(40.0, 0.0, 40.0).into(), 60.0f32.into(), 6.into()]);
    assert_eq!(sheet.as_list()[1].as_str(), "110022");
}

#[test]
fn sides_share_what_they_saw_and_a_saved_game_keeps_it() {
    let mut w = world(PLAIN);
    look(&mut w, 0, vec![four(60.0, 60.0, 30.0, 0.0)]);
    call(&mut w, "mark", &[0.into(), Vec3::new(20.0, 0.0, 180.0).into(), 10.0f32.into()]);
    call(&mut w, "share", &[0.into(), 1.into()]);
    assert_eq!((state(&mut w, 1, 60.0, 60.0), state(&mut w, 1, 20.0, 180.0)), (2, 2));
    call(&mut w, "remember", &[0.into(), "Anna".into(), vec![four(150.0, 50.0, 20.0, 1.0)].into()]);
    let (hash, saved) = (w.state_hash(), w.save_snapshot());
    call(&mut w, "clear", &[]);
    assert_eq!(state(&mut w, 1, 60.0, 60.0), 0);
    w.load_snapshot(&saved).unwrap();
    assert_eq!(w.state_hash(), hash);
    assert_eq!((state(&mut w, 0, 60.0, 60.0), state(&mut w, 1, 20.0, 180.0)), (2, 2));
}

#[test]
fn a_long_walk_stays_small_and_numbers_that_are_none_are_refused() {
    let mut w = world(PLAIN);
    let before = w.save_snapshot().len();
    // Ten kilometres, with 70 m of sight to both sides.
    for i in 0..100 {
        call(&mut w, "mark", &[0.into(), Vec3::new(i as f32 * 100.0, 0.0, 0.0).into(), 70.0f32.into()]);
    }
    let much = w.save_snapshot().len() - before;
    assert!(much < 40_000, "{much} bytes");
    let e = w.call_global("shroud.look", &[0.into(), vec![four(f32::NAN, 0.0, 10.0, 0.0)].into()]).unwrap_err().to_string();
    assert!(e.contains("[x, z, radius]"), "{e}");
}
