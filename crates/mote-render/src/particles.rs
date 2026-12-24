//! Particles without stored state: where each one is follows from the emitter's properties and
//! the time alone, so rewinding, pausing and slow motion need nothing special.

use crate::interp::Emitted;
use mote_core::glam::{Mat4, Quat, Vec2, Vec3, Vec4};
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
    pub scale_curve: f32,
    pub outward: f32,
    pub random_turn: bool,
    /// Normal of a floor through the node, and the speed that a bounce leaves.
    pub floor: Option<(Vec3, f32)>,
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
    pub velocity: Vec3,
    /// 0..1, its own for life.
    pub luck: f32,
}

/// Two times four numbers 0..1 from a particle's identity (PCG hash).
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

/// Somewhere in an area with this half size.
fn start(shape: &str, extents: Vec3, flat: bool, q: [f32; 4]) -> Vec3 {
    use std::f32::consts::TAU;
    extents * match shape {
        "point" => Vec3::ZERO,
        "circle" => (Vec2::from_angle(q[0] * TAU) * q[1].sqrt()).extend(0.0),
        "ring" => {
            let a = Vec2::from_angle(q[0] * TAU);
            Vec3::new(a.x, q[1] * 2.0 - 1.0, a.y)
        }
        "sphere" => {
            let (z, a) = (q[0] * 2.0 - 1.0, q[1] * TAU);
            let s = (1.0 - z * z).sqrt();
            Vec3::new(s * a.cos(), s * a.sin(), z) * q[2].cbrt()
        }
        _ => Vec3::new(q[0] * 2.0 - 1.0, q[1] * 2.0 - 1.0, if flat { 0.0 } else { q[2] * 2.0 - 1.0 }),
    }
}

/// A direction at most `spread` away from the main one, even over the cap of the sphere.
fn within(main: Vec3, spread: f32, a: f32, b: f32) -> Vec3 {
    let side = main.any_orthonormal_vector();
    let c = 1.0 - a * (1.0 - spread.cos());
    let s = (1.0 - c * c).max(0.0).sqrt();
    let (sin, cos) = (b * std::f32::consts::TAU).sin_cos();
    main * c + (side * cos + main.cross(side) * sin) * s
}

/// Place and speed after `t` seconds of falling and bouncing on a plane through 0. Each bounce keeps `bounce` of the speed
/// upwards and somewhat more of that along the floor; when little is left it lies still.
fn hop(mut p: Vec3, mut v: Vec3, gravity: Vec3, up: Vec3, bounce: f32, mut t: f32) -> (Vec3, Vec3) {
    let up = up.normalize_or(Vec3::Y);
    let pull = -gravity.dot(up);
    if pull <= 1e-4 {
        return (p + v * t + gravity * (0.5 * t * t), v + gravity * t);
    }
    p -= up * p.dot(up).min(0.0);
    for _ in 0..8 {
        let (h, rise) = (p.dot(up).max(0.0), v.dot(up));
        let lands = (rise + (rise * rise + 2.0 * pull * h).sqrt()) / pull;
        if t < lands {
            return (p + v * t + gravity * (0.5 * t * t), v + gravity * t);
        }
        t -= lands;
        p += v * lands + gravity * (0.5 * lands * lands);
        p -= up * p.dot(up);
        v += gravity * lands;
        let falls = -v.dot(up);
        let along = v + up * falls;
        if falls * bounce < 0.35 {
            break;
        }
        v = along * (0.35 + 0.5 * bounce) + up * falls * bounce;
    }
    (p, Vec3::ZERO)
}

/// What a `Debris3D` throws.
pub struct Throw {
    pub amount: u32,
    pub seed: u64,
    pub extents: Vec3,
    pub direction: Vec3,
    pub spread: f32,
    pub outward: f32,
    pub velocity: Vec2,
    pub delay: f32,
    pub gravity: f32,
    pub spin: Vec2,
    pub scale: Vec2,
    pub unevenness: f32,
    pub bounce: f32,
    pub floor: Vec3,
    pub height: f32,
    /// Half of the thinnest side of the mesh: how high its middle is when it lies there.
    pub thick: f32,
}

/// One piece after some seconds: where it is, 0..1 to choose its color by, and whether it lies still.
pub fn piece(e: &Throw, i: u32, now: f32) -> Option<(Mat4, f32, bool)> {
    let ([r, q], [s, w]) = (random(e.seed, i as u64, 0), random(e.seed, i as u64, 1));
    let t = now - e.delay * s[0];
    if t < 0.0 {
        return None;
    }
    let mix = |v: Vec2, k: f32| v.x + (v.y - v.x) * k;
    let at = start("box", e.extents, false, q);
    let mut dir = within(e.direction.normalize_or(Vec3::Y), e.spread, r[1], q[3]);
    if e.outward > 0.0 {
        dir = dir.lerp((at / e.extents.max(Vec3::splat(1e-4))).normalize_or(dir), e.outward).normalize_or(dir);
    }
    let up = e.floor.normalize_or(Vec3::Y);
    let size = mix(e.scale, r[3]) * (Vec3::ONE + (Vec3::new(s[1], s[2], s[3]) * 2.0 - 1.0) * e.unevenness);
    let lies = up * e.thick * size.min_element();
    let v = dir * mix(e.velocity, r[2]);
    let g = Vec3::NEG_Y * e.gravity;
    let (p, _) = hop(at + Vec3::Y * e.height - lies, v, g, up, e.bounce, t);
    // It lies still after about as long as it takes to lose its speed; the spin runs out at that moment.
    let rise = v.dot(up).max(0.0);
    let fall = (rise * rise + 2.0 * e.gravity * (at.dot(up) + e.height).max(0.0)).sqrt();
    let rest = (rise + fall) / e.gravity * 1.02 + 2.0 * fall * e.bounce / e.gravity / (1.0 - e.bounce).max(0.1);
    let left = (rest - t).max(0.0);
    let axis = within(Vec3::Y, std::f32::consts::PI, w[0], w[1]);
    let flat = Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(w[2] * std::f32::consts::TAU) * Quat::from_rotation_x((w[3] - 0.5) * 0.5);
    let turn = Quat::from_axis_angle(axis, mix(e.spin, s[1]).to_radians() * left) * flat;
    let still = left == 0.0 && hop(at + Vec3::Y * e.height - lies, v, g, up, e.bounce, t + 0.05).0.distance_squared(p) < 1e-8;
    Some((Mat4::from_scale_rotation_translation(size, turn, p + lies), w[1], still))
}

