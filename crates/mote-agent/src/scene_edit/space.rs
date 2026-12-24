//! Looking around freely, and what lies under the mouse.

use crate::Session;
use mote_core::anim::{active_camera2, active_camera3};
use mote_core::glam::{Affine2, EulerRot, Mat4, Quat, Vec2, Vec3};
use mote_core::nodes::{self, Camera2D, Camera3D};
use mote_core::{NodeId, Value, World};
use mote_render::{FreeCamera3D, Renderer, View};

/// The eye of whoever edits.
#[derive(Clone, Copy, Debug)]
pub enum Eye {
    Deep { at: Vec3, yaw: f32, pitch: f32, fov: f32, orthogonal: bool },
    Flat { at: Vec2, zoom: f32 },
}

impl Eye {
    /// Where the game looks from now.
    pub fn of(w: &World) -> Eye {
        if let Some(c) = active_camera3(w) {
            let (_, turn, at) = w.xform3(c).to_scale_rotation_translation();
            let (yaw, pitch, _) = turn.to_euler(EulerRot::YXZ);
            let n = w.node(c);
            let orthogonal = n.str(Camera3D::projection) == "orthogonal";
            return Eye::Deep { at, yaw, pitch, fov: if orthogonal { n.f32(Camera3D::size) } else { n.f32(Camera3D::fov) }, orthogonal };
        }
        match active_camera2(w).map(|c| w.node(c)) {
            Some(n) => Eye::Flat { at: n.vec2(Camera2D::screen_center) + n.vec2(Camera2D::offset), zoom: n.vec2(Camera2D::zoom).x.max(0.001) },
            None => Eye::Flat { at: w.screen_size() / 2.0, zoom: 1.0 },
        }
    }

    pub fn show(&self, v: &mut View) {
        match *self {
            Eye::Deep { at, fov, orthogonal, .. } => v.camera_3d = Some(FreeCamera3D { transform: Mat4::from_rotation_translation(self.turn(), at), fov, orthogonal }),
            Eye::Flat { at, zoom } => v.camera_2d = Some((at, zoom)),
        }
    }
    fn turn(&self) -> Quat {
        match self {
            Eye::Deep { yaw, pitch, .. } => Quat::from_euler(EulerRot::YXZ, *yaw, *pitch, 0.0),
            Eye::Flat { .. } => Quat::IDENTITY,
        }
    }

    pub fn look(&mut self, dx: f32, dy: f32) {
        if let Eye::Deep { yaw, pitch, .. } = self {
            *yaw -= dx * 0.004;
            *pitch = (*pitch - dy * 0.004).clamp(-1.55, 1.55);
        }
    }

    /// Fly: x to the right, y up, z ahead, in metres; for flat scenes x and y in pixels of the screen.
    pub fn fly(&mut self, v: Vec3) {
        let turn = self.turn();
        match self {
            Eye::Deep { at, yaw, .. } => {
                // Ahead stays level, as in games that are seen from above.
                let level = Quat::from_rotation_y(*yaw);
                *at += level * Vec3::new(v.x, 0.0, -v.z) + Vec3::Y * v.y;
                let _ = turn;
            }
            Eye::Flat { at, zoom } => *at += Vec2::new(v.x, -v.z) / *zoom,
        }
    }

    /// Go towards what the mouse points at. `reach`: how far that is; `mouse`: from the middle of the screen.
    pub fn zoom(&mut self, steps: f32, along: Vec3, reach: f32, mouse: Vec2) {
        let k = 0.85f32.powf(steps);
        match self {
            Eye::Deep { at, orthogonal: false, .. } => *at += along * reach.clamp(1.0, 4000.0) * (1.0 - k),
            Eye::Deep { fov, .. } => *fov = (*fov * k).clamp(0.01, 1e5),
            Eye::Flat { at, zoom } => {
                let new = (*zoom / k).clamp(0.02, 64.0);
                *at += mouse / *zoom - mouse / new;
                *zoom = new;
            }
        }
    }

    /// See all of something.
    pub fn frame(&mut self, center: Vec3, radius: f32, screen: Vec2) {
        let ahead = self.turn() * Vec3::NEG_Z;
        match self {
            Eye::Deep { at, fov, orthogonal, .. } => {
                let away = if *orthogonal { 50.0 } else { radius.max(0.3) * 1.6 / (fov.to_radians() / 2.0).tan() };
                *at = center - ahead * away;
            }
            Eye::Flat { at, zoom } => {
                *at = center.truncate();
                *zoom = (screen.min_element() * 0.3 / radius.max(1.0)).clamp(0.05, 8.0);
            }
        }
    }
}

/// 2D world to design pixels, for the eye or the game's camera.
pub fn view2(w: &World, id: NodeId, eye: Option<Eye>) -> Affine2 {
    match eye {
        Some(Eye::Flat { at, zoom }) => Affine2::from_translation(w.screen_size() / 2.0) * Affine2::from_scale(Vec2::splat(zoom)) * Affine2::from_translation(-at),
        _ => crate::screen::view2(w, id),
    }
}

fn hit(s: &mut Session, from: Vec3, along: Vec3, skip: NodeId) -> Option<Vec3> {
    let w = &mut s.game.world;
    let skip: Vec<Value> = if w.alive(skip) { w.subtree(skip).into_iter().map(Value::Node).collect() } else { vec![] };
    let r = w.call_global("physics3d.raycast", &[from.into(), (from + along * 6000.0).into(), Value::Int(u32::MAX as i64), skip.into()]).ok()?;
    r.as_map()?.get("position").map(Value::as_vec3)
}

