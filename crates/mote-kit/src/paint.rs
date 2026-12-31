//! Surfaces painted by rules: color, height and roughness of every pixel. No photos.

use crate::maths::*;
use image::ImageEncoder;

pub struct Painted {
    pub w: usize,
    pub h: usize,
    /// sRGB 0..1.
    pub color: Vec<Vec3>,
    /// Metres.
    pub height: Vec<f32>,
    pub rough: Vec<f32>,
    pub metal: f32,
    pub alpha: Option<Vec<f32>>,
    pub per_metre: f32,
    /// Whether its edges join.
    pub wraps: bool,
}

/// One pixel: color, height, roughness.
pub type Dot = (Vec3, f32, f32);

impl Painted {
    /// `f` gets metres to the right and upwards.
    pub fn new(w: usize, h: usize, per_metre: f32, wraps: bool, f: impl Fn(f32, f32) -> Dot) -> Painted {
        let n = w * h;
        let mut p = Painted { w, h, color: Vec::with_capacity(n), height: Vec::with_capacity(n), rough: Vec::with_capacity(n), metal: 0.0, alpha: None, per_metre, wraps };
        for y in 0..h {
            for x in 0..w {
                let (c, z, r) = f((x as f32 + 0.5) / per_metre, (h as f32 - y as f32 - 0.5) / per_metre);
                p.color.push(c);
                p.height.push(z);
                p.rough.push(r);
            }
        }
        p
    }

    pub fn color_file(&self) -> (Vec<u8>, &'static str) {
        let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        match &self.alpha {
            None => self.jpg(self.color.iter().flat_map(|c| [b(c.x), b(c.y), b(c.z)]).collect(), 88),
            Some(a) => {
                let px: Vec<u8> = self.color.iter().zip(a).flat_map(|(c, &a)| [b(c.x), b(c.y), b(c.z), b(a)]).collect();
                let mut out = vec![];
                image::codecs::png::PngEncoder::new(&mut out).write_image(&px, self.w as u32, self.h as u32, image::ExtendedColorType::Rgba8).expect("sizes fit");
                (out, "image/png")
            }
        }
    }
    pub fn normal_file(&self) -> (Vec<u8>, &'static str) {
        let (w, h) = (self.w as i32, self.h as i32);
        let at = |x: i32, y: i32| {
            let (x, y) = if self.wraps { (x.rem_euclid(w), y.rem_euclid(h)) } else { (x.clamp(0, w - 1), y.clamp(0, h - 1)) };
            self.height[(y * w + x) as usize]
        };
        let k = self.per_metre * 0.5;
        let mut px = Vec::with_capacity(self.w * self.h * 3);
        for y in 0..h {
            for x in 0..w {
                let n = vec3((at(x - 1, y) - at(x + 1, y)) * k, (at(x, y + 1) - at(x, y - 1)) * k, 1.0).normalize() * 0.5 + 0.5;
                px.extend([n.x, n.y, n.z].map(|v| (v * 255.0 + 0.5) as u8));
            }
        }
        self.jpg(px, 90)
    }
    pub fn orm_file(&self) -> (Vec<u8>, &'static str) {
        let m = (self.metal * 255.0) as u8;
        self.jpg(self.rough.iter().flat_map(|r| [255, (r.clamp(0.0, 1.0) * 255.0) as u8, m]).collect(), 85)
    }
    /// A picture of this size with three bytes for every pixel.
    pub fn pixels(&self, px: Vec<u8>) -> (Vec<u8>, &'static str) { self.jpg(px, 90) }
    fn jpg(&self, px: Vec<u8>, quality: u8) -> (Vec<u8>, &'static str) {
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).write_image(&px, self.w as u32, self.h as u32, image::ExtendedColorType::Rgb8).expect("sizes fit");
        (out, "image/jpeg")
    }
}

