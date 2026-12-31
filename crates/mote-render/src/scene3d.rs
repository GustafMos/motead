//! Reads the 3D part of the node tree: camera, environment, lights, and what to draw.

use crate::canvas::Tx;
use crate::meshes::{MaterialId, MeshId, Meshes, NodePart};
use crate::particles::{self, Emitter};
use crate::scene2d::Viewport;
use crate::Shared;
use mote_core::anim::active_camera3;
use mote_core::glam::camera::rh::proj::directx;
use mote_core::glam::{Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};
use mote_core::nodes::*;
use mote_core::resources::resource_def;
use mote_core::{NodeId, Value, World};
use mote_model::{to_linear, AnimState, Transparency};
use mote_text::{TextEngine, TextStyle};
use std::ops::Range;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Look from somewhere else than the scene's camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeCamera3D {
    /// Looks along -z.
    pub transform: Mat4,
    /// Vertical field of view in degrees, or the height of the view in metres.
    pub fov: f32,
    pub orthogonal: bool,
}

/// The camera, and with it everything else that is drawn, is placed relative to `origin`: a corner
/// of a coarse grid near it. Numbers stay small and exact however far away from the world's middle
/// the camera is, and near the middle `origin` is 0.
#[derive(Clone, Copy)]
pub struct Camera {
    pub origin: Vec3,
    pub view: Mat4,
    /// Depth runs from 1 at the near plane to 0 at the far plane, which keeps it precise.
    pub view_proj: Mat4,
    pub pos: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub near: f32,
    pub far: f32,
    pub orthogonal: bool,
    /// Half of the visible width and height at a distance of 1 m (or at any, when orthogonal).
    pub half: Vec2,
    /// Picture in the target: x, y, width, height.
    pub area: Vec4,
    /// Places with a radius that should stay in sight. Those without a radius don't count.
    pub reveal: [Vec4; REVEALS],
    /// How far each of them is open, 0 to 1.
    pub open: [f32; REVEALS],
    /// How much sunlight comes through what opens for them.
    pub reveal_light: f32,
}

pub const REVEALS: usize = 16;

impl Camera {
    pub fn find(w: &World, sh: &Shared, vp: &Viewport, over: Option<FreeCamera3D>) -> Option<Camera> {
        const GRID: f32 = 1024.0;
        let origin_of = |x: Mat4| {
            let o = (x.w_axis.truncate() / GRID).round() * GRID;
            if o.is_finite() { o } else { Vec3::ZERO }
        };
        let (x, origin, fov, orthogonal, near, far) = match over {
            Some(c) => (Mat4::from_translation(-origin_of(c.transform)) * c.transform, origin_of(c.transform), c.fov, c.orthogonal, 0.05, 4000.0),
            None => {
                let id = active_camera3(w)?;
                let n = w.node(id);
                let shake = sh.interp.aux(w, id).truncate();
                let ortho = n.str(Camera3D::projection) == "orthogonal";
                let origin = origin_of(sh.interp.global3(w, id));
                (sh.interp.global3_from(w, id, origin) * Mat4::from_translation(shake), origin, if ortho { n.f32(Camera3D::size) } else { n.f32(Camera3D::fov) }, ortho, n.f32(Camera3D::near), n.f32(Camera3D::far))
            }
        };
        let design = Vec2::new(w.settings.window.width as f32, w.settings.window.height as f32);
        // The field of view belongs to the design height; a taller window shows more.
        let v = if orthogonal { fov / 2.0 } else { (fov.to_radians() / 2.0).tan() } * vp.size.y / design.y;
        let mut camera = Camera::new(x, origin, Vec2::new(v * vp.size.x / vp.size.y, v), orthogonal, near, far.max(near * 1.01), (vp.offset, vp.size * vp.scale));
        if let Some(id) = active_camera3(w) {
            for ((to, open), place) in camera.reveal.iter_mut().zip(&mut camera.open).zip(w.node(id).v(Camera3D::reveal).as_list()) {
                *open = place.as_list().get(4).map_or(1.0, |n| n.as_f32().clamp(0.0, 1.0));
                // Four numbers are a vector or a list, however they were written.
                *to = match place {
                    Value::Vec4(v) => *v,
                    v => Vec4::from_array(std::array::from_fn(|i| v.as_list().get(i).map_or(0.0, |n| n.as_f32()))),
                } - origin.extend(0.0);
            }
            camera.reveal_light = w.node(id).f32(Camera3D::reveal_light).clamp(0.0, 1.0);
        }
        Some(camera)
    }

    pub(crate) fn new(x: Mat4, origin: Vec3, half: Vec2, orthogonal: bool, near: f32, far: f32, (at, size): (Vec2, Vec2)) -> Camera {
        let (_, r, pos) = x.to_scale_rotation_translation();
        let view = Mat4::from_rotation_translation(r, pos).inverse();
        let proj = if orthogonal { directx::orthographic(-half.x, half.x, -half.y, half.y, far, near) } else { directx::perspective(half.y.atan() * 2.0, half.x / half.y, far, near) };
        Camera { origin, view, view_proj: proj * view, pos, right: r * Vec3::X, up: r * Vec3::Y, forward: r * Vec3::NEG_Z, near, far, orthogonal, half, area: Vec4::new(at.x, at.y, size.x, size.y), reveal: [Vec4::ZERO; REVEALS], open: [1.0; REVEALS], reveal_light: 0.0 }
    }

    /// Place in the world.
    pub fn eye(&self) -> Vec3 {
        self.origin + self.pos
    }

    /// Target pixels and distance along the view of a point in the world; `None` behind the camera.
    pub fn project(&self, p: Vec3) -> Option<(Vec2, f32)> {
        let p = p - self.origin;
        let depth = (p - self.pos).dot(self.forward);
        if !self.orthogonal && depth < self.near {
            return None;
        }
        let c = self.view_proj * p.extend(1.0);
        let ndc = c.xy() / c.w;
        Some((self.area.xy() + (ndc * Vec2::new(0.5, -0.5) + 0.5) * self.area.zw(), depth))
    }

    /// Start and direction of what a target pixel looks along.
    pub fn ray(&self, p: Vec2) -> (Vec3, Vec3) {
        let ndc = ((p - self.area.xy()) / self.area.zw() - 0.5) * Vec2::new(2.0, -2.0);
        let aside = self.right * (ndc.x * self.half.x) + self.up * (ndc.y * self.half.y);
        if self.orthogonal { (self.eye() + aside, self.forward) } else { (self.eye(), (self.forward + aside).normalize()) }
    }