/// Height of the landscape, if the scene has one.
pub fn height(s: &mut Session, p: Vec3) -> Option<f32> {
    s.game.world.call_global("land.height", &[p.into()]).ok().map(|v| v.as_f32())
}

/// Where a line of sight meets the landscape.
fn land(s: &mut Session, from: Vec3, along: Vec3) -> Option<Vec3> {
    let mut above = from.y - height(s, from)?;
    let mut t = 0.0;
    for _ in 0..400 {
        // Slopes are gentle seen as a whole; steps shrink near the ground.
        let next = t + (above.abs() * 0.5).clamp(0.25, 200.0);
        let p = from + along * next;
        let now = p.y - height(s, p)?;
        if now <= 0.0 && above > 0.0 {
            let (mut a, mut b) = (t, next);
            for _ in 0..24 {
                let m = (a + b) / 2.0;
                let p = from + along * m;
                if p.y > height(s, p)? { a = m } else { b = m }
            }
            return Some(from + along * b);
        }
        (t, above) = (next, now);
        if t > 6000.0 {
            break;
        }
    }
    None
}

/// The nearest ground or body on a line of sight; without one, the level plane at `level`.
pub fn surface(s: &mut Session, (from, along): (Vec3, Vec3), skip: NodeId, level: f32) -> Option<Vec3> {
    let far = |p: &Vec3| p.distance_squared(from);
    let found = [hit(s, from, along, skip), land(s, from, along)].into_iter().flatten().min_by(|a, b| far(a).total_cmp(&far(b)));
    found.or_else(|| {
        let t = (level - from.y) / along.y;
        (t.is_finite() && t > 0.0 && t < 6000.0).then(|| from + along * t)
    })
}

/// The ground under a place, if anything knows it.
pub fn ground(s: &mut Session, p: Vec3, skip: NodeId) -> Option<f32> {
    let body = hit(s, p + Vec3::Y * 1.5, Vec3::NEG_Y, skip).map(|h| h.y);
    [body, height(s, p)].into_iter().flatten().max_by(f32::total_cmp)
}

/// Smallest and largest corner of what a node shows, in its own space.
pub fn extent(w: &World, id: NodeId) -> Option<(Vec3, Vec3)> {
    let back = w.xform3(id).inverse();
    let mut out: Option<(Vec3, Vec3)> = None;
    for n in w.subtree(id).into_iter().take(400) {
        let copies: Vec<Mat4> = if w.node(n).is(nodes::MultiMeshInstance3D::ID) {
            w.node(n).v(nodes::MultiMeshInstance3D::instances).as_list().iter().take(200).map(mote_model::instance_transform).collect()
        } else {
            vec![Mat4::IDENTITY]
        };
        let Some((a, b)) = piece(w, n) else { continue };
        for x in copies.into_iter().map(|c| back * w.xform3(n) * c) {
            for c in corners(a, b).map(|p| x.transform_point3(p)) {
                out = Some(out.map_or((c, c), |(lo, hi)| (lo.min(c), hi.max(c))));
            }
        }
    }
    out
}

/// The same for the mesh of one node; for many copies, of a single one.
pub fn piece(w: &World, id: NodeId) -> Option<(Vec3, Vec3)> {
    let n = w.node(id);
    if n.is(nodes::Model3D::ID) {
        let m = mote_model::mesh_loader(w, mote_core::world::MeshRef::File(n.str(nodes::Model3D::model))).ok()?;
        return Some((m.positions.iter().copied().reduce(Vec3::min)?, m.positions.iter().copied().reduce(Vec3::max)?));
    }
    if !n.is(nodes::MeshInstance3D::ID) {
        return None;
    }
    mote_model::node_parts(w, id).ok()?.iter().map(|p| (p.mesh.min, p.mesh.max)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

pub fn corners(a: Vec3, b: Vec3) -> [Vec3; 8] {
    std::array::from_fn(|i| Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }))
}

/// Which copy of a `MultiMeshInstance3D` is at a place in the world.
pub fn instance_at(w: &World, id: NodeId, p: Vec3) -> Option<usize> {
    let (lo, hi) = piece(w, id)?;
    let p = w.xform3(id).inverse().transform_point3(p);
    let list = w.node(id).v(nodes::MultiMeshInstance3D::instances).as_list();
    let miss = |v: &Value| {
        let x = mote_model::instance_transform(v);
        let q = x.inverse().transform_point3(p);
        let out = (q - q.clamp(lo, hi)).length() * x.x_axis.truncate().length();
        // Inside several, the one whose middle is nearest.
        out * 1000.0 + q.distance((lo + hi) / 2.0) / (hi - lo).length().max(0.01)
    };
    (0..list.len()).min_by(|a, b| miss(&list[*a]).total_cmp(&miss(&list[*b])))
}

/// How far the thing in the middle of the picture is, for a pace that fits.
pub fn reach(s: &mut Session, r: Option<(Vec3, Vec3)>) -> f32 {
    let Some(ray) = r else { return 20.0 };
    surface(s, ray, NodeId::NONE, 0.0).map_or(60.0, |p| p.distance(ray.0)).clamp(2.0, 3000.0)
}

/// How high the eye is above what lies under it.
pub fn above_ground(s: &mut Session, r: Option<(Vec3, Vec3)>) -> f32 {
    let Some((eye, _)) = r else { return 0.0 };
    surface(s, (eye, Vec3::NEG_Y), NodeId::NONE, 0.0).map_or(if eye.y > 6000.0 { eye.y } else { 0.0 }, |p| eye.y - p.y)
}

pub fn sight(s: &Session, x: f32, y: f32) -> Option<(Vec3, Vec3)> {
    s.renderer.as_ref().and_then(|r: &Renderer| r.ray(x, y))
}
