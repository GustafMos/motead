//! A head to look at up close: the skin of the body itself instead of a net laid round it, twice as fine, with lids that
//! close, balls in the eyes, lashes, brows and strands of hair, and the shapes that let a face live.

use crate::maths::*;
use crate::mesh::Vertex;
use crate::near::Finder;
use std::collections::HashMap;

/// Every point as shares of points of the body, so that whatever moves the body moves it too.
pub type Stencil = Vec<(u32, f32)>;

/// What an engine may ask of a portrait, and the shapes of face capture that it is put together from.
pub const SHAPES: [(&str, &[(&str, f32)]); 27] = [
    ("eyeBlink", &[("eyeBlinkLeft", 1.0), ("eyeBlinkRight", 1.0)]),
    // Lids run round the ball and not straight through it: this is what lacks halfway.
    ("eyeBlinkHalf", &[]),
    ("eyeLookLeft", &[("eyeLookOutLeft", 1.0), ("eyeLookInRight", 1.0)]),
    ("eyeLookRight", &[("eyeLookInLeft", 1.0), ("eyeLookOutRight", 1.0)]),
    ("eyeLookUp", &[("eyeLookUpLeft", 1.0), ("eyeLookUpRight", 1.0)]),
    ("eyeLookDown", &[("eyeLookDownLeft", 1.0), ("eyeLookDownRight", 1.0)]),
    ("eyeWide", &[("eyeWideLeft", 1.0), ("eyeWideRight", 1.0)]),
    ("eyeSquint", &[("eyeSquintLeft", 1.0), ("eyeSquintRight", 1.0)]),
    ("browDownLeft", &[("browDownLeft", 1.0)]),
    ("browDownRight", &[("browDownRight", 1.0)]),
    ("browInnerUp", &[("browInnerUp", 1.0)]),
    ("browOuterUpLeft", &[("browOuterUpLeft", 1.0)]),
    ("browOuterUpRight", &[("browOuterUpRight", 1.0)]),
    ("cheekSquint", &[("cheekSquintLeft", 1.0), ("cheekSquintRight", 1.0)]),
    ("noseSneer", &[("noseSneerLeft", 1.0), ("noseSneerRight", 1.0)]),
    ("jawOpen", &[("jawOpen", 1.0)]),
    ("mouthSmileLeft", &[("mouthSmileLeft", 1.0)]),
    ("mouthSmileRight", &[("mouthSmileRight", 1.0)]),
    ("mouthFrown", &[("mouthFrownLeft", 1.0), ("mouthFrownRight", 1.0)]),
    ("mouthStretch", &[("mouthStretchLeft", 1.0), ("mouthStretchRight", 1.0)]),
    ("mouthPress", &[("mouthPressLeft", 1.0), ("mouthPressRight", 1.0)]),
    ("mouthPucker", &[("mouthPucker", 1.0)]),
    ("mouthFunnel", &[("mouthFunnel", 1.0)]),
    ("mouthUpperUp", &[("mouthUpperUpLeft", 1.0), ("mouthUpperUpRight", 1.0)]),
    ("mouthLowerDown", &[("mouthLowerDownLeft", 1.0), ("mouthLowerDownRight", 1.0)]),
    ("mouthShrugLower", &[("mouthShrugLower", 1.0)]),
    ("mouthRoll", &[("mouthRollLower", 1.0), ("mouthRollUpper", 1.0)]),
];
/// How far the eyes turn at the full weight of a look, in radians: to the sides, up and down.
pub const LOOK: (f32, f32) = (0.52, 0.40);

