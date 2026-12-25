//! Streets and houses. Houses stand on whole metres and are turned by quarters, as the ground that
//! crowds walk on is made of squares.

use crate::network::{Network, Site};
use crate::noise::{fbm, noise, Rng};
use crate::old_town::Line;
use crate::recipe::{Layout, Recipe, Road};
use crate::relief::Relief;
use mote_core::glam::DVec2;

#[derive(Clone, Copy, Debug)]
pub struct Street {
    pub a: DVec2,
    pub b: DVec2,
    pub half: f32,
    /// Metres of pavement beside it, up to the houses. 0 where none is planned.
    pub walk: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct House {
    /// Index into the recipe's `houses`.
    pub kind: usize,
    pub site: usize,
    pub at: DVec2,
    /// Floor.
    pub y: f32,
    /// The front looks along -z, -x, +z, +x.
    pub quarter: u8,
    /// Half of its size along x and z as it stands.
    pub half: DVec2,
    /// For colors and what is inside.
    pub seed: u64,
}

impl House {
    /// How far a point is from the walls; 0 inside.
    pub fn distance(&self, p: DVec2) -> f32 {
        ((p - self.at).abs() - self.half).max(DVec2::ZERO).length() as f32
    }
    /// The middle of the front.
    pub fn door(&self) -> DVec2 {
        self.at + front(self.quarter) * self.half
    }
}
pub fn front(quarter: u8) -> DVec2 {
    [DVec2::NEG_Y, DVec2::NEG_X, DVec2::Y, DVec2::X][quarter as usize % 4]
}
fn facing(d: DVec2) -> u8 {
    if d.x.abs() > d.y.abs() { if d.x < 0.0 { 1 } else { 3 } } else if d.y < 0.0 { 0 } else { 2 }
}

/// Belongs to the paved part of a town, 1 in the middle to 0 outside.
pub fn paved(seed: u64, at: DVec2, radius: f32, p: DVec2) -> f32 {
    let d = p - at;
    let far = d.length() as f32 / radius;
    if far > 1.3 {
        return 0.0;
    }
    let uneven = 0.86 + 0.24 * noise(seed ^ 91, at.x + libm::atan2(d.y, d.x) * 1.3 + 7.3, at.y);
    ((uneven - far) * 10.0 + 0.5).clamp(0.0, 1.0)
}

pub struct Towns<'a> {
    pub(crate) r: &'a Recipe,
    pub(crate) l: &'a Relief,
    pub streets: Vec<Street>,
    pub houses: Vec<House>,
    /// Open squares: middle and half size.
    pub squares: Vec<(DVec2, DVec2)>,
    pub parks: Vec<(DVec2, DVec2)>,
    /// Trams and underground lines.
    pub lines: Vec<Line>,
    /// First house and street of the place that is being built.
    pub(crate) first: (usize, usize),
}

