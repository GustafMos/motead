//! Shadows of 2D lights. Occluders are kept as edges in target pixels. For every light with
//! shadows the edges near it are sorted into bins by direction, and canvas.wgsl computes per pixel
//! which part of the light they hide. Nothing is drawn into shadow maps, so shadows have no texels:
//! they move smoothly and there is no limit on their number.

use crate::canvas::Inst;
use mote_core::glam::Vec2;
use mote_core::{NodeId, Value, World};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

/// `depth` of an edge that blocks from both sides.
pub const OPEN: f32 = -1.0;
/// Most edges looked at for one pixel, nearest first.
const MOST: usize = 128;

pub struct Light {
    pub inst: Inst,
    pub shadow: Option<Shadow>,
}

/// All in target pixels.
pub struct Shadow {
    pub from: Vec2,
    /// Direction to a light that is far away.
    pub towards: Option<Vec2>,
    /// Radius, or how far outside of the picture casters count.
    pub reach: f32,
    /// Radius of the lamp. For a sun: half width of a shadow's edge per pixel of distance.
    pub size: f32,
    pub mask: i64,
}

#[derive(Clone, Copy)]
pub struct Edge {
    pub a: Vec2,
    pub b: Vec2,
    /// Way of the light into the solid behind it; the outside is left of a → b.
    pub depth: f32,
    pub mask: i64,
}

struct Group {
    edges: std::ops::Range<usize>,
    lo: Vec2,
    hi: Vec2,
    tiles: bool,
}

/// Everything that blocks light this frame, by node.
#[derive(Default)]
pub struct Occluders {
    edges: Vec<Edge>,
    groups: Vec<Group>,
}

/// An edge as one light sees it.
struct Seen {
    edge: Edge,
    /// Part that light reaches, 0 to 1 from a to b. Known for lit sides of solids.
    lit: (f32, f32),
    /// Distances from the light. For a sun, how far down its direction.
    near: f32,
    far: f32,
}

impl Occluders {
    pub fn clear(&mut self) {
        self.edges.clear();
        self.groups.clear();
    }

