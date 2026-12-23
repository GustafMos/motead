//! Heaps of brick, plaster and timber.

use crate::glb::Scene;
use crate::maths::*;
use crate::mesh::*;
use crate::paint::{is_color, lin};
use crate::surface::Surfaces;
use crate::{Bad, within};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rubble {
    #[allow(dead_code)]
    kind: String,
    seed: u32,
    radius: f32,
    height: f32,
    /// How many pieces, 1 = as usual.
    density: f32,
    timber: bool,
    plaster: String,
}

impl Default for Rubble {
    fn default() -> Rubble { Rubble { kind: String::new(), seed: 1, radius: 2.5, height: 0.9, density: 1.0, timber: true, plaster: "#b7ab94".into() } }
}

pub fn build(r: &Rubble) -> Result<Scene, Bad> {
    within("radius", r.radius, 0.3, 20.0)?;
    within("height", r.height, 0.05, 8.0)?;
    within("density", r.density, 0.1, 3.0)?;
    is_color("plaster", &r.plaster)?;
    let mut s = Scene::default();
    let root = s.node("rubble", None, Mat4::IDENTITY, None);
    heap(&mut s, &mut Surfaces::default(), root, Vec3::ZERO, r, &|_| true);
    Ok(s)
}

pub fn small(seed: u32, radius: f32, height: f32, plaster: &str) -> Rubble { Rubble { seed, radius, height, plaster: plaster.into(), ..Rubble::default() } }

/// `free`: whether a piece may lie at this place.
pub fn heap(s: &mut Scene, f: &mut Surfaces, parent: usize, at: Vec3, r: &Rubble, free: &dyn Fn(Vec3) -> bool) {
    let mut rng = Rng::new(r.seed, 900);
    let lumps = Noise::new(r.radius * 0.6, r.seed + 7, 3);
    let hill = |x: f32, z: f32| {
        let d = (x * x + z * z).sqrt() / r.radius;
        r.height * powf((1.0 - d).max(0.0), 1.3) * (0.55 + 0.8 * lumps.at(x + 50.0, z + 50.0))
    };
    // The dust and earth underneath.
    let (rings, sides) = (7, 20);
    let mut p = vec![vec3(0.0, hill(0.0, 0.0) * 0.9, 0.0)];
    for i in 1..=rings {
        for k in 0..sides {
            let (a, d) = (TAU * k as f32 / sides as f32, r.radius * i as f32 / rings as f32);
            let (x, z) = (d * cos(a), -d * sin(a));
            p.push(vec3(x, hill(x, z) * 0.9 - if i == rings { 0.05 } else { 0.0 }, z));
        }
    }
    let ring = |i: usize, k: usize| 1 + (i - 1) * sides + k % sides;
    let mut q: Vec<Vec<usize>> = (0..sides).map(|k| vec![0, ring(1, k), ring(1, k + 1)]).collect();
    for i in 1..rings {
        q.extend((0..sides).map(|k| vec![ring(i, k), ring(i + 1, k), ring(i + 1, k + 1), ring(i, k + 1)]));
    }
    let stone = f.get(s, "stone");
    let base = s.mesh("heap", vec![(Mesh::new(&p, &q, 80.0).color(lin("#75654f")), stone)]);
    s.node("heap", Some(parent), Mat4::from_translation(at), Some(base));

    let area = PI * r.radius * r.radius;
    let clay = f.get(s, "clay");
    let wood = f.get(s, "wood");
    let put = |s: &mut Scene, name: &str, mesh, spread: f32, lift: f32, turn: Quat, rng: &mut Rng| {
        let (a, d) = (rng.range(0.0, TAU), powf(rng.unit(), 0.6) * r.radius * spread);
        let (x, z) = (d * cos(a), d * sin(a));
        let place = at + vec3(x, hill(x, z) + lift, z);
        if free(place) {
            s.node(name, Some(parent), Mat4::from_rotation_translation(turn, place), Some(mesh));
        }
    };
    for i in 0..(area * 16.0 * r.density) as usize {
        let k = i % 4;
        let tone = ["#94583f", "#a5674a", "#7d4a38", "#b08263"][k];
        let broken = k == 3;
        let m = s.shared(&format!("brick-{k}"), clay, || block(if broken { 0.13 } else { 0.25 }, 0.065, 0.12, 0.008, k as u32).color(lin(tone)));
        // Far from the middle they lie flat.
        let t = rng.turn();
        put(s, "brick", m, 1.25, 0.03, t, &mut rng);
    }
    let plaster = lin(&r.plaster);
    for i in 0..(area * 5.0 * r.density) as usize {
        let k = i % 5;
        let m = s.shared(&format!("lump-{k}"), stone, || {
            let size = 0.13 + 0.06 * k as f32;
            block(size * 1.4, size * 0.4, size, size * 0.17, 20 + k as u32).color(plaster * (0.55 + 0.12 * k as f32))
        });
        let t = spin(Vec3::Y, rng.range(0.0, TAU)) * spin(Vec3::X, rng.about(0.6)) * spin(Vec3::Z, rng.about(0.6));
        put(s, "lump", m, 1.0, 0.02, t, &mut rng);
    }
    if r.timber {
        for i in 0..(area * 0.4 * r.density).ceil() as usize {
            let k = i % 3;
            let half = 0.5 + 0.35 * k as f32;
            let m = s.shared(&format!("timber-{k}"), wood, || beam(vec3(-half, 0.0, 0.0), vec3(half, 0.0, 0.0), 0.12, 0.14).color(lin("#5f4a35")));
            let t = spin(Vec3::Y, rng.range(0.0, TAU)) * spin(Vec3::Z, rng.range(0.05, 0.5));
            put(s, "timber", m, 0.7, 0.12, t, &mut rng);
        }
    }
}
