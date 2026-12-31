//! The camera as a thing of glass and film: the `lens` of a `Camera3D`. Without one nothing here runs.
//!
//! The numbers of the film stocks, their curve, the halation and the bend of the lens follow RSMPS
//! (<https://github.com/GustafMos/rsmps>), MIT License, Copyright (c) 2026 RSMPS contributors; see THIRD_PARTY.md.

use crate::gpu::{color_attachment, entry, Gpu, Target, SCREEN};
use crate::scene3d::Camera;
use crate::shader::engine_module;
use crate::Shared;
use mote_core::anim::active_camera3;
use mote_core::glam::{Vec2, Vec3};
use mote_core::nodes::Camera3D;
use mote_core::resources::{resource_def, FILMS};
use mote_core::value::Value;
use mote_core::World;
use mote_model::bytemuck;
use std::collections::HashMap;

/// How a film answers light.
struct Film {
    /// What each layer sees of red, green and blue.
    mix: [[f32; 3]; 3],
    /// Speed of each layer in stops, which is the cast of its colors.
    speed: [f32; 3],
    contrast: [f32; 3],
    /// Stops of room above white.
    room: f32,
    color: f32,
    /// Its darkest black.
    fog: [f32; 3],
    mono: bool,
}

const EVEN: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// In the order of [`FILMS`].
const STOCKS: [Film; FILMS.len()] = {
    const fn film(mix: [[f32; 3]; 3], speed: [f32; 3], contrast: [f32; 3], room: f32, color: f32, fog: [f32; 3]) -> Film {
        Film { mix, speed, contrast, room, color, fog, mono: false }
    }
    const fn mono(sees: [f32; 3], contrast: f32, room: f32, fog: f32) -> Film {
        Film { mix: [sees, EVEN[1], EVEN[2]], speed: [0.0; 3], contrast: [contrast; 3], room, color: 1.0, fog: [fog; 3], mono: true }
    }
    [
        film([[0.92, 0.06, 0.02], [0.04, 0.92, 0.04], [0.02, 0.08, 0.9]], [0.1, 0.0, -0.12], [1.25, 1.25, 1.2], 2.2, 0.95, [0.006, 0.0054, 0.0048]),
        film([[1.05, -0.04, -0.01], [-0.03, 1.06, -0.03], [-0.01, -0.05, 1.06]], [0.03, 0.0, -0.03], [1.5, 1.5, 1.5], 1.6, 1.1, [0.0024, 0.0024, 0.0024]),
        film([[0.95, 0.05, 0.0], [0.04, 0.94, 0.02], [0.0, 0.1, 0.9]], [0.18, 0.04, -0.2], [1.4, 1.35, 1.3], 1.8, 1.1, [0.0075, 0.006, 0.0036]),
        film([[0.95, 0.05, 0.0], [0.02, 0.98, 0.0], [0.0, 0.12, 0.88]], [-0.08, 0.05, 0.05], [1.35, 1.3, 1.35], 2.0, 1.05, [0.0042, 0.0054, 0.0054]),
        film([[0.94, 0.05, 0.01], [0.04, 0.93, 0.03], [0.01, 0.07, 0.92]], [-0.05, 0.0, 0.08], [1.22, 1.2, 1.16], 2.6, 0.9, [0.0042, 0.0054, 0.0072]),
        film([[0.95, 0.04, 0.01], [0.03, 0.94, 0.03], [0.01, 0.06, 0.93]], [0.04, 0.0, -0.04], [1.25, 1.25, 1.25], 2.5, 1.0, [0.0036, 0.0036, 0.0036]),
        film([[1.08, -0.06, -0.02], [-0.04, 1.1, -0.06], [-0.02, -0.08, 1.1]], [-0.02, 0.0, 0.04], [1.75, 1.8, 1.85], 0.7, 1.15, [0.0012, 0.0012, 0.0012]),
        film([[1.07, -0.06, -0.01], [-0.03, 1.05, -0.02], [-0.01, -0.04, 1.05]], [0.06, 0.0, -0.02], [1.7, 1.62, 1.66], 0.8, 1.05, [0.0015, 0.0015, 0.0015]),
        film(EVEN, [0.0, 0.0, 0.0], [1.9, 1.9, 1.9], 1.2, 0.45, [0.003, 0.003, 0.003]),
        film([[0.9, 0.08, 0.02], [0.06, 0.88, 0.06], [0.04, 0.1, 0.86]], [0.1, -0.06, 0.05], [1.05, 1.0, 1.05], 2.0, 0.7, [0.0225, 0.015, 0.0195]),
        mono([0.25, 0.45, 0.3], 1.45, 2.2, 0.006),
        mono([0.3, 0.55, 0.15], 1.6, 1.6, 0.0024),
        mono([0.3, 0.5, 0.2], 2.8, 0.6, 0.0012),
        mono([0.95, 0.15, -0.1], 1.7, 1.6, 0.0036),
    ]
};

