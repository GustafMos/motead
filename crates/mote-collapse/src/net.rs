//! Roads, rivers and walls are nets, and a net is planned before the tiles are chosen: left to chance, streets
//! run beside each other and end nowhere. A set asks for it with `net`.

use crate::set::{opposite, put, At, Set, STEPS};
use crate::solve::{Placed, Rng};
use serde::Deserialize;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Net {
    /// The side that belongs to it.
    pub side: String,
    /// No cell is farther from it than this.
    #[serde(default = "two")]
    pub apart: u32,
    /// How many of its branches come back to it, 0 to 1. The others leave the area or end.
    #[serde(default)]
    pub loops: f64,
}
fn two() -> u32 {
    2
}

fn next(at: At, side: usize) -> At {
    std::array::from_fn(|i| at[i] + STEPS[side][i])
}

struct Plan<'a> {
    net: &'a Net,
    open: BTreeSet<At>,
    /// Sides that must or must not belong to it, because of what stands there.
    fixed: BTreeMap<(At, usize), bool>,
    /// What the ground costs, so that ways bend.
    toll: BTreeMap<At, u64>,
    /// Sides through which it runs, by cell.
    ways: BTreeMap<At, [bool; 4]>,
    rng: Rng,
}

impl Plan<'_> {
    fn unit(&mut self) -> f64 {
        self.rng.unit()
    }
    /// It may leave the area there.
    fn exit(&self, at: At) -> Option<usize> {
        (0..4).find(|s| self.leaves(at, *s))
    }
    fn leaves(&self, at: At, side: usize) -> bool {
        !self.open.contains(&next(at, side)) && !self.fixed.contains_key(&(at, side))
    }
    fn join(&mut self, at: At, side: usize) {
        self.ways.entry(at).or_default()[side] = true;
    }
    /// Steps from the net to every cell that hangs together with `part`.
    fn steps(&self, from: impl Iterator<Item = At>) -> BTreeMap<At, u32> {
        let mut far: BTreeMap<At, u32> = from.map(|a| (a, 0)).collect();
        let mut queue: std::collections::VecDeque<At> = far.keys().copied().collect();
        while let Some(at) = queue.pop_front() {
            for n in (0..4).map(|s| next(at, s)).filter(|n| self.open.contains(n)) {
                if !far.contains_key(&n) {
                    far.insert(n, far[&at] + 1);
                    queue.push_back(n);
                }
            }
        }
        far
    }
    /// The cheapest way from a cell to one of `goals`, as cells. It enters `from` through `side`, if that is known.
    fn way(&self, from: At, side: Option<usize>, goals: &BTreeSet<At>, avoid: &BTreeSet<At>) -> Option<Vec<At>> {
        let mut best: BTreeMap<(At, usize), (u64, Option<(At, usize)>)> = BTreeMap::new();
        let mut heap = BinaryHeap::new();
        for s in (0..4).filter(|s| side.is_none_or(|e| *s == opposite(e))) {
            best.insert((from, s), (0, None));
            heap.push(Reverse((0u64, from, s)));
        }
        while let Some(Reverse((cost, at, dir))) = heap.pop() {
            if best[&(at, dir)].0 < cost {
                continue;
            }
            if goals.contains(&at) && at != from {
                let (mut out, mut k) = (vec![at], (at, dir));
                while let Some(p) = best[&k].1 {
                    out.push(p.0);
                    k = p;
                }
                out.reverse();
                out.dedup();
                return Some(out);
            }
            // Through another part of the net it does not go on.
            if self.ways.contains_key(&at) && at != from {
                continue;
            }
            for s in (0..4).filter(|s| *s != opposite(dir)) {
                let n = next(at, s);
                if !self.open.contains(&n) || self.fixed.get(&(at, s)) == Some(&false) {
                    continue;
                }
                let goal = goals.contains(&n);
                // Two of them side by side leave no room for anything between them.
                let beside = (0..4).map(|k| next(n, k)).filter(|k| *k != at && (self.ways.contains_key(k) || avoid.contains(k))).count() as u64;
                let two = (0..4).map(|k| next(next(n, k), k)).filter(|k| *k != from && self.ways.contains_key(k)).count() as u64;
                let toll = self.toll[&n] + if s != dir { 260 } else { 0 } + if goal { 0 } else { beside * 900 + two * 150 } + if avoid.contains(&n) { 3000 } else { 0 };
                let sum = cost + toll;
                if best.get(&(n, s)).is_none_or(|b| b.0 > sum) {
                    best.insert((n, s), (sum, Some((at, dir))));
                    heap.push(Reverse((sum, n, s)));
                }
            }
        }
        None
    }
    fn lay(&mut self, way: &[At]) {
        for w in way.windows(2) {
            let Some(s) = (0..4).find(|s| next(w[0], *s) == w[1]) else { continue };
            self.join(w[0], s);
            self.join(w[1], opposite(s));
        }
    }
    /// A cell far from the net where a way may end: at the side of the area if there is one.
    fn end(&mut self, far: &BTreeMap<At, u32>) -> Option<At> {
        let mut best: Option<(f64, At)> = None;
        let most = far.values().copied().max().unwrap_or(0);
        let cells: Vec<(At, u32)> = far.iter().filter(|f| *f.1 > 0 && (*f.1 > self.net.apart || *f.1 == most)).map(|f| (*f.0, *f.1)).collect();
        for (at, d) in cells {
            let sides = (0..4).filter(|s| !self.open.contains(&next(at, *s))).count();
            let out = self.exit(at).is_some();
            // In a corner there is room for houses on one side only.
            let score = d as f64 + if out { 1.6 } else { 0.0 } - if sides > 1 && out { 1.4 } else { 0.0 } + self.unit() * 1.8;
            if best.is_none_or(|b| b.0 < score) {
                best = Some((score, at));
            }
        }
        best.map(|b| b.1)
    }
    /// Let it run out of the area, straight on if possible.
    fn leave(&mut self, at: At) {
        let now = self.ways.get(&at).copied().unwrap_or_default();
        let straight = (0..4).find(|s| now[opposite(*s)] && self.leaves(at, *s));
        if let Some(s) = straight.or_else(|| self.exit(at)) {
            self.join(at, s);
        }
    }

    /// One net for all cells that hang together.
    fn part(&mut self, cells: BTreeSet<At>) {
        let doors: Vec<(At, usize)> = self.fixed.iter().filter(|(k, on)| **on && cells.contains(&k.0)).map(|(k, _)| *k).collect();
        for (at, s) in &doors {
            self.join(*at, *s);
        }
        let mut ends: Vec<(At, usize)> = doors.clone();
        if ends.is_empty() {
            // From one end of the area to the other.
            let Some(any) = cells.iter().next().copied() else { return };
            let far = self.steps([any].into_iter());
            let Some(a) = self.end(&far).or(Some(any)) else { return };
            self.ways.insert(a, [false; 4]);
            self.leave(a);
        } else {
            // All that comes in from outside meets.
            let (at, _) = ends.remove(0);
            let mut one = BTreeSet::from([at]);
            for (at, s) in ends {
                if one.contains(&at) {
                    continue;
                }
                match self.way(at, Some(s), &one, &BTreeSet::new()).or_else(|| self.way(at, None, &one, &BTreeSet::new())) {
                    Some(w) => {
                        self.lay(&w);
                        one.extend(w);
                    }
                    None => drop(one.insert(at)),
                }
            }
        }
        let grown = doors.len() < 2;
        for turn in 0..400 {
            let net: BTreeSet<At> = self.ways.keys().filter(|a| cells.contains(*a)).copied().collect();
            let far = self.steps(net.iter().copied());
            let most = far.values().copied().max().unwrap_or(0);
            if most == 0 || most <= self.net.apart && !(turn == 0 && grown) {
                break;
            }
            let Some(end) = self.end(&far) else { break };
            let Some(way) = self.way(end, None, &net, &BTreeSet::new()) else { break };
            let back = if turn > 0 && self.unit() < self.net.loops {
                let own: BTreeSet<At> = way.iter().copied().collect();
                let rest: BTreeSet<At> = net.iter().filter(|a| !own.contains(*a)).copied().collect();
                self.way(end, None, &rest, &own)
            } else {
                None
            };
            self.lay(&way);
            match back {
                Some(b) => self.lay(&b),
                None => self.leave(end),
            }
        }
    }
}

