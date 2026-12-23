//! What is particular to 2D: types, node transforms, shapes, joints and tile maps.
//! The shared files below are compiled once here and once in `d3.rs`.

#[path = "agent.rs"]
pub mod agent;
#[path = "character.rs"]
pub mod character;
#[path = "nav.rs"]
pub mod nav;
#[path = "query.rs"]
pub mod query;
#[path = "space.rs"]
pub mod space;
#[path = "step.rs"]
pub mod step;
#[path = "sweep.rs"]
pub mod sweep;
#[path = "sync.rs"]
pub mod sync;

use mote_core::glam::{Affine2, Vec2};
use mote_core::methods::{tile_size, tiles};
use mote_core::nodes::{CollisionShape2D as S, Joint2D as J, TileMapLayer as TM};
use mote_core::{NodeId, Value, World};
pub use rapier2d::parry;
use rapier2d::prelude::*;
use std::collections::BTreeMap;

/// Node types under names shared with 3D.
pub mod n {
    pub use mote_core::nodes::{
        AnimatableBody2D as Animatable, Area2D as Area, CharacterBody2D as Character, CollisionObject2D as Object, CollisionShape2D as Shape,
        Joint2D as Joint, NavigationAgent2D as Agent, Node2D as Spatial, RayCast2D as Ray, RigidBody2D as Rigid, StaticBody2D as Static,
    };
}
pub use rapier2d as rapier;
pub type Vek = Vec2;
/// Turn, or turning speed.
pub type Ang = f32;
pub type Xf = Affine2;
pub const UP: Vek = Vec2::NEG_Y;
/// Gap kept around characters, in metres at 100 pixels per metre.
pub const MARGIN: f32 = 0.0008;

pub fn vek(v: &Value) -> Vek {
    v.as_vec2()
}
pub fn ang(v: &Value) -> Ang {
    v.as_f32()
}
pub fn xform(w: &World, id: NodeId) -> Xf {
    w.xform2(id)
}
pub fn local(w: &World, id: NodeId) -> Xf {
    w.local2(id)
}
pub fn one_way(body: &mote_core::world::Node) -> bool {
    body.bool(n::Static::one_way)
}
pub fn small_ball(mass: f32) -> MassProperties {
    MassProperties::new(Vec2::ZERO, mass, mass * 0.005)
}
pub fn apply(x: &Xf, p: Vek) -> Vek {
    x.transform_point2(p)
}
/// Position and turn without scale, and the scale.
pub fn split(x: &Xf) -> (Pose, Vek) {
    let (a, b) = (x.matrix2.x_axis, x.matrix2.y_axis);
    let sx = a.length();
    let r = if sx > 1e-9 { a / sx } else { Vec2::X };
    let mut rotation = Rotation::IDENTITY;
    (rotation.re, rotation.im) = (r.x, r.y);
    (Pose::from_parts(x.translation, rotation), Vec2::new(sx, b.length() * a.perp_dot(b).signum()))
}
/// Give a node a world position and turn, leaving its scale alone.
pub fn place(w: &mut World, id: NodeId, p: &Pose) {
    use mote_core::nodes::Node2D as N;
    place_at(w, id, p.translation);
    let parent = split(&w.parent_xform2(id)).0.rotation;
    let r = parent.inverse() * p.rotation;
    w.put(id, N::rotation, libm::atan2f(r.im, r.re));
}
pub fn place_at(w: &mut World, id: NodeId, p: Vek) {
    let parent = w.parent_xform2(id);
    let p = if parent == Xf::IDENTITY { p } else { parent.inverse().transform_point2(p) };
    w.put(id, mote_core::nodes::Node2D::position, p);
}
pub fn rotate(r: &Rotation, v: Vek) -> Vek {
    r.transform_vector(v)
}
pub fn list_vek(v: &Value) -> Vec<Vek> {
    v.as_list().iter().map(|p| p.clone().coerce(mote_core::Ty::Vec2).unwrap_or_default().as_vec2()).collect()
}

