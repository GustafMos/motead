//! Hair for close up: locks that lie over each other like shingles, each a bent strip with a picture of single hairs on
//! it that end where they like. Seen from the side they part, stand out and let the skin show, as no closed shape does.

use crate::maths::*;
use crate::paint::Painted;

/// How a head of hair lies.
#[derive(Clone, Copy, PartialEq)]
/// `Parted` is the little that a headscarf shows: combed to both sides, and back under the cloth.
pub enum Cut { Short, Side, Waves, Long, Bun, Parted, Thin, Coils, Curls, Beard, Moustache }

impl Cut {
    /// Length and width of a lock in metres on a grown person, the metres between their roots, and the parts along one.
    fn measures(self) -> (f32, f32, f32, usize) {
        match self {
            Cut::Short => (0.042, 0.015, 0.0072, 4),
            Cut::Side => (0.075, 0.018, 0.0085, 6),
            Cut::Waves => (0.135, 0.021, 0.0098, 9),
            Cut::Long => (0.170, 0.021, 0.0102, 9),
            Cut::Bun => (0.110, 0.017, 0.0088, 7),
            Cut::Parted => (0.060, 0.016, 0.0070, 6),
            Cut::Thin => (0.036, 0.013, 0.0075, 4),
            Cut::Coils => (0.013, 0.016, 0.0050, 1),
            Cut::Curls => (0.027, 0.022, 0.0068, 2),
            Cut::Beard => (0.027, 0.011, 0.0054, 4),
            Cut::Moustache => (0.017, 0.008, 0.0036, 3),
        }
    }
    fn stands(self) -> bool { matches!(self, Cut::Coils | Cut::Curls) }
}

/// What the locks grow on, in the metres of the body.
pub struct Ground<'a> {
    /// The outside of the hair as a smooth shape, the head below it, and whatever covers both.
    pub hair: &'a dyn Fn(Vec3) -> f32,
    pub head: &'a dyn Fn(Vec3) -> f32,
    pub over: &'a dyn Fn(Vec3) -> bool,
    /// Clothes, on which long hair lies.
    pub cloth: &'a dyn Fn(Vec3) -> f32,
    /// From metres to heights of the head, with the eyes at 0.
    pub to_head: &'a dyn Fn(Vec3) -> Vec3,
    /// Size of the person, 1 as grown up.
    pub u: f32,
    /// Where the parting is, how low long hair ends, and the knot behind, in heights of the head.
    pub part: f32,
    pub end: f32,
    pub knot: Vec3,
}

pub struct Corner { pub p: Vec3, pub n: Vec3, pub uv: Vec2, pub shade: f32 }
pub struct Lock { pub tris: Vec<[Corner; 3]> }

/// Which way hair is combed at a place.
fn combed(cut: Cut, q: Vec3, g: &Ground, seed: f32) -> Vec3 {
    let side = if q.x > g.part { 1.0 } else { -1.0 };
    let top = step(0.24, 0.44, q.y);
    match cut {
        Cut::Short => { let r = vec3(q.x - 0.04, 0.0, q.z + 0.42); vec3(r.x, -0.55, r.z) + vec3(r.z, 0.0, -r.x) * 0.35 * top }
        Cut::Side => vec3(side * 0.9, -0.2, -0.45 + 0.35 * step(0.0, 0.2, q.z)).lerp(vec3(0.0, -0.8, -0.5 * step(-0.55, -0.2, q.z)), 1.0 - top),
        Cut::Waves | Cut::Long => {
            let wave = if cut == Cut::Waves { 0.42 } else { 0.10 } * step(0.25, -0.05, q.y) * sin(q.y * 15.0 + seed);
            vec3(side * 0.85, -0.35, -0.25).lerp(vec3(-side * wave * step(0.0, -0.4, q.z), -1.0, wave - 0.16 * step(-0.2, 0.15, q.y)), 1.0 - top)
        }
        Cut::Bun => { let to = g.knot - q + vec3(0.0, 1.1 * step(-0.45, 0.0, q.z), 0.0); if to.length() < 0.21 { Vec3::Z.cross(to) * 5.0 + to * 0.5 } else { to.normalize() + vec3(0.0, -0.25 * step(0.4, 0.8, to.length()), 0.0) } }
        Cut::Parted => vec3(side * (0.35 + 0.65 * step(0.0, 0.10, (q.x - g.part).abs())), -0.55, -0.40),
        Cut::Thin => vec3(0.0, -0.8, -0.45 * step(-0.55, -0.2, q.z)),
        Cut::Coils | Cut::Curls => Vec3::NEG_Y,
        Cut::Beard => vec3(q.x * 0.25, -1.0, 0.18),
        Cut::Moustache => vec3(if q.x > 0.0 { 1.0 } else { -1.0 } * 0.9, -0.75, 0.0),
    }
}

