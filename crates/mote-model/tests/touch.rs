//! Hands on bodies, measured on the skin itself and not with what the solver believes.

use mote_core::glam::{Mat4, Vec3};
use mote_core::{AssetSource, MemoryAssets};
use mote_model::touch::{Aim, Arm, Around, Body, Hand, Spot, nearest, HANDS, PLACES};
use mote_model::{load, Model};
use std::rc::Rc;
use std::sync::Arc;

fn person(more: &str) -> Arc<Model> {
    let none: Rc<dyn AssetSource> = Rc::new(MemoryAssets::new(&[]));
    load(&none, &mote_model::made::make(&format!(r#"{{"kind": "person", "triangles": 6000, {more}}}"#))).expect("made")
}

/// Joints at rest.
fn rows(m: &Model) -> Vec<[f32; 4]> {
    let g = m.globals(&m.rest_pose());
    (0..m.skins.len()).flat_map(|s| m.joint_matrices(s, &g)).flat_map(|m| [m.row(0).into(), m.row(1).into(), m.row(2).into()]).collect()
}

/// Corners and triangles of the skin in a pose, with the name of the bone that moves each corner most.
fn skin(m: &Model, rows: &[[f32; 4]], to: Mat4) -> (Vec<Vec3>, Vec<String>, Vec<[usize; 3]>) {
    let (mut p, mut who, mut tri) = (vec![], vec![], vec![]);
    let joint = |j: usize| Mat4::from_cols_array_2d(&[rows[j * 3], rows[j * 3 + 1], rows[j * 3 + 2], [0.0, 0.0, 0.0, 1.0]]).transpose();
    for n in &m.order {
        let (Some(mesh), Some(skin)) = (m.nodes[*n].mesh, m.nodes[*n].skin) else { continue };
        let first: usize = m.skins[..skin].iter().map(|s| s.joints.len()).sum();
        for part in &m.meshes[mesh].parts {
            let base = p.len();
            for (v, s) in part.mesh.vertices.iter().zip(&part.mesh.skin) {
                let at = (0..4).fold(Vec3::ZERO, |a, i| a + joint(first + s.joints[i] as usize).transform_point3(v.position.into()) * s.weights[i]);
                p.push(to.transform_point3(at));
                let most = (0..4).max_by(|a, b| s.weights[*a].total_cmp(&s.weights[*b])).unwrap();
                who.push(m.nodes[m.skins[skin].joints[s.joints[most] as usize]].name.clone());
            }
            tri.extend(part.mesh.indices.chunks_exact(3).map(|t| [t[0] as usize + base, t[1] as usize + base, t[2] as usize + base]));
        }
    }
    (p, who, tri)
}

/// Whether a point is inside a skin: it is behind the nearest triangle, and rays to most sides go through an odd number. One of the
/// two alone errs at sharp edges and at open hems.
fn inside(p: Vec3, points: &[Vec3], tri: &[[usize; 3]]) -> bool {
    let odd = |way: Vec3| {
        tri.iter().filter(|t| {
            let [a, b, c] = t.map(|i| points[i]);
            let (e, f) = (b - a, c - a);
            let h = way.cross(f);
            let d = e.dot(h);
            let s = p - a;
            let (u, q) = (s.dot(h) / d, s.cross(e));
            let v = way.dot(q) / d;
            d.abs() > 1e-12 && u >= 0.0 && v >= 0.0 && u + v <= 1.0 && f.dot(q) / d > 0.0
        }).count() % 2 == 1
    };
    let behind = tri.iter().map(|t| t.map(|i| points[i])).map(|t| (nearest(p, &t), t)).min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p))).is_some_and(|(at, [a, b, c])| (p - at).dot((b - a).cross(c - a)) < 0.0);
    behind && [Vec3::new(0.31, 0.93, 0.17), Vec3::new(-0.52, 0.21, 0.83), Vec3::new(0.11, -0.87, 0.47)].into_iter().filter(|w| odd(w.normalize())).count() >= 2
}

fn off(p: Vec3, points: &[Vec3], tri: &[[usize; 3]]) -> f32 {
    tri.iter().map(|t| nearest(p, &t.map(|i| points[i])).distance(p)).fold(f32::MAX, f32::min)
}