impl Set {
    /// For every cell the tiles that carry the net through it, or keep it away.
    pub(crate) fn plan(&self, cells: &[At], given: &[Placed], seed: u64) -> Vec<(At, Vec<u64>)> {
        let Some(net) = &self.net else { return vec![] };
        let stands: BTreeMap<At, &Placed> = given.iter().map(|g| (g.at, g)).collect();
        let open: BTreeSet<At> = cells.iter().filter(|a| !stands.contains_key(*a)).copied().collect();
        let mut p = Plan { net, open: open.clone(), fixed: BTreeMap::new(), toll: BTreeMap::new(), ways: BTreeMap::new(), rng: Rng(seed ^ 0x6e65_7400) };
        for at in &open {
            for s in 0..4 {
                if let Some(g) = stands.get(&next(*at, s)) {
                    let on = self.tiles.iter().find(|t| t.0 == g.tile).is_some_and(|t| t.1.sides[(opposite(s) + g.turn as usize) % 4] == net.side);
                    p.fixed.insert((*at, s), on);
                }
            }
            let rim = (0..4).filter(|s| !open.contains(&next(*at, *s))).count() as u64;
            let toll = 100 + (p.unit() * 170.0) as u64 + rim * 140;
            p.toll.insert(*at, toll);
        }
        let mut left = open.clone();
        while let Some(first) = left.iter().next().copied() {
            let part: BTreeSet<At> = p.steps([first].into_iter()).into_keys().collect();
            left.retain(|a| !part.contains(a));
            p.part(part);
        }
        open.into_iter().map(|at| {
            let want = p.ways.get(&at).copied().unwrap_or_default();
            let mut mask = vec![0; self.words];
            for (i, v) in self.variants.iter().enumerate() {
                let sides = &self.tiles[v.tile].1.sides;
                if (0..4).all(|s| (sides[(s + v.turn as usize) % 4] == net.side) == want[s]) {
                    put(&mut mask, i);
                }
            }
            (at, mask)
        }).collect()
    }
}
