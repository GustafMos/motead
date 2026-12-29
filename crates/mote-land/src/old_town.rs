//! Old towns: blocks closed by rows of houses, lanes that do not run through, a market square, and in large
//! ones two boulevards that cross, a ring road around the centre, tram lines and an early underground line.
//!
//! Everything lies on whole metres and runs along x or z, as the houses do.

use crate::network::{Network, Site};
use crate::noise::Rng;
use crate::recipe::Place;
use crate::town::{Street, Towns};
use mote_core::glam::DVec2;

/// Half of the width in metres, without the pavement.
const BOULEVARD: f32 = 5.6;
const STREET: f32 = 3.6;
const LANE: f32 = 2.8;
/// Metres within which houses are seen together.
const NEIGHBOURS: f64 = 26.0;
/// Metres between the edge of a street and the houses.
pub fn walk(half: f32, boulevard: f32) -> f64 {
    if half > 5.0 { boulevard as f64 } else if half > 3.0 { 2.4 } else { 2.0 }
}
/// Metres from the middle of a street with two tracks to the middle of each.
pub const TRACKS: f64 = 1.55;

/// A line of public transport.
#[derive(Clone, Debug)]
pub struct Line {
    pub kind: LineKind,
    pub site: usize,
    /// Its middle. Trams have a track on each side of it, see `TRACKS`.
    pub points: Vec<DVec2>,
    /// It ends where it begins.
    pub round: bool,
    /// Where one gets on: a place on the line, and which way it runs there.
    pub stops: Vec<(DVec2, DVec2)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Tram,
    /// Right below the street. The land draws nothing of it.
    Metro,
}

/// A street in metres from the middle of the town: `at` across it, from `a` to `b` along it.
#[derive(Clone, Copy, Debug)]
struct Run {
    /// Runs along x.
    east: bool,
    at: f64,
    a: f64,
    b: f64,
    half: f32,
}
/// How far a street from `a` to `b` has gone aside at `t`. It lies straight at both ends, where the corners are.
fn aside(a: f64, b: f64, most: f64, t: f64) -> f64 {
    const STRAIGHT: f64 = 15.0;
    let k = (t - a - STRAIGHT) / (b - a - 2.0 * STRAIGHT);
    if (0.0..1.0).contains(&k) { most * libm::sin(k * std::f64::consts::PI).powi(2) } else { 0.0 }
}
impl Run {
    fn point(&self, t: f64) -> DVec2 {
        if self.east { DVec2::new(t, self.at) } else { DVec2::new(self.at, t) }
    }
}
type Bent = (bool, f64, f64, f64, f64);
/// A block between the middles of its streets.
#[derive(Clone, Copy, Debug)]
struct Block {
    lo: DVec2,
    hi: DVec2,
    /// Within the ring, or in a small town all that is old.
    old: bool,
}
impl Block {
    fn size(&self) -> DVec2 {
        self.hi - self.lo
    }
    fn middle(&self) -> DVec2 {
        (self.lo + self.hi) / 2.0
    }
}

fn split(b: Block, most: f64, level: u32, runs: &mut Vec<Run>, out: &mut Vec<Block>, rng: &mut Rng) {
    let s = b.size();
    let east = s.y > s.x;
    let long = s.max_element();
    if long <= most * 1.15 {
        out.push(b);
        return;
    }
    // Halves and thirds, so that no line of streets goes through the whole quarter.
    let least = (most * 0.55 / long).min(0.42) as f32;
    let (lo, hi) = if east { (b.lo.y, b.hi.y) } else { (b.lo.x, b.hi.x) };
    let at = (lo + (hi - lo) * rng.range(least.max(0.3), 1.0 - least.max(0.3)) as f64).round();
    let half = if level == 0 { STREET } else { LANE };
    let (mut p, mut q) = (b, b);
    if east {
        runs.push(Run { east, at, a: b.lo.x, b: b.hi.x, half });
        (p.hi.y, q.lo.y) = (at, at);
    } else {
        runs.push(Run { east, at, a: b.lo.y, b: b.hi.y, half });
        (p.hi.x, q.lo.x) = (at, at);
    }
    split(p, most, level + 1, runs, out, rng);
    split(q, most, level + 1, runs, out, rng);
}

