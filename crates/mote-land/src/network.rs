//! Where people settled, and the roads and the railway between them.

use crate::noise::{hash, noise, Rng};
use crate::recipe::{Layout, Place, Recipe, Road};
use crate::relief::{mix, soften, Low, Relief, AROUND, CELL};
use mote_core::glam::DVec2;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

#[derive(Clone, Debug)]
pub struct Site {
    /// Index into the recipe's `places`.
    pub place: usize,
    pub band: usize,
    pub name: String,
    pub at: DVec2,
    pub radius: f32,
    /// Direction of the main street in radians.
    pub angle: f32,
    pub people: u32,
    /// Its point of the road network.
    pub node: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct WayPoint {
    pub at: DVec2,
    /// Height of the surface.
    pub y: f32,
    /// Off the ground: a bridge, or for rails also a tunnel.
    pub free: bool,
    /// Inside a town, whose streets are there instead.
    pub town: bool,
}
/// A piece of road or railway from one node to another.
pub struct Way {
    pub kind: Road,
    pub ends: (usize, usize),
    pub points: Vec<WayPoint>,
    pub length: f32,
}

#[derive(Default)]
pub struct Network {
    pub sites: Vec<Site>,
    /// Crossings, ends and places.
    pub nodes: Vec<DVec2>,
    pub roads: Vec<Way>,
    /// Roads that come near each place.
    pub near_roads: Vec<Vec<usize>>,
    /// Roads at each node.
    pub at_node: Vec<Vec<usize>>,
    pub rails: Vec<WayPoint>,
    /// Where a road crosses each point of the relief that lies on one.
    pub on_road: HashMap<u32, DVec2>,
    /// Neighbouring points of the relief that a road connects.
    pub links: std::collections::HashSet<(u32, u32)>,
    /// Places on the railway in order, and the point of `rails` where they lie.
    pub stations: Vec<(usize, usize)>,
}

/// Places large enough that people travel there, in contrast to single farms.
fn is_town(r: &Recipe, s: &Site) -> bool {
    r.places[s.place].layout != Layout::Yard
}

impl Network {
    pub fn new(r: &Recipe, l: &Relief) -> Network {
        let mut n = Network::default();
        n.settle(r, l);
        let mut grid = Roads { l, edges: BTreeMap::new() };
        n.connect(r, l, &mut grid);
        n.chains(l, &grid);
        n.near_roads = n.sites.iter().map(|s| {
            let reach = s.radius as f64 * 1.3 + 40.0;
            (0..n.roads.len()).filter(|w| n.roads[*w].points.iter().any(|p| (p.at - s.at).length_squared() < reach * reach)).collect()
        }).collect();
        n.railway(r, l);
        n
    }

    fn settle(&mut self, r: &Recipe, l: &Relief) {
        let mut used: HashMap<String, u32> = HashMap::new();
        for (pi, p) in r.places.iter().enumerate() {
            let mut rng = Rng::new(l.seed, 1000 + pi as i64, 0);
            let mut found: Vec<(f32, DVec2, usize)> = vec![];
            for _ in 0..(p.count * 60).max(5000) {
                let edge = l.half - p.radius as f64 - 250.0;
                let at = DVec2::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * edge;
                let m = mix(r, l.seed, at);
                let band = if m.2 < 0.5 { m.0 } else { m.1 };
                if !p.bands.is_empty() && !p.bands.contains(&r.bands[band].name) {
                    continue;
                }
                if let Some(score) = suits(l, at, p) {
                    found.push((score + rng.f() * 0.4, at, band));
                }
            }
            // Every band gets its share, although the plain would be the best place for everything.
            found.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut waiting: Vec<std::collections::VecDeque<(f32, DVec2, usize)>> = vec![Default::default(); r.bands.len()];
            found.into_iter().for_each(|f| waiting[f.2].push_back(f));
            let mut taken = vec![0; r.bands.len()];
            let mut left = p.count;
            while left > 0 {
                let Some(next) = (0..waiting.len()).filter(|b| !waiting[*b].is_empty()).min_by_key(|b| (taken[*b], *b)) else { break };
                let (_, at, band) = waiting[next].pop_front().unwrap();
                let free = self.sites.iter().all(|s| {
                    let o = &r.places[s.place];
                    let apart = if s.place == pi { p.apart } else { (p.radius + o.radius) * 1.15 + if p.layout == Layout::Yard { 60.0 } else { 0.35 * p.apart } };
                    s.at.distance(at) > apart as f64
                });
                if !free {
                    continue;
                }
                left -= 1;
                taken[band] += 1;
                let names = &r.bands[band].names;
                let name = if p.layout == Layout::Yard || names.is_empty() {
                    String::new()
                } else {
                    let first = rng.below(names.len());
                    let name = (0..names.len()).map(|i| &names[(first + i) % names.len()]).find(|n| !used.contains_key(*n)).unwrap_or(&names[first]);
                    let k = used.entry(name.clone()).or_default();
                    *k += 1;
                    if *k > 1 { format!("{name} {k}") } else { name.clone() }
                };
                let people = (p.people as f32 * rng.range(0.7, 1.3)).round() as u32;
                // Main streets run along the slope.
                let g = DVec2::new((l.base(at + DVec2::X * 120.0) - l.base(at - DVec2::X * 120.0)) as f64, (l.base(at + DVec2::Y * 120.0) - l.base(at - DVec2::Y * 120.0)) as f64);
                let angle = if g.length() > 4.0 { libm::atan2(g.x, -g.y) as f32 } else { rng.range(0.0, 1.6) };
                self.sites.push(Site { place: pi, band, name, at, radius: p.radius, angle, people, node: 0 });
            }
        }
    }