/// Properties that decide the geometry of a `CollisionShape2D`.
pub const SHAPE_PROPS: &[usize] = &[S::shape, S::size, S::radius, S::points];
pub fn mesh_source(_w: &World, _id: NodeId) -> Option<NodeId> {
    None
}

/// Meshes are 3D only.
pub type Built = std::collections::BTreeMap<u64, SharedShape>;

/// Shape of a node in metres; `k` is pixels per metre.
pub fn build_shape(w: &World, id: NodeId, scale: Vek, k: f32, _solid: bool, _built: &mut Built) -> Result<SharedShape, String> {
    let n = w.node(id);
    let s = scale / k;
    let size = n.vec2(S::size) * s.abs();
    let kind = n.str(S::shape);
    if matches!(kind, "rect" | "capsule") && !(size.min_element() > 1e-6) {
        return Err(format!("the size of a {kind} must be above 0, got {}", n.v(S::size).to_json()));
    }
    let pts: Vec<Vek> = list_vek(n.v(S::points)).into_iter().map(|p| p * s).collect();
    let need = |count: usize| if pts.len() < count { Err(format!("a {kind} needs at least {count} `points` as [[x, y], ...], got {}", pts.len())) } else { Ok(()) };
    Ok(match kind {
        "circle" => SharedShape::ball(n.f32(S::radius) * s.abs().max_element()),
        "capsule" => {
            let r = size.min_element() / 2.0;
            let half = size.max_element() / 2.0 - r;
            match half < 1e-6 {
                true => SharedShape::ball(r),
                false if size.y > size.x => SharedShape::capsule_y(half, r),
                false => SharedShape::capsule_x(half, r),
            }
        }
        "segment" => {
            need(2)?;
            SharedShape::segment(pts[0], pts[1])
        }
        "polygon" => {
            need(3)?;
            SharedShape::convex_hull(&pts).ok_or("the `points` of a polygon must enclose an area")?
        }
        "polyline" => {
            need(2)?;
            SharedShape::polyline(pts, None)
        }
        _ => SharedShape::cuboid(size.x / 2.0, size.y / 2.0),
    })
}

/// One collider of a tile map, in metres relative to the map.
#[derive(Clone, PartialEq, Debug)]
pub struct TileShape {
    /// Two opposite corners of a rectangle, or the corners of a slope.
    pub pts: Vec<Vek>,
    pub layer: u32,
    pub one_way: bool,
}
impl TileShape {
    /// The shape and its centre.
    pub fn build(&self) -> Option<(SharedShape, Vek)> {
        if let [a, b] = self.pts[..] {
            let h = (b - a).abs() / 2.0;
            return Some((SharedShape::cuboid(h.x, h.y), (a + b) / 2.0));
        }
        Some((SharedShape::convex_polyline(self.pts.clone())?, Vec2::ZERO))
    }
}

