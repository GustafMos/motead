//! Hand weapons of no real maker: a pistol and a bolt-action rifle, in the plain shapes of the 1940s.
//!
//! The barrel points along +z, up is +y, and the origin lies where the palm closes around the grip.

use crate::glb::{Look, Scene};
use crate::maths::*;
use crate::mesh::*;
use crate::paint::lin;
use crate::Bad;
use serde::Deserialize;

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum What { Pistol, Rifle }

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Weapon {
    #[allow(dead_code)]
    kind: String,
    #[allow(dead_code)]
    seed: u32,
    what: What,
}

impl Default for Weapon {
    fn default() -> Weapon { Weapon { kind: String::new(), seed: 1, what: What::Pistol } }
}

/// A plate with this outline, seen from the side as (forward, up), its long edges cut off a little.
fn plate(outline: &[(f32, f32)], wide: f32) -> Mesh {
    let n = outline.len();
    let mid = outline.iter().fold((0.0, 0.0), |m, p| (m.0 + p.0 / n as f32, m.1 + p.1 / n as f32));
    let inner: Vec<(f32, f32)> = outline.iter().map(|p| {
        let (dz, dy) = (mid.0 - p.0, mid.1 - p.1);
        let k = (0.0025 / (dz * dz + dy * dy).sqrt()).min(0.3);
        (p.0 + dz * k, p.1 + dy * k)
    }).collect();
    let mut p = vec![];
    for (x, ring) in [(-0.5, &inner[..]), (-0.36, outline), (0.36, outline), (0.5, &inner[..])] {
        p.extend(ring.iter().map(|&(z, y)| vec3(x * wide, y, z)));
    }
    let mut f = vec![(0..n).collect::<Vec<_>>(), (3 * n..4 * n).rev().collect()];
    for r in 0..3 {
        for i in 0..n {
            let j = (i + 1) % n;
            f.push(vec![r * n + i, (r + 1) * n + i, (r + 1) * n + j, r * n + j]);
        }
    }
    Mesh::closed(&p, f, 35.0)
}

/// A round bar from `a` to `b`.
fn bar(a: Vec3, b: Vec3, r: f32) -> Mesh { pipe(&[a, b], r, 10) }

pub fn build(w: &Weapon) -> Result<Scene, Bad> {
    let mut s = Scene::default();
    let steel = s.look(Look { name: "steel", metal: 0.6, rough: 0.45, ..Look::default() });
    let wood = s.look(Look { name: "wood", rough: 0.7, ..Look::default() });
    let (blue, worn, nut) = (lin("#3a3c3e"), lin("#5e5f5e"), lin("#5a3a22"));
    let (mut iron, mut grip) = (Mesh::default(), Mesh::default());
    match w.what {
        What::Pistol => {
            // Frame with a raked grip, slide on top, guard, trigger, hammer and sights.
            iron.add(plate(&[(-0.022, 0.020), (0.118, 0.022), (0.118, 0.034), (-0.034, 0.034)], 0.022).color(blue));
            iron.add(plate(&[(-0.042, 0.035), (0.128, 0.035), (0.128, 0.057), (0.120, 0.062), (-0.036, 0.062), (-0.044, 0.054)], 0.025).color(blue * 1.15));
            iron.add(plate(&[(-0.030, 0.024), (0.020, 0.022), (0.000, -0.066), (-0.046, -0.062)], 0.020).color(blue));
            grip.add(plate(&[(-0.027, 0.012), (0.012, 0.010), (-0.004, -0.058), (-0.042, -0.055)], 0.031).color(nut));
            iron.add(bar(vec3(0.0, 0.047, 0.12), vec3(0.0, 0.047, 0.134), 0.007).color(worn));
            let guard: Vec<Vec3> = [(0.012, 0.004), (0.022, -0.010), (0.040, -0.013), (0.055, -0.004), (0.060, 0.020)].iter().map(|&(z, y)| vec3(0.0, y, z)).collect();
            iron.add(pipe(&guard, 0.003, 6).color(blue));
            iron.add(plate(&[(0.030, 0.022), (0.037, 0.022), (0.035, -0.003), (0.030, -0.002)], 0.006).color(worn));
            iron.add(plate(&[(-0.042, 0.050), (-0.036, 0.066), (-0.050, 0.068), (-0.054, 0.060)], 0.008).color(worn));
            iron.add(plate(&[(0.112, 0.061), (0.122, 0.061), (0.120, 0.067), (0.114, 0.067)], 0.003).color(blue));
            iron.add(plate(&[(-0.034, 0.061), (-0.026, 0.061), (-0.027, 0.067), (-0.034, 0.067)], 0.012).color(blue));
        }
        What::Rifle => {
            // One stock from butt to muzzle, barrel and receiver on it, bolt on the right, sling swivels.
            grip.add(plate(&[(-0.335, 0.010), (-0.040, 0.040), (0.020, 0.030), (0.120, 0.045), (0.560, 0.045), (0.560, 0.022), (0.130, 0.004), (0.030, 0.002), (-0.045, -0.020), (-0.330, -0.105)], 0.042).color(nut));
            iron.add(plate(&[(-0.336, 0.012), (-0.331, 0.012), (-0.326, -0.107), (-0.331, -0.107)], 0.044).color(worn));
            iron.add(bar(vec3(0.0, 0.058, 0.02), vec3(0.0, 0.058, 0.22), 0.015).color(blue));
            iron.add(bar(vec3(0.0, 0.058, 0.20), vec3(0.0, 0.058, 0.72), 0.0095).color(blue));
            iron.add(bar(vec3(0.0, 0.058, -0.02), vec3(0.0, 0.058, 0.03), 0.010).color(worn));
            iron.add(pipe(&[vec3(0.0, 0.058, 0.035), vec3(-0.028, 0.050, 0.035), vec3(-0.050, 0.036, 0.034)], 0.0045, 8).color(worn));
            iron.add(bar(vec3(-0.046, 0.040, 0.034), vec3(-0.060, 0.028, 0.034), 0.009).color(worn));
            let guard: Vec<Vec3> = [(-0.010, 0.000), (0.005, -0.020), (0.045, -0.024), (0.062, 0.004)].iter().map(|&(z, y)| vec3(0.0, y, z)).collect();
            iron.add(pipe(&guard, 0.0035, 6).color(blue));
            iron.add(plate(&[(0.022, 0.006), (0.030, 0.006), (0.030, -0.014), (0.025, -0.014)], 0.006).color(worn));
            for z in [0.36, 0.55] { iron.add(plate(&[(z - 0.008, 0.018), (z + 0.008, 0.018), (z + 0.008, 0.071), (z - 0.008, 0.071)], 0.045).color(blue)); }
            iron.add(plate(&[(0.235, 0.066), (0.275, 0.066), (0.270, 0.078), (0.240, 0.082)], 0.012).color(blue));
            iron.add(plate(&[(0.700, 0.066), (0.715, 0.066), (0.712, 0.082), (0.705, 0.082)], 0.003).color(blue));
        }
    }
    let root = s.node("weapon", None, Mat4::IDENTITY, None);
    let m = s.mesh("weapon", vec![(iron, steel), (grip, wood)]);
    s.node("body", Some(root), Mat4::IDENTITY, Some(m));
    Ok(s)
}