/// sRGB 0..1 of `#rrggbb`, which was checked before.
pub fn rgb(c: &str) -> Vec3 {
    let v = |i: usize| u8::from_str_radix(c.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128) as f32 / 255.0;
    vec3(v(1), v(3), v(5))
}
pub fn linear(c: Vec3) -> Vec3 { Vec3::from_array(c.to_array().map(|c| if c <= 0.04045 { c / 12.92 } else { powf((c + 0.055) / 1.055, 2.4) })) }
pub fn lin(c: &str) -> Vec3 { linear(rgb(c)) }
pub fn is_color(name: &'static str, c: &str) -> Result<(), crate::Bad> {
    if c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()) { Ok(()) } else { Err((name, format!("`{name}` is `{c}`, but must be a color such as #c4a066"))) }
}

const BRICKS: [&str; 5] = ["#8f5540", "#a3654a", "#7c4636", "#a8745a", "#6e4035"];

/// `rows` after which the pattern repeats, 0 for never; four bricks fit across then.
pub fn bricks(u: f32, v: f32, seed: u32, rows: i32) -> Dot {
    const LONG: f32 = 0.27;
    const HIGH: f32 = 0.09;
    let row = (v / HIGH).floor();
    let x = u / LONG + if (row as i32).rem_euclid(2) == 1 { 0.5 } else { 0.0 };
    let col = x.floor();
    let (fx, fy) = ((x - col) * LONG, v - row * HIGH);
    let wrap = |i: f32, n: i32| if rows > 0 { (i as i32).rem_euclid(n) } else { i as i32 };
    let (i, j) = (wrap(row, rows), wrap(col, 4));
    // Fine noise that repeats with the picture: 1.08 metres hold 27 lumps of 4 cm.
    let fine = Noise { cell: vec2(0.04, 0.04), seed: seed + 1, octaves: 3, wrap: if rows > 0 { 27 } else { 0 } }.at(u, v);
    let edge = fx.min(LONG - fx).min(fy).min(HIGH - fy) + (fine - 0.5) * 0.012;
    let tone = rgb(BRICKS[(hash(i, j, seed) * 5.0) as usize % 5]) * (0.82 + 0.36 * hash(i, j, seed + 9)) * (0.85 + 0.3 * fine);
    let k = step(0.004, 0.012, edge);
    let gone = step(0.9, 0.95, hash(i, j, seed + 5));
    let mortar = rgb("#a69a86") * (0.8 + 0.35 * fine);
    (mortar.lerp(tone, k) * (1.0 - 0.35 * gone * k), k * (0.012 - gone * 0.02) + (fine - 0.5) * 0.006, 0.93 - 0.05 * k)
}

/// Courses of cut stone, no two alike.
fn blocks(u: f32, v: f32, seed: u32, tone: Vec3, fine: f32, mid: f32) -> Dot {
    // Three heights in turn.
    const HIGH: [f32; 3] = [0.24, 0.31, 0.20];
    let all: f32 = HIGH.iter().sum();
    let turn = (v / all).floor();
    let (mut y, mut i) = (v - turn * all, 0);
    while i < 2 && y > HIGH[i] {
        y -= HIGH[i];
        i += 1;
    }
    let row = turn as i32 * 3 + i as i32;
    let long = 0.34 + 0.26 * hash(row, 3, seed);
    let x = u / long + hash(row, 1, seed);
    let col = x.floor();
    // Every joint is moved a little.
    let from = |c: f32| c + 0.35 * (hash(row, c as i32, seed + 2) - 0.5);
    let (col, a, b) = if x < from(col) { (col - 1.0, from(col - 1.0), from(col)) } else if x > from(col + 1.0) { (col + 1.0, from(col + 1.0), from(col + 2.0)) } else { (col, from(col), from(col + 1.0)) };
    let edge = ((x - a) * long).min((b - x) * long).min(y).min(HIGH[i] - y) + (fine - 0.5) * 0.018;
    let k = step(0.006, 0.018, edge);
    let c = tone * (0.74 + 0.4 * hash(row, col as i32, seed + 4)) * (0.82 + 0.2 * fine + 0.16 * mid);
    ((tone * 0.62).lerp(c, k), k * (0.016 + 0.012 * hash(row, col as i32, seed + 6)) + fine * 0.006, 0.94)
}

