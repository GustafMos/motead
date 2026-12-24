//! Fur that stands out of the skin: small leaves with a frayed end, lit like the body under them.

use super::coat::{cloud, flow};
use super::form::Part;
use super::shape::{Pull, Shape};
use super::skin::{Skin, pulls};
use crate::maths::*;

/// Kinds of tufts in the picture.
pub const KINDS: usize = 4;

pub struct Leaf {
    /// Root left and right, tip right and left.
    pub p: [Vec3; 4],
    pub n: Vec3,
    /// Where it grows, for the color.
    pub at: Vec3,
    pub kind: usize,
    pub tone: f32,
    pub pull: Pull,
    /// Grows on the mane or the tail of a horse, or under the chin of a goat.
    pub mane: bool,
}

/// How dense and how long fur is at a place, 1 = as on the back.
fn growth(s: &Shape, q: Vec3, n: Vec3, part: Part, horse: bool, wool: bool, fur: f32) -> (f32, f32) {
    let h = q.y / s.back;
    let behind = step(0.1, -0.7, n.z);
    if horse {
        // Only long hair around the hoofs: the coat itself is too short to stand out.
        return if matches!(part, Part::Fore | Part::Hind) { (step(0.17, 0.13, h) * step(0.055, 0.075, h), 1.0) } else { (0.0, 1.0) };
    }
    let head = s.head.local(vec3(q.x.abs(), q.y, q.z));
    // Wool ends behind the face and above the knees.
    if wool { return match part { Part::Ear | Part::Jaw => (0.0, 1.0), Part::Head => (1.6 * step(0.045, 0.015, head.z), 0.7), Part::Fore | Part::Hind => (1.2 * step(0.30, 0.38, h), 0.60), _ => (1.3, 0.66) } }
    // A short coat stands up only where hair is longest: cheeks, throat, belly, the back of the thighs, the tail.
    // A bison is shaggy in front and smooth behind.
    let short = if s.cape { step(0.28, 0.02, q.z + if part == Part::Hind { -1.0 } else { 0.0 }) } else { step(0.6, 0.3, fur) };
    let (much, size) = match part {
        Part::Ear | Part::Jaw => (0.0, 1.0),
        Part::Head => (1.6 * step(0.15, 0.09, head.z) * (0.5 + 0.5 * step(0.04, -0.01, head.y)), 0.50 + 0.35 * step(0.0, -0.05, head.y) * step(0.11, 0.05, head.z)),
        Part::Neck => (1.5, 1.15),
        Part::Trunk => (1.0 + 0.4 * step(0.3, -0.6, n.y), 0.80 + 0.25 * step(0.3, -0.6, n.y)),
        Part::Tail => (1.8, 1.05),
        Part::Fore => if h > 0.5 { (1.0, 0.8) } else { ((0.5 + 1.1 * behind) * step(0.10, 0.18, h), 0.50) },
        Part::Hind => if h > 0.42 { (1.0 + 0.8 * behind, 0.8 + 0.35 * behind) } else { ((0.5 + 0.9 * behind) * step(0.10, 0.18, h), 0.50) },
    };
    let keep = match part {
        Part::Head if s.cape => 1.0,
        Part::Head => step(0.0, -0.03, head.y),
        Part::Trunk | Part::Neck => (step(0.0, -0.5, n.y) * step(0.0, 0.2, q.z)).max(step(0.3, 0.8, n.z)),
        Part::Fore | Part::Hind => behind,
        _ => 1.0,
    };
    let keep = if s.cape && part != Part::Tail && q.z < 0.0 { 0.10 * keep } else { keep };
    // The legs of a bear are as shaggy as the rest, those of a bison down to the knees.
    let (much, size) = match part {
        Part::Fore | Part::Hind if s.claws => (1.5 * step(0.07, 0.16, h), if h > 0.42 { 1.0 } else { 0.72 }),
        Part::Head if s.cape => (2.0 * step(0.26, 0.20, head.z), 0.50 + 0.35 * step(0.16, 0.06, head.z)),
        Part::Fore if s.cape => (2.2 * step(0.21, 0.27, h), 0.95),
        _ => (much, size),
    };
    // None in the fold between belly and thigh, where it would stick out when the animal sits.
    let fold = if part == Part::Trunk || part == Part::Hind { step(0.10, 0.03, s.body.lofts.iter().filter(|l| l.part == if part == Part::Hind { Part::Trunk } else { Part::Hind }).map(|l| l.hit(vec3(q.x.abs(), q.y, q.z)).d).fold(f32::MAX, f32::min)) * step(-0.12, -0.2, q.z) * step(0.75, 0.62, h) } else { 0.0 };
    (much * (1.0 - short * (1.0 - keep)) * (1.0 - fold), size)
}

