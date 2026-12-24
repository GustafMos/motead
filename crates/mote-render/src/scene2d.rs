//! Turns the 2D part of the node tree into canvas instances.

use crate::canvas::{flag, kind, Canvas, Inst, Style, Tx, NO_TEXTURE};
use crate::interp::affine_to_mat;
use crate::particles::{self, Emitter};
use crate::shader::{param_data, DEFAULT};
use crate::shadow2d::{self, Edge, Light, Shadow};
use crate::textures::TexId;
use crate::Shared;
use mote_core::anim::{active_camera2, points2};
use mote_core::glam::{Affine2, Mat2, Vec2, Vec3, Vec4, Vec4Swizzles};
use mote_core::nodes::*;
use mote_core::{NodeId, Value, World};
use mote_text::{TextEngine, TextStyle};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// How design pixels map to the target: the stretch mode at work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Target pixels per design pixel.
    pub scale: f32,
    /// Top left corner of the picture in the target; bars lie outside.
    pub offset: Vec2,
    /// Visible size in design pixels. Larger than the design in `expand` mode.
    pub size: Vec2,
}

impl Viewport {
    /// `density`: target pixels per pixel as web pages count them, for `min_scale`.
    pub fn new(window: &mote_core::settings::Window, width: u32, height: u32, density: f32) -> Viewport {
        let (design, target) = (Vec2::new(window.width as f32, window.height as f32), Vec2::new(width as f32, height as f32));
        let fit = (target / design).min_element();
        let (scale, size) = match window.stretch.as_str() {
            "expand" => {
                let k = fit.max(window.min_scale * density);
                (k, target / k)
            }
            "integer" if fit >= 1.0 => (fit.floor(), design),
            _ => (fit, design),
        };
        Viewport { scale, offset: ((target - size * scale) / 2.0).round(), size }
    }
    pub fn affine(&self) -> Affine2 {
        Affine2::from_scale_angle_translation(Vec2::splat(self.scale), 0.0, self.offset)
    }
    /// Window position to design pixels, as `InputEvent`s want them.
    pub fn to_design(&self, p: Vec2) -> Vec2 {
        (p - self.offset) / self.scale
    }
    /// The picture's place in the target: x, y, width, height.
    pub fn area(&self, width: u32, height: u32) -> [u32; 4] {
        let o = self.offset.max(Vec2::ZERO).as_uvec2();
        let s = (self.size * self.scale).round().as_uvec2();
        [o.x, o.y, s.x.min(width - o.x).max(1), s.y.min(height - o.y).max(1)]
    }
}

/// What children take over from their parent.
#[derive(Clone, Copy)]
struct Ctx {
    x: Affine2,
    modulate: Vec4,
    layer: i64,
    z: i32,
    lit: bool,
    /// Transform of the world or layer, where the chain of 2D parents starts.
    base: Affine2,
}

/// Tiles of a `TileMapLayer` in its own space, rebuilt when the node or tile set changes.
struct TileCache {
    rows: Value,
    cells: Value,
    set: Value,
    origin: Vec2,
    /// Tiles by block of 16 x 16 cells, with their bounds.
    chunks: Vec<(Vec4, Vec<Tile>)>,
    /// Outline of everything that blocks light.
    outline: Vec<(Vec2, Vec2)>,
    texture: TexId,
    epoch: u64,
}
struct Tile {
    rect: Vec4,
    uv: Vec4,
    color: Vec4,
    /// Frames, frames per second and width of one frame in uv, for animated tiles.
    frames: Option<(f32, f32, f32)>,
}

/// Triangulated `Polygon2D` and `Line2D`: corners and coverage.
type Tris = Rc<Vec<([Vec2; 3], [f32; 3], u32)>>;

#[derive(Default)]
pub struct Scene2d {
    tiles: HashMap<NodeId, TileCache>,
    shapes: HashMap<NodeId, (Value, [u32; 3], Tris)>,
}

/// Same list without comparing its elements.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::List(x), Value::List(y)) => Arc::ptr_eq(x, y),
        (Value::Map(x), Value::Map(y)) => Arc::ptr_eq(x, y),
        _ => a == b,
    }
}

/// 2D view for a camera: world to design pixels.
pub fn camera_view(w: &World, sh: &Shared, vp: &Viewport, over: Option<(Vec2, f32)>) -> Affine2 {
    let (center, zoom, rot) = match (over, active_camera2(w)) {
        (Some((c, z)), _) => (c, Vec2::splat(z), 0.0),
        (None, Some(id)) => {
            let n = w.node(id);
            let a = sh.interp.aux(w, id);
            let rot = if n.bool(Camera2D::rotating) { sh.interp.global2(w, id).to_scale_angle_translation().1 } else { 0.0 };
            (a.xy() + a.zw() + n.vec2(Camera2D::offset), n.vec2(Camera2D::zoom).max(Vec2::splat(1e-4)), rot)
        }
        (None, None) => return Affine2::IDENTITY,
    };
    let mut v = Affine2::from_translation(vp.size / 2.0) * Affine2::from_mat2(Mat2::from_diagonal(zoom) * Mat2::from_angle(-rot)) * Affine2::from_translation(-center);
    if w.settings.render.texture_filter == "nearest" && rot == 0.0 {
        // Pixel art shimmers unless the world sits on whole target pixels.
        v.translation = (v.translation * vp.scale).round() / vp.scale;
    }
    v
}

pub struct Walk<'a> {
    pub w: &'a World,
    pub sh: &'a mut Shared,
    pub text: &'a mut TextEngine,
    pub canvas: &'a mut Canvas,
    pub vp: Viewport,
    /// World to target pixels.
    pub view: Affine2,
    pub time: f64,
}

