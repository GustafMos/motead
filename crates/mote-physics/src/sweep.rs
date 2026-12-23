//! Moving convex shapes against the world, for characters, sphere casts and navigation.
//!
//! The solver library's own shape casts give normals with small errors and get caught on
//! surfaces they only slide along. Here boxes, polygons and triangles are tested exactly by
//! separating axes, and round shapes by stepping along the closest distance. Movement stops
//! `margin` before a surface, and a surface that is not approached never stops it.

use super::query::Filter;
use super::space::*;
use super::*;

/// Corners, face directions and edges of a flat-sided shape, in world space.
pub struct Flat {
    pts: [Vek; 12],
    faces: [Vek; 12],
    edges: [Vek; 3],
    count: [usize; 3],
}
impl Flat {
    fn of(s: &dyn Shape, p: &Pose) -> Option<Flat> {
        let mut f = Flat { pts: [Vek::ZERO; 12], faces: [Vek::ZERO; 12], edges: [Vek::ZERO; 3], count: [0; 3] };
        flat(s, p, &mut f).then_some(f)
    }
    pub fn point(&mut self, p: Vek) {
        self.pts[self.count[0]] = p;
        self.count[0] += 1;
    }
    pub fn face(&mut self, n: Vek) {
        self.faces[self.count[1]] = n;
        self.count[1] += 1;
    }
    pub fn edge(&mut self, e: Vek) {
        self.edges[self.count[2]] = e;
        self.count[2] += 1;
    }
    pub fn edges(&self) -> &[Vek] {
        &self.edges[..self.count[2]]
    }
    fn faces(&self) -> &[Vek] {
        &self.faces[..self.count[1]]
    }
    fn range(&self, n: Vek) -> (f32, f32) {
        self.pts[..self.count[0]].iter().map(|p| p.dot(n)).fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)))
    }
}

/// Call `f(gap, n)` for every direction `n`, from `b` to `a`, that could separate them.
fn axes(a: &Flat, b: &Flat, f: &mut dyn FnMut(f32, Vek)) {
    let mut test = |n: Vek| {
        let ((a0, a1), (b0, b1)) = (a.range(n), b.range(n));
        f(a0 - b1, n);
        f(b0 - a1, -n);
    };
    a.faces().iter().chain(b.faces()).for_each(|n| test(*n));
    cross_axes(a, b, &mut test);
}

/// The straight part of a round shape, and its radius.
fn core(s: &dyn Shape) -> (Option<Segment>, bool, f32) {
    match (s.as_ball(), s.as_capsule()) {
        (Some(b), _) => (None, true, b.radius),
        (_, Some(c)) => (Some(c.segment), false, c.radius),
        _ => (None, false, 0.0),
    }
}

/// Distance between two convex shapes, negative when they overlap, and the direction from `b`
/// to `a` along which they separate soonest.
pub fn gap(a: &dyn Shape, pa: &Pose, b: &dyn Shape, pb: &Pose) -> Option<(f32, Vek)> {
    let fb = Flat::of(b, pb);
    if let (Some(fa), Some(fb)) = (Flat::of(a, pa), &fb) {
        let mut best = (f32::MIN, Vek::ZERO);
        // Faces come first and win ties, so normals stay exact.
        axes(&fa, fb, &mut |g, n| {
            if g > best.0 + 1e-6 {
                best = (g, n);
            }
        });
        return Some(best);
    }
    let ((sa, ball_a, ra), (sb, ball_b, rb)) = (core(a), core(b));
    let ca: &dyn Shape = sa.as_ref().map_or(a, |s| s);
    let cb: &dyn Shape = sb.as_ref().map_or(b, |s| s);
    let apart = if b.as_halfspace().is_some() || a.as_halfspace().is_some() {
        None
    } else if ball_a {
        let p = pa.translation;
        let q = if ball_b { pb.translation } else { cb.project_point(pb, p, true).point };
        Some(p - q)
    } else if ball_b {
        Some(ca.project_point(pa, pb.translation, true).point - pb.translation)
    } else {
        match parry::query::closest_points(pa, ca, pb, cb, f32::MAX) {
            Ok(parry::query::ClosestPoints::WithinMargin(p, q)) => Some(p - q),
            _ => None,
        }
    };
    let (dist, mut n) = match apart.map(|d| (d.length(), d)) {
        Some((l, d)) if l > 1e-5 => (l - ra - rb, d / l),
        // The straight parts touch or overlap.
        _ => {
            let c = parry::query::contact(pa, a, pb, b, f32::MAX).ok()??;
            (c.dist, c.normal2)
        }
    };
    if let Some(f) = fb {
        if let Some(f) = f.faces().iter().flat_map(|f| [*f, -*f]).find(|f| f.dot(n) > 0.99998) {
            n = f;
        }
    }
    Some((dist, n))
}

