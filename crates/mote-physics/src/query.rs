//! Questions about the space at this moment: rays, points and overlaps. Lengths in metres.

use super::space::*;
use super::*;
use std::collections::BTreeSet;

/// What a query may hit.
#[derive(Clone, Copy)]
pub struct Filter<'a> {
    pub mask: u32,
    pub bodies: bool,
    pub areas: bool,
    /// Only what blocks navigation.
    pub obstacles: bool,
    pub skip: &'a [NodeId],
}

impl<'a> Filter<'a> {
    pub fn bodies(mask: u32, skip: &'a [NodeId]) -> Self {
        Filter { mask, bodies: true, areas: false, obstacles: false, skip }
    }
    pub fn accepts(&self, t: &Tag) -> bool {
        self.mask & t.layer != 0 && (if t.area { self.areas } else { self.bodies }) && (!self.obstacles || t.obstacle && !t.one_way) && !self.skip.contains(&t.node)
    }
}

pub struct RayHit {
    pub node: NodeId,
    pub point: Vek,
    pub normal: Vek,
    pub distance: f32,
}

impl Space {
    /// Colliders whose box may touch `area`.
    pub fn near<'a>(&'a self, area: &'a Aabb) -> impl Iterator<Item = (ColliderHandle, &'a Collider)> + 'a {
        let q = self.sim.broad_phase.as_query_pipeline(self.sim.narrow_phase.query_dispatcher(), &self.sim.bodies, &self.sim.colliders, QueryFilter::default());
        q.bvh.intersect_aabb(area).filter_map(|i| self.sim.colliders.get_unknown_gen(i).map(|(c, h)| (h, c)))
    }

    /// First hit between two points. Shapes that contain the start are ignored, as in Godot.
    pub fn ray(&self, from: Vek, to: Vek, f: &Filter) -> Option<RayHit> {
        self.ray_where(from, to, &|t| f.accepts(t))
    }
    /// The same, against some nodes only.
    pub fn ray_among(&self, from: Vek, to: Vek, f: &Filter, nodes: &[NodeId]) -> Option<RayHit> {
        self.ray_where(from, to, &|t| f.accepts(t) && nodes.contains(&t.node))
    }
    fn ray_where(&self, from: Vek, to: Vek, accepts: &dyn Fn(&Tag) -> bool) -> Option<RayHit> {
        let len = (to - from).length();
        if !(len > 1e-9 && len.is_finite()) {
            return None;
        }
        let pred = |_: ColliderHandle, c: &Collider| {
            accepts(&Tag::of(c)) && !(c.shape().is_convex() && c.shape().contains_point(c.position(), from))
        };
        let q = self.sim.query_pipeline_with_filter(QueryFilter::default().predicate(&pred));
        let ray = Ray::new(from, (to - from) / len);
        let (h, hit) = q.cast_ray_and_get_normal(&ray, len, true)?;
        let node = Tag::of(&self.sim.colliders[h]).node;
        Some(RayHit { node, point: ray.point_at(hit.time_of_impact), normal: hit.normal, distance: hit.time_of_impact })
    }

    /// Nodes that overlap a shape, in id order.
    pub fn overlaps(&self, shape: &dyn Shape, pose: &Pose, f: &Filter) -> BTreeSet<NodeId> {
        let mut out = BTreeSet::new();
        self.overlaps_into(shape, pose, f, &mut out);
        out
    }
    pub fn overlaps_into(&self, shape: &dyn Shape, pose: &Pose, f: &Filter, out: &mut BTreeSet<NodeId>) {
        for (_, c) in self.near(&shape.compute_aabb(pose)) {
            let t = Tag::of(c);
            if f.accepts(&t) && !out.contains(&t.node) && parry::query::intersection_test(pose, shape, c.position(), c.shape()).is_ok_and(|r| r.intersecting) {
                out.insert(t.node);
            }
        }
    }
    pub fn at_point(&self, p: Vek, f: &Filter) -> BTreeSet<NodeId> {
        let area = Aabb::new(p, p);
        self.near(&area).filter(|(_, c)| f.accepts(&Tag::of(c)) && c.shape().contains_point(c.position(), p)).map(|(_, c)| Tag::of(c).node).collect()
    }
}