    fn connect(&mut self, r: &Recipe, l: &Relief, grid: &mut Roads) {
        // Large places first, each to the nearest ones that are connected; then farms to any road.
        let mut order: Vec<usize> = (0..self.sites.len()).collect();
        order.sort_by_key(|i| {
            let s = &self.sites[*i];
            (Reverse(is_town(r, s)), Reverse(r.places[s.place].road), Reverse(r.places[s.place].radius as i64), *i)
        });
        let mut done: Vec<usize> = vec![];
        for i in order {
            let s = &self.sites[i];
            let road = r.places[s.place].road;
            if !is_town(r, s) {
                grid.find(l.index(s.at), None, road);
                continue;
            }
            let mut near = done.clone();
            near.sort_by(|a, b| self.sites[*a].at.distance(s.at).total_cmp(&self.sites[*b].at.distance(s.at)));
            let ways = if road == Road::Main { 2 } else { 1 };
            for o in near.into_iter().take(ways) {
                grid.find(l.index(s.at), Some(l.index(self.sites[o].at)), road);
            }
            // A second way to a neighbour of the same kind, so that there is more than one road in.
            if road == Road::Side {
                let twin = done.iter().copied().filter(|o| self.sites[*o].place == s.place).min_by(|a, b| self.sites[*a].at.distance(s.at).total_cmp(&self.sites[*b].at.distance(s.at)));
                if let Some(o) = twin.filter(|o| self.sites[*o].at.distance(s.at) < 4000.0) {
                    grid.find(l.index(s.at), Some(l.index(self.sites[o].at)), road);
                }
            }
            done.push(i);
        }
    }

