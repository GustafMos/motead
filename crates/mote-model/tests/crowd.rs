use mote_core::glam::{Mat4, Vec3};
use mote_core::{AssetSource, MemoryAssets, Value};
use mote_model::crowd::{Cast, Unit};
use mote_model::load;
use std::rc::Rc;
use std::sync::Arc;

fn robot() -> Arc<mote_model::Model> {
    let a = MemoryAssets::new(&[]);
    a.0.borrow_mut().insert("robot.glb".into(), include_bytes!("../assets/robot.glb")[..].into());
    let a: Rc<dyn AssetSource> = Rc::new(a);
    load(&a, "robot.glb").unwrap()
}
fn json(s: &str) -> Value {
    Value::from_json(&serde_json::from_str(s).unwrap())
}
const UNIT: Unit = Unit { id: 7, pose: 0, age: f32::INFINITY, walked: 0.0, speed: 0.0, scale: 1.0 };

/// Someone who walks puts a foot down and leaves it there until the next step.
#[test]
fn feet_stay_where_they_are_put() {
    let (mut cast, problems) = Cast::new(robot(), &Value::Nil, 0.0, 1.0);
    assert!(problems.is_empty(), "{problems:?}");
    let feet = ["FootL", "FootR"].map(|n| cast.model.nodes.iter().position(|x| x.name == n).unwrap());
    cast.track(feet.to_vec());
    for scale in [1.0, 0.7] {
        let mut last = None;
        let (mut feet, mut slid, mut steps) = (vec![], 0.0f32, 0);
        for tick in 0..240 {
            let walked = tick as f32 / 60.0 * 1.2;
            let u = Unit { walked, speed: 1.2, scale, ..UNIT };
            let (key, _) = cast.show(&u, &mut last, tick as f64 / 60.0, 1, 0.0);
            let pose = cast.pose(key);
            let at = |i: usize| scale * cast.turn.transform_point3(pose.nodes[i].w_axis.truncate()) + Vec3::NEG_Z * walked;
            feet.push((at(0), at(1)));
        }
        for w in feet.windows(7) {
            // The one that carries, while the other is in the air.
            let apart = (w[0].1.y - w[0].0.y) / scale;
            if apart.abs() > 0.1 {
                let step = if apart > 0.0 { w[6].0 - w[0].0 } else { w[6].1 - w[0].1 };
                slid += step.with_y(0.0).length() * 10.0;
                steps += 1;
            }
        }
        let slid = slid / steps as f32;
        assert!(steps > 20, "{steps}");
        // The body goes 1.2 m/s.
        assert!(slid < 0.35, "a foot on the ground slides at {slid} m/s");
    }
}