/// Locks from places on the hair, `(place, way out)`, in any number and order; those too close to others are left out.
/// `large` above 1 makes fewer and wider ones for people further away: without a picture, each runs to a point.
pub fn locks(cut: Cut, g: &Ground, places: &mut dyn FnMut() -> Option<(Vec3, Vec3)>, large: f32, seed: u32) -> Vec<Lock> {
    let u = g.u;
    let (long, wide, gap, parts) = cut.measures();
    let plain = large > 1.0;
    let (wide, gap, parts) = (wide * large * if plain { 1.15 } else { 1.0 }, gap * large * u, if plain { (parts as f32 / large).round().max(if cut.stands() { 1.0 } else { 2.0 }) as usize } else { parts });
    let mut rng = Rng::new(seed, 91);
    let flow = Noise { cell: vec2(0.16, 0.16), seed: seed + 92, octaves: 2, wrap: 0 };
    let mut rooted: std::collections::HashMap<[i32; 3], Vec<Vec3>> = Default::default();
    let cell = |p: Vec3| (p / gap).floor().to_array().map(|v| v as i32);
    let slope = |f: &dyn Fn(Vec3) -> f32, p: Vec3| { let e = 0.002 * u; vec3(f(p + Vec3::X * e) - f(p - Vec3::X * e), f(p + Vec3::Y * e) - f(p - Vec3::Y * e), f(p + Vec3::Z * e) - f(p - Vec3::Z * e)) };
    // Where hair ends it goes on over the skin.
    let falls = matches!(cut, Cut::Long | Cut::Waves);
    let low = |p: Vec3| falls && (g.to_head)(p).y < -0.32;
    let lies = |p: Vec3| { let d = (g.hair)(p).min((g.head)(p) - 0.0016 * u); if low(p) { d.min((g.cloth)(p) - 0.005 * u) } else { d } };
    let on_neck = |p: Vec3| { let q = (g.to_head)(p); q.y < -0.30 && q.z > -0.36 && ((g.hair)(p) > 0.006 * u || q.x.abs() < 0.30) };
    let mut all = vec![];
    while let Some((p, n)) = places() {
        // The places come from a smoothed net, so they are brought onto the shape first.
        let (from, mut p) = (p, p);
        for _ in 0..4 { p -= slope(&lies, p).normalize_or(n) * lies(p).clamp(-0.012 * u, 0.012 * u); }
        if lies(p).abs() > 0.0015 * u || (g.hair)(p) > if low(p) { if plain { 0.016 } else { 0.03 } } else { 0.0015 } * u || p.distance(from) > 0.035 * u || (g.head)(p) < 0.0005 * u || !low(p) && (g.over)(p + n * 0.008 * u) { continue }
        if matches!(cut, Cut::Side | Cut::Waves | Cut::Long) { let q = (g.to_head)(p); if (q.x - g.part).abs() < 0.014 && q.y > 0.36 && q.z > -0.52 { continue } }
        let at = cell(p);
        let near = |d: [i32; 3]| rooted.get(&[at[0] + d[0], at[1] + d[1], at[2] + d[2]]).is_some_and(|v| v.iter().any(|o| o.distance(p) < gap));
        if (0..27).any(|i| near([i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1])) { continue }
        let q = (g.to_head)(p);
        // Not on the throat.
        if falls && on_neck(p) { continue }
        rooted.entry(at).or_default().push(p);
        // Most are thick, some thin, a few stray away from the others.
        let stray = !plain && rng.chance(0.13);
        let kind = if stray { 3 } else if rng.chance(0.30) { 2 } else { rng.below(2) };
        let len = long * u * rng.range(0.70, 1.25) * if stray { 1.15 } else { 1.0 };
        let half = wide * u * rng.range(0.70, 1.25) * 0.5;
        let turn = (flow.at(q.x + 7.0 + q.z * 0.4, q.y + 7.0) - 0.5) * if cut == Cut::Short { 1.7 } else { 0.8 } + rng.about(if stray { 0.40 } else { 0.13 });
        let rise = if cut.stands() { 0.0 } else { rng.range(-0.0030, 0.0032) * u * if stray { 1.8 } else { 1.0 } };
        let shade = if plain { rng.range(0.74, 1.32) } else { rng.range(0.84, 1.13) } * if rise < 0.0 { 0.86 } else { 1.0 };
        let (swing, tilt) = (seed as f32 + flow.at(q.x * 0.7 + 3.0, q.z * 0.7 + 9.0) * 3.0, rng.about(0.22));
        let mut line: Vec<(Vec3, Vec3, Vec3)> = vec![];
        if cut.stands() {
            let across = n.any_orthonormal_vector();
            let way = spin(n, rng.range(0.0, TAU)) * across;
            // Most lie on the others and are seen from outside, some stand up and make the outline.
            let lean = (n * rng.range(0.15, 0.7) + way).normalize();
            let side = n.cross(way);
            let root = p + n * rng.range(-0.002, 0.004) * u - way * len * 0.4;
            for i in 0..=parts {
                let k = i as f32 / parts as f32;
                line.push((root + lean * (len + 0.006 * u) * k + vec3(0.0, -0.25 * len * k * k, 0.0), (n + lean * 0.15).normalize(), side));
            }
        } else {
            let mut at = p;
            let brow = if !plain && matches!(cut, Cut::Side | Cut::Waves | Cut::Long | Cut::Bun | Cut::Parted) { step(-0.20, 0.0, q.z) * step(0.10, 0.16, q.y) * step(0.42, 0.34, q.y) } else { 0.0 };
            let go = len / parts as f32;
            // At the parting the roots are seen.
            let parted = if matches!(cut, Cut::Side | Cut::Waves | Cut::Long) { step(0.07, 0.03, (q.x - g.part).abs()) * step(0.32, 0.40, q.y) } else { 0.0 };
            let mut gone = 0;
            let ends = g.end + 0.02 + rng.unit() * rng.unit() * 0.14;
            for i in 0..=parts {
                let k = i as f32 / parts as f32;
                let s = slope(&lies, at).normalize_or(n);
                let q = (g.to_head)(at);
                let mut way = combed(cut, q, g, swing);
                way = (way - s * way.dot(s)).normalize_or(line.last().map_or(Vec3::NEG_Y, |l| l.0 - at));
                way = spin(s, turn * (0.5 + 0.5 * k)) * way;
                // The root is tucked below the locks above it.
                // Over the forehead one looks below them, so there they grow out of the skin itself.
                let deep = -(0.0045 * u * (1.0 - 0.8 * parted)).max(brow * (g.head)(at).min(0.03 * u)) * (1.0 - step(0.0, 0.42, k));
                let out = (deep + rise * k + 0.0035 * u * k * k * if rise > 0.0 { 1.0 } else { 0.2 }).max(if plain { 0.0045 } else { 0.0012 } * u - (g.head)(at).max(0.0));
                if !low(at) && (g.over)(at + s * 0.008 * u) || falls && on_neck(at) { break }
                // Wide ones end where the hair does, or they hang into the face.
                let past = plain && i > 0 && (g.hair)(at) > 0.003 * u;
                line.push((at + s * out - way * if past && !low(at) { go * 0.6 } else { 0.0 }, s, s.cross(way).normalize_or(Vec3::X)));
                if past { break }
                if (g.hair)(at) > if low(at) { 0.04 } else { 0.002 } * u { gone += 1; }
                if gone > if cut == Cut::Side || cut == Cut::Short { 1 } else { 0 } { break }
                if q.y < ends {
                    // The ends hang free.
                    line.push((at + s * out + vec3(way.x * 0.2, -1.0, way.z * 0.2) * rng.range(0.006, 0.022) * u, s, s.cross(way).normalize_or(Vec3::X)));
                    break;
                }
                at += way * go;
                for _ in 0..2 { at -= s * lies(at).clamp(-0.01 * u, 0.01 * u); }
            }
        }
        if line.len() < if cut.stands() || plain { 2 } else { 3 } { continue }
        let m = line.len() - 1;
        let column = kind as f32 * 0.25;
        let mirrored = rng.chance(0.5);
        let corner = |i: usize, x: f32| {
            let (p, n, side) = line[i];
            let k = i as f32 / m as f32;
            let w = half * if plain { [0.85, 1.0 - 0.35 * k][(i > 0) as usize] * if i == m { 0.0 } else { 1.0 } } else if cut.stands() { 0.75 + 0.5 * k } else { 0.75 + 0.25 * sin(PI * k.min(0.5)) };
            let bow = if cut.stands() { 0.0 } else { 0.30 * w * x * x };
            let n = if cut.stands() { n } else { (n + side * (x * 0.55 + tilt)).normalize_or(n) };
            Corner { p: p + side * w * x - n * bow, n, uv: vec2(column + 0.25 * (0.5 + 0.47 * if mirrored { -x } else { x }), 0.01 + 0.98 * k), shade: shade * (0.62 + 0.38 * step(0.0, 0.5, k)) }
        };
        let columns: &[f32] = if plain || stray || cut.stands() { &[-1.0, 1.0] } else { &[-1.0, 0.0, 1.0] };
        let mut tris = vec![];
        for i in 0..m {
            for x in columns.windows(2) {
                let c = || [corner(i, x[0]), corner(i, x[1]), corner(i + 1, x[1]), corner(i + 1, x[0])];
                let flip = { let [a, b, c, _] = c(); (b.p - a.p).cross(c.p - a.p).dot(line[i].1) < 0.0 };
                for t in &[[0, 1, 2], [0, 2, 3]][..if plain && i + 1 == m { 1 } else { 2 }] {
                    let mut c = c().map(Some);
                    let mut take = |i: usize| c[i].take().expect("each once");
                    let (a, b, d) = (take(t[0]), take(t[1]), take(t[2]));
                    tris.push(if flip { [a, d, b] } else { [a, b, d] });
                }
            }
        }
        all.push(Lock { tris });
    }
    all
}

