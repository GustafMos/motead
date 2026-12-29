//! Where people settled, and the roads and the railway between them.

use crate::noise::{hash, noise, Rng};
use crate::recipe::{BarrierKind, Layout, Place, Recipe, Road};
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

/// A great forest.
pub struct Wood {
    pub name: String,
    pub at: DVec2,
    pub radius: f32,
}
pub struct Broken {
    /// At the side of the land, with nothing behind it.
    pub last: bool,
    /// Where the bridge begins on the near side, and where what is left of it hangs into the water.
    pub bank: DVec2,
    pub end: DVec2,
    /// Height of the deck.
    pub y: f32,
    /// Which way it led.
    pub along: DVec2,
    /// What still stands in the water: middle, upper end.
    pub piers: Vec<(DVec2, f32)>,
}
pub struct Climb {
    pub foot: DVec2,
    /// The place on the way, if the recipe has one.
    pub refuge: Option<usize>,
    pub end: DVec2,
    /// Its road.
    pub road: usize,
    /// Point of the road from where it is too steep to walk with free hands.
    pub iron: usize,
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
    pub forests: Vec<Wood>,
    /// Bridges that do not lead across any more: all over the rivers at the sides, and some others.
    pub broken: Vec<Broken>,
    /// Where one can pass each wall: middle, half of the width, and whether a road leads through.
    pub gaps: Vec<(DVec2, f32, bool)>,
    /// Trails up the wall, none of which leads over it.
    pub climbs: Vec<Climb>,
    /// For each point of the relief: 1 at a ford, 2 in a great forest, 4 on a road.
    pub marks: Vec<u8>,
    /// Level places cut into slopes: middle, radius, height.
    pub shelves: Vec<(DVec2, f32, f32)>,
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
        n.grow(r, l);
        let mut grid = Roads { l, edges: BTreeMap::new(), touched: vec![false; l.n * l.n], barred: r.edge.is_some() };
        n.connect(r, l, &mut grid);
        let ends = n.ends(r, l, &mut grid);
        n.chains(l, &grid);
        n.open_walls(r, l, false);
        n.wreck(r, l);
        for (side, i, kind) in ends.0 {
            n.blow_up(l, side, i, kind);
        }
        for i in ends.1 {
            n.climb(r, l, i);
        }
        n.islands(r, l);
        n.unfinished(l);
        n.at_node.resize(n.nodes.len(), vec![]);
        n.near_roads = n.sites.iter().map(|s| {
            let reach = s.radius as f64 * 1.3 + 40.0;
            (0..n.roads.len()).filter(|w| n.roads[*w].points.iter().any(|p| (p.at - s.at).length_squared() < reach * reach)).collect()
        }).collect();
        n.railway(r, l);
        n.open_walls(r, l, true);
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

    /// Forests lie where the fewest people live.
    fn grow(&mut self, r: &Recipe, l: &Relief) {
        for (k, f) in r.forests.iter().enumerate() {
            let mut rng = Rng::new(l.seed ^ 0x780, k as i64, 0);
            for i in 0..f.count {
                let radius = rng.range(f.radius.0, f.radius.1);
                let mut best: Option<(f32, DVec2)> = None;
                for _ in 0..500 {
                    let at = DVec2::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * (l.half - radius as f64);
                    let m = mix(r, l.seed, at);
                    let g = l.index(at);
                    if l.height[g] < 5.0 || l.border_at(g) != 0 || l.is_wall(at) || !f.bands.is_empty() && !f.bands.contains(&r.bands[if m.2 < 0.5 { m.0 } else { m.1 }].name) {
                        continue;
                    }
                    let people: f32 = self.sites.iter().filter(|s| s.at.distance(at) < (radius + s.radius) as f64).map(|s| 4.0 + s.people as f32).sum();
                    let others: f32 = self.forests.iter().map(|o| ((o.radius + radius) * 1.3 - o.at.distance(at) as f32).max(0.0)).sum();
                    let price = people + others;
                    if best.is_none_or(|b| price < b.0) {
                        best = Some((price, at));
                    }
                }
                let Some((_, at)) = best else { continue };
                self.forests.push(Wood { name: f.names.get(i).cloned().unwrap_or_default(), at, radius });
            }
        }
    }

