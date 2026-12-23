//! Particles without stored state: where each one is follows from the emitter's properties and
//! the time alone, so rewinding, pausing and slow motion need nothing special.

use crate::interp::Emitted;
use mote_core::glam::{Mat4, Vec2, Vec3, Vec4};
use mote_core::value::parse_color;
use mote_core::Value;
use std::collections::VecDeque;

pub struct Emitter<'a> {
    pub emitting: bool,
    pub amount: i64,
    pub lifetime: f64,
    pub lifetime_randomness: f32,
    pub one_shot: bool,
    pub explosiveness: f64,
    pub shape: &'a str,
    pub extents: Vec3,
    pub direction: Vec3,
    /// 2D: everything stays in the plane.
    pub flat: bool,
    pub spread: f32,
    pub velocity: Vec2,
    pub gravity: Vec3,
    pub damping: f32,
    pub spin: Vec2,
    pub size: Vec2,
    pub scale_end: f32,
    pub start: f64,
    pub seed: u64,
}

pub struct Particle {
    pub position: Vec3,
    /// Radians.
    pub turn: f32,
    pub size: f32,
    pub scale: f32,
    /// 0 at birth, 1 at the end.
    pub age: f32,
}

/// Four numbers 0..1 from a particle's identity (PCG hash).
fn random(seed: u64, i: u64, cycle: i64) -> [[f32; 4]; 2] {
    let mut x = seed ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (cycle as u64).wrapping_mul(0xd1b5_4a32_d192_ed03);
    let mut next = || {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    [[next(), next(), next(), next()], [next(), next(), next(), next()]]
}

/// Call `out` for every living particle, oldest slots first. With a `history` particles are born
/// where the node was then and results are in world space, counted from `origin` as `current` is;
/// without one they are in local space.
pub fn emit(e: &Emitter, now: f64, history: Option<&VecDeque<Emitted>>, current: Mat4, origin: Vec3, mut out: impl FnMut(Particle)) {
    let life = e.lifetime.max(0.01);
    let mix = |v: Vec2, k: f32| v.x + (v.y - v.x) * k;
    let main = e.direction.normalize_or(if e.flat { Vec3::NEG_Y } else { Vec3::Y });
    let side = main.any_orthonormal_vector();
    let up = main.cross(side);
    for i in 0..e.amount.max(1) as u64 {
        let delay = i as f64 / e.amount.max(1) as f64 * life * (1.0 - e.explosiveness);
        let t = now - e.start - delay;
        if t < 0.0 {
            continue;
        }
        let cycle = (t / life).floor() as i64;
        if e.one_shot && cycle > 0 {
            continue;
        }
        let age = t - cycle as f64 * life;
        let [r, q] = random(e.seed, i, cycle);
        let own = life * (1.0 - (e.lifetime_randomness * r[0]) as f64);
        if age >= own {
            continue;
        }
        let birth = now - age;
        // The first record at or after the birth; before the records began, the node's present place.
        let record = history.and_then(|h| h.get(h.partition_point(|x| x.time < birth)));
        if !record.map_or(e.emitting, |x| x.emitting) {
            continue;
        }
        let place = record.map_or(current, |x| Mat4 { w_axis: x.xform.w_axis - origin.extend(0.0), ..x.xform });
        let offset = match e.shape {
            "point" => Vec3::ZERO,
            "circle" => (Vec2::from_angle(q[0] * std::f32::consts::TAU) * q[1].sqrt()).extend(0.0) * e.extents,
            "sphere" => {
                let (z, a) = (q[0] * 2.0 - 1.0, q[1] * std::f32::consts::TAU);
                let s = (1.0 - z * z).sqrt();
                Vec3::new(s * a.cos(), s * a.sin(), z) * q[2].cbrt() * e.extents
            }
            _ => Vec3::new(q[0] * 2.0 - 1.0, q[1] * 2.0 - 1.0, if e.flat { 0.0 } else { q[2] * 2.0 - 1.0 }) * e.extents,
        };
        let dir = if e.flat {
            Vec2::from_angle((r[1] * 2.0 - 1.0) * e.spread).rotate(main.truncate()).extend(0.0)
        } else {
            // Even over the cap of the sphere.
            let c = 1.0 - r[1] * (1.0 - e.spread.cos());
            let s = (1.0 - c * c).max(0.0).sqrt();
            let a = q[3] * std::f32::consts::TAU;
            main * c + (side * a.cos() + up * a.sin()) * s
        };
        let (mut p, mut v) = (offset, dir * mix(e.velocity, r[2]));
        if history.is_some() {
            p = place.transform_point3(p);
            let speed = v.length();
            v = place.transform_vector3(v).normalize_or_zero() * speed;
        }
        let t = age as f32;
        p += if e.damping > 1e-4 {
            let k = e.damping;
            let d = (1.0 - (-k * t).exp()) / k;
            v * d + e.gravity * (t - d) / k
        } else {
            v * t + e.gravity * (0.5 * t * t)
        };
        let k = (age / own) as f32;
        out(Particle { position: p, turn: (mix(e.spin, r[3]) * t).to_radians(), size: mix(e.size, q[2]), scale: (1.0 + (e.scale_end - 1.0) * k).max(0.0), age: k });
    }
}

/// Colors over life, checked and with white as fallback.
pub fn colors(v: &Value) -> Vec<Vec4> {
    let c: Vec<Vec4> = v.as_list().iter().filter_map(|c| match c {
        Value::Str(s) => parse_color(s),
        c => c.clone().coerce(mote_core::Ty::Color).ok().map(|c| c.as_vec4()),
    }).collect();
    if c.is_empty() { vec![Vec4::ONE] } else { c }
}

pub fn color_at(c: &[Vec4], age: f32) -> Vec4 {
    let t = age * (c.len() - 1) as f32;
    let i = (t as usize).min(c.len().saturating_sub(2));
    c[i].lerp(c[(i + 1).min(c.len() - 1)], t - i as f32)
}
