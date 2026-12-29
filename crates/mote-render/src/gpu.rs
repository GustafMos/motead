//! Device creation and the small set of GPU helpers the rest of the crate is written with.
//! Everything stays within WebGL2: no storage buffers, no compute; bulk data that shaders index
//! freely lives in a float texture ([`DataTexture`]).

use crate::timing::{Moment, Stamps};
use std::sync::{Arc, OnceLock};
use wgpu::util::DeviceExt;
use wgpu::TextureFormat as F;

/// Format of the finished picture: values are sRGB encoded, so blending is what browsers do.
pub const SCREEN: F = F::Rgba8Unorm;
pub const DEPTH: F = F::Depth32Float;
const DATA_WIDTH: u32 = 1024;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Format of 3D light values: half floats, or 8 bits where a browser offers nothing better.
    pub hdr: F,
    pub max_texture: u32,
    pub linear: wgpu::Sampler,
    /// While somebody measures.
    pub stamps: Option<Stamps>,
    /// Why the device went away.
    lost: Arc<OnceLock<String>>,
}

type Opened = (wgpu::Adapter, wgpu::Device, wgpu::Queue);

async fn open(adapter: wgpu::Adapter) -> Result<Opened, (wgpu::Backend, String)> {
    let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let ask = |required_features| wgpu::DeviceDescriptor { label: Some("mote"), required_limits: limits.clone(), required_features, ..Default::default() };
    // Measuring is worth asking for, but a game must also start without it.
    let clock = if cfg!(target_arch = "wasm32") { wgpu::Features::empty() } else { adapter.features() & crate::timing::FEATURES };
    let r = match adapter.request_device(&ask(clock)).await {
        Err(_) if !clock.is_empty() => adapter.request_device(&ask(wgpu::Features::empty())).await,
        r => r,
    };
    match r {
        Ok((device, queue)) => Ok((adapter, device, queue)),
        Err(e) => Err((adapter.get_info().backend, format!("the graphics device could not be opened: {e}"))),
    }
}

