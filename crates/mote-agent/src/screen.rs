//! Where things are on the screen, computed from the cameras without drawing.

use mote_core::anim::{active_camera2, active_camera3};
use mote_core::glam::{Affine2, Mat4, Vec2, Vec3, Vec4};
use mote_core::methods::camera3_matrices;
use mote_core::nodes::{self, Camera2D, CanvasLayer};
use mote_core::{NodeId, Value, World};
use mote_runtime::Game;
use serde_json::Value as Json;

pub fn size(w: &World) -> Vec2 {
    w.screen_size()
}

/// 2D world to screen for the canvas layer that a node is in.
pub fn view2(w: &World, id: NodeId) -> Affine2 {
    let camera = || {
        let Some(c) = active_camera2(w).map(|c| w.node(c)) else { return Affine2::IDENTITY };
        let turn = if c.bool(Camera2D::rotating) { w.xform2(c.id).to_scale_angle_translation().1 } else { 0.0 };
        let center = c.vec2(Camera2D::screen_center) + c.vec2(Camera2D::offset) + c.vec2(Camera2D::shake_offset);
        Affine2::from_translation(size(w) / 2.0) * Affine2::from_scale(c.vec2(Camera2D::zoom)) * Affine2::from_angle(-turn) * Affine2::from_translation(-center)
    };
    let mut up = w.get_node(id);
    while let Some(n) = up {
        if n.is(CanvasLayer::ID) {
            let own = Affine2::from_scale_angle_translation(n.vec2(CanvasLayer::scale), 0.0, n.vec2(CanvasLayer::offset));
            return if n.bool(CanvasLayer::follow_viewport) { camera() * own } else { own };
        }
        up = w.get_node(n.parent);
    }
    camera()
}

/// Origin of a node in design pixels; `None` without a place, without a camera or behind it.
pub fn position(w: &World, id: NodeId) -> Option<Vec2> {
    let n = w.get_node(id)?;
    if n.is(nodes::Node2D::ID) {
        return Some(view2(w, id).transform_point2(w.xform2(id).translation));
    }
    if n.is(nodes::Node3D::ID) {
        return project(w, w.xform3(id).w_axis.truncate());
    }
    None
}

pub fn project(w: &World, p: Vec3) -> Option<Vec2> {
    let s = size(w);
    let (view, proj) = camera3_matrices(w, active_camera3(w)?, s.x / s.y);
    let c = proj * view * p.extend(1.0);
    (c.w > 0.0).then(|| (Vec2::new(c.x, -c.y) / c.w + 1.0) / 2.0 * s)
}

/// Width and height of what a 2D node draws or how large its shape is, around its origin.
fn extent2(w: &World, id: NodeId) -> Option<(Vec2, Vec2)> {
    let n = w.node(id);
    let get = |p: &str| w.get(id, p).unwrap_or_default();
    let centered = |s: Vec2| Some((-s / 2.0, s / 2.0));
    if n.is(nodes::DrawShape2D::ID) || n.is(nodes::CollisionShape2D::ID) {
        return centered(get("size").as_vec2());
    }
    if n.is(nodes::Sprite2D::ID) {
        let s = get("size").as_vec2();
        return if s == Vec2::ZERO { None } else { centered(s) };
    }
    let list = if n.is(nodes::Polygon2D::ID) { get("polygon") } else if n.is(nodes::Line2D::ID) { get("points") } else { return None };
    let p = mote_core::anim::points2(&list);
    Some((p.iter().copied().reduce(Vec2::min)?, p.iter().copied().reduce(Vec2::max)?))
}

/// Screen rectangle (x, y, width, height) of a node and its children, as far as their
/// size is known without drawing.
pub fn bounds(w: &World, id: NodeId) -> Option<Vec4> {
    let mut lo = Vec2::MAX;
    let mut hi = Vec2::MIN;
    let mut add = |p: Vec2| {
        lo = lo.min(p);
        hi = hi.max(p);
    };
    for n in w.subtree(id) {
        let node = w.node(n);
        if node.is(nodes::Node2D::ID) {
            if let Some((a, b)) = extent2(w, n) {
                let x = view2(w, n) * w.xform2(n);
                [a, b, Vec2::new(a.x, b.y), Vec2::new(b.x, a.y)].into_iter().for_each(|p| add(x.transform_point2(p)));
            }
        } else if node.is(nodes::Node3D::ID) {
            if let Some((a, b)) = extent3(w, n) {
                let x = w.xform3(n);
                corners(a, b).into_iter().filter_map(|p| project(w, x.transform_point3(p))).for_each(&mut add);
            }
        }
    }
    (lo.x <= hi.x).then(|| Vec4::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y))
}