/// An old plastered brick wall.
pub struct Wall<'a> {
    pub w: f32,
    pub h: f32,
    pub seed: u32,
    /// Built of pale blocks and never plastered.
    pub stone: bool,
    pub plaster: Vec3,
    /// Part of the wall without plaster.
    pub loose: f32,
    /// 0 clean .. 1 very dirty.
    pub dirt: f32,
    pub cracks: f32,
    pub plinth: f32,
    /// Holes: left, bottom, width, height.
    pub holes: &'a [[f32; 4]],
    /// Height of what still stands.
    pub top: &'a dyn Fn(f32) -> f32,
    pub broken: bool,
}

pub fn wall(k: &Wall, per_metre: f32) -> Painted {
    let s = k.seed;
    let (big, mid, fine) = (Noise::new(2.2, s + 11, 5), Noise::new(0.5, s + 12, 4), Noise::new(0.06, s + 13, 2));
    let base = |u, v| big.at(u, v) * 0.75 + mid.at(u, v) * 0.25;
    // The level of noise that leaves the asked part bare.
    let mut all: Vec<f32> = (0..2500).map(|i| base(k.w * (i % 50) as f32 / 49.0, k.h * (i / 50) as f32 / 49.0)).collect();
    all.sort_by(f32::total_cmp);
    let limit = if k.loose <= 0.0 { 9.0 } else { all[(((1.0 - k.loose) * 2499.0) as usize).min(2499)] };
    let (tone, fade, grey) = (Noise::new(1.1, s + 14, 4), Noise::new(3.0, s + 15, 2), Noise::new(0.3, s + 16, 3));
    let (crack, wide) = (Noise::new(1.3, s + 17, 4), Noise::new(1.8, s + 18, 2));
    let (streak, green) = (Noise::long(0.1, 2.4, s + 19, 3), Noise::new(0.8, s + 22, 4));
    let size = |m: f32| ((m * per_metre).round() as usize).max(4);
    let (w, h) = (size(k.w), size(k.h));
    Painted::new(w, h, per_metre, false, |u, v| {
        let (m, f) = (mid.at(u, v), fine.at(u, v));
        let mut loose = big.at(u, v) * 0.75 + m * 0.25 + 0.3 * step(1.2, 0.0, v) * m + 0.14 * (step(0.6, 0.0, u) + step(0.6, 0.0, k.w - u));
        let mut run = exp(-(k.h - v).max(0.0) / 0.8) * 0.5;
        let st = streak.at(u, v);
        for &[a, b, c, d] in k.holes {
            let du = (a - u).max(u - a - c).max(0.0);
            let dv = (b - v).max(v - b - d).max(0.0);
            loose += 0.12 * step(0.35, 0.0, (du * du + dv * dv).sqrt());
            if v < b {
                run += step(-0.12, 0.05, u - a) * step(-0.12, 0.05, a + c - u) * exp(v - b) * (0.35 + st);
            }
        }
        if k.broken {
            loose += 0.5 * step(1.4, 0.1, (k.top)(u) - v);
        }
        let off = loose - limit + (f - 0.5) * 0.03;
        let (bare, first) = (step(0.0, 0.012, off), step(-0.055, -0.043, off));
        let mut c = k.plaster * (0.8 + 0.34 * tone.at(u, v));
        c = c.lerp(c * 0.45 + rgb("#b8b0a0") * 0.5, step(0.45, 0.95, fade.at(u, v)) * 0.5);
        c = c.lerp(rgb("#8a8274") * (0.8 + 0.35 * m), step(k.plinth + 0.02, k.plinth - 0.01, v));
        c = c.lerp(rgb("#a59b8a") * (0.78 + 0.4 * grey.at(u, v)), first);
        let z = (0.034 + (f - 0.5) * 0.004 + (m - 0.5) * 0.012) * (1.0 - first) + (0.022 + (f - 0.5) * 0.009) * first;
        let (bc, bz, _) = bricks(u, v, s, 0);
        let mut height = z + (bz - z) * bare;
        c = c.lerp(bc, bare);
        if k.stone {
            (c, height, _) = blocks(u, v, s, k.plaster, f, m);
        }
        let line = step(0.013, 0.003, (crack.at(u, v) - 0.5).abs()) * step(0.85 - 0.45 * k.cracks, 1.05 - 0.45 * k.cracks, wide.at(u, v)) * (1.0 - bare) * if k.stone { 0.0 } else { 1.0 };
        c *= 1.0 - 0.6 * line;
        height -= 0.014 * line;
        run = run * (0.3 + 0.9 * st) + step(0.9, 0.0, v) * (0.25 + 0.55 * m) + 0.4 * step(0.6, 0.9, st);
        c = c.lerp(c * rgb("#5c5344"), (run * 0.75 * k.dirt).clamp(0.0, 0.85));
        c = c.lerp(rgb("#4d5732") * (0.7 + 0.5 * f), step(0.55, 0.8, green.at(u, v)) * step(1.7, 0.1, v) * 0.6 * k.dirt);
        (c * (0.92 + 0.16 * f), height, 0.9 + 0.04 * bare)
    })
}