impl Walk<'_> {
    pub fn run(&mut self, s: &mut Scene2d) -> Option<Vec4> {
        s.tiles.retain(|id, _| self.w.alive(*id));
        s.shapes.retain(|id, _| self.w.alive(*id));
        let ambient = self.w.of_type(CanvasModulate::ID).into_iter().find(|id| self.w.visible_in_tree(*id)).map(|id| self.w.node(id).v(CanvasModulate::color).as_vec4());
        let root = Ctx { x: self.view, modulate: Vec4::ONE, layer: 0, z: 0, lit: ambient.is_some(), base: self.view };
        self.visit(s, self.w.root, &root);
        ambient
    }

    fn visit(&mut self, s: &mut Scene2d, id: NodeId, up: &Ctx) {
        let w = self.w;
        let n = w.node(id);
        let mut c = *up;
        if n.is(CanvasLayer::ID) {
            if !n.bool(CanvasLayer::visible) {
                return;
            }
            let base = if n.bool(CanvasLayer::follow_viewport) { self.view } else { self.vp.affine() };
            let base = base * Affine2::from_scale_angle_translation(n.vec2(CanvasLayer::scale), 0.0, n.vec2(CanvasLayer::offset));
            c = Ctx { x: base, modulate: Vec4::ONE, layer: n.i64(CanvasLayer::layer), z: 0, lit: false, base };
        } else if n.is(Node2D::ID) {
            if !n.bool(Node2D::visible) {
                return;
            }
            c.x *= self.sh.interp.local2(w, id);
            c.modulate *= n.v(Node2D::modulate).as_vec4();
            c.z += n.i64(Node2D::z_index) as i32;
            if n.is(Parallax2D::ID) {
                return self.parallax(s, id, &c);
            }
            self.draw(s, id, &c);
        } else {
            // A plain Node between 2D nodes ends the chain, as in the core.
            c = Ctx { x: up.base, modulate: Vec4::ONE, z: 0, ..*up };
        }
        self.children(s, id, &c);
    }

    fn children(&mut self, s: &mut Scene2d, id: NodeId, c: &Ctx) {
        let n = self.w.node(id);
        if !(n.is(Node2D::ID) && n.bool(Node2D::y_sort_enabled)) {
            for k in &n.children {
                self.visit(s, *k, c);
            }
            return;
        }
        // Children of sorted children join the same order, so trees inside a group work.
        let mut list: Vec<(f32, NodeId, Ctx, bool)> = vec![];
        self.y_sorted(id, c, 0.0, &mut list);
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, k, ctx, only_self) in list {
            if only_self {
                self.draw(s, k, &ctx);
            } else {
                self.visit(s, k, &ctx);
            }
        }
    }

    fn y_sorted(&self, id: NodeId, c: &Ctx, y: f32, out: &mut Vec<(f32, NodeId, Ctx, bool)>) {
        let w = self.w;
        for k in &w.node(id).children {
            let n = w.node(*k);
            if !n.is(Node2D::ID) {
                out.push((y, *k, *c, false));
                continue;
            }
            if !n.bool(Node2D::visible) {
                continue;
            }
            let local = self.sh.interp.local2(w, *k);
            let ky = y + local.translation.y;
            if n.bool(Node2D::y_sort_enabled) && !n.is(Parallax2D::ID) {
                let mut kc = *c;
                kc.x *= local;
                kc.modulate *= n.v(Node2D::modulate).as_vec4();
                kc.z += n.i64(Node2D::z_index) as i32;
                out.push((ky, *k, kc, true));
                self.y_sorted(*k, &kc, ky, out);
            } else {
                out.push((ky, *k, *c, false));
            }
        }
    }

    fn parallax(&mut self, s: &mut Scene2d, id: NodeId, c: &Ctx) {
        let n = self.w.node(id);
        let scroll = n.vec2(Parallax2D::scroll_scale);
        let moved = self.sh.interp.aux(self.w, id).xy();
        // Top left of the design area in the world, so that a layer lies the same in all window sizes.
        let inv = self.view.inverse();
        let design = Vec2::new(self.w.settings.window.width as f32, self.w.settings.window.height as f32);
        let corner = inv.transform_point2(self.vp.affine().transform_point2((self.vp.size - design) / 2.0));
        let mut k = *c;
        k.x *= Affine2::from_translation(corner * (Vec2::ONE - scroll) + moved);
        let size = n.vec2(Parallax2D::repeat_size);
        if size == Vec2::ZERO {
            return self.children(s, id, &k);
        }
        let mark = self.canvas.mark();
        let outer = std::mem::replace(&mut self.sh.repeating, true);
        self.children(s, id, &k);
        self.sh.repeating = outer;
        // Copies from one before the visible area to its end; content may reach past its tile.
        let to_local = k.x.inverse();
        let (w, h) = (self.sh.size.0 as f32, self.sh.size.1 as f32);
        let corners = [Vec2::ZERO, Vec2::new(w, 0.0), Vec2::new(0.0, h), Vec2::new(w, h)].map(|p| to_local.transform_point2(p));
        let (lo, hi) = corners.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        let range = |lo: f32, hi: f32, size: f32| if size > 0.0 { let a = (lo / size).floor() as i32 - 1; a..(hi / size).ceil() as i32 + 1 } else { 0..1 };
        let (xs, ys) = (range(lo.x, hi.x, size.x), range(lo.y, hi.y, size.y));
        if xs.len() * ys.len() > 10_000 {
            self.sh.error(id, format!("Parallax2D: repeat_size {size} is too small to fill the screen"));
            return;
        }
        let offsets: Vec<Vec2> = ys.flat_map(|y| xs.clone().map(move |x| (x, y))).map(|(x, y)| k.x.transform_vector2(size * Vec2::new(x as f32, y as f32))).collect();
        self.canvas.repeat(mark, &offsets);
    }

    /// Style, flags and tint of a node.
    fn style(&mut self, id: NodeId, c: &Ctx, tex: Tx) -> (Style, u32, Vec4) {
        let n = self.w.node(id);
        let blend = n.str(Node2D::blend_mode);
        let mut flags = match blend {
            "add" => flag::ADD,
            "multiply" => flag::MULTIPLY,
            "premultiplied" => flag::PREMULTIPLIED,
            _ => 0,
        };
        if c.lit && !n.bool(Node2D::unshaded) {
            flags |= flag::LIT;
        }
        let mut style = Style { layer: c.layer, z: c.z, tex, multiply: blend == "multiply", shader: DEFAULT, params: 0 };
        if n.v(Node2D::shader).as_map().is_none_or(|m| !m.is_empty()) {
            let r = self.w.resource(id, Node2D::shader).and_then(|v| {
                let p = mote_model::params(v.field("params"), false)?;
                Ok((Arc::<str>::from(v.field("shader").as_str()), p))
            });
            match r {
                Ok((path, p)) => {
                    style.shader = self.sh.shader2d(self.w, id, &path, &p);
                    style.params = self.canvas.params(param_data(&p));
                }
                Err(e) => self.sh.error(id, e),
            }
        }
        (style, flags, c.modulate * n.v(Node2D::self_modulate).as_vec4())
    }

    fn texture(&mut self, id: NodeId, path: &str, filter: &str, repeat: bool) -> Tx {
        let linear = match filter {
            "nearest" => false,
            "linear" => true,
            _ => self.w.settings.render.texture_filter != "nearest",
        };
        Tx { id: self.sh.texture(self.w, id, &path.into(), false), linear, repeat }
    }

    fn draw(&mut self, s: &mut Scene2d, id: NodeId, c: &Ctx) {
        let n = self.w.node(id);
        let turned = |x: &Affine2| {
            let (a, b) = (x.matrix2.x_axis, x.matrix2.y_axis);
            a.x.abs().min(a.y.abs()) > 1e-4 || b.x.abs().min(b.y.abs()) > 1e-4
        };
        let pick = self.sh.pick_id(id);
        if n.is(Sprite2D::ID) {
            if n.str(Sprite2D::texture).is_empty() {
                return;
            }
            let tex = self.texture(id, n.str(Sprite2D::texture), n.str(Sprite2D::texture_filter), false);
            let full = self.sh.textures.get(tex.id).size;
            let r = n.v(Sprite2D::region).as_vec4();
            let part = if r == Vec4::ZERO { Vec4::new(0.0, 0.0, full.x, full.y) } else { r };
            let grid = (n.i64(Sprite2D::hframes).max(1), n.i64(Sprite2D::vframes).max(1));
            let (style, flags, tint) = self.style(id, c, tex);
            let (cell, uv) = frame_uv(part, full, grid, n.i64(Sprite2D::frame));
            let size = n.vec2(Sprite2D::size);
            let place = Sprite { size: if size == Vec2::ZERO { cell } else { size }, centered: n.bool(Sprite2D::centered), offset: n.vec2(Sprite2D::offset), flip: (n.bool(Sprite2D::flip_h), n.bool(Sprite2D::flip_v)) };
            let flags = flags | if turned(&c.x) && tex.linear { flag::SMOOTH_EDGE } else { 0 };
            self.canvas.push(place.inst(c.x, uv, tint, flags, pick), &style);
        } else if n.is(AnimatedSprite2D::ID) {
            use AnimatedSprite2D as A;
            let lib = match self.w.resource(id, A::sprite_frames) {
                Ok(l) => l,
                Err(e) => return self.sh.error(id, e),
            };
            let anim = lib.field(n.str(A::animation));
            if *anim == Value::Nil {
                if lib.as_map().is_some_and(|m| !m.is_empty()) {
                    self.sh.error(id, format!("sprite_frames has no animation `{}`", n.str(A::animation)));
                }
                return;
            }
            let frame = n.i64(A::frame).max(0) as usize;
            let images = anim.field("images").as_list();
            let (path, grid, cell) = if images.is_empty() {
                let grid = (anim.field("hframes").as_i64().max(1), anim.field("vframes").as_i64().max(1));
                let frames = anim.field("frames").as_list();
                (anim.field("texture").as_str(), grid, if frames.is_empty() { frame as i64 } else { frames[frame.min(frames.len() - 1)].as_i64() })
            } else {
                (images[frame.min(images.len() - 1)].as_str(), (1, 1), 0)
            };
            if path.is_empty() {
                return;
            }
            let tex = self.texture(id, path, n.str(A::texture_filter), false);
            let full = self.sh.textures.get(tex.id).size;
            let (style, flags, tint) = self.style(id, c, tex);
            let (size, uv) = frame_uv(Vec4::new(0.0, 0.0, full.x, full.y), full, grid, cell);
            let place = Sprite { size, centered: n.bool(A::centered), offset: n.vec2(A::offset), flip: (n.bool(A::flip_h), n.bool(A::flip_v)) };
            let flags = flags | if turned(&c.x) && tex.linear { flag::SMOOTH_EDGE } else { 0 };
            self.canvas.push(place.inst(c.x, uv, tint, flags, pick), &style);
        } else if n.is(DrawShape2D::ID) {
            use DrawShape2D as D;
            let (style, flags, tint) = self.style(id, c, NO_TEXTURE);
            let shape = ["rect", "circle", "capsule", "triangle", "star", "ring"].iter().position(|s| *s == n.str(D::shape)).unwrap_or(0);
            let size = n.vec2(D::size).abs().max(Vec2::splat(1e-3));
            let mut i = Inst::new(kind::SHAPE, flags, c.x, rect(-size / 2.0, size), n.v(D::color).as_vec4());
            i.info[1] = self.canvas.data(&[n.v(D::color2).as_vec4().into(), n.v(D::outline_color).as_vec4().into(), [shape as f32, n.f32(D::outline_width), n.f32(D::corner_radius), n.f32(D::param)], tint.into()]);
            i.info[3] = pick;
            self.canvas.push(i, &style);
        } else if n.is(Polygon2D::ID) || n.is(Line2D::ID) {
            self.shape(s, id, c, pick);
        } else if n.is(Label2D::ID) {
            self.label(id, c, pick);
        } else if n.is(TileMapLayer::ID) {
            self.tiles(s, id, c, pick);
        } else if n.is(Particles2D::ID) {
            self.particles(id, c, pick);
        } else if n.is(LightOccluder2D::ID) && c.lit {
            use LightOccluder2D as O;
            let mut p = points2(n.v(O::polygon));
            let closed = n.bool(O::closed) && p.len() > 2;
            if closed {
                // Clockwise on screen, so that the outside is known.
                if (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f32>() < 0.0 {
                    p.reverse();
                }
                p.push(p[0]);
            }
            let depth = if closed { n.f32(O::light_depth) } else { shadow2d::OPEN };
            self.occluder(c, p.windows(2).map(|s| (s[0], s[1])), depth, n.i64(O::occluder_light_mask), false);
        } else if n.is(Light2D::ID) && c.lit && n.bool(Light2D::enabled) {
            use Light2D as L;
            let color = n.v(L::color).as_vec4() * c.modulate;
            let color = color.truncate() * n.f32(L::energy) * color.w;
            let scale = c.x.matrix2.x_axis.length();
            let sun = n.is(DirectionalLight2D::ID);
            let (x, r, falloff) = if sun {
                let size = Vec2::new(self.sh.size.0 as f32, self.sh.size.1 as f32);
                (Affine2::IDENTITY, rect(Vec2::ZERO, size), 0.0)
            } else {
                let r = n.f32(PointLight2D::radius);
                (c.x, rect(Vec2::splat(-r), Vec2::splat(r * 2.0)), n.f32(PointLight2D::falloff))
            };
            let mut inst = Inst::new(kind::LIGHT, 0, x, r, color.extend(falloff));
            let shadow = n.bool(L::shadow_enabled).then(|| {
                let left = n.v(L::shadow_color).as_vec4();
                inst.uv = (left.truncate() * left.w * n.f32(L::energy)).extend(0.0).into();
                let soft = n.f32(L::shadow_filter_smooth).max(0.0);
                Shadow {
                    from: c.x.translation,
                    towards: sun.then(|| -c.x.matrix2.y_axis.normalize_or(Vec2::Y)),
                    reach: if sun { n.f32(DirectionalLight2D::max_distance) * scale } else { r.w / 2.0 * scale },
                    // A lamp's own radius; for a sun half the growth of the edge per pixel, reaching the same width at 100 pixels.
                    size: if sun { soft / 200.0 } else { soft / 2.0 * scale },
                    mask: n.i64(L::shadow_item_cull_mask),
                }
            });
            self.canvas.lights.push(Light { inst, shadow });
        }
    }

    /// Add a chain of edges that block light, with the outside on the left of each.
    fn occluder(&mut self, c: &Ctx, edges: impl Iterator<Item = (Vec2, Vec2)>, depth: f32, mask: i64, tiles: bool) {
        let mirrored = c.x.matrix2.determinant() < 0.0;
        let depth = if depth > 0.0 { depth * c.x.matrix2.determinant().abs().sqrt() } else { depth };
        self.canvas.occluders.add(tiles, edges.map(|(a, b)| {
            let (a, b) = (c.x.transform_point2(a), c.x.transform_point2(b));
            if mirrored { Edge { a: b, b: a, depth, mask } } else { Edge { a, b, depth, mask } }
        }));
    }

    fn shape(&mut self, s: &mut Scene2d, id: NodeId, c: &Ctx, pick: u32) {
        let n = self.w.node(id);
        // The edge fades over one target pixel, so its width depends on the zoom.
        let soft = 0.5 / c.x.matrix2.determinant().abs().sqrt().max(1e-6);
        let line = n.is(Line2D::ID);
        let list = n.v(if line { Line2D::points } else { Polygon2D::polygon });
        let key = if line {
            let bits = n.bool(Line2D::closed) as u32 | ((n.str(Line2D::joint_mode) == "round") as u32) << 1 | ((n.str(Line2D::cap_mode) == "round") as u32) << 2;
            [soft.to_bits(), n.f32(Line2D::width).to_bits(), bits]
        } else {
            [soft.to_bits(), 0, 0]
        };
        let tris = match s.shapes.get(&id) {
            Some((l, k, t)) if same(l, list) && *k == key => t.clone(),
            _ => {
                let p = points2(list);
                let t = Rc::new(if line { stroke(&p, f32::from_bits(key[1]), soft, key[2] & 1 != 0, key[2] & 2 != 0, key[2] & 4 != 0) } else { fill(&p, soft) });
                s.shapes.insert(id, (list.clone(), key, t.clone()));
                t
            }
        };
        let tex = if line || n.str(Polygon2D::texture).is_empty() { NO_TEXTURE } else { self.texture(id, n.str(Polygon2D::texture), "inherit", true) };
        let (style, flags, tint) = self.style(id, c, tex);
        let color = n.v(if line { Line2D::default_color } else { Polygon2D::color }).as_vec4() * tint;
        let mut blocks = vec![0];
        if tex != NO_TEXTURE {
            let uv = (n.vec2(Polygon2D::texture_scale) * self.sh.textures.get(tex.id).size).max(Vec2::splat(1e-6)).recip();
            blocks[0] = self.canvas.data(&[[uv.x, uv.y, 0.0, 0.0]]);
        } else if line && n.v(Line2D::end_color).as_vec4() != Vec4::ZERO {
            // One gradient per segment, continuing along the line.
            let mut p = points2(list);
            if n.bool(Line2D::closed) && p.len() > 2 {
                p.push(p[0]);
            }
            let end = n.v(Line2D::end_color).as_vec4() * tint;
            let total: f32 = p.windows(2).map(|s| s[0].distance(s[1])).sum::<f32>().max(1e-6);
            let mut done = 0.0;
            blocks = p.windows(2).map(|s| {
                let d = s[1] - s[0];
                // Line where the gradient would be 0, and its direction over the whole length.
                let dir = d.normalize_or_zero();
                let start = s[0] - dir * done;
                done += d.length();
                self.canvas.data(&[[1.0, 1.0, 1.0, 0.0], end.into(), [start.x, start.y, dir.x / total, dir.y / total]])
            }).collect();
            if blocks.is_empty() {
                blocks.push(0);
            }
        }
        for (p, cover, segment) in tris.iter() {
            let mut i = Inst::new(kind::TRIANGLE, flags, c.x, Vec4::new(p[0].x, p[0].y, p[1].x, p[1].y), color);
            i.uv = [p[2].x, p[2].y, cover[0], cover[1]];
            i.t[3] = cover[2];
            i.info[1] = blocks[(*segment as usize).min(blocks.len() - 1)];
            i.info[3] = pick;
            self.canvas.push(i, &style);
        }
    }

    fn label(&mut self, id: NodeId, c: &Ctx, pick: u32) {
        use Label2D as L;
        let n = self.w.node(id);
        let font = n.str(L::font);
        if !font.is_empty() {
            if let Err(e) = self.text.load_font(&*self.w.assets, font) {
                self.sh.error(id, e);
            }
        }
        let align = match n.str(L::align) {
            "left" => mote_text::Align::Left,
            "right" => mote_text::Align::Right,
            _ => mote_text::Align::Center,
        };
        let style = TextStyle { family: font.into(), size: n.f32(L::font_size), align, ..Default::default() };
        let wrap = n.f32(L::wrap_width);
        let layout = self.text.layout(n.str(L::text), &style, (wrap > 0.0).then_some(wrap));
        let scale = c.x.matrix2.determinant().abs().sqrt();
        let width = if wrap > 0.0 { wrap } else { layout.size.x };
        let origin = Vec2::new(match align { mote_text::Align::Left => 0.0, mote_text::Align::Right => -width, _ => -width / 2.0 }, -layout.size.y / 2.0);
        let mut x = c.x;
        if x.matrix2.x_axis.y == 0.0 && scale > 0.0 {
            // Whole target pixels keep letters sharp.
            let at = x.transform_point2(origin);
            x.translation += at.round() - at;
        }
        let outline = n.f32(L::outline_size);
        let passes = [(outline, n.v(L::outline_color).as_vec4()), (0.0, n.v(L::color).as_vec4())];
        for (width, color) in &passes[(outline <= 0.0) as usize..] {
            let quads = self.text.glyphs(&layout, scale.max(1e-3), *width, 0.0);
            for q in quads {
                let id_tex = self.sh.page(q.page, self.text);
                let (style, flags, tint) = self.style(id, c, Tx { id: id_tex, linear: true, repeat: false });
                let color = if q.color_glyph { Vec4::new(1.0, 1.0, 1.0, color.w) } else { *color };
                let mut i = Inst::new(kind::IMAGE, flags, x, q.rect + origin.extend(0.0).extend(0.0), color * tint);
                i.uv = q.uv.into();
                i.info[3] = pick;
                self.canvas.push(i, &style);
            }
        }
    }

    fn tiles(&mut self, s: &mut Scene2d, id: NodeId, c: &Ctx, pick: u32) {
        use TileMapLayer as T;
        let n = self.w.node(id);
        let set = match self.w.resource(id, T::tile_set) {
            Ok(v) => v,
            Err(e) => return self.sh.error(id, e),
        };
        let tex = if set.field("texture").as_str().is_empty() { NO_TEXTURE } else { self.texture(id, set.field("texture").as_str(), "inherit", false) };
        let fresh = s.tiles.get(&id).is_some_and(|t| same(&t.rows, n.v(T::rows)) && same(&t.cells, n.v(T::cells)) && same(&t.set, &set) && t.origin == n.vec2(T::origin) && t.texture == tex.id && t.epoch == self.sh.textures.epoch);
        if !fresh {
            let chunks = self.build_tiles(id, &set, tex);
            let outline = shadow2d::tile_outline(self.w, id, &set);
            s.tiles.insert(id, TileCache { rows: n.v(T::rows).clone(), cells: n.v(T::cells).clone(), set, origin: n.vec2(T::origin), chunks, outline, texture: tex.id, epoch: self.sh.textures.epoch });
        }
        let (style, flags, tint) = self.style(id, c, tex);
        let cache = &s.tiles[&id];
        if c.lit && n.bool(T::occlusion_enabled) && !cache.outline.is_empty() {
            let def = mote_core::resources::resource_def("tile_set").expect("declared");
            self.occluder(c, cache.outline.iter().copied(), def.field(&cache.set, "light_depth").as_f32().max(0.0), def.field(&cache.set, "occluder_light_mask").as_i64(), true);
        }
        let plain = Style { tex: NO_TEXTURE, ..style };
        // Parallax repeats copy the whole map, so nothing may be left out then.
        let target = Vec2::new(self.sh.size.0 as f32, self.sh.size.1 as f32);
        for (bounds, tiles) in &s.tiles[&id].chunks {
            let p = [bounds.xy(), bounds.zw(), Vec2::new(bounds.x, bounds.w), Vec2::new(bounds.z, bounds.y)].map(|p| c.x.transform_point2(p));
            let (lo, hi) = p.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
            if !self.sh.repeating && (hi.x < 0.0 || hi.y < 0.0 || lo.x > target.x || lo.y > target.y) {
                continue;
            }
            for t in tiles {
                let mut i = Inst::new(kind::IMAGE, flags, c.x, t.rect, t.color * tint);
                i.uv = t.uv.into();
                if let Some((count, fps, step)) = t.frames {
                    let f = (self.time as f32 * fps).floor().rem_euclid(count);
                    i.uv[0] += f * step;
                    i.uv[2] += f * step;
                }
                i.info[3] = pick;
                self.canvas.push(i, if t.uv == Vec4::ZERO { &plain } else { &style });
            }
        }
    }

    fn build_tiles(&mut self, id: NodeId, set: &Value, tex: Tx) -> Vec<(Vec4, Vec<Tile>)> {
        let size = mote_core::methods::tile_size(self.w, id);
        let full = self.sh.textures.get(tex.id).size;
        let (gap, margin) = (set.field("separation").as_f32(), set.field("margin").as_f32());
        let mut chunks: std::collections::BTreeMap<(i64, i64), Vec<Tile>> = Default::default();
        for (x, y, name) in mote_core::methods::tiles(self.w, id) {
            let t = set.field("tiles").field(&name);
            if *t == Value::Nil {
                self.sh.error(id, format!("the tile set has no tile `{name}`"));
                continue;
            }
            let atlas = t.field("atlas").as_list();
            let color = t.field("color").clone().coerce(mote_core::Ty::Color).map(|c| c.as_vec4());
            let r = rect(Vec2::new(x as f32, y as f32) * size, size);
            let tile = if atlas.len() == 2 && tex != NO_TEXTURE {
                let at = Vec2::splat(margin) + Vec2::new(atlas[0].as_f32(), atlas[1].as_f32()) * (size + gap);
                let (a, b) = (at / full, (at + size) / full);
                let count = t.field("frames").as_f32();
                let fps = t.field("fps").as_f32();
                Tile { rect: r, uv: Vec4::new(a.x, a.y, b.x, b.y), color: color.unwrap_or(Vec4::ONE), frames: (count > 1.0).then_some((count, if fps > 0.0 { fps } else { 5.0 }, (size.x + gap) / full.x)) }
            } else {
                Tile { rect: r, uv: Vec4::ZERO, color: color.unwrap_or(Vec4::ONE), frames: None }
            };
            chunks.entry((y.div_euclid(16), x.div_euclid(16))).or_default().push(tile);
        }
        chunks.into_iter().map(|((y, x), t)| {
            let o = Vec2::new(x as f32, y as f32) * size * 16.0;
            (Vec4::new(o.x, o.y, o.x + size.x * 16.0, o.y + size.y * 16.0), t)
        }).collect()
    }

    fn particles(&mut self, id: NodeId, c: &Ctx, pick: u32) {
        use Particles2D as P;
        let n = self.w.node(id);
        let textured = !n.str(P::texture).is_empty();
        let tex = if textured { self.texture(id, n.str(P::texture), "inherit", false) } else { NO_TEXTURE };
        let (style, flags, tint) = self.style(id, c, tex);
        let v = |p: usize| n.vec2(p);
        let e = Emitter {
            emitting: n.bool(P::emitting), amount: n.i64(P::amount), lifetime: n.f64(P::lifetime), lifetime_randomness: n.f32(P::lifetime_randomness), one_shot: n.bool(P::one_shot),
            explosiveness: n.f64(P::explosiveness), shape: n.str(P::emission_shape), extents: v(P::emission_extents).extend(0.0), direction: v(P::direction).extend(0.0), flat: true,
            spread: n.f32(P::spread).to_radians(), velocity: v(P::initial_velocity), gravity: v(P::gravity).extend(0.0), damping: n.f32(P::damping), spin: v(P::angular_velocity),
            size: v(P::particle_size), scale_end: n.f32(P::scale_end), scale_curve: 1.0, outward: 0.0, random_turn: false, floor: None, start: n.f64(P::start_time), seed: id.0 ^ (n.i64(P::restart_count) as u64) << 40,
        };
        let colors = particles::colors(n.v(P::colors));
        let world = n.bool(P::world_space);
        // The node's own transform within the canvas; particles in world space use older ones.
        let own = self.w.xform2(id);
        let to_canvas = c.x * own.inverse();
        let mut out = vec![];
        particles::emit(&e, self.time, world.then(|| self.sh.interp.emitters.get(&id)).flatten(), affine_to_mat(own), Vec3::ZERO, |p| out.push(p));
        for p in out {
            let color = particles::color_at(&colors, p.age) * tint;
            let (at, base) = if world { (p.position.truncate(), to_canvas) } else { (p.position.truncate(), c.x) };
            let x = base * Affine2::from_scale_angle_translation(Vec2::splat(p.scale), p.turn, at);
            let r = rect(Vec2::splat(-p.size / 2.0), Vec2::splat(p.size));
            let mut i = Inst::new(if textured { kind::IMAGE } else { kind::DOT }, flags, x, r, color);
            i.info[3] = pick;
            self.canvas.push(i, &style);
        }
    }
}

