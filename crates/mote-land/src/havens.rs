//! Harbours at places of the mainland that ask for one with `quay`: a quay of masonry along the shore, a mole from one
//! end of it, two jetties, the ground filled up behind it and paved ways down from the streets.

use crate::ground::{For, Land};
use crate::island::{Masonry, Strip};
use crate::noise::smoothstep;
use crate::town::Street;
use mote_core::glam::DVec2;

/// Height of a quay above the sea.
pub const TOP: f32 = 1.7;
/// Half the width of a quay. Wider than a mole, so that neither blocks nor stairs stand before it.
const HALF: f64 = 4.0;
/// Metres along the shore of one straight piece, and how many there may be on each side of the middle one.
const PIECE: f64 = 40.0;
const SIDE: i32 = 3;
/// How far behind the line where the filled ground ends the land rises or falls to its own height.
const RISE: f32 = 26.0;
/// The ground is paved so far behind the back of a quay.
const PAVED: f32 = 10.0;
/// Half the side of the square around a place that is searched for its shore.
const SEARCH: f64 = 720.0;
const STEP: f64 = 6.0;

pub struct Haven {
    /// The place it belongs to, an index of `Network::sites`.
    pub site: usize,
    /// Which way the open sea lies.
    pub out: DVec2,
    /// The middle line of the quay, from one end to the other.
    pub quay: Vec<DVec2>,
    /// At each of its points, how far behind the back of the quay the sea came.
    pub back: Vec<f32>,
    /// The end of the mole, where a light stands.
    pub head: DVec2,
    /// The outer ends of the jetties.
    pub jetties: Vec<DVec2>,
    pub masonry: Masonry,
}

impl Haven {
    /// How far a point lies behind the quay, how far to the side of it, and how far the sea came behind it there.
    /// `None` before it.
    fn behind(&self, p: DVec2) -> Option<(f32, f32, f32)> {
        let along = self.out.perp();
        let u = |q: DVec2| (q - self.quay[0]).dot(along);
        let (first, last) = (u(self.quay[0]), u(self.quay[self.quay.len() - 1]));
        let (lo, hi) = (first.min(last), first.max(last));
        let at = u(p);
        let k = (0..self.quay.len() - 1).find(|k| at.clamp(lo, hi) <= u(self.quay[k + 1]).max(u(self.quay[*k])) + 1e-6)?;
        let (a, b) = (self.quay[k], self.quay[k + 1]);
        let t = ((at.clamp(lo, hi) - u(a)) / (u(b) - u(a))).clamp(0.0, 1.0);
        let w = -(p - a.lerp(b, t)).dot(self.out);
        (w > 0.0).then(|| (w as f32 - HALF as f32, (lo - at).max(at - hi).max(0.0) as f32, self.back[k] + (self.back[k + 1] - self.back[k]) * t as f32))
    }

    /// What the ground is at a point, from what it would be without the harbour, and how much of it is paved.
    pub(crate) fn ground(&self, p: DVec2, height: f32) -> Option<(f32, f32)> {
        let (w, side, back) = self.behind(p)?;
        if w > back + RISE {
            return None;
        }
        // Land to the sides of it keeps its shape, and passes over into the filled ground. Water ends at a wall.
        let share = if height > 0.5 { smoothstep(14.0, 0.0, side) } else if side > 0.0 { 0.0 } else { 1.0 };
        let own = smoothstep(back.max(0.0), back.max(0.0) + RISE, w);
        let y = TOP + (height - TOP) * own;
        (share > 0.0).then(|| (height + (y - height) * share, smoothstep(PAVED, PAVED - 3.0, w) * share))
    }
}

/// A harbour for every place of the mainland that asks for one and has a shore that takes it.
pub(crate) fn build(land: &Land) -> (Vec<Haven>, Vec<Street>) {
    let (mut havens, mut ways) = (vec![], vec![]);
    for (i, site) in land.network.sites.iter().enumerate() {
        if !land.recipe.places[site.place].quay {
            continue;
        }
        if let Some(h) = harbour(land, i) {
            ways.extend(ways_to(land, &h));
            havens.push(h);
        }
    }
    (havens, ways)
}