/// `count` leaves, spread evenly over the skin; `fur` is 0 for a short coat .. 1 for a long one.
pub fn leaves(s: &Shape, skin: &Skin, seed: u32, count: usize, fur: f32, horse: bool, wool: bool) -> Vec<Leaf> {
    let mut rng = Rng::new(seed, 611);
    let long = if horse { 0.05 } else { 0.038 + 0.055 * fur };
    // A short coat lies flat.
    let loose = if horse { 0.8 } else { (0.10 + 0.95 * powf(fur, 1.7)).min(1.0) };
    let corner = |t: &[u32; 3]| t.map(|i| skin.p[i as usize]);
    let kinds: Vec<(Part, f32, f32)> = skin.tris.iter().map(|t| {
        let [a, b, c] = corner(t);
        let q = (a + b + c) / 3.0;
        let n = (b - a).cross(c - a);
        let part = s.body.parts(q).first().map_or(Part::Trunk, |f| f.0.part);
        let (much, size) = growth(s, q, n.normalize_or(Vec3::Y), part, horse, wool, fur);
        (part, much * n.length() * 0.5 / (size * size), size)
    }).collect();
    let all: f32 = kinds.iter().map(|k| k.1).sum();
    let mut out = vec![];
    if all <= 0.0 { return out }
    let (every, mut next, mut sum) = (all / count as f32, all / count as f32 * 0.5, 0.0);
    for (t, &(part, much, size)) in skin.tris.iter().zip(&kinds) {
        sum += much;
        while next < sum {
            next += every;
            let (mut u, mut v) = (rng.range(0.0, 1.0), rng.range(0.0, 1.0));
            if u + v > 1.0 { (u, v) = (1.0 - u, 1.0 - v) }
            let [a, b, c] = corner(t);
            let q = a + (b - a) * u + (c - a) * v;
            let [na, nb, nc] = t.map(|i| skin.n[i as usize]);
            let n = (na + (nb - na) * u + (nc - na) * v).normalize_or(Vec3::Y);
            let way = if part == Part::Tail {
                let w = s.tail.windows(2).min_by(|a, b| (a[0] + a[1] - q * 2.0).length().total_cmp(&(b[0] + b[1] - q * 2.0).length())).expect("a tail");
                w[1] - w[0]
            } else if horse { vec3(0.0, -1.0, -0.25) } else { flow(part, s.head.local(q).y) };
            let way = (way.normalize() - n * way.normalize().dot(n)).normalize_or(Vec3::NEG_Y);
            let across = n.cross(way);
            let turn = if wool { rng.range(-PI, PI) } else { rng.range(-0.38, 0.38) };
            let way = way * cos(turn) + across * sin(turn);
            let lift = rng.range(0.10, 0.40) * loose;
            let dir = way * cos(lift) + n * sin(lift);
            let twist = rng.range(-0.75, 0.75) * loose;
            let side = (n.cross(way) * cos(twist) + n * sin(twist)).normalize();
            let len = long * size * rng.range(0.7, 1.3);
            let wide = len * if wool { rng.range(0.34, 0.48) } else { rng.range(0.23, 0.34) };
            let root = q - n * (0.003 + 0.004 * loose);
            let mirror = q.x < 0.0;
            let w = pulls(s, vec3(q.x.abs(), q.y, q.z));
            // Where a leg folds, stiff leaves would stand out of a short coat like rags, and off a coarse skin they would float.
            let coarse = skin.tris.len() < 3000;
            if (s.sleek || fur < 0.2 || coarse) && matches!(part, Part::Fore | Part::Hind) && w.1[0] < if coarse { 0.995 } else { 0.93 } { continue }
            // The color comes from where the middle of the leaf lies, on the skin.
            let at = q + way * len * 0.45;
            let at = at - s.body.normal(at) * s.body.d(at);
            out.push(Leaf {
                p: [root + side * wide, root - side * wide, root + dir * len - side * wide, root + dir * len + side * wide],
                n: (n + dir * 0.15).normalize(), at, kind: rng.below(KINDS), tone: rng.range(0.94, 1.06), mane: false,
                pull: if mirror { (w.0.map(|b| s.other(b)), w.1) } else { w },
            });
        }
    }
    out
}