/// One round of Catmull and Clark: every face becomes four, and what was angular round.
pub fn finer(points: usize, quads: &[[u32; 4]]) -> (Vec<Stencil>, Vec<[u32; 4]>) {
    let mut out: Vec<Stencil> = vec![vec![]; points];
    let mut of = |s: HashMap<u32, f32>| { let mut s: Stencil = s.into_iter().collect(); s.sort_unstable_by_key(|v| v.0); out.push(s); out.len() as u32 - 1 };
    let corners = |q: &[u32; 4]| if q[2] == q[3] { q[..3].to_vec() } else { q.to_vec() };
    let mut middle = vec![];
    // The faces on both sides of every edge, in the order in which edges first come.
    let (mut edges, mut order): (HashMap<(u32, u32), Vec<usize>>, Vec<(u32, u32)>) = Default::default();
    for (f, q) in quads.iter().enumerate() {
        let c = corners(q);
        middle.push(of(c.iter().map(|&i| (i, 1.0 / c.len() as f32)).collect()));
        for (k, &a) in c.iter().enumerate() {
            let b = c[(k + 1) % c.len()];
            let e = (a.min(b), a.max(b));
            edges.entry(e).or_insert_with(|| { order.push(e); vec![] }).push(f);
        }
    }
    let share = |s: &mut HashMap<u32, f32>, f: usize, k: f32| { let c = corners(&quads[f]); let n = c.len() as f32; for i in c { *s.entry(i).or_default() += k / n; } };
    let mut half: HashMap<(u32, u32), u32> = HashMap::new();
    let mut around: Vec<(Vec<usize>, Vec<u32>, Vec<u32>)> = vec![Default::default(); points];
    for &(a, b) in &order {
        let faces = &edges[&(a, b)];
        let mut s = HashMap::new();
        if faces.len() == 2 {
            s.insert(a, 0.25);
            s.insert(b, 0.25);
            faces.iter().for_each(|&f| share(&mut s, f, 0.25));
        } else {
            s.insert(a, 0.5);
            s.insert(b, 0.5);
        }
        half.insert((a, b), of(s));
        for (i, o) in [(a, b), (b, a)] { let n = &mut around[i as usize]; n.1.push(o); if faces.len() != 2 { n.2.push(o); } }
    }
    for (f, q) in quads.iter().enumerate() { for i in corners(q) { around[i as usize].0.push(f); } }
    for (i, (faces, near, rim)) in around.iter().enumerate() {
        let mut s = HashMap::new();
        let i = i as u32;
        if !rim.is_empty() {
            s.insert(i, 0.75);
            rim.iter().for_each(|o| *s.entry(*o).or_default() += 0.25 / rim.len() as f32);
        } else if !near.is_empty() {
            let n = near.len() as f32;
            s.insert(i, (n - 3.0) / n + 1.0 / n);
            near.iter().for_each(|o| *s.entry(*o).or_default() += 1.0 / (n * n));
            faces.iter().for_each(|&f| share(&mut s, f, 1.0 / (n * faces.len() as f32)));
        } else {
            s.insert(i, 1.0);
        }
        let mut s: Stencil = s.into_iter().collect();
        s.sort_unstable_by_key(|v| v.0);
        out[i as usize] = s;
    }
    let mut fine = vec![];
    for (f, q) in quads.iter().enumerate() {
        let c = corners(q);
        let n = c.len();
        let at = |a: u32, b: u32| half[&(a.min(b), a.max(b))];
        for k in 0..n { fine.push([c[k], at(c[k], c[(k + 1) % n]), middle[f], at(c[(k + n - 1) % n], c[k])]); }
    }
    (out, fine)
}

/// The skin of a head, or one that rides on it.
#[derive(Default)]
pub struct Skin {
    pub p: Vec<Vec3>,
    pub n: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
    pub stencil: Vec<Stencil>,
}

impl Skin {
    /// `quads` of the body, made finer. Points that no face needs stay out.
    pub fn new(body: &[Vec3], quads: &[[u32; 4]]) -> Skin {
        let mut number: HashMap<u32, u32> = HashMap::new();
        let mut from: Vec<u32> = vec![];
        let own: Vec<[u32; 4]> = quads.iter().map(|q| q.map(|i| *number.entry(i).or_insert_with(|| { from.push(i); from.len() as u32 - 1 }))).collect();
        let (mut stencil, fine) = finer(from.len(), &own);
        stencil.iter_mut().flatten().for_each(|s| s.0 = from[s.0 as usize]);
        let p: Vec<Vec3> = stencil.iter().map(|s| s.iter().map(|(i, w)| body[*i as usize] * *w).sum()).collect();
        let tris = crate::net::cut(&p, &fine);
        let n = normals(&p, &tris);
        Skin { p, n, tris, stencil }
    }
    /// The place on it that is nearest to each of `at`: a triangle and the shares of its corners.
    pub fn finder(&self, cell: f32) -> Finder { Finder::new(&self.p, &self.tris, cell) }
}

pub fn normals(p: &[Vec3], tris: &[[u32; 3]]) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; p.len()];
    for t in tris {
        let [a, b, c] = t.map(|i| p[i as usize]);
        let area = (b - a).cross(c - a);
        t.iter().for_each(|&i| n[i as usize] += area);
    }
    n.into_iter().map(|n| n.normalize_or(Vec3::Y)).collect()
}