impl Gpu {
    pub async fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'static>>) -> Result<Gpu, String> {
        let options = |fallback| wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: fallback,
            compatible_surface: surface,
            ..Default::default()
        };
        let adapter = match instance.request_adapter(&options(false)).await {
            Ok(a) => a,
            Err(_) => instance.request_adapter(&options(true)).await.map_err(|e| format!("no usable graphics adapter: {e}. A software driver such as Mesa llvmpipe also works"))?,
        };
        let (adapter, device, queue) = match open(adapter).await {
            Ok(x) => x,
            Err(e) => Self::other_backend(&instance, surface, e).await?,
        };
        let lost = Arc::new(OnceLock::new());
        let flag = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            let _ = flag.set(format!("{reason:?} {message}"));
        });
        let hdr = [F::Rgba16Float, F::Rgba8Unorm]
            .into_iter()
            .find(|f| {
                let x = adapter.get_texture_format_features(*f);
                x.allowed_usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT) && x.flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE | wgpu::TextureFormatFeatureFlags::FILTERABLE)
            })
            .unwrap_or(F::Rgba8Unorm);
        let max_texture = device.limits().max_texture_dimension_2d;
        let linear = sampler(&device, true, false);
        Ok(Gpu { instance, adapter, device, queue, hdr, max_texture, linear, stamps: None, lost })
    }

    /// The same device for a second renderer.
    pub fn share(&self) -> Gpu {
        let (hdr, max_texture) = (self.hdr, self.max_texture);
        Gpu { instance: self.instance.clone(), adapter: self.adapter.clone(), device: self.device.clone(), queue: self.queue.clone(), hdr, max_texture, linear: self.linear.clone(), lost: self.lost.clone(), stamps: None }
    }

    /// A card can be offered by a driver that then does not work, while another API does.
    async fn other_backend(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'static>>, (failed, message): (wgpu::Backend, String)) -> Result<Opened, String> {
        #[cfg(not(target_arch = "wasm32"))]
        for a in instance.enumerate_adapters(wgpu::Backends::all()).await {
            if a.get_info().backend != failed && surface.is_none_or(|s| a.is_surface_supported(s)) {
                if let Ok(x) = open(a).await {
                    return Ok(x);
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (instance, surface, failed);
        Err(message)
    }

    /// Write down the time on the graphics card, if somebody measures.
    pub fn stamp(&self, e: &mut wgpu::CommandEncoder, m: Moment) {
        if let Some(s) = &self.stamps {
            s.stamp(e, m);
        }
    }

    pub fn is_lost(&self) -> bool {
        self.lost.get().is_some()
    }

    /// Highest supported sample count up to `want` for 3D.
    pub fn msaa(&self, want: u32) -> u32 {
        let ok = |n| [self.hdr, DEPTH].iter().all(|f| self.adapter.get_texture_format_features(*f).flags.sample_count_supported(n));
        [8, 4, 2].into_iter().find(|n| *n <= want && ok(*n)).unwrap_or(1)
    }

    /// Depth can be copied out of the device. WebGL and old OpenGL cannot.
    pub fn reads_depth(&self) -> bool {
        self.adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::DEPTH_TEXTURE_AND_BUFFER_COPIES)
    }

    /// A texture that is drawn to and then read by shaders.
    pub fn target(&self, label: &str, (w, h): (u32, u32), format: F, samples: u32) -> Target {
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if samples == 1 {
            usage |= wgpu::TextureUsages::TEXTURE_BINDING;
            if format != DEPTH || self.reads_depth() {
                usage |= wgpu::TextureUsages::COPY_SRC;
            }
            if format != DEPTH {
                usage |= wgpu::TextureUsages::COPY_DST;
            }
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Target { view: texture.create_view(&Default::default()), texture, size: (w.max(1), h.max(1)) }
    }

    pub fn uniform(&self, label: &str, data: &[u8]) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: data, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST })
    }

    pub fn static_buffer(&self, label: &str, data: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: data, usage })
    }

    pub fn encoder(&self) -> wgpu::CommandEncoder {
        self.device.create_command_encoder(&Default::default())
    }

    pub fn layout(&self, entries: &[wgpu::BindGroupLayoutEntry]) -> wgpu::BindGroupLayout {
        self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
    }

    /// Resources in binding order.
    pub fn bind(&self, layout: &wgpu::BindGroupLayout, resources: &[wgpu::BindingResource]) -> wgpu::BindGroup {
        let entries: Vec<_> = resources.iter().enumerate().map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() }).collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
    }

    /// Read a 4 byte per pixel texture back, rows from the top without padding.
    pub async fn read(&self, t: &Target) -> Result<Vec<u8>, String> {
        let (w, h) = t.size;
        let stride = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: stride as u64 * h as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut e = self.encoder();
        e.copy_texture_to_buffer(
            t.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None } },
            t.texture.size(),
        );
        self.queue.submit([e.finish()]);
        let done = Arc::new(std::sync::Mutex::new(None));
        let d = done.clone();
        buf.map_async(wgpu::MapMode::Read, .., move |r| *d.lock().unwrap() = Some(r));
        // Blocks natively; in a browser the answer only comes after the page had its turn.
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        loop {
            if let Some(r) = done.lock().unwrap().take() {
                r.map_err(|e| self.lost.get().map_or(e.to_string(), |why| format!("the graphics device was lost: {why}")))?;
                break;
            }
            #[cfg(target_arch = "wasm32")]
            pause().await;
            let _ = self.device.poll(wgpu::PollType::Poll);
        }
        let data = buf.get_mapped_range(..).map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in data.chunks(stride as usize) {
            out.extend_from_slice(&row[..w as usize * 4]);
        }
        Ok(out)
    }
}

