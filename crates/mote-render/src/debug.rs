//! Overlays that show what a picture normally hides: collision shapes, rays, paths, names and
//! cameras. Drawn as lines on top of everything, 3D ones projected first.

use crate::canvas::Canvas;
use crate::scene2d::{debug_line, debug_text, Viewport};
use crate::scene3d::Camera;
use crate::Shared;
use mote_core::anim::{active_camera2, active_camera3, points2, points3};
use mote_core::glam::{Affine2, Mat4, Vec2, Vec3, Vec4};
use mote_core::nodes::*;
use mote_core::world::MeshRef;
use mote_core::{NodeId, World};
use mote_text::TextEngine;
use std::f32::consts::TAU;

/// Which overlays to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Debug {
    /// Collision shapes and solid tiles: blue bodies, green areas, grey disabled ones.
    pub collision: bool,
    /// Names of the nodes at their origins.
    pub names: bool,
    /// Ray casts: red up to the hit with its normal, yellow without one.
    pub rays: bool,
    /// What the cameras see; useful with a free camera.
    pub cameras: bool,
    /// Paths of navigation agents and the curves of `Path2D`.
    pub navigation: bool,
    /// Edges of 3D meshes instead of their surfaces.
    pub wireframe: bool,
}

const LAYER: i64 = i64::MAX;
const BODY: Vec4 = Vec4::new(0.25, 0.7, 1.0, 0.9);
const AREA: Vec4 = Vec4::new(0.3, 1.0, 0.5, 0.9);
const OFF: Vec4 = Vec4::new(0.6, 0.6, 0.6, 0.6);
const HIT: Vec4 = Vec4::new(1.0, 0.3, 0.25, 1.0);
const MISS: Vec4 = Vec4::new(1.0, 0.85, 0.2, 0.9);
const WAY: Vec4 = Vec4::new(1.0, 0.45, 1.0, 0.95);
const LENS: Vec4 = Vec4::new(1.0, 1.0, 1.0, 0.8);
/// Edges of one collision mesh that are drawn at most.
const MAX_EDGES: usize = 6000;

pub struct Overlay<'a> {
    pub w: &'a World,
    pub sh: &'a mut Shared,
    pub text: &'a mut TextEngine,
    pub canvas: &'a mut Canvas,
    pub vp: Viewport,
    /// 2D world to target.
    pub view: Affine2,
    pub cam: Option<Camera>,
    pub flags: Debug,
}

