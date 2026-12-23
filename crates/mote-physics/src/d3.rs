//! What is particular to 3D. See `d2.rs`.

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

use mote_core::glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use mote_core::nodes::{self, CollisionShape3D as S, Joint3D as J};
use mote_core::world::{MeshRef, TriMesh as Triangles};
use mote_core::{NodeId, Value, World};
pub use rapier3d::parry;
use rapier3d::prelude::*;

pub mod n {
    pub use mote_core::nodes::{
        AnimatableBody3D as Animatable, Area3D as Area, CharacterBody3D as Character, CollisionObject3D as Object, CollisionShape3D as Shape,
        Joint3D as Joint, NavigationAgent3D as Agent, Node3D as Spatial, RayCast3D as Ray, RigidBody3D as Rigid, StaticBody3D as Static,
    };
}
pub use rapier3d as rapier;
pub type Vek = Vec3;
pub type Ang = Vec3;
pub type Xf = Mat4;
pub const UP: Vek = Vec3::Y;
pub const MARGIN: f32 = 0.001;

pub fn vek(v: &Value) -> Vek {
    v.as_vec3()
}
pub fn ang(v: &Value) -> Ang {
    v.as_vec3()
}
pub fn xform(w: &World, id: NodeId) -> Xf {
    w.xform3(id)
}
pub fn local(w: &World, id: NodeId) -> Xf {
    w.local3(id)
}
pub fn one_way(_body: &mote_core::world::Node) -> bool {
    false
}
pub fn small_ball(mass: f32) -> MassProperties {
    MassProperties::new(Vec3::ZERO, mass, Vec3::splat(mass * 0.004))
}
/// Tile maps are 2D only.
pub struct TileShape {
    pub pts: Vec<Vek>,
    pub layer: u32,
    pub one_way: bool,
}
impl TileShape {
    pub fn build(&self) -> Option<(SharedShape, Vek)> {
        None
    }
}
pub fn tile_shapes(_w: &World, _id: NodeId, _scale: Vek, _k: f32) -> Vec<TileShape> {
    vec![]
}
pub fn apply(x: &Xf, p: Vek) -> Vek {
    x.transform_point3(p)
}
pub fn split(x: &Xf) -> (Pose, Vek) {
    let (scale, rotation, translation) = x.to_scale_rotation_translation();
    let rotation = if rotation.is_finite() { rotation.normalize() } else { Quat::IDENTITY };
    (Pose::from_parts(translation, rotation), scale)
}
pub fn place(w: &mut World, id: NodeId, p: &Pose) {
    place_at(w, id, p.translation);
    let parent = split(&w.parent_xform3(id)).0.rotation;
    w.put(id, nodes::Node3D::quaternion, (parent.inverse() * p.rotation).normalize());
}
pub fn place_at(w: &mut World, id: NodeId, p: Vek) {
    let parent = w.parent_xform3(id);
    let p = if parent == Xf::IDENTITY { p } else { parent.inverse().transform_point3(p) };
    w.put(id, nodes::Node3D::position, p);
}
pub fn rotate(r: &Rotation, v: Vek) -> Vek {
    *r * v
}

pub const SHAPE_PROPS: &[usize] = &[S::shape, S::size, S::radius, S::height, S::mesh_file, S::heights];

/// The sibling model that gives a `convex` or `mesh` shape its triangles.
pub fn mesh_source(w: &World, id: NodeId) -> Option<NodeId> {
    let n = w.node(id);
    if !matches!(n.str(S::shape), "convex" | "mesh") || !n.str(S::mesh_file).is_empty() {
        return None;
    }
    let is_model = |c: &NodeId| w.node(*c).is(nodes::MeshInstance3D::ID) || w.node(*c).is(nodes::Model3D::ID);
    w.get_node(n.parent)?.children.iter().copied().find(is_model)
}

fn triangles(w: &World, id: NodeId) -> Result<Triangles, String> {
    let n = w.node(id);
    let load = w.mesh_loader.ok_or("mesh and convex shapes need the model module, which is not loaded")?;
    let file = n.str(S::mesh_file);
    let mesh = if file.is_empty() {
        let src = mesh_source(w, id).ok_or("set `mesh_file`, or put a MeshInstance3D or Model3D next to this shape")?;
        let mut m = load(w, MeshRef::Node(src))?;
        // The collision coincides with what is seen, wherever the shape node itself is.
        let to_shape = w.local3(id).inverse() * w.local3(src);
        m.positions.iter_mut().for_each(|p| *p = to_shape.transform_point3(*p));
        m
    } else {
        load(w, MeshRef::File(file))?
    };
    if mesh.positions.len() < 3 || mesh.indices.len() < 3 {
        return Err("the mesh has no triangles".into());
    }
    if mesh.indices.iter().any(|i| *i as usize >= mesh.positions.len()) || mesh.positions.iter().any(|p| !p.is_finite()) {
        return Err("the mesh is damaged: an index or position is out of range".into());
    }
    Ok(mesh)
}

/// Meshes in use, by the hash of their triangles.
pub type Built = std::collections::BTreeMap<u64, SharedShape>;

