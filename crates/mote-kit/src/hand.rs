//! Hands, and the bare arm above them, as ordered tubes round their bones.
//!
//! A hand has a hundredth of a body's skin, so whatever makes a person simpler takes a hand apart first: fingers become
//! splinters. Here every finger is a chain of rings from the knuckle to the tip, measured on the body itself, so that it
//! keeps its length, its thickness and its light with any number of sides.

use crate::body::{Body, data};
use crate::maths::*;
use crate::near::shares;

pub struct Point {
    pub p: Vec3,
    pub n: Vec3,
    /// Where on the body it lies: a triangle and the shares of its corners.
    pub on: ([u32; 3], [f32; 3]),
    /// Of the palm: it stays where it is when a finger bends.
    pub root: bool,
    /// 1 over a joint of a finger, where the skin is redder.
    pub joint: f32,
}

/// How finely a hand is made.
#[derive(Clone, Copy, PartialEq)]
pub enum Detail {
    /// From afar: a thumb, and four fingers in one.
    Mitten,
    /// Five fingers with five sides each.
    Fingers,
    /// For pictures from close by.
    Close,
}

const FINGERS: [&str; 5] = ["Thumb", "Index", "Middle", "Ring", "Little"];

/// Both hands, each with its arm from `from` on: 1 at the elbow, 2 at the wrist. `keep` says which sides there are.
pub fn hands(body: &Body, skin: &[[u32; 3]], from: f32, detail: Detail, keep: [bool; 2]) -> (Vec<Point>, Vec<[u32; 3]>) {
    let (mut points, mut tris) = (vec![], vec![]);
    for (side, _) in ["Left", "Right"].into_iter().zip(keep).filter(|(_, k)| *k) { one(body, skin, from, detail, side, &mut points, &mut tris); }
    (points, tris)
}

/// One ring round a tube: its middle, the way along, and where it is measured and drawn.
/// It is drawn `back` behind that, `wide` times as wide and `lift` higher.
#[derive(Clone, Copy)]
struct Ring { at: Vec3, way: Vec3, back: f32, wide: f32, lift: f32, joint: f32, root: bool }