/// Repeating details close to white, tinted by the color of the vertices. The picture covers `metres`.
pub fn detail(name: &str, pixels: usize, metres: f32) -> Painted {
    let n = |lumps: i32, seed: u32, octaves: u32| Noise { cell: Vec2::splat(metres / lumps as f32), seed, octaves, wrap: lumps };
    // Long lumps, running up.
    let long = move |lumps: i32, times: f32, seed: u32| move |u: f32, v: f32| {
        let f = Noise { cell: vec2(metres / lumps as f32, metres / 2.0), seed, octaves: 1, wrap: lumps };
        let g = Noise { cell: vec2(metres / lumps as f32 / times, metres / 4.0), seed: seed + 1, octaves: 1, wrap: lumps * times as i32 };
        // The number of lumps upwards must repeat too, so both ends fade into each other.
        let k = v / metres;
        let both = |n: &Noise| n.at(u, v) * (1.0 - k) + n.at(u, v - metres) * k;
        both(&f) * 0.6 + both(&g) * 0.4
    };
    let (a, b) = (n(3, 1, 4), n(16, 2, 3));
    let per = pixels as f32 / metres;
    let mut p = match name {
        "clay" => {
            let spots = n(9, 3, 3);
            Painted::new(pixels, pixels, per, true, |u, v| {
                let (x, y) = (a.at(u, v), b.at(u, v));
                let c = Vec3::splat(0.70 + 0.34 * x + 0.1 * (y - 0.5)) * vec3(1.0, 0.97 + 0.05 * y, 0.94 + 0.08 * y);
                (c.lerp(c * rgb("#8b8f78"), step(0.72, 0.8, spots.at(u, v)) * 0.6), x * 0.006 + y * 0.003, 0.82 + 0.14 * y)
            })
        }
        "wood" => {
            let (g, f) = (long(24, 3.0, 4), long(64, 2.0, 8));
            Painted::new(pixels, pixels, per, true, |u, v| {
                let (g, crack) = (g(u, v), step(0.24, 0.16, f(u, v)));
                (vec3(1.0, 0.985, 0.96) * (0.52 + 0.5 * g) * (1.0 - 0.5 * crack), g * 0.004 - crack * 0.004, 0.86 + 0.1 * g)
            })
        }
        "metal" | "copper" => {
            let chips = n(8, 9, 4);
            let least = if name == "metal" { 0.68 } else { 0.86 };
            Painted::new(pixels, pixels, per, true, |u, v| {
                let (x, y) = (a.at(u, v), b.at(u, v));
                let rust = step(least, least + 0.07, chips.at(u, v) * 0.6 + x * 0.4);
                let c = Vec3::splat(0.88 + 0.16 * (y - 0.5)).lerp(rgb("#6b4128") * (0.7 + 0.7 * y), rust * 0.9);
                (c, y * 0.0008 + rust * 0.002, 0.45 + 0.4 * rust + 0.1 * x)
            })
        }
        "stone" => {
            let pit = n(40, 7, 2);
            Painted::new(pixels, pixels, per, true, |u, v| {
                let (x, y, z) = (a.at(u, v), b.at(u, v), step(0.24, 0.16, pit.at(u, v)));
                (vec3(1.0, 0.985, 0.955) * (0.72 + 0.26 * x + 0.2 * (y - 0.5)) * (1.0 - 0.16 * z), x * 0.01 + y * 0.005 - z * 0.004, 0.86 + 0.1 * y)
            })
        }
        "cloth" => Painted::new(pixels, pixels, per, true, |u, v| {
            let (x, y) = (a.at(u, v), b.at(u, v));
            (Vec3::splat(0.74 + 0.24 * x), x * 0.004 + y * 0.003, 0.95)
        }),
        "brick" => Painted::new(pixels, pixels, per, true, |u, v| bricks(u, v, 5, 12)),
        "plaster" => Painted::new(pixels, pixels, per, true, |u, v| {
            let (x, y) = (a.at(u, v), b.at(u, v));
            let damp = step(0.55, 0.9, x);
            (rgb("#a8a088").lerp(rgb("#6c6048"), damp * 0.6) * (0.8 + 0.3 * y), x * 0.01 + y * 0.004, 0.93)
        }),
        _ => unreachable!("no detail {name}"),
    };
    if matches!(name, "metal" | "copper") {
        p.metal = 0.25;
    }
    p
}