/// Part of `motion` (0..1) until `a` comes within `margin` of `b`, and the surface direction.
fn sweep_pair(a: &dyn Shape, pa: &Pose, b: &dyn Shape, pb: &Pose, motion: Vek, margin: f32) -> Option<(f32, Vek)> {
    let still = -1e-4 * motion.length();
    let near = margin * 0.25;
    if let (Some(fa), Some(fb)) = (Flat::of(a, pa), Flat::of(b, pb)) {
        let (mut enter, mut leave, mut free) = ((f32::MIN, Vek::ZERO), f32::MAX, false);
        let mut deepest = (f32::MIN, Vek::ZERO);
        axes(&fa, &fb, &mut |g, n| {
            let v = motion.dot(n);
            if g > deepest.0 + 1e-6 {
                deepest = (g, n);
            }
            if v >= still {
                // Apart in this direction and not coming closer: they never meet.
                free |= g >= near;
                if v > 0.0 {
                    leave = leave.min((near - g) / v);
                }
            } else {
                let t = (g - margin) / -v;
                if t > enter.0 + 1e-6 {
                    enter = (t, n);
                }
            }
        });
        if deepest.0 < near {
            // Already too close: only moving further in is stopped.
            return (motion.dot(deepest.1) < still).then_some((0.0, deepest.1));
        }
        return (!free && enter.0 <= leave && enter.0 <= 1.0).then_some((enter.0.max(0.0), enter.1));
    }
    let mut t = 0.0;
    let mut at = *pa;
    for _ in 0..48 {
        let (d, n) = gap(a, &at, b, pb)?;
        let v = motion.dot(n);
        if v >= still {
            return None;
        }
        // Closer is fine when only grazed. A corner that lies in the surface being slid on, as
        // between two tiles of a slope, else stops the shape by the last bit of rounding.
        let keep = if v > -0.04 * motion.length() { margin * 0.5 } else { margin };
        if d <= keep * 1.01 {
            return Some((t, n));
        }
        // The surfaces are at least `d` apart along `n`, so this cannot go too far.
        t += (d - keep) / -v;
        if t > 1.0 {
            return None;
        }
        at.translation = pa.translation + motion * t;
    }
    Some((t, gap(a, &at, b, pb)?.1))
}

pub struct Hit {
    /// Part of the motion that was free.
    pub t: f32,
    pub normal: Vek,
    pub node: NodeId,
    pub point: Vek,
}

/// Convex shapes that move together, relative to `pose`.
pub struct Mover {
    pub shapes: Vec<(SharedShape, Pose)>,
    pub pose: Pose,
}

impl Mover {
    pub fn single(shape: SharedShape, at: Vek) -> Mover {
        Mover { shapes: vec![(shape, Pose::IDENTITY)], pose: Pose::from_translation(at) }
    }
    fn area(&self) -> Aabb {
        let mut it = self.shapes.iter().map(|(s, p)| s.compute_aabb(&(self.pose * *p)));
        let first = it.next().unwrap_or(Aabb::new(self.pose.translation, self.pose.translation));
        it.fold(first, |a, b| Aabb::new(a.mins.min(b.mins), a.maxs.max(b.maxs)))
    }
    /// Lowest point along `up`.
    pub fn bottom(&self, up: Vek) -> f32 {
        self.shapes.iter().map(|(s, p)| -reach(&**s, &(self.pose * *p), -up)).fold(f32::MAX, f32::min)
    }
}

/// How far a convex shape extends along `dir`.
fn reach(s: &dyn Shape, p: &Pose, dir: Vek) -> f32 {
    match s.as_support_map() {
        Some(m) => m.support_point(p, dir).dot(dir),
        None => p.translation.dot(dir) + s.as_ball().map_or(0.0, |b| b.radius),
    }
}

impl Space {
    /// Call `f` with each pair of convex pieces closer than about `range`.
    fn pairs(&self, m: &Mover, area: &Aabb, filter: &Filter, f: &mut dyn FnMut(&dyn Shape, &Pose, &dyn Shape, &Pose, &Tag)) {
        for (_, c) in self.near(area) {
            let tag = Tag::of(c);
            // The tree keeps larger boxes than the shapes need.
            if !filter.accepts(&tag) || !c.compute_aabb().intersects(area) {
                continue;
            }
            let local = area.transform_by(&c.position().inverse());
            pieces(c.shape(), &local, &mut |piece| {
                for (s, p) in &m.shapes {
                    f(&**s, &(m.pose * *p), piece, c.position(), &tag);
                }
            });
        }
    }