fn one(body: &Body, skin: &[[u32; 3]], from: f32, detail: Detail, side: &str, points: &mut Vec<Point>, tris: &mut Vec<[u32; 3]>) {
    let d = data();
    let head = |n: &str| body.head[d.bone(&format!("{side}{n}"))];
    let tail = |n: &str| body.tail[d.bone(&format!("{side}{n}"))];
    let names: Vec<&str> = d.bones().map(|b| b.0).collect();
    // How much a point belongs to the bones that `is` picks.
    let share = |i: u32, is: &dyn Fn(&str) -> bool| (0..4).filter(|&j| is(names[d.joints[i as usize][j] as usize])).map(|j| d.weights[i as usize][j]).sum::<f32>();
    let mine = |n: &str| n.starts_with(side);
    let of_finger = |n: &str, f: &str| mine(n) && n.contains(f) && !n.contains("Metacarpal");
    let belongs = |t: &&[u32; 3], much: f32, is: &dyn Fn(&str) -> bool| t.iter().all(|&i| share(i, is) > much);
    let arm: Vec<[u32; 3]> = skin.iter().filter(|t| belongs(t, 0.3, &|n| mine(n) && ["Arm", "Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|p| n.contains(p)))).copied().collect();
    let palm: Vec<[u32; 3]> = arm.iter().filter(|t| !belongs(t, 0.6, &|n| FINGERS.iter().any(|f| of_finger(n, f)))).copied().collect();
    let fingers = |of: &[&str]| -> Vec<[u32; 3]> { arm.iter().filter(|t| belongs(t, 0.35, &|n| of.iter().any(|f| of_finger(n, f)))).copied().collect() };

    let wrist = head("Hand");
    let knuckles = ["Index", "Middle", "Ring", "Little"].map(|f| head(&format!("{f}Proximal")));
    let mid = knuckles.iter().sum::<Vec3>() / 4.0;
    // Across the hand from the little finger to the index, and out of its back.
    let across = (knuckles[0] - knuckles[3]).normalize();
    let up = { let n = (mid - wrist).cross(across).normalize(); if side == "Left" { -n } else { n } };

    // The place where a ray from inside meets the skin; the last one where several fingers are taken for one.
    let hit = |of: &[[u32; 3]], o: Vec3, way: Vec3, outer: bool| -> Option<(f32, [u32; 3])> {
        let mut best: Option<(f32, [u32; 3])> = None;
        for t in of {
            let [a, b, c] = t.map(|i| body.p[i as usize]);
            let (e, f) = (b - a, c - a);
            let h = way.cross(f);
            let k = e.dot(h);
            if k.abs() < 1e-12 { continue }
            let s = o - a;
            let u = s.dot(h) / k;
            let q = s.cross(e);
            let v = way.dot(q) / k;
            let far = f.dot(q) / k;
            if u < -1e-4 || v < -1e-4 || u + v > 1.0001 || far < 1e-4 { continue }
            if best.is_none_or(|b| (far < b.0) != outer) { best = Some((far, *t)); }
        }
        best
    };
    let mut tube = |of: &[[u32; 3]], rings: &[Ring], sides: usize, flat: f32, tip: Vec3| {
        let first = points.len() as u32;
        // A few sides cut the corners of what is round.
        let full = 1.0 + 0.55 * (1.0 / cos(PI / sides as f32) - 1.0);
        for r in rings {
            let x = (across - r.way * across.dot(r.way)).normalize();
            let y = { let y = r.way.cross(x); if y.dot(up) < 0.0 { -y } else { y } };
            let ways: Vec<Vec3> = (0..sides).map(|k| { let a = (k as f32 / sides as f32 + 0.25) * TAU; (x * cos(a) * flat + y * sin(a)).normalize() }).collect();
            // Its bone does not run through the middle of a finger: the first look finds the middle, the second measures.
            let mut at = r.at;
            for _ in 0..2 {
                let met: Vec<Vec3> = ways.iter().filter_map(|w| hit(of, at, *w, flat > 2.0).map(|h| at + *w * h.0)).collect();
                if met.len() * 2 >= sides { at = met.iter().sum::<Vec3>() / met.len() as f32; }
            }
            let met: Vec<Option<(f32, [u32; 3])>> = ways.iter().map(|w| hit(of, at, *w, flat > 2.0)).collect();
            let some: Vec<f32> = met.iter().flatten().map(|h| h.0).collect();
            let usual = some.iter().sum::<f32>() / some.len().max(1) as f32;
            for (k, (w, h)) in ways.iter().zip(&met).enumerate() {
                let far = h.map_or(usual, |h| h.0.min(usual * 2.2));
                // Where the skin is open, between two fingers, it goes with what is beside it.
                let beside = || (1..sides).flat_map(|o| [met[(k + o) % sides], met[(k + sides - o) % sides]]).flatten().next();
                let Some(t) = h.or_else(beside).map(|h| h.1).or(of.first().copied()) else { continue };
                let p = at + *w * far;
                let s = shares(p, t.map(|i| body.p[i as usize]));
                let n = if h.is_some() { (0..3).map(|i| body.n[t[i] as usize] * s[i]).sum::<Vec3>().normalize_or(*w) } else { *w };
                points.push(Point { p: at + *w * far * full * r.wide - r.way * r.back + y * r.lift, n, on: (t, s), root: r.root, joint: r.joint });
            }
        }
        let m = sides as u32;
        let facing = |points: &[Point], t: [u32; 3]| {
            let [a, b, c] = t.map(|i| &points[i as usize]);
            if (b.p - a.p).cross(c.p - a.p).dot(a.n + b.n + c.n) >= 0.0 { t } else { [t[0], t[2], t[1]] }
        };
        // Which way round is the same for the whole tube, so no single triangle can be turned.
        let mut all = vec![];
        for r in 0..rings.len() as u32 - 1 {
            for k in 0..m {
                let v = |r: u32, k: u32| first + r * m + k % m;
                all.push([v(r, k), v(r + 1, k), v(r + 1, k + 1)]);
                all.push([v(r, k), v(r + 1, k + 1), v(r, k + 1)]);
            }
        }
        let last = first + (rings.len() as u32 - 1) * m;
        let end = points.len() as u32;
        let on = points[last as usize].on;
        points.push(Point { p: tip, n: rings[rings.len() - 1].way, on, root: false, joint: 0.0 });
        all.extend((0..m).map(|k| [last + k, end, last + (k + 1) % m]));
        let turned = all.iter().filter(|t| facing(points, **t) != **t).count() * 2 > all.len();
        tris.extend(all.into_iter().map(|t| if turned { [t[0], t[2], t[1]] } else { t }));
    };

    // The arm and the palm, a little past the knuckles.
    let (shoulder, elbow) = (head("UpperArm"), head("LowerArm"));
    let on_arm = |s: f32| if s <= 1.0 { shoulder.lerp(elbow, s) } else if s <= 2.0 { elbow.lerp(wrist, s - 1.0) } else { wrist.lerp(mid, s - 2.0) };
    let steps: &[f32] = match detail {
        Detail::Mitten => &[1.0, 1.95, 2.82],
        Detail::Fingers => &[0.8, 1.0, 1.2, 1.55, 1.95, 2.35, 2.74],
        Detail::Close => &[0.6, 0.75, 0.9, 1.0, 1.1, 1.25, 1.45, 1.65, 1.82, 1.94, 2.05, 2.2, 2.4, 2.6, 2.74],
    };
    let mut at: Vec<f32> = vec![from];
    at.extend(steps.iter().filter(|s| **s > from + 0.05));
    let mut rings: Vec<Ring> = at.iter().map(|&s| Ring { at: on_arm(s), way: { let e = 0.12; (on_arm((s + e).min(3.0)) - on_arm(s - e)).normalize() }, back: 0.0, wide: 1.0, lift: 0.0, joint: 0.0, root: s > 2.15 }).collect();
    // It rounds off where the fingers come out of it.
    let reach = mid.distance(wrist);
    let last = rings.len() - 1;
    rings.push(Ring { back: -0.17 * reach, wide: 0.86, ..rings[last] });
    tube(&palm, &rings, match detail { Detail::Mitten => 6, Detail::Fingers => 8, Detail::Close => 16 }, 1.6, mid + (mid - wrist) * 0.03);

    let mut finger = |of: &[&str]| {
        let skin = fingers(of);
        if skin.is_empty() { return }
        // Four at once go along the middle between their bones.
        let mean = |part: &str| of.iter().map(|f| head(&format!("{f}{part}"))).sum::<Vec3>() / of.len() as f32;
        let thumb = of[0] == "Thumb";
        let end = of.iter().map(|f| tail(&format!("{f}Distal"))).sum::<Vec3>() / of.len() as f32;
        let line = if thumb { let (a, b) = (mean("Proximal"), mean("Distal")); vec![a, b, end] } else { vec![mean("Proximal"), mean("Intermediate"), mean("Distal"), end] };
        let parts = line.len() - 1;
        let on = |s: f32| { let i = (s.max(0.0) as usize).min(parts - 1); line[i].lerp(line[i + 1], s - i as f32) };
        // From the knuckle, 0, over the joints 1 and 2 to the end.
        let steps: Vec<f32> = match detail {
            Detail::Close => (0..parts * 4).map(|i| 0.3 + i as f32 / 4.0).filter(|s| *s < parts as f32 - 0.4).chain([parts as f32 - 0.35, parts as f32 - 0.12]).collect(),
            Detail::Fingers => (1..parts).map(|i| i as f32).chain([parts as f32 - 0.28]).collect(),
            Detail::Mitten => vec![1.0, parts as f32 - 0.35],
        };
        let way = |s: f32| (on((s + 0.3).min(parts as f32)) - on((s - 0.3).max(0.0))).normalize();
        let long = line[0].distance(line[1]);
        // The knuckle: buried in the palm, then where the finger comes out of it, as wide as a little further on.
        let mut rings = vec![Ring { at: on(0.35), way: way(0.0), back: long * 0.85, wide: 0.95, lift: 0.0, joint: 0.0, root: true }];
        if !(thumb && detail == Detail::Mitten) { rings.push(Ring { at: on(0.35), way: way(0.1), back: long * 0.30, wide: 1.16, lift: if thumb { 0.0 } else { long * 0.035 }, joint: 0.6, root: false }); }
        rings.extend(steps.iter().map(|&s| Ring { at: on(s), way: way(s), back: 0.0, wide: 1.0, lift: 0.0, joint: if s < parts as f32 - 0.5 { (1.0 - (s - s.round()).abs() * 3.0).max(0.0) } else { 0.0 }, root: false }));
        let last = way(parts as f32);
        let tip = on(parts as f32 - 0.35);
        let tip = tip + last * hit(&skin, tip, last, true).map_or(long * 0.2, |h| h.0.min(long));
        tube(&skin, &rings, match detail { Detail::Close => 9, Detail::Fingers => 5, Detail::Mitten => if thumb { 3 } else { 5 } }, if of.len() > 1 { 2.5 } else { 1.0 }, tip);
    };
    if detail == Detail::Mitten { finger(&FINGERS[..1]); finger(&FINGERS[1..]); } else { for f in FINGERS { finger(&[f]); } }
}