/// The face seen from the front as a map, to find the skin below a brow.
pub struct Front {
    lo: Vec2,
    cell: f32,
    wide: usize,
    high: usize,
    /// Depth, triangle and shares of its corners.
    at: Vec<(f32, u32, [f32; 3])>,
}

impl Front {
    pub fn new(skin: &Skin, lo: Vec2, hi: Vec2, cell: f32) -> Front {
        let (wide, high) = (((hi.x - lo.x) / cell) as usize + 1, ((hi.y - lo.y) / cell) as usize + 1);
        let mut at = vec![(f32::MIN, u32::MAX, [0.0; 3]); wide * high];
        for (k, t) in skin.tris.iter().enumerate() {
            let v = t.map(|i| skin.p[i as usize]);
            let q = v.map(|p| (vec2(p.x, p.y) - lo) / cell);
            let area = (q[1] - q[0]).perp_dot(q[2] - q[0]);
            let (a, b) = (q[0].min(q[1]).min(q[2]).max(Vec2::ZERO), q[0].max(q[1]).max(q[2]));
            if area <= 1e-9 { continue }
            for y in a.y as usize..=(b.y.max(0.0) as usize).min(high - 1) {
                for x in a.x as usize..=(b.x.max(0.0) as usize).min(wide - 1) {
                    let c = vec2(x as f32, y as f32);
                    let w = [(q[1] - c).perp_dot(q[2] - c) / area, (q[2] - c).perp_dot(q[0] - c) / area, (q[0] - c).perp_dot(q[1] - c) / area];
                    if w.iter().any(|w| *w < -0.001) { continue }
                    let z = v[0].z * w[0] + v[1].z * w[1] + v[2].z * w[2];
                    let cell = &mut at[y * wide + x];
                    if z > cell.0 { *cell = (z, k as u32, w); }
                }
            }
        }
        Front { lo, cell, wide, high, at }
    }
    pub fn find(&self, x: f32, y: f32) -> Option<(usize, [f32; 3])> {
        let q = ((vec2(x, y) - self.lo) / self.cell).round();
        if q.x < 0.0 || q.y < 0.0 || q.x as usize >= self.wide || q.y as usize >= self.high { return None }
        let c = self.at[q.y as usize * self.wide + q.x as usize];
        (c.1 != u32::MAX).then_some((c.1 as usize, c.2))
    }
}

/// What moves a corner when the face moves.
#[derive(Clone, Copy)]
pub enum On {
    /// A point of the skin.
    Point(u32),
    /// A place on the skin, and how far out along a hair, 0 to 1, for a lash that sinks with its lid.
    Skin([u32; 3], [f32; 3], f32),
    /// A point of the body itself: teeth and tongue.
    Body(u32),
    /// The front of the left (0) or right (1) eye, which turns.
    Eye(usize),
    Still,
}

/// How far every corner moves with each shape: places and directions.
pub struct Moves {
    pub name: &'static str,
    pub p: Vec<Vec3>,
    pub n: Vec<Vec3>,
}