    /// May this one-way surface stop the shape, given how it stands to it now?
    fn one_way_blocks(&self, tag: &Tag, a: &dyn Shape, pa: &Pose, b: &dyn Shape, pb: &Pose, normal: Vek) -> bool {
        let up = rotate(&pb.rotation, UP);
        // A platform that rose this tick may already have moved into the feet.
        let rise = self.bodies.get(&tag.node).map_or(0.0, |b| {
            self.sim.bodies.get(b.handle).map_or(0.0, |r| (r.translation() - b.start.translation).dot(up).max(0.0))
        });
        normal.dot(up) > 0.5 && gap(a, pa, b, pb).is_some_and(|(d, _)| d >= -(MARGIN * 2.0 + rise * 1.01))
    }

    /// First thing in the way of a movement.
    pub fn sweep(&self, m: &Mover, motion: Vek, margin: f32, filter: &Filter) -> Option<Hit> {
        if motion.length_squared() < 1e-16 {
            return None;
        }
        let a = m.area();
        let area = Aabb::new(a.mins.min(a.mins + motion), a.maxs.max(a.maxs + motion)).loosened(margin * 2.0);
        let mut best: Option<Hit> = None;
        let together = 1e-6 + MARGIN * 0.03 / motion.length();
        self.pairs(m, &area, filter, &mut |a, pa, b, pb, tag| {
            let Some((t, normal)) = sweep_pair(a, pa, b, pb, motion, margin) else { return };
            // Of surfaces reached together, the one faced most directly decides.
            let better = |h: &Hit| t < h.t - together || (t <= h.t + together && normal.dot(motion) < h.normal.dot(motion) - 1e-9);
            if !best.as_ref().is_none_or(better) || (tag.one_way && !self.one_way_blocks(tag, a, pa, b, pb, normal)) {
                return;
            }
            let at = Pose { translation: pa.translation + motion * t, ..*pa };
            // Never further than the nearest of them.
            let t = best.as_ref().map_or(t, |h| t.min(h.t));
            best = Some(Hit { t, normal, node: tag.node, point: contact_point(a, &at, b, pb, normal) });
        });
        best
    }

    /// Push the shapes out of what they overlap, up to `want` away. With `up`, only sideways.
    /// Calls `hit(node, normal, point)` for each push. False when still stuck.
    pub fn push_out(&self, m: &mut Mover, want: f32, up: Option<Vek>, filter: &Filter, hit: &mut dyn FnMut(NodeId, Vek, Vek)) -> bool {
        for _ in 0..8 {
            let mut worst = (want * 0.25, Vek::ZERO, NodeId::NONE, Vek::ZERO);
            self.pairs(m, &m.area().loosened(want), filter, &mut |a, pa, b, pb, tag| {
                let Some((d, n)) = gap(a, pa, b, pb) else { return };
                if d < worst.0 && !(tag.one_way && !self.one_way_blocks(tag, a, pa, b, pb, n)) {
                    worst = (d, n, tag.node, contact_point(a, pa, b, pb, n));
                }
            });
            let (d, mut n, node, point) = worst;
            if node.is_none() {
                return true;
            }
            hit(node, n, point);
            if let Some(up) = up {
                n = (n - up * n.dot(up)).normalize_or_zero();
                if n == Vek::ZERO {
                    return false;
                }
            }
            m.pose.translation += n * (want - d);
        }
        false
    }
}

/// Middle of the touching part of `a`, moved onto `b`.
fn contact_point(a: &dyn Shape, pa: &Pose, b: &dyn Shape, pb: &Pose, n: Vek) -> Vek {
    let p = match Flat::of(a, pa) {
        Some(f) => {
            let lo = f.range(n).0;
            let (sum, count) = f.pts[..f.count[0]].iter().filter(|p| p.dot(n) < lo + 1e-3).fold((Vek::ZERO, 0.0), |(s, c), p| (s + *p, c + 1.0));
            sum / f32::max(count, 1.0)
        }
        None => match a.as_support_map() {
            Some(m) => m.support_point(pa, -n),
            None => pa.translation - n * a.as_ball().map_or(0.0, |b| b.radius),
        },
    };
    b.project_point(pb, p, false).point
}