pub fn rect(at: Vec2, size: Vec2) -> Vec4 {
    Vec4::new(at.x, at.y, size.x, size.y)
}

/// Size in pixels and uv (u0, v0, u1, v1) of one cell in a part of an image.
fn frame_uv(part: Vec4, full: Vec2, (cols, rows): (i64, i64), frame: i64) -> (Vec2, Vec4) {
    let cell = part.zw() / Vec2::new(cols as f32, rows as f32);
    let f = frame.rem_euclid(cols * rows);
    let at = part.xy() + cell * Vec2::new((f % cols) as f32, (f / cols) as f32);
    let (a, b) = (at / full, (at + cell) / full);
    (cell, Vec4::new(a.x, a.y, b.x, b.y))
}

struct Sprite {
    size: Vec2,
    centered: bool,
    offset: Vec2,
    flip: (bool, bool),
}

impl Sprite {
    fn inst(&self, x: Affine2, mut uv: Vec4, color: Vec4, flags: u32, pick: u32) -> Inst {
        if self.flip.0 {
            uv = Vec4::new(uv.z, uv.y, uv.x, uv.w);
        }
        if self.flip.1 {
            uv = Vec4::new(uv.x, uv.w, uv.z, uv.y);
        }
        let at = self.offset - if self.centered { self.size / 2.0 } else { Vec2::ZERO };
        let mut i = Inst::new(kind::IMAGE, flags, x, rect(at, self.size), color);
        i.uv = uv.into();
        i.info[3] = pick;
        i
    }
}