    /// Turn edges of the grid into lines between crossings, and give them a height.
    fn chains(&mut self, l: &Relief, grid: &Roads) {
        let mut around: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (a, b) in grid.edges.keys() {
            around.entry(*a).or_default().push(*b);
            around.entry(*b).or_default().push(*a);
        }
        let kind = |a: u32, b: u32| grid.edges[&(a.min(b), a.max(b))];
        let mut site_at: BTreeMap<u32, usize> = BTreeMap::new();
        for (i, s) in self.sites.iter().enumerate() {
            site_at.insert(l.index(s.at) as u32, i);
        }
        let is_node = |i: u32| around[&i].len() != 2 || site_at.contains_key(&i) || { let a = &around[&i]; kind(i, a[0]) != kind(i, a[1]) };
        let place = |i: u32| match site_at.get(&i) {
            Some(s) => self.sites[*s].at,
            None => {
                let p = l.at(i as usize);
                p + DVec2::new(noise(l.seed ^ 71, p.x / 230.0, p.y / 230.0) as f64, noise(l.seed ^ 72, p.x / 230.0, p.y / 230.0) as f64) * 42.0
            }
        };
        self.on_road = around.keys().map(|i| (*i, place(*i))).collect();
        self.links = grid.edges.keys().copied().collect();
        let mut number: BTreeMap<u32, usize> = BTreeMap::new();
        for i in around.keys().filter(|i| is_node(**i)) {
            number.insert(*i, self.nodes.len());
            self.nodes.push(place(*i));
        }
        let ground = |p: DVec2| -> (f32, bool) {
            // Over water a road needs a bridge.
            let mut best = (l.base(p), false);
            for (w, d, t) in l.rivers_at(p) {
                let (level, half) = (w[0].level + (w[1].level - w[0].level) * t, w[0].half);
                if d < half + 5.0 {
                    best = (level + 2.2 + half * 0.05, true);
                } else if d < half + 45.0 && !best.1 {
                    best.0 = best.0.max(level + 1.2);
                }
            }
            (best.0.max(1.4), best.1)
        };
        let ends: Vec<f32> = self.nodes.iter().map(|p| ground(*p).0).collect();
        for (&start, &a) in &number {
            for &first in &around[&start] {
                let mut line = vec![start, first];
                while !number.contains_key(line.last().unwrap()) {
                    let (before, here) = (line[line.len() - 2], line[line.len() - 1]);
                    line.push(*around[&here].iter().find(|n| **n != before).unwrap());
                }
                let last = *line.last().unwrap();
                let b = number[&last];
                // Every line is found from both ends.
                if (last, line[line.len() - 2]) < (start, first) || (a == b && line[1] > line[line.len() - 2]) {
                    continue;
                }
                let mut p: Vec<DVec2> = line.iter().map(|i| place(*i)).collect();
                for _ in 0..2 {
                    p = soften(&p, |a, b, t| a.lerp(b, t as f64));
                }
                let mut points: Vec<WayPoint> = spread(&p, 12.0).into_iter().map(|at| { let (y, free) = ground(at); WayPoint { at, y, free, town: false } }).collect();
                let k = points.len() - 1;
                (points[0].y, points[k].y) = (ends[a], ends[b]);
                level(&mut points, 40, true);
                self.at_node.resize(self.nodes.len(), vec![]);
                self.at_node[a].push(self.roads.len());
                self.at_node[b].push(self.roads.len());
                let length = points.windows(2).map(|w| w[0].at.distance(w[1].at) as f32).sum();
                self.roads.push(Way { kind: kind(start, first), ends: (a, b), points, length });
            }
        }
        self.at_node.resize(self.nodes.len(), vec![]);
        for (i, s) in site_at.iter().map(|(k, v)| (number.get(k), *v)).filter_map(|(k, v)| Some((*k?, v))) {
            self.sites[s].node = i;
        }
        // Farms on one point of the grid with another place.
        for s in 0..self.sites.len() {
            let at = self.sites[s].at;
            if self.nodes.get(self.sites[s].node).is_none_or(|n| n.distance(at) > 1.0) {
                self.sites[s].node = (0..self.nodes.len()).min_by(|a, b| self.nodes[*a].distance(at).total_cmp(&self.nodes[*b].distance(at))).unwrap_or(0);
            }
        }
        // The main street follows the largest road.
        for s in &mut self.sites {
            let best = self.at_node.get(s.node).into_iter().flatten().max_by_key(|w| (self.roads[**w].kind, Reverse(**w)));
            if let Some(w) = best {
                let w = &self.roads[*w];
                let far = w.points.iter().map(|p| p.at - s.at).filter(|d| d.length() > s.radius as f64 * 0.5).min_by(|a, b| a.length().total_cmp(&b.length()));
                if let Some(d) = far {
                    s.angle = libm::atan2(d.y, d.x) as f32;
                }
            }
        }
    }