/// `solid` asks for a shape with an inside, as moving bodies need.
pub fn build_shape(w: &World, id: NodeId, scale: Vek, _k: f32, solid: bool, built: &mut Built) -> Result<SharedShape, String> {
    let n = w.node(id);
    let s = scale.abs();
    let size = n.vec3(S::size) * s;
    let round = s.x.max(s.z);
    let (radius, half) = (n.f32(S::radius) * round, n.f32(S::height) * s.y / 2.0);
    let kind = n.str(S::shape);
    if solid && matches!(kind, "mesh" | "plane" | "heightfield") {
        return Err(format!("a {kind} only works on static and animatable bodies; use convex or a primitive"));
    }
    if matches!(kind, "box" | "heightfield") && !(size.x.min(size.z) > 1e-6 && (size.y > 1e-6 || kind == "heightfield")) {
        return Err(format!("the size of a {kind} must be above 0, got {}", n.v(S::size).to_json()));
    }
    Ok(match kind {
        "sphere" => SharedShape::ball(n.f32(S::radius) * s.max_element()),
        "capsule" if half - radius < 1e-6 => SharedShape::ball(radius),
        "capsule" => SharedShape::capsule_y(half - radius, radius),
        "cylinder" => SharedShape::cylinder(half, radius),
        "cone" => SharedShape::cone(half, radius),
        "plane" => SharedShape::halfspace(Vec3::Y),
        "convex" => {
            let pts: Vec<Vek> = triangles(w, id)?.positions.into_iter().map(|p| p * scale).collect();
            SharedShape::convex_hull(&pts).ok_or("the mesh has no volume, so it has no convex hull")?
        }
        "mesh" => {
            let m = triangles(w, id)?;
            let pts: Vec<Vek> = m.positions.into_iter().map(|p| p * scale).collect();
            let flip = scale.x * scale.y * scale.z < 0.0;
            let tris: Vec<[u32; 3]> = m.indices.chunks_exact(3).map(|t| if flip { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] }).collect();
            let bytes = pts.iter().flat_map(|p| p.to_array()).flat_map(f32::to_le_bytes).chain(tris.iter().flatten().flat_map(|i| i.to_le_bytes()));
            let key = space::hash(bytes);
            if let Some(s) = built.get(&key) {
                return Ok(s.clone());
            }
            let s = SharedShape::trimesh_with_flags(pts, tris, TriMeshFlags::FIX_INTERNAL_EDGES_TWO_SIDED).map_err(|e| format!("the mesh cannot be used: {e:?}"))?;
            built.insert(key, s.clone());
            s
        }
        "heightfield" => {
            let rows = n.v(S::heights).as_list();
            let cols = rows.first().map_or(0, |r| r.as_list().len());
            if rows.len() < 2 || cols < 2 || rows.iter().any(|r| r.as_list().len() != cols) {
                return Err("`heights` must be at least 2 rows of at least 2 numbers, all rows equally long".into());
            }
            // The solver stores columns one after another; rows run along z.
            let data = (0..cols).flat_map(|c| rows.iter().map(move |r| r.as_list()[c].as_f32())).collect();
            SharedShape::heightfield_with_flags(parry::utils::Array2::new(rows.len(), cols, data), size, HeightFieldFlags::FIX_INTERNAL_EDGES)
        }
        _ => SharedShape::cuboid(size.x / 2.0, size.y / 2.0, size.z / 2.0),
    })
}

pub fn build_joint(w: &World, id: NodeId, _k: f32, origin: Vek) -> (GenericJoint, Vek) {
    let n = w.node(id);
    let kind = n.str(J::kind);
    let (mask, axis) = match kind {
        "spring" => {
            let j = SpringJoint::new(n.f32(J::length).max(1e-4), n.f32(J::stiffness).max(0.0), n.f32(J::damping).max(0.0));
            return (j.data, origin);
        }
        "fixed" => (JointAxesMask::LOCKED_FIXED_AXES, None),
        "hinge" => (JointAxesMask::LOCKED_REVOLUTE_AXES, Some(JointAxis::AngX)),
        "slider" => (JointAxesMask::LOCKED_PRISMATIC_AXES, Some(JointAxis::LinX)),
        _ => (JointAxesMask::LOCKED_SPHERICAL_AXES, None),
    };
    let mut j = GenericJoint::new(mask);
    if let Some(axis) = axis {
        let l = n.vec2(J::limits);
        if l.x != l.y {
            let unit = if kind == "hinge" { std::f32::consts::PI / 180.0 } else { 1.0 };
            j.set_limits(axis, [l.x.min(l.y) * unit, l.x.max(l.y) * unit]);
        }
        let force = n.f32(J::motor_force);
        if force > 0.0 {
            // Stiff enough to hold the speed; the force limit does the rest.
            j.set_motor_velocity(axis, n.f32(J::motor_speed), 1e4);
            j.set_motor_max_force(axis, force);
        }
    }
    (j, Vec3::ZERO)
}
/// A hinge turns around local z, but the solver's axis is x.
pub fn joint_axes(kind: &str) -> Rotation {
    if kind == "hinge" { Quat::from_mat3(&Mat3::from_cols(Vec3::Z, Vec3::X, Vec3::Y)) } else { Quat::IDENTITY }
}

