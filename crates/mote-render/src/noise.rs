//! Noise that surfaces look up instead of working it out for every pixel. Drawn once by the card.

use crate::gpu::{color_pass, Gpu, Target};
use crate::shader::engine_module;

pub struct Noise {
    /// Single values, for smooth noise between them.
    pub grid: Target,
    /// Layers of smooth noise.
    pub layers: Target,
    pub sampler: wgpu::Sampler,
}

impl Noise {
    pub fn new(gpu: &Gpu) -> Noise {
        let module = engine_module(&gpu.device, include_str!("shaders/noise.wgsl"));
        let mut e = gpu.encoder();
        let mut bake = |entry_point: &str, size: u32, format: wgpu::TextureFormat| {
            let target = gpu.target("noise", (size, size), format, 1);
            let pipeline = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry_point), compilation_options: Default::default(), targets: &[Some(format.into())] }),
                multiview_mask: None,
                cache: None,
            });
            let mut p = color_pass(&mut e, "noise", &target.view, Some(wgpu::Color::BLACK));
            p.set_pipeline(&pipeline);
            p.draw(0..3, 0..1);
            drop(p);
            target
        };
        let grid = bake("fs_grid", 256, wgpu::TextureFormat::Rg8Unorm);
        // Where the card cannot draw half floats, 8 bits must do.
        let layers = bake("fs_layers", 2048, if gpu.hdr == wgpu::TextureFormat::Rgba16Float { wgpu::TextureFormat::R16Float } else { wgpu::TextureFormat::R8Unorm });
        gpu.queue.submit([e.finish()]);
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Noise { grid, layers, sampler }
    }
}