    fn railway(&mut self, r: &Recipe, l: &Relief) {
        let Some(rail) = &r.railway else { return };
        let mut on: Vec<usize> = (0..self.sites.len()).filter(|i| rail.stations.contains(&r.places[self.sites[*i].place].kind)).collect();
        on.sort_by(|a, b| self.sites[*a].at.y.total_cmp(&self.sites[*b].at.y));
        // Leave out what lies too near to the one before, then what makes the longest detour.
        while on.len() > 2 {
            let detour = |k: usize| { let p = |i: usize| self.sites[on[i]].at; p(k - 1).distance(p(k)) + p(k).distance(p(k + 1)) - p(k - 1).distance(p(k + 1)) };
            let worst = (1..on.len() - 1).max_by(|a, b| detour(*a).total_cmp(&detour(*b))).unwrap();
            if on.len() <= rail.most && detour(worst) < 3000.0 {
                break;
            }
            on.remove(worst);
        }
        if on.len() < 2 {
            return;
        }
        // Past the houses, not through them, on the side where the ground is best and the way short.
        let middle = |k: usize| self.sites[on[k]].at;
        let stops: Vec<usize> = (0..on.len()).map(|k| {
            let s = &self.sites[on[k]];
            let toward = (middle((k + 1).min(on.len() - 1)) - s.at).normalize_or_zero() + (middle(k.saturating_sub(1)) - s.at).normalize_or_zero();
            let price = |i: usize| {
                let far = l.at(i).distance(s.at) as f32 - s.radius;
                if l.height[i] < 3.0 || !l.water[i].is_nan() || far < 40.0 {
                    return f32::MAX;
                }
                far / 100.0 + l.slope(i) * 20.0 - (l.at(i) - s.at).normalize_or_zero().dot(toward) as f32
            };
            let reach = (s.radius as f64 / CELL) as i32 + 4;
            let c = l.index(s.at);
            let around = (-reach..=reach).flat_map(|z| (-reach..=reach).map(move |x| (x, z))).filter_map(|d| l.beside(c, d));
            around.min_by(|a, b| price(*a).total_cmp(&price(*b))).unwrap_or(c)
        }).collect();
        let mut line: Vec<usize> = vec![];
        let mut marks = vec![];
        for (k, w) in on.windows(2).enumerate() {
            let leg = search(l, stops[k], &|i| i == stops[k + 1], &|_| 0.0, usize::MAX, &|a, b, far| {
                let slope = (l.height[a] - l.height[b]).abs() / far;
                if l.height[b] <= 1.0 {
                    return None;
                }
                let water = if l.water[b].is_nan() { 0.0 } else { 260.0 };
                let town = self.sites.iter().filter(|s| s.radius > 100.0).any(|s| s.at.distance(l.at(b)) < s.radius as f64 * 0.95);
                // A tunnel costs the same however high the mountain is.
                Some(far * (1.0 + (slope / 0.02).powi(2)).min(5.0) + water + if town { 3000.0 } else { 0.0 })
            });
            let Some(leg) = leg else { continue };
            marks.push((w[0], line.len()));
            line.extend(&leg[..leg.len() - 1]);
        }
        let Some(last) = on.last() else { return };
        marks.push((*last, line.len()));
        line.push(stops[stops.len() - 1]);
        let mut p: Vec<DVec2> = line.iter().map(|i| l.at(*i)).collect();
        let stops: Vec<DVec2> = marks.iter().map(|m| p[m.1]).collect();
        // Trains need wide curves.
        for _ in 0..14 {
            let old = p.clone();
            for i in 1..p.len() - 1 {
                p[i] = old[i] * 0.4 + (old[i - 1] + old[i + 1]) * 0.3;
            }
        }
        p = soften(&soften(&p, |a, b, t| a.lerp(b, t as f64)), |a, b, t| a.lerp(b, t as f64));
        let mut points: Vec<WayPoint> = spread(&p, 15.0).into_iter().map(|at| WayPoint { at, y: l.base(at).max(3.0), free: false, town: false }).collect();
        let ground: Vec<f32> = points.iter().map(|p| p.y).collect();
        let stations: Vec<usize> = stops.iter().map(|at| (0..points.len()).min_by(|a, b| points[*a].at.distance(*at).total_cmp(&points[*b].at.distance(*at))).unwrap()).collect();
        // Level at the platforms.
        for k in &stations {
            let y = points[*k].y;
            points[k.saturating_sub(5)..(k + 6).min(ground.len())].iter_mut().for_each(|p| (p.y, p.free) = (y, true));
        }
        level(&mut points, 900, true);
        for (p, g) in points.iter_mut().zip(ground) {
            p.free = p.y < g - 11.0 || p.y > g + 7.0;
        }
        for p in &mut points {
            for (w, d, _) in l.rivers_at(p.at) {
                if d < w[0].half + 6.0 {
                    p.free = true;
                    p.y = p.y.max(w[0].level + 3.5);
                }
            }
        }
        self.stations = marks.iter().zip(stations).map(|(m, k)| (m.0, k)).collect();
        self.rails = points;
    }