/// `s` keeps middle grey where it is, the other number is the value where the film clips.
fn curve(g: f32, room: f32) -> (f32, f32) {
    let m = (2f32.powf(room * 0.2) / 0.18).powf(g);
    let s = 0.82 * m / (0.18 * m - 1.0);
    (s, m / (m + s))
}

/// A checked `lens` resource.
#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    f_stop: f32,
    /// Metres.
    focus: f32,
    /// Millimetres.
    film_height: f32,
    /// 0 is that of the window.
    aspect: f32,
    blades: f32,
    squeeze: f32,
    /// Times the brightness.
    pub light: f32,
    bend: f32,
    fringes: f32,
    softness: f32,
    corners: f32,
    halation: f32,
    halation_size: f32,
    halation_color: Vec3,
    film: Option<usize>,
    film_strength: f32,
    grain: f32,
    grain_size: f32,
}

impl Lens {
    pub(crate) fn find(w: &World, sh: &mut Shared) -> Option<Lens> {
        let id = active_camera3(w)?;
        let v = w.resource(id, Camera3D::lens).unwrap_or_else(|e| {
            sh.error(id, e);
            Value::Nil
        });
        if v.as_map().is_none_or(|m| m.is_empty()) {
            return None;
        }
        let def = resource_def("lens").expect("declared");
        let num = |n: &str| Some(def.field(&v, n).as_f32()).filter(|x| x.is_finite()).unwrap_or(0.0);
        let name = def.field(&v, "film");
        let film = FILMS.iter().position(|f| *f == name.as_str());
        if film.is_none() && !name.as_str().is_empty() {
            sh.error(id, format!("lens: film must be empty or one of {}, got \"{}\"", FILMS.join(", "), name.as_str()));
        }
        Some(Lens {
            f_stop: num("f_stop").max(0.0),
            focus: num("focus").max(0.05),
            film_height: num("film_height").clamp(1.0, 400.0),
            aspect: Some(num("aspect")).filter(|a| *a > 0.0).map_or(0.0, |a| a.clamp(0.1, 10.0)),
            blades: num("blades").round().clamp(0.0, 16.0),
            squeeze: num("squeeze").clamp(1.0, 3.0),
            light: 2f32.powf(num("exposure").clamp(-8.0, 8.0)),
            bend: num("bend").clamp(-1.0, 1.0),
            fringes: num("fringes").clamp(0.0, 4.0),
            softness: num("softness").clamp(0.0, 2.0),
            corners: num("corners").clamp(0.0, 1.0),
            halation: num("halation").clamp(0.0, 8.0),
            halation_size: num("halation_size").clamp(0.05, 10.0),
            halation_color: def.field(&v, "halation_color").as_vec4().truncate(),
            film,
            film_strength: num("film_strength").clamp(0.0, 1.0),
            grain: num("grain").clamp(0.0, 1.5),
            grain_size: num("grain_size").clamp(0.02, 1.5),
        })
    }

    /// The part of the window that is on the film, in both directions.
    fn frame(&self, size: Vec2) -> Vec2 {
        let window = size.x / size.y;
        match self.aspect {
            a if a <= 0.0 => Vec2::ONE,
            a if a < window => Vec2::new(a / window, 1.0),
            a => Vec2::new(1.0, window / a),
        }
    }

    /// Radius to which a point infinitely far away spreads, as a part of the height of the film. 0: all is sharp.
    /// `half_height`: of the picture on it, one metre away.
    fn blur(&self, half_height: f32) -> f32 {
        if self.f_stop <= 0.0 {
            return 0.0;
        }
        let f = self.film_height / 2.0 / half_height.max(1e-4);
        let focus = (self.focus * 1000.0).max(f * 1.05);
        f * f / (self.f_stop * (focus - f)) / 2.0 / self.film_height
    }

    /// Is there anything left to do once the picture is finished?
    fn develops(&self) -> bool {
        self.aspect > 0.0 || self.film.is_some_and(|_| self.film_strength > 0.0) || self.bend != 0.0 || [self.fringes, self.softness, self.corners, self.halation, self.grain].iter().any(|x| *x > 0.0)
    }
    pub fn blurs(&self, cam: &Camera) -> bool {
        !cam.orthogonal && self.blur(cam.half.y) > 0.0
    }
}