/// Collision of a tile map with as few pieces as possible. A straight floor is always one piece,
/// so nothing can catch on a seam: runs of a row are never cut, and equal rows join downwards.
pub fn tile_shapes(w: &World, id: NodeId, scale: Vek, k: f32) -> Vec<TileShape> {
    if !w.node(id).bool(TM::collision_enabled) {
        return vec![];
    }
    let set = w.resource(id, TM::tile_set).unwrap_or_default();
    let cell = tile_size(w, id) * scale.abs() / k;
    let defs = set.field("tiles");
    /// Solid, one-way, or a slope rising to the right (1) or left (-1).
    #[derive(Clone, Copy, PartialEq, PartialOrd, Eq, Ord)]
    enum T {
        Solid,
        OneWay,
        Slope(i64),
    }
    let mut kinds: BTreeMap<String, Option<(T, u32)>> = BTreeMap::new();
    let mut cells: BTreeMap<(i64, i64), (T, u32)> = BTreeMap::new();
    for (x, y, name) in tiles(w, id) {
        let t = *kinds.entry(name).or_insert_with_key(|name| {
            let d = defs.field(name);
            let layer = match d.field("layer") {
                Value::Nil => 1,
                v => v.as_i64() as u32,
            };
            let t = match d.field("slope").as_str() {
                "up_right" => T::Slope(1),
                "up_left" => T::Slope(-1),
                _ if d.field("one_way").as_bool() => T::OneWay,
                _ if d.field("solid").as_bool() => T::Solid,
                _ => return None,
            };
            Some((t, layer))
        });
        if let Some(t) = t {
            cells.insert((y, x), t);
        }
    }
    let at = |x: i64, y: i64| Vec2::new(x as f32, y as f32) * cell;
    let mut out = vec![];
    let mut rect = |x: i64, y: i64, right: i64, bottom: i64, layer: u32, one_way: bool| {
        out.push(TileShape { pts: vec![at(x, y), at(right, bottom)], layer, one_way });
    };
    // Runs of solid cells by row, as (first column, end column, layer).
    let mut rows: BTreeMap<i64, Vec<(i64, i64, u32)>> = BTreeMap::new();
    let mut it = cells.iter().filter(|c| !matches!(c.1 .0, T::Slope(_))).peekable();
    while let Some((&(y, x), &(t, layer))) = it.next() {
        let mut end = x + 1;
        while it.next_if(|(k, v)| **k == (y, end) && **v == (t, layer)).is_some() {
            end += 1;
        }
        if t == T::OneWay {
            rect(x, y, end, y + 1, layer, true);
        } else {
            rows.entry(y).or_default().push((x, end, layer));
        }
    }
    // Rectangles reaching the previous row, with their top row.
    let mut open: BTreeMap<(i64, i64, u32), i64> = BTreeMap::new();
    let mut last = i64::MIN;
    for (y, runs) in rows.into_iter().chain([(i64::MAX, vec![])]) {
        let mut next = BTreeMap::new();
        for run in runs {
            let top = if last + 1 == y { open.remove(&run) } else { None };
            next.insert(run, top.unwrap_or(y));
        }
        for ((x, end, layer), top) in std::mem::replace(&mut open, next) {
            rect(x, top, end, last + 1, layer, false);
        }
        last = y;
    }
    // Slopes: one piece per diagonal, as thick as a cell. Starting at the low end.
    for (&(y, x), &(t, layer)) in &cells {
        let T::Slope(d) = t else { continue };
        if cells.get(&(y + 1, x - d)) == Some(&(t, layer)) {
            continue;
        }
        let mut len = 1;
        while cells.get(&(y - len, x + d * len)) == Some(&(t, layer)) {
            len += 1;
        }
        let low = if d > 0 { x } else { x + 1 };
        let mut pts = vec![at(low, y + 1), at(low + d * len, y + 1 - len), at(low + d * len, y + 2 - len), at(low + d, y + 1)];
        if len == 1 {
            pts.pop();
        }
        out.push(TileShape { pts, layer, one_way: false });
    }
    for s in &mut out {
        s.pts.iter_mut().for_each(|p| *p *= scale.signum());
        // The solver wants polygons counter-clockwise.
        let area: f32 = (0..s.pts.len()).map(|i| s.pts[i].perp_dot(s.pts[(i + 1) % s.pts.len()])).sum();
        if area < 0.0 {
            s.pts.reverse();
        }
    }
    out
}

