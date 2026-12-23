//! Mouse events of `input_pickable` objects, and `SpringArm3D`.
//!
//! As in Godot: in 2D every pickable object under the mouse gets the events, in 3D only the
//! nearest, and objects that are not pickable never cover others.

use super::*;
use mote_core::anim::{active_camera2, active_camera3};
use mote_core::glam::{Affine2, Vec4};
use mote_core::input::InputEvent;
use mote_core::methods::camera3_matrices;
use mote_core::nodes::{Camera2D, CanvasLayer, CollisionObject2D, CollisionObject3D, Node3D, SpringArm3D};
use std::collections::BTreeSet;

/// World to window, for the 2D camera.
fn view2(w: &World) -> Affine2 {
    let size = w.screen_size();
    let Some(id) = active_camera2(w) else { return Affine2::IDENTITY };
    let c = w.node(id);
    let turn = if c.bool(Camera2D::rotating) { w.get(id, "global_rotation").unwrap_or_default().as_f32() } else { 0.0 };
    let center = c.vec2(Camera2D::screen_center) + c.vec2(Camera2D::offset) + c.vec2(Camera2D::shake_offset);
    Affine2::from_translation(size / 2.0) * Affine2::from_scale(c.vec2(Camera2D::zoom)) * Affine2::from_angle(-turn) * Affine2::from_translation(-center)
}

fn layer_of(w: &World, mut id: NodeId) -> NodeId {
    while let Some(n) = w.get_node(id) {
        if n.is(CanvasLayer::ID) {
            return id;
        }
        id = n.parent;
    }
    NodeId::NONE
}

impl Physics {
    pub(crate) fn pick(&mut self, w: &mut World) {
        let all2 = pickable(w, CollisionObject2D::ID, CollisionObject2D::input_pickable);
        let all3 = pickable(w, CollisionObject3D::ID, CollisionObject3D::input_pickable);
        if !all2.is_empty() || !self.two.hover.is_empty() {
            self.pick2(w, &all2);
        }
        if !all3.is_empty() || !self.three.hover.is_empty() {
            self.pick3(w, &all3);
        }
    }

    fn pick2(&mut self, w: &mut World, all: &BTreeSet<NodeId>) {
        self.two.sync(w);
        let mut now = BTreeSet::new();
        let mut places = std::collections::BTreeMap::new();
        if !w.input.mouse_captured {
            let camera = view2(w);
            // Objects in a CanvasLayer do not move with the camera.
            for layer in all.iter().map(|id| layer_of(w, *id)).collect::<BTreeSet<_>>() {
                let view = match w.get_node(layer) {
                    None => camera,
                    Some(l) => {
                        let own = Affine2::from_scale_angle_translation(l.vec2(CanvasLayer::scale), 0.0, l.vec2(CanvasLayer::offset));
                        if l.bool(CanvasLayer::follow_viewport) { camera * own } else { own }
                    }
                };
                let p = view.inverse().transform_point2(w.input.mouse);
                if p.is_finite() {
                    let f = d2::query::Filter { mask: u32::MAX, bodies: true, areas: true, obstacles: false, skip: &[] };
                    for id in self.two.at_point(p / self.two.k, &f) {
                        if all.contains(&id) && layer_of(w, id) == layer && w.visible_in_tree(id) {
                            now.insert(id);
                            places.insert(id, p);
                        }
                    }
                }
            }
        }
        report(w, &self.two.hover, &now, |id| places[&id].into());
        self.two.hover = now;
    }

    fn pick3(&mut self, w: &mut World, all: &BTreeSet<NodeId>) {
        self.three.sync(w);
        let mut now = BTreeSet::new();
        let mut place = Vec3::ZERO;
        if let Some(cam) = active_camera3(w).filter(|_| !w.input.mouse_captured) {
            let size = w.screen_size();
            let (view, proj) = camera3_matrices(w, cam, size.x / size.y);
            let inv = (proj * view).inverse();
            let ndc = w.input.mouse / size * 2.0 - 1.0;
            let at = |z: f32| {
                let p = inv * Vec4::new(ndc.x, -ndc.y, z, 1.0);
                p.truncate() / p.w
            };
            let f = d3::query::Filter { mask: u32::MAX, bodies: true, areas: true, obstacles: false, skip: &[] };
            let ids: Vec<NodeId> = all.iter().copied().filter(|id| w.visible_in_tree(*id)).collect();
            if let Some(h) = self.three.ray_among(at(0.0), at(1.0), &f, &ids) {
                now.insert(h.node);
                place = h.point;
            }
        }
        report(w, &self.three.hover, &now, |_| place.into());
        self.three.hover = now;
    }

    pub(crate) fn spring_arms(&mut self, w: &mut World) {
        use d3::{query::Filter, rapier::prelude::SharedShape, sweep::Mover};
        let arms = w.of_type(SpringArm3D::ID);
        if arms.is_empty() {
            return;
        }
        for id in arms {
            if !w.can_process(id) {
                continue;
            }
            self.three.sync(w);
            let n = w.node(id);
            let (at, _) = d3::split(&w.xform3(id));
            let length = n.f32(SpringArm3D::spring_length);
            let motion = at.rotation * Vec3::Z * length;
            let skip = d3::sync::owner_of(w, id);
            let m = Mover::single(SharedShape::ball(n.f32(SpringArm3D::margin).max(0.001)), at.translation);
            let f = Filter::bodies(n.i64(SpringArm3D::collision_mask) as u32, skip.as_slice());
            let free = length * self.three.sweep(&m, motion, d3::MARGIN, &f).map_or(1.0, |h| h.t);
            w.put(id, SpringArm3D::hit_length, free);
            for c in w.node(id).children.clone() {
                if w.node(c).is(Node3D::ID) {
                    let p = w.node(c).vec3(Node3D::position);
                    w.put(c, Node3D::position, Vec3::new(p.x, p.y, free));
                }
            }
        }
    }
}

fn pickable(w: &World, ty: u16, prop: usize) -> BTreeSet<NodeId> {
    w.of_type(ty).into_iter().filter(|id| w.node(*id).bool(prop) && w.can_process(*id)).collect()
}

fn report(w: &mut World, old: &BTreeSet<NodeId>, new: &BTreeSet<NodeId>, place: impl Fn(NodeId) -> Value) {
    for id in old.difference(new).filter(|id| w.alive(**id)).copied().collect::<Vec<_>>() {
        w.defer_emit(id, "mouse_exited", vec![]);
    }
    for id in new.difference(old) {
        w.defer_emit(*id, "mouse_entered", vec![]);
    }
    for e in w.input.events.clone() {
        if let InputEvent::MouseButton { button, pressed: true } = e {
            if !w.input.is_blocked(&format!("mouse:{button}")) {
                for id in new {
                    w.defer_emit(*id, "input_clicked", vec![button.as_str().into(), place(*id)]);
                }
            }
        }
    }
}
