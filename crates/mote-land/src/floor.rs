//! The floor of the woods: trees that fell and lie there, stumps, and young ones that crowd into the gaps.

use crate::draw::{byte, kind, limb, paint, twigs, Build, Leaves};
use crate::ground::{For, Land, Surface, TreeAt, CHUNK};
use crate::relief::mix;
use crate::noise::{lerp, noise, smoothstep, Rng};
use mote_core::glam::{DVec2, Vec2, Vec3};

/// A tree that lies on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fallen {
    /// Its thick end, and the way it lies.
    pub at: DVec2,
    pub way: DVec2,
    pub long: f32,
    /// Half its thickness at the thick end.
    pub thick: f32,
    /// It came down with its roots, which stand upright at its thick end. Others broke off.
    pub roots: bool,
    /// How long ago, 0 to 1: old ones have sunk in and carry moss.
    pub old: f32,
    pub seed: u64,
}

/// What the colour's blue says about a piece of wood to the shader of `rocks`; stones have 128.
mod part {
    pub const BARK: u8 = 0;
    pub const WOOD: u8 = 40;
    pub const ROOTS: u8 = 80;
}

/// Squares for fallen trees, in metres. One chunk holds a whole number of them.
const FALL: i32 = 8;

/// Where animals and people pass through a thicket: winding lines on which nothing young grows and nothing lies.
pub(crate) fn passage(seed: u64, p: DVec2) -> bool {
    noise(seed ^ 360, p.x / 34.0, p.y / 34.0).abs() < 0.075
}

/// How many of the trees that belong here are conifers with needles, 0 to 1.
pub(crate) fn needles(land: &Land, p: DVec2) -> f32 {
    let r = &land.recipe;
    let m = mix(r, land.seed, p);
    let share = |b: usize| {
        let all: f32 = r.bands[b].trees.iter().map(|t| t.1).sum();
        r.bands[b].trees.iter().filter(|t| is_conifer(&r.trees[r.tree(&t.0)])).map(|t| t.1).sum::<f32>() / all.max(0.001)
    };
    lerp(share(m.0), share(m.1), m.2)
}
pub(crate) fn is_conifer(t: &crate::recipe::Tree) -> bool {
    t.pointed && t.width / t.height > 0.3
}