/// Loose hair under the chin, longest in the middle and ending in a thin tip.
pub fn beard(s: &Shape, seed: u32, count: usize) -> Vec<Leaf> {
    let mut rng = Rng::new(seed, 613);
    let jaw = s.bone("Jaw");
    (0..count).map(|_| {
        let (along, aside) = (rng.range(-1.0, 1.0f32), rng.range(-1.0, 1.0f32));
        let edge = along * along * 0.55 + aside * aside * 0.45;
        // Down to the skin under the chin.
        let mut root = s.head.place(if s.cape { 0.285 + 0.075 * along } else { 0.222 + 0.036 * along }, if s.cape { -0.09 } else { -0.045 }, if s.cape { 0.034 } else { 0.020 } * aside);
        for _ in 0..12 { root.y += s.body.d(vec3(root.x.abs(), root.y, root.z)).min(0.0) }
        root.y += 0.006;
        let len = s.beard * rng.range(0.075, 0.145) * (1.0 - 0.6 * edge);
        // The strands draw together and hang a little backwards.
        let dir = vec3(-0.16 * aside + rng.range(-0.05, 0.05), -1.0, -0.22 - 0.10 * along + rng.range(-0.06, 0.06)).normalize();
        let turn = rng.range(0.0, PI);
        let side = vec3(cos(turn), 0.0, sin(turn));
        let side = (side - dir * side.dot(dir)).normalize();
        let wide = len * rng.range(0.09, 0.14);
        Leaf {
            p: [root + side * wide, root - side * wide, root + dir * len - side * wide, root + dir * len + side * wide],
            n: vec3(0.7 * aside, 0.25, 0.6).normalize(), at: root + Vec3::Y * 0.01, kind: rng.below(KINDS), tone: rng.range(0.80, 1.10), mane: true,
            pull: ([jaw, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
        }
    }).collect()
}

/// Strands on the locks of a mane, hanging down along them.
pub fn strands(hair: &super::hair::Hair, seed: u32, count: usize) -> Vec<Leaf> {
    let mut rng = Rng::new(seed, 612);
    let area = |t: &[u32; 3]| { let [a, b, c] = t.map(|i| hair.p[i as usize]); (b - a).cross(c - a).length() * 0.5 };
    let all: f32 = hair.tris.iter().map(area).sum();
    let mut out = vec![];
    if all <= 0.0 || count == 0 { return out }
    let (every, mut next, mut sum) = (all / count as f32, all / count as f32 * 0.5, 0.0);
    for t in &hair.tris {
        sum += area(t);
        while next < sum {
            next += every;
            let (mut u, mut v) = (rng.range(0.0, 1.0), rng.range(0.0, 1.0));
            if u + v > 1.0 { (u, v) = (1.0 - u, 1.0 - v) }
            let [a, b, c] = t.map(|i| i as usize);
            let q = hair.p[a] + (hair.p[b] - hair.p[a]) * u + (hair.p[c] - hair.p[a]) * v;
            let n = (hair.n[a] * (1.0 - u - v) + hair.n[b] * u + hair.n[c] * v).normalize_or(Vec3::Y);
            let down = vec3(0.0, -1.0, -0.12);
            let way = (down - n * down.dot(n)).normalize_or(Vec3::NEG_Y);
            let turn = rng.range(-0.22, 0.22);
            let way = way * cos(turn) + n.cross(way) * sin(turn);
            let dir = (way + n * rng.range(0.03, 0.16)).normalize();
            let side = n.cross(way).normalize_or(Vec3::X);
            let len = rng.range(0.08, 0.14);
            // Slender: wisps of hair, not scraps.
            let wide = len * rng.range(0.055, 0.085);
            let root = q - n * 0.004;
            out.push(Leaf {
                p: [root + side * wide, root - side * wide, root + dir * len - side * wide, root + dir * len + side * wide],
                n: (n + dir * 0.15).normalize(), at: q, kind: rng.below(KINDS), tone: rng.range(0.92, 1.12) * hair.tone[a], pull: hair.pull[a], mane: true,
            });
        }
    }
    out
}

/// A tuft: `u` from the root 0 to the tip 1, `v` across it from -1 to 1. Brightness and whether something is there.
pub fn tuft(kind: usize, u: f32, v: f32) -> (f32, f32) {
    let seed = 620 + kind as u32 * 7;
    let mut there: f32 = 0.0;
    for i in 0..7 {
        let r = |k: u32| hash(i, kind as i32, seed + k);
        let end = 0.66 + 0.30 * r(0) - 0.25 * ((i as f32 - 3.0) / 3.0).abs();
        let from = (i as f32 - 3.0) / 4.1;
        // Strands lean together and bend a little.
        let mid = from * (1.0 - 0.30 * u) + (r(1) - 0.5) * 0.28 * u * u;
        let wide = 0.21 * (1.0 - powf((u / end).min(1.0), 1.7)) * step(-0.25 - 0.2 * r(2), 0.30, u);
        there = there.max(step(wide + 0.02, wide - 0.05, (v - mid).abs()) * step(1.0, 0.94, u / end));
    }
    let strand = cloud(vec3(v * 9.0 + 20.0, u * 1.3, kind as f32 * 3.0), seed + 5);
    (0.70 + 0.16 * strand + 0.14 * u, there)
}