    /// Lead roads to where bridges stood and trails begin.
    fn ends(&self, r: &Recipe, l: &Relief, grid: &mut Roads) -> (Vec<(f64, usize, Road)>, Vec<usize>) {
        let Some(e) = &r.edge else { return Default::default() };
        let (mut bridges, mut climbs) = (vec![], vec![]);
        let town = |p: DVec2| self.sites.iter().filter(|s| is_town(r, s)).map(|s| (s.at.distance(p), r.places[s.place].road)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, Road::Side));
        for (rim, side) in l.rims.iter().zip([-1.0, 1.0]) {
            // Not at the spring and not in the mouth.
            let good: Vec<usize> = rim.iter().filter(|p| p.half > e.river_half * 0.8 && p.level > 1.5).map(|p| l.index(p.at - DVec2::X * side * (p.half as f64 + 170.0))).filter(|i| l.border_at(*i) == 0 && l.height[*i] > 1.5 && l.slope(*i) < 0.5).collect();
            for part in good.chunks(good.len().div_ceil(e.bridges.max(1)).max(1)).take(e.bridges) {
                // Where most people wanted to cross.
                let Some(i) = part.iter().copied().min_by(|a, b| town(l.at(*a)).0.total_cmp(&town(l.at(*b)).0)) else { continue };
                let kind = town(l.at(i)).1.max(Road::Side);
                grid.find(i, None, kind);
                bridges.push((side, i, kind));
            }
        }
        for k in 0..if e.wall > 0.0 { e.climbs } else { 0 } {
            let wide = l.half - e.inset as f64 * 1.8;
            let x = (((k as f64 + 0.5) / e.climbs as f64) * 2.0 - 1.0) * wide;
            let foot = (-12..=12).map(|d| x + d as f64 * (wide / e.climbs as f64 * 0.07)).filter_map(|x| l.wall_z(x).map(|z| l.index(DVec2::new(x, z + 60.0))));
            let Some(i) = foot.filter(|i| l.border_at(*i) == 0 && l.water[*i].is_nan()).min_by(|a, b| (town(l.at(*a)).0 + l.slope(*a) as f64 * 3000.0).total_cmp(&(town(l.at(*b)).0 + l.slope(*b) as f64 * 3000.0))) else { continue };
            grid.find(i, None, Road::Track);
            climbs.push(i);
        }
        (bridges, climbs)
    }

    /// Bridges that lead across, each from the ground before it to the ground behind it.
    pub fn bridges(&self) -> Vec<Vec<WayPoint>> {
        let mut out = vec![];
        for w in &self.roads {
            let p = &w.points;
            let mut from = None;
            for k in 0..=p.len() {
                match (k < p.len() && p[k].free, from) {
                    (true, None) => from = Some(k),
                    (false, Some(a)) => {
                        // One that ends in the air is broken.
                        let hangs = |end: bool, node: usize| end && self.at_node[node].len() < 2;
                        if !hangs(a == 0, w.ends.0) && !hangs(k == p.len(), w.ends.1) {
                            out.push(p[a.saturating_sub(2)..(k + 2).min(p.len())].to_vec());
                        }
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        out
    }
    /// Break bridges as long as every place can still be reached.
    fn wreck(&mut self, r: &Recipe, l: &Relief) {
        if r.bridges_down <= 0.0 {
            return;
        }
        // Where roads cross water: the middle of what is off the ground.
        let mut found: Vec<DVec2> = vec![];
        for w in &self.roads {
            let mut from = None;
            for (k, p) in w.points.iter().enumerate() {
                match (p.free, from) {
                    (true, None) => from = Some(k),
                    (false, Some(a)) => {
                        if a > 1 && k + 2 < w.points.len() {
                            found.push(w.points[(a + k - 1) / 2].at);
                        }
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        let mut rng = Rng::new(l.seed ^ 0x7a0, 0, 0);
        let mut order: Vec<(u64, DVec2)> = found.iter().map(|p| (rng.next(), *p)).collect();
        order.sort_by_key(|o| o.0);
        let mut left = (found.len() as f32 * r.bridges_down).round() as usize;
        for (_, at) in order {
            if left == 0 {
                break;
            }
            left -= self.break_bridge(l, at, &mut rng) as usize;
        }
    }
    fn break_bridge(&mut self, l: &Relief, at: DVec2, rng: &mut Rng) -> bool {
        let Some((w, k)) = self.roads.iter().enumerate().find_map(|(i, w)| w.points.iter().position(|p| p.at.distance(at) < 0.01).map(|k| (i, k))) else { return false };
        let points = self.roads[w].points.clone();
        let (a, b) = (points[..k].iter().rposition(|p| !p.free).unwrap_or(0) + 1, k + points[k..].iter().position(|p| !p.free).unwrap_or(points.len() - 1 - k) - 1);
        let (one, two) = self.roads[w].ends;
        if a >= b || a < 2 || b + 3 > points.len() || self.sites.iter().any(|s| s.radius > 100.0 && s.at.distance(at) < s.radius as f64 + 250.0) {
            return false;
        }
        let Some((level, half)) = l.rivers_at(at).min_by(|x, y| x.1.total_cmp(&y.1)).map(|(r, _, t)| (r[0].level + (r[1].level - r[0].level) * t, r[0].half)) else { return false };
        let place = &self.on_road;
        let whole = |i: u32| place.get(&i).copied().unwrap_or_else(|| l.at(i as usize));
        let gone: Vec<(u32, u32)> = self.links.iter().filter(|(i, o)| {
            let (i, o) = (whole(*i), whole(*o));
            i.distance(at) < 400.0 && crate::bins::to_line(at, i, o).0 < half + 25.0
        }).copied().collect();
        self.links.retain(|k| !gone.contains(k));
        if !self.joined(l, l.index(points[a - 1].at), l.index(points[b + 1].at)) {
            self.links.extend(gone);
            return false;
        }
        // What hangs into the water on both sides.
        let wide = points[a].at.distance(points[b].at);
        let dir = (points[b].at - points[a].at).normalize_or(DVec2::X);
        let hang = |from: &WayPoint, dir: DVec2, far: f64| {
            [WayPoint { at: from.at + dir * far, ..*from }, WayPoint { at: from.at + dir * (far + 6.0), y: level - 1.6, free: true, town: false }]
        };
        // At least half of it is gone, however small the river.
        let mut left = || (wide * rng.range(0.14, 0.26) as f64 - 5.0).max(0.2);
        let (first, last) = (left(), left());
        let mut near: Vec<WayPoint> = points[..=a].to_vec();
        near.extend(hang(&points[a], dir, first));
        let mut far: Vec<WayPoint> = points[b..].iter().rev().copied().collect();
        far.extend(hang(&points[b], -dir, last));
        let kind = self.roads[w].kind;
        let (p, q) = (near[near.len() - 1].at, far[far.len() - 1].at);
        let gap = p.distance(q);
        let piers = (1..(gap / 14.0) as usize).map(|k| (p.lerp(q, k as f64 * 14.0 / gap), level + rng.range(-0.8, 2.0))).collect();
        self.broken.push(Broken { last: false, bank: points[a].at, end: p, along: dir, y: points[a].y, piers });
        // The first half takes the place of the whole.
        self.at_node[two].retain(|o| *o != w);
        self.nodes.push(p);
        self.at_node.resize(self.nodes.len(), vec![]);
        let end = self.nodes.len() - 1;
        self.at_node[end].push(w);
        let length = near.windows(2).map(|w| w[0].at.distance(w[1].at) as f32).sum();
        self.roads[w] = Way { kind, ends: (one, end), points: near, length };
        self.add_way(kind, two, far);
        true
    }
    /// Where a road ends on a deck over a river, because the middle of its village lies at the water, the bridge once went on:
    /// it broke off there. The road itself stays as it is, since people walk to its end.
    fn unfinished(&mut self, l: &Relief) {
        for w in &self.roads {
            for (node, points) in [(w.ends.1, w.points.clone()), (w.ends.0, w.points.iter().rev().copied().collect::<Vec<_>>())] {
                let Some(last) = points.last().copied().filter(|p| p.free) else { continue };
                if self.at_node.get(node).is_some_and(|o| o.len() > 1) || self.broken.iter().any(|b| b.end.distance(last.at) < 30.0) {
                    continue;
                }
                let Some(a) = points.iter().rposition(|p| !p.free) else { continue };
                let Some((level, half)) = l.rivers_at(last.at).min_by(|x, y| x.1.total_cmp(&y.1)).map(|(r, _, t)| (r[0].level + (r[1].level - r[0].level) * t, r[0].half)) else { continue };
                let along = (last.at - points[a].at).normalize_or(DVec2::X);
                let wet = |p: DVec2| l.rivers_at(p).any(|r| r.1 < half - 2.0);
                let piers = (1..6).map(|k| (last.at + along * k as f64 * 14.0, level + (k * 7 % 5) as f32 * 0.6 - 0.8)).take_while(|p| wet(p.0)).collect();
                // The cracked edge is drawn 6 m before the end.
                self.broken.push(Broken { last: false, bank: points[a].at, end: last.at + along * 6.0, along, y: last.y, piers });
            }
        }
    }
    /// Can one still walk from one point of the grid to another, over land and what bridges are left?
    fn joined(&self, l: &Relief, from: usize, to: usize) -> bool {
        // From both ends in turn, as the smaller side is known sooner.
        let mut of = vec![0u8; l.n * l.n];
        let mut open = [std::collections::VecDeque::from([from]), std::collections::VecDeque::from([to])];
        (of[from], of[to]) = (1, 2);
        if from == to {
            return true;
        }
        loop {
            for (k, mine) in [(0, 1u8), (1, 2u8)] {
                let Some(i) = open[k].pop_front() else { return false };
                for (d, dir) in AROUND.iter().enumerate() {
                    let Some(o) = l.beside(i, *dir).filter(|o| of[*o] != mine) else { continue };
                    let road = self.links.contains(&(i.min(o) as u32, i.max(o) as u32));
                    // Straight steps only, so that nobody slips through a river between two of its points.
                    let dry = || d < 4 && l.water[o].is_nan() && l.height[o] > 0.5 && l.border_at(o) == 0 && !l.mined(o) && (l.height[i] - l.height[o]).abs() < 60.0 && !self.walled(l, i, o);
                    if road || dry() {
                        if of[o] != 0 {
                            return true;
                        }
                        of[o] = mine;
                        open[k].push_back(o);
                    }
                }
            }
        }
    }
    /// Roads and rails lead through walls, and here and there somebody has blown a hole into one.
    fn open_walls(&mut self, r: &Recipe, l: &Relief, rails: bool) {
        for (line, b) in l.lines.iter().zip(&r.barriers).filter(|b| b.0.kind == BarrierKind::Wall) {
            let ways = self.roads.iter().filter(|_| !rails).map(|w| (&w.points, w.kind.half() + 1.6)).chain([(&self.rails, 4.0)]);
            let mut gates = vec![];
            for (points, half) in ways {
                for w in points.windows(2) {
                    let (a, b) = (line.off(w[0].at), line.off(w[1].at));
                    // A tunnel leads below it, far from the wall.
                    if (a > 0.0) != (b > 0.0) {
                        gates.push((w[0].at.lerp(w[1].at, a / (a - b)), half, true));
                    }
                }
            }
            if rails {
                self.gaps.extend(gates);
                continue;
            }
            let mut rng = Rng::new(l.seed ^ 0x7b0, line.half as i64, 0);
            let mut x = -l.half + b.breaches as f64 * 0.7;
            while x < l.half {
                let at = DVec2::new(x, line.z(x));
                let i = l.index(at);
                if l.border_at(i) == 0 && l.slope(i) < 0.6 && gates.iter().all(|g: &(DVec2, f32, bool)| g.0.distance(at) > b.breaches as f64 * 0.3) {
                    gates.push((at, rng.range(3.5, 7.0), false));
                }
                x += (b.breaches * rng.range(0.6, 1.4)) as f64;
            }
            self.gaps.extend(gates);
        }
    }
    /// Remember for every point what a way on foot asks for.
    pub fn mark(&mut self, l: &Relief) {
        let round = |marks: &mut Vec<u8>, at: DVec2, radius: f64, bit: u8| {
            let (steps, i) = ((radius / CELL).ceil() as i32, l.index(at));
            for z in -steps..=steps {
                for x in -steps..=steps {
                    if let Some(o) = l.beside(i, (x, z)).filter(|o| l.at(*o).distance(at) < radius) {
                        marks[o] |= bit;
                    }
                }
            }
        };
        let mut marks = vec![0; l.n * l.n];
        l.fords.iter().for_each(|f| round(&mut marks, *f, 110.0, 1));
        self.forests.iter().for_each(|f| round(&mut marks, f.at, f.radius as f64, 2));
        for (a, b) in &self.links {
            (marks[*a as usize], marks[*b as usize]) = (marks[*a as usize] | 4, marks[*b as usize] | 4);
        }
        self.marks = marks;
    }
    /// Small rivers can be waded through at a few places, far from the bridges.
    pub fn fords(&self, l: &Relief) -> Vec<DVec2> {
        let mut out: Vec<DVec2> = vec![];
        for w in l.rivers.iter().filter(|w| w.points[0].rush < 0.9) {
            for p in w.points.iter().filter(|p| p.half < 7.5 && p.level > 1.0) {
                let bridge = |r: &Way| r.points.iter().any(|q| q.free && q.at.distance(p.at) < 900.0);
                if out.iter().all(|o| o.distance(p.at) > 3800.0) && l.border_at(l.index(p.at)) == 0 && l.is_main(l.index(p.at)) && !l.wall_z(p.at.x).is_some_and(|z| p.at.y < z + 500.0) && l.slope(l.index(p.at)) < 0.12 && !self.roads.iter().any(bridge) {
                    out.push(p.at);
                }
            }
        }
        out
    }
    /// Is there a wall between two points near each other, with no way through?
    fn walled(&self, l: &Relief, a: usize, b: usize) -> bool {
        let lines = l.between(a, b);
        lines != 0 && l.lines.iter().enumerate().any(|(k, w)| lines >> k & 1 == 1 && w.kind == BarrierKind::Wall) && !self.gaps.iter().any(|g| g.0.distance((l.at(a) + l.at(b)) / 2.0) < 95.0)
    }

    /// The road goes on over the river at the side of the land, but its bridge does not.
    fn blow_up(&mut self, l: &Relief, side: f64, i: usize, kind: Road) {
        let Some(from) = self.on_road.get(&(i as u32)).copied() else { return };
        let rim = &l.rims[(side > 0.0) as usize];
        let Some(k) = (1..rim.len() - 1).min_by(|a, b| rim[*a].at.distance(from).total_cmp(&rim[*b].at.distance(from))) else { return };
        let (p, along) = (rim[k], (rim[k + 1].at - rim[k - 1].at).normalize_or(DVec2::Y));
        let across = along.perp() * if along.perp().x * side > 0.0 { 1.0 } else { -1.0 };
        let half = p.half as f64;
        let mut rng = Rng::new(l.seed ^ 0x760, i as i64, 0);
        let y = p.level + 6.5;
        let (bank, other) = (p.at - across * (half + 9.0), p.at + across * (half + 9.0));
        let land = |at: DVec2| WayPoint { at, y: l.base(at).max(1.4), free: false, town: false };
        let deck = |at: DVec2, y: f32| WayPoint { at, y, free: true, town: false };
        // Left of it: a third of the way from here, less from there. The last piece hangs into the water.
        let piece = |from: DVec2, dir: DVec2, far: f64| {
            let n = (far / 11.0).ceil().max(2.0) as usize;
            let mut v: Vec<WayPoint> = (0..n).map(|k| deck(from + dir * far * k as f64 / (n - 1) as f64, y)).collect();
            v.push(deck(from + dir * (far + 11.0), p.level - 1.6));
            v
        };
        let mut near: Vec<WayPoint> = spread(&[from, bank], 12.0).into_iter().map(land).collect();
        let n = near.len();
        near[n - 1].y = y;
        for k in 1..n.max(2) - 1 {
            near[k].y = near[k].y.max(y - (n - 1 - k) as f32 * 1.6);
        }
        let first = near[0].y;
        level(&mut near, 6, false);
        near[0].y = first;
        near.extend(piece(bank, across, half * rng.range(0.55, 0.8) as f64));
        let end = near[near.len() - 1].at;
        let mut far = piece(other, -across, half * rng.range(0.25, 0.6) as f64);
        far.reverse();
        let beyond = far[0].at;
        let mut road: Vec<WayPoint> = spread(&[other, other + across * (l.half - other.x.abs() - 20.0).max(60.0)], 15.0).into_iter().map(land).collect();
        for (k, q) in road.iter_mut().enumerate() {
            q.y = q.y.max(y - k as f32 * 1.6);
        }
        level(&mut road, 6, false);
        road[0].y = y;
        far.extend(&road[1..]);
        let (a, b) = (bank + across * near.iter().filter(|q| q.free).count() as f64 * 11.0, beyond);
        let gap = a.distance(b);
        let piers = (1..(gap / 22.0) as usize).map(|k| (a.lerp(b, k as f64 * 22.0 / gap), p.level + rng.range(-1.0, 5.0))).collect();
        let start = self.nodes.iter().position(|q| q.distance(from) < 1.0).unwrap_or(0);
        for (points, a) in [(near, Some(start)), (far, None)] {
            let a = a.unwrap_or_else(|| { self.nodes.push(points[0].at); self.nodes.len() - 1 });
            self.add_way(kind, a, points);
        }
        self.broken.push(Broken { last: true, bank, end, along: across, y, piers });
    }

    /// A way from a node that leads nowhere else.
    fn add_way(&mut self, kind: Road, from: usize, points: Vec<WayPoint>) -> usize {
        self.nodes.push(points[points.len() - 1].at);
        self.at_node.resize(self.nodes.len(), vec![]);
        let ends = (from, self.nodes.len() - 1);
        self.at_node[ends.0].push(self.roads.len());
        self.at_node[ends.1].push(self.roads.len());
        let length = points.windows(2).map(|w| w[0].at.distance(w[1].at) as f32).sum();
        self.roads.push(Way { kind, ends, points, length });
        self.roads.len() - 1
    }

    /// Places and roads that plans of islands bring with them.
    fn islands(&mut self, r: &Recipe, l: &Relief) {
        for isle in &l.isles {
            for s in &isle.plan.sites {
                let place = r.places.iter().position(|p| p.kind == s.kind).expect("checked");
                let at = isle.at + DVec2::from(s.at);
                self.nodes.push(at);
                self.sites.push(Site { place, band: isle.band, name: s.name.clone(), at, radius: s.radius, angle: 0.0, people: s.people, node: self.nodes.len() - 1 });
            }
            for w in &isle.plan.roads {
                let mut points: Vec<WayPoint> = w.points.iter().map(|p| isle.at + DVec2::from(*p)).map(|at| WayPoint { at, y: l.base(at).max(1.2), free: false, town: false }).collect();
                level(&mut points, 6, false);
                for q in points.windows(2) {
                    let (a, b) = (l.index(q[0].at), l.index(q[1].at));
                    for (i, p) in [(a, q[0].at), (b, q[1].at)] {
                        let at = self.on_road.entry(i as u32).or_insert(p);
                        if p.distance(l.at(i)) < at.distance(l.at(i)) {
                            *at = p;
                        }
                    }
                    if a != b {
                        self.links.insert((a.min(b) as u32, a.max(b) as u32));
                    }
                }
                self.nodes.push(points[0].at);
                self.add_way(w.kind, self.nodes.len() - 1, points);
            }
        }
    }

    /// Turn after turn up the wall, as steep as a path can be, to a hut; from there steeper; and then no farther.
    fn climb(&mut self, r: &Recipe, l: &Relief, i: usize) {
        let Some(foot) = self.on_road.get(&(i as u32)).copied() else { return };
        let mut rng = Rng::new(l.seed ^ 0x770, i as i64, 0);
        const STEP: f64 = 8.0;
        let (mut at, mut points, mut side, mut leg) = (foot, vec![foot], if rng.f() < 0.5 { 1.0 } else { -1.0 }, 0.0);
        let start = l.base(foot);
        let (hut, end) = (rng.range(170.0, 215.0), rng.range(330.0, 400.0));
        let mut rest: Option<usize> = None;
        let mut turn = rng.range(70.0, 120.0) as f64;
        while l.base(at) < start + end && points.len() < 900 {
            let up = DVec2::new((l.base(at + DVec2::X * 10.0) - l.base(at - DVec2::X * 10.0)) as f64, (l.base(at + DVec2::Y * 10.0) - l.base(at - DVec2::Y * 10.0)) as f64) / 20.0;
            // Always a little towards the wall, so that no knoll holds it.
            let up = up + DVec2::NEG_Y * 0.12;
            let slope = up.length().max(0.01);
            let steep = if rest.is_some() { 0.75 } else { 0.3 };
            let u = (steep / slope).min(1.0);
            let dir = up / slope;
            at += (dir * u + dir.perp() * side * (1.0 - u * u).sqrt()) * STEP;
            points.push(at);
            leg += STEP;
            if leg > turn {
                (side, leg, turn) = (-side, 0.0, rng.range(70.0, 130.0) as f64);
            }
            if rest.is_none() && l.base(at) > start + hut {
                rest = Some(points.len() - 1);
                // Out of the way of the shelf before it turns.
                (leg, turn) = (0.0, 60.0);
            }
        }
        let iron = rest.unwrap_or(points.len() - 1);
        let mut way: Vec<WayPoint> = points.iter().map(|at| WayPoint { at: *at, y: l.base(*at), free: false, town: false }).collect();
        level(&mut way, 10, false);
        let refuge = r.edge.as_ref().and_then(|e| e.refuge.as_ref()).and_then(|k| r.places.iter().position(|p| p.kind == *k)).map(|place| {
            let p = &r.places[place];
            let (at, y) = (way[iron].at, way[iron].y);
            self.shelves.push((at, p.radius, y));
            way.iter_mut().filter(|w| w.at.distance(at) < p.radius as f64 && (w.y - y).abs() < 14.0).for_each(|w| w.y = y);
            let m = mix(r, l.seed, at);
            self.sites.push(Site { place, band: if m.2 < 0.5 { m.0 } else { m.1 }, name: String::new(), at, radius: p.radius, angle: 0.0, people: p.people, node: 0 });
            self.sites.len() - 1
        });
        // Room at the end, for whatever closes the way there.
        let last = way[way.len() - 1];
        self.shelves.push((last.at, 14.0, last.y));
        way.iter_mut().rev().take(4).filter(|w| w.at.distance(last.at) < 14.0).for_each(|w| w.y = last.y);
        let start = self.nodes.iter().position(|q| q.distance(foot) < 1.0).unwrap_or(0);
        way[0].y = self.at_node[start].first().map_or(way[0].y, |w| { let w = &self.roads[*w]; if w.ends.0 == start { w.points[0].y } else { w.points[w.points.len() - 1].y } });
        let end = way[way.len() - 1].at;
        let road = self.add_way(Road::Track, start, way);
        if let Some(s) = refuge {
            self.sites[s].node = self.roads[road].ends.1;
        }
        self.climbs.push(Climb { foot, refuge, end, road, iron });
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
                if l.height[i] < 3.0 || !l.water[i].is_nan() || l.border_at(i) != 0 || far < 40.0 {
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
        let mut busy = vec![false; l.n * l.n];
        for s in self.sites.iter().filter(|s| s.radius > 100.0) {
            let reach = (s.radius as f64 / CELL) as i32 + 1;
            for d in (-reach..=reach).flat_map(|z| (-reach..=reach).map(move |x| (x, z))) {
                if let Some(i) = l.beside(l.index(s.at), d) {
                    busy[i] |= s.at.distance(l.at(i)) < s.radius as f64 * 0.95;
                }
            }
        }
        for (k, w) in on.windows(2).enumerate() {
            let leg = search(l, stops[k], &|i| i == stops[k + 1], &|_| 0.0, usize::MAX, &|a, b, far| {
                let slope = (l.height[a] - l.height[b]).abs() / far;
                if l.height[b] <= 1.0 || l.border_at(b) != 0 {
                    return None;
                }
                let water = if l.water[b].is_nan() { 0.0 } else { 260.0 };
                let town = busy[b];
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
        self.route_keeping(l, from, to, 1.0)
    }
    /// The same for somebody who likes roads this much: 1 takes them, 0 keeps off them, going beside them
    /// and crossing where one must. When there is no way like that, it is the way along the roads.
    pub fn route_keeping(&self, l: &Relief, from: DVec2, to: DVec2, roads: f32) -> Option<Vec<DVec2>> {
        let all = 4 * l.n * l.n;
        let most = if !l.border.is_empty() { all } else { Self::effort(from, to) };
        // Without the pull of a road many more points have to be looked at.
        let shy = if roads < 1.0 { self.route_within(l, from, to, (most * 4).min(all), roads) } else { None };
        shy.or_else(|| self.route_within(l, from, to, most, 1.0))
    }
    /// Points to look at for a way without great detours.
    pub fn effort(from: DVec2, to: DVec2) -> usize {
        2500 + (from.distance(to) / 2.0) as usize
    }
    /// The same, given up after looking at `most` points.
    pub fn route_within(&self, l: &Relief, from: DVec2, to: DVec2, most: usize, roads: f32) -> Option<Vec<DVec2>> {
        // What a metre weighs on a road, along it and on a point of it reached otherwise, and in a great forest.
        let shy = 1.0 - roads.clamp(0.0, 1.0);
        let (along, on, forest) = (0.7 + 1.5 * shy, 1.0 + 1.2 * shy, 2.2 - 1.1 * shy);
        let (a, b) = (ashore(l, from).unwrap_or_else(|| l.index(from)), ashore(l, to)?);
        if a == b {
            return Some(vec![to]);
        }
        // Up there it is steep but not everywhere too steep. Who climbed it already may come down again.
        let up = l.is_wall(l.at(a));
        let line = search(l, a, &|i| i == b, &|i| l.at(i).distance(to) as f32 * 0.7 - 100.0, most, &|i, o, far| {
            let mark = |i: usize| self.marks.get(i).copied().unwrap_or(0);
            if mark(i) & mark(o) & 4 != 0 && self.links.contains(&(i.min(o) as u32, i.max(o) as u32)) {
                return Some(far * along);
            }
            let far = if mark(o) & 4 != 0 { far * on } else { far };
            let slope = (l.height[i] - l.height[o]).abs() / far;
            if !l.border.is_empty() {
                // Over water only on bridges and at fords, and never between two points of it.
                let wet = |i: usize| !l.water[i].is_nan() && i != b && mark(i) & 1 == 0;
                let (x, z) = ((o % l.n) as i32 - (i % l.n) as i32, (o / l.n) as i32 - (i / l.n) as i32);
                if wet(o) || x != 0 && z != 0 && l.beside(i, (x, 0)).is_some_and(wet) && l.beside(i, (0, z)).is_some_and(wet) || self.walled(l, i, o) {
                    return None;
                }
                // Rather a long way to a road or a gap than through mines.
                if l.mined(o) {
                    return Some(far * 60.0);
                }
                if mark(o) & 2 != 0 {
                    return Some(far * forest);
                }
            }
            if !up && !l.border.is_empty() && l.is_wall(l.at(o)) {
                return None;
            }
            // Brooks can be waded through, rivers cannot.
            if l.height[o] < 0.3 || l.border_at(o) != 0 || slope > 0.75 || !l.water[o].is_nan() && l.area[o] > 14.0 && o != b {
                return None;
            }
            Some(far * (1.0 + (slope / 0.25).powi(2)) + if l.water[o].is_nan() { 0.0 } else { 150.0 })
        })?;
        let mut out: Vec<DVec2> = line[1..line.len() - 1].iter().map(|i| self.on_road.get(&(*i as u32)).copied().filter(|_| shy == 0.0).unwrap_or_else(|| l.at(*i))).collect();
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

/// The point of the grid a way to a place leads over. On the bank of a border river the nearest one lies in the water:
/// then it is the nearest on land from which one gets there with dry feet. `None` in the border river itself.
fn ashore(l: &Relief, p: DVec2) -> Option<usize> {
    let i = l.index(p);
    if l.border_at(i) != 1 {
        return Some(i);
    }
    let wet = |p: DVec2| l.rivers_at(p).any(|(w, d, t)| d < w[0].half + (w[1].half - w[0].half) * t);
    let dry = |o: usize| {
        let steps = (l.at(o).distance(p) / 8.0).ceil();
        (0..=steps as i32).all(|k| !wet(l.at(o).lerp(p, k as f64 / steps.max(1.0))))
    };
    let mut near: Vec<usize> = (-3..=3).flat_map(|z| (-3..=3).filter_map(move |x| l.beside(i, (x, z)))).filter(|o| l.border_at(*o) == 0 && l.water[*o].is_nan() && l.height[*o] > 0.3).collect();
    near.sort_by(|a, b| l.at(*a).distance(p).total_cmp(&l.at(*b).distance(p)));
    near.into_iter().find(|o| dry(*o))
}

/// How good a place is to live at, or `None` if nobody could build there.
fn suits(l: &Relief, at: DVec2, place: &Place) -> Option<f32> {
    let (radius, harbour) = (place.radius, place.harbour);
    let i = l.index(at);
    if l.height[i] < 3.0 || !l.water[i].is_nan() || l.border_at(i) != 0 || !l.is_main(i) || l.lines.iter().any(|w| w.off(at).abs() < radius as f64 * 1.3 + 60.0 + if w.kind == BarrierKind::Mines { w.half } else { 0.0 }) || l.wall_z(at.x).is_some_and(|z| at.y < z + radius as f64) {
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
    // Trams climb little, and rows of houses look odd on a steep hill.
    let steepest = if place.layout == Layout::OldTown && place.tram { 0.045 } else { 0.16 };
    if slope > steepest || sea * 10 > all * 4 || water * 10 > all * 3 || water > 0 && matches!(place.layout, Layout::Streets | Layout::OldTown) {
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
    touched: Vec<bool>,
    /// Crossing rivers and walls costs so much that few roads do.
    barred: bool,
}
impl Roads<'_> {
    /// Build the cheapest road from one point to another, or to any road.
    fn find(&mut self, from: usize, to: Option<usize>, kind: Road) {
        let l = self.l;
        let touched = &self.touched;
        if to.is_none() && touched[from] {
            return;
        }
        let goal = |i: usize| match to { Some(t) => i == t, None => touched[i] };
        // Straight along a road that is there already is the least that remains.
        let ahead = |i: usize| to.filter(|_| self.barred).map_or(0.0, |t| l.at(i).distance(l.at(t)) as f32 * 0.35);
        let line = search(l, from, &goal, &ahead, usize::MAX, &|a, b, far| {
            if l.height[b] <= 1.0 || l.border_at(b) != 0 {
                return None;
            }
            if let Some(k) = (touched[a] && touched[b]).then(|| self.edges.get(&(a.min(b) as u32, a.max(b) as u32))).flatten() {
                return Some(far * if *k >= kind { 0.35 } else { 0.5 });
            }
            let slope = (l.height[a] - l.height[b]).abs() / far;
            let mut water = if l.water[b].is_nan() { 0.0 } else { 250.0 + l.area[b].sqrt() * 20.0 };
            if self.barred {
                water = if water > 0.0 { water * 4.0 + 1500.0 } else { 0.0 };
                if l.between(a, b) != 0 {
                    water += 2500.0;
                }
            }
            Some(far * (1.0 + (slope / 0.07).powi(2)).min(60.0) + water)
        });
        for w in line.iter().flat_map(|l| l.windows(2)) {
            let k = self.edges.entry((w[0].min(w[1]) as u32, w[0].max(w[1]) as u32)).or_insert(kind);
            *k = (*k).max(kind);
            (self.touched[w[0]], self.touched[w[1]]) = (true, true);
        }
    }
}

/// The cheapest line of neighbouring points. `cost` gets two of them and their distance. `ahead` is a cost that remains at least; the
/// search gives up after `most` points.
fn search(l: &Relief, from: usize, goal: &dyn Fn(usize) -> bool, ahead: &dyn Fn(usize) -> f32, most: usize, cost: &dyn Fn(usize, usize, f32) -> Option<f32>) -> Option<Vec<usize>> {
    // Costs, and the point before plus 1. Zeros for what was not seen take no time to write.
    let mut best = vec![(0.0f32, 0u32); l.n * l.n];
    best[from] = (0.0, from as u32 + 1);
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
                line.push(best[line[line.len() - 1]].1 as usize - 1);
            }
            line.reverse();
            return Some(line);
        }
        let known = best[i].0;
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
            if best[o].1 == 0 || next < best[o].0 {
                best[o] = (next, i as u32 + 1);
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