impl<'a> Towns<'a> {
    pub fn new(r: &'a Recipe, l: &'a Relief, n: &mut Network) -> Towns<'a> {
        let mut me = Towns { r, l, streets: vec![], houses: vec![], squares: vec![], parks: vec![], lines: vec![], first: (0, 0) };
        for i in 0..n.sites.len() {
            me.first = (me.houses.len(), me.streets.len());
            let mut rng = Rng::new(l.seed, 5000, i as i64);
            match r.places[n.sites[i].place].layout {
                Layout::Streets => me.streets(n, i, &mut rng),
                Layout::OldTown => me.old_town(n, i, &mut rng),
                Layout::Along => me.along(n, i, &mut rng),
                Layout::Yard => me.yard(n, i, &mut rng),
                Layout::Laid => {}
            }
        }
        let mut first = n.sites.len() - l.isles.iter().map(|i| i.plan.sites.len()).sum::<usize>();
        for isle in &l.isles {
            for (k, (kind, x, z, quarter, site)) in isle.plan.houses.iter().enumerate() {
                let (h, at) = (&r.houses[r.house(kind)], isle.at + DVec2::new(*x, *z));
                let half = if quarter % 2 == 0 { DVec2::new(h.width as f64, h.depth as f64) } else { DVec2::new(h.depth as f64, h.width as f64) } / 2.0;
                me.houses.push(House { kind: r.house(kind), site: first + site, at, y: l.base(at), quarter: *quarter, half, seed: Rng::new(l.seed, 5002, k as i64).next() });
            }
            me.streets.extend(isle.plan.streets.iter().map(|s| Street { a: isle.at + DVec2::from(s.a), b: isle.at + DVec2::from(s.b), half: s.half, walk: 0.0 }));
            first += isle.plan.sites.len();
        }
        if let Some(h) = r.railway.as_ref().and_then(|r| r.house.as_ref()) {
            let kind = r.house(h);
            for (site, k) in n.stations.clone() {
                me.first = (0, 0);
                let (a, b) = (n.rails[k.saturating_sub(1)].at, n.rails[(k + 1).min(n.rails.len() - 1)].at);
                let side = (b - a).normalize_or(DVec2::X).perp();
                let mut rng = Rng::new(l.seed, 5001, site as i64);
                for off in [15.0, -15.0, 19.0, -19.0, 24.0, -24.0] {
                    if me.put(n, site, kind, n.rails[k].at + side * off, facing(-side * off), &mut rng) {
                        break;
                    }
                }
            }
        }
        me
    }

    /// Build a house if there is room for it.
    pub(crate) fn put(&mut self, n: &Network, site: usize, kind: usize, at: DVec2, quarter: u8, rng: &mut Rng) -> bool {
        let h = &self.r.houses[kind];
        let half = if quarter % 2 == 0 { DVec2::new(h.width as f64, h.depth as f64) } else { DVec2::new(h.depth as f64, h.width as f64) } / 2.0;
        let house = House { kind, site, at: at.round(), y: 0.0, quarter, half, seed: rng.next() };
        if self.l.lines.iter().any(|w| w.off(house.at).abs() < half.max_element() + 6.0 + if w.kind == crate::recipe::BarrierKind::Mines { w.half } else { 0.0 }) {
            return false;
        }
        let shelf = n.shelves.iter().find(|s| s.0.distance(house.at) + half.length() * 0.7 < s.1 as f64);
        let corners = [DVec2::ZERO, DVec2::ONE, DVec2::new(1.0, -1.0), DVec2::new(-1.0, 1.0), DVec2::NEG_ONE].map(|c| shelf.map_or_else(|| self.l.base(house.at + c * half), |s| s.2));
        let (lo, hi) = corners.iter().fold((f32::MAX, f32::MIN), |(l, h), c| (l.min(*c), h.max(*c)));
        if lo < 1.0 || hi - lo > 5.5 || self.l.rivers_at(house.at).any(|(w, d, _)| d < w[0].half + half.max_element() as f32 + 8.0) {
            return false;
        }
        // Rows stand wall to wall.
        let apart = if h.row { -0.01 } else { 1.4 };
        let room = |o: &House| { let d = (o.at - house.at).abs() - o.half - half; let apart = if self.r.houses[o.kind].row { apart } else { 1.4 }; d.x > apart || d.y > apart };
        if !self.houses[self.first.0..].iter().all(room) {
            return false;
        }
        // Lines may touch neither walls nor the step in front of them.
        let near = half.length() + 12.0;
        let line = |a: DVec2, b: DVec2, wide: f32| {
            if (a - house.at).length().min((b - house.at).length()) > near + a.distance(b) {
                return true;
            }
            let steps = (a.distance(b) / 3.0).ceil().max(1.0) as usize;
            (0..=steps).all(|k| house.distance(a.lerp(b, k as f64 / steps as f64)) > wide)
        };
        if !self.streets[self.first.1..].iter().all(|s| line(s.a, s.b, s.half + 0.9)) {
            return false;
        }
        let s = &n.sites[site];
        let reach = s.radius as f64 * 1.4 + 80.0;
        for w in n.at_node.get(s.node).into_iter().flatten().chain(&n.near_roads[site]) {
            let w = &n.roads[*w];
            if !w.points.windows(2).filter(|p| p[0].at.distance(house.at) < reach.min(near + 30.0)).all(|p| p[0].town && p[1].town || line(p[0].at, p[1].at, w.kind.half() + 0.9)) {
                return false;
            }
        }
        if n.rails.windows(2).any(|p| p[0].at.distance_squared(house.at) < (near + 20.0).powi(2) && !p[0].free && !line(p[0].at, p[1].at, 5.0)) {
            return false;
        }
        self.houses.push(House { y: corners.iter().sum::<f32>() / 5.0, ..house });
        true
    }

    fn pick(&self, s: &Site, rng: &mut Rng) -> Option<usize> {
        let p = &self.r.places[s.place];
        (!p.houses.is_empty()).then(|| self.r.house_in(s.band, self.r.house(&p.houses[rng.weighted(p.houses.iter().map(|h| h.1))].0)))
    }

    fn streets(&mut self, n: &mut Network, site: usize, rng: &mut Rng) {
        let s = n.sites[site].clone();
        let p = &self.r.places[s.place];
        let r = s.radius as f64;
        let lines = |rng: &mut Rng| {
            let mut v = vec![0.0];
            for side in [-1.0, 1.0] {
                let mut at = 0.0;
                while at < r * 1.1 {
                    at += rng.range(58.0, 82.0).round() as f64;
                    v.push(at * side);
                }
            }
            v.sort_by(f64::total_cmp);
            v
        };
        let (xs, zs) = (lines(rng), lines(rng));
        let inside = |q: DVec2| paved(self.l.seed, s.at, s.radius, q) > 0.5 && self.l.base(q) > 1.5;
        let mut crossings = vec![];
        let mut add = |me: &mut Vec<Street>, a: DVec2, b: DVec2, main: bool| {
            // Some blocks are larger than others.
            if inside(a) && inside(b) && (main || rng.f() > 0.17) {
                crossings.extend([a, b]);
                me.push(Street { a, b, half: if main { 4.4 } else { 3.4 }, walk: 0.0 });
            }
        };
        let mut streets = vec![];
        for (i, x) in xs.iter().enumerate() {
            for (j, z) in zs.iter().enumerate() {
                let q = s.at + DVec2::new(*x, *z);
                if i + 1 < xs.len() {
                    add(&mut streets, q, s.at + DVec2::new(xs[i + 1], *z), *z == 0.0);
                }
                if j + 1 < zs.len() {
                    add(&mut streets, q, s.at + DVec2::new(*x, zs[j + 1]), *x == 0.0);
                }
            }
        }
        // Roads end at the edge of the town, where the nearest street takes over.
        for w in n.near_roads[site].clone() {
            let w = &mut n.roads[w];
            w.points.iter_mut().for_each(|q| q.town |= inside(q.at));
            for q in w.points.windows(2).filter(|q| q[0].town != q[1].town) {
                let gate = if q[0].town { q[0].at } else { q[1].at };
                if let Some(c) = crossings.iter().min_by(|a, b| a.distance(gate).total_cmp(&b.distance(gate))) {
                    streets.push(Street { a: *c, b: gate, half: w.kind.half(), walk: 0.0 });
                }
            }
        }
        self.streets.extend(&streets);
        // The square: a block beside the main crossing that stays open, with the church in it.
        let next = |v: &[f64]| *v.iter().find(|x| **x > 0.0).unwrap_or(&60.0);
        let (sx, sz) = (next(&xs), next(&zs));
        let middle = s.at + DVec2::new(sx, sz) / 2.0;
        self.squares.push((middle, DVec2::new(sx, sz) / 2.0));
        let mut once = p.once.iter().map(|h| self.r.house_in(s.band, self.r.house(h)));
        if let Some(k) = once.next() {
            self.put(n, site, k, middle + DVec2::new(0.0, sz * 0.5 - 6.0 - self.r.houses[k].depth as f64 / 2.0), 0, rng);
        }
        let mut once: Vec<usize> = once.collect();
        once.reverse();
        streets.sort_by(|a, b| ((a.a + a.b) / 2.0).distance(s.at).total_cmp(&((b.a + b.b) / 2.0).distance(s.at)));
        for t in streets.iter().filter(|t| t.a.x == t.b.x || t.a.y == t.b.y) {
            let along = (t.b - t.a).normalize();
            let length = t.a.distance(t.b);
            for side in [along.perp(), -along.perp()] {
                let mut at = 5.0 + rng.range(0.0, 3.0) as f64;
                while at < length - 8.0 {
                    let Some(kind) = once.last().copied().or_else(|| self.pick(&s, rng)) else { return };
                    let h = &self.r.houses[kind];
                    let q = t.a + along * (at + h.width as f64 / 2.0) + side * (t.half as f64 + 2.2 + h.depth as f64 / 2.0);
                    let far = (q.distance(s.at) / r) as f32;
                    let in_square = (q - middle).abs().x < sx / 2.0 && (q - middle).abs().y < sz / 2.0;
                    if at + h.width as f64 > length - 4.0 {
                        break;
                    }
                    if !in_square && (once.last().is_some() || rng.f() < p.dense * (1.12 - 0.5 * far * far)) && self.put(n, site, kind, q, facing(-side), rng) {
                        once.pop();
                        at += h.width as f64 + if rng.f() < 0.7 { rng.range(2.0, 4.0) } else { rng.range(6.0, 11.0) } as f64;
                    } else {
                        at += 7.0;
                    }
                }
            }
        }
    }

    fn along(&mut self, n: &Network, site: usize, rng: &mut Rng) {
        let s = n.sites[site].clone();
        let p = &self.r.places[s.place];
        let mut once: Vec<usize> = p.once.iter().rev().map(|h| self.r.house_in(s.band, self.r.house(h))).collect();
        let mut spots: Vec<(DVec2, DVec2, Road)> = vec![];
        for w in &n.near_roads[site] {
            let w = &n.roads[*w];
            for q in w.points.windows(2) {
                if q[0].at.distance(s.at) < s.radius as f64 && !q[0].free {
                    spots.push((q[0].at, (q[1].at - q[0].at).normalize_or(DVec2::X), w.kind));
                }
            }
        }
        spots.sort_by(|a, b| a.0.distance(s.at).total_cmp(&b.0.distance(s.at)));
        // Most doors of a village look the same way, out of the wind.
        let lee = if rng.f() < 0.5 { 1.0 } else { -1.0 };
        for (at, along, road) in spots {
            for side in [along.perp(), -along.perp()] {
                for row in 0..2 {
                    let Some(kind) = once.last().copied().or_else(|| self.pick(&s, rng)) else { return };
                    let far = (at.distance(s.at) / s.radius as f64) as f32;
                    let own = once.is_empty();
                    let second = if p.gables > 0.0 { 0.12 } else { 0.35 };
                    let chance = if own { p.dense * (1.0 - 0.6 * far) * [1.0, second][row] } else { 1.0 };
                    let h = &self.r.houses[kind];
                    let gable = own && p.gables > 0.0 && rng.f() < p.gables;
                    let mut off = road.half() + 5.0 + rng.range(0.0, 5.0) + h.depth.max(h.width) / 2.0 + row as f32 * 24.0;
                    let mut q = at;
                    if own && p.gables > 0.0 {
                        // Nobody measured: some stand at the road, some far back, and none as far from the next as the others.
                        off += if rng.f() < 0.22 { rng.range(4.0, 11.0) } else { rng.range(-1.5, 1.5) };
                        q += along * rng.range(-4.0, 4.0) as f64;
                    }
                    let way = along * if (rng.f() < 0.85) == (lee > 0.0) { 1.0 } else { -1.0 };
                    let quarter = facing(if gable { way } else { -side });
                    if own && p.green > 0.0 && (q + side * off as f64).distance(s.at) < p.green as f64 + h.width as f64 / 2.0 {
                        continue;
                    }
                    if rng.f() < chance && self.put(n, site, kind, q + side * off as f64, quarter, rng) {
                        once.pop();
                        if gable && !self.has_yards() {
                            self.houses.pop();
                        } else if own && !p.behind.is_empty() && rng.f() < 0.6 {
                            let house = *self.houses.last().expect("it was just built");
                            let k = self.r.house_in(s.band, self.r.house(&p.behind[rng.weighted(p.behind.iter().map(|h| h.1))].0));
                            let back = front(facing(side));
                            let deep = (house.half * back).length() + self.r.houses[k].depth.max(self.r.houses[k].width) as f64 / 2.0 + rng.range(3.0, 8.0) as f64;
                            let aside = back.perp() * rng.range(-4.0, 4.0) as f64;
                            // It looks into the yard, or to the house.
                            let look = if gable && rng.f() < 0.6 { house.quarter } else { facing(-side) };
                            if self.put(n, site, k, house.at + back * deep + aside, look, rng) && !self.has_yards() {
                                self.houses.pop();
                            }
                        }
                    }
                }
            }
        }
    }

    /// The last house leaves room before all doors of its place, and has room before its own.
    fn has_yards(&self) -> bool {
        let (last, others) = self.houses[self.first.0..].split_last().expect("a house");
        let clear = |h: &House, o: &House| o.distance(h.door() + front(h.quarter) * 3.0) > 1.6;
        others.iter().all(|o| clear(last, o) && clear(o, last))
    }

    fn yard(&mut self, n: &Network, site: usize, rng: &mut Rng) {
        let s = n.sites[site].clone();
        let turn = rng.below(4);
        for (i, h) in self.r.places[s.place].once.iter().enumerate() {
            let kind = self.r.house_in(s.band, self.r.house(h));
            for k in 0..8 {
                let q = (i + turn + k) % 4;
                let d = front(q as u8);
                let off = 13.0 + self.r.houses[kind].depth as f64 / 2.0 + (k / 4) as f64 * 8.0;
                let slide = d.perp() * rng.range(-6.0, 6.0) as f64;
                if self.put(n, site, kind, s.at + d * off + slide, facing(-d), rng) {
                    break;
                }
            }
        }
    }
}

/// How dense the woods are, 0 to 1.
pub fn woods(r: &Recipe, seed: u64, m: (usize, usize, f32), p: DVec2, height: f32, slope: f32) -> f32 {
    let share = crate::relief::blend(r, m, |b| b.woods);
    let line = crate::relief::blend(r, m, |b| b.treeline.min(5000.0));
    // Woods keep to the slopes, where nobody ploughs.
    let n = fbm(seed ^ 101, p.x, p.y, 1100.0, 4) * 0.9 + (slope * 1.3).min(0.3) - 0.1;
    let edge = 0.42 - share * 0.9;
    let line = ((line - height) / 120.0 + noise(seed ^ 102, p.x / 90.0, p.y / 90.0)).clamp(0.0, 1.0);
    ((n - edge) * 9.0).clamp(0.0, 1.0) * line * (1.0 - ((slope - 0.75) * 4.0).clamp(0.0, 1.0))
}