    /// Point in the world at a target pixel and a value of the depth buffer.
    pub fn place(&self, p: Vec2, depth: f32) -> Vec3 {
        let ndc = ((p - self.area.xy()) / self.area.zw() - 0.5) * Vec2::new(2.0, -2.0);
        self.origin + self.view_proj.inverse().project_point3(ndc.extend(depth))
    }

    /// Metres by which something may be off when it may be off by so many target pixels. The direction does not
    /// matter, so looking around changes nothing.
    pub fn allows(&self, center: Vec3, radius: f32, pixels: f32) -> f32 {
        let d = if self.orthogonal { 1.0 } else { (center.distance(self.pos) - radius).max(self.near) };
        pixels * 2.0 * self.half.y * d / self.area.w
    }

    /// Target pixels per metre at a point.
    pub fn pixels_per_metre(&self, p: Vec3) -> f32 {
        let d = if self.orthogonal { 1.0 } else { (p - self.pos).dot(self.forward).max(self.near) };
        self.area.w / (2.0 * self.half.y * d)
    }

    /// Eight corners between two distances: near then far, each counted by x then y.
    pub fn corners(&self, near: f32, far: f32) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            let d = if i < 4 { near } else { far };
            let s = if self.orthogonal { 1.0 } else { d };
            let (x, y) = (if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 });
            self.pos + self.forward * d + self.right * (x * self.half.x * s) + self.up * (y * self.half.y * s)
        })
    }
}

/// Planes of a view volume, pointing inwards.
pub struct Frustum([Vec4; 6]);

impl Frustum {
    pub fn new(m: Mat4) -> Frustum {
        let r = |i| m.row(i);
        let planes = [r(3) + r(0), r(3) - r(0), r(3) + r(1), r(3) - r(1), r(2), r(3) - r(2)];
        Frustum(planes.map(|p| p / p.xyz().length().max(1e-12)))
    }
    pub fn sees(&self, center: Vec3, radius: f32) -> bool {
        self.0.iter().all(|p| p.xyz().dot(center) + p.w >= -radius)
    }
}

/// A checked `environment` resource with linear colors.
#[derive(Clone, Debug, PartialEq)]
pub struct Env {
    /// 0 color, 1 gradient, 2 physical.
    pub sky: u32,
    pub color: Vec3,
    pub top: Vec3,
    pub horizon: Vec3,
    pub ground: Vec3,
    /// Clouds, sun and stars that are seen in the sky.
    pub sky_shows: Vec3,
    /// How much fog takes the color of the sky; above 1 what is shown instead of light: 2 colors, 3 normals.
    pub fog_sky: f32,
    /// Even light from everywhere, instead of the sky's.
    pub ambient: Option<Vec3>,
    pub ambient_energy: f32,
    pub fog_color: Vec3,
    pub fog_density: f32,
    pub fog_height: f32,
    pub fog_height_density: f32,
    /// 0 none, 1 reinhard, 2 aces, 3 agx.
    pub tonemap: u32,
    pub exposure: f32,
    pub bloom: f32,
    pub bloom_threshold: f32,
    pub vignette: f32,
    pub ssao: f32,
    /// `Detail::land` of the renderer.
    pub land: f32,
    /// `Detail::coarse` of the renderer.
    pub coarse: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub shadow_tint: Vec3,
    pub light_tint: Vec3,
    pub sharpness: f32,
    pub grain: f32,
    /// Metres per second along x and z.
    pub wind: Vec2,
    pub clouds: f32,
    pub wetness: f32,
}

impl Env {
    /// The scene's `WorldEnvironment`, or a neutral one in the project's clear color.
    pub fn find(w: &World, sh: &mut Shared) -> (Env, bool) {
        let node = w.of_type(WorldEnvironment::ID).into_iter().next();
        let v = node.map(|id| {
            w.resource(id, WorldEnvironment::environment).unwrap_or_else(|e| {
                sh.error(id, e);
                Value::Nil
            })
        });
        let def = resource_def("environment").expect("declared");
        let value = v.clone().unwrap_or_default();
        let f = |n: &str| def.field(&value, n);
        let num = |n: &str| f(n).as_f32();
        let color = |n: &str| to_linear(f(n).as_vec4()).truncate();
        // As bright as before, only colored.
        let tint = |n: &str| { let c = f(n).as_vec4().truncate(); c / c.dot(Vec3::new(0.2126, 0.7152, 0.0722)).max(0.01) };
        let mut option = |n: &str, names: &[&str]| {
            let s = f(n);
            names.iter().position(|x| *x == s.as_str()).unwrap_or_else(|| {
                sh.error(node.unwrap_or_default(), format!("environment: {n} must be one of {}, got \"{}\"", names.join(", "), s.as_str()));
                1
            }) as u32
        };
        let fog = f("fog_enabled").as_bool();
        let ambient = color("ambient_color");
        let mut e = Env {
            sky: option("background", &["color", "gradient", "physical"]),
            tonemap: option("tonemap", &["none", "reinhard", "aces", "agx"]),
            color: color("background_color"),
            top: color("sky_top"),
            horizon: color("sky_horizon"),
            ground: color("ground_color"),
            fog_sky: match option("show", &["light", "color", "normals"]) { 0 => num("fog_sky").clamp(0.0, 1.0), k => k as f32 + 1.0 },
            sky_shows: Vec3::new(num("sky_clouds"), num("sky_sun"), num("sky_stars")).clamp(Vec3::ZERO, Vec3::ONE),
            ambient: (ambient != Vec3::ZERO).then_some(ambient),
            ambient_energy: num("ambient_energy"),
            fog_color: color("fog_color"),
            fog_density: if fog { num("fog_density").max(0.0) } else { 0.0 },
            fog_height: num("fog_height"),
            fog_height_density: if fog { num("fog_height_density").max(0.0) } else { 0.0 },
            exposure: num("exposure").max(0.0),
            bloom: num("bloom_intensity").max(0.0),
            bloom_threshold: num("bloom_threshold").max(0.0),
            vignette: num("vignette").clamp(0.0, 1.0),
            ssao: num("ssao_intensity").clamp(0.0, 1.0),
            land: 1.0,
            coarse: 1.0,
            contrast: num("contrast").max(0.0),
            saturation: num("saturation").max(0.0),
            shadow_tint: tint("shadow_tint"),
            light_tint: tint("light_tint"),
            sharpness: num("sharpness").clamp(0.0, 1.0),
            grain: num("grain").clamp(0.0, 1.0),
            wind: { let (sin, cos) = num("wind_direction").to_radians().sin_cos(); Vec2::new(sin, -cos) * num("wind_speed").max(0.0) },
            clouds: num("cloud_shadows").clamp(0.0, 1.0),
            wetness: num("wetness").clamp(0.0, 1.0),
        };
        if v.is_none() {
            e.sky = 0;
            e.color = to_linear(clear_color(w)).truncate();
            e.ambient = Some(Vec3::new(0.62, 0.66, 0.74));
        }
        (e, v.is_some())
    }