/// `moved` gives how far the points of the body go with a shape of face capture. `eye`: middle of each ball and its size.
pub fn moves(skin: &Skin, corners: &[Vertex], on: &[On], moved: &dyn Fn(&str) -> Vec<Vec3>, eye: [Vec3; 2], ball: f32) -> Vec<Moves> {
    let along = |body: &[Vec3]| -> Vec<Vec3> { skin.stencil.iter().map(|s| s.iter().map(|(i, w)| body[*i as usize] * *w).sum()).collect() };
    let mut closed = vec![];
    SHAPES.iter().map(|&(name, from)| {
        let mut whole: Vec<Vec3> = vec![];
        for (one, w) in from { let m = moved(one); whole.resize(m.len(), Vec3::ZERO); whole.iter_mut().zip(m).for_each(|(a, m)| *a += m * *w); }
        let mut d = if whole.is_empty() { vec![Vec3::ZERO; skin.p.len()] } else { along(&whole) };
        if name == "eyeBlink" {
            // A closed lid lies on the ball.
            for (d, &p) in d.iter_mut().zip(&skin.p) { if d.length() > 1e-5 { *d += out_of(p + *d, eye, ball * 1.012) } }
            closed = d.clone();
        }
        if name == "eyeBlinkHalf" {
            for ((d, &p), c) in d.iter_mut().zip(&skin.p).zip(&closed) {
                if c.length() < 1e-5 { continue }
                let near = eye.iter().map(|e| p.distance(*e)).fold(f32::MAX, f32::min).min(eye.iter().map(|e| (p + *c).distance(*e)).fold(f32::MAX, f32::min));
                *d = out_of(p + *c * 0.5, eye, near.clamp(ball * 1.012, ball * 1.12));
            }
        }
        let turn = match name { "eyeLookLeft" => Some((Vec3::Y, LOOK.0)), "eyeLookRight" => Some((Vec3::Y, -LOOK.0)), "eyeLookUp" => Some((Vec3::X, -LOOK.1)), "eyeLookDown" => Some((Vec3::X, LOOK.1)), _ => None };
        let bent: Vec<Vec3> = skin.p.iter().zip(&d).map(|(p, d)| *p + *d).collect();
        let n: Vec<Vec3> = normals(&bent, &skin.tris).into_iter().zip(&skin.n).map(|(b, a)| b - *a).collect();
        let (mut mp, mut mn) = (Vec::with_capacity(corners.len()), Vec::with_capacity(corners.len()));
        for (c, on) in corners.iter().zip(on) {
            let (a, b) = match *on {
                On::Point(i) => (d[i as usize], n[i as usize]),
                On::Skin(t, s, far) => {
                    let mix = |v: &[Vec3]| (0..3).map(|k| v[t[k] as usize] * s[k]).sum::<Vec3>();
                    let sink = if name == "eyeBlink" { vec3(0.0, -0.0075, -0.001) * far } else { Vec3::ZERO };
                    (mix(&d) + sink, Vec3::ZERO)
                }
                On::Eye(e) => turn.map_or((Vec3::ZERO, Vec3::ZERO), |(axis, a)| { let q = spin(axis, a); (q * (c.p - eye[e]) - (c.p - eye[e]), q * c.n - c.n) }),
                On::Body(i) => (whole.get(i as usize).copied().unwrap_or(Vec3::ZERO), Vec3::ZERO),
                On::Still => (Vec3::ZERO, Vec3::ZERO),
            };
            mp.push(a);
            mn.push(b);
        }
        Moves { name, p: mp, n: mn }
    }).collect()
}

/// The way out of the ball of the nearer eye, for places inside of it.
fn out_of(p: Vec3, eye: [Vec3; 2], ball: f32) -> Vec3 {
    let e = if p.distance(eye[0]) < p.distance(eye[1]) { eye[0] } else { eye[1] };
    let r = p - e;
    if r.z > 0.0 && r.length() < ball { r.normalize_or(Vec3::Z) * (ball - r.length()) } else { Vec3::ZERO }
}

/// An iris with its pupil and the white around it, looked at from the front. `r`: 1 is the edge of the iris.
pub fn iris(at: Vec2, color: Vec3, white: Vec3, seed: u32) -> (Vec3, f32) {
    let (r, a) = (at.length(), libm::atan2f(at.y, at.x));
    let fibre = Noise { cell: vec2(TAU / 64.0, 0.6), seed: seed + 61, octaves: 3, wrap: 64 }.at(a + PI, r * 1.3);
    let folds = Noise { cell: vec2(TAU / 14.0, 0.35), seed: seed + 62, octaves: 2, wrap: 14 }.at(a + PI, r + 3.0);
    // Lighter round the pupil, darker towards the rim, with a dark ring at the edge.
    let mut c = color * (0.75 + 0.95 * fibre) * (0.85 + 0.45 * folds);
    c = c.lerp(vec3(0.30, 0.17, 0.06) * (color.length() * 1.5 + 0.12), 0.45 * step(0.62, 0.36, r + 0.12 * (fibre - 0.5)));
    c *= 1.0 - 0.72 * step(0.72, 1.0, r);
    c = c.lerp(Vec3::splat(0.003), step(0.40, 0.345, r));
    // The white is never white: veins and a warm edge.
    let vein = Noise { cell: vec2(TAU / 22.0, 1.3), seed: seed + 63, octaves: 3, wrap: 22 }.at(a + PI, r);
    let mut w = white * (0.96 + 0.08 * folds);
    w = w.lerp(vec3(0.42, 0.10, 0.07), 0.42 * step(0.035, 0.0, (vein - 0.5).abs()) * step(1.5, 2.8, r) + 0.10 * step(1.6, 2.6, r));
    let on = step(1.07, 0.94, r);
    (w.lerp(c, on), on)
}
