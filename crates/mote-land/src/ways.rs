//! Roads, streets and paths as one surface: how far a place is from the edge of all of them together.
//!
//! A bent road is one line and has one edge. Where different lines meet, their edges melt into each other, so a
//! junction is round and nothing in it says which of them was there first.

use crate::bins::to_line;
use crate::built::Built;
use crate::noise::{lerp, smoothstep};
use mote_core::glam::DVec2;

/// Metres around a junction in which edges melt into each other.
const MELTS: f32 = 0.7;
/// Farther than this from a line nothing of it is seen.
pub(crate) const BESIDE: f64 = 7.0;
/// Metres from the edge to where the ground beside a road has its own height again.
pub(crate) const RISES: f32 = 2.2;

/// A straight piece. Its width, its kind and how deep it is worn can change along it.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub a: DVec2,
    pub b: DVec2,
    pub half: [f32; 2],
    /// 0 a track of earth, 1 a road, 2 rails.
    pub kind: [f32; 2],
    pub deep: [f32; 2],
}

/// What a place is to the roads around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Metres to the edge, below 0 on the road.
    pub edge: f32,
    pub kind: f32,
    /// Metres that wheels and feet have worn it down, or that it rises beside them.
    pub rise: f32,
}

struct Line {
    of: u64,
    lo: DVec2,
    hi: DVec2,
    pieces: Vec<Piece>,
}

/// The lines near an area.
#[derive(Default)]
pub struct Ways {
    lines: Vec<Line>,
    /// Decks that a game lays over them. No wheel wears down the ground there, nor right before them, or a step would remain.
    pub(crate) decks: Vec<Built>,
}

impl Ways {
    /// Pieces with the same `of` are one line.
    pub fn add(&mut self, of: u64, p: Piece) {
        let far = p.half[0].max(p.half[1]).max(0.0) as f64 + BESIDE;
        let (lo, hi) = (p.a.min(p.b) - far, p.a.max(p.b) + far);
        match self.lines.iter_mut().find(|l| l.of == of) {
            Some(l) => {
                (l.lo, l.hi) = (l.lo.min(lo), l.hi.max(hi));
                l.pieces.push(p);
            }
            None => self.lines.push(Line { of, lo, hi, pieces: vec![p] }),
        }
    }

    /// None where no road is near.
    pub fn at(&self, p: DVec2) -> Option<Spot> {
        // The sum of many exponentials is a smooth minimum in which the order does not matter.
        let (mut sum, mut kind, mut deep, mut least) = (0.0f32, 0.0, 0.0, f32::MAX);
        let mut rails: Option<f32> = None;
        for l in self.lines.iter().filter(|l| p.cmpge(l.lo).all() && p.cmple(l.hi).all()) {
            let mut best = (f32::MAX, 0.0, 0.0);
            for w in &l.pieces {
                let (d, t) = to_line(p, w.a, w.b);
                let d = d - lerp(w.half[0], w.half[1], t);
                if d < best.0 {
                    best = (d, lerp(w.kind[0], w.kind[1], t), lerp(w.deep[0], w.deep[1], t));
                }
            }
            if best.1 > 1.5 {
                rails = Some(rails.map_or(best.0, |r| r.min(best.0)));
                continue;
            }
            let share = libm::expf(-(best.0 / MELTS).clamp(-60.0, 60.0));
            sum += share;
            kind += share * best.1;
            deep += share * best.2;
            least = least.min(best.0);
        }
        let road = (sum > 0.0).then(|| (-MELTS * libm::logf(sum), kind / sum, deep / sum)).map(|(d, k, w)| (if least > 30.0 { least } else { d }, k, w));
        match (road, rails) {
            (Some((edge, kind, deep)), r) if r.is_none_or(|r| edge < r) => Some(Spot { edge, kind, rise: profile(edge) * deep * self.open(p) }),
            (_, Some(r)) => Some(Spot { edge: r, kind: 2.0, rise: 0.0 }),
            _ => None,
        }
    }

    /// 0 on a deck, 1 from three metres beside it.
    fn open(&self, p: DVec2) -> f32 {
        self.decks.iter().map(|d| smoothstep(0.3, 3.0, d.distance(p))).fold(1.0, f32::min)
    }
}

/// Worn down in the middle, and what was pushed aside lies along the edge.
fn profile(edge: f32) -> f32 {
    smoothstep(-0.5, 0.6, edge) * smoothstep(RISES, 0.6, edge) * 0.13 - smoothstep(0.25, -1.1, edge) * 0.17
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(a: (f64, f64), b: (f64, f64), half: f32) -> Piece {
        Piece { a: a.into(), b: b.into(), half: [half; 2], kind: [1.0; 2], deep: [1.0; 2] }
    }

    #[test]
    fn a_line_has_one_edge_and_a_junction_is_round() {
        let mut w = Ways::default();
        w.add(1, piece((-20.0, 0.0), (0.0, 0.0), 2.0));
        w.add(1, piece((0.0, 0.0), (20.0, 0.0), 2.0));
        let at = |w: &Ways, x: f64, z: f64| w.at(DVec2::new(x, z)).unwrap();
        // No thicker where two pieces of it join.
        assert!((at(&w, 0.0, 2.0).edge - at(&w, -9.0, 2.0).edge).abs() < 1e-3);
        assert!(at(&w, 0.0, 0.0).rise < -0.1 && at(&w, 0.0, 2.7).rise > 0.05);
        w.add(2, piece((0.0, 0.0), (0.0, 20.0), 2.0));
        // The inner corner is filled, and across the edges nothing jumps.
        assert!(at(&w, 2.2, 2.2).edge < -0.1);
        for i in 0..400 {
            let (x, z) = (i as f64 * 0.02 - 4.0, 2.1);
            assert!((at(&w, x, z).edge - at(&w, x + 0.02, z).edge).abs() < 0.03);
        }
        assert_eq!(w.at(DVec2::new(0.0, 60.0)), None);
        // On a deck and at its end the road is as high as the deck, and a little way before it worn as ever.
        let before = at(&w, -10.0, 0.0).rise;
        w.decks.push(Built::Deck { at: DVec2::new(-20.0, 0.0), half: DVec2::new(5.0, 4.0), along: DVec2::X, y: 0.0 });
        assert!(at(&w, -16.0, 0.0).rise == 0.0 && at(&w, -15.0, 0.0).rise == 0.0 && before < -0.1);
        assert_eq!(at(&w, -10.0, 0.0).rise, before);
    }
}