/// Let the browser do other work for a moment.
#[cfg(target_arch = "wasm32")]
async fn pause() {
    use wasm_bindgen::JsCast;
    let promise = js_sys::Promise::new(&mut |done, _| {
        // There is no `window` in a worker, but both have `setTimeout`.
        let timer = js_sys::Reflect::get(&js_sys::global(), &"setTimeout".into()).ok().and_then(|f| f.dyn_into::<js_sys::Function>().ok());
        let _ = timer.map(|f| f.call2(&wasm_bindgen::JsValue::NULL, &done, &2.into()));
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

#[derive(Clone)]
pub struct Target {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub size: (u32, u32),
}

pub fn sampler(device: &wgpu::Device, linear: bool, repeat: bool) -> wgpu::Sampler {
    let filter = if linear { wgpu::FilterMode::Linear } else { wgpu::FilterMode::Nearest };
    let address = if repeat { wgpu::AddressMode::Repeat } else { wgpu::AddressMode::ClampToEdge };
    device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: address,
        address_mode_v: address,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: if linear { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest },
        // Pixel art shows its own pixels at any size.
        lod_max_clamp: if linear { 32.0 } else { 0.0 },
        anisotropy_clamp: if linear && repeat { 8 } else { 1 },
        ..Default::default()
    })
}

const STAGES: wgpu::ShaderStages = wgpu::ShaderStages::VERTEX_FRAGMENT;

/// Bind group layout entries, short enough to read as a table.
pub mod entry {
    use super::STAGES;
    use wgpu::*;
    fn new(binding: u32, visibility: ShaderStages, ty: BindingType) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry { binding, visibility, ty, count: None }
    }
    pub fn uniform(b: u32, dynamic: bool) -> BindGroupLayoutEntry {
        new(b, STAGES, BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: dynamic, min_binding_size: None })
    }
    /// The same, also for vertices.
    pub fn everywhere(e: BindGroupLayoutEntry) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry { visibility: STAGES, ..e }
    }
    pub fn texture(b: u32) -> BindGroupLayoutEntry {
        new(b, ShaderStages::FRAGMENT, BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension: TextureViewDimension::D2, multisampled: false })
    }
    /// Read with `textureLoad` only.
    pub fn data(b: u32) -> BindGroupLayoutEntry {
        new(b, STAGES, BindingType::Texture { sample_type: TextureSampleType::Float { filterable: false }, view_dimension: TextureViewDimension::D2, multisampled: false })
    }
    /// The same for vertices alone: fragments may read 16 textures, and use them all.
    pub fn vertex_data(b: u32) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry { visibility: ShaderStages::VERTEX, ..data(b) }
    }
    pub fn depth(b: u32) -> BindGroupLayoutEntry {
        new(b, ShaderStages::FRAGMENT, BindingType::Texture { sample_type: TextureSampleType::Depth, view_dimension: TextureViewDimension::D2, multisampled: false })
    }
    pub fn sampler(b: u32, comparison: bool) -> BindGroupLayoutEntry {
        new(b, ShaderStages::FRAGMENT, BindingType::Sampler(if comparison { SamplerBindingType::Comparison } else { SamplerBindingType::Filtering }))
    }
}

/// Buffer refilled every frame, growing as needed.
pub struct Stream {
    pub buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
}

impl Stream {
    pub fn new(gpu: &Gpu, usage: wgpu::BufferUsages) -> Stream {
        Stream { buffer: Self::make(gpu, usage, 4096), usage }
    }
    fn make(gpu: &Gpu, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("stream"), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }
    /// True when the buffer was replaced, so bind groups must be too.
    pub fn write(&mut self, gpu: &Gpu, data: &[u8]) -> bool {
        let grow = data.len() as u64 > self.buffer.size();
        if grow {
            self.buffer = Self::make(gpu, self.usage, (data.len() as u64).next_power_of_two());
        }
        if !data.is_empty() {
            gpu.queue.write_buffer(&self.buffer, 0, data);
        }
        grow
    }
}

/// Rows of `vec4<f32>` that shaders read by index: `textureLoad(t, vec2(i % 1024, i / 1024), 0)`.
pub struct DataTexture {
    texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl DataTexture {
    pub fn new(gpu: &Gpu) -> Self {
        Self::make(gpu, 1)
    }
    fn make(gpu: &Gpu, rows: u32) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("data"),
            size: wgpu::Extent3d { width: DATA_WIDTH, height: rows, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: F::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        DataTexture { view: texture.create_view(&Default::default()), texture }
    }
    /// Most texels that fit.
    pub fn capacity(gpu: &Gpu) -> usize {
        (DATA_WIDTH * gpu.max_texture) as usize
    }
    /// Pads `data` to whole rows. True when the texture was replaced.
    pub fn write(&mut self, gpu: &Gpu, data: &mut Vec<[f32; 4]>) -> bool {
        data.truncate(Self::capacity(gpu));
        if data.is_empty() {
            return false;
        }
        let rows = data.len().div_ceil(DATA_WIDTH as usize) as u32;
        data.resize((rows * DATA_WIDTH) as usize, [0.0; 4]);
        let grow = rows > self.texture.height();
        if grow {
            *self = Self::make(gpu, rows.next_power_of_two().min(gpu.max_texture));
        }
        gpu.queue.write_texture(
            self.texture.as_image_copy(),
            bytemuck::cast_slice(data),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(DATA_WIDTH * 16), rows_per_image: None },
            wgpu::Extent3d { width: DATA_WIDTH, height: rows, depth_or_array_layers: 1 },
        );
        grow
    }
}

pub fn color_attachment<'a>(view: &'a wgpu::TextureView, clear: Option<wgpu::Color>) -> Option<wgpu::RenderPassColorAttachment<'a>> {
    Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store } })
}

/// A pass with one color target and no depth.
pub fn color_pass<'a>(e: &'a mut wgpu::CommandEncoder, label: &str, view: &wgpu::TextureView, clear: Option<wgpu::Color>) -> wgpu::RenderPass<'a> {
    e.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(label), color_attachments: &[color_attachment(view, clear)], ..Default::default() })
}
