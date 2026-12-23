//! The 2D batcher. Everything flat becomes an [`Inst`]; runs of instances that agree on blend
//! mode and shader share one draw call, with up to eight textures at once.

use crate::gpu::{color_pass, entry, DataTexture, Gpu, Stream, Target, SCREEN};
use crate::shader::{ShaderId, Shaders, CANVAS, DEFAULT};
use crate::shadow2d::{Light, Occluders};
use crate::textures::{TexId, Textures, WHITE};
use mote_core::draw::{Blend, DrawCmd, DrawList, GradientKind, Group, Quad, Shape, Tex, STOPS};
use mote_core::glam::{Affine2, Mat3, Vec2, Vec3, Vec4};
use std::collections::HashMap;

/// Values of `kind` in canvas.wgsl.
pub mod kind {
    pub const IMAGE: u32 = 0;
    pub const BOX: u32 = 1;
    pub const SHAPE: u32 = 2;
    pub const TRIANGLE: u32 = 3;
    pub const DOT: u32 = 4;
    pub const SCREEN: u32 = 5;
    pub const PATH: u32 = 6;
    pub const GROUP: u32 = 7;
    pub const LIGHT: u32 = 8;
}
pub mod flag {
    pub const ADD: u32 = 1;
    pub const MULTIPLY: u32 = 2;
    pub const PREMULTIPLIED: u32 = 4;
    pub const LIT: u32 = 8;
    pub const SMOOTH_EDGE: u32 = 16;
    pub const FILTER: u32 = 32;
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Inst {
    /// Local space to target pixels: x axis, y axis, and origin in `t.xy`.
    pub m: [f32; 4],
    pub t: [f32; 4],
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    /// kind | slot << 8 | flags << 16, data texel, clip texel, pick id
    pub info: [u32; 4],
    /// How the divisor grows with local x and y, for tilted planes; its value at the origin.
    pub p: [f32; 4],
}

impl Inst {
    pub fn new(kind: u32, flags: u32, x: Affine2, rect: Vec4, color: Vec4) -> Inst {
        let (m, t) = (x.matrix2, x.translation);
        Inst { m: [m.x_axis.x, m.x_axis.y, m.y_axis.x, m.y_axis.y], t: [t.x, t.y, 0.0, 0.0], rect: rect.into(), uv: [0.0, 0.0, 1.0, 1.0], color: color.into(), info: [kind | flags << 16, 0, 0, 0], p: [0.0, 0.0, 1.0, 0.0] }
    }
    fn projected(self, x: Mat3) -> Inst {
        let (a, b, c) = (x.x_axis, x.y_axis, x.z_axis);
        Inst { m: [a.x, a.y, b.x, b.y], t: [c.x, c.y, self.t[2], self.t[3]], p: [a.z, b.z, c.z, 0.0], ..self }
    }
    /// Bounds in target pixels.
    fn bounds(&self) -> (Vec2, Vec2) {
        let r = self.rect;
        let w = |x: f32, y: f32| self.p[0] * x + self.p[1] * y + self.p[2];
        let g = self.t[2] + 1.0;
        if self.p[..2] != [0.0; 2] && [(r[0] - g, r[1] - g), (r[0] + r[2] + g, r[1] - g), (r[0] - g, r[1] + r[3] + g), (r[0] + r[2] + g, r[1] + r[3] + g)].iter().any(|c| w(c.0, c.1) < 1e-3) {
            // Reaches behind the eye.
            return (Vec2::splat(f32::MIN), Vec2::splat(f32::MAX));
        }
        let at = |x: f32, y: f32| Vec2::new(self.m[0] * x + self.m[2] * y + self.t[0], self.m[1] * x + self.m[3] * y + self.t[1]) / w(x, y);
        let (a, b, c, d) = if self.info[0] & 255 == kind::TRIANGLE {
            let c = at(self.uv[0], self.uv[1]);
            (at(r[0], r[1]), at(r[2], r[3]), c, c)
        } else {
            let g = self.t[2];
            (at(r[0] - g, r[1] - g), at(r[0] + r[2] + g, r[1] - g), at(r[0] - g, r[1] + r[3] + g), at(r[0] + r[2] + g, r[1] + r[3] + g))
        };
        (a.min(b).min(c).min(d) - 1.0, a.max(b).max(c).max(d) + 1.0)
    }
}

/// Image and how to sample it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Tx {
    pub id: TexId,
    pub linear: bool,
    pub repeat: bool,
}
pub const NO_TEXTURE: Tx = Tx { id: WHITE, linear: true, repeat: false };