    /// Light value that the tone curve turns into this color. Sky, fog and background are given
    /// as they should look on screen.
    pub fn untonemap(&self, want: Vec3) -> Vec3 {
        if self.tonemap == 0 {
            return want;
        }
        let want = want.clamp(Vec3::splat(1e-4), Vec3::splat(0.96));
        let mut x = want;
        for _ in 0..40 {
            x *= (want / tonemap(x, self.tonemap).max(Vec3::splat(1e-5))).clamp(Vec3::splat(0.25), Vec3::splat(4.0));
        }
        x.min(Vec3::splat(12.0))
    }
}

pub fn clear_color(w: &World) -> Vec4 {
    mote_core::value::parse_color(&w.settings.render.clear_color).unwrap_or(Vec4::new(0.3, 0.3, 0.3, 1.0))
}

/// The curves of post.wgsl.
fn tonemap(c: Vec3, kind: u32) -> Vec3 {
    match kind {
        1 => c * (1.0 + c / 16.0) / (1.0 + c),
        2 => {
            let x = c * 0.8;
            x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14)
        }
        3 => {
            use mote_core::glam::Mat3;
            let into = Mat3::from_cols_array(&[0.842_479, 0.042_328_242, 0.042_375_655, 0.078_433_6, 0.878_468_64, 0.078_433_6, 0.079_223_745, 0.079_166_13, 0.879_143]);
            let out = Mat3::from_cols_array(&[1.196_879, -0.052_896_85, -0.052_971_635, -0.098_020_88, 1.151_903_1, -0.098_043_45, -0.099_029_744, -0.098_961_18, 1.151_073_7]);
            let v = (into * c).max(Vec3::splat(1e-10)).to_array().map(|x| ((x.log2() + 12.47393) / 16.5).clamp(0.0, 1.0));
            let x = Vec3::from(v.map(|v| { let (v2, v4) = (v * v, v * v * v * v); 15.5 * v4 * v2 - 40.14 * v4 * v + 31.96 * v4 - 6.868 * v2 * v + 0.4298 * v2 + 0.1191 * v - 0.00232 }));
            let l = x.dot(Vec3::new(0.2126, 0.7152, 0.0722));
            let look = Vec3::splat(l).lerp(Vec3::from(x.max(Vec3::ZERO).to_array().map(|x| x.powf(1.15))), 1.2);
            to_linear((out * look).clamp(Vec3::ZERO, Vec3::ONE).extend(1.0)).truncate()
        }
        _ => c,
    }
}

pub struct Sun {
    /// Towards the light.
    pub dir: Vec3,
    pub color: Vec3,
    pub shadow: Option<f32>,
}

pub struct Lamp {
    pub pos: Vec3,
    pub range: f32,
    /// Nearer than this nothing gets brighter.
    pub size: f32,
    pub color: Vec3,
    /// Direction, outer and inner half angle of a spot light.
    pub spot: Option<(Vec3, f32, f32)>,
    pub shadow: bool,
    /// Its shadow maps are kept, see `Light3D.shadow_kept`.
    pub kept: bool,
    pub id: NodeId,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshInst {
    /// Rows of the model matrix.
    pub m: [[f32; 4]; 3],
    pub albedo: [f32; 4],
    /// Emission and metallic.
    pub emission: [f32; 4],
    pub more: [f32; 4],
    /// Pick id, first joint texel.
    pub ids: [u32; 4],
}

pub struct Draw {
    pub inst: MeshInst,
    /// Neighbours drawn together instead of `inst`.
    pub many: Option<Flock>,
    pub mesh: MeshId,
    pub material: MaterialId,
    pub center: Vec3,
    pub radius: f32,
    pub skinned: bool,
    pub mirrored: bool,
    pub casts: bool,
    /// Only there for the shadows of lamps.
    pub unseen: bool,
    /// Belongs to the land, which never moves.
    pub fixed: bool,
    pub depth: f32,
    /// Which indices of the mesh.
    pub part: Range<u32>,
    /// The chunk that `part` belongs to and the size of the largest copy, to choose a shape for each shadow map.
    pub chunk: u32,
    pub scale: f32,
    /// Metres by which the shape may be off.
    pub off: f32,
}

/// Some of the ready instances of a `MultiMeshInstance3D`.
#[derive(Clone)]
pub struct Flock {
    pub insts: Rc<[MeshInst]>,
    pub range: Range<usize>,
}

/// What a `MultiMeshInstance3D` draws, kept until it changes. Reading thousands of places from the
/// node again for each picture would take longer than everything else.
pub struct Batch {
    key: (Mat4, Value, Value),
    parts: Rc<Vec<NodePart>>,
    flocks: Vec<BatchFlock>,
}

/// Pieces of a `Debris3D`. Once all lie still they are kept as they are.
pub struct Heap {
    rev: u64,
    x: Mat4,
    epoch: usize,
    /// For each part of the mesh.
    insts: Vec<Rc<[MeshInst]>>,
    center: Vec3,
    radius: f32,
    scale: f32,
    count: usize,
}

struct BatchFlock {
    flock: Flock,
    part: usize,
    chunk: usize,
    center: Vec3,
    radius: f32,
    /// Size of the largest instance.
    scale: f32,
    mirrored: bool,
}

/// The same list, without looking into it.
fn unchanged(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::List(a), Value::List(b)) => Arc::ptr_eq(a, b),
        (a, b) => a == b,
    }
}

fn largest_axis(x: &Mat4) -> f32 {
    x.x_axis.length().max(x.y_axis.length()).max(x.z_axis.length())
}