fn harbour(land: &Land, site: usize) -> Option<Haven> {
    let town = land.network.sites[site].at;
    let n = (2.0 * SEARCH / STEP) as usize + 1;
    let s = land.surface(town - DVec2::splat(SEARCH), STEP, n, For::Sight);
    let height = |p: DVec2| s.value(&s.height, p);
    let sea = |p: DVec2| height(p) < -0.4 && s.value(&s.river, p) > 40.0;
    // Points of the open sea, the nearest to the town first.
    let mut open: Vec<DVec2> = (0..n * n).step_by(3).map(|k| s.at + DVec2::new((k % n) as f64, (k / n) as f64) * STEP).filter(|p| sea(*p)).collect();
    open.sort_by(|a, b| a.distance(town).total_cmp(&b.distance(town)));
    let ways: Vec<DVec2> = (0..24).map(|k| { let (sin, cos) = libm::sincos(k as f64 / 24.0 * std::f64::consts::TAU); DVec2::new(cos, sin) }).collect();
    let mut tried: Vec<DVec2> = vec![];
    for p in open {
        if tried.iter().any(|t| t.distance(p) < 80.0) {
            continue;
        }
        let found: Vec<DVec2> = ways.iter().flat_map(|w| [40.0, 80.0, 120.0].map(|far| (*w, p + *w * far))).filter(|(_, q)| sea(*q)).map(|(w, _)| w).collect();
        if found.len() < 30 {
            continue;
        }
        tried.push(p);
        if let Some(h) = along_shore(&s, site, p, found.iter().sum::<DVec2>().normalize_or(DVec2::Y)) {
            return Some(h);
        }
        if tried.len() > 12 {
            break;
        }
    }
    None
}

