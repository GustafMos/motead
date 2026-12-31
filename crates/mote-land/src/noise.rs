//! Random numbers and smooth noise that depend only on a seed and a place.

/// Scrambles three numbers into one.
pub fn hash(seed: u64, x: i64, z: i64) -> u64 {
    let mut h = seed ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (z as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f).rotate_left(31);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// A short run of random numbers.
#[derive(Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64, x: i64, z: i64) -> Rng {
        Rng(hash(seed, x, z))
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        hash(self.0, 0, 0)
    }
    /// 0 up to but not 1.
    pub fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    /// An index, more often where the weight is larger.
    pub fn weighted(&mut self, weights: impl Iterator<Item = f32> + Clone) -> usize {
        let mut at = self.f() * weights.clone().sum::<f32>();
        let mut last = 0;
        for (i, w) in weights.enumerate() {
            last = i;
            at -= w;
            if at < 0.0 {
                break;
            }
        }
        last
    }
}

/// Gradient noise, about -1 to 1, one bump per unit.
pub fn noise(seed: u64, x: f64, z: f64) -> f32 {
    let (fx, fz) = (x.floor(), z.floor());
    let (ix, iz) = (fx as i64, fz as i64);
    let (u, v) = ((x - fx) as f32, (z - fz) as f32);
    let corner = |dx: i64, dz: i64| {
        const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let (a, b) = (u - dx as f32, v - dz as f32);
        match hash(seed, ix + dx, iz + dz) >> 61 {
            0 => a,
            1 => -a,
            2 => b,
            3 => -b,
            4 => (a + b) * DIAGONAL,
            5 => (a - b) * DIAGONAL,
            6 => (b - a) * DIAGONAL,
            _ => -(a + b) * DIAGONAL,
        }
    };
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (s, t) = (fade(u), fade(v));
    let (a, b) = (corner(0, 0), corner(1, 0));
    let (c, d) = (corner(0, 1), corner(1, 1));
    let (top, low) = (a + (b - a) * s, c + (d - c) * s);
    (top + (low - top) * t) * 1.55
}

/// Several sizes of noise added up; `size` is that of the largest bumps in metres.
pub fn fbm(seed: u64, x: f64, z: f64, size: f64, octaves: u32) -> f32 {
    let (mut sum, mut weight, mut total, mut f) = (0.0, 1.0, 0.0, 1.0 / size);
    for i in 0..octaves {
        sum += noise(seed.wrapping_add(i as u64 * 7919), x * f, z * f) * weight;
        total += weight;
        weight *= 0.5;
        // Not exactly 2, so that the grids of the sizes do not line up.
        f *= 2.03;
    }
    sum / total
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