impl Batch {
    /// `apart`: every instance by itself, for things that are sorted by distance.
    fn new(x: Mat4, places: &Value, colors: &Value, parts: Rc<Vec<NodePart>>, apart: impl Fn(&NodePart) -> bool) -> Batch {
        let tints = colors.as_list();
        let mut all: Vec<(Mat4, Vec4)> = places.as_list().iter().enumerate().map(|(i, v)| (x * mote_model::instance_transform(v), to_linear(mote_model::color_or_white(tints.get(i))))).collect();
        all.sort_by_key(|(m, _)| m.determinant() < 0.0);
        let turned = all.partition_point(|(m, _)| m.determinant() >= 0.0);
        let mut groups = vec![];
        for (r, mirrored) in [(0..turned, false), (turned..all.len(), true)] {
            gather(&mut all, r, &mut |r| groups.push((r, mirrored)));
        }
        let mut flocks = vec![];
        for (part, p) in parts.iter().enumerate() {
            let insts: Rc<[MeshInst]> = all.iter().map(|(m, tint)| MeshInst { m: rows(*m), albedo: (p.albedo * *tint).into(), emission: p.emission.extend(p.metallic).into(), more: [p.roughness, 0.0, 0.0, 0.0], ids: [0; 4] }).collect();
            for (r, mirrored) in &groups {
                let singles: Vec<_> = if apart(p) { r.clone().map(|i| i..i + 1).collect() } else { vec![r.clone()] };
                for r in singles {
                    for (chunk, c) in p.chunks.iter().enumerate() {
                        let balls = || all[r.clone()].iter().map(|(m, _)| (m.transform_point3(c.center), c.radius * largest_axis(m)));
                        let (lo, hi) = balls().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), (at, _)| (lo.min(at), hi.max(at)));
                        let center = (lo + hi) / 2.0;
                        flocks.push(BatchFlock {
                            flock: Flock { insts: insts.clone(), range: r.clone() },
                            part,
                            chunk,
                            center,
                            radius: balls().map(|(at, radius)| at.distance(center) + radius).fold(0.0, f32::max),
                            scale: all[r.clone()].iter().map(|(m, _)| largest_axis(m)).fold(0.0, f32::max),
                            mirrored: *mirrored,
                        });
                    }
                }
            }
        }
        Batch { key: (x, places.clone(), colors.clone()), parts, flocks }
    }
}

/// Sort into groups of neighbours: small enough to leave out what is not in view, large enough to
/// be few.
fn gather(all: &mut [(Mat4, Vec4)], r: Range<usize>, out: &mut impl FnMut(Range<usize>)) {
    const MOST: usize = 128;
    const WIDEST: f32 = 24.0;
    if r.is_empty() {
        return;
    }
    let (lo, hi) = all[r.clone()].iter().map(|(m, _)| m.w_axis.truncate()).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
    let size = hi - lo;
    if r.len() == 1 || r.len() <= MOST && size.max_element() <= WIDEST || !(size.max_element() > 0.0) {
        return out(r);
    }
    let axis = size.max_position();
    let middle = r.len() / 2;
    all[r.clone()].select_nth_unstable_by(middle, |a, b| a.0.w_axis[axis].total_cmp(&b.0.w_axis[axis]));
    gather(all, r.start..r.start + middle, out);
    gather(all, r.start + middle..r.end, out);
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SpriteInst {
    pub center: [f32; 4],
    pub right: [f32; 4],
    pub up: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub info: [u32; 4],
}
pub mod sprite_flag {
    pub const DOT: u32 = 1;
    pub const LIT: u32 = 2;
    pub const ADD: u32 = 4;
    /// Lit as a part of a cloud; fades where it meets something solid.
    pub const CLOUD: u32 = 8;
    pub const SOFT: u32 = 16;
}

pub struct SpriteDraw {
    pub insts: Vec<SpriteInst>,
    pub tex: Tx,
    pub depth: f32,
    pub depth_test: bool,
    pub casts: bool,
    pub center: Vec3,
    pub radius: f32,
}

pub struct Scene3d {
    pub cam: Camera,
    pub env: Env,
    pub time: f32,
    pub suns: Vec<Sun>,
    pub lamps: Vec<Lamp>,
    pub draws: Vec<Draw>,
    /// What hides everything behind it.
    pub solids: Vec<crate::covers::Solid>,
    pub sprites: Vec<SpriteDraw>,
    /// Three rows per joint.
    pub joints: Vec<[f32; 4]>,
    pub shroud: Option<Shroud>,
    /// Something after the picture reads its depths, where that is possible.
    pub depth_too: bool,
}

/// Fog of war, see `Shroud3D`.
pub struct Shroud {
    pub map: mote_core::draw::Shrouded,
    pub strength: f32,
    /// As it should look on the screen.
    pub unknown: Vec3,
    pub seen_light: f32,
    pub seen_saturation: f32,
    /// Color and strength of the light in a memory.
    pub memory: Vec3,
    pub memory_saturation: f32,
    pub fray: f32,
    pub lights: f32,
    /// Height of the node.
    pub high: f32,
}
impl Shroud {
    fn find(w: &World) -> Option<Shroud> {
        let id = w.of_type(Shroud3D::ID).into_iter().next()?;
        let n = w.node(id);
        let (strength, color) = (n.f32(Shroud3D::strength).clamp(0.0, 1.0), |p| to_linear(n.v(p).as_vec4()).truncate());
        if strength <= 0.0 {
            return None;
        }
        Some(Shroud {
            map: w.shrouded(id)?,
            strength,
            unknown: color(Shroud3D::unknown_color),
            seen_light: n.f32(Shroud3D::seen_light),
            seen_saturation: n.f32(Shroud3D::seen_saturation),
            memory: color(Shroud3D::memory_color) * n.f32(Shroud3D::memory_light),
            memory_saturation: n.f32(Shroud3D::memory_saturation),
            fray: n.f32(Shroud3D::fray),
            lights: n.f32(Shroud3D::lights).clamp(0.0, 1.0),
            high: n.v(Node3D::position).as_vec3().y,
        })
    }
}

pub fn rows(m: Mat4) -> [[f32; 4]; 3] {
    [m.row(0).into(), m.row(1).into(), m.row(2).into()]
}

pub(crate) struct Walk<'a> {
    pub w: &'a World,
    pub sh: &'a mut Shared,
    pub meshes: &'a mut Meshes,
    text: &'a mut TextEngine,
    pub s: Scene3d,
    /// Where the bones of attachments are in this picture, which may lie between two ticks.
    bones: HashMap<NodeId, Mat4>,
}

pub fn collect(w: &World, sh: &mut Shared, meshes: &mut Meshes, text: &mut TextEngine, cam: Camera, env: Env, time: f64) -> Scene3d {
    let s = Scene3d { cam, env, time: time as f32, suns: vec![], lamps: vec![], draws: vec![], solids: vec![], sprites: vec![], joints: vec![], shroud: Shroud::find(w), depth_too: false };
    sh.crowds.begin(w, sh.interp.alpha);
    let mut walk = Walk { w, sh, meshes, text, s, bones: Default::default() };
    walk.visit(w.root, Mat4::from_translation(-cam.origin), time);
    let mut s = walk.s;
    // The first sun has the shadows.
    s.suns.sort_by_key(|x| x.shadow.is_none());
    s.suns.truncate(4);
    s
}

