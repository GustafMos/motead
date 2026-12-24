//! Horses, dogs, cats, farm and wild animals: one soft skin over a skeleton on four legs, painted and with its own moves.
//!
//! Stands on y = 0, looks along +z, left is +x. A body is a set of soft forms ([`form`]) with the measurements of
//! its species ([`shape`]); [`breeds`] says what differs from one animal to the next, [`coat`] paints it.

mod breeds;
mod coat;
mod form;
mod fur;
mod hair;
mod horns;
mod moves;
mod plans;
mod shape;
mod sheet;
mod skin;

use crate::glb::{Look, Scene, Skin as Bones};
use crate::maths::*;
use crate::mesh::{Mesh, Vertex};
use crate::paint::{Painted, rgb};
use crate::{Bad, within};
use coat::{Painter, Spot};
use form::{Part, Tint};
use serde::Deserialize;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use shape::{Pull, Shape, Species};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Animal {
    #[allow(dead_code)]
    kind: String,
    /// Chooses everything that is not given.
    seed: u32,
    species: Option<Species>,
    breed: Option<String>,
    age: Age,
    /// At the withers, in metres.
    height: Option<f32>,
    /// 1 = usual.
    girth: Option<f32>,
    coat: Option<String>,
    /// How far white rises on dogs and cats, 0 to 1.
    white: Option<f32>,
    /// One of the walking dead.
    dead: bool,
    /// 0 clean .. 1 filthy.
    dirt: f32,
    /// About how many triangles.
    triangles: usize,
    /// Pixels to each side of its picture.
    texture: usize,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Age { Young, Adult, Old }

impl Default for Animal {
    fn default() -> Animal { Animal { kind: String::new(), seed: 1, species: None, breed: None, age: Age::Adult, height: None, girth: None, coat: None, white: None, dead: false, dirt: 0.15, triangles: 8000, texture: 1024 } }
}

pub fn build(k: &Animal) -> Result<Scene, Bad> {
    within("dirt", k.dirt, 0.0, 1.0)?;
    within("triangles", k.triangles as f32, 300.0, 30000.0)?;
    if ![128, 256, 512, 1024, 2048].contains(&k.texture) { return Err(("texture", format!("`texture` is {}, but must be 128, 256, 512, 1024 or 2048", k.texture))) }
    if let Some(h) = k.height { within("height", h, 0.05, 2.5)? }
    if let Some(g) = k.girth { within("girth", g, 0.7, 1.5)? }
    if let Some(w) = k.white { within("white", w, 0.0, 1.0)? }
    let mut rng = Rng::new(k.seed, 401);
    let kind = breeds::choose(k, &mut rng)?;
    let horse = kind.of == Species::Horse;
    let mut s = shape::shape(kind.of, &kind.build);
    // Too few triangles for nostrils: only the eyes keep their hollow.
    if k.triangles < 2500 { s.body.holes.truncate(1) }
    let s = s;
    let scale = kind.tall / s.back;

    // Hair of a horse takes a fifth of the triangles.
    let hair = if horse { hair::hair(&s, k.seed, if k.age == Age::Young { 0.045 } else { 0.17 }, k.dead, k.triangles / 5) } else { hair::Hair::default() };
    // Leaves of fur, two triangles each; far away the outline is enough.
    let fur = kind.build.fur.clamp(0.0, 1.2);
    let leaves = if k.triangles < 1500 { 0 } else if horse { if kind.build.feather > 0.3 { k.triangles / 40 } else { 0 } } else { (k.triangles as f32 * (0.12 + 0.17 * fur.min(1.0))) as usize };
    let strands = if horse && k.triangles >= 1500 { k.triangles / 14 } else { 0 };
    let skin = skin::skin(&s, 0.0066, k.triangles.saturating_sub(hair.tris.len() + (leaves + strands) * 2 + 80).max(250));
    let mut leaves = fur::leaves(&s, &skin, k.seed, leaves, fur, horse, kind.coat.wool > 0.5);
    leaves.extend(fur::strands(&hair, k.seed, strands));
    if s.beard > 0.0 && k.triangles > 800 { leaves.extend(fur::beard(&s, k.seed, if k.triangles > 2000 { 60 } else { 16 })) }

    // The picture: skin above, below it the eye and a lock of hair.
    let keep = k.texture / 8;
    let fine: Vec<f32> = skin.tris.iter().map(|t| {
        let q = t.iter().map(|&i| skin.p[i as usize]).sum::<Vec3>() / 3.0;
        if matches!(s.body.parts(q)[0].0.part, Part::Head | Part::Jaw) && s.head.local(q).z > 0.03 { 1.9 } else { 1.0 }
    }).collect();
    let sheet = sheet::sheet(&skin.p, &skin.tris, k.texture, keep, &fine);
    let painter = Painter { species: kind.of, coat: &kind.coat, seed: k.seed, dead: k.dead, wounds: k.dead && k.age != Age::Young, dirt: k.dirt, gaunt: (kind.build.gaunt - 0.2).max(0.0), young: k.age == Age::Young, sleek: s.sleek, old: if k.age == Age::Old && !k.dead { 1.0 } else { 0.0 } };
    let size = k.texture;
    let leaf: Vec<AtomicU8> = (0..size * keep).map(|_| AtomicU8::new(255)).collect();
    let row = |y: usize| -> Vec<(Vec3, f32, f32)> {
        (0..size).map(|x| {
            if y >= size - keep {
                let (u, v) = ((x as f32 + 0.5) / keep as f32, (y - (size - keep)) as f32 / keep as f32 + 0.5 / keep as f32);
                if u < 1.0 { return (painter.eye((vec2(u, 1.0 - v) * 2.0 - 1.0) * 1.05), 0.0, 0.25) }
                let u = (u - 1.0) / 7.0;
                if u > 0.25 {
                    let u = (u - 0.25) / 0.75 * fur::KINDS as f32;
                    let (tone, there) = fur::tuft(u as usize, (u.fract() - 0.04) / 0.92, (v * 2.0 - 1.0) * 1.05);
                    leaf[y * size + x - size * (size - keep)].store((there * 255.0) as u8, Relaxed);
                    return (Vec3::splat(tone), tone * 0.002, 0.95);
                }
                let a = coat::cloud(vec3(u * 30.0, v * 6.0, 0.5), k.seed + 1);
                let c = kind.coat.mane.lerp(rgb("#4d483d"), if k.dead { 0.5 } else { 0.18 });
                return (c * hair::BRIGHT * (0.95 + 0.10 * a), a * 0.001, 0.95);
            }
            let Some((t, w)) = sheet.dots[y * size + x] else { return (kind.coat.base, 0.0, 0.8) };
            let t = skin.tris[t as usize].map(|i| i as usize);
            let mix = |v: &[Vec3]| v[t[0]] * w.x + v[t[1]] * w.y + v[t[2]] * w.z;
            let mut sum = (Vec3::ZERO, 0.0, 0.0);
            for (share, spot) in spots(&s, mix(&skin.p), mix(&skin.n).normalize_or(Vec3::Y)) {
                let (c, z, r) = painter.at(&spot);
                sum = (sum.0 + c * share, sum.1 + z * share, sum.2 + r * share);
            }
            sum
        }).collect()
    };
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let dots: Vec<(Vec3, f32, f32)> = if hands == 1 { (0..size).flat_map(row).collect() } else {
        let each = size.div_ceil(hands * 4);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let mut parts: Vec<(usize, Vec<_>)> = std::thread::scope(|on| {
            let work = || { let mut mine = vec![]; loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i * each >= size { return mine }
                mine.push((i, (i * each..((i + 1) * each).min(size)).flat_map(row).collect::<Vec<_>>()));
            } };
            (0..hands).map(|_| on.spawn(work)).collect::<Vec<_>>().into_iter().flat_map(|h| h.join().expect("painting does not fail")).collect()
        });
        parts.sort_by_key(|p| p.0);
        parts.into_iter().flat_map(|p| p.1).collect()
    };
    // What lies between the pieces takes the color next to it: from afar the picture is smaller, and they run together.
    let mut dots = dots;
    let mut full: Vec<bool> = (0..size * size).map(|i| i / size >= size - keep || sheet.dots[i].is_some()).collect();
    for _ in 0..size / 32 {
        let was = full.clone();
        for i in (0..size * (size - keep)).filter(|&i| !was[i]) {
            let (x, y) = (i % size, i / size);
            let near = [(x > 0, i.wrapping_sub(1)), (x + 1 < size, i + 1), (y > 0, i.wrapping_sub(size)), (y + 1 < size - keep, i + size)];
            if let Some(&(_, o)) = near.iter().find(|n| n.0 && was[n.1]) {
                dots[i] = dots[o];
                full[i] = true;
            }
        }
    }
    let paint = Painted { w: size, h: size, color: dots.iter().map(|d| d.0).collect(), height: dots.iter().map(|d| d.1).collect(), rough: dots.iter().map(|d| d.2).collect(), metal: 0.0, alpha: (!leaves.is_empty()).then(|| (0..size * size).map(|i| i.checked_sub(size * (size - keep)).map_or(1.0, |i| leaf[i].load(Relaxed) as f32 / 255.0)).collect()), per_metre: sheet.scale, wraps: false };

    let (mut mesh, mut joints, mut shares) = (Mesh::default(), vec![], vec![]);
    let mut colored = |p: Vec3, n: Vec3, uv: Vec2, c: Vec3, w: Pull| {
        mesh.v.push(Vertex { p: p * scale, n, uv, c });
        joints.push(w.0);
        shares.push(w.1);
    };
    for (t, uv) in skin.tris.iter().zip(&sheet.uv) {
        for (i, uv) in t.iter().zip(uv) { colored(skin.p[*i as usize], skin.n[*i as usize], *uv, Vec3::ONE, skin.pull[*i as usize]) }
    }
    let foot = 1.0 - keep as f32 / size as f32;
    let (low, high) = hair.p.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &p| (a.min(p), b.max(p)));
    for t in &hair.tris {
        for &i in t { let i = i as usize; colored(hair.p[i], hair.n[i], { let v = (hair.p[i] - low) / (high - low); vec2(0.14 + 0.13 * v.z + 0.04 * v.x, foot + 0.125 * (0.08 + 0.74 * v.y + 0.08 * v.x)) }, Vec3::splat((hair.tone[i] / hair::BRIGHT).min(1.0)), hair.pull[i]) }
    }
    for l in &leaves {
        // One color for the whole leaf: that of the coat around it, not of a single hair.
        let mut color = Vec3::ZERO;
        let over = (l.p[0] - l.p[1]) * 0.35;
        let down = (l.p[3] - l.p[0]) * 0.25;
        if l.mane { color = kind.coat.mane.lerp(rgb("#4d483d"), if k.dead { 0.5 } else { 0.18 }) }
        for o in [Vec3::ZERO, over, -over, down, -down] {
            if l.mane { break }
            for (share, mut spot) in spots(&s, l.at + o, l.n) {
                // It stands above the folds.
                spot.open = spot.open.max(0.8);
                color += painter.at(&spot).0 * share * 0.2;
            }
        }
        let color = crate::paint::linear(color * l.tone) * 1.5;
        let from = 0.125 + 0.875 * (0.25 + 0.75 * (l.kind as f32 + 0.04) / fur::KINDS as f32);
        let to = from + 0.875 * 0.75 * 0.92 / fur::KINDS as f32;
        let uv = [vec2(from, foot + 0.003), vec2(from, 0.997), vec2(to, 0.997), vec2(to, foot + 0.003)];
        for i in [0, 1, 2, 0, 2, 3] {
            // Tips catch more light.
            colored(l.p[i], l.n, uv[i], color * if i < 2 { 0.9 } else { 1.1 }, l.pull);
        }
    }
    let on_head: Pull = ([s.bone("Head"), 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
    // Horns take their color from the place where a horse has that of its mane.
    let round = if k.triangles >= 4000 { 7 } else { 4 };
    let mut rods: Vec<(horns::Rod, Pull)> = horns::horns(&s.head, kind.horns, kind.horn).into_iter().map(|r| (r, on_head)).collect();
    if s.claws && k.triangles >= 2500 {
        for (name, at) in [("LeftFrontToes", s.fore), ("LeftHindToes", s.hind)] {
            rods.extend(horns::claws(at, if name == "LeftFrontToes" { 1.0 } else { 0.65 }).into_iter().map(|r| (r, ([s.bone(name), 0, 0, 0], [1.0, 0.0, 0.0, 0.0]))));
        }
    }
    for (rod, pull) in rods {
        let every = if k.triangles >= 4000 { 1 } else { 3 };
        let line: Vec<(Vec3, f32)> = rod.line.iter().step_by(every).copied().collect();
        let uv = |i: usize| vec2(0.14 + 0.13 * i as f32 / line.len() as f32, foot + 0.06);
        let ring = |i: usize, a: usize| {
            let way = (line[(i + 1).min(line.len() - 1)].0 - line[i.max(1) - 1].0).normalize();
            let side = way.cross(s.head.ahead + s.head.up * 0.3).normalize();
            let a = TAU * (a % round) as f32 / round as f32;
            let n = side * cos(a) + way.cross(side) * sin(a);
            // Rings around it, and a pale tip.
            let t = i as f32 / (line.len() - 1) as f32;
            (line[i].0 + n * line[i].1, n, uv(i), Vec3::splat((0.52 + 0.10 * (i % 2) as f32 + 0.35 * t) / hair::BRIGHT * 1.2))
        };
        for i in 0..line.len() - 1 {
            for a in 0..round {
                let (q, r, u, v) = (ring(i, a), ring(i, a + 1), ring(i + 1, a + 1), ring(i + 1, a));
                for t in [[q, r, u], [q, u, v]] {
                    for x in [1.0f32, -1.0] {
                        let flip = vec3(x, 1.0, 1.0);
                        for p in if x > 0.0 { t } else { [t[0], t[2], t[1]] } { colored(p.0 * flip, p.1 * flip, p.2, p.3, if x > 0.0 { pull } else { (pull.0.map(|b| s.other(b)), pull.1) }) }
                    }
                }
            }
        }
    }
    if matches!(kind.of, Species::Cat | Species::Hare) && k.triangles >= 4000 {
        // Whiskers: five long hairs on each side, to be seen from both sides.
        let uv = vec2(0.125 + 0.875 * (0.25 + 0.75 * 0.35 / fur::KINDS as f32), foot + 0.0625);
        let long = 0.20 * if k.age == Age::Young { 0.8 } else { 1.0 };
        for i in 0..5 {
            let t = i as f32 / 4.0;
            let root = s.head.place(0.222 - 0.026 * (i % 2) as f32, -0.066 - 0.024 * t, 0.040);
            let way = (Vec3::X + s.head.up * (0.28 - 0.62 * t) + s.head.ahead * (0.16 - 0.14 * (i % 2) as f32)).normalize();
            let end = root + (way * long * (1.0 - 0.18 * (t - 0.4).abs()) - Vec3::Y * 0.022) * s.head.size;
            let half = way.cross(s.head.ahead).normalize() * 0.0022 * s.head.size;
            for x in [1.0f32, -1.0] {
                let flip = vec3(x, 1.0, 1.0);
                for t in [[root - half, root + half, end], [root + half, root - half, end]] {
                    for p in t { colored(p * flip, s.head.up, uv, Vec3::splat(0.75), on_head) }
                }
            }
        }
    }
    let sides = if k.triangles > 2000 { 10 } else { 6 };
    for x in [1.0f32, -1.0] {
        let g = s.eye.gaze;
        let up = (s.head.up - g * g.dot(s.head.up)).normalize();
        let right = up.cross(g);
        let dot = |ring: f32, i: usize| {
            let a = TAU * i as f32 / sides as f32;
            let (u, v) = (cos(a) * sin(ring), sin(a) * sin(ring));
            let n = right * u + up * v + g * cos(ring);
            let flip = vec3(x, 1.0, 1.0);
            // Both eyes have their light on the same side.
            let uv = vec2(if x > 0.0 { u } else { -u }, v) * 0.5 * 0.94 + 0.5;
            ((s.eye.at + n * s.eye.r * 0.985) * flip, n * flip, vec2(uv.x * 0.125, foot + 0.125 * (1.0 - uv.y)))
        };
        let rings = [0.0f32, 0.55, 1.1, 1.6];
        for r in 0..3 {
            for i in 0..sides {
                let (a, b, c, d) = (dot(rings[r], i), dot(rings[r + 1], i), dot(rings[r + 1], i + 1), dot(rings[r], i + 1));
                for t in [[a, b, c], [a, c, d]] {
                    if t[0].0.distance(t[2].0) < 1e-6 { continue }
                    let t = if x > 0.0 { t } else { [t[0], t[2], t[1]] };
                    for v in t { colored(v.0, v.1, v.2, Vec3::ONE, on_head) }
                }
            }
        }
    }

    let mut out = Scene::default();
    let look = out.look(Look { name: "coat", paint: Some(paint), rough: 1.0, ..Look::default() });
    let root = out.node("animal", None, Mat4::IDENTITY, None);
    let first = root + 1;
    for b in &s.bones {
        let from = b.parent.map_or(Vec3::ZERO, |p| s.bones[p].at);
        out.node(&b.name, Some(b.parent.map_or(root, |p| first + p)), Mat4::from_translation((b.at - from) * scale) * Mat4::from_quat(if b.name == "Jaw" { spin(Vec3::X, -s.open) } else { Quat::IDENTITY }), None);
    }
    let m = out.mesh("body", vec![(mesh, look)]);
    out.node("body", Some(root), Mat4::IDENTITY, Some(m));
    out.skin = Some(Bones { joints: (0..s.bones.len()).map(|i| first + i).collect(), binds: s.bones.iter().map(|b| Mat4::from_translation(-b.at * scale)).collect(), bones: joints, weights: shares, faces: vec![], also: vec![] });
    out.motions = moves::moves(&s, kind.of, k.age, k.dead, scale, first);
    Ok(out)
}

fn spots(s: &Shape, p: Vec3, n: Vec3) -> Vec<(f32, Spot)> {
    let q = vec3(p.x.abs(), p.y, p.z);
    let m = vec3(if p.x < 0.0 { -n.x } else { n.x }, n.y, n.z);
    let open = [0.018f32, 0.05, 0.12].iter().map(|&r| (s.body.d(q + m * r) / r).clamp(0.0, 1.0)).sum::<f32>() / 3.0;
    // How round the skin is here, over a hand's width and over a finger's: above 0 a ridge, below a hollow.
    let curve = if s.sleek {
        let a = m.cross(if m.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z }).normalize();
        let b = m.cross(a);
        // Measured from the skin itself: the triangles lie a little beside it.
        let on = q - m * s.body.d(q);
        [0.045f32, 0.018].map(|r| [a, -a, b, -b].iter().map(|&t| s.body.d(on + t * r)).sum::<f32>() / (4.0 * r))
    } else { [0.0; 2] };
    let head = s.head.local(q);
    let facing = m.dot(s.head.up);
    s.body.parts(p).into_iter().map(|(form, hit, share)| {
    let mouth = head.z > 0.12 && open < 0.55 && match form.part { Part::Jaw => facing > 0.45, Part::Head => facing < -0.6 && head.y < -0.03, _ => false };
    (share, Spot { p, n, part: form.part, tint: if form.tint == Tint::Nose && hit.d > 0.004 { Tint::Coat } else { form.tint }, t: hit.t, side: hit.side, head, open, curve, eye: q.distance(s.eye.at) / s.eye.r, mouth, back: s.back })
    }).collect()
}