    /// A way on foot across the land, as points about 100 m apart: along roads where that is not much
    /// longer, over bridges, around lakes and cliffs. `None` when there is none, or only a very long one.
    pub fn route(&self, l: &Relief, from: DVec2, to: DVec2) -> Option<Vec<DVec2>> {
        let (a, b) = (l.index(from), l.index(to));
        if a == b {
            return Some(vec![to]);
        }
        let line = search(l, a, &|i| i == b, &|i| l.at(i).distance(to) as f32 * 0.7 - 100.0, 2500 + (from.distance(to) / 2.0) as usize, &|i, o, far| {
            if self.links.contains(&(i.min(o) as u32, i.max(o) as u32)) {
                return Some(far * 0.7);
            }
            let slope = (l.height[i] - l.height[o]).abs() / far;
            // Brooks can be waded through, rivers cannot.
            if l.height[o] < 0.3 || slope > 0.75 || !l.water[o].is_nan() && l.area[o] > 14.0 && o != b {
                return None;
            }
            Some(far * (1.0 + (slope / 0.25).powi(2)) + if l.water[o].is_nan() { 0.0 } else { 150.0 })
        })?;
        let mut out: Vec<DVec2> = line[1..line.len() - 1].iter().map(|i| self.on_road.get(&(*i as u32)).copied().unwrap_or_else(|| l.at(*i))).collect();
        // Do not walk back to the first point of the grid.
        while out.len() > 1 && out[1].distance(from) < out[1].distance(out[0]) {
            out.remove(0);
        }
        while out.len() > 1 && out[out.len() - 2].distance(to) < out[out.len() - 2].distance(out[out.len() - 1]) {
            out.pop();
        }
        out.push(to);
        Some(out)
    }
}

/// How good a place is to live at, or `None` if nobody could build there.
fn suits(l: &Relief, at: DVec2, place: &Place) -> Option<f32> {
    let (radius, harbour) = (place.radius, place.harbour);
    let i = l.index(at);
    if l.height[i] < 3.0 || !l.water[i].is_nan() {
        return None;
    }
    let steps = ((radius as f64 / CELL).ceil() as i32).max(1);
    let (mut lo, mut hi, mut sea, mut water, mut all) = (f32::MAX, f32::MIN, 0, 0, 0);
    for z in -steps..=steps {
        for x in -steps..=steps {
            let Some(o) = l.beside(i, (x, z)) else { continue };
            all += 1;
            if l.height[o] < 0.5 {
                sea += 1;
            } else {
                (lo, hi) = (lo.min(l.height[o]), hi.max(l.height[o]));
            }
            water += !l.water[o].is_nan() as i32;
        }
    }
    let slope = (hi - lo) / (2.0 * radius.max(CELL as f32));
    if slope > 0.16 || sea * 10 > all * 4 || water * 10 > all * 3 || water > 0 && place.layout == Layout::Streets {
        return None;
    }
    if harbour && sea * 20 < all {
        return None;
    }
    // Near a river, but not in it.
    let near = (-4..=4).any(|z| (-4..=4).any(|x| l.beside(i, (x, z)).is_some_and(|o| !l.water[o].is_nan())));
    Some(1.0 - slope * 6.0 + if near { 0.5 } else { 0.0 } + if harbour { sea as f32 / all as f32 } else { 0.0 })
}

struct Roads<'a> {
    l: &'a Relief,
    edges: BTreeMap<(u32, u32), Road>,
}
impl Roads<'_> {
    /// Build the cheapest road from one point to another, or to any road.
    fn find(&mut self, from: usize, to: Option<usize>, kind: Road) {
        let l = self.l;
        let mut touched = std::collections::HashSet::new();
        for (a, b) in self.edges.keys() {
            touched.extend([*a as usize, *b as usize]);
        }
        if to.is_none() && touched.contains(&from) {
            return;
        }
        let goal = |i: usize| match to { Some(t) => i == t, None => touched.contains(&i) };
        let line = search(l, from, &goal, &|_| 0.0, usize::MAX, &|a, b, far| {
            if l.height[b] <= 1.0 {
                return None;
            }
            if let Some(k) = self.edges.get(&(a.min(b) as u32, a.max(b) as u32)) {
                return Some(far * if *k >= kind { 0.35 } else { 0.5 });
            }
            let slope = (l.height[a] - l.height[b]).abs() / far;
            let water = if l.water[b].is_nan() { 0.0 } else { 250.0 + l.area[b].sqrt() * 20.0 };
            Some(far * (1.0 + (slope / 0.07).powi(2)).min(60.0) + water)
        });
        for w in line.iter().flat_map(|l| l.windows(2)) {
            let k = self.edges.entry((w[0].min(w[1]) as u32, w[0].max(w[1]) as u32)).or_insert(kind);
            *k = (*k).max(kind);
        }
    }
}