/// `origin` is where body B sits, seen from the joint. `None` for `frame2` keeps B where it is.
pub fn build_joint(w: &World, id: NodeId, k: f32, origin: Vek) -> (GenericJoint, Vek) {
    let n = w.node(id);
    let len = n.f32(J::length).max(0.0) / k;
    match n.str(J::kind) {
        "spring" => (SpringJoint::new(len.max(1e-4), n.f32(J::stiffness).max(0.0), n.f32(J::damping).max(0.0)).data, origin),
        "fixed" => (GenericJoint::new(JointAxesMask::LOCKED_FIXED_AXES), Vec2::ZERO),
        "groove" => {
            // The free axis of the solver is x; the groove runs along y.
            let mut j = GenericJoint::new(JointAxesMask::LIN_X);
            j.set_limits(JointAxis::LinY, [0.0, len]);
            (j, Vec2::new(0.0, origin.y.clamp(0.0, len)))
        }
        _ => (GenericJoint::new(JointAxesMask::LOCKED_REVOLUTE_AXES), Vec2::ZERO),
    }
}
/// Rotation of the solver's joint axes relative to the joint node.
pub fn joint_axes(_kind: &str) -> Rotation {
    Rotation::IDENTITY
}

/// Corners, face directions and edges of a flat-sided shape, for exact tests.
pub fn flat(s: &dyn Shape, p: &Pose, f: &mut sweep::Flat) -> bool {
    if let Some(c) = s.as_cuboid() {
        let h = c.half_extents;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            f.point(p.transform_point(h * Vec2::new(x, y)));
        }
        f.face(rotate(&p.rotation, Vec2::X));
        f.face(rotate(&p.rotation, Vec2::Y));
    } else if let Some(c) = s.as_segment() {
        f.point(p.transform_point(c.a));
        f.point(p.transform_point(c.b));
        let d = rotate(&p.rotation, (c.b - c.a).normalize_or(Vec2::X));
        f.face(d.perp());
        f.face(d);
    } else if let Some(c) = s.as_convex_polygon().filter(|c| c.points().len() <= 12) {
        c.points().iter().for_each(|q| f.point(p.transform_point(*q)));
        c.normals().iter().for_each(|q| f.face(rotate(&p.rotation, *q)));
    } else {
        return false;
    }
    true
}
pub fn cross_axes(_a: &sweep::Flat, _b: &sweep::Flat, _f: &mut dyn FnMut(Vek)) {}

/// Call `f` with each convex piece that may touch `area`, given in the shape's own space.
pub fn pieces(s: &dyn Shape, area: &Aabb, f: &mut dyn FnMut(&dyn Shape)) {
    if let Some(l) = s.as_polyline() {
        l.bvh().intersect_aabb(area).for_each(|i| f(&l.segment(i)));
    } else {
        f(s);
    }
}
/// Direction to go on in when stopped by two surfaces: none in 2D.
pub fn crease(_a: Vek, _b: Vek) -> Vek {
    Vec2::ZERO
}

/// Navigation works on a plane: all of 2D, or x and z in 3D.
pub fn to_plane(v: Vek) -> (Vec2, f32) {
    (v, 0.0)
}
pub fn from_plane(p: Vec2, _height: f32) -> Vek {
    p
}
/// Shape that must fit where an agent stands, and the height of its centre above the ground.
pub fn clearance(who: &nav::Walker) -> (SharedShape, f32) {
    (SharedShape::ball(who.radius), 0.0)
}
/// The agent's own ground: anywhere in 2D.
pub fn ground(_s: &space::Space, _who: &nav::Walker, _at: Vek, _up: f32, _down: f32) -> Option<f32> {
    Some(0.0)
}
/// Can the agent go straight from `a` to `b`?
pub fn clear(s: &space::Space, who: &nav::Walker, a: Vek, b: Vek) -> bool {
    let m = sweep::Mover::single(SharedShape::ball((who.radius - MARGIN * 2.0).max(MARGIN)), a);
    s.sweep(&m, b - a, MARGIN, &who.filter()).is_none()
}
/// Direction that pushing out of obstacles must not use.
pub const STAND_UP: Option<Vek> = None;
/// Height and climb of an agent; they mean nothing in 2D.
pub fn agent_size(_n: &mote_core::world::Node) -> (f32, f32) {
    (0.0, 0.0)
}
/// Only needed in 3D.
pub fn settle(_s: &mut space::Space, _dt: f32) {}
