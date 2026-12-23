//! Finding ways: A* over a grid that is sampled from the collision world while searching, then
//! pulled straight. In 3D each cell also has the height of the ground found there, so floors
//! above each other are different places. Lengths are metres.

use super::query::Filter;
use super::space::*;
use super::sweep::Mover;
use super::*;
use mote_core::glam::Vec2;
use std::collections::{BinaryHeap, HashMap};

/// Who wants to walk.
#[derive(Clone, Copy)]
pub struct Walker {
    pub radius: f32,
    pub height: f32,
    pub climb: f32,
    pub cell: f32,
    pub mask: u32,
    pub max_search: usize,
}

impl Walker {
    /// Still obstacles only: whatever moves by itself is not planned around.
    pub fn filter(&self) -> Filter<'static> {
        Filter { obstacles: true, ..Filter::bodies(self.mask, &[]) }
    }
    fn key(&self) -> [u32; 5] {
        [self.radius.to_bits(), self.height.to_bits(), self.climb.to_bits(), self.cell.to_bits(), self.mask]
    }
}

/// Column, row and height in millimetres.
type Cell = (i32, i32, i32);

/// Cells already looked at, for one kind of walker. Only a cache: answers depend on the
/// colliders alone.
pub struct Grid {
    key: [u32; 5],
    rev: u64,
    cells: HashMap<Cell, Option<Vek>>,
}

fn millimetres(y: f32) -> i32 {
    (y * 1000.0).round() as i32
}

impl Space {
    pub fn fits(&self, who: &Walker, at: Vek) -> bool {
        self.stand_near(who, at).is_some_and(|p| p.distance_squared(at) < 1e-6)
    }

    /// The nearest place to `at` that keeps clear of obstacles, at most half a cell away.
    fn stand_near(&self, who: &Walker, at: Vek) -> Option<Vek> {
        let (shape, lift) = clearance(who);
        let (p, y) = to_plane(at);
        let mut m = Mover::single(shape, from_plane(p, y + lift));
        let start = m.pose.translation;
        let free = self.push_out(&mut m, MARGIN, STAND_UP, &who.filter(), &mut |_, _, _| {});
        let moved = m.pose.translation - start;
        (free && moved.abs().max_element() <= who.cell * 0.5).then(|| at + moved)
    }

    /// Where to stand in a cell when coming from height `y`.
    fn stand(&self, g: &mut Grid, who: &Walker, (x, z): (i32, i32), y: f32) -> Option<Vek> {
        *g.cells.entry((x, z, millimetres(y))).or_insert_with(|| {
            let centre = from_plane(Vec2::new(x as f32 + 0.5, z as f32 + 0.5) * who.cell, y);
            let reach = who.climb + 0.01;
            let h = ground(self, who, centre, reach, reach)?;
            let p = self.stand_near(who, from_plane(to_plane(centre).0, h))?;
            if p == from_plane(to_plane(centre).0, h) {
                return Some(p);
            }
            Some(from_plane(to_plane(p).0, ground(self, who, p, reach, reach)?))
        })
    }