/// Widths that fill a length, from kinds with weights: numbers of the list. What stays free is 0, or wide enough to walk through.
fn fill(list: &[(usize, f64, f32)], length: f64, gate: bool, rng: &mut Rng) -> Vec<usize> {
    let least = list.iter().map(|k| k.1).fold(f64::MAX, f64::min);
    let mut best: (f64, Vec<usize>) = (f64::MAX, vec![]);
    for _ in 0..30 {
        let (mut left, mut row) = (length, vec![]);
        while left >= least {
            let fits = || list.iter().enumerate().filter(|k| k.1.1 <= left);
            let k = rng.weighted(fits().map(|k| k.1.2));
            let Some((i, k)) = fits().nth(k) else { break };
            // Not twice the same beside each other, if there is a choice.
            if row.last() == Some(&i) && list.len() > 2 && rng.f() < 0.8 {
                continue;
            }
            row.push(i);
            left -= k.1;
        }
        let price = if gate { (left - 4.0).abs() } else if left < 2.5 { left } else { 1.0 + left };
        if price < best.0 {
            best = (price, row);
        }
        if best.0 < 0.5 {
            break;
        }
    }
    best.1
}

impl Towns<'_> {
    pub(crate) fn old_town(&mut self, n: &mut Network, site: usize, rng: &mut Rng) {
        let s = n.sites[site].clone();
        let p = &self.r.places[s.place];
        let at = s.at.round();
        let r = s.radius as f64;
        let end = (r * 1.15).round();
        let inside = |me: &Self, q: DVec2| crate::town::paved(me.l.seed, s.at, s.radius, at + q) > 0.5 && me.l.base(at + q) > 1.5 && me.l.rivers_at(at + q).all(|(w, d, _)| d > w[0].half + 10.0);
        // The boulevards cross in the middle; the ring lies unevenly around it.
        let ringed = p.ring;
        let mut ring: Vec<f64> = (0..4).map(|_| (r * p.core as f64 * rng.range(0.88, 1.12) as f64).round()).collect();
        // It lies on ground where one can build, so that it closes.
        for _ in 0..9 {
            for (x, z) in [(0, 2), (1, 2), (1, 3), (0, 3)] {
                let c = DVec2::new(if x == 0 { -ring[0] } else { ring[1] }, if z == 2 { -ring[2] } else { ring[3] });
                if !(1..=10).all(|k| inside(self, c * DVec2::new(k as f64 / 10.0, 1.0)) && inside(self, c * DVec2::new(1.0, k as f64 / 10.0))) {
                    (ring[x], ring[z]) = ((ring[x] * 0.94).round(), (ring[z] * 0.94).round());
                }
            }
        }
        let (west, east, north, south) = (-ring[0], ring[1], -ring[2], ring[3]);
        let main = if ringed { BOULEVARD } else { STREET };
        let mut runs = vec![Run { east: false, at: 0.0, a: -end, b: end, half: main }, Run { east: true, at: 0.0, a: -end, b: end, half: main }];
        runs.extend([(true, north, west, east), (true, south, west, east), (false, west, north, south), (false, east, north, south)].map(|(e, at, a, b)| Run { east: e, at, a, b, half: if ringed { BOULEVARD } else { LANE } }));
        // The market square beside the crossing takes a corner of its quarter.
        let square = DVec2::new(rng.range(p.market.0, p.market.1) as f64, rng.range(p.market.0, p.market.1) as f64 * 0.86).round().min(DVec2::new(east, south) * 0.75);
        let mut blocks = vec![];
        let xs = [-end, west, 0.0, east, end];
        let zs = [-end, north, 0.0, south, end];
        for i in 0..4 {
            for j in 0..4 {
                let old = (1..3).contains(&i) && (1..3).contains(&j);
                let b = Block { lo: DVec2::new(xs[i], zs[j]), hi: DVec2::new(xs[i + 1], zs[j + 1]), old };
                if b.size().min_element() < 26.0 {
                    continue;
                }
                let most = if old { 80.0 } else { 92.0 };
                if (i, j) == (2, 2) {
                    runs.push(Run { east: false, at: square.x, a: 0.0, b: b.hi.y, half: STREET });
                    runs.push(Run { east: true, at: square.y, a: 0.0, b: square.x, half: STREET });
                    split(Block { lo: DVec2::new(square.x, 0.0), ..b }, most, 1, &mut runs, &mut blocks, rng);
                    split(Block { lo: DVec2::new(0.0, square.y), hi: DVec2::new(square.x, b.hi.y), old }, most, 1, &mut runs, &mut blocks, rng);
                } else {
                    split(b, most, 0, &mut runs, &mut blocks, rng);
                }
            }
        }
        // Streets from one crossing to the next, where the town reaches.
        let mut crossings: Vec<DVec2> = vec![];
        let mut built: Vec<(Run, f64, f64)> = vec![];
        // Those that bend: along x, their line, from, to, how far.
        let mut bent: Vec<Bent> = vec![];
        for (i, w) in runs.iter().enumerate() {
            let mut cuts = vec![w.a, w.b];
            cuts.extend(runs.iter().enumerate().filter(|(j, o)| *j != i && o.east != w.east && o.at > w.a && o.at < w.b && o.a <= w.at && o.b >= w.at).map(|o| o.1.at));
            cuts.sort_by(f64::total_cmp);
            cuts.dedup();
            for c in cuts.windows(2) {
                let (a, b) = (w.point(c[0]), w.point(c[1]));
                // Long pieces at the edge go as far as they can.
                let far = if inside(self, a) { a } else { b };
                let to = if far == a { b } else { a };
                if !inside(self, far) {
                    continue;
                }
                let steps = ((c[1] - c[0]) / 8.0).ceil() as usize;
                let last = (0..=steps).map(|k| far.lerp(to, k as f64 / steps as f64).round()).take_while(|q| inside(self, *q)).last().unwrap_or(far);
                if last.distance(far) < 16.0 && last != to {
                    continue;
                }
                let (x, y) = if w.east { (far.x.min(last.x), far.x.max(last.x)) } else { (far.y.min(last.y), far.y.max(last.y)) };
                built.push((*w, x, y));
                crossings.extend([at + far, at + last]);
                let walk = walk(w.half, p.pavement) as f32;
                // Lanes between two rows of the old centre were never drawn with a ruler.
                let old = w.half == LANE && if w.east { w.at > north && w.at < south && x >= west && y <= east } else { w.at > west && w.at < east && x >= north && y <= south };
                let most = if p.bends > 0.0 && old && y - x > 48.0 {
                    // No steeper than the steps of the houses can follow.
                    let room = ((y - x - 30.0) * 0.075).min(p.bends as f64);
                    if rng.f() < 0.5 { room } else { -room }
                } else { 0.0 };
                if most == 0.0 {
                    self.streets.push(Street { a: at + w.point(x), b: at + w.point(y), half: w.half, walk });
                } else {
                    bent.push((w.east, w.at, x, y, most));
                    let on = |t: f64| { let off = aside(x, y, most, t); at + w.point(t) + if w.east { DVec2::new(0.0, off) } else { DVec2::new(off, 0.0) } };
                    let steps = ((y - x) / 6.0).ceil();
                    for k in 0..steps as usize {
                        let t = |k: usize| x + (y - x) * k as f64 / steps;
                        self.streets.push(Street { a: on(t(k)), b: on(t(k + 1)), half: w.half, walk });
                    }
                }
            }
        }
        if crossings.is_empty() {
            return;
        }
        // Roads end at the edge of the town, where the nearest street takes over.
        for w in n.near_roads[site].clone() {
            let w = &mut n.roads[w];
            w.points.iter_mut().for_each(|q| q.town |= inside(self, q.at - at));
            for q in w.points.windows(2).filter(|q| q[0].town != q[1].town) {
                let gate = if q[0].town { q[0].at } else { q[1].at };
                if let Some(c) = crossings.iter().min_by(|a, b| a.distance(gate).total_cmp(&b.distance(gate))) {
                    self.streets.push(Street { a: *c, b: gate, half: w.kind.half(), walk: 0.0 });
                }
            }
        }
        self.squares.push((at + square / 2.0, square / 2.0));
        self.lines_of(p, site, at, &built, (west, east, north, south));
        self.closed(n, &s, site, at, &built, &bent, blocks, square, rng);
    }

    /// Tram lines along the boulevard from north to south and around the ring, and the underground from west to east.
    fn lines_of(&mut self, p: &Place, site: usize, at: DVec2, built: &[(Run, f64, f64)], (west, east, north, south): (f64, f64, f64, f64)) {
        // How far a boulevard goes on both sides of its middle without a gap.
        let reach = |along_x: bool| {
            let mut pieces: Vec<(f64, f64)> = built.iter().filter(|b| b.0.east == along_x && b.0.at == 0.0).map(|b| (b.1, b.2)).collect();
            pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut lo, mut hi) = (0.0f64, 0.0f64);
            for q in &pieces { if q.0 <= hi && q.1 > hi { hi = q.1; } }
            for q in pieces.iter().rev() { if q.1 >= lo && q.0 < lo { lo = q.0; } }
            (lo, hi)
        };
        // Where the rails may lie: streets that are there from end to end.
        let whole = |along_x: bool, line: f64, a: f64, b: f64| {
            let mut t = a;
            let mut pieces: Vec<(f64, f64)> = built.iter().filter(|q| q.0.east == along_x && q.0.at == line).map(|q| (q.1, q.2)).collect();
            pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
            for q in pieces { if q.0 <= t { t = t.max(q.1); } }
            t >= b
        };
        let stops_along = |points: &[DVec2], every: f64, first: f64| {
            let mut out = vec![];
            let mut next = first;
            let mut gone = 0.0;
            for w in points.windows(2) {
                let d = w[0].distance(w[1]);
                while next <= gone + d && d > 0.0 {
                    let dir = (w[1] - w[0]) / d;
                    // Not in a curve.
                    if dir.x.abs() > 0.999 || dir.y.abs() > 0.999 { out.push(((w[0] + dir * (next - gone)).round(), dir.round())); }
                    next += every;
                }
                gone += d;
            }
            out
        };
        if p.tram {
            let (lo, hi) = reach(false);
            if hi - lo > 160.0 {
                let points = vec![at + DVec2::new(0.0, lo + 6.0), at + DVec2::new(0.0, hi - 6.0)];
                let stops = stops_along(&points, 190.0, 46.0);
                self.lines.push(Line { kind: LineKind::Tram, site, points, round: false, stops });
            }
            if p.ring && whole(true, north, west, east) && whole(true, south, west, east) && whole(false, west, north, south) && whole(false, east, north, south) {
                // Corners with room for a tram.
                const BEND: f64 = 13.0;
                let corners = [DVec2::new(west, north), DVec2::new(east, north), DVec2::new(east, south), DVec2::new(west, south)];
                let mut points = vec![];
                for i in 0..4 {
                    let (o, c, q) = (corners[(i + 3) % 4], corners[i], corners[(i + 1) % 4]);
                    let (a, b) = ((o - c).normalize(), (q - c).normalize());
                    let m = c + (a + b) * BEND;
                    for k in 0..=6 {
                        let t = std::f64::consts::FRAC_PI_2 * k as f64 / 6.0;
                        points.push(at + m - b * BEND * libm::cos(t) - a * BEND * libm::sin(t));
                    }
                }
                points.push(points[0]);
                let stops = stops_along(&points, 210.0, 90.0);
                self.lines.push(Line { kind: LineKind::Tram, site, points, round: true, stops });
            }
        }
        if p.metro {
            let (lo, hi) = reach(true);
            if hi - lo > 300.0 {
                let points = vec![at + DVec2::new(lo + 20.0, 0.0), at + DVec2::new(hi - 20.0, 0.0)];
                // One station at the crossing, the others on both sides of it.
                let many = |far: f64| ((far - 60.0) / 230.0).floor().max(0.0) as i32;
                let stops = (-many(-lo)..=many(hi)).map(|k| (at + DVec2::new(k as f64 * 230.0 + 34.0, 0.0), DVec2::X)).collect();
                self.lines.push(Line { kind: LineKind::Metro, site, points, round: false, stops });
            }
        }
    }

    /// Rows of houses around every block.
    #[allow(clippy::too_many_arguments)]
    fn closed(&mut self, n: &Network, s: &Site, site: usize, at: DVec2, built: &[(Run, f64, f64)], bent: &[Bent], mut blocks: Vec<Block>, square: DVec2, rng: &mut Rng) {
        let p = &self.r.places[s.place];
        let r = self.r;
        let kinds = |list: &[(String, f32)]| -> Vec<(usize, f64, f32)> { list.iter().map(|h| { let k = r.house_in(s.band, r.house(&h.0)); (k, r.houses[k].width as f64, h.1) }).collect() };
        let (rows, corners, market, loose) = (kinds(&p.rows), kinds(&p.corners), kinds(&p.around_market), kinds(&p.houses));
        let or = |list: &[(String, f32)], other: &[(usize, f64, f32)]| if list.is_empty() { other.to_vec() } else { kinds(list) };
        let (avenue, avenue_corners, outer) = (or(&p.avenue, &rows), or(&p.avenue_corners, &corners), kinds(&p.outer));
        let mut once: Vec<usize> = p.once.iter().map(|h| r.house_in(s.band, r.house(h))).collect();
        once.reverse();
        let country: Vec<(usize, usize)> = p.outskirts.iter().map(|(a, b)| (r.house_in(s.band, r.house(a)), r.house_in(s.band, r.house(b)))).filter(|(a, b)| a != b).collect();
        // Where one gave way to the country, and to what it goes back beside a high house.
        let mut gave: Vec<(DVec2, usize)> = vec![];
        // The church in the square stands at its far side.
        if let Some(k) = once.pop() {
            let deep = r.houses[k].depth as f64;
            self.put(n, site, k, at + DVec2::new((square.x / 2.0).round(), (square.y - STREET as f64 - 5.0 - deep / 2.0).round()), 0, rng);
        }
        blocks.sort_by(|a, b| a.middle().length().total_cmp(&b.middle().length()));
        // The town hall looks at the square.
        let hall = once.pop();
        let mut grand: Vec<usize> = p.grand.iter().rev().map(|h| r.house_in(s.band, r.house(h))).collect();
        // How wide the street at a side of a block is; none where it was not built. Sides are -z, -x, +z, +x, as fronts are numbered.
        let street = |b: &Block, side: usize| -> Option<f32> {
            let (east, line, lo, hi) = match side { 0 => (true, b.lo.y, b.lo.x, b.hi.x), 1 => (false, b.lo.x, b.lo.y, b.hi.y), 2 => (true, b.hi.y, b.lo.x, b.hi.x), _ => (false, b.hi.x, b.lo.y, b.hi.y) };
            let mut there = 0.0;
            let mut half = 0.0f32;
            for q in built.iter().filter(|q| q.0.east == east && q.0.at == line) {
                let (a, c) = (q.1.max(lo), q.2.min(hi));
                if c > a { there += c - a; half = half.max(q.0.half); }
            }
            (there > (hi - lo) * 0.9).then_some(half)
        };
        let mut parks = if p.ring { 2 } else { 0 };
        for b in &blocks {
            let sides = [0, 1, 2, 3].map(|k| street(b, k));
            if sides.iter().all(Option::is_none) || (b.middle() - square / 2.0).abs().cmplt(square / 2.0).all() {
                continue;
            }
            if !b.old && parks > 0 && sides.iter().all(Option::is_some) && rng.f() < 0.12 {
                // Trees and benches instead of houses.
                self.parks.push((at + b.middle(), b.size() / 2.0 - DVec2::splat(8.0)));
                parks -= 1;
                continue;
            }
            // The outer walls of the rows.
            let off = |k: usize| sides[k].map_or(4.0, |h| (h as f64 + walk(h, p.pavement)).ceil());
            let (lo, hi) = (b.lo + DVec2::new(off(1), off(0)), b.hi - DVec2::new(off(3), off(2)));
            let room = hi - lo;
            if room.min_element() < 14.0 {
                continue;
            }
            // Corner k lies before side k when one goes around against the clock: -z has the corner at -x.
            let spots = [DVec2::new(lo.x, lo.y), DVec2::new(lo.x, hi.y), DVec2::new(hi.x, hi.y), DVec2::new(hi.x, lo.y)];
            let inward = [DVec2::new(1.0, 1.0), DVec2::new(1.0, -1.0), DVec2::new(-1.0, -1.0), DVec2::new(-1.0, 1.0)];
            // How much of each side is taken at its beginning and end, by corner houses and by the rows across.
            let mut taken = [0.0; 4];
            for k in 0..4 {
                // Side k and the one before it meet here.
                let before = [1, 2, 3, 0][k];
                if sides[k].is_none() || sides[before].is_none() || corners.is_empty() || !b.old && rng.f() > 0.75 {
                    continue;
                }
                let corners = if sides[k].or(sides[before]).is_some_and(|h| h.max(sides[before].unwrap_or(0.0)) > 5.0) || !b.old && !outer.is_empty() { &avenue_corners } else { &corners };
                let kind = corners[rng.weighted(corners.iter().map(|c| c.2))];
                let size = kind.1;
                if size * 2.0 > room.min_element() + 0.1 && k % 2 == 1 {
                    continue;
                }
                if self.put(n, site, kind.0, at + spots[k] + inward[k] * size / 2.0, k as u8, rng) {
                    taken[k] = size;
                }
            }
            // Where a block is too narrow for two rows, the one at the wider street comes first.
            let mut order = [0, 1, 2, 3];
            if p.fronts { order.sort_by(|a, b| sides[*b].unwrap_or(0.0).total_cmp(&sides[*a].unwrap_or(0.0))); }
            for k in order {
                let Some(half) = sides[k] else { continue };
                // Along the side with the wall on the left hand: from its corner k to corner k - 1.
                let after = [3, 0, 1, 2][k];
                let (from, to) = (spots[k], spots[after]);
                let along = (to - from).normalize();
                let deep = |i: usize| r.houses[i].depth as f64;
                // The rows on the sides 1 and 3 give way to those on 0 and 2 where there is no corner house, or all to a wider street.
                let gives = |c: usize| if p.fronts {
                    sides[if c == k { [1, 2, 3, 0][k] } else { after }].is_some_and(|h| if h == half { k % 2 == 1 } else { h > half })
                } else {
                    k % 2 == 1 && sides[[1, 0, 3, 2][c]].is_some()
                };
                let own = |c: usize| if taken[c] > 0.0 { taken[c] } else if gives(c) { 14.0 } else { 0.0 };
                let (mut t, last) = (own(k), from.distance(to) - own(after));
                let out = -crate::town::front(k as u8);
                let faces = {
                    let m = (from + to) / 2.0 - out * (off(k) * 2.0);
                    (m - square / 2.0).abs().cmplt(square / 2.0 + 1.0).all()
                };
                if faces && k != 0 {
                    if let Some(h) = hall.filter(|h| !self.houses[self.first.0..].iter().any(|o| o.kind == *h)) {
                        let wide = r.houses[h].width as f64;
                        let m = ((t + last) / 2.0).round();
                        if last - t >= wide {
                            let q = at + from + along * m + out * deep(h) / 2.0;
                            if self.put(n, site, h, q, k as u8, rng) {
                                self.row(n, site, at + from, along, out, k, (t, m - wide / 2.0), &market, false, &[], at, rng);
                                self.row(n, site, at + from, along, out, k, (m + wide / 2.0, last), &market, false, &[], at, rng);
                                continue;
                            }
                        }
                    }
                }
                if faces {
                    self.row(n, site, at + from, along, out, k, (t, last), &market, false, &[], at, rng);
                } else if let Some((h, m)) = grand.last().filter(|h| half > 5.0 && last - t >= r.houses[**h].width as f64 + 4.0).map(|h| (*h, ((t + last) / 2.0).round()))
                    .filter(|&(h, m)| self.put(n, site, h, at + from + along * m + out * deep(h) / 2.0, k as u8, rng)) {
                    grand.pop();
                    let wide = r.houses[h].width as f64 / 2.0;
                    self.row(n, site, at + from, along, out, k, (t, m - wide), &avenue, false, &[], at, rng);
                    self.row(n, site, at + from, along, out, k, (m + wide, last), &avenue, false, &[], at, rng);
                } else if b.old || half > 5.0 || !outer.is_empty() && b.middle().length() < s.radius as f64 * 0.75 {
                    // One way into the yard on two of the sides.
                    let list = if half > 5.0 { &avenue } else if b.old { &rows } else { &outer };
                    let line = [b.lo.y, b.lo.x, b.hi.y, b.hi.x][k];
                    let bends: Vec<Bent> = bent.iter().filter(|q| q.0 == (k % 2 == 0) && q.1 == line).copied().collect();
                    self.row(n, site, at + from, along, out, k, (t, last), list, k % 2 == 0, &bends, at, rng);
                } else {
                    // Farther out houses stand by themselves, and there are those a town has only once.
                    while t + 6.0 < last {
                        let mut kind = once.last().copied().unwrap_or_else(|| loose[rng.weighted(loose.iter().map(|c| c.2))].0);
                        let mut town = None;
                        if let Some(&(was, to)) = country.iter().find(|c| once.is_empty() && c.0 == kind) {
                            let far = (((from + along * t).length() / s.radius as f64 - 0.6) / 0.3).clamp(0.0, 1.0);
                            if (rng.f() as f64) < far {
                                (kind, town) = (to, Some(was));
                            }
                        }
                        let wide = r.houses[kind].width as f64;
                        if t + wide <= last && (once.last().is_some() || rng.f() < p.dense) && self.put(n, site, kind, at + from + along * (t + wide / 2.0).round() + out * (deep(kind) / 2.0).ceil(), k as u8, rng) {
                            gave.extend(town.map(|k| (self.houses.last().expect("it was just built").at, k)));
                            once.pop();
                            t += wide + rng.range(2.0, 4.5).round() as f64;
                        } else {
                            t += 7.0;
                        }
                    }
                }
            }
        }
        self.town_again(n, site, &gave, rng);
    }

    /// A house that gave way to the country never stands beside a high one: there it stays one of the town, or where
    /// that one has no room, none. Looked at when all are built.
    fn town_again(&mut self, n: &Network, site: usize, gave: &[(DVec2, usize)], rng: &mut Rng) {
        for &(at, kind) in gave {
            let at = at.round();
            let Some(i) = self.houses.iter().rposition(|h| h.at == at) else { continue };
            let low = self.r.houses[self.houses[i].kind].height;
            if self.houses[self.first.0..].iter().any(|h| h.at.distance(at) < NEIGHBOURS && self.r.houses[h.kind].height > low * 3.0) {
                let quarter = self.houses.remove(i).quarter;
                self.put(n, site, kind, at, quarter, rng);
            }
        }
    }

    /// One row, wall to wall.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, n: &Network, site: usize, from: DVec2, along: DVec2, out: DVec2, side: usize, (a, b): (f64, f64), list: &[(usize, f64, f32)], gate: bool, bends: &[Bent], town: DVec2, rng: &mut Rng) {
        if list.is_empty() || b - a < 6.0 {
            return;
        }
        let picked = fill(list, b - a, gate, rng);
        let left = b - a - picked.iter().map(|i| list[*i].1).sum::<f64>();
        // What is left is one gap somewhere in the row.
        let gap = rng.below(picked.len() + 1);
        let mut t = a;
        for (i, k) in picked.iter().enumerate() {
            let (kind, wide, _) = list[*k];
            if i == gap { t += left; }
            let deep = self.r.houses[kind].depth as f64;
            // Where the lane bends towards the house it steps back, and forward where the lane goes away.
            let back = bends.iter().map(|&(east, _, a, b, most)| {
                let on = |t: f64| { let q = from + along * t - town; aside(a, b, most, if east { q.x } else { q.y }) * if east { out.y } else { out.x } };
                (0..=4).map(|i| on(t + wide * i as f64 / 4.0)).fold(f64::MIN, f64::max)
            }).fold(None, |m: Option<f64>, d| Some(m.map_or(d, |m| if d.abs() > m.abs() { d } else { m })));
            let back = back.map_or(0.0, |d| (d - 0.4).ceil());
            self.put(n, site, kind, from + along * (t + wide / 2.0) + out * (deep / 2.0 + back), side as u8, rng);
            t += wide;
        }
    }
}
