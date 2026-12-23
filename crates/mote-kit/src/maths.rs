//! Numbers that come out the same on every system.

pub use glam::{Mat4, Quat, Vec2, Vec3, vec2, vec3};
pub use std::f32::consts::{PI, TAU};

pub fn sin(x: f32) -> f32 { libm::sinf(x) }
pub fn cos(x: f32) -> f32 { libm::cosf(x) }
pub fn powf(x: f32, y: f32) -> f32 { libm::powf(x, y) }
pub fn exp(x: f32) -> f32 { libm::expf(x) }

pub fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn hash(i: i32, j: i32, seed: u32) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B1) ^ (j as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ (x >> 12)).wrapping_mul(0x297A_2D39);
    ((x ^ (x >> 15)) >> 8) as f32 / (1 << 24) as f32
}

/// Random numbers from a seed (splitmix64).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u32, salt: u32) -> Rng { Rng((seed as u64) << 32 | salt as u64) }
    pub fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.unit() }
    /// Around zero, mostly within `s`.
    pub fn about(&mut self, s: f32) -> f32 { (self.unit() + self.unit() + self.unit() - 1.5) * 2.0 * s }
    pub fn below(&mut self, n: usize) -> usize { ((self.unit() * n as f32) as usize).min(n - 1) }
    pub fn chance(&mut self, p: f32) -> bool { self.unit() < p }
    pub fn turn(&mut self) -> Quat {
        let axis = vec3(self.about(1.0), self.about(1.0), self.about(1.0)).normalize_or(Vec3::Y);
        spin(axis, self.range(0.0, TAU))
    }
}

pub fn spin(axis: Vec3, angle: f32) -> Quat {
    let s = sin(angle * 0.5);
    Quat::from_xyzw(axis.x * s, axis.y * s, axis.z * s, cos(angle * 0.5))
}

/// Soft noise 0..1 over a plane. `cell` is the size of its largest lumps.
#[derive(Clone, Copy)]
pub struct Noise {
    pub cell: Vec2,
    pub seed: u32,
    pub octaves: u32,
    /// Lumps after which it repeats, 0 for never.
    pub wrap: i32,
}

impl Noise {
    pub fn new(cell: f32, seed: u32, octaves: u32) -> Noise { Noise { cell: vec2(cell, cell), seed, octaves, wrap: 0 } }
    pub fn long(x: f32, y: f32, seed: u32, octaves: u32) -> Noise { Noise { cell: vec2(x, y), seed, octaves, wrap: 0 } }
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let (mut u, mut v, mut amp, mut sum, mut total, mut wrap) = (x / self.cell.x, y / self.cell.y, 1.0, 0.0, 0.0, self.wrap);
        for o in 0..self.octaves {
            sum += amp * lump(u, v, self.seed.wrapping_mul(31).wrapping_add(o), wrap);
            total += amp;
            amp *= 0.5;
            (u, v, wrap) = (u * 2.0, v * 2.0, wrap * 2);
        }
        ((sum / total - 0.5) * 1.9 + 0.5).clamp(0.0, 1.0)
    }
}

fn lump(x: f32, y: f32, seed: u32, wrap: i32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (i, j, tx, ty) = (fx as i32, fy as i32, x - fx, y - fy);
    let w = |k: i32| if wrap > 0 { k.rem_euclid(wrap) } else { k };
    let h = |a, b| hash(w(i + a), w(j + b), seed);
    let s = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (sx, sy) = (s(tx), s(ty));
    let (a, b) = (h(0, 0) + (h(1, 0) - h(0, 0)) * sx, h(0, 1) + (h(1, 1) - h(0, 1)) * sx);
    a + (b - a) * sy
}