    /// Nearest cell around a point where the walker fits.
    fn enter(&self, g: &mut Grid, who: &Walker, at: Vek) -> Option<(Cell, Vek)> {
        let (p, y) = to_plane(at);
        // The point may be the middle of a body rather than its feet.
        let y = ground(self, who, at, who.climb, who.height * 1.5 + who.climb).unwrap_or(y);
        let (cx, cz) = ((p.x / who.cell).floor() as i32, (p.y / who.cell).floor() as i32);
        for ring in 0..=(who.radius / who.cell).ceil() as i32 + 2 {
            let mut best: Option<(f32, Cell, Vek)> = None;
            for dz in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dz.abs()) != ring {
                        continue;
                    }
                    let (x, z) = (cx.saturating_add(dx), cz.saturating_add(dz));
                    if let Some(q) = self.stand(g, who, (x, z), y) {
                        let d = q.distance_squared(at);
                        if best.is_none_or(|b| d < b.0) {
                            best = Some((d, (x, z, millimetres(to_plane(q).1)), q));
                        }
                    }
                }
            }
            if let Some((_, c, q)) = best {
                return Some((c, q));
            }
        }
        None
    }

    /// Points to walk through, without the start. `None` when there is no way.
    pub fn find_path(&mut self, who: &Walker, from: Vek, to: Vek) -> Option<Vec<Vek>> {
        if !from.is_finite() || !to.is_finite() {
            return None;
        }
        let key = who.key();
        let mut g = match self.grids.iter().position(|g| g.key == key) {
            Some(i) => self.grids.remove(i),
            None => Grid { key, rev: self.obstacles_rev, cells: HashMap::new() },
        };
        if g.rev != self.obstacles_rev || g.cells.len() > 1_000_000 {
            g.cells.clear();
            g.rev = self.obstacles_rev;
        }
        let path = self.search(&mut g, who, from, to);
        self.grids.push(g);
        if self.grids.len() > 8 {
            self.grids.remove(0);
        }
        path
    }

    fn search(&self, g: &mut Grid, who: &Walker, from: Vek, to: Vek) -> Option<Vec<Vek>> {
        let (start, start_at) = self.enter(g, who, from)?;
        let (goal, goal_at) = self.enter(g, who, to)?;
        // Costs in tenths of a cell, as whole numbers: the same everywhere, and ties go to the
        // cell found last, which keeps the search narrow.
        let ahead = |c: Cell| {
            let (dx, dz) = (c.0.abs_diff(goal.0), c.1.abs_diff(goal.1));
            10 * dx.max(dz) + 4 * dx.min(dz)
        };
        struct Seen {
            cost: u32,
            from: Cell,
            at: Vek,
            done: bool,
        }
        let mut seen: HashMap<Cell, Seen> = HashMap::from([(start, Seen { cost: 0, from: start, at: start_at, done: false })]);
        let mut open = BinaryHeap::from([(std::cmp::Reverse(ahead(start)), 0u32, start)]);
        let mut order = 0;
        let mut searched = 0;
        while let Some((_, _, c)) = open.pop() {
            let s = seen.get_mut(&c).unwrap();
            if std::mem::replace(&mut s.done, true) {
                continue;
            }
            let (cost, at) = (s.cost, s.at);
            if c == goal {
                break;
            }
            searched += 1;
            if searched > who.max_search {
                return None;
            }
            let y = to_plane(at).1;
            let mut side = |dx: i32, dz: i32| self.stand(g, who, (c.0 + dx, c.1 + dz), y);
            let [e, w, s, n] = [side(1, 0), side(-1, 0), side(0, 1), side(0, -1)];
            let mut corner = |dx: i32, dz: i32, a: Option<Vek>, b: Option<Vek>| a.and(b).and_then(|_| side(dx, dz)).map(|p| (dx, dz, p));
            let diagonal = [corner(1, 1, e, s), corner(1, -1, e, n), corner(-1, 1, w, s), corner(-1, -1, w, n)];
            let straight = [e.map(|p| (1, 0, p)), w.map(|p| (-1, 0, p)), s.map(|p| (0, 1, p)), n.map(|p| (0, -1, p))];
            for (dx, dz, p) in straight.into_iter().chain(diagonal).flatten() {
                let key = (c.0 + dx, c.1 + dz, millimetres(to_plane(p).1));
                let cost = cost + if dx != 0 && dz != 0 { 14 } else { 10 };
                if seen.get(&key).is_some_and(|s| s.done || s.cost <= cost) {
                    continue;
                }
                // Cells whose point was pushed off centre may have a corner in between.
                if (off_centre(who, c, at) || off_centre(who, key, p)) && !clear(self, who, at, p) {
                    continue;
                }
                seen.insert(key, Seen { cost, from: c, at: p, done: false });
                order += 1;
                open.push((std::cmp::Reverse(cost + ahead(key)), order, key));
            }
        }
        let mut points = vec![goal_at];
        let mut c = goal;
        while c != start {
            c = seen.get(&c)?.from;
            points.push(seen[&c].at);
        }
        points.push(from);
        points.reverse();
        // End exactly at the target when the walker fits there.
        let (p, _) = to_plane(to);
        let end = from_plane(p, to_plane(goal_at).1);
        if self.fits(who, end) && clear(self, who, goal_at, end) {
            points.push(end);
        }
        // Pull the string: skip every point that can be passed in a straight line.
        let mut out = vec![];
        let mut i = 0;
        while i + 1 < points.len() {
            let mut j = i + 1;
            while j + 1 < points.len() && clear(self, who, points[i], points[j + 1]) {
                j += 1;
            }
            out.push(points[j]);
            i = j;
        }
        Some(out)
    }
}

fn off_centre(who: &Walker, c: Cell, p: Vek) -> bool {
    (to_plane(p).0 - Vec2::new(c.0 as f32 + 0.5, c.1 as f32 + 0.5) * who.cell).abs().max_element() > 1e-4
}