impl Overlay<'_> {
    pub fn run(&mut self) {
        let mut stack = vec![(self.w.root, self.view)];
        let mut names = vec![];
        while let Some((id, mut base)) = stack.pop() {
            let n = self.w.node(id);
            if n.is(CanvasLayer::ID) {
                base = if n.bool(CanvasLayer::follow_viewport) { self.view } else { self.vp.affine() } * Affine2::from_scale_angle_translation(n.vec2(CanvasLayer::scale), 0.0, n.vec2(CanvasLayer::offset));
            }
            stack.extend(n.children.iter().map(|c| (*c, base)));
            if n.is(Node2D::ID) {
                let x = base * self.sh.interp.global2(self.w, id);
                self.node2(id, x, base);
                names.push((x.translation, id));
            } else if n.is(Node3D::ID) {
                let x = self.sh.interp.global3(self.w, id);
                self.node3(id, x);
                names.extend(self.cam.and_then(|c| c.project(x.w_axis.truncate())).map(|(p, _)| (p, id)));
            }
        }
        if self.flags.names {
            self.names(names);
        }
    }

    fn line(&mut self, a: Vec2, b: Vec2, color: Vec4) {
        debug_line(self.canvas, a, b, 1.5, color, LAYER);
    }
    fn lines2(&mut self, x: Affine2, p: &[Vec2], closed: bool, color: Vec4) {
        let p: Vec<Vec2> = p.iter().map(|p| x.transform_point2(*p)).collect();
        p.windows(2).for_each(|s| self.line(s[0], s[1], color));
        if closed && p.len() > 2 {
            self.line(p[p.len() - 1], p[0], color);
        }
    }
    /// A line in the 3D world, cut off at the camera.
    fn line3(&mut self, mut a: Vec3, mut b: Vec3, color: Vec4) {
        let Some(c) = self.cam else { return };
        let near = c.near.max(0.01) * 1.01;
        let (da, db) = ((a - c.eye()).dot(c.forward) - near, (b - c.eye()).dot(c.forward) - near);
        if !c.orthogonal {
            if da < 0.0 && db < 0.0 {
                return;
            }
            if da < 0.0 {
                a = a.lerp(b, da / (da - db));
            } else if db < 0.0 {
                b = b.lerp(a, db / (db - da));
            }
        }
        if let (Some((a, _)), Some((b, _))) = (c.project(a), c.project(b)) {
            self.line(a, b, color);
        }
    }
    fn lines3(&mut self, x: Mat4, p: &[Vec3], closed: bool, color: Vec4) {
        let p: Vec<Vec3> = p.iter().map(|p| x.transform_point3(*p)).collect();
        p.windows(2).for_each(|s| self.line3(s[0], s[1], color));
        if closed && p.len() > 2 {
            self.line3(p[p.len() - 1], p[0], color);
        }
    }
    fn dot(&mut self, at: Vec2, color: Vec4) {
        for d in [Vec2::new(4.0, 4.0), Vec2::new(4.0, -4.0)] {
            self.line(at - d, at + d, color);
        }
    }

    /// Color of a shape by what it belongs to.
    fn color(&self, id: NodeId, disabled: bool) -> Vec4 {
        if disabled {
            return OFF;
        }
        let mut up = self.w.node(id).parent;
        while let Some(n) = self.w.get_node(up) {
            if n.is(Area2D::ID) || n.is(Area3D::ID) {
                return AREA;
            }
            if n.is(CollisionObject2D::ID) || n.is(CollisionObject3D::ID) {
                break;
            }
            up = n.parent;
        }
        BODY
    }

    fn node2(&mut self, id: NodeId, x: Affine2, base: Affine2) {
        let n = self.w.node(id);
        let f = self.flags;
        if f.collision && n.is(CollisionShape2D::ID) {
            use CollisionShape2D as S;
            let color = self.color(id, n.bool(S::disabled));
            let (size, r) = (n.vec2(S::size), n.f32(S::radius));
            match n.str(S::shape) {
                "circle" => self.lines2(x, &round(Vec2::splat(r)), true, color),
                "capsule" => {
                    let r = size.min_element() / 2.0;
                    let core = size / 2.0 - r;
                    let p: Vec<Vec2> = round(Vec2::splat(r)).into_iter().map(|p| p + core * p.signum()).collect();
                    self.lines2(x, &p, true, color);
                }
                "segment" | "polyline" => self.lines2(x, &points2(n.v(S::points)), false, color),
                "polygon" => self.lines2(x, &points2(n.v(S::points)), true, color),
                _ => self.lines2(x, &corners(-size / 2.0, size), true, color),
            }
        }
        if f.collision && n.is(TileMapLayer::ID) {
            let size = mote_core::methods::tile_size(self.w, id);
            if let Ok(set) = self.w.resource(id, TileMapLayer::tile_set) {
                for (cx, cy, name) in mote_core::methods::tiles(self.w, id) {
                    let t = set.field("tiles").field(&name);
                    let at = Vec2::new(cx as f32, cy as f32) * size;
                    let p = corners(at, size);
                    match t.field("slope").as_str() {
                        "up_right" => self.lines2(x, &[p[3], p[2], p[1]], true, BODY),
                        "up_left" => self.lines2(x, &[p[0], p[2], p[3]], true, BODY),
                        _ if t.field("one_way").as_bool() => self.lines2(x, &p[..2], false, BODY),
                        _ if t.field("solid").as_bool() => self.lines2(x, &p, true, BODY),
                        _ => {}
                    }
                }
            }
        }
        if f.rays && n.is(RayCast2D::ID) && n.bool(RayCast2D::enabled) {
            use RayCast2D as R;
            let from = x.translation;
            if n.bool(R::colliding) {
                let at = base.transform_point2(n.vec2(R::collision_point));
                self.line(from, at, HIT);
                self.line(at, at + base.transform_vector2(n.vec2(R::collision_normal)).normalize_or_zero() * 14.0, BODY);
                self.dot(at, HIT);
            } else {
                self.line(from, x.transform_point2(n.vec2(R::target_position)), MISS);
            }
        }
        if f.navigation && n.is(NavigationAgent2D::ID) {
            use NavigationAgent2D as A;
            let p = points2(n.v(A::path));
            self.lines2(base, &p, false, WAY);
            if let Some(next) = p.get(n.i64(A::path_index) as usize) {
                self.dot(base.transform_point2(*next), WAY);
            }
        }
        if f.navigation && n.is(Path2D::ID) {
            self.lines2(x, &mote_core::anim::path_points(self.w, id), false, WAY);
        }
        if f.cameras && n.is(Camera2D::ID) {
            // The own view of the active camera, wherever the picture is taken from.
            let mine = if active_camera2(self.w) == Some(id) { crate::scene2d::camera_view(self.w, self.sh, &self.vp, None) } else { return };
            self.lines2(self.view * mine.inverse(), &corners(Vec2::ZERO, self.vp.size), true, LENS);
        }
    }

    fn node3(&mut self, id: NodeId, x: Mat4) {
        let n = self.w.node(id);
        let f = self.flags;
        if f.collision && n.is(CollisionShape3D::ID) {
            self.shape3(id, x);
        }
        if f.rays && n.is(RayCast3D::ID) && n.bool(RayCast3D::enabled) {
            use RayCast3D as R;
            let from = x.w_axis.truncate();
            if n.bool(R::colliding) {
                let at = n.vec3(R::collision_point);
                self.line3(from, at, HIT);
                self.line3(at, at + n.vec3(R::collision_normal) * 0.3, BODY);
                if let Some((p, _)) = self.cam.and_then(|c| c.project(at)) {
                    self.dot(p, HIT);
                }
            } else {
                self.line3(from, x.transform_point3(n.vec3(R::target_position)), MISS);
            }
        }
        if f.navigation && n.is(NavigationAgent3D::ID) {
            use NavigationAgent3D as A;
            // A little above the ground it runs on.
            let p: Vec<Vec3> = points3(n.v(A::path)).into_iter().map(|p| p + Vec3::Y * 0.05).collect();
            self.lines3(Mat4::IDENTITY, &p, false, WAY);
            if let Some((p, _)) = p.get(n.i64(A::path_index) as usize).and_then(|p| self.cam?.project(*p)) {
                self.dot(p, WAY);
            }
        }
        if f.cameras && n.is(Camera3D::ID) {
            let Some(c) = self.cam else { return };
            if x.w_axis.truncate().distance(c.eye()) < 1e-3 {
                return;
            }
            // Same shape as the view it would give, up to 10 m.
            let ortho = n.str(Camera3D::projection) == "orthogonal";
            let h = if ortho { n.f32(Camera3D::size) / 2.0 } else { (n.f32(Camera3D::fov).to_radians() / 2.0).tan() };
            let w = h * self.vp.size.x / self.vp.size.y;
            let far = n.f32(Camera3D::far).min(10.0);
            let color = if active_camera3(self.w) == Some(id) { LENS } else { OFF };
            let ring = |d: f32| { let s = if ortho { 1.0 } else { d }; [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(a, b)| Vec3::new(a * w * s, b * h * s, -d)) };
            let (a, b) = (ring(n.f32(Camera3D::near)), ring(far));
            self.lines3(x, &a, true, color);
            self.lines3(x, &b, true, color);
            (0..4).for_each(|i| self.lines3(x, &[a[i], b[i]], false, color));
        }
    }

    fn shape3(&mut self, id: NodeId, x: Mat4) {
        use CollisionShape3D as S;
        let n = self.w.node(id);
        let color = self.color(id, n.bool(S::disabled));
        let (size, r, half) = (n.vec3(S::size), n.f32(S::radius), n.f32(S::height) / 2.0);
        let circle = |y: f32, r: f32| -> Vec<Vec3> { round(Vec2::splat(r)).into_iter().map(|p| Vec3::new(p.x, y, p.y)).collect() };
        let upright = |p: Vec<Vec2>| -> [Vec<Vec3>; 2] { [p.iter().map(|p| p.extend(0.0)).collect(), p.iter().map(|p| Vec3::new(0.0, p.y, p.x)).collect()] };
        let sides = |s: &mut Self, low: f32, high: f32, y: f32| for (a, b) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            s.lines3(x, &[Vec3::new(a * low, -y, b * low), Vec3::new(a * high, y, b * high)], false, color);
        };
        match n.str(S::shape) {
            "sphere" => {
                self.lines3(x, &circle(0.0, r), true, color);
                upright(round(Vec2::splat(r))).iter().for_each(|p| self.lines3(x, p, true, color));
            }
            "capsule" => {
                let core = (half - r).max(0.0);
                let p = round(Vec2::splat(r)).into_iter().map(|p| p + Vec2::new(0.0, core * p.y.signum())).collect();
                upright(p).iter().for_each(|p| self.lines3(x, p, true, color));
                self.lines3(x, &circle(core, r), true, color);
                self.lines3(x, &circle(-core, r), true, color);
            }
            "cylinder" => {
                self.lines3(x, &circle(half, r), true, color);
                self.lines3(x, &circle(-half, r), true, color);
                sides(self, r, r, half);
            }
            "cone" => {
                self.lines3(x, &circle(-half, r), true, color);
                sides(self, r, 0.0, half);
            }
            "plane" => {
                // Endless; show a patch.
                for i in -5..=5 {
                    let k = i as f32 * 2.0;
                    self.lines3(x, &[Vec3::new(k, 0.0, -10.0), Vec3::new(k, 0.0, 10.0)], false, color);
                    self.lines3(x, &[Vec3::new(-10.0, 0.0, k), Vec3::new(10.0, 0.0, k)], false, color);
                }
            }
            "mesh" | "convex" => {
                let file = n.str(S::mesh_file);
                let sibling = || {
                    let up = self.w.get_node(n.parent)?;
                    up.children.iter().copied().find(|c| self.w.node(*c).is(MeshInstance3D::ID) || self.w.node(*c).is(Model3D::ID))
                };
                let source = if file.is_empty() { sibling().map(MeshRef::Node) } else { Some(MeshRef::File(file)) };
                // Physics reports a mesh that cannot be loaded.
                let Some(Ok(m)) = source.map(|s| mote_model::mesh_loader(self.w, s)) else { return };
                let mut edges: Vec<[u32; 2]> = m.indices.chunks_exact(3).flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]).map(|[a, b]| [a.min(b), a.max(b)]).collect();
                edges.sort_unstable();
                edges.dedup();
                for [a, b] in edges.into_iter().take(MAX_EDGES) {
                    self.lines3(x, &[m.positions[a as usize], m.positions[b as usize]], false, color);
                }
            }
            "heightfield" => {
                let rows: Vec<Vec<f32>> = n.v(S::heights).as_list().iter().map(|r| r.as_list().iter().map(|h| h.as_f32()).collect()).collect();
                let cols = rows.first().map_or(0, Vec::len);
                if rows.len() < 2 || cols < 2 || rows.iter().any(|r| r.len() != cols) {
                    return;
                }
                let at = |i: usize, j: usize| size * Vec3::new(j as f32 / (cols - 1) as f32 - 0.5, rows[i][j], i as f32 / (rows.len() - 1) as f32 - 0.5);
                for i in 0..rows.len() {
                    self.lines3(x, &(0..cols).map(|j| at(i, j)).collect::<Vec<_>>(), false, color);
                }
                for j in 0..cols {
                    self.lines3(x, &(0..rows.len()).map(|i| at(i, j)).collect::<Vec<_>>(), false, color);
                }
            }
            _ => {
                let c = |i: usize| size / 2.0 * Vec3::new(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 });
                for i in 0..8 {
                    for bit in [1, 2, 4] {
                        if i & bit == 0 {
                            self.lines3(x, &[c(i), c(i | bit)], false, color);
                        }
                    }
                }
            }
        }
    }

    /// Names in tree order; one that would cover another moves down, and none is drawn when
    /// there is no room.
    fn names(&mut self, mut list: Vec<(Vec2, NodeId)>) {
        list.reverse();
        let size = Vec2::new(self.sh.size.0 as f32, self.sh.size.1 as f32);
        let mut taken: Vec<(Vec2, Vec2)> = vec![];
        for (mut at, id) in list {
            let n = self.w.node(id);
            if at.cmplt(Vec2::ZERO).any() || at.cmpgt(size).any() || taken.len() > 400 {
                continue;
            }
            let half = Vec2::new(n.name.chars().count() as f32 * 3.4 + 4.0, 0.0);
            let free = (0..6).any(|_| {
                let (lo, hi) = (at - half, at + half + Vec2::new(0.0, 15.0));
                let hit = taken.iter().any(|(a, b)| lo.cmplt(*b).all() && hi.cmpgt(*a).all());
                if hit {
                    at.y += 15.0;
                }
                !hit
            });
            if free {
                taken.push((at - half, at + half + Vec2::new(0.0, 15.0)));
                debug_text(self.canvas, self.sh, self.text, &n.name.to_string(), at, 12.0, Vec4::ONE, LAYER);
            }
        }
    }
}

/// Points around an ellipse, starting between two axes so that capsules can be pulled apart.
fn round(r: Vec2) -> Vec<Vec2> {
    (0..32).map(|i| Vec2::from_angle((i as f32 + 0.5) * TAU / 32.0) * r).collect()
}
fn corners(at: Vec2, size: Vec2) -> [Vec2; 4] {
    [at, at + Vec2::new(size.x, 0.0), at + size, at + Vec2::new(0.0, size.y)]
}