pub fn flat(s: &dyn Shape, p: &Pose, f: &mut sweep::Flat) -> bool {
    if let Some(c) = s.as_cuboid() {
        for i in 0..8 {
            let q = Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32) * 2.0 - 1.0;
            f.point(p.transform_point(c.half_extents * q));
        }
        for a in [Vec3::X, Vec3::Y, Vec3::Z] {
            f.face(rotate(&p.rotation, a));
            f.edge(rotate(&p.rotation, a));
        }
    } else if let Some(t) = s.as_triangle() {
        let [a, b, c] = [t.a, t.b, t.c].map(|q| p.transform_point(q));
        for q in [a, b, c] {
            f.point(q);
        }
        let normal = (b - a).cross(c - a).normalize_or_zero();
        if normal == Vec3::ZERO {
            return false;
        }
        f.face(normal);
        for e in [b - a, c - b, a - c] {
            let e = e.normalize();
            f.edge(e);
            f.face(e.cross(normal));
        }
    } else {
        return false;
    }
    true
}
pub fn cross_axes(a: &sweep::Flat, b: &sweep::Flat, f: &mut dyn FnMut(Vek)) {
    for x in a.edges() {
        for y in b.edges() {
            let c = x.cross(*y);
            let l = c.length();
            // Nearly parallel edges give no useful direction.
            if l > 0.05 {
                f(c / l);
            }
        }
    }
}

pub fn pieces(s: &dyn Shape, area: &Aabb, f: &mut dyn FnMut(&dyn Shape)) {
    if let Some(m) = s.as_trimesh() {
        m.bvh().intersect_aabb(area).for_each(|i| f(&m.triangle(i)));
    } else if let Some(h) = s.as_heightfield() {
        h.map_elements_in_local_aabb(area, &mut |_, t| f(t));
    } else {
        f(s);
    }
}
pub fn crease(a: Vek, b: Vek) -> Vek {
    a.cross(b).normalize_or_zero()
}

pub fn to_plane(v: Vek) -> (Vec2, f32) {
    (Vec2::new(v.x, v.z), v.y)
}
pub fn from_plane(p: Vec2, height: f32) -> Vek {
    Vec3::new(p.x, height, p.y)
}
pub fn clearance(who: &nav::Walker) -> (SharedShape, f32) {
    let half = ((who.height - who.climb) / 2.0).max(0.01);
    (SharedShape::cylinder(half, who.radius), who.climb + half)
}
/// Height of the walkable surface between `up` above and `down` below a point.
pub fn ground(s: &space::Space, who: &nav::Walker, at: Vek, up: f32, down: f32) -> Option<f32> {
    let h = s.ray(at + Vec3::Y * up, at - Vec3::Y * down, &who.filter())?;
    (h.normal.y > 0.7).then_some(h.point.y)
}
pub fn clear(s: &space::Space, who: &nav::Walker, a: Vek, b: Vek) -> bool {
    let (from, to) = (to_plane(a).0, to_plane(b).0);
    let steps = ((to - from).length() / (who.cell * 0.5)).ceil().max(1.0);
    let mut y = a.y;
    (1..=steps as i32).all(|i| {
        let p = from_plane(from.lerp(to, i as f32 / steps), y);
        let Some(g) = ground(s, who, p, who.climb + 0.01, who.climb + 0.01) else { return false };
        y = g;
        s.fits(who, from_plane(to_plane(p).0, y))
    }) && (y - b.y).abs() <= who.climb
}
pub const STAND_UP: Option<Vek> = Some(Vec3::Y);
pub fn agent_size(n: &mote_core::world::Node) -> (f32, f32) {
    use n::Agent as A;
    (n.f32(A::height).max(0.01), n.f32(A::max_climb).max(0.0))
}
/// The solver sees the round foot of cylinders and cones as a square that turns with the tilt,
/// which keeps them rocking for ever. Calm the rocking of those that stand almost upright.
pub fn settle(s: &mut space::Space, dt: f32) {
    for b in s.bodies.values().filter(|b| b.kind == space::Kind::Rigid) {
        let rb = &s.sim.bodies[b.handle];
        if rb.is_sleeping() || !rb.is_dynamic() {
            continue;
        }
        for c in b.parts.iter().filter_map(|p| p.collider) {
            let co = &s.sim.colliders[c];
            if !matches!(co.shape().shape_type(), ShapeType::Cylinder | ShapeType::Cone) {
                continue;
            }
            let axis = co.rotation() * Vec3::Y;
            let mut normals = s.sim.narrow_phase.contact_pairs_with(c).flat_map(|p| p.manifolds()).filter(|m| !m.data.solver_contacts.is_empty()).map(|m| m.data.normal);
            if normals.any(|n| n.dot(axis).abs() > 0.99) {
                let rb = &mut s.sim.bodies[b.handle];
                let spin = axis * rb.angvel().dot(axis);
                let calm = spin + (rb.angvel() - spin) * (1.0 - 10.0 * dt).max(0.0);
                rb.set_angvel(calm, false);
                break;
            }
        }
    }
}