impl Land {
    /// The fallen trees of a chunk. `s` is its surface at any fineness.
    pub fn fallen(&self, c: (i32, i32), s: &Surface) -> Vec<Fallen> {
        let mut out = vec![];
        if !s.woods.iter().any(|w| *w > 0.4) {
            return out;
        }
        let built = self.built();
        let many = CHUNK / FALL;
        let corner = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64;
        for k in 0..many * many {
            let mut rng = Rng::new(self.seed ^ 363, (c.0 * many + k % many) as i64, (c.1 * many + k / many) as i64);
            let at = corner + (DVec2::new((k % many) as f64, (k / many) as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * FALL as f64;
            let (chance, way) = (rng.f(), DVec2::from_angle(rng.range(0.0, std::f32::consts::TAU) as f64));
            // Storms take many trees in one place and none in the next.
            let storm = smoothstep(-0.1, 0.5, noise(self.seed ^ 364, at.x / 60.0, at.y / 60.0));
            if chance > 0.09 + 0.34 * storm || s.value(&s.woods, at) < 0.3 {
                continue;
            }
            let old = rng.f();
            let thick = rng.range(0.17, 0.36);
            let long = thick * rng.range(22.0, 34.0) * if old > 0.7 { 0.6 } else { 1.0 };
            let clear = (0..=3).all(|i| {
                let p = at + way * long as f64 * i as f64 / 3.0;
                // Its own look at the place, because the end may lie in the next chunk, and whoever asks must get the same trees.
                let s = &self.surface(p, 1.0, 2, For::Sight);
                s.value(&s.woods, p) > 0.4
                    && s.value(&s.road, p) > 2.5
                    && s.value(&s.river, p) > 1.5
                    && s.slope(p) < 0.7
                    && !passage(self.seed, p)
                    && !built.is_near(p, 3.0)
                    && !self.near_houses.at(p).iter().any(|h| self.houses[*h as usize].distance(p) < 4.0)
            });
            if clear {
                out.push(Fallen { at, way, long, thick, roots: old < 0.7 && rng.f() < 0.55, old, seed: rng.next() });
            }
        }
        out
    }
}

/// A round piece of wood from `p` to `q` with `sides` sides. Its lower ends are left open.
#[allow(clippy::too_many_arguments)]
fn log(b: &mut Build, (p, r): (Vec3, f32), (q, t): (Vec3, f32), sides: usize, steps: usize, from: f32, color: [u8; 4], rng: &mut Rng) {
    let along = (q - p).normalize_or(Vec3::X);
    let u = along.cross(if along.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize_or(Vec3::Z);
    let v = along.cross(u);
    let bend = rng.range(-0.5, 0.5) * r;
    // Uneven all along, but every ring only once, so that the pieces meet.
    let rings: Vec<(Vec3, f32)> = (0..=steps).map(|i| { let f = i as f32 / steps as f32; (p.lerp(q, f) + u * bend * libm::sinf(f * 7.0), lerp(r, t, f) * if i > 0 && i < steps { rng.range(0.88, 1.1) } else { 1.0 }) }).collect();
    let long = p.distance(q);
    for (i, w) in rings.windows(2).enumerate() {
        for k in 0..sides {
            let ray = |k: usize| { let (s, c) = libm::sincosf(k as f32 / sides as f32 * std::f32::consts::TAU); u * c + v * s };
            let (m, n) = (ray(k), ray(k + 1));
            let around = |k: usize| k as f32 / sides as f32 * std::f32::consts::TAU * r;
            let up = |i: usize| from + long * i as f32 / steps as f32;
            let shade = |n: Vec3| 0.8 + 0.2 * n.y;
            b.quad_with([m, n, n, m], [w[0].0 + m * w[0].1, w[0].0 + n * w[0].1, w[1].0 + n * w[1].1, w[1].0 + m * w[1].1], [Vec2::new(around(k), up(i)), Vec2::new(around(k + 1), up(i)), Vec2::new(around(k + 1), up(i + 1)), Vec2::new(around(k), up(i + 1))], color, [shade(m), shade(n), shade(n), shade(m)]);
        }
    }
}
/// The end of a trunk, sawn or broken: uv runs from its middle, 1 at the bark.
fn end(b: &mut Build, m: Vec3, face: Vec3, r: f32, sides: usize, ragged: f32, tone: u8, rng: &mut Rng) {
    let u = face.cross(if face.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize_or(Vec3::Z);
    let v = face.cross(u);
    let first = b.v.len() as u32;
    let color = [tone, 128, part::WOOD, 0];
    b.v.push(crate::draw::vertex(m + face * ragged * r * 0.4, face, Vec2::ZERO, color));
    for k in 0..sides {
        let (s, c) = libm::sincosf(k as f32 / sides as f32 * std::f32::consts::TAU);
        let out = u * c + v * s;
        b.v.push(crate::draw::vertex(m + out * r + face * ragged * r * rng.range(0.0, 1.6), (face + out * ragged * 0.5).normalize(), Vec2::new(c, s), color));
    }
    for k in 0..sides as u32 {
        b.idx.extend([first, first + 1 + k, first + 1 + (k + 1) % sides as u32]);
    }
}

/// What lies in the woods of a square. `full` for close by; otherwise only the trunks.
pub(crate) fn deadwood(land: &Land, s: &Surface, corner: DVec2, size: f64, full: bool, b: &mut Build) {
    let first = (corner / CHUNK as f64).floor();
    let many = (size / CHUNK as f64).ceil() as i32;
    let inside = |p: DVec2| (p - corner).min_element() >= 0.0 && (p - corner).max_element() < size;
    let ground = |p: DVec2, up: f32| Vec3::new((p.x - corner.x) as f32, s.value(&s.height, p) + up, (p.y - corner.y) as f32);
    for i in 0..many * many {
        let c = (first.x as i32 + i % many, first.y as i32 + i / many);
        for t in land.fallen(c, s).into_iter().filter(|t| inside(t.at)) {
            trunk(b, &t, &ground, full);
        }
    }
    if !full {
        return;
    }
    // Stumps: sawn ones where somebody cut wood, and broken ones.
    const CELL: f64 = 5.0;
    let many = (size / CELL) as i64 + 1;
    let first = (corner / CELL).floor();
    for k in 0..many * many {
        let (x, z) = (first.x as i64 + k % many, first.y as i64 + k / many);
        let mut rng = Rng::new(land.seed ^ 365, x, z);
        let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * CELL;
        let cut = noise(land.seed ^ 366, at.x / 45.0, at.y / 45.0);
        if !inside(at) || rng.f() > 0.05 + 0.4 * smoothstep(0.1, 0.5, cut) || s.value(&s.woods, at) < 0.35 || s.value(&s.road, at) < 1.5 || s.value(&s.river, at) < 1.5 || land.built().is_near(at, 1.5) || land.near_houses.at(at).iter().any(|h| land.houses[*h as usize].distance(at) < 2.0) {
            continue;
        }
        let r = rng.range(0.17, 0.34);
        let (sawn, high) = if cut > 0.1 { (true, rng.range(0.18, 0.42)) } else { (false, rng.range(0.4, 1.3)) };
        let moss = byte(rng.range(0.2, 1.0));
        let color = [byte(rng.range(0.4, 0.6)), 128, part::BARK, moss];
        let (p, q) = (ground(at, -0.15), ground(at, high));
        log(b, (p, r * 1.55), (p.lerp(q, 0.4), r * 1.05), 8, 1, 0.0, color, &mut rng);
        log(b, (p.lerp(q, 0.4), r * 1.05), (q, r), 8, 1, 0.3, color, &mut rng);
        end(b, q, Vec3::Y, r, 8, if sawn { 0.0 } else { 0.9 }, byte(rng.range(0.35, 0.6)), &mut rng);
        // Its roots run out into the ground.
        for i in 0..4 {
            let way = DVec2::from_angle(i as f64 * 1.57 + rng.range(-0.5, 0.5) as f64);
            let (from, to) = (at + way * r as f64 * 0.8, at + way * r as f64 * rng.range(2.4, 3.6) as f64);
            log(b, (ground(from, 0.06), r * 0.42), (ground(to, -0.06), r * 0.12), 4, 1, 0.0, color, &mut rng);
        }
    }
}

fn trunk(b: &mut Build, t: &Fallen, ground: &impl Fn(DVec2, f32) -> Vec3, full: bool) {
    let mut rng = Rng::new(t.seed, 2, 2);
    let moss = byte(0.25 + t.old * 0.75);
    let color = [byte(lerp(0.58, 0.42, t.old) * rng.range(0.9, 1.1)), 128, part::BARK, moss];
    let plate = if t.roots { t.thick * rng.range(3.6, 5.2) } else { 0.0 };
    // It rests on its roots, or it has sunk in.
    let (p, q) = (ground(t.at, if t.roots { plate * 0.45 } else { t.thick * lerp(0.85, 0.25, t.old) }), ground(t.at + t.way * t.long as f64, t.thick * lerp(0.7, 0.05, t.old)));
    let (sides, steps) = if full { (8, 5) } else { (4, 2) };
    let tip = t.thick * if t.old > 0.7 { 0.72 } else { 0.42 };
    log(b, (p, t.thick), (q, tip), sides, steps, 0.0, color, &mut rng);
    let along = (q - p).normalize_or(Vec3::X);
    if !full {
        return;
    }
    end(b, q, along, tip, sides, 1.1, 120, &mut rng);
    if t.roots {
        roots(b, p, -along, plate, color, &mut rng);
    } else {
        end(b, p, -along, t.thick, sides, 0.9, 130, &mut rng);
    }
    // What is left of its branches.
    for _ in 0..((1.0 - t.old) * 9.0) as usize {
        let f = rng.range(0.25, 0.95);
        let (s, c) = libm::sincosf(rng.range(-1.9, 1.9));
        let side = along.cross(Vec3::Y).normalize_or(Vec3::X);
        let out = (Vec3::Y * c + side * s + along * 0.5).normalize();
        let from = p.lerp(q, f);
        limbless(b, from, from + out * rng.range(0.3, 1.1), t.thick * 0.2, color, &mut rng);
    }
}
fn limbless(b: &mut Build, p: Vec3, q: Vec3, thick: f32, color: [u8; 4], rng: &mut Rng) {
    log(b, (p, thick), (q, thick * 0.25), 3, 1, 0.0, color, rng);
}
/// The roots of a fallen tree with the earth they tore out, a round wall that looks along `face`.
fn roots(b: &mut Build, m: Vec3, face: Vec3, r: f32, bark: [u8; 4], rng: &mut Rng) {
    const N: usize = 11;
    let u = face.cross(Vec3::Y).normalize_or(Vec3::X);
    let v = u.cross(face).normalize_or(Vec3::Y);
    let color = [byte(rng.range(0.42, 0.58)), 128, part::ROOTS, 60];
    let rim: Vec<(Vec3, f32)> = (0..N).map(|k| { let (s, c) = libm::sincosf(k as f32 / N as f32 * std::f32::consts::TAU); (u * c + v * s, r * rng.range(0.68, 1.12)) }).collect();
    let ring = |k: usize, out: f32, deep: f32| { let (way, r) = rim[k % N]; m + way * r * out + face * deep * r };
    for k in 0..N {
        let at = [(1.0, 0.0), (0.62, 0.22), (0.0, 0.16)];
        for w in at.windows(2) {
            let p = [ring(k + 1, w[0].0, w[0].1), ring(k, w[0].0, w[0].1), ring(k, w[1].0, w[1].1), ring(k + 1, w[1].0, w[1].1)];
            let uv = p.map(|p| Vec2::new((p - m).dot(u), (p - m).dot(v)));
            b.quad_with(p.map(|p| (face + (p - m) * 0.5 / r).normalize()), p, uv, color, [0.8, 0.8, 0.55, 0.55]);
        }
        // Its back, where the earth is thin.
        let p = [ring(k, 1.0, 0.0), ring(k + 1, 1.0, 0.0), ring(k + 1, 0.1, -0.16), ring(k, 0.1, -0.16)];
        b.quad_with([-face; 4], p, p.map(|p| Vec2::new((p - m).dot(u), (p - m).dot(v))), color, [0.8, 0.8, 0.5, 0.5]);
    }
    for k in 0..N {
        let (way, out) = rim[k];
        let from = m + way * out * 0.35 + face * r * 0.14;
        let knee = m + way * out * 0.95 + face * r * rng.range(0.08, 0.3);
        let to = knee + (way + face * rng.range(-0.5, 0.7) + u * rng.range(-0.5, 0.5)) * r * rng.range(0.15, 0.5);
        log(b, (from, r * 0.075), (knee, r * 0.045), 4, 1, 0.0, bark, rng);
        log(b, (knee, r * 0.045), (to, r * 0.01), 3, 1, 0.0, bark, rng);
    }
}

/// Young trees crowd in the gaps between the old ones, `old`, in thickets that one can't see through.
pub(crate) fn young(land: &Land, s: &Surface, corner: DVec2, size: f64, full: bool, mown: &[(DVec2, f64, bool)], old: &[TreeAt], b: &mut Build) {
    const CELL: f64 = 2.1;
    let (seed, built, r) = (land.seed, land.built(), &land.recipe);
    let many = (size / CELL) as i64 + 1;
    let first = (corner / CELL).floor();
    if !s.woods.iter().any(|w| *w > 0.35) {
        return;
    }
    for k in 0..many * many {
        let (x, z) = (first.x as i64 + k % many, first.y as i64 + k / many);
        let mut rng = Rng::new(seed ^ 367, x, z);
        let at = (DVec2::new(x as f64, z as f64) + DVec2::new(rng.f() as f64, rng.f() as f64)) * CELL;
        let dice = rng.f();
        let woods = s.value(&s.woods, at);
        // Those in a thicket came up in the same years, so its middle is higher than its edge.
        let crowd = noise(seed ^ 361, at.x / 19.0, at.y / 19.0) + 0.35 * noise(seed ^ 368, at.x / 6.0, at.y / 6.0);
        let thick = smoothstep(-0.12, 0.3, crowd);
        let want = smoothstep(0.35, 0.6, woods) * (0.05 + 0.72 * thick);
        if dice > want || (at - corner).min_element() < 0.0 || (at - corner).max_element() >= size || passage(seed, at) {
            continue;
        }
        let y = s.value(&s.height, at);
        if s.value(&s.road, at) < 2.4 || s.value(&s.river, at) < 2.0 || s.value(&s.paved, at) > 0.1 || s.slope(at) > 0.85 {
            continue;
        }
        let gap = old.iter().map(|t| t.at.distance_squared(at)).fold(f64::MAX, f64::min).sqrt();
        if gap < 1.6 || built.is_near(at, 3.0) || mown.iter().any(|m| m.0.distance(at) < m.1 + 0.8) || land.near_houses.at(at).iter().any(|h| land.houses[*h as usize].distance(at) < 3.5) {
            continue;
        }
        let m = mix(r, seed, at);
        let band = &r.bands[if rng.f() < m.2 { m.1 } else { m.0 }];
        // The children of what stands around, and what bears shade.
        let fits = || band.trees.iter().filter(|t| !r.trees[r.tree(&t.0)].wet);
        let total: f32 = fits().map(|t| t.1).sum();
        let group = noise(seed ^ 302, at.x / 130.0, at.y / 130.0) * 0.5 + 0.5;
        let mut pick = (group * 0.7 + rng.f() * 0.3).clamp(0.0, 0.999) * total;
        let Some((name, _)) = fits().find(|t| { pick -= t.1; pick < 0.0 }) else { continue };
        if y > band.treeline {
            continue;
        }
        let kind = &r.trees[r.tree(name)];
        let high = lerp(0.6, 3.4, thick * rng.range(0.45, 1.0)) * smoothstep(1.0, 4.0, gap as f32).max(0.45);
        let base = Vec3::new((at.x - corner.x) as f32, y - 0.08, (at.y - corner.y) as f32);
        b.leafy(full, &mut rng, |b, leaves, rng| young_tree(b, base, high, kind, leaves, rng));
    }
}

fn young_tree(b: &mut Build, base: Vec3, high: f32, t: &crate::recipe::Tree, much: Leaves, rng: &mut Rng) {
    let few = much == Leaves::Few;
    // Fewer leaves are larger, so that it stays as dense.
    let (part, larger) = if much == Leaves::Half { (0.5, 1.4) } else { (1.0, 1.0) };
    let bark = paint("#5a4a3a", 1.0, kind::BRANCH);
    let turn = rng.range(0.0, 6.28);
    if is_conifer(t) {
        // Green down to the ground, every arm a year.
        let arms = if few { 5 } else { ((6.0 + high * 4.5) * part) as usize };
        let half = high * rng.range(0.3, 0.4) + 0.12;
        limb(b, base, base + Vec3::Y * high * 0.94, 0.012 + high * 0.012, 0.005, bark);
        for a in 0..arms {
            let f = (a as f32 + 0.4) / arms as f32;
            let (s, c) = libm::sincosf(turn + a as f32 * 2.399_963 + rng.range(-0.3, 0.3));
            let out = Vec3::new(c, 0.0, s);
            let r = half * (1.0 - f).powf(0.8) * rng.range(0.8, 1.2) + 0.1;
            let y = high * (0.1 + 0.86 * f);
            let (root, tip) = (base + Vec3::Y * (y + 0.1 * high * (1.0 - f)), base + out * r + Vec3::Y * (y + r * 0.12));
            // Turned about itself, so that from no side one sees only edges.
            let (up, flat) = libm::sincosf(rng.range(0.35, 0.95) * if a % 2 == 0 { 1.0 } else { -1.0 });
            let side = (Vec3::new(-s, 0.0, c) * flat + Vec3::Y * up) * r * if few { 0.8 } else { 0.55 * larger };
            let normal = (out * 0.75 + Vec3::Y).normalize();
            let inner = (Vec3::Y + out * 0.3).normalize();
            b.quad_with([normal, normal, inner, inner], [tip - side, tip + side, root + side, root - side], crate::draw::bough(y, r * 1.1, false), paint(&t.color, rng.range(1.1, 1.7), kind::NEEDLES), [1.0, 1.0, 0.6, 0.6]);
        }
        // The shoot of this year.
        let (s, c) = libm::sincosf(turn);
        let w = Vec3::new(c, 0.0, s) * high * 0.07;
        let (p, q) = (base + Vec3::Y * high * 0.72, base + Vec3::Y * high * 1.08);
        b.quad_with([Vec3::Y; 4], [q - w, q + w, p + w, p - w], crate::draw::bough(high, high * 0.36, false), paint(&t.color, 1.5, kind::NEEDLES), [0.6, 0.6, 1.0, 1.0]);
        return;
    }
    // Thin rods that reach for the light, with leaves in layers.
    let lean = Vec3::new(libm::cosf(turn), 0.0, libm::sinf(turn)) * high * rng.range(0.0, 0.16);
    let tip = base + lean + Vec3::Y * high;
    limb(b, base, tip, 0.018 + high * 0.008, 0.006, bark);
    for i in 0..if much == Leaves::All { 2 } else { 1 } {
        let (s, c) = libm::sincosf(turn + i as f32 * 2.1);
        twigs(b, base.lerp(tip, 0.3 + 0.25 * i as f32), base.lerp(tip, 0.75 + 0.2 * i as f32) + Vec3::new(c, 0.1, s) * high * 0.24, high * 0.34, bark, i as f32 + turn);
    }
    let leaves = if few { 5 } else { ((6.0 + high * 4.0) * part) as usize };
    for i in 0..leaves {
        let f = (i as f32 + 0.5) / leaves as f32;
        let (s, c) = libm::sincosf(turn + i as f32 * 2.399_963);
        let out = Vec3::new(c, 0.0, s);
        let r = high * rng.range(0.1, 0.27) * libm::sinf((0.12 + 0.8 * f) * std::f32::consts::PI) + 0.06;
        let p = base.lerp(tip, 0.28 + 0.74 * f) + out * r;
        let normal = (Vec3::Y + out * 0.45).normalize();
        let u = normal.cross(out).normalize_or(Vec3::X);
        let v = u.cross(normal).normalize_or(Vec3::Z);
        let wide = (0.13 + high * 0.095) * if few { 1.6 } else { larger } * rng.range(0.8, 1.2);
        let (u, v) = (u * wide, v * wide);
        b.quad_with([normal; 4], [p - u - v, p - u + v, p + u + v, p + u - v], [Vec2::ZERO, Vec2::Y, Vec2::ONE, Vec2::X], paint(&t.color, rng.range(0.6, 1.05), kind::LEAVES), [lerp(0.55, 1.0, f); 4]);
    }
}