/// Largest radius of a blur, as a part of the picture's height.
const MOST: f32 = 0.055;

/// Small amounts stay fine, the end is a full fisheye. Pillow shapes are gentler, they fold much sooner.
fn bend(amount: f32) -> f32 {
    if amount >= 0.0 { -amount * (0.5 + 2.5 * amount) } else { -amount * (0.5 - 0.5 * amount) }
}

/// How far to go into the picture so that a bent one has no empty edge.
fn fill(k: f32, size: Vec2) -> f32 {
    let half = size.length() / 2.0;
    let inside = |zoom: f32| {
        [Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::ONE, Vec2::new(1.0, 0.5), Vec2::new(0.5, 1.0)].iter().all(|c| {
            let p = *c * size / 2.0 / half * zoom;
            let d = 1.0 + k * p.length_squared();
            d > 0.02 && (p / d * half).cmple(size / 2.0 + 0.01).all()
        })
    };
    if inside(1.0) {
        return 1.0;
    }
    let (mut low, mut high) = (0.05, 1.0);
    for _ in 0..24 {
        let m = (low + high) / 2.0;
        if inside(m) { low = m } else { high = m }
    }
    low
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Data {
    size: [f32; 4],
    focus: [f32; 4],
    step: [f32; 4],
    glass: [f32; 4],
    halo: [f32; 4],
    tint: [f32; 4],
    m: [[f32; 4]; 3],
    gain: [f32; 4],
    g: [f32; 4],
    s: [f32; 4],
    white: [f32; 4],
    fog: [f32; 4],
}

fn with(v: [f32; 3], w: f32) -> [f32; 4] {
    [v[0], v[1], v[2], w]
}

pub struct LensPass {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    pipelines: HashMap<(&'static str, wgpu::TextureFormat), wgpu::RenderPipeline>,
    /// By what they hold.
    targets: HashMap<&'static str, Target>,
}

impl LensPass {
    pub fn new(gpu: &Gpu) -> LensPass {
        LensPass {
            module: engine_module(&gpu.device, include_str!("shaders/lens.wgsl")),
            layout: gpu.layout(&[entry::uniform(0, false), entry::texture(1), entry::sampler(2, false), entry::texture(3), entry::texture(4)]),
            pipelines: HashMap::new(),
            targets: HashMap::new(),
        }
    }

    fn target(&mut self, gpu: &Gpu, name: &'static str, size: (u32, u32), format: wgpu::TextureFormat) -> Target {
        let size = (size.0.max(1), size.1.max(1));
        match self.targets.get(name) {
            Some(t) if t.size == size && t.texture.format() == format => t.clone(),
            _ => {
                let t = gpu.target(name, size, format, 1);
                self.targets.insert(name, t.clone());
                t
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, name: &'static str, src: &Target, more: [&Target; 2], mut data: Data, out: &Target, area: Option<[u32; 4]>) {
        let format = out.texture.format();
        let (w, h) = (src.size.0 as f32, src.size.1 as f32);
        data.size = [w, h, 1.0 / w, 1.0 / h];
        let view = |t: &Target| t.view.clone();
        let (src, a, b) = (view(src), view(more[0]), view(more[1]));
        let v = wgpu::BindingResource::TextureView;
        let bind = gpu.bind(&self.layout, &[gpu.uniform(name, bytemuck::bytes_of(&data)).as_entire_binding(), v(&src), wgpu::BindingResource::Sampler(&gpu.linear), v(&a), v(&b)]);
        let (module, layout) = (&self.module, &self.layout);
        let p = self.pipelines.entry((name, format)).or_insert_with(|| {
            let layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(name), bind_group_layouts: &[Some(layout)], ..Default::default() });
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module, entry_point: Some(name), compilation_options: Default::default(), targets: &[Some(format.into())] }),
                multiview_mask: None,
                cache: None,
            })
        });
        let clear = area.is_none().then_some(wgpu::Color::BLACK);
        let mut pass = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(name), color_attachments: &[color_attachment(&out.view, clear)], ..Default::default() });
        if let Some([x, y, w, h]) = area {
            pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
        }
        pass.set_pipeline(p);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Depth of field, on light. `depth` holds normals and depth in the size of `light`. The result has that size too.
    pub fn focus(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, lens: &Lens, cam: &Camera, light: &Target, depth: &Target) -> Target {
        let (w, h) = light.size;
        let half = (w.div_ceil(2), h.div_ceil(2));
        let part = lens.frame(cam.half).y;
        let radius = lens.blur(cam.half.y * part) * h as f32 * part;
        let data = |k: f32| Data { focus: [radius * k, lens.focus, (MOST * h as f32 * k).max(1.0), lens.blades], step: [0.0, 0.0, 1.0, 1.0 / lens.squeeze], ..Default::default() };
        let small = self.target(gpu, "lens half", half, gpu.hdr);
        self.run(gpu, e, "fs_half", light, [depth, depth], data(0.5), &small, None);
        let tiles = (half.0.div_ceil(8), half.1.div_ceil(8));
        let (tile, reach) = (self.target(gpu, "lens tiles", tiles, gpu.hdr), self.target(gpu, "lens reach", tiles, gpu.hdr));
        self.run(gpu, e, "fs_tiles", &small, [&small; 2], data(0.5), &tile, None);
        self.run(gpu, e, "fs_reach", &tile, [&tile; 2], data(0.5), &reach, None);
        let (rough, far, near) = (self.target(gpu, "lens rough", half, gpu.hdr), self.target(gpu, "lens far", half, gpu.hdr), self.target(gpu, "lens near", half, gpu.hdr));
        self.run(gpu, e, "fs_far", &small, [&small; 2], data(0.5), &rough, None);
        self.run(gpu, e, "fs_fill", &rough, [&rough; 2], data(0.5), &far, None);
        self.run(gpu, e, "fs_near", &small, [&reach; 2], data(0.5), &rough, None);
        self.run(gpu, e, "fs_fill", &rough, [&rough; 2], data(0.5), &near, None);
        let (behind, out) = (self.target(gpu, "lens behind", light.size, gpu.hdr), self.target(gpu, "lens light", light.size, gpu.hdr));
        self.run(gpu, e, "fs_far_in", light, [depth, &far], data(1.0), &behind, None);
        self.run(gpu, e, "fs_near_in", &behind, [&near; 2], data(1.0), &out, None);
        out
    }

    /// Where the finished picture goes if it is developed afterwards.
    pub fn plate(&mut self, gpu: &Gpu, lens: &Lens, area: [u32; 4]) -> Option<Target> {
        let format = if gpu.hdr == wgpu::TextureFormat::Rgba16Float { gpu.hdr } else { SCREEN };
        lens.develops().then(|| self.target(gpu, "lens plate", (area[2], area[3]), format))
    }

    /// Glass and film: from the finished picture to `out`.
    #[allow(clippy::too_many_arguments)]
    pub fn develop(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, lens: &Lens, plate: &Target, time: f32, out: &Target, area: [u32; 4]) {
        let size = plate.size;
        let all = Vec2::new(size.0 as f32, size.1 as f32);
        let part = lens.frame(all);
        // Everything is counted in parts of the picture on the film.
        let (w, h) = (all * part).into();
        let mut from = plate.clone();
        let sigma = lens.softness / 100.0 * w / 2.0;
        if sigma > 0.2 {
            let format = plate.texture.format();
            let (x, y) = (self.target(gpu, "lens soft x", size, format), self.target(gpu, "lens soft", size, format));
            self.gauss(gpu, e, &from, sigma, [&x, &y]);
            from = y;
        }
        let mut data = Data { white: [0.0, 0.0, 0.0, w], fog: [0.0, 0.0, 0.0, h], ..Default::default() };
        let k = bend(lens.bend);
        data.glass = [k, fill(k, Vec2::new(w, h)), lens.fringes, lens.corners];
        data.halo[3] = time;
        data.step = [part.x, part.y, 0.0, 0.0];
        let (mut tight, mut wide) = (from.clone(), from.clone());
        if lens.halation > 0.0 && gpu.hdr == wgpu::TextureFormat::Rgba16Float {
            // The halo is soft and a part of the width, so a small copy is enough.
            let down = (w / 480.0).round().max(1.0);
            let small = ((all.x / down).round() as u32, (all.y / down).round() as u32);
            // Three stops above white.
            let boost = 7.0;
            data.halo = [lens.halation / (1.0 + boost) * 4.0, boost, 0.3, time];
            data.tint = lens.halation_color.extend(0.0).to_array();
            let light = self.target(gpu, "lens halo", small, gpu.hdr);
            self.run(gpu, e, "fs_returned", &from, [&from; 2], data, &light, None);
            let sigma = (lens.halation_size / 100.0 * w / down / 2.0).max(0.3);
            let t = [self.target(gpu, "lens tight x", small, gpu.hdr), self.target(gpu, "lens tight", small, gpu.hdr)];
            self.gauss(gpu, e, &light, sigma, [&t[0], &t[1]]);
            let less = (sigma * 3.5 / 6.0).floor().max(1.0);
            let tiny = ((small.0 as f32 / less).round() as u32, (small.1 as f32 / less).round() as u32);
            let t2 = [self.target(gpu, "lens wide from", tiny, gpu.hdr), self.target(gpu, "lens wide x", tiny, gpu.hdr), self.target(gpu, "lens wide", tiny, gpu.hdr)];
            self.run(gpu, e, "fs_copy", &t[1], [&t[1]; 2], data, &t2[0], None);
            self.gauss(gpu, e, &t2[0], (sigma * 3.5 / less).max(0.3), [&t2[1], &t2[2]]);
            [_, tight] = t;
            [_, _, wide] = t2;
        }
        if let Some(f) = lens.film.map(|i| &STOCKS[i]) {
            let curves = f.contrast.map(|g| curve(g, f.room));
            data.tint[3] = 1.0;
            data.m = [with(f.mix[0], f.color), with(f.mix[1], f.mono as u32 as f32), with(f.mix[2], lens.film_strength)];
            data.gain = with(f.speed.map(|s| 2f32.powf(s) / 0.18), 0.0);
            data.g = with(f.contrast, 0.0);
            data.s = with(curves.map(|c| c.0), 0.0);
            data.white = with(curves.map(|c| c.1), w);
            data.fog = with(f.fog, h);
        }
        data.g[3] = lens.grain;
        data.s[3] = (lens.grain_size / 100.0 * w).max(1.0);
        self.run(gpu, e, "fs_develop", &from, [&tight, &wide], data, out, Some(area));
    }

    fn gauss(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, from: &Target, sigma: f32, [x, y]: [&Target; 2]) {
        let (w, h) = (x.size.0 as f32, x.size.1 as f32);
        self.run(gpu, e, "fs_gauss", from, [from; 2], Data { step: [1.0 / w, 0.0, sigma, 0.0], ..Default::default() }, x, None);
        self.run(gpu, e, "fs_gauss", x, [x; 2], Data { step: [0.0, 1.0 / h, sigma, 0.0], ..Default::default() }, y, None);
    }

    /// Nobody uses a lens any more: its pictures need not be kept.
    pub fn rest(&mut self) {
        self.targets.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_stays_grey_on_every_film() {
        for (f, name) in STOCKS.iter().zip(FILMS) {
            for g in f.contrast {
                let (s, white) = curve(g, f.room);
                let got = 1.0 / (1.0 + s) / white;
                assert!((got - 0.18).abs() < 1e-3, "{name}: middle grey becomes {got}");
            }
        }
    }

    #[test]
    fn a_bent_picture_has_no_empty_edge() {
        let size = Vec2::new(1920.0, 1080.0);
        assert_eq!(fill(bend(0.0), size), 1.0);
        // Barrel shapes pull the corners in from outside, pillow shapes do not.
        let k = bend(0.3);
        assert!(k < 0.0);
        let z = fill(k, size);
        assert!(z < 1.0 && z > 0.5, "{z}");
        assert!(bend(-0.5) > 0.0);
    }

    #[test]
    fn blur_follows_the_rules_of_optics() {
        let lens = |f_stop, focus| Lens { f_stop, focus, film_height: 24.0, aspect: 0.0, blades: 0.0, squeeze: 1.0, light: 1.0, bend: 0.0, fringes: 0.0, softness: 0.0, corners: 0.0, halation: 0.0, halation_size: 1.0, halation_color: Vec3::ONE, film: None, film_strength: 1.0, grain: 0.0, grain_size: 0.1 };
        // 50 mm at f/2, focused at 3 m: the disc of a far light is 0.42 mm wide on the film.
        let half = 12.0 / 50.0;
        assert!((lens(2.0, 3.0).blur(half) * 2.0 * 24.0 - 0.4237).abs() < 1e-3);
        assert!(lens(4.0, 3.0).blur(half) < lens(2.0, 3.0).blur(half));
        assert!(lens(2.0, 9.0).blur(half) < lens(2.0, 3.0).blur(half));
        assert_eq!(lens(0.0, 3.0).blur(half), 0.0);
        assert!(!lens(0.0, 3.0).develops());
    }
}