    pub fn add(&mut self, tiles: bool, edges: impl Iterator<Item = Edge>) {
        let first = self.edges.len();
        self.edges.extend(edges.filter(|e| e.a.is_finite() && e.b.is_finite() && e.a.distance_squared(e.b) > 1e-6));
        let new = &self.edges[first..];
        if new.is_empty() {
            return;
        }
        let (lo, hi) = new.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), e| (lo.min(e.a).min(e.b), hi.max(e.a).max(e.b)));
        self.groups.push(Group { edges: first..self.edges.len(), lo, hi, tiles });
    }

    /// Write the block of one light for `light_seen` in canvas.wgsl, and return where it starts:
    /// two texels about the light, one per bin (first texel and number of edges), then two per edge.
    pub fn bins(&self, s: &Shadow, screen: Vec2, data: &mut Vec<[f32; 4]>) -> u32 {
        let mut from = s.from;
        // What the picture spans across and along the light of a sun.
        let corners = [Vec2::ZERO, Vec2::new(screen.x, 0.0), Vec2::new(0.0, screen.y), screen];
        let (mut across, mut along) = ((0.0, 0.0), (0.0, 0.0));
        let side = s.towards.map(|t| Vec2::new(t.y, -t.x)).unwrap_or_default();
        if let Some(t) = s.towards {
            let span = |d: Vec2| corners.iter().map(|c| c.dot(d)).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            (across, along) = (span(side), span(-t));
        }
        // A lamp inside something solid would light nothing else. One held into a wall shines from
        // the wall's surface; other things around it are its own body and do not count.
        let solid = |g: &Group, p: Vec2| s.towards.is_none() && p == p.clamp(g.lo, g.hi) && self.edges[g.edges.start].depth != OPEN && contains(&self.edges[g.edges.clone()], p);
        let groups = || self.groups.iter().filter(|g| self.edges[g.edges.start].mask & s.mask != 0);
        for g in groups().filter(|g| g.tiles) {
            if solid(g, from) {
                from = surface(&self.edges[g.edges.clone()], from);
            }
        }
        let mut seen: Vec<Seen> = vec![];
        for g in groups() {
            let away = s.towards.is_none() && from.distance_squared(from.clamp(g.lo, g.hi)) > s.reach * s.reach;
            if away || !g.tiles && solid(g, from) {
                continue;
            }
            for e in &self.edges[g.edges.clone()] {
                let d = e.b - e.a;
                let outside = Vec2::new(d.y, -d.x);
                let (near, far, faces) = match s.towards {
                    Some(t) => {
                        let (a, b) = (-e.a.dot(t), -e.b.dot(t));
                        if a.min(b) > along.1 || a.max(b) < along.0 - s.reach {
                            continue;
                        }
                        (a.min(b), a.max(b), outside.dot(t) > 0.0)
                    }
                    None => {
                        let k = ((from - e.a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
                        let near = from.distance(e.a + d * k);
                        if near > s.reach {
                            continue;
                        }
                        (near, from.distance(e.a).max(from.distance(e.b)), outside.dot(from - e.a) > 0.0)
                    }
                };
                // The far side of a solid ends all light.
                let depth = if faces { e.depth } else { OPEN };
                seen.push(Seen { edge: Edge { depth, ..*e }, lit: (1.0, 0.0), near, far });
            }
        }
        seen.sort_by(|a, b| a.near.total_cmp(&b.near));

        // A lamp has only the room that is there; one that reached into a wall would be cut in half.
        let size = if s.towards.is_some() { s.size } else { seen.first().map_or(s.size, |e| s.size.min(e.near)) };

        let count = if s.towards.is_some() { 128 } else { 64 };
        let per_px = count as f32 / (across.1 - across.0).max(1.0);
        let mut bins: Vec<Vec<usize>> = vec![vec![]; count];
        // Nothing behind this shows in a bin.
        let mut wall = vec![f32::MAX; count];
        for (i, e) in seen.iter().enumerate() {
            // Bins that the edge touches, and as fractions those that it fills for all of the light.
            let (lo, hi, soft) = match s.towards {
                Some(_) => {
                    let (a, b) = (e.edge.a.dot(side), e.edge.b.dot(side));
                    let soft = size * (along.1 - e.near).max(0.0) + 1.5 + e.edge.depth.max(0.0);
                    ((a.min(b) - across.0) * per_px, (a.max(b) - across.0) * per_px, soft * per_px)
                }
                None => {
                    let (a, b) = (e.edge.a - from, e.edge.b - from);
                    let start = a.to_angle();
                    let turn = (b.to_angle() - start + PI).rem_euclid(TAU) - PI;
                    let to_bins = |v: f32| v / TAU * count as f32;
                    let lo = to_bins(start.min(start + turn) + PI);
                    // Half of the lamp may look around the edge, and the lit side of a solid counts for
                    // all points close behind it.
                    let r = (size + 1.5 + e.edge.depth.max(0.0)) / e.near.max(1e-3);
                    let soft = if r >= 1.0 { count as f32 } else { to_bins(r.asin()) };
                    (lo, lo + to_bins(turn.abs()), soft)
                }
            };
            let (first, last) = ((lo - soft).floor() as i64, (hi + soft).floor() as i64);
            let last = last.min(first + count as i64 - 1);
            for b in first..=last {
                let slot = if s.towards.is_some() {
                    if b < 0 || b >= count as i64 {
                        continue;
                    }
                    b as usize
                } else {
                    b.rem_euclid(count as i64) as usize
                };
                if e.near > wall[slot] || bins[slot].len() == MOST {
                    continue;
                }
                bins[slot].push(i);
                if e.edge.depth <= 0.0 && b as f32 >= lo + soft && (b + 1) as f32 <= hi - soft {
                    wall[slot] = wall[slot].min(e.far);
                }
            }
        }

        for i in 0..seen.len() {
            let e = &seen[i];
            if e.edge.depth <= 0.0 {
                continue;
            }
            let (a, d) = (e.edge.a, e.edge.b - e.edge.a);
            let steps = (d.length() / 16.0).ceil().clamp(1.0, 12.0);
            let mut lit = (1.0f32, 0.0f32);
            for k in 0..=steps as u32 {
                let t = (k as f32 / steps).clamp(0.01, 0.99);
                let p = a + d * t;
                let (start, slot) = match s.towards {
                    Some(t) => (p + t * (along.1 - along.0 + s.reach), (p.dot(side) - across.0) * per_px),
                    None => (from, ((p - from).to_angle() / TAU + 0.5) * count as f32),
                };
                // Bins outside of the picture are not known, nor does it matter there.
                let Some(bin) = (slot >= 0.0).then(|| bins.get((slot as usize).min(if s.towards.is_some() { usize::MAX } else { count - 1 }))).flatten() else { continue };
                if !bin.iter().map(|o| &seen[*o]).any(|o| !std::ptr::eq(o, e) && crosses(start, p, o.edge.a, o.edge.b)) {
                    lit = (lit.0.min(t - 1.0 / steps).max(0.0), lit.1.max(t + 1.0 / steps).min(1.0));
                }
            }
            seen[i].lit = lit;
        }

        let at = data.len();
        let (head, sun) = match s.towards {
            Some(t) => (t, [1.0, across.0, per_px, 0.0]),
            None => (from, [0.0; 4]),
        };
        data.extend([[head.x, head.y, size, count as f32], sun]);
        let mut first = at + 2 + count;
        for b in &bins {
            data.push([first as f32, b.len() as f32, 0.0, 0.0]);
            first += b.len() * 2;
        }
        for e in bins.iter().flatten().map(|i| &seen[*i]) {
            let (a, b) = (e.edge.a, e.edge.b);
            let near = if s.towards.is_some() { 0.0 } else { e.near };
            data.extend([[a.x, a.y, b.x, b.y], [e.lit.0, e.lit.1, e.edge.depth, near]]);
        }
        at as u32
    }
}

/// Does the way from `p` to `q` meet the edge before its end?
fn crosses(p: Vec2, q: Vec2, a: Vec2, b: Vec2) -> bool {
    let (way, d) = (q - p, b - a);
    let area = way.perp_dot(d);
    if area.abs() < 1e-9 {
        return false;
    }
    let (t, u) = ((a - p).perp_dot(d) / area, (a - p).perp_dot(way) / area);
    (0.0..0.999).contains(&t) && (0.0..=1.0).contains(&u)
}

fn contains(edges: &[Edge], p: Vec2) -> bool {
    edges.iter().filter(|e| (e.a.y > p.y) != (e.b.y > p.y) && p.x < e.a.x + (p.y - e.a.y) / (e.b.y - e.a.y) * (e.b.x - e.a.x)).count() % 2 == 1
}

/// The nearest point just outside of the edges.
fn surface(edges: &[Edge], p: Vec2) -> Vec2 {
    let nearest = |e: &Edge| {
        let d = e.b - e.a;
        e.a + d * ((p - e.a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
    };
    let at = edges.iter().map(|e| (nearest(e), e)).min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p)));
    at.map_or(p, |(q, e)| {
        let d = e.b - e.a;
        q + Vec2::new(d.y, -d.x).normalize() * 0.5
    })
}