impl Walk<'_> {
    fn visit(&mut self, id: NodeId, parent: Mat4, time: f64) {
        let n = self.w.node(id);
        let mut x = Mat4::from_translation(-self.s.cam.origin);
        if n.is(Node3D::ID) {
            if !n.bool(Node3D::visible) {
                return;
            }
            x = self.bones.remove(&id).unwrap_or_else(|| self.sh.interp.under(self.w, id, &parent));
            self.node(id, x, time);
        } else if n.is(CanvasLayer::ID) && !n.bool(CanvasLayer::visible) || n.is(Node2D::ID) && !n.bool(Node2D::visible) {
            return;
        }
        for c in &n.children {
            self.visit(*c, x, time);
        }
    }

    fn node(&mut self, id: NodeId, x: Mat4, time: f64) {
        let n = self.w.node(id);
        if n.is(Light3D::ID) {
            let color = to_linear(n.v(Light3D::light_color).as_vec4()).truncate() * n.f32(Light3D::light_energy);
            let shadow = n.bool(Light3D::shadow_enabled);
            let back = x.z_axis.truncate().normalize_or(Vec3::Y);
            if color == Vec3::ZERO {
                return;
            }
            if n.is(DirectionalLight3D::ID) {
                self.s.suns.push(Sun { dir: back, color, shadow: shadow.then(|| n.f32(DirectionalLight3D::shadow_max_distance).max(1.0)) });
                return;
            }
            let pos = x.w_axis.truncate();
            let (range, spot) = if n.is(SpotLight3D::ID) {
                let outer = n.f32(SpotLight3D::spot_angle).to_radians();
                (n.f32(SpotLight3D::spot_range), Some((-back, outer, outer * (1.0 - n.f32(SpotLight3D::spot_softness)).min(0.99))))
            } else if n.is(OmniLight3D::ID) {
                (n.f32(OmniLight3D::omni_range), None)
            } else {
                return;
            };
            if Frustum::new(self.s.cam.view_proj).sees(pos, range) {
                self.s.lamps.push(Lamp { pos, range, size: n.f32(Light3D::light_size).max(0.01), color, spot, shadow, kept: n.bool(Light3D::shadow_kept), id });
            }
            return;
        }
        if !n.is(GeometryInstance3D::ID) {
            return;
        }
        let far = n.f32(GeometryInstance3D::visibility_range_end);
        // What was once is only seen in memories.
        if self.era(id) == 2 && self.s.shroud.is_none() {
            return;
        }
        if far > 0.0 && x.w_axis.truncate().distance(self.s.cam.pos) > far {
            return;
        }
        if n.is(CrowdInstance3D::ID) {
            self.crowd(id, x, time);
        } else if n.is(Debris3D::ID) {
            self.debris(id, x, time);
        } else if n.is(MeshInstance3D::ID) {
            let parts = self.meshes.of_node(self.w, self.sh, id);
            if n.is(MultiMeshInstance3D::ID) {
                self.many(id, parts, x);
            } else {
                self.push(id, &parts, x, Vec4::ONE);
            }
        } else if n.is(LandMesh3D::ID) {
            let material = Meshes::own_material(self.w, self.sh, id).unwrap_or_default();
            // The same few meshes may stand in thousands of places.
            let mut parts: HashMap<MeshId, [crate::meshes::NodePart; 1]> = HashMap::new();
            let view = Frustum::new(self.s.cam.view_proj);
            // Shadows of what stands just outside still fall into the picture.
            const SHADOW: f32 = 60.0;
            for m in self.w.made(id, self.s.cam.eye(), self.s.env.land) {
                let Ok(mesh) = m.mesh.downcast::<mote_model::Mesh>() else { continue };
                let at = x * Mat4::from_scale_rotation_translation(Vec3::splat(m.at.scale), mote_core::glam::Quat::from_rotation_y(m.at.yaw), m.at.position);
                let radius = mesh.min.distance(mesh.max) / 2.0 * m.at.scale;
                if m.era == 2 && self.s.shroud.is_none() {
                    continue;
                }
                if let Some([low, high]) = m.solid {
                    self.s.solids.push(crate::covers::Solid { m: at, low, high });
                }
                if !view.sees(at.transform_point3((mesh.min + mesh.max) / 2.0), radius + SHADOW) {
                    continue;
                }
                let part = parts.entry(mesh.id).or_insert_with(|| [self.meshes.made(self.w, self.sh, id, &mesh, &material)]).clone();
                let first = self.s.draws.len();
                self.push(id, &part, at, to_linear(m.at.color));
                for d in &mut self.s.draws[first..] {
                    d.inst.more[1..].copy_from_slice(&m.at.custom[..3]);
                    d.inst.ids[2] = m.at.custom[3].to_bits();
                    if m.era != 0 {
                        d.inst.ids[3] = m.era;
                    }
                    d.casts &= m.era != 2;
                    d.fixed = true;
                }
            }
        } else if n.is(Model3D::ID) {
            self.model(id, x);
        } else {
            self.flat(id, x, time);
        }
    }

    fn many(&mut self, id: NodeId, parts: Rc<Vec<NodePart>>, x: Mat4) {
        let n = self.w.node(id);
        let (places, colors) = (n.v(MultiMeshInstance3D::instances), n.v(MultiMeshInstance3D::instance_colors));
        let kept = self.meshes.batches.get(&id).filter(|b| b.key.0 == x && unchanged(&b.key.1, places) && unchanged(&b.key.2, colors) && Rc::ptr_eq(&b.parts, &parts)).cloned();
        let batch = kept.unwrap_or_else(|| {
            let meshes = &*self.meshes;
            let b = Rc::new(Batch::new(x, places, colors, parts, |p| matches!(meshes.material(p.material).transparency, Transparency::Blend | Transparency::Add)));
            self.meshes.batches.insert(id, b.clone());
            b
        });
        let (casts, unseen) = (n.bool(GeometryInstance3D::cast_shadow) && self.era(id) != 2, n.bool(GeometryInstance3D::lamp_shadow_only));
        let off = self.allowed_error(id);
        let pick = self.sh.pick_id(id);
        let cam = self.s.cam;
        let allowed = |center, radius| cam.allows(center, radius, off);
        for f in &batch.flocks {
            let p = &batch.parts[f.part];
            let mut inst = f.flock.insts[f.flock.range.start];
            inst.ids[0] = pick;
            inst.ids[3] = self.era(id);
            self.s.draws.push(Draw {
                inst,
                many: (f.flock.range.len() > 1).then(|| f.flock.clone()),
                mesh: p.mesh,
                material: p.material,
                center: f.center,
                radius: f.radius,
                skinned: false,
                mirrored: f.mirrored,
                casts,
                unseen,
                fixed: false,
                depth: (f.center - self.s.cam.pos).dot(self.s.cam.forward),
                part: p.chunks[f.chunk].simplest(allowed(f.center, f.radius) / f.scale), chunk: f.chunk as u32, scale: f.scale, off: allowed(f.center, f.radius),
            });
        }
    }

    fn debris(&mut self, id: NodeId, x: Mat4, time: f64) {
        use Debris3D as D;
        let n = self.w.node(id);
        let (age, life) = (time - n.f64(D::start_time), n.f64(D::lifetime));
        if age < 0.0 || life > 0.0 && age >= life {
            return;
        }
        let parts = self.meshes.of_node(self.w, self.sh, id);
        let kept = self.meshes.settled.get(&id).filter(|k| k.rev == n.rev && k.x == x && k.epoch == Rc::as_ptr(&parts) as usize && life <= 0.0).cloned();
        let heap = kept.unwrap_or_else(|| {
            let (lo, hi) = parts.iter().flat_map(|p| p.chunks.iter()).fold((Vec3::MAX, Vec3::MIN), |(l, h), c| (l.min(c.low), h.max(c.high)));
            let e = particles::Throw {
                amount: n.i64(D::amount).clamp(1, 5000) as u32, seed: if n.i64(D::seed) == 0 { id.0 } else { n.i64(D::seed) as u64 } ^ (n.i64(D::restart_count) as u64) << 40,
                extents: n.vec3(D::emission_extents), direction: n.vec3(D::direction), spread: n.f32(D::spread).to_radians(), outward: n.f32(D::outward), velocity: n.vec2(D::initial_velocity),
                delay: n.f32(D::delay), gravity: n.f32(D::gravity).max(0.1), spin: n.vec2(D::angular_velocity), scale: n.vec2(D::piece_scale), unevenness: n.f32(D::unevenness), bounce: n.f32(D::bounce),
                floor: n.vec3(D::floor_normal), height: n.f32(D::start_height), thick: if lo.x <= hi.x { (hi - lo).min_element() / 2.0 } else { 0.0 },
            };
            let colors: Vec<Vec4> = n.v(D::colors).as_list().iter().map(|c| to_linear(mote_model::color_or_white(Some(c)))).collect();
            let mut still = true;
            let shrunk = if life > 0.0 { ((life - age) as f32).clamp(0.0, 1.0) } else { 1.0 };
            let all: Vec<(Mat4, Vec4)> = (0..e.amount).filter_map(|i| {
                let Some((m, luck, rests)) = particles::piece(&e, i, age as f32) else { still = false; return None };
                still &= rests;
                let color = if colors.is_empty() { Vec4::ONE } else { colors[((luck * colors.len() as f32) as usize).min(colors.len() - 1)] };
                Some((x * m * Mat4::from_scale(Vec3::splat(shrunk)), color))
            }).collect();
            let radius = parts.iter().flat_map(|p| p.chunks.iter()).map(|c| c.center.length() + c.radius).fold(0.0, f32::max);
            let (low, high) = all.iter().map(|(m, _)| m.w_axis.truncate()).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
            let scale = all.iter().map(|(m, _)| largest_axis(m)).fold(0.0, f32::max);
            let insts = parts.iter().map(|p| all.iter().map(|(m, tint)| MeshInst { m: rows(*m), albedo: (p.albedo * *tint).into(), emission: p.emission.extend(p.metallic).into(), more: [p.roughness, 0.0, 0.0, 0.0], ids: [0; 4] }).collect()).collect();
            let heap = Rc::new(Heap { rev: n.rev, x, epoch: Rc::as_ptr(&parts) as usize, insts, center: if all.is_empty() { Vec3::ZERO } else { (low + high) / 2.0 }, radius: low.distance(high) / 2.0 + radius * scale, scale, count: all.len() });
            if still {
                self.meshes.settled.insert(id, heap.clone());
            } else {
                self.meshes.settled.remove(&id);
            }
            heap
        });
        if heap.count == 0 {
            return;
        }
        let (casts, off, pick) = (n.bool(GeometryInstance3D::cast_shadow), self.allowed_error(id), self.sh.pick_id(id));
        let metres = self.s.cam.allows(heap.center, heap.radius, off);
        for (p, insts) in parts.iter().zip(&heap.insts) {
            let mut inst = insts[0];
            inst.ids[0] = pick;
            inst.ids[3] = self.era(id);
            for (i, c) in p.chunks.iter().enumerate() {
                self.s.draws.push(Draw {
                    inst, many: (heap.count > 1).then(|| Flock { insts: insts.clone(), range: 0..heap.count }), mesh: p.mesh, material: p.material, center: heap.center, radius: heap.radius, skinned: false, mirrored: false, casts, unseen: false, fixed: false,
                    depth: (heap.center - self.s.cam.pos).dot(self.s.cam.forward), part: c.simplest(metres / heap.scale), chunk: i as u32, scale: heap.scale, off: metres,
                });
            }
        }
    }

    /// `GeometryInstance3D.era` as the shader wants it.
    fn era(&self, id: NodeId) -> u32 {
        match self.w.node(id).str(GeometryInstance3D::era) { "now" => 1, "once" => 2, _ => 0 }
    }

    /// Pixels by which a simpler version of a node's mesh may be off.
    fn allowed_error(&self, id: NodeId) -> f32 {
        let bias = self.w.node(id).f32(GeometryInstance3D::lod_bias);
        if bias > 0.0 { self.w.settings.render.model_error * self.s.env.coarse / bias } else { 0.0 }
    }

    fn push(&mut self, id: NodeId, parts: &[crate::meshes::NodePart], x: Mat4, tint: Vec4) {
        let casts = self.w.node(id).bool(GeometryInstance3D::cast_shadow) && self.era(id) != 2;
        let unseen = self.w.node(id).bool(GeometryInstance3D::lamp_shadow_only);
        let off = self.allowed_error(id);
        let (pick, era) = (self.sh.pick_id(id), self.era(id));
        let mirrored = x.determinant() < 0.0;
        let scale = largest_axis(&x);
        for (p, i, c) in parts.iter().flat_map(|p| p.chunks.iter().enumerate().map(move |(i, c)| (p, i, c))) {
            let center = x.transform_point3(c.center);
            let metres = self.s.cam.allows(center, c.radius * scale, off);
            self.s.draws.push(Draw {
                inst: MeshInst { m: rows(x), albedo: (p.albedo * tint).into(), emission: p.emission.extend(p.metallic).into(), more: [p.roughness, 0.0, 0.0, 0.0], ids: [pick, 0, 0, era] },
                many: None,
                mesh: p.mesh,
                material: p.material,
                center,
                radius: c.radius * scale,
                skinned: false,
                mirrored,
                casts,
                unseen,
                fixed: false,
                depth: (center - self.s.cam.pos).dot(self.s.cam.forward),
                part: c.simplest(metres / scale), chunk: i as u32, scale, off: metres,
            });
        }
    }

    fn model(&mut self, id: NodeId, x: Mat4) {
        let n = self.w.node(id);
        if n.str(Model3D::model).is_empty() {
            return;
        }
        let Some((model, parts)) = self.meshes.of_model(self.w, self.sh, id, Model3D::model) else { return };
        let aux = self.sh.interp.aux(self.w, id);
        let state = AnimState { time: aux.x, previous_time: aux.y, blend: aux.z, ..mote_model::anim_state(self.w, id) };
        let pose = model.pose(&state);
        let globals = model.globals(&pose);
        let none = Default::default();
        let face = if let Value::Map(m) = n.v(Model3D::face) { &**m } else { &none };
        for c in n.children.iter().filter(|c| self.w.node(**c).is(BoneAttachment3D::ID)) {
            if let Ok((bone, on)) = mote_model::bone_of(self.w, &model, *c) {
                self.bones.insert(*c, x * globals[bone] * on);
            }
        }
        let moved = !state.animation.is_empty() || state.blend < 1.0;
        // Animated limbs reach past the bounds of the rest pose.
        let (center, radius) = ((model.min + model.max) / 2.0, model.min.distance(model.max) / 2.0 * if moved { 1.6 } else { 1.0 });
        for node in &model.order {
            let m = &model.nodes[*node];
            let Some(mesh) = m.mesh else { continue };
            let joints = m.skin.map(|s| {
                let first = self.s.joints.len() as u32;
                self.s.joints.extend(model.joint_matrices(s, &globals).into_iter().flat_map(rows));
                first
            });
            let mut set = parts[mesh].to_vec();
            let mut weights = pose.weights[*node].clone();
            for (i, name) in model.meshes[mesh].shapes.iter().enumerate().filter(|_| !face.is_empty()) {
                if let (Some(w), Some(v)) = (weights.get_mut(i), face.get(name.as_str())) { *w += v.as_f64() as f32; }
            }
            let weights = &weights;
            if weights.iter().any(|w| *w != 0.0) {
                for (i, p) in set.iter_mut().enumerate() {
                    p.mesh = self.meshes.morphed(&self.sh.gpu, id, (*node, i), &model.meshes[mesh].parts[i].mesh, weights);
                    p.chunks = self.meshes.mesh(p.mesh).chunks.clone();
                }
            }
            let first = self.s.draws.len();
            // A skin already places its vertices in the model; the node's own transform is ignored then.
            self.push(id, &set, if joints.is_some() { x } else { x * globals[*node] }, Vec4::ONE);
            if let Some(j) = joints {
                let scale = x.x_axis.length().max(x.y_axis.length()).max(x.z_axis.length());
                let pieces = set.iter().flat_map(|p| p.chunks.iter().map(move |_| p.skinned));
                for (d, skinned) in self.s.draws[first..].iter_mut().zip(pieces) {
                    if skinned {
                        d.skinned = true;
                        d.inst.ids[1] = j;
                    }
                    d.center = x.transform_point3(center);
                    d.radius = radius * scale;
                }
            }
        }
    }

    /// Directions of width and height for something that may face the camera.
    fn facing(&self, x: Mat4, mode: &str) -> (Vec3, Vec3) {
        let (sx, sy) = (x.x_axis.truncate().length(), x.y_axis.truncate().length());
        let cam = &self.s.cam;
        match mode {
            "enabled" => (cam.right * sx, cam.up * sy),
            "y" => {
                let to = if cam.orthogonal { -cam.forward } else { cam.pos - x.w_axis.truncate() };
                (Vec3::Y.cross(to).normalize_or(cam.right) * sx, Vec3::Y * sy)
            }
            _ => (x.x_axis.truncate(), x.y_axis.truncate()),
        }
    }

    /// Sprite3D, Label3D and Particles3D.
    fn flat(&mut self, id: NodeId, x: Mat4, time: f64) {
        let n = self.w.node(id);
        let at = x.w_axis.truncate();
        let pick = self.sh.pick_id(id);
        // Of the material, only what makes sense for a picture: tint, glow and additive blending.
        let mat = match mote_model::node_material(self.w, id) {
            Ok(m) => m,
            Err(e) => {
                self.sh.error(id, e);
                None
            }
        };
        let tint = mat.as_ref().map_or(Vec4::ONE, |m| self.sh.srgb(m.albedo + m.emission.extend(0.0)));
        let add = mat.as_ref().is_some_and(|m| m.transparency == Transparency::Add);
        let linear = self.w.settings.render.texture_filter != "nearest";
        let depth = (at - self.s.cam.pos).dot(self.s.cam.forward);
        let casts = n.bool(GeometryInstance3D::cast_shadow);
        let base = if add { sprite_flag::ADD } else { 0 };
        if n.is(Sprite3D::ID) {
            use Sprite3D as S;
            if n.str(S::texture).is_empty() {
                return;
            }
            let tex = self.sh.texture(self.w, id, &n.str(S::texture).into(), false);
            let (cols, rows) = (n.i64(S::hframes).max(1), n.i64(S::vframes).max(1));
            let f = n.i64(S::frame).rem_euclid(cols * rows);
            let cell = Vec2::new(1.0 / cols as f32, 1.0 / rows as f32);
            let uv = Vec2::new((f % cols) as f32, (f / cols) as f32) * cell;
            let size = self.sh.textures.get(tex).size * cell * n.f32(S::pixel_size);
            let (r, u) = self.facing(x, n.str(S::billboard));
            let inst = SpriteInst {
                center: at.extend(0.0).into(), right: (r * size.x).extend(0.0).into(), up: (u * size.y).extend(0.0).into(), uv: [uv.x, uv.y, uv.x + cell.x, uv.y + cell.y],
                color: (n.v(S::modulate).as_vec4() * tint).into(), info: [base | if n.bool(S::shaded) { sprite_flag::LIT } else { 0 }, pick, 0, 0],
            };
            let radius = (r * size.x).length().max((u * size.y).length());
            self.s.sprites.push(SpriteDraw { insts: vec![inst], tex: Tx { id: tex, linear, repeat: false }, depth, depth_test: true, casts, center: at, radius });
        } else if n.is(Label3D::ID) {
            use Label3D as L;
            if depth < self.s.cam.near && !self.s.cam.orthogonal {
                return;
            }
            let style = TextStyle { size: n.f32(L::font_size), align: mote_text::Align::Center, ..Default::default() };
            let layout = self.text.layout(n.str(L::text), &style, None);
            let px = n.f32(L::pixel_size);
            let (r, u) = self.facing(x, n.str(L::billboard));
            // Rasterise near the size on screen, in steps, so that moving does not redraw glyphs.
            let want = self.s.cam.pixels_per_metre(at) * px * u.length();
            let scale = 2f32.powf((want.clamp(0.25, 6.0).log2() * 2.0).ceil() / 2.0);
            let outline = n.f32(L::outline_size);
            let passes = [(outline, n.v(L::outline_modulate).as_vec4()), (0.0, n.v(L::modulate).as_vec4())];
            for (width, color) in &passes[(outline <= 0.0) as usize..] {
                for q in self.text.glyphs(&layout, scale, *width, 0.0) {
                    let tex = Tx { id: self.sh.page(q.page, self.text), linear: true, repeat: false };
                    let c = (Vec2::new(q.rect.x + q.rect.z / 2.0, q.rect.y + q.rect.w / 2.0) - layout.size / 2.0) * px;
                    let color = if q.color_glyph { Vec4::new(1.0, 1.0, 1.0, color.w) } else { *color * tint };
                    let inst = SpriteInst { center: (at + r * c.x - u * c.y).extend(0.0).into(), right: (r * q.rect.z * px).extend(0.0).into(), up: (u * q.rect.w * px).extend(0.0).into(), uv: q.uv.into(), color: color.into(), info: [base, pick, 0, 0] };
                    let test = !n.bool(L::no_depth_test);
                    match self.s.sprites.last_mut() {
                        Some(d) if d.tex == tex && d.insts[0].info[1] == pick => d.insts.push(inst),
                        _ => self.s.sprites.push(SpriteDraw { insts: vec![inst], tex, depth, depth_test: test, casts: false, center: at, radius: layout.size.length() * px * r.length().max(u.length()) }),
                    }
                }
            }
        } else if n.is(Particles3D::ID) {
            use Particles3D as P;
            let textured = !n.str(P::texture).is_empty();
            let tex = if textured { self.sh.texture(self.w, id, &n.str(P::texture).into(), false) } else { crate::textures::WHITE };
            let seed = if n.i64(P::seed) == 0 { id.0 } else { n.i64(P::seed) as u64 };
            let e = Emitter {
                emitting: n.bool(P::emitting), amount: n.i64(P::amount), lifetime: n.f64(P::lifetime), lifetime_randomness: n.f32(P::lifetime_randomness), one_shot: n.bool(P::one_shot), explosiveness: n.f64(P::explosiveness),
                shape: n.str(P::emission_shape), extents: n.vec3(P::emission_extents), direction: n.vec3(P::direction), flat: false, spread: n.f32(P::spread).to_radians(), velocity: n.vec2(P::initial_velocity),
                gravity: n.vec3(P::gravity), damping: n.f32(P::damping), spin: n.vec2(P::angular_velocity), size: n.vec2(P::particle_size), scale_end: n.f32(P::scale_end), scale_curve: n.f32(P::scale_curve),
                outward: n.f32(P::outward), random_turn: n.bool(P::random_turn), floor: n.bool(P::collide_floor).then(|| (n.vec3(P::floor_normal), n.f32(P::bounce))),
                start: n.f64(P::start_time), seed: seed ^ (n.i64(P::restart_count) as u64) << 40,
            };
            let colors = particles::colors(n.v(P::colors));
            let additive = add || n.bool(P::additive);
            let soft = n.f32(P::softness);
            let flags = if additive { sprite_flag::ADD } else if n.bool(P::shaded) { sprite_flag::CLOUD } else { 0 } | if textured { 0 } else { sprite_flag::DOT } | if soft > 0.0 { sprite_flag::SOFT } else { 0 };
            let (cols, rows, animated, stretch) = (n.i64(P::hframes).max(1), n.i64(P::vframes).max(1), n.bool(P::animated), n.f32(P::stretch));
            let cam = self.s.cam;
            let empty = Default::default();
            let mut insts: Vec<(f32, SpriteInst)> = vec![];
            let (mut lo, mut hi) = (at, at);
            let view = n.v(P::clear_view).as_list();
            let clear: Vec<(Vec3, Vec3)> = view.chunks_exact(2).map(|b| (b[0].as_vec3() - cam.origin, b[1].as_vec3())).collect();
            particles::emit(&e, time, Some(self.sh.interp.emitters.get(&id).unwrap_or(&empty)), x, cam.origin, |p| {
                let sight = if cam.orthogonal { cam.forward * 1e4 } else { (p.position - cam.pos) * 1e4 };
                if clear.iter().any(|&(middle, half)| particles::meets(p.position, sight, middle, half)) {
                    return;
                }
                let s = p.size * p.scale;
                let (sin, cos) = p.turn.sin_cos();
                let (mut right, mut up) = ((cam.right * cos + cam.up * sin) * s, (cam.up * cos - cam.right * sin) * s);
                if stretch > 0.0 {
                    // As it looks from the camera: towards it there is nothing to stretch.
                    let seen = p.velocity - cam.forward * p.velocity.dot(cam.forward);
                    let along = seen.normalize_or(cam.up);
                    (right, up) = (along.cross(-cam.forward) * s, along * (s + seen.length() * stretch));
                }
                let reach = Vec3::splat(right.length().max(up.length()));
                (lo, hi) = (lo.min(p.position - reach), hi.max(p.position + reach));
                let color = particles::color_at(&colors, p.age) * tint;
                let frame = ((if animated { p.age } else { p.luck } * (cols * rows) as f32) as i64).min(cols * rows - 1);
                let (u, v, w, h) = ((frame % cols) as f32 / cols as f32, (frame / cols) as f32 / rows as f32, 1.0 / cols as f32, 1.0 / rows as f32);
                insts.push(((p.position - cam.pos).dot(cam.forward), SpriteInst { center: p.position.extend(0.0).into(), right: right.extend(0.0).into(), up: up.extend(0.0).into(), uv: [u, v, u + w, v + h], color: color.into(), info: [flags, pick, soft.to_bits(), 0] }));
            });
            if insts.is_empty() {
                return;
            }
            if !additive {
                insts.sort_by(|a, b| b.0.total_cmp(&a.0));
            }
            let center = (lo + hi) / 2.0;
            self.s.sprites.push(SpriteDraw { insts: insts.into_iter().map(|i| i.1).collect(), tex: Tx { id: tex, linear, repeat: false }, depth: (center - cam.pos).dot(cam.forward), depth_test: true, casts: false, center, radius: lo.distance(hi) / 2.0 });
        }
    }
}
