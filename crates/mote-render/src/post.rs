//! Full screen passes: bloom, tone mapping, ambient occlusion, blur and copies.

use crate::gpu::{color_attachment, entry, Gpu, Target, SCREEN};
use crate::scene3d::{Camera, Env};
use crate::shader::engine_module;
use crate::textures::{Textures, WHITE};
use mote_model::bytemuck;
use std::collections::HashMap;

/// What a pass writes to.
struct Out<'a> {
    view: &'a wgpu::TextureView,
    format: wgpu::TextureFormat,
    /// x, y, width, height; the whole target if absent.
    area: Option<[u32; 4]>,
    add: bool,
}

impl<'a> From<&'a Target> for Out<'a> {
    fn from(t: &'a Target) -> Self {
        Out { view: &t.view, format: t.texture.format(), area: None, add: false }
    }
}

pub struct Post {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    ao_layout: wgpu::BindGroupLayout,
    pipelines: HashMap<(&'static str, wgpu::TextureFormat, bool), wgpu::RenderPipeline>,
    /// Half, quarter, ... of the picture.
    bloom: Vec<Target>,
    ao: Option<[Target; 2]>,
}

/// Radius in metres that ambient occlusion looks around.
const AO_RADIUS: f32 = 0.7;

impl Post {
    pub fn new(gpu: &Gpu) -> Post {
        Post {
            module: engine_module(&gpu.device, include_str!("shaders/post.wgsl")),
            layout: gpu.layout(&[entry::uniform(0, false), entry::texture(1), entry::sampler(2, false), entry::texture(3)]),
            ao_layout: gpu.layout(&[entry::uniform(0, false)]),
            pipelines: HashMap::new(),
            bloom: vec![],
            ao: None,
        }
    }