/// Four clumps of ivy in a sheet of two by two.
pub fn ivy(pixels: usize) -> Painted {
    let tones = ["#3f5626", "#4c6630", "#31451f", "#5c7038", "#6d6a35"];
    let half = pixels as f32 / 2.0;
    let mut color = vec![rgb("#42552a"); pixels * pixels];
    let mut alpha = vec![0.0f32; pixels * pixels];
    let mut rng = Rng::new(3, 41);
    for k in 0..4 {
        let (ox, oy) = ((k % 2) as f32 * half, (k / 2) as f32 * half);
        for _ in 0..26 {
            let (cx, cy) = (ox + half * rng.range(0.18, 0.82), oy + half * rng.range(0.18, 0.82));
            let (r, turn) = (half * rng.range(0.09, 0.15), rng.range(0.0, TAU));
            let c = rgb(tones[rng.below(5)]) * rng.range(0.75, 1.2);
            let (ts, tc) = (sin(turn), cos(turn));
            let reach = (r * 1.1) as i32 + 1;
            for y in (cy as i32 - reach).max(0)..(cy as i32 + reach).min(pixels as i32) {
                for x in (cx as i32 - reach).max(0)..(cx as i32 + reach).min(pixels as i32) {
                    let (dx, dy) = ((x as f32 - cx) / r, (y as f32 - cy) / r);
                    let (px, py) = (dx * tc + dy * ts, dy * tc - dx * ts);
                    let a = libm::atan2f(py, px);
                    let inside = step(0.06, -0.06, (px * px + py * py).sqrt() - (0.70 + 0.28 * cos(5.0 * a)));
                    if inside > 0.0 {
                        let i = y as usize * pixels + x as usize;
                        color[i] = color[i].lerp(c * if py > 0.0 { 0.78 } else { 1.0 }, inside);
                        alpha[i] = alpha[i].max(inside);
                    }
                }
            }
        }
    }
    let n = pixels * pixels;
    Painted { w: pixels, h: pixels, color, height: vec![0.0; n], rough: vec![0.9; n], metal: 0.0, alpha: Some(alpha), per_metre: 1.0, wraps: true }
}