/// What instances must share to be drawn together, and where they are in the draw order.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub layer: i64,
    pub z: i32,
    pub tex: Tx,
    pub multiply: bool,
    pub shader: ShaderId,
    /// Slot of the shader's parameters.
    pub params: u32,
}

struct Item {
    style: Style,
    start: u32,
    len: u32,
    step: Step,
}

/// What an item or batch does.
#[derive(Clone, PartialEq)]
enum Step {
    Draw,
    /// Blur what is behind by this many target pixels, then draw the instance with it.
    Backdrop(f32),
    /// Go on with an empty picture.
    Push,
    /// Mix that picture into the one before, by the instance. Lengths are in target pixels.
    Pop(Box<Group>),
}

struct Batch {
    range: std::ops::Range<u32>,
    slots: Vec<Tx>,
    multiply: bool,
    shader: ShaderId,
    params: u32,
    /// Belongs to a layer in front of the world, which screen effects leave alone.
    front: bool,
    step: Step,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    size: [f32; 4],
    view_x: [f32; 4],
    view_t: [f32; 4],
    ambient: [f32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pass {
    Main,
    Blend(Blend),
    Multiply,
    Id,
    Light,
}

const SLOTS: usize = 8;
const PARAM_BYTES: usize = 256;

/// Instances of one frame, in the order they were added.
#[derive(Default)]
pub struct Canvas {
    insts: Vec<Inst>,
    items: Vec<Item>,
    pub lights: Vec<Light>,
    pub occluders: Occluders,
    data: Vec<[f32; 4]>,
    params: Vec<[[f32; 4]; 16]>,
    sealed: bool,
}

impl Canvas {
    pub fn clear(&mut self) {
        self.insts.clear();
        self.items.clear();
        self.lights.clear();
        self.occluders.clear();
        self.data.clear();
        // Texel 0 means "none" to clips and lines.
        self.data.push([0.0; 4]);
        self.params.clear();
        self.params.push([[0.0; 4]; 16]);
        self.sealed = false;
    }

    pub fn push(&mut self, i: Inst, s: &Style) {
        if let Some(last) = self.items.last_mut() {
            if last.style == *s && last.step == Step::Draw && !self.sealed {
                last.len += 1;
                self.insts.push(i);
                return;
            }
        }
        self.sealed = false;
        self.items.push(Item { style: *s, start: self.insts.len() as u32, len: 1, step: Step::Draw });
        self.insts.push(i);
    }

    /// Append shader data and return its index.
    pub fn data(&mut self, texels: &[[f32; 4]]) -> u32 {
        // A block must not straddle the point where the texture would overflow; that is checked on upload.
        self.data.extend_from_slice(texels);
        (self.data.len() - texels.len()) as u32
    }
    pub fn params(&mut self, p: [[f32; 4]; 16]) -> u32 {
        if let Some(i) = self.params.iter().position(|x| *x == p) {
            return i as u32;
        }
        self.params.push(p);
        self.params.len() as u32 - 1
    }

    /// Start of a group that [`Canvas::repeat`] copies.
    pub fn mark(&mut self) -> usize {
        self.sealed = true;
        self.items.len()
    }
    /// Draw everything since `mark` again, moved by each offset in target pixels, instead of in place.
    pub fn repeat(&mut self, mark: usize, offsets: &[Vec2]) {
        let items: Vec<(Style, Vec<Inst>)> = self.items.drain(mark..).map(|i| (i.style, self.insts[i.start as usize..(i.start + i.len) as usize].to_vec())).collect();
        for o in offsets {
            for (style, insts) in &items {
                for i in insts {
                    self.push(Inst { t: [i.t[0] + o.x, i.t[1] + o.y, i.t[2], i.t[3]], ..*i }, style);
                }
            }
        }
        self.sealed = true;
    }

    /// One UI layer. `base` maps design pixels to target pixels; `ids` marks what covers the game.
    pub fn ui(&mut self, list: &DrawList, base: Affine2, id: u32, mut tex: impl FnMut(&Tex) -> TexId) {
        let mut clips: Vec<u32> = vec![0];
        let base3 = affine3(base);
        let scale = base.matrix2.x_axis.length();
        let mut proj: Option<Mat3> = None;
        let mut groups = vec![];
        let style = Style { layer: list.layer, z: 0, tex: NO_TEXTURE, multiply: false, shader: DEFAULT, params: 0 };
        for c in &list.cmds {
            let clip = *clips.last().unwrap();
            match c {
                DrawCmd::PushClip { transform, rect, radius } => {
                    let at = self.clip(transform, base3, proj, clip, false, (*rect).into(), &[(*radius).into()]);
                    clips.push(at);
                }
                DrawCmd::PushShape { transform, shape } => {
                    let mut d = vec![[shape.lines.len() as f32, shape.even_odd as u32 as f32, 0.0, 0.0]];
                    d.extend(shape.lines.iter().map(|l| l.to_array()));
                    let at = self.clip(transform, base3, proj, clip, true, shape.bounds().into(), &d);
                    clips.push(at);
                }
                DrawCmd::Project(m) => proj = m.as_ref().map(|m| base3 * **m),
                DrawCmd::PushGroup(g) => {
                    self.sealed = true;
                    self.items.push(Item { style, start: 0, len: 0, step: Step::Push });
                    groups.push((g, clip));
                    // The clips around it cut the finished picture.
                    clips.push(0);
                }
                DrawCmd::PopGroup => {
                    let Some((g, clip)) = groups.pop() else { continue };
                    clips.pop();
                    let mut g = (**g).clone();
                    g.blur *= scale;
                    g.shadows.iter_mut().for_each(|s| (s.0, s.1) = (s.0 * scale, s.1 * scale));
                    let mut add = |at: Vec2, shadow: f32, color: Vec4| {
                        let mut i = Inst::new(kind::GROUP, 0, Affine2::IDENTITY, Vec4::new(-1e5, -1e5, 2e5, 2e5), color);
                        i.uv = [at.x, at.y, shadow, 0.0];
                        i.info[2] = clip;
                        self.insts.push(i);
                    };
                    for (at, _, c) in &g.shadows {
                        add(*at, 1.0, c.truncate().extend(c.w * g.opacity));
                    }
                    add(Vec2::ZERO, 0.0, Vec4::new(0.0, 0.0, 0.0, g.opacity));
                    let len = g.shadows.len() as u32 + 1;
                    self.items.push(Item { style, start: self.insts.len() as u32 - len, len, step: Step::Pop(Box::new(g)) });
                    self.sealed = true;
                }
                DrawCmd::PopClip => {
                    if clips.len() > 1 {
                        clips.pop();
                    }
                }
                DrawCmd::Quad(q) => {
                    let id_tex = tex(&q.tex);
                    if let Some(shape) = &q.shape {
                        self.path(q, shape, proj.unwrap_or(base3) * affine3(q.transform), clip, id, &style);
                    } else {
                        self.quad(q, base, proj, clip, id, id_tex, list.layer);
                    }
                }
                DrawCmd::BackdropBlur { transform, rect, radius, blur } => {
                    let q = Quad { transform: *transform, rect: *rect, radius: *radius, ..Default::default() };
                    let at = self.items.len();
                    self.sealed = true;
                    self.quad(&Quad { radius: q.radius.max(Vec4::splat(1e-3)), ..q }, base, proj, clip, 0, WHITE, list.layer);
                    let i = self.items[at].start as usize;
                    self.insts[i].info[0] = kind::SCREEN;
                    // CSS gives the standard deviation here, unlike for shadows.
                    self.items[at].step = Step::Backdrop(blur * scale);
                    self.sealed = true;
                }
            }
        }
    }

    /// Store a clip and return where: the way from target pixels to its space, what follows in the
    /// chain, its box, and then corner radii or the lines of a shape.
    #[allow(clippy::too_many_arguments)]
    fn clip(&mut self, x: &Affine2, base: Mat3, proj: Option<Mat3>, up: u32, shape: bool, rect: [f32; 4], more: &[[f32; 4]]) -> u32 {
        let m = proj.unwrap_or(base) * affine3(*x);
        // A plane seen from its edge shows nothing.
        let inv = if m.determinant().abs() > 1e-12 { m.inverse() } else { Mat3::from_translation(Vec2::splat(1e9)) };
        let (a, b, c) = (inv.x_axis, inv.y_axis, inv.z_axis);
        let mut d = vec![[a.x, a.y, b.x, b.y], [c.x, c.y, up as f32, shape as u32 as f32], rect, [a.z, b.z, c.z, 0.0]];
        d.extend(more);
        self.data(&d)
    }

    /// A path as tiles that each know the lines near them.
    fn path(&mut self, q: &Quad, shape: &Shape, x: Mat3, clip: u32, id: u32, style: &Style) {
        // Pixels per unit, roughly, to have room for the soft edge.
        let r = q.rect;
        let at = |p: Vec2| { let v = x * p.extend(1.0); v.truncate() / v.z.max(1e-3) };
        let mid = Vec2::new(r.x + r.z / 2.0, r.y + r.w / 2.0);
        let k = Vec2::new(at(mid + Vec2::X).distance(at(mid)), at(mid + Vec2::Y).distance(at(mid))).max(Vec2::splat(1e-3));
        let edge = 1.5 / k.min_element();
        let width = shape.stroke;
        let (lo, size) = (Vec2::new(r.x, r.y) - edge, Vec2::new(r.z, r.w) + 2.0 * edge);
        let cells = if shape.lines.len() <= 4 && width == 0.0 { Vec2::ONE } else { (size * k / 40.0).ceil().clamp(Vec2::ONE, Vec2::splat(24.0)) };
        let step = size / cells;
        let near = edge + width / 2.0;
        let touches = |l: &Vec4, a: Vec2, b: Vec2| {
            // Does the line come near the box? Its bounds first, then the box against its direction.
            let (p, q) = (Vec2::new(l.x, l.y), Vec2::new(l.z, l.w));
            let (lo, hi) = (p.min(q) - near, p.max(q) + near);
            if hi.x < a.x || hi.y < a.y || lo.x > b.x || lo.y > b.y {
                return false;
            }
            let n = (q - p).perp().normalize_or_zero();
            let c = (a + b) / 2.0;
            (c - p).dot(n).abs() <= near + n.abs().dot((b - a) / 2.0)
        };
        for cy in 0..cells.y as usize {
            let (y0, y1) = (lo.y + cy as f32 * step.y, lo.y + (cy + 1) as f32 * step.y);
            let band: Vec<usize> = (0..shape.lines.len()).filter(|i| {
                let l = shape.lines[*i];
                l.y.max(l.w) >= y0 - near && l.y.min(l.w) <= y1 + near
            }).collect();
            for cx in 0..cells.x as usize {
                let (a, b) = (Vec2::new(lo.x + cx as f32 * step.x, y0), Vec2::new(lo.x + (cx + 1) as f32 * step.x, y1));
                let close: Vec<usize> = band.iter().copied().filter(|i| touches(&shape.lines[*i], a, b)).collect();
                let mut lines = close;
                if lines.is_empty() {
                    if width > 0.0 || !shape.has((a + b) / 2.0) {
                        continue;
                    }
                } else if width == 0.0 {
                    // Being inside is counted along a line to the right.
                    lines = band.iter().copied().filter(|i| shape.lines[*i].x.max(shape.lines[*i].z) >= a.x - near).collect();
                }
                let mut d = vec![[width, lines.len() as f32, shape.even_odd as u32 as f32, 0.0]];
                for i in &lines {
                    d.push(shape.lines[*i].to_array());
                    if width > 0.0 {
                        let f = shape.flat.get(*i).copied().unwrap_or_default();
                        d.push([f[0] as u32 as f32, f[1] as u32 as f32, 0.0, 0.0]);
                    }
                }
                let mut i = Inst::new(kind::PATH, 0, Affine2::IDENTITY, Vec4::new(a.x, a.y, b.x - a.x, b.y - a.y), q.color).projected(x);
                i.info = [kind::PATH, self.data(&d), clip, id];
                self.push(i, style);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn quad(&mut self, q: &Quad, base: Affine2, proj: Option<Mat3>, clip: u32, id: u32, tex: TexId, layer: i64) {
        let scale = base.matrix2.x_axis.length();
        let (mut rect, mut border) = (q.rect, q.border);
        let glyph = matches!(q.tex, Tex::Page(_));
        if q.transform == Affine2::IDENTITY && q.blur == 0.0 && proj.is_none() {
            // Whole target pixels: edges stay sharp, neighbours share them, thin lines survive.
            let snap = |v: f32, o: f32| ((v * scale + o).round() - o) / scale;
            let o = base.translation;
            let (x, y) = (snap(rect.x, o.x), snap(rect.y, o.y));
            if glyph {
                rect = Vec4::new(x, y, rect.z, rect.w);
            } else {
                rect = Vec4::new(x, y, snap(rect.x + rect.z, o.x) - x, snap(rect.y + rect.w, o.y) - y);
                border = Vec4::from_array(border.to_array().map(|b| if b > 0.0 { (b * scale).round().max(1.0) / scale } else { 0.0 }));
            }
        }
        if rect.z <= 0.0 || rect.w <= 0.0 {
            return;
        }
        let plain = q.gradient.is_none() && q.radius == Vec4::ZERO && border == Vec4::ZERO && q.blur == 0.0 && q.cut_out.is_none();
        let turned = proj.is_some() || q.transform.matrix2.x_axis.y != 0.0 || q.transform.matrix2.y_axis.x != 0.0;
        let x = base * q.transform;
        let mut i = Inst::new(if plain { kind::IMAGE } else { kind::BOX }, if turned && !glyph { flag::SMOOTH_EDGE } else { 0 }, x, rect, q.color);
        if let Some(m) = proj {
            i = i.projected(m * affine3(q.transform));
        }
        i.uv = q.uv.into();
        i.info[2] = clip;
        i.info[3] = id;
        if let Some(m) = &q.filter {
            // Stands before the rest of the instance's data.
            i.info[1] = self.data(&m.map(|r| r.to_array())) + 3;
            i.info[0] |= flag::FILTER << 16;
        }
        if !plain {
            // CSS shrinks radii that do not fit.
            let r = q.radius;
            let fit = [(r.x + r.y, rect.z), (r.y + r.z, rect.w), (r.z + r.w, rect.z), (r.w + r.x, rect.w)].iter().fold(1.0f32, |k, (sum, side)| if sum > side { k.min(side / sum) } else { k });
            let mut d = vec![(r * fit).to_array(), border.to_array(), q.border_color.to_array(), q.cut_out.unwrap_or(Vec4::splat(-1.0)).to_array(), [q.blur, 0.0, 0.0, 0.0]];
            i.t[2] = q.blur * 1.5;
            if let Some(r) = q.inset {
                (d[4][1], i.t[2]) = (8.0, 0.0);
                d.push(r.into());
            } else if let Some(g) = &q.gradient {
                let stops = &g.stops[..g.stops.len().min(STOPS)];
                if !stops.is_empty() {
                    let kind = match g.kind {
                        GradientKind::Linear => 1.0,
                        GradientKind::Radial => 2.0,
                        GradientKind::Conic => 3.0,
                    };
                    let radius = if g.radius == Vec2::ZERO { Vec2::new(rect.z, rect.w) * std::f32::consts::FRAC_1_SQRT_2 } else { g.radius };
                    d[4] = [q.blur, kind + if g.repeat { 4.0 } else { 0.0 }, stops.len() as f32, g.angle.to_radians()];
                    d.push([g.center.x, g.center.y, radius.x, radius.y]);
                    d.extend(stops.chunks(4).map(|c| [0, 1, 2, 3].map(|i| c.get(i).map_or(1.0, |s| s.0))));
                    d.extend(stops.iter().map(|s| s.1.to_array()));
                }
            }
            i.info[1] = self.data(&d);
        }
        let tex = Tx { id: tex, linear: !q.nearest, repeat: false };
        self.push(i, &Style { layer, z: 0, tex, multiply: false, shader: DEFAULT, params: 0 });
    }
}

fn affine3(x: Affine2) -> Mat3 {
    Mat3::from_cols(x.matrix2.x_axis.extend(0.0), x.matrix2.y_axis.extend(0.0), Vec3::new(x.translation.x, x.translation.y, 1.0))
}

pub struct CanvasStats {
    pub draws: u32,
    pub instances: u32,
}

/// Shaders for `Node2D::shader`.
pub fn shaders(device: &wgpu::Device) -> Shaders {
    Shaders::new(device, CANVAS)
}

/// GPU side of the canvas.
pub struct CanvasPass {
    pipelines: HashMap<(ShaderId, u32, Pass), wgpu::RenderPipeline>,
    pipeline_layout: wgpu::PipelineLayout,
    layouts: [wgpu::BindGroupLayout; 3],
    globals: wgpu::Buffer,
    data: DataTexture,
    insts: Stream,
    lights: Stream,
    params: Stream,
    /// With the light map, and without it for drawing the light map itself.
    frame_binds: Option<[wgpu::BindGroup; 2]>,
    param_bind: Option<wgpu::BindGroup>,
    tex_binds: HashMap<Vec<Tx>, wgpu::BindGroup>,
    tex_epoch: u64,
    light_map: Option<Target>,
    batches: Vec<Batch>,
    light_count: u32,
    light_pipeline: Option<wgpu::RenderPipeline>,
    /// Pictures of groups, by how deep they are nested.
    groups: Vec<Target>,
}

/// Where and how a canvas is drawn.
pub struct Frame {
    pub size: (u32, u32),
    /// 2D world to target pixels.
    pub view: Affine2,
    pub time: f32,
    /// `CanvasModulate` color; lights only exist with one.
    pub ambient: Option<Vec4>,
}

impl CanvasPass {
    pub fn new(gpu: &Gpu) -> CanvasPass {
        let mut tex: Vec<_> = (0..SLOTS as u32).map(entry::texture).collect();
        tex.extend((0..SLOTS as u32).map(|i| entry::sampler(SLOTS as u32 + i, false)));
        let layouts = [gpu.layout(&[entry::uniform(0, false), entry::data(1), entry::texture(2), entry::sampler(3, false)]), gpu.layout(&tex), gpu.layout(&[entry::uniform(0, true)])];
        let pipeline_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("canvas"), bind_group_layouts: &[Some(&layouts[0]), Some(&layouts[1]), Some(&layouts[2])], ..Default::default() });
        CanvasPass {
            pipelines: HashMap::new(),
            pipeline_layout,
            layouts,
            globals: gpu.uniform("canvas globals", &[0; size_of::<Globals>()]),
            data: DataTexture::new(gpu),
            insts: Stream::new(gpu, wgpu::BufferUsages::VERTEX),
            lights: Stream::new(gpu, wgpu::BufferUsages::VERTEX),
            params: Stream::new(gpu, wgpu::BufferUsages::UNIFORM),
            frame_binds: None,
            param_bind: None,
            tex_binds: HashMap::new(),
            tex_epoch: 0,
            light_map: None,
            batches: vec![],
            light_count: 0,
            light_pipeline: None,
            groups: vec![],
        }
    }

    /// Sort, cull and upload a frame. `Canvas` keeps its instances but loses their order.
    pub fn prepare(&mut self, gpu: &Gpu, tex: &Textures, shaders: &Shaders, c: &mut Canvas, f: &Frame) -> CanvasStats {
        c.items.sort_by_key(|i| (i.style.layer, i.style.z));
        let (w, h) = (f.size.0 as f32, f.size.1 as f32);
        let visible = |i: &Inst| {
            let (lo, hi) = i.bounds();
            hi.x >= 0.0 && hi.y >= 0.0 && lo.x <= w && lo.y <= h
        };
        let mut out: Vec<Inst> = Vec::with_capacity(c.insts.len());
        self.batches.clear();
        for item in &c.items {
            let s = &item.style;
            let front = s.layer > 0;
            if matches!(item.step, Step::Push | Step::Pop(_)) {
                let start = out.len() as u32;
                out.extend(&c.insts[item.start as usize..(item.start + item.len) as usize]);
                self.batches.push(Batch { range: start..out.len() as u32, slots: vec![s.tex], multiply: false, shader: s.shader, params: s.params, front, step: item.step.clone() });
                continue;
            }
            for i in &c.insts[item.start as usize..(item.start + item.len) as usize] {
                if !visible(i) {
                    continue;
                }
                let n = out.len() as u32;
                let fits = self.batches.last_mut().filter(|b| b.multiply == s.multiply && b.shader == s.shader && b.params == s.params && b.front == front && b.step == Step::Draw && item.step == Step::Draw).and_then(|b| {
                    let slot = b.slots.iter().position(|t| *t == s.tex).or_else(|| (b.slots.len() < SLOTS).then(|| {
                        b.slots.push(s.tex);
                        b.slots.len() - 1
                    }))?;
                    b.range.end = n + 1;
                    Some(slot)
                });
                let slot = fits.unwrap_or_else(|| {
                    self.batches.push(Batch { range: n..n + 1, slots: vec![s.tex], multiply: s.multiply, shader: s.shader, params: s.params, front, step: item.step.clone() });
                    0
                });
                let mut i = *i;
                i.info[0] |= (slot as u32) << 8;
                out.push(i);
            }
        }
        let stats = CanvasStats { draws: self.batches.len() as u32, instances: out.len() as u32 };
        self.insts.write(gpu, bytemuck::cast_slice(&out));

        let mut lights: Vec<Inst> = vec![];
        if f.ambient.is_some() {
            for l in c.lights.iter().filter(|l| visible(&l.inst)) {
                let mut i = l.inst;
                if let Some(s) = &l.shadow {
                    i.info[1] = c.occluders.bins(s, Vec2::new(w, h), &mut c.data);
                }
                lights.push(i);
            }
        }
        self.light_count = lights.len() as u32;
        self.lights.write(gpu, bytemuck::cast_slice(&lights));

        let inv = f.view.inverse();
        let g = Globals {
            size: [w, h, 1.0 / w, 1.0 / h],
            view_x: [inv.matrix2.x_axis.x, inv.matrix2.x_axis.y, inv.matrix2.y_axis.x, inv.matrix2.y_axis.y],
            view_t: [inv.translation.x, inv.translation.y, 0.0, f.time],
            ambient: f.ambient.unwrap_or(Vec4::ONE).into(),
        };
        gpu.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        let mut stale = self.data.write(gpu, &mut c.data);
        if f.ambient.is_some() {
            self.light_pipeline = Some(self.pipeline(gpu, shaders, DEFAULT, Pass::Light));
        }
        let half = (f.size.0.div_ceil(2), f.size.1.div_ceil(2));
        let want = if f.ambient.is_some() { half } else { (1, 1) };
        if self.light_map.as_ref().is_none_or(|t| t.size != want) {
            self.light_map = Some(gpu.target("2d lights", want, gpu.hdr, 1));
            stale = true;
        }
        if stale || self.frame_binds.is_none() {
            let bind = |light: &wgpu::TextureView| gpu.bind(&self.layouts[0], &[self.globals.as_entire_binding(), wgpu::BindingResource::TextureView(&self.data.view), wgpu::BindingResource::TextureView(light), wgpu::BindingResource::Sampler(&gpu.linear)]);
            self.frame_binds = Some([bind(&self.light_map.as_ref().unwrap().view), bind(&tex.get(WHITE).view)]);
        }
        let grew = self.params.write(gpu, bytemuck::cast_slice(&c.params));
        if grew || self.param_bind.is_none() {
            let size = std::num::NonZeroU64::new(PARAM_BYTES as u64);
            self.param_bind = Some(gpu.bind(&self.layouts[2], &[wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.params.buffer, offset: 0, size })]));
        }
        if self.tex_epoch != tex.epoch || self.tex_binds.len() > 1024 {
            self.tex_epoch = tex.epoch;
            self.tex_binds.clear();
        }
        for b in &self.batches {
            if !self.tex_binds.contains_key(&b.slots) {
                let views: Vec<_> = b.slots.iter().map(|t| &tex.get(t.id).view).collect();
                let bind = self.bind_textures(gpu, tex, &views, &b.slots);
                self.tex_binds.insert(b.slots.clone(), bind);
            }
        }
        stats
    }

    fn bind_textures(&self, gpu: &Gpu, tex: &Textures, views: &[&wgpu::TextureView], slots: &[Tx]) -> wgpu::BindGroup {
        let white = &tex.get(WHITE).view;
        let mut r: Vec<_> = (0..SLOTS).map(|i| wgpu::BindingResource::TextureView(views.get(i).copied().unwrap_or(white))).collect();
        r.extend((0..SLOTS).map(|i| wgpu::BindingResource::Sampler(slots.get(i).map_or(&gpu.linear, |t| tex.sampler(t.linear, t.repeat)))));
        gpu.bind(&self.layouts[1], &r)
    }

    fn pipeline(&mut self, gpu: &Gpu, shaders: &Shaders, shader: ShaderId, pass: Pass) -> wgpu::RenderPipeline {
        let key = (shader, shaders.version(shader), pass);
        if let Some(p) = self.pipelines.get(&key) {
            return p.clone();
        }
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Uint32x4, 6 => Float32x4];
        let one = |src, dst| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
        use wgpu::BlendFactor as B;
        let (entry_point, format, blend) = match pass {
            Pass::Main => ("fs_main", SCREEN, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
            Pass::Multiply => ("fs_main", SCREEN, Some(wgpu::BlendState { color: one(B::Dst, B::Zero), alpha: one(B::Zero, B::One) })),
            // Colors are multiplied by their alpha already.
            Pass::Blend(b) => ("fs_main", SCREEN, Some(match b {
                Blend::Normal => wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
                Blend::Multiply => wgpu::BlendState { color: one(B::Dst, B::OneMinusSrcAlpha), alpha: one(B::One, B::OneMinusSrcAlpha) },
                Blend::Screen => wgpu::BlendState { color: one(B::One, B::OneMinusSrc), alpha: one(B::One, B::OneMinusSrcAlpha) },
                Blend::Add => wgpu::BlendState { color: one(B::One, B::One), alpha: one(B::One, B::OneMinusSrcAlpha) },
                Blend::Lighten => wgpu::BlendState { color: wgpu::BlendComponent { operation: wgpu::BlendOperation::Max, ..one(B::One, B::One) }, alpha: one(B::One, B::OneMinusSrcAlpha) },
            })),
            Pass::Id => ("fs_id", SCREEN, None),
            Pass::Light => ("fs_light", gpu.hdr, Some(wgpu::BlendState { color: one(B::One, B::One), alpha: one(B::One, B::One) })),
        };
        let module = shaders.module(shader);
        let p = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("canvas"),
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<Inst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &attributes })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module, entry_point: Some(entry_point), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.insert(key, p.clone());
        p
    }

    /// Fill the light map. Once per frame, before `draw`.
    pub fn draw_lights(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, tex: &Textures) {
        if self.light_map.as_ref().unwrap().size == (1, 1) {
            return;
        }
        let p = self.light_pipeline.clone().unwrap();
        let white = self.bind_textures(gpu, tex, &[], &[]);
        let mut pass = color_pass(e, "2d lights", &self.light_map.as_ref().unwrap().view, Some(wgpu::Color::BLACK));
        pass.set_pipeline(&p);
        pass.set_bind_group(0, &self.frame_binds.as_ref().unwrap()[1], &[]);
        pass.set_bind_group(1, &white, &[]);
        pass.set_bind_group(2, self.param_bind.as_ref().unwrap(), &[0]);
        pass.set_vertex_buffer(0, self.lights.buffer.slice(..));
        pass.draw(0..4, 0..self.light_count);
    }

    /// Lights of the last prepared picture.
    pub fn light_count(&self) -> u32 {
        self.light_count
    }

    /// Draw the layers up to 0, or those in front, onto `target`. `area` is x, y, width, height.
    /// `blur` renders a blurred copy of a picture, with its alpha if the flag is set.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, tex: &Textures, shaders: &Shaders, target: &Target, area: [u32; 4], front: bool, ids: bool, blur: &mut dyn FnMut(&mut wgpu::CommandEncoder, &Target, f32, bool) -> wgpu::TextureView) {
        let batches = std::mem::take(&mut self.batches);
        let mut todo = batches.iter().filter(|b| b.front == front && !(ids && b.step != Step::Draw)).peekable();
        // Pictures of groups that are open, the current one last.
        let mut depth = 0;
        while let Some(first) = todo.peek() {
            let under = if depth == 0 { target.clone() } else { self.groups[depth - 1].clone() };
            let mut screen = None;
            match &first.step {
                Step::Draw => {}
                Step::Backdrop(sigma) => {
                    let v = blur(e, &under, *sigma, false);
                    screen = Some(self.bind_textures(gpu, tex, &[&v], &[NO_TEXTURE]));
                }
                Step::Push => {
                    if self.groups.get(depth).is_none_or(|t| t.size != target.size) {
                        self.groups.truncate(depth);
                        self.groups.push(gpu.target("ui group", target.size, SCREEN, 1));
                    }
                    drop(color_pass(e, "ui group", &self.groups[depth].view, Some(wgpu::Color::TRANSPARENT)));
                    depth += 1;
                    todo.next();
                    continue;
                }
                Step::Pop(group) => {
                    // The first instances are its shadows, the last is the picture itself.
                    let range = first.range.clone();
                    depth = depth.saturating_sub(1);
                    let into = if depth == 0 { target.clone() } else { self.groups[depth - 1].clone() };
                    for i in range.clone() {
                        let shadow = group.shadows.get((i - range.start) as usize);
                        let sigma = shadow.map_or(group.blur, |s| (s.1 * s.1 + group.blur * group.blur).sqrt());
                        let v = if sigma > 0.05 { blur(e, &under, sigma, true) } else { under.view.clone() };
                        let bind = self.bind_textures(gpu, tex, &[&v], &[NO_TEXTURE]);
                        let p = self.pipeline(gpu, shaders, DEFAULT, Pass::Blend(if shadow.is_some() { Blend::Normal } else { group.blend }));
                        let mut pass = color_pass(e, "ui group", &into.view, None);
                        pass.set_scissor_rect(area[0], area[1], area[2], area[3]);
                        pass.set_pipeline(&p);
                        pass.set_bind_group(0, &self.frame_binds.as_ref().unwrap()[0], &[]);
                        pass.set_bind_group(1, &bind, &[]);
                        pass.set_bind_group(2, self.param_bind.as_ref().unwrap(), &[0]);
                        pass.set_vertex_buffer(0, self.insts.buffer.slice(..));
                        pass.draw(0..4, i..i + 1);
                    }
                    todo.next();
                    continue;
                }
            }
            // Pipelines are made before the pass borrows them.
            let mut run = vec![];
            while let Some(b) = todo.next_if(|b| run.is_empty() || b.step == Step::Draw) {
                let p = self.pipeline(gpu, shaders, b.shader, if ids { Pass::Id } else if b.multiply { Pass::Multiply } else { Pass::Main });
                run.push((b, p));
            }
            let mut pass = color_pass(e, "canvas", &under.view, None);
            pass.set_scissor_rect(area[0], area[1], area[2], area[3]);
            pass.set_bind_group(0, &self.frame_binds.as_ref().unwrap()[0], &[]);
            pass.set_vertex_buffer(0, self.insts.buffer.slice(..));
            for (b, p) in &run {
                pass.set_pipeline(p);
                pass.set_bind_group(1, if b.step == Step::Draw { &self.tex_binds[&b.slots] } else { screen.as_ref().unwrap() }, &[]);
                pass.set_bind_group(2, self.param_bind.as_ref().unwrap(), &[b.params * PARAM_BYTES as u32]);
                pass.draw(0..4, b.range.clone());
            }
        }
        self.batches = batches;
    }
}