    fn pipeline(&mut self, gpu: &Gpu, name: &'static str, format: wgpu::TextureFormat, add: bool) -> wgpu::RenderPipeline {
        let (module, layout, ao) = (&self.module, &self.layout, &self.ao_layout);
        self.pipelines.entry((name, format, add)).or_insert_with(|| {
            let groups = [Some(layout), Some(ao)];
            let layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(name), bind_group_layouts: &groups[..if name == "fs_ssao" { 2 } else { 1 }], ..Default::default() });
            let one = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module, entry_point: Some(name), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: add.then_some(wgpu::BlendState { color: one, alpha: one }), write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        }).clone()
    }

    /// `data` is `src, a, b, c, d, e` of post.wgsl; missing numbers are 0.
    #[allow(clippy::too_many_arguments)]
    fn run(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, name: &'static str, src: &wgpu::TextureView, other: &wgpu::TextureView, data: &[f32], camera: Option<&[f32; 12]>, out: Out) {
        let mut full = [0.0f32; 24];
        full[..data.len()].copy_from_slice(data);
        let u = gpu.uniform(name, bytemuck::cast_slice(&full));
        let v = wgpu::BindingResource::TextureView;
        let bind = gpu.bind(&self.layout, &[u.as_entire_binding(), v(src), wgpu::BindingResource::Sampler(&gpu.linear), v(other)]);
        let camera = camera.map(|c| gpu.bind(&self.ao_layout, &[gpu.uniform("camera", bytemuck::cast_slice(c)).as_entire_binding()]));
        let p = self.pipeline(gpu, name, out.format, out.add);
        let clear = (!out.add && out.area.is_none()).then_some(wgpu::Color::BLACK);
        let mut pass = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(name), color_attachments: &[color_attachment(out.view, clear)], ..Default::default() });
        if let Some([x, y, w, h]) = out.area {
            pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
        }
        pass.set_pipeline(&p);
        pass.set_bind_group(0, &bind, &[]);
        if let Some(c) = &camera {
            pass.set_bind_group(1, c, &[]);
        }
        pass.draw(0..3, 0..1);
    }

    /// Finish the picture: light values of a 3D scene, or with `srgb` a 2D picture, to `out`.
    #[allow(clippy::too_many_arguments)]
    pub fn finish(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, tex: &Textures, src: &Target, env: &Env, srgb: bool, time: f32, out: &Target, area: [u32; 4]) {
        let mut glow = tex.get(WHITE).view.clone();
        let mut bloom = 0.0;
        if env.bloom > 0.0 {
            let (w, h) = src.size;
            // The widest glow is about a fifth of the height, at any resolution.
            let levels = (h.max(32).ilog2() - 3).clamp(2, 7) as usize;
            let sizes: Vec<_> = (1..=levels).map(|i| ((w >> i).max(1), (h >> i).max(1))).collect();
            if self.bloom.iter().map(|t| t.size).ne(sizes.iter().copied()) {
                self.bloom = sizes.iter().map(|s| gpu.target("bloom", *s, gpu.hdr, 1)).collect();
            }
            let chain = std::mem::take(&mut self.bloom);
            let white = tex.get(WHITE).view.clone();
            for i in 0..levels {
                let from = if i == 0 { src } else { &chain[i - 1] };
                let (threshold, linear) = if i == 0 { (env.bloom_threshold, srgb as u32 as f32) } else { (-1.0, 0.0) };
                self.run(gpu, e, "fs_down", &from.view, &white, &[1.0 / from.size.0 as f32, 1.0 / from.size.1 as f32, 0.0, 0.0, threshold, linear], None, (&chain[i]).into());
            }
            for i in (1..levels).rev() {
                let from = &chain[i];
                self.run(gpu, e, "fs_up", &from.view, &white, &[1.0 / from.size.0 as f32, 1.0 / from.size.1 as f32, 0.0, 0.0, 0.85], None, Out { add: true, ..(&chain[i - 1]).into() });
            }
            glow = chain[0].view.clone();
            // At strength 1 each level adds about half of the light above the threshold.
            bloom = env.bloom * 0.5;
            self.bloom = chain;
        }
        let aspect = src.size.0 as f32 / src.size.1 as f32;
        let data = [
            1.0 / src.size.0 as f32, 1.0 / src.size.1 as f32, 0.0, 0.0,
            bloom, env.vignette, env.contrast, env.saturation,
            env.exposure, env.tonemap as f32, time, srgb as u32 as f32,
            aspect.min(1.4), 1.0, env.sharpness, env.grain,
            env.shadow_tint.x, env.shadow_tint.y, env.shadow_tint.z, area[2] as f32,
            env.light_tint.x, env.light_tint.y, env.light_tint.z, area[3] as f32,
        ];
        self.run(gpu, e, "fs_final", &src.view, &glow, &data, None, Out { area: Some(area), ..out.into() });
    }

    /// Ambient occlusion at half resolution. `src` holds world normals and depth.
    pub fn ssao(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, src: &Target, cam: &Camera, strength: f32) -> wgpu::TextureView {
        let half = (src.size.0.div_ceil(2), src.size.1.div_ceil(2));
        if self.ao.as_ref().is_none_or(|t| t[0].size != half) {
            self.ao = Some([gpu.target("occlusion", half, SCREEN, 1), gpu.target("occlusion blurred", half, SCREEN, 1)]);
        }
        let ao = self.ao.take().unwrap();
        let data = [0.0, 0.0, 0.0, 0.0, strength, AO_RADIUS, 0.0, cam.orthogonal as u32 as f32, cam.half.x, cam.half.y];
        let axes = [cam.right, cam.up, cam.forward].map(|v| v.extend(0.0).to_array());
        let mut c = [0.0; 12];
        c.copy_from_slice(axes.as_flattened());
        self.run(gpu, e, "fs_ssao", &src.view, &src.view, &data, Some(&c), (&ao[0]).into());
        self.run(gpu, e, "fs_ssao_blur", &ao[0].view, &src.view, &[1.0 / half.0 as f32, 1.0 / half.1 as f32], None, (&ao[1]).into());
        let v = ao[1].view.clone();
        self.ao = Some(ao);
        v
    }

    /// The light of all that is solid, with its occlusion as alpha, for what mirrors it.
    pub fn solid(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, light: &Target, occlusion: &wgpu::TextureView, out: &Target) {
        self.run(gpu, e, "fs_solid", &light.view, occlusion, &[], None, out.into());
    }

    /// Blurred copy of `src` with a standard deviation in pixels, valid inside `rect`, in the
    /// uv of the whole target. `exact` keeps the alpha, and full size where the blur is small.
    pub fn blur(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, src: &Target, sigma: f32, exact: bool) -> wgpu::TextureView {
        // Shrink until the kernel spans few pixels.
        let mut level = (src.size, sigma);
        let mut from: Option<Target> = None;
        while level.1 > 4.0 && level.0 .0.min(level.0 .1) > 8 || from.is_none() && !exact {
            level = ((level.0 .0.div_ceil(2), level.0 .1.div_ceil(2)), level.1 / 2.0);
            let t = gpu.target("blur", level.0, SCREEN, 1);
            let view = from.as_ref().map_or(&src.view, |t| &t.view);
            self.run(gpu, e, "fs_copy", view, view, &[0.0, 0.0, 0.0, 0.0, 0.0, exact as u32 as f32], None, (&t).into());
            from = Some(t);
        }
        let ((w, h), sigma) = level;
        let mut from = from.unwrap_or_else(|| src.clone());
        for dir in [[1.0 / w as f32, 0.0], [0.0, 1.0 / h as f32]] {
            let t = gpu.target("blur", (w, h), SCREEN, 1);
            self.run(gpu, e, "fs_gauss", &from.view, &from.view, &[0.0, 0.0, dir[0], dir[1], sigma.max(0.3)], None, (&t).into());
            from = t;
        }
        from.view
    }

    /// Show the picture on a surface.
    pub fn copy(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, src: &Target, view: &wgpu::TextureView, format: wgpu::TextureFormat) {
        self.run(gpu, e, "fs_copy", &src.view, &src.view, &[0.0, 0.0, 0.0, 0.0, format.has_srgb_suffix() as u32 as f32], None, Out { view, format, area: None, add: false });
    }
}