/// Whether the way from `from` along the whole of `way` touches the box. Starting inside counts.
pub fn meets(from: Vec3, way: Vec3, middle: Vec3, half: Vec3) -> bool {
    let (mut near, mut far) = (0f32, 1f32);
    for i in 0..3 {
        let (at, by) = (from[i] - middle[i], way[i]);
        if by.abs() < 1e-6 {
            if at.abs() > half[i] {
                return false;
            }
            continue;
        }
        let (a, b) = ((-half[i] - at) / by, (half[i] - at) / by);
        (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
    }
    near <= far
}

/// Call `out` for every living particle, oldest slots first. With a `history` particles are born
/// where the node was then and results are in world space, counted from `origin` as `current` is;
/// without one they are in local space.
pub fn emit(e: &Emitter, now: f64, history: Option<&VecDeque<Emitted>>, current: Mat4, origin: Vec3, mut out: impl FnMut(Particle)) {
    let life = e.lifetime.max(0.01);
    let mix = |v: Vec2, k: f32| v.x + (v.y - v.x) * k;
    let main = e.direction.normalize_or(if e.flat { Vec3::NEG_Y } else { Vec3::Y });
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
        let offset = start(e.shape, e.extents, e.flat, q);
        let mut dir = if e.flat {
            Vec2::from_angle((r[1] * 2.0 - 1.0) * e.spread).rotate(main.truncate()).extend(0.0)
        } else {
            within(main, e.spread, r[1], q[3])
        };
        if e.outward > 0.0 {
            dir = dir.lerp((offset / e.extents.max(Vec3::splat(1e-4))).normalize_or(dir), e.outward).normalize_or(dir);
        }
        let (mut p, mut v) = (offset, dir * mix(e.velocity, r[2]));
        if history.is_some() {
            p = place.transform_point3(p);
            let speed = v.length();
            v = place.transform_vector3(v).normalize_or_zero() * speed;
        }
        let t = age as f32;
        if let Some((up, bounce)) = e.floor {
            let ground = if history.is_some() { place.w_axis.truncate() } else { Vec3::ZERO };
            (p, v) = hop(p - ground, v, e.gravity, up, bounce, t);
            p += ground;
        } else if e.damping > 1e-4 {
            let k = e.damping;
            let (left, d) = ((-k * t).exp(), (1.0 - (-k * t).exp()) / k);
            p += v * d + e.gravity * (t - d) / k;
            v = v * left + e.gravity * d;
        } else {
            p += v * t + e.gravity * (0.5 * t * t);
            v += e.gravity * t;
        }
        let k = (age / own) as f32;
        let first = if e.random_turn { q[3] * 360.0 } else { 0.0 };
        let grown = if e.scale_curve == 1.0 { k } else { k.powf(e.scale_curve) };
        out(Particle { position: p, turn: (first + mix(e.spin, r[3]) * t).to_radians(), size: mix(e.size, q[2]), scale: (1.0 + (e.scale_end - 1.0) * grown).max(0.0), age: k, velocity: v, luck: (r[3] * 7.0 + q[1]).fract() });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_looked_into_are_met_from_inside_and_from_before_them() {
        let (middle, half) = (Vec3::new(10.0, 0.0, 0.0), Vec3::ONE);
        let meets = |x: f32, y: f32, way: Vec3| super::meets(Vec3::new(x, y, 0.0), way, middle, half);
        assert!(meets(0.0, 0.0, Vec3::X * 100.0), "in front of it");
        assert!(meets(10.0, 0.5, Vec3::X * 100.0), "inside");
        assert!(!meets(12.0, 0.0, Vec3::X * 100.0), "behind it");
        assert!(!meets(0.0, 3.0, Vec3::X * 100.0), "beside it");
    }

    #[test]
    fn pieces_come_to_rest_on_the_floor() {
        let floor = Vec3::new(0.3, 1.0, 0.0).normalize();
        let e = Throw { amount: 60, seed: 5, extents: Vec3::splat(0.5), direction: Vec3::Y, spread: 1.0, outward: 0.3, velocity: Vec2::new(3.0, 12.0), delay: 0.2, gravity: 9.8, spin: Vec2::new(90.0, 700.0), scale: Vec2::new(0.5, 1.2), unevenness: 0.3, bounce: 0.3, floor, height: 1.0, thick: 0.1 };
        for i in 0..60 {
            let mut last: Option<Vec3> = None;
            for t in 0..600 {
                let Some((m, _, _)) = piece(&e, i, t as f32 / 60.0) else { continue };
                let p = m.w_axis.truncate();
                assert!(p.dot(floor) > 0.0, "piece {i} is under the floor after {t} ticks");
                assert!(last.is_none_or(|l| l.distance(p) < 0.5), "piece {i} jumps");
                last = Some(p);
            }
            let (a, b) = (piece(&e, i, 9.0).unwrap(), piece(&e, i, 900.0).unwrap());
            assert!(a.2 && a.0 == b.0, "piece {i} still moves");
        }
    }
}