#[test]
fn every_place_is_on_the_skin() {
    for m in [person(r#""outfit": "worker""#), person(r#""outfit": "town-woman", "figure": 0, "coat": 1.2"#), person(r#""age": "child""#)] {
        let body = Body::new(&m).unwrap();
        for p in PLACES {
            for name in if p.5 { vec![format!("Left{}", p.0), format!("Right{}", p.0)] } else { vec![p.0.to_string()] } {
                let s = body.spot(&name).unwrap_or_else(|e| panic!("{e}"));
                let near = body.patch(&rows(&m), s.now(&rows(&m)));
                assert!(!near.0.is_empty() && near.gap(Vec3::ZERO).abs() < 8e-3, "{name}: {} triangles, {} m off", near.0.len(), near.gap(Vec3::ZERO));
                assert!((s.moved.iter().map(|m| m.1.w).sum::<f32>() - 1.0).abs() < 1e-3);
                let n = s.frame.y_axis;
                assert!(n.dot(Vec3::from(p.4).extend(0.0) * mote_core::glam::Vec4::new(if name.starts_with("Right") { -1.0 } else { 1.0 }, 1.0, 1.0, 0.0)) > 0.3, "{name} looks {n}");
            }
        }
        assert!(body.spot("Waist").err().unwrap().contains("LeftWaist"));
    }
}

/// One in front of the other, in different clothes and sizes: the palm lies on the cloth and next to nothing goes into it.
#[test]
fn hands_lie_on_other_people() {
    let people = [person(r#""outfit": "town", "height": 1.85"#), person(r#""outfit": "town-woman", "figure": 0, "height": 1.62"#)];
    for (a, b, places) in [(0, 1, ["RightWaist", "LeftWaist"]), (1, 0, ["RightShoulder", "LeftShoulder"]), (0, 1, ["RightUpperArm", "LeftUpperArm"])] {
        let (a, b) = (&people[a], &people[b]);
        let (body, other) = (Body::new(a).unwrap(), Body::new(b).unwrap());
        // Face to face.
        let to_a = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.4)) * Mat4::from_rotation_y(std::f32::consts::PI);
        let (mut mine, theirs) = (rows(a), rows(b));
        for (side, place) in places.iter().enumerate() {
            let (hand, arm) = (Hand::new(&body, side).unwrap(), Arm::new(&body, side).unwrap());
            let mut place = place.to_string();
            let (spot, now): (Spot, Mat4) = loop {
                let spot = other.spot(&place).unwrap();
                let now = to_a * spot.now(&theirs);
                match Body::nearer(&place).filter(|_| !arm.reaches(&body, &mine, now)) {
                    Some(n) => place = n,
                    None => break (spot, now),
                }
            };
            let along = arm.along(&body, &mine, now, None);
            let round = [Around::new(&body, &mine, Mat4::IDENTITY), Around::new(&other, &theirs, to_a.inverse())];
            let patch = other.patch(&theirs, spot.now(&theirs));
            let first = hand.at(now, along, &hand.lay(&patch, along, 1.0, 0.0, false), 1.0);
            let along = Mat4::from_rotation_y(arm.eases(&body, &hand, &mine, now, first, 0.9, &round)).transform_vector3(along);
            let grasp = hand.lay(&patch, along, 1.0, 0.0, false);
            arm.solve(&body, &hand, &mut mine, &Aim { at: hand.at(now, along, &grasp, 1.0), grasp: Some(&grasp), weight: 1.0, last: None, leans: true }, &round);
        }
        let (p, who, _) = skin(a, &mine, Mat4::IDENTITY);
        let (q, _, tri) = skin(b, &theirs, to_a);
        for (side, name) in HANDS.iter().enumerate() {
            let own = |n: &str| n.starts_with(&name[..name.len() - 4]) && ["Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|x| n.contains(x));
            let hand: Vec<Vec3> = p.iter().zip(&who).filter(|(_, w)| own(w)).map(|(p, _)| *p).collect();
            // Only what is near can be inside.
            let gaps: Vec<f32> = hand.iter().map(|p| { let d = off(*p, &q, &tri); if d < 0.08 && inside(*p, &q, &tri) { -d } else { d } }).collect();
            let deepest = -gaps.iter().copied().fold(0.0, f32::min);
            let near = gaps.iter().filter(|g| g.abs() < 0.012).count();
            assert!(deepest < 0.014, "{}: {:.1} mm inside", places[side], deepest * 1000.0);
            let joints = Arm::new(&body, side).unwrap().joints(&body, &Hand::new(&body, side).unwrap(), &mine);
            assert!(joints.beyond().is_empty(), "{}: no real arm does this: {:?}", places[side], joints.beyond());
            assert!(near * 8 > gaps.len(), "{}: only {near} of {} corners of the hand are near the cloth", places[side], gaps.len());
        }
    }
}

/// Something thin such as a mouth organ: the thumb presses from below and the forefinger from above, also with hands whose fingers
/// move two by two.
#[test]
fn thin_things_are_held_between_thumb_and_forefinger() {
    let half = Vec3::new(0.055, 0.013, 0.015);
    let thing = mote_model::primitive("box", half * 2.0, 1);
    let points: Vec<Vec3> = thing.vertices.iter().map(|v| v.position.into()).collect();
    let tri: Vec<[usize; 3]> = thing.indices.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
    for (fingers, flat) in [("true", false), ("\"few\"", false), ("true", true), ("\"few\"", true)] {
        let m = person(&format!(r#""outfit": "town", "fingers": {fingers}"#));
        let body = Body::new(&m).unwrap();
        let mut mine = rows(&m);
        let to = Mat4::from_translation(Vec3::new(0.0, 1.45, 0.32));
        for (side, s) in [(0, 1.0), (1, -1.0)] {
            let (hand, arm) = (Hand::new(&body, side).unwrap(), Arm::new(&body, side).unwrap());
            let (spot, patch, ends) = if flat { Spot::pinched(&[&thing], Vec3::new(0.024 * s, 0.0, 0.0), Vec3::new(0.0, 0.95, 0.3), Vec3::new(0.7 * s, 0.4, 0.6), Vec3::new(-0.6 * s, 0.8, 0.1)) }
                else { Spot::pinched(&[&thing], Vec3::new(0.045 * s, 0.0, 0.0), Vec3::Y, Vec3::new(s, 0.1, 0.5), Vec3::new(-0.25 * s, 1.0, -0.3)) }.unwrap();
            let grasp = hand.pinch(&patch, ends, 1.0, flat);
            arm.solve(&body, &hand, &mut mine, &Aim { at: hand.at(to * spot.frame, Vec3::X, &grasp, 1.0), grasp: Some(&grasp), weight: 1.0, last: None, leans: true }, &[]);
        }
        let (p, who, _) = skin(&m, &mine, Mat4::IDENTITY);
        let points: Vec<Vec3> = points.iter().map(|p| to.transform_point3(*p)).collect();
        for side in ["Left", "Right"] {
            for (finger, up) in [("Thumb", -1.0), (if fingers == "true" { "Index" } else { "Middle" }, 1.0)] {
                let (mut near, mut deep) = (f32::MAX, 0.0f32);
                for (p, _) in p.iter().zip(&who).filter(|(_, w)| w.starts_with(&format!("{side}{finger}"))) {
                    let own = to.inverse().transform_point3(*p);
                    let d = off(*p, &points, &tri);
                    if own.abs().cmplt(half).all() { deep = deep.max(d) } else if own.y * up > 0.0 { near = near.min(d) }
                }
                assert!(near < 0.006 && deep < 0.006, "fingers {fingers}, {side}{finger}: {:.1} mm off, {:.1} mm inside", near * 1000.0, deep * 1000.0);
            }
        }
    }
}

/// On its way to a thing a hand keeps its shape: halfway its fingers used to be metres long.
#[test]
fn fingers_keep_their_length_on_the_way() {
    let thing = mote_model::primitive("box", Vec3::new(0.11, 0.026, 0.03), 1);
    let m = person(r#""outfit": "town", "fingers": "few""#);
    let body = Body::new(&m).unwrap();
    let long = |rows: &[[f32; 4]]| {
        let (p, who, _) = skin(&m, rows, Mat4::IDENTITY);
        let own: Vec<Vec3> = p.iter().zip(&who).filter(|(_, w)| w.starts_with("Left") && ["Hand", "Thumb", "Middle", "Ring", "Little"].iter().any(|x| w.contains(x))).map(|(p, _)| *p).collect();
        own.iter().flat_map(|a| own.iter().map(|b| a.distance(*b))).fold(0.0, f32::max)
    };
    let usual = long(&rows(&m));
    for flat in [false, true] {
        let (hand, arm) = (Hand::new(&body, 0).unwrap(), Arm::new(&body, 0).unwrap());
        let (spot, patch, ends) = Spot::pinched(&[&thing], Vec3::new(0.03, 0.0, 0.0), Vec3::Y, Vec3::new(0.7, 0.4, 0.6), Vec3::new(-0.6, 0.8, 0.1)).unwrap();
        let grasp = hand.pinch(&patch, ends, 1.0, flat);
        for weight in [0.2, 0.5, 0.8, 1.0] {
            let mut mine = rows(&m);
            // Turned over before it begins, as in many moves.
            let to = Mat4::from_translation(Vec3::new(0.0, 1.45, 0.32));
            arm.solve(&body, &hand, &mut mine, &Aim { at: hand.at(to * spot.frame, Vec3::X, &grasp, 1.0), grasp: Some(&grasp), weight, last: None, leans: true }, &[]);
            assert!(long(&mine) < usual * 1.1, "{:.2} m instead of {usual:.2} m at {weight}", long(&mine));
        }
    }
}

/// Around a shaft every finger closes until it lies on it, however slanted the hand is.
#[test]
fn fingers_close_around_a_handle() {
    let m = person(r#""outfit": "town", "fingers": "few""#);
    let body = Body::new(&m).unwrap();
    for (r, slant) in [(0.014f32, 0.0f32), (0.018, 0.3), (0.018, -0.3)] {
        let p = |i: usize, z: f32| { let a = i as f32 / 12.0 * std::f32::consts::TAU; Vec3::new(a.sin() * r, a.cos() * r - r, z) };
        let shaft = (0..12).flat_map(|i| (-12..12).map(move |k| (i, k as f32 * 0.02))).flat_map(|(i, z)| [[p(i, z), p(i + 1, z), p(i, z + 0.02)], [p(i + 1, z), p(i + 1, z + 0.02), p(i, z + 0.02)]]).collect();
        let grasp = Hand::new(&body, 0).unwrap().lay(&mote_model::touch::Patch(shaft), Vec3::new(slant.cos(), 0.0, slant.sin()), 1.0, 0.0, true);
        let bent: Vec<f32> = grasp.bends.iter().skip(1).map(|b| b[0] + b[1] + b[2]).collect();
        assert!(bent.len() == 3 && bent.iter().all(|b| *b > 0.75), "{r} {slant}: {bent:?}");
    }
}