/// Four kinds of locks side by side, roots on top: two full ones, one with gaps, and a few stray hairs.
pub fn picture(size: usize, hair: Vec3, curly: bool, grey: f32, seed: u32) -> Painted {
    let col = size / 4;
    let (mut light, mut alpha) = (vec![0.0f32; size * size], vec![0.0f32; size * size]);
    let mut rng = Rng::new(seed, 93);
    let to_px = size as f32 / 1024.0;
    for (kind, hairs) in if curly { [(0usize, 80usize), (1, 70), (2, 45), (3, 16)] } else { [(0usize, 230usize), (1, 200), (2, 84), (3, 12)] } {
        let clumps: Vec<(f32, f32)> = (0..if kind == 3 { 2 } else { 5 }).map(|i| ((i as f32 + rng.range(0.2, 0.8)) / if kind == 3 { 2.0 } else { 5.0 }, rng.range(0.80, 1.0))).collect();
        for i in 0..hairs {
            let x = rng.range(0.08, 0.92);
            let (to, reach) = clumps.iter().copied().min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs())).unwrap_or((0.5, 1.0));
            let pull = if curly { rng.range(0.0, 0.3) } else { rng.range(0.25, 0.85) };
            let (begin, end) = (rng.range(0.0, if i % 3 == 0 { 0.14 } else { 0.05 }), (reach * rng.range(0.72, 1.0) - (x - to).abs() * 0.6).clamp(0.35, 0.995));
            let (phase, bend) = (rng.range(0.0, TAU), rng.range(0.004, 0.022));
            let bright = if curly { rng.range(0.7, 1.7) } else { rng.range(0.80, 1.16) };
            let thick = if curly { rng.range(1.5, 3.2) } else { rng.range(1.1, 2.3) } * to_px;
            let curl = if curly { (rng.range(0.06, 0.13), rng.range(24.0, 44.0)) } else { (0.0, 0.0) };
            for y in (begin * size as f32) as usize..(end * size as f32) as usize {
                let v = y as f32 / size as f32;
                let along = (v - begin) / (end - begin);
                let gather = (along - 0.25).max(0.0) / 0.75;
                let at = x + (to - x) * pull * gather + bend * sin(phase + v * 7.0) + curl.0 * sin(phase + v * curl.1);
                let cx = at.clamp(0.02, 0.98) * col as f32;
                // A curl runs sideways too, so it is drawn as thick there as elsewhere.
                let steep = curl.0 * curl.1 * cos(phase + v * curl.1) * 0.25;
                let half = thick * 0.5 * (1.0 - 0.65 * along * along) * libm::sqrtf(1.0 + steep * steep);
                for px in (cx - half - 1.0).max(0.0) as usize..=((cx + half + 1.0) as usize).min(col - 1) {
                    let a = (half + 0.5 - (px as f32 + 0.5 - cx).abs()).clamp(0.0, 1.0);
                    let i = y * size + kind * col + px;
                    let round = 1.0 - 0.25 * ((px as f32 + 0.5 - cx) / half.max(0.5)).abs().min(1.0);
                    light[i] = light[i] * (1.0 - a) + bright * round * (0.80 + 0.32 * along) * a;
                    alpha[i] = alpha[i].max(a);
                }
            }
        }
    }
    // Below the gaps lies the colour of the hairs beside them, or their edges get a rim.
    let mut color = vec![Vec3::ZERO; size * size];
    for y in 0..size {
        for x in 0..size {
            let i = y * size + x;
            let l = if alpha[i] > 0.01 { light[i] / alpha[i].max(0.35).max(alpha[i]) } else { 0.85 };
            let tone = hair.lerp(Vec3::splat(hair.element_sum() / 3.0), grey) * l.max(0.45);
            color[i] = to_file(tone);
        }
    }
    Painted { w: size, h: size, color, height: vec![], rough: vec![], metal: 0.0, alpha: Some(alpha), per_metre: 1.0, wraps: false }
}
fn to_file(c: Vec3) -> Vec3 { c.max(Vec3::ZERO).to_array().map(|v| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * libm::powf(v, 1.0 / 2.4) - 0.055 }).into() }