/// A quay in straight pieces before the shore that lies behind a point of the sea.
fn along_shore(s: &crate::ground::Surface, site: usize, from: DVec2, out: DVec2) -> Option<Haven> {
    let along = out.perp();
    let height = |p: DVec2| s.value(&s.height, p);
    let at = |u: f64, v: f64| from + along * u + out * v;
    // Where the land begins on a line from the sea to it: how far out, seen from `from`.
    let shore = |u: f64| {
        let mut v = 0.0;
        while height(at(u, v)) > 0.2 {
            v += 2.0;
            if v > 80.0 {
                return None;
            }
        }
        while v > -220.0 {
            v -= 1.0;
            if s.value(&s.river, at(u, v)) < 30.0 {
                return None;
            }
            if height(at(u, v)) > 0.2 {
                return Some(v);
            }
        }
        None
    };
    // The farthest and the nearest the land comes out along one piece.
    let piece = |k: i32| {
        let mut ends = (f64::MIN, f64::MAX);
        for j in 0..=10 {
            let v = shore((k as f64 - 0.5) * PIECE + j as f64 * PIECE / 10.0)?;
            ends = (ends.0.max(v), ends.1.min(v));
        }
        (ends.0 - ends.1 <= 50.0).then_some(ends)
    };
    let middle = piece(0)?;
    let mut pieces = std::collections::VecDeque::from([middle]);
    let (mut first, mut last) = (0, 0);
    for k in 1..=SIDE {
        for side in [-1, 1] {
            let (next, end) = if side < 0 { (pieces[0], &mut first) } else { (pieces[pieces.len() - 1], &mut last) };
            if *end != side * (k - 1) {
                continue;
            }
            let Some(p) = piece(side * k).filter(|p| (p.0 - next.0).abs() <= 22.0) else { continue };
            *end = side * k;
            if side < 0 { pieces.push_front(p) } else { pieces.push_back(p) }
        }
    }
    if pieces.len() < 2 {
        return None;
    }
    // Where two pieces meet the line lies before both, so every piece lies before all of its shore.
    let joints: Vec<(f64, f64)> = (0..=pieces.len()).map(|j| {
        let both = [j.checked_sub(1), (j < pieces.len()).then_some(j)];
        let v = both.iter().flatten().map(|k| pieces[*k].0).fold(f64::MIN, f64::max) + HALF + 0.5;
        let back = both.iter().flatten().map(|k| v - HALF - pieces[*k].1).fold(0.0, f64::max);
        (v, back)
    }).collect();
    let u = |j: usize| (first as f64 - 0.5 + j as f64) * PIECE;
    let quay: Vec<DVec2> = joints.iter().enumerate().map(|(j, v)| at(u(j), v.0)).collect();
    let back: Vec<f32> = joints.iter().map(|v| v.1 as f32).collect();
    let middle = from + out * joints.iter().map(|v| v.0).sum::<f64>() / joints.len() as f64;
    let strip = |a: DVec2, b: DVec2, half: f64, y: f32| Strip { a: (a - middle).into(), b: (b - middle).into(), half: half as f32, y };
    let mut strips: Vec<Strip> = quay.windows(2).map(|w| strip(w[0], w[1], HALF, TOP)).collect();
    // Walls that close the filled ground at both ends.
    for (end, back) in [(quay[0], back[0]), (quay[quay.len() - 1], back[back.len() - 1])] {
        strips.push(strip(end + out * 2.0, end - out * (back as f64 + HALF + 6.0), 1.8, TOP - 0.01));
    }
    // The mole goes out from the end with deeper water before it, and turns in before the harbour.
    let deep = |e: DVec2| height(e + out * 50.0);
    let (start, toward) = if deep(quay[0]) < deep(quay[quay.len() - 1]) { (quay[0], along) } else { (quay[quay.len() - 1], -along) };
    let elbow = start + out * 48.0 + toward * 3.0;
    let head = elbow + toward * 34.0 + out * 6.0;
    strips.push(strip(start + out * 1.0, elbow, 3.0, TOP - 0.02));
    strips.push(strip(elbow, head, 3.0, TOP - 0.02));
    let mut jetties = vec![];
    let long = quay[0].distance(quay[quay.len() - 1]);
    for share in [0.36, 0.66] {
        let q = at(u(0) + long * share, 0.0);
        // Out from the front of the quay.
        let k = ((long * share / PIECE) as usize).min(quay.len() - 2);
        let t = (q - quay[k]).dot(along) / PIECE;
        let foot = quay[k].lerp(quay[k + 1], t.clamp(0.0, 1.0));
        let tip = foot + out * (HALF + 20.0);
        strips.push(strip(foot + out * HALF, tip, 2.0, TOP - 0.03));
        jetties.push(tip);
    }
    Some(Haven { site, out, quay, back, head, jetties, masonry: Masonry::new(middle, strips) })
}

/// Paved ways down to a quay from the ends of streets of its town.
fn ways_to(land: &Land, h: &Haven) -> Vec<Street> {
    let town = &land.network.sites[h.site];
    let ends: Vec<DVec2> = land.streets.iter().flat_map(|s| [s.a, s.b]).filter(|p| p.distance(town.at) < town.radius as f64 * 1.4).collect();
    let mut all: Vec<Street> = vec![];
    let pieces = h.quay.len() - 1;
    for k in [0, pieces / 2, pieces - 1] {
        let to = h.quay[k].lerp(h.quay[k + 1], 0.5) - h.out * HALF;
        let clear = |a: DVec2| {
            let steps = (a.distance(to) / 3.0).ceil().max(1.0) as usize;
            (0..=steps).all(|i| {
                let p = a.lerp(to, i as f64 / steps as f64);
                land.near_houses.at(p).iter().all(|j| land.houses[*j as usize].distance(p) > 3.5) && land.height(p) > 0.4 || h.ground(p, 0.0).is_some()
            })
        };
        let near = ends.iter().copied().filter(|a| a.distance(to) < 260.0 && clear(*a)).min_by(|a, b| a.distance(to).total_cmp(&b.distance(to)));
        if let Some(a) = near.filter(|a| all.iter().all(|w| w.a.distance(*a) > 1.0)) {
            all.push(Street { a, b: to, half: 3.0, walk: 0.0 });
        }
    }
    all
}