#[test]
fn a_move_can_go_by_the_metres_alone() {
    let (cast, problems) = Cast::new(robot(), &json(r#"{"0": {"stand": "idle", "walk": {"move": "walk", "together": true}}, "1": {"stand": "idle", "walk": "walk"}}"#), 0.0, 1.0);
    assert!(problems.is_empty(), "{problems:?}");
    let at = |id, pose, walked| cast.show(&Unit { id, pose, walked, speed: 1.0, ..UNIT }, &mut None, 1.0, 1, 0.0).0 .1;
    assert_eq!((at(1, 0, 0.0), at(2, 0, 0.0)), (0, 0));
    assert_eq!(at(1, 0, 0.3), at(2, 0, 0.3));
    assert_ne!(at(1, 1, 0.3), at(2, 1, 0.3), "else each has its own rhythm");
}

#[test]
fn units_share_poses_and_fade_between_moves() {
    let (cast, problems) = Cast::new(robot(), &json(r#"{"0": {"stand": "idle", "walk": "walk"}, "3": "wave"}"#), 0.0, 1.0);
    assert!(problems.is_empty(), "{problems:?}");
    let name = |key: (u32, u32)| cast.steps[key.0 as usize].name.clone();
    let mut last = None;
    let (stand, none) = cast.show(&UNIT, &mut last, 1.0, 1, 0.2);
    assert_eq!((name(stand).as_str(), none), ("idle", None));
    assert_eq!(cast.show(&UNIT, &mut None, 1.0, 1, 0.2).0, stand, "the same unit at the same time looks the same");
    let walks = Unit { speed: 1.0, walked: 0.5, ..UNIT };
    let (from, to) = cast.show(&walks, &mut last, 1.05, 1, 0.2);
    assert_eq!((from, to.unwrap().1), (stand, 0.0));
    let (_, to) = cast.show(&walks, &mut last, 1.15, 1, 0.2);
    assert!((to.unwrap().1 - 0.5).abs() < 1e-3);
    let (walk, none) = cast.show(&walks, &mut last, 1.3, 1, 0.2);
    assert_eq!((name(walk).as_str(), none), ("walk", None));
    // A pose begins when it is set, and is there at once when nobody saw the unit before.
    let waves = |age| Unit { pose: 3, age, speed: 1.0, ..UNIT };
    let (wave, none) = cast.show(&waves(0.0), &mut None, 9.0, 1, 0.2);
    assert_eq!((name(wave).as_str(), wave.1, none), ("wave", 0, None));
    assert_eq!(cast.show(&waves(0.1), &mut None, 9.0, 1, 0.2).0 .1, 12);
    // An unknown pose is as the usual one.
    assert_eq!(cast.show(&Unit { pose: 9, ..UNIT }, &mut None, 1.0, 1, 0.2).0, stand);
}

#[test]
fn wrong_moves_are_explained() {
    let (_, p) = Cast::new(robot(), &json(r#"{"0": {"stand": "idel", "swim": "walk"}, "aim": "wave", "2": {"move": "wave", "speeed": 1}, "3": {"run": {"move": "walk", "stride": 0.5}}}"#), 0.0, 1.0);
    let all = p.join("\n");
    for part in ["Did you mean `idle`?", "`swim`", "`aim` is not the number", "`speeed`", "`stride` of `walk`"] {
        assert!(all.contains(part), "{part} is missing in\n{all}");
    }
}

/// Whoever holds something keeps the hand closed, whatever the arm does.
#[test]
fn hands_stay_closed_around_what_they_hold() {
    let (mut cast, _) = Cast::new(robot(), &json(r#"{"0": {"stand": "idle", "walk": "walk"}, "3": "wave"}"#), 0.0, 1.0);
    assert!(cast.hold(&json(r#"{"ArmR": {"move": "wave", "look": 4}}"#)).is_empty());
    assert!(cast.hold(&json(r#"{"Paw": {"move": "wave", "look": 4}}"#))[0].contains("no such bone"));
    cast.hold(&json(r#"{"ArmR": {"move": "wave", "look": 4}}"#));
    assert_ne!(cast.holds(5), cast.holds(1));
    let joints = cast.model.skins[0].joints.iter().map(|j| cast.model.nodes[*j].name.clone()).collect::<Vec<_>>();
    let at = |n: &str| joints.iter().position(|j| j == n).unwrap() * 3;
    let (upper, lower) = (at("ArmR"), at("ForearmR"));
    let m = |j: &[[f32; 4]], i: usize| Mat4::from_cols_array_2d(&[j[i], j[i + 1], j[i + 2], [0.0, 0.0, 0.0, 1.0]]).transpose();
    let between = |j: &[[f32; 4]]| m(j, upper).inverse() * m(j, lower);
    let held = between(&cast.pose((2, 0)).joints);
    let mut walks = cast.pose((1, 30)).joints.clone();
    let open = walks.clone();
    cast.close(1, &mut walks);
    assert_eq!(walks, open, "empty hands move as they did");
    cast.close(4, &mut walks);
    assert!(between(&walks).abs_diff_eq(held, 1e-4) && m(&walks, upper) == m(&open, upper));
    assert!(!between(&open).abs_diff_eq(held, 1e-3));
    cast.hold(&json(r#"{"ArmR": {"move": "wave", "look": 4, "look_mask": 12}}"#));
    assert_eq!([1, 4, 5, 8, 12].map(|look| cast.holds(look) != 0), [false, true, true, false, false], "with a mask the bits are one number");
}

/// Of walk, trot and run the one shows whose own speed is nearest.
#[test]
fn a_trot_lies_between_walking_and_running() {
    let gait = |name: &str, speed: f32, rate: f32| format!(r#"{{"move": "{name}", "speed": {speed}, "rate": {rate}}}"#);
    let moves = json(&format!(r#"{{"0": {{"stand": "idle", "walk": {}, "trot": {}, "run": {}}}}}"#, gait("walk", 1.0, 1.0), gait("wave", 1.6, 1.25), gait("idle", 4.0, 1.0)));
    let (cast, problems) = Cast::new(robot(), &moves, 0.0, 1.0);
    assert!(problems.is_empty(), "{problems:?}");
    let shows = |speed: f32, last: &mut _| cast.steps[cast.show(&Unit { speed, walked: 1.0, ..UNIT }, last, 1.0, 1, 0.0).0 .0 as usize].name.clone();
    for (speed, name) in [(0.8, "walk"), (1.3, "walk"), (1.7, "wave"), (2.6, "wave"), (3.2, "idle"), (9.0, "idle")] {
        assert_eq!(shows(speed, &mut None), name, "{speed}");
    }
    // Nobody changes back and forth at the border.
    let mut last = None;
    assert_eq!((shows(3.2, &mut last), shows(2.8, &mut last), shows(2.5, &mut last), shows(2.8, &mut last)), ("idle".into(), "idle".into(), "wave".into(), "wave".into()));
}