/// Outline of the tiles that block light, in the map's own space, with straight runs joined.
pub fn tile_outline(w: &World, id: NodeId, set: &Value) -> Vec<(Vec2, Vec2)> {
    /// Sides that a tile covers fully.
    const TOP: u8 = 1;
    const RIGHT: u8 = 2;
    const BOTTOM: u8 = 4;
    const LEFT: u8 = 8;
    let size = mote_core::methods::tile_size(w, id);
    let mut kinds: BTreeMap<String, u8> = BTreeMap::new();
    let mut cells: BTreeMap<(i64, i64), u8> = BTreeMap::new();
    for (x, y, name) in mote_core::methods::tiles(w, id) {
        let sides = *kinds.entry(name).or_insert_with_key(|name| {
            let t = set.field("tiles").field(name);
            let slope = t.field("slope").as_str();
            let blocks = match t.field("occluder") {
                Value::Nil => !slope.is_empty() || t.field("solid").as_bool() && !t.field("one_way").as_bool(),
                v => v.as_bool(),
            };
            match slope {
                _ if !blocks => 0,
                "up_right" => BOTTOM | RIGHT,
                "up_left" => BOTTOM | LEFT,
                _ => TOP | RIGHT | BOTTOM | LEFT,
            }
        });
        if sides != 0 {
            cells.insert((x, y), sides);
        }
    }
    let has = |x: i64, y: i64, side: u8| cells.get(&(x, y)).is_some_and(|s| s & side != 0);
    // Runs by line and direction: (vertical, line, faces up or left) to the start of each piece.
    let mut runs: BTreeMap<(bool, i64, bool), Vec<i64>> = BTreeMap::new();
    let mut out = vec![];
    for (&(x, y), &sides) in &cells {
        if has(x, y, TOP) && !has(x, y - 1, BOTTOM) {
            runs.entry((false, y, true)).or_default().push(x);
        }
        if has(x, y, BOTTOM) && !has(x, y + 1, TOP) {
            runs.entry((false, y + 1, false)).or_default().push(x);
        }
        if has(x, y, LEFT) && !has(x - 1, y, RIGHT) {
            runs.entry((true, x, true)).or_default().push(y);
        }
        if has(x, y, RIGHT) && !has(x + 1, y, LEFT) {
            runs.entry((true, x + 1, false)).or_default().push(y);
        }
        // Diagonals, joined upwards from their low end.
        if sides & TOP == 0 {
            let d = if sides & RIGHT != 0 { 1 } else { -1 };
            if cells.get(&(x - d, y + 1)) == Some(&sides) {
                continue;
            }
            let len = (1..).find(|n| cells.get(&(x + d * n, y - n)) != Some(&sides)).unwrap();
            let low = Vec2::new((if d > 0 { x } else { x + 1 }) as f32, (y + 1) as f32);
            let high = low + Vec2::new((d * len) as f32, -len as f32);
            out.push(if d > 0 { (low, high) } else { (high, low) });
        }
    }
    for ((vertical, line, first), mut at) in runs {
        at.sort_unstable();
        for run in at.chunk_by(|a, b| a + 1 == *b) {
            let (a, b) = (run[0] as f32, (run[run.len() - 1] + 1) as f32);
            let point = |v: f32| if vertical { Vec2::new(line as f32, v) } else { Vec2::new(v, line as f32) };
            // Top edges run right and left edges up, so that the outside is on their left.
            out.push(if first != vertical { (point(a), point(b)) } else { (point(b), point(a)) });
        }
    }
    out.iter().map(|(a, b)| (*a * size, *b * size)).collect()
}