fn corners(a: Vec3, b: Vec3) -> [Vec3; 8] {
    std::array::from_fn(|i| Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }))
}

fn extent3(w: &World, id: NodeId) -> Option<(Vec3, Vec3)> {
    let n = w.node(id);
    if !(n.is(nodes::MeshInstance3D::ID) || n.is(nodes::Model3D::ID)) || n.is(nodes::MultiMeshInstance3D::ID) {
        return None;
    }
    let m = mote_model::mesh_loader(w, mote_core::world::MeshRef::Node(id)).ok()?;
    Some((m.positions.iter().copied().reduce(Vec3::min)?, m.positions.iter().copied().reduce(Vec3::max)?))
}

/// Size of a node with its children in its own space: for 3D in metres.
pub fn world_size3(w: &World, id: NodeId) -> Option<(Vec3, Vec3)> {
    let mut all: Vec<Vec3> = vec![];
    for n in w.subtree(id) {
        if let Some((a, b)) = extent3(w, n) {
            let x: Mat4 = w.xform3(n);
            all.extend(corners(a, b).map(|p| x.transform_point3(p)));
        }
    }
    Some((all.iter().copied().reduce(Vec3::min)?, all.iter().copied().reduce(Vec3::max)?))
}

/// Elements that a selector matches in all shown layers, front layer first, or in one layer when
/// its node stands before the selector: `Menu #play`. An error when there are none.
pub fn elements(game: &mut Game, selector: &str) -> Result<Vec<(NodeId, Json)>, String> {
    let w = &game.world;
    let named = selector.split_once(' ').and_then(|(l, s)| Some((crate::expr::lookup(w, l).filter(|l| w.node(*l).is(nodes::UILayer::ID))?, s.trim())));
    let (layers, selector) = named.map_or_else(|| (layers(w), selector), |(l, s)| (vec![l], s));
    if layers.is_empty() {
        return Err("no UILayer is shown".into());
    }
    let mut first = None;
    let mut out = vec![];
    for l in layers {
        match game.ui(|w, u| u.find(w, l, selector)) {
            Ok(v) => out.extend(v.into_iter().map(|e| (l, e))),
            Err(e) => first = first.or(Some(e)),
        }
    }
    if out.is_empty() { Err(first.unwrap_or_else(|| format!("no element matches `{selector}`"))) } else { Ok(out) }
}

/// A shown layer has no layout yet: it is new, or its files have just changed.
pub fn unready(game: &mut Game) -> bool {
    layers(&game.world).into_iter().any(|l| !game.world.node(l).str(nodes::UILayer::document).is_empty() && game.ui(|w, u| u.tree(w, l)).is_err())
}

/// Shown UI layers, front first.
pub fn layers(w: &World) -> Vec<NodeId> {
    let mut v: Vec<NodeId> = w.of_type(nodes::UILayer::ID).into_iter().filter(|l| w.visible_in_tree(*l)).collect();
    v.sort_by_key(|l| std::cmp::Reverse(w.node(*l).i64(nodes::UILayer::layer)));
    v
}

/// Rectangle of a UI element from [`elements`].
pub fn rect(e: &Json) -> Vec4 {
    let r: Vec<f32> = e["rect"].as_array().into_iter().flatten().filter_map(Json::as_f64).map(|x| x as f32).collect();
    if r.len() == 4 { Vec4::from_slice(&r) } else { Vec4::ZERO }
}

/// Middle of a UI element from [`elements`].
pub fn center(e: &Json) -> Vec2 {
    let r = rect(e);
    Vec2::new(r.x + r.z / 2.0, r.y + r.w / 2.0)
}

/// Position of a node in its world, `position` for lists.
pub fn place(w: &World, id: NodeId) -> Option<Value> {
    w.get(id, "global_position")
}