type Tri = ([Vec2; 3], [f32; 3], u32);

fn strip(out: &mut Vec<Tri>, a: (Vec2, Vec2), b: (Vec2, Vec2), cover: (f32, f32), segment: u32) {
    // Two triangles between the edges a.0-b.0 and a.1-b.1; coverage per side.
    out.push(([a.0, a.1, b.0], [cover.0, cover.1, cover.0], segment));
    out.push(([b.0, a.1, b.1], [cover.0, cover.1, cover.1], segment));
}

/// Ear clipping, then a soft rim along the outline.
fn fill(points: &[Vec2], soft: f32) -> Vec<Tri> {
    let mut p: Vec<Vec2> = points.to_vec();
    p.dedup();
    if p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    if p.len() < 3 || p.iter().any(|v| !v.is_finite()) {
        return vec![];
    }
    let area: f32 = (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum();
    if area < 0.0 {
        p.reverse();
    }
    let n = p.len();
    // Outward normals at the corners, stretched so that edges move by one unit.
    let miter: Vec<Vec2> = (0..n).map(|i| {
        let e = |a: usize, b: usize| (p[b % n] - p[a % n]).normalize_or_zero();
        let (a, b) = (-e(i + n - 1, i).perp(), -e(i, i + 1).perp());
        let m = (a + b).normalize_or(a);
        m / m.dot(a).max(0.35)
    }).collect();
    let (inner, outer): (Vec<Vec2>, Vec<Vec2>) = (0..n).map(|i| (p[i] - miter[i] * soft, p[i] + miter[i] * soft)).unzip();
    let mut out: Vec<Tri> = vec![];
    let mut idx: Vec<usize> = (0..n).collect();
    while idx.len() > 3 {
        let k = idx.len();
        let ear = (0..k).find(|i| {
            let (a, b, c) = (p[idx[(i + k - 1) % k]], p[idx[*i]], p[idx[(i + 1) % k]]);
            (b - a).perp_dot(c - b) > 0.0 && !idx.iter().map(|j| p[*j]).any(|q| {
                q != a && q != b && q != c && (b - a).perp_dot(q - a) >= 0.0 && (c - b).perp_dot(q - b) >= 0.0 && (a - c).perp_dot(q - c) >= 0.0
            })
        });
        // Outlines that cross themselves have no ear; cutting anywhere still ends.
        let i = ear.unwrap_or(0);
        out.push(([inner[idx[(i + k - 1) % k]], inner[idx[i]], inner[idx[(i + 1) % k]]], [1.0; 3], 0));
        idx.remove(i);
    }
    out.push(([inner[idx[0]], inner[idx[1]], inner[idx[2]]], [1.0; 3], 0));
    for i in 0..n {
        let j = (i + 1) % n;
        strip(&mut out, (inner[i], outer[i]), (inner[j], outer[j]), (1.0, 0.0), 0);
    }
    out
}

/// Outline of a polyline without overlaps, so translucent lines are even.
pub fn stroke(points: &[Vec2], width: f32, soft: f32, closed: bool, round_joints: bool, round_caps: bool) -> Vec<Tri> {
    let mut p: Vec<Vec2> = points.iter().copied().filter(|v| v.is_finite()).collect();
    p.dedup_by(|a, b| a.distance_squared(*b) < 1e-10);
    if closed && p.len() > 2 && p[0].distance_squared(p[p.len() - 1]) < 1e-10 {
        p.pop();
    }
    let mut out = vec![];
    if width <= 0.0 || p.is_empty() {
        return out;
    }
    let closed = closed && p.len() > 2;
    // Lines thinner than a pixel get fainter instead of thinner.
    let (h, strength) = if width / 2.0 < soft { (soft, width / 2.0 / soft) } else { (width / 2.0, 1.0) };
    let (h_in, h_out) = (h - soft, h + soft);
    let steps = |angle: f32| ((angle.abs() * (h / soft).sqrt() / 1.8).ceil() as usize).clamp(1, 48);
    if p.len() == 1 {
        if round_caps {
            let k = steps(std::f32::consts::TAU);
            let at = |i: usize| Vec2::from_angle(std::f32::consts::TAU * i as f32 / k as f32);
            for i in 0..k {
                out.push(([p[0], p[0] + at(i) * h_in, p[0] + at(i + 1) * h_in], [strength; 3], 0));
                strip(&mut out, (p[0] + at(i) * h_in, p[0] + at(i) * h_out), (p[0] + at(i + 1) * h_in, p[0] + at(i + 1) * h_out), (strength, 0.0), 0);
            }
        }
        return out;
    }
    let n = p.len();
    let segments = if closed { n } else { n - 1 };
    let dir = |i: usize| (p[(i + 1) % n] - p[i % n]).normalize();
    let len = |i: usize| p[(i + 1) % n].distance(p[i % n]);
    // Cross sections, each with the segment that leads to it: outer left, inner left, inner right, outer right.
    type Cut = [Vec2; 4];
    let square = |c: Vec2, normal: Vec2| -> Cut { [c + normal * h_out, c + normal * h_in, c - normal * h_in, c - normal * h_out] };
    let joint = |i: usize| -> Vec<Cut> {
        let (a, b) = ((i + n - 1) % n, i % n);
        let (n0, n1) = (dir(a).perp(), dir(b).perp());
        let c = p[b];
        let turn = n0.angle_to(n1);
        if turn.abs() < 1e-3 {
            return vec![square(c, n1)];
        }
        let m = (n0 + n1).normalize_or(dir(a));
        let stretch = 1.0 / m.dot(n1).max(1e-3);
        // The inner corner cannot lie beyond the shorter neighbour.
        let limit = len(a).min(len(b)).hypot(h_out);
        let miter = |w: f32| m * (w * stretch).min(limit);
        // Positive turns bend towards +normal, which is then the inner side.
        let inner_left = turn > 0.0;
        let k = if round_joints { steps(turn) } else if stretch < 4.0 { 0 } else { 1 };
        if k == 0 {
            return vec![[c + miter(h_out), c + miter(h_in), c - miter(h_in), c - miter(h_out)]];
        }
        (0..=k).map(|s| {
            let q = Vec2::from_angle(turn * s as f32 / k as f32).rotate(n0);
            if inner_left { [c + miter(h_out), c + miter(h_in), c - q * h_in, c - q * h_out] } else { [c + q * h_out, c + q * h_in, c - miter(h_in), c - miter(h_out)] }
        }).collect()
    };
    let mut cuts: Vec<(Cut, u32)> = vec![];
    if !closed {
        cuts.push((square(p[0], dir(0).perp()), 0));
    }
    let joints: Vec<usize> = if closed { (0..=n).collect() } else { (1..n - 1).collect() };
    for i in joints {
        cuts.extend(joint(i).into_iter().map(|c| (c, i.max(1) as u32 - 1)));
    }
    if !closed {
        cuts.push((square(p[n - 1], dir(n - 2).perp()), segments as u32 - 1));
    }
    let skip = if closed { joint(0).len() - 1 } else { 0 };
    for pair in cuts[skip..].windows(2) {
        let ((a, _), (b, s)) = (pair[0], pair[1]);
        if a == b {
            continue;
        }
        strip(&mut out, (a[1], a[0]), (b[1], b[0]), (strength, 0.0), s);
        strip(&mut out, (a[1], a[2]), (b[1], b[2]), (strength, strength), s);
        strip(&mut out, (a[2], a[3]), (b[2], b[3]), (strength, 0.0), s);
    }
    if !closed {
        for (c, d, s) in [(p[0], -dir(0), 0), (p[n - 1], dir(n - 2), segments as u32 - 1)] {
            let side = d.perp();
            if round_caps {
                let k = steps(std::f32::consts::PI);
                let at = |i: usize| Vec2::from_angle(-std::f32::consts::PI * i as f32 / k as f32).rotate(side);
                for i in 0..k {
                    out.push(([c, c + at(i) * h_in, c + at(i + 1) * h_in], [strength; 3], s));
                    strip(&mut out, (c + at(i) * h_in, c + at(i) * h_out), (c + at(i + 1) * h_in, c + at(i + 1) * h_out), (strength, 0.0), s);
                }
            } else {
                strip(&mut out, (c + side * h_in, c + side * h_in + d * soft), (c - side * h_in, c - side * h_in + d * soft), (strength, 0.0), s);
            }
        }
    }
    out
}

/// A straight line in target pixels, for debug drawing.
pub fn debug_line(canvas: &mut Canvas, a: Vec2, b: Vec2, width: f32, color: Vec4, layer: i64) {
    let style = Style { layer, z: 0, tex: NO_TEXTURE, multiply: false, shader: DEFAULT, params: 0 };
    let d = b - a;
    let len = d.length();
    if !len.is_finite() || len < 1e-3 {
        return;
    }
    let x = Affine2::from_mat2_translation(Mat2::from_cols(d / len, (d / len).perp()), a);
    canvas.push(Inst::new(kind::IMAGE, flag::SMOOTH_EDGE, x, rect(Vec2::new(0.0, -width / 2.0), Vec2::new(len, width)), color), &style);
}

/// Text at a target position, for debug drawing.
#[allow(clippy::too_many_arguments)]
pub fn debug_text(canvas: &mut Canvas, sh: &mut Shared, text: &mut TextEngine, s: &str, at: Vec2, size: f32, color: Vec4, layer: i64) {
    let layout = text.layout(s, &TextStyle { size, ..Default::default() }, None);
    let origin = (at - Vec2::new(layout.size.x / 2.0, 0.0)).round();
    let back = Style { layer, z: 1, tex: NO_TEXTURE, multiply: false, shader: DEFAULT, params: 0 };
    canvas.push(Inst::new(kind::IMAGE, 0, Affine2::from_translation(origin), rect(Vec2::new(-3.0, 0.0), layout.size + Vec2::new(6.0, 0.0)), Vec4::new(0.0, 0.0, 0.0, 0.6)), &back);
    for q in text.glyphs(&layout, 1.0, 0.0, 0.0) {
        let id = sh.page(q.page, text);
        let mut i = Inst::new(kind::IMAGE, 0, Affine2::from_translation(origin), q.rect, color);
        i.uv = q.uv.into();
        canvas.push(i, &Style { tex: Tx { id, linear: true, repeat: false }, ..back });
    }
}