/// The cheapest line over the grid. `cost` gets two neighbours and their distance.
/// The cheapest line of neighbouring points. `ahead` is a cost that remains at least; the
/// search gives up after `most` points.
fn search(l: &Relief, from: usize, goal: &dyn Fn(usize) -> bool, ahead: &dyn Fn(usize) -> f32, most: usize, cost: &dyn Fn(usize, usize, f32) -> Option<f32>) -> Option<Vec<usize>> {
    let mut best: HashMap<usize, (f32, usize)> = HashMap::from([(from, (0.0, from))]);
    let mut open = BinaryHeap::from([Reverse((Low(ahead(from)), from))]);
    let mut looked = 0;
    while let Some(Reverse((Low(d), i))) = open.pop() {
        looked += 1;
        if looked > most {
            return None;
        }
        if goal(i) && i != from {
            let mut line = vec![i];
            while line[line.len() - 1] != from {
                line.push(best[&line[line.len() - 1]].1);
            }
            line.reverse();
            return Some(line);
        }
        let known = best[&i].0;
        if d > known + ahead(i) + 0.01 {
            continue;
        }
        for (k, dir) in AROUND.iter().enumerate() {
            let Some(o) = l.beside(i, *dir) else { continue };
            let far = CELL as f32 * if k < 4 { 1.0 } else { std::f32::consts::SQRT_2 };
            let Some(c) = cost(i, o, far) else { continue };
            // A little uneven, so that roads on a plain do not all run in eight directions.
            let c = c * (1.0 + (hash(l.seed ^ 81, o as i64, 0) % 256) as f32 / 1600.0);
            let next = known + c;
            if best.get(&o).is_none_or(|b| next < b.0) {
                best.insert(o, (next, i));
                open.push(Reverse((Low(next + ahead(o)), o)));
            }
        }
    }
    None
}

/// Points about `step` metres apart along a line, both ends kept.
fn spread(p: &[DVec2], step: f64) -> Vec<DVec2> {
    let total: f64 = p.windows(2).map(|w| w[0].distance(w[1])).sum();
    let n = (total / step).ceil().max(1.0) as usize;
    let mut out = vec![p[0]];
    let (mut i, mut before) = (0, 0.0);
    for k in 1..n {
        let want = total * k as f64 / n as f64;
        while i + 2 < p.len() && before + p[i].distance(p[i + 1]) < want {
            before += p[i].distance(p[i + 1]);
            i += 1;
        }
        let d = p[i].distance(p[i + 1]).max(1e-9);
        out.push(p[i].lerp(p[i + 1], ((want - before) / d).min(1.0)));
    }
    out.push(p[p.len() - 1]);
    out
}

/// Even out the height along a line. The ends stay, and so do bridges if `keep`.
fn level(p: &mut [WayPoint], times: usize, keep: bool) {
    for t in 0..times {
        // Forwards and backwards in turn, which moves heights faster along long lines.
        let n = p.len();
        for k in 1..n.max(2) - 1 {
            let i = if t % 2 == 0 { k } else { n - 1 - k };
            if !(keep && p[i].free) {
                p[i].y = p[i].y * 0.3 + (p[i - 1].y + p[i + 1].y) * 0.35;
            }
        }
    }
}
