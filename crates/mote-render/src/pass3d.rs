//! Draws a [`Scene3d`]: shadow atlas, optional ambient occlusion, then all surfaces, sky and
//! transparent things into a buffer of light values. `post.rs` turns that into the picture.

use crate::background::Background;
use crate::gpu::{color_attachment, color_pass, entry, DataTexture, Gpu, Stream, Target, DEPTH, SCREEN};
use crate::meshes::{MaterialId, MeshId, Meshes};
use crate::noise::Noise;
use crate::patches::{Eye, From, Place};
use crate::kept::{self, Kept};
use crate::scene3d::{REVEALS, Camera, Draw, Env, Frustum, Lamp, MeshInst, Scene3d, SpriteInst};
use crate::shader::{engine_module, ShaderId, DEFAULT};
use crate::textures::Textures;
use mote_core::glam::camera::rh::{proj::directx, view::look_to_mat4};
use mote_core::glam::{Mat4, Vec2, Vec3, Vec4};
use mote_model::Transparency;
use std::collections::HashMap;
use std::ops::Range;

const CASCADES: usize = 3;
/// How much coarser than for the picture a mesh may be in shadow maps, and how many of their texels it may be off.
const SHADE_ERROR: f32 = 2.5;
const SHADE_TEXELS: f32 = 0.7;
const GRID: [u32; 3] = [16, 9, 24];
const MAX_LAMPS: usize = 1024;
const ENV_SIZE: (u32, u32) = (256, 128);
const ENV_LEVELS: u32 = 6;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    camera: [f32; 4],
    forward: [f32; 4],
    viewport: [f32; 4],
    ambient: [f32; 4],
    env: [f32; 4],
    fog: [f32; 4],
    fog_height: [f32; 4],
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    ground: [f32; 4],
    counts: [u32; 4],
    grid: [f32; 4],
    haze: [f32; 4],
    origin: [f32; 4],
    wind: [f32; 4],
    suns: [[[f32; 4]; 2]; 4],
    cascades: [[[f32; 4]; 4]; CASCADES],
    cascade_info: [[f32; 4]; CASCADES],
    reveal: [[f32; 4]; REVEALS],
    open: [[f32; 4]; REVEALS / 4],
    shroud: [[f32; 4]; 4],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
enum Pass {
    Main,
    Shadow,
    Prepass,
    Id,
    /// Edges of the triangles instead of surfaces.
    Wire,
    /// What thins out in front of `Camera3D.reveal`: its foremost depth, then its color over the rest.
    VeilDepth,
    Veil,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    shader: ShaderId,
    version: u32,
    how: How,
}

/// Everything about a pipeline for meshes but its shader.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct How {
    pass: Pass,
    skinned: bool,
    mirrored: bool,
    double_sided: bool,
    blend: bool,
    holes: bool,
    /// Holes get smooth edges from the samples of a pixel.
    soft: bool,
    samples: u32,
}

/// How far `hiding` may be asked, in radii.
const VEIL_REACH: f32 = 4.0;

/// Whether materials with holes can use the samples of a pixel for their edges.
fn soft_edges(gpu: &Gpu, samples: u32) -> bool {
    samples > 1 && gpu.hdr == wgpu::TextureFormat::Rgba16Float
}

/// One instanced draw.
#[derive(Clone)]
struct Call {
    pipeline: wgpu::RenderPipeline,
    mesh: MeshId,
    part: Range<u32>,
    material: MaterialId,
    skinned: bool,
    mirrored: bool,
    range: Range<u32>,
    wire: bool,
    /// `part` lies in the indices that were chosen for this picture, not in those of the mesh.
    chosen: bool,
    /// Depth of the nearest copy.
    depth: f32,
}

/// One rendering of the scene from some point: the camera or a shadow map.
struct ViewCalls {
    /// Place in the shadow atlas: x, y, size.
    tile: [u32; 3],
    calls: Vec<Call>,
    sprites: Vec<SpriteCall>,
}
#[derive(Clone)]
struct SpriteCall {
    range: Range<u32>,
    bind: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    depth: f32,
    depth_test: bool,
}

enum Late {
    Mesh(Call),
    Sprite(usize),
}

struct Targets {
    /// What is solid, without see-through things, while something mirrors it.
    solid: Option<Target>,
    size: (u32, u32),
    samples: u32,
    color_ms: Option<Target>,
    color: Target,
    depth: Target,
    /// Normals and depth of the solid things.
    prepass: Option<(Target, Target)>,
}

#[derive(Default, Clone, Copy)]
pub struct Stats3d {
    pub draws: u32,
    pub instances: u32,
    pub triangles: u64,
    pub shadow_triangles: u64,
    pub shadow_maps: u32,
}

/// What one call drew, by the first thing in it.
#[derive(Clone, Copy)]
pub struct Cost {
    pub pick: u32,
    pub mesh: MeshId,
    pub copies: u32,
    /// Of all copies together.
    pub triangles: u64,
    pub shadow: bool,
}

/// Ways to draw the same with less work, which are tried out. See `render.patches` and `render.depth_error`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ways {
    /// Large meshes are drawn in patches.
    pub patches: bool,
    /// How many times more than in the picture a shape may be off in the pass for depths and normals.
    pub depth_error: f32,
}

impl Default for Ways {
    fn default() -> Self {
        Ways { patches: false, depth_error: 1.0 }
    }
}

pub struct Pass3d {
    pipelines: HashMap<Key, wgpu::RenderPipeline>,
    /// Where pipelines are made that nobody prepared; None while the picture waits for them.
    background: Option<Background<Key, wgpu::RenderPipeline>>,
    sprite_pipelines: HashMap<(Pass, bool, u32), wgpu::RenderPipeline>,
    sky_pipelines: HashMap<u32, wgpu::RenderPipeline>,
    layouts: [wgpu::BindGroupLayout; 2],
    /// With the lighting group, and without it for passes that only need the surface.
    pipeline_layouts: [wgpu::PipelineLayout; 2],
    sprite_layout: (wgpu::BindGroupLayout, [wgpu::PipelineLayout; 2]),
    sky_layout: wgpu::PipelineLayout,
    sprite_module: wgpu::ShaderModule,
    sky_module: wgpu::ShaderModule,
    empty_material: wgpu::BindGroup,
    /// One texel of zeros: no solid thing anywhere.
    nothing: Target,
    globals: Stream,
    insts: Stream,
    /// Indices of the patches that this picture needs.
    chosen: Stream,
    picked: Vec<u32>,
    pub ways: Ways,
    sprite_insts: Stream,
    lamps: DataTexture,
    grid: DataTexture,
    joints: DataTexture,
    noise: Noise,
    shadow_atlas: Target,
    /// Lamps whose shadow maps stay from picture to picture, below the others in the atlas.
    kept: Kept,
    /// Empties single tiles of the atlas.
    wipe: wgpu::RenderPipeline,
    /// Something was left out because its pipeline is not made yet.
    missed: bool,
    shadow_sampler: wgpu::Sampler,
    env_sampler: wgpu::Sampler,
    shroud: Cells,
    shroud_sampler: wgpu::Sampler,
    sky: Sky,
    targets: Option<Targets>,
    // Calls of the last frame; the pick pass draws them again.
    ids: Vec<Call>,
    /// What each call of the last picture drew.
    pub costs: Vec<Cost>,
    id_sprites: Vec<SpriteCall>,
    id_depth: Option<Target>,
    frame_bind: Option<wgpu::BindGroup>,
    /// The lighting of the last frame: the ids are drawn with the same shaders, and one that asks for the sun's shadow needs it.
    light_bind: Option<wgpu::BindGroup>,
    /// How far the wind has blown, and the time up to which.
    blown: Option<(Vec2, f32)>,
}
/// Four bytes for each cell of the ground, for `Shroud3D`.
struct Cells {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    version: u64,
}
impl Cells {
    fn new(gpu: &Gpu, size: u32) -> Cells {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shroud"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Cells { view: texture.create_view(&Default::default()), texture, version: 0 }
    }
    fn write(&mut self, gpu: &Gpu, map: &mote_core::draw::Shrouded) {
        if self.texture.width() != map.size {
            *self = Cells::new(gpu, map.size);
        } else if self.version == map.version {
            return;
        }
        self.version = map.version;
        gpu.queue.write_texture(self.texture.as_image_copy(), &map.cells, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(map.size * 4), rows_per_image: None }, self.texture.size());
    }
}

/// The baked sky.
struct Sky {
    key: Option<[f32; 16]>,
    layout: wgpu::BindGroupLayout,
    pipelines: [wgpu::RenderPipeline; 3],
    base: Target,
    env: wgpu::Texture,
    env_view: wgpu::TextureView,
    irradiance: Target,
}

fn stride() -> u64 {
    (size_of::<Globals>() as u64).next_multiple_of(256)
}

/// A pipeline that is used again after it was drawn with once, as a file can say it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Recipe {
    /// Project file, or empty for the engine's own shading.
    shader: String,
    /// Its parameters, as WGSL.
    params: String,
    how: How,
}

/// Work through a list on several threads, one of them left for the rest of the computer. The results are in the order of the list.
#[cfg(not(target_arch = "wasm32"))]
pub fn together<T: Sync, R: Send>(list: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, 12).min(list.len());
    let work = || std::iter::from_fn(|| {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some((i, list.get(i)?))
    }).map(|(i, x)| (i, f(x))).collect::<Vec<_>>();
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| (0..threads).map(|_| s.spawn(work)).collect::<Vec<_>>().into_iter().flat_map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect());
    out.sort_unstable_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

fn mesh_pipeline(gpu: &Gpu, layouts: &[wgpu::PipelineLayout; 2], module: &wgpu::ShaderModule, how: How) -> wgpu::RenderPipeline {
    let (key, pass, samples) = (how, how.pass, how.samples);
    let vertex = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2, 4 => Unorm8x4, 14 => Unorm8x4];
    let skin = wgpu::vertex_attr_array![5 => Uint16x4, 6 => Float32x4];
    let inst = wgpu::vertex_attr_array![7 => Float32x4, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4, 12 => Float32x4, 13 => Uint32x4];
    let layout = |stride: usize, attributes, instance: bool| Some(wgpu::VertexBufferLayout { array_stride: stride as u64, step_mode: if instance { wgpu::VertexStepMode::Instance } else { wgpu::VertexStepMode::Vertex }, attributes });
    let mut buffers = vec![layout(size_of::<mote_model::Vertex>(), &vertex[..], false), layout(size_of::<MeshInst>(), &inst[..], true)];
    if key.skinned {
        buffers.push(layout(size_of::<mote_model::SkinVertex>(), &skin[..], false));
    }
    let (entry_point, format) = match pass {
        Pass::Main => ("fs_main", Some(gpu.hdr)),
        Pass::Shadow => ("fs_shadow", None),
        Pass::Prepass => ("fs_prepass", Some(gpu.hdr)),
        Pass::Id => ("fs_id", Some(SCREEN)),
        Pass::Wire => ("fs_wire", Some(gpu.hdr)),
        Pass::VeilDepth => ("fs_veil_depth", Some(gpu.hdr)),
        Pass::Veil => ("fs_veil", Some(gpu.hdr)),
    };
    let targets = [format.map(|format| wgpu::ColorTargetState { format, blend: key.blend.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: if pass == Pass::VeilDepth { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL } })];
    gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mesh"),
        layout: Some(&layouts[!matches!(pass, Pass::Main | Pass::Veil | Pass::Id) as usize]),
        vertex: wgpu::VertexState { module, entry_point: Some(if key.skinned { "vs_skinned" } else { "vs_main" }), compilation_options: Default::default(), buffers: &buffers },
        primitive: wgpu::PrimitiveState {
            topology: if pass == Pass::Wire { wgpu::PrimitiveTopology::LineList } else { wgpu::PrimitiveTopology::TriangleList },
            front_face: if key.mirrored { wgpu::FrontFace::Cw } else { wgpu::FrontFace::Ccw },
            cull_mode: (!key.double_sided && pass != Pass::Wire).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(depth_state(pass, !key.blend, true)),
        multisample: wgpu::MultisampleState { count: samples, alpha_to_coverage_enabled: key.soft, ..Default::default() },
        fragment: (pass != Pass::Shadow || key.holes).then(|| wgpu::FragmentState { module, entry_point: Some(entry_point), compilation_options: Default::default(), targets: if format.is_some() { &targets } else { &[] } }),
        multiview_mask: None,
        cache: None,
    })
}

impl Pass3d {
    pub fn new(gpu: &Gpu, meshes: &Meshes) -> Pass3d {
        let d = &gpu.device;
        let layouts = [
            gpu.layout(&[entry::uniform(0, true), entry::data(1), entry::data(2), entry::everywhere(entry::texture(3)), entry::everywhere(entry::texture(4)), entry::everywhere(entry::sampler(5, false)), entry::everywhere(entry::texture(6)), entry::everywhere(entry::sampler(7, false))]),
            gpu.layout(&[entry::data(0), entry::data(1), entry::everywhere(entry::depth(2)), entry::everywhere(entry::sampler(3, true)), entry::texture(4), entry::everywhere(entry::texture(5)), entry::everywhere(entry::sampler(6, false)), entry::texture(7)]),
        ];
        let pl = |l: &[Option<&wgpu::BindGroupLayout>]| d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: l, ..Default::default() });
        let both = |second: &wgpu::BindGroupLayout| [pl(&[Some(&layouts[0]), Some(second), Some(&layouts[1])]), pl(&[Some(&layouts[0]), Some(second)])];
        let pipeline_layouts = both(&meshes.material_layout);
        let sprite_bind = gpu.layout(&[entry::texture(0), entry::sampler(1, false)]);
        let sprite_layout = both(&sprite_bind);
        let empty = gpu.layout(&[]);
        let sky_layout = pl(&[Some(&layouts[0]), Some(&empty), Some(&layouts[1])]);
        let shadow_sampler = d.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, compare: Some(wgpu::CompareFunction::LessEqual), ..Default::default() });
        let env_sampler = d.create_sampler(&wgpu::SamplerDescriptor { address_mode_u: wgpu::AddressMode::Repeat, mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default() });
        Pass3d {
            pipelines: HashMap::new(),
            background: None,
            sprite_pipelines: HashMap::new(),
            sky_pipelines: HashMap::new(),
            pipeline_layouts,
            sprite_module: engine_module(d, concat!(include_str!("shaders/scene.wgsl"), include_str!("shaders/sprite3d.wgsl"))),
            sky_module: engine_module(d, concat!(include_str!("shaders/scene.wgsl"), include_str!("shaders/sky.wgsl"))),
            empty_material: gpu.bind(&empty, &[]),
            nothing: gpu.target("nothing", (1, 1), gpu.hdr, 1),
            sprite_layout: (sprite_bind, sprite_layout),
            sky_layout,
            layouts,
            globals: Stream::new(gpu, wgpu::BufferUsages::UNIFORM),
            insts: Stream::new(gpu, wgpu::BufferUsages::VERTEX),
            chosen: Stream::new(gpu, wgpu::BufferUsages::INDEX),
            picked: vec![],
            ways: Ways::default(),
            sprite_insts: Stream::new(gpu, wgpu::BufferUsages::VERTEX),
            lamps: DataTexture::new(gpu),
            grid: DataTexture::new(gpu),
            joints: DataTexture::new(gpu),
            noise: Noise::new(gpu),
            shadow_atlas: gpu.target("shadows", (1, 1), DEPTH, 1),
            shadow_sampler,
            kept: Kept::default(),
            wipe: wipe(d),
            missed: false,
            sky: Sky::new(gpu),
            env_sampler,
            shroud: Cells::new(gpu, 1),
            shroud_sampler: crate::gpu::sampler(d, true, false),
            targets: None,
            ids: vec![],
            costs: vec![],
            id_sprites: vec![],
            id_depth: None,
            frame_bind: None,
            light_bind: None,
            blown: None,
        }
    }

    /// Normals, and depth as the fourth number: 0 where nothing is, if something wanted them.
    pub fn depth(&self) -> Option<&Target> {
        self.targets.as_ref()?.prepass.as_ref().map(|p| &p.0).filter(|t| t.texture.format() == wgpu::TextureFormat::Rgba16Float)
    }
    /// The finished light values.
    pub fn color(&self) -> &Target {
        &self.targets.as_ref().expect("drawn before").color
    }

    /// None: not made yet, and nothing can stand in for it.
    fn pipeline(&mut self, gpu: &Gpu, meshes: &Meshes, (material, skinned, mirrored): (MaterialId, bool, bool), pass: Pass, samples: u32) -> Option<wgpu::RenderPipeline> {
        let m = meshes.material(material);
        let holes = m.transparency == Transparency::Mask;
        let how = How {
            pass, skinned, mirrored, double_sided: m.double_sided,
            blend: pass == Pass::Veil || pass == Pass::Main && matches!(m.transparency, Transparency::Blend | Transparency::Add), holes: holes && pass == Pass::Shadow, soft: holes && pass == Pass::Main && soft_edges(gpu, samples), samples,
        };
        let key = Key { shader: m.shader, version: meshes.shaders.version(m.shader), how };
        if let Some(p) = self.pipelines.get(&key) {
            return Some(p.clone());
        }
        // The pick pass is asked for once, when something must be picked, so it is waited for.
        let Some(background) = self.background.as_mut().filter(|_| m.shader != DEFAULT && pass != Pass::Id) else {
            let p = mesh_pipeline(gpu, &self.pipeline_layouts, meshes.shaders.module(m.shader), how);
            self.pipelines.insert(key, p.clone());
            return Some(p);
        };
        background.ask(key, || {
            let (gpu, layouts, module) = (gpu.share(), self.pipeline_layouts.clone(), meshes.shaders.module(m.shader).clone());
            Box::new(move || mesh_pipeline(&gpu, &layouts, &module, how))
        });
        // Plain shading would turn mist, glass or water into solid slabs.
        if how.blend || matches!(pass, Pass::Veil | Pass::VeilDepth) {
            return None;
        }
        self.missed = true;
        let plain = Key { shader: DEFAULT, version: meshes.shaders.version(DEFAULT), how };
        Some(self.pipelines.entry(plain).or_insert_with(|| mesh_pipeline(gpu, &self.pipeline_layouts, meshes.shaders.module(DEFAULT), how)).clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_background(&mut self, on: bool) {
        if on != self.background.is_some() {
            self.background = if on { Background::new() } else { None };
        }
    }
    pub fn waiting(&self) -> usize {
        self.background.as_ref().map_or(0, Background::waiting)
    }
    /// Take what was made since the last picture.
    fn gather(&mut self) {
        if let Some(b) = &mut self.background {
            self.pipelines.extend(b.ready());
        }
    }

    /// What was drawn so far, for [`Pass3d::prepare`] the next time.
    pub fn used(&self, meshes: &Meshes) -> Vec<Recipe> {
        self.pipelines.keys().map(|k| {
            let (path, types) = meshes.shaders.named(k.shader);
            Recipe { shader: path.to_string(), params: types.to_string(), how: k.how }
        }).collect()
    }
    pub fn pipelines(&self) -> usize {
        self.pipelines.len()
    }

    /// Make pipelines on several threads. Shaders that no longer compile are left out; they are reported when something uses them.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare(&mut self, gpu: &Gpu, meshes: &mut Meshes, w: &mote_core::World, recipes: &[Recipe], told: &(dyn Fn(usize, usize) + Sync)) {
        let mut kinds: Vec<(&str, &str)> = recipes.iter().map(|r| (&*r.shader, &*r.params)).filter(|k| !k.0.is_empty()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let all = kinds.len() + recipes.len();
        let done = std::sync::atomic::AtomicUsize::new(0);
        let step = || told(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, all);
        meshes.shaders.prepare(&gpu.device, w, &kinds, &step);
        let shaders = &meshes.shaders;
        let soft = |h: &How| !h.soft || soft_edges(gpu, h.samples);
        let mut keys: Vec<Key> = recipes.iter().filter(|r| soft(&r.how) && gpu.msaa(r.how.samples) == r.how.samples)
            .filter_map(|r| shaders.find(&r.shader, &r.params).map(|shader| Key { shader, version: shaders.version(shader), how: r.how }))
            .filter(|k| !self.pipelines.contains_key(k)).collect();
        keys.sort_unstable_by_key(|k| (k.how, k.shader));
        keys.dedup();
        let made = together(&keys, |k| {
            let p = mesh_pipeline(gpu, &self.pipeline_layouts, shaders.module(k.shader), k.how);
            step();
            p
        });
        self.pipelines.extend(keys.into_iter().zip(made));
    }

    fn sprite_pipeline(&mut self, gpu: &Gpu, pass: Pass, depth_test: bool, samples: u32) -> wgpu::RenderPipeline {
        let (module, layout) = (&self.sprite_module, &self.sprite_layout.1[(pass != Pass::Main) as usize]);
        self.sprite_pipelines.entry((pass, depth_test, samples)).or_insert_with(|| {
            let a = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Uint32x4];
            let (entry_point, format) = match pass {
                Pass::Shadow => ("fs_shadow", None),
                Pass::Id => ("fs_id", Some(SCREEN)),
                _ => ("fs_main", Some(gpu.hdr)),
            };
            let targets = [format.map(|format| wgpu::ColorTargetState { format, blend: (pass == Pass::Main).then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })];
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sprite3d"),
                layout: Some(layout),
                vertex: wgpu::VertexState { module, entry_point: Some(if pass == Pass::Main { "vs_main" } else { "vs_plain" }), compilation_options: Default::default(), buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<SpriteInst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &a })] },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: Some(depth_state(pass, pass != Pass::Main, depth_test)),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module, entry_point: Some(entry_point), compilation_options: Default::default(), targets: if format.is_some() { &targets } else { &[] } }),
                multiview_mask: None,
                cache: None,
            })
        }).clone()
    }

    fn sky_pipeline(&mut self, gpu: &Gpu, samples: u32) -> wgpu::RenderPipeline {
        let (module, layout) = (&self.sky_module, &self.sky_layout);
        self.sky_pipelines.entry(samples).or_insert_with(|| {
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sky"),
                layout: Some(layout),
                vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: Some(depth_state(Pass::Main, false, true)),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module, entry_point: Some("fs_main"), compilation_options: Default::default(), targets: &[Some(gpu.hdr.into())] }),
                multiview_mask: None,
                cache: None,
            })
        }).clone()
    }

    /// Render everything into [`Pass3d::color`]. `post` turns normals and depth into occlusion.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, tex: &Textures, meshes: &Meshes, s: &mut Scene3d, size: (u32, u32), samples: u32, (shadow_resolution, cascades, reach): (u32, usize, f32), post: &mut crate::post::Post) -> Stats3d {
        self.gather();
        self.picked.clear();
        let f = Frustum::new(s.cam.view_proj);
        let see_through = |d: &Draw| matches!(meshes.material(d.material).transparency, Transparency::Blend | Transparency::Add);
        let reads_depth = gpu.hdr == wgpu::TextureFormat::Rgba16Float && s.draws.iter().any(|d| meshes.shaders.reads_depth(meshes.material(d.material).shader) && see_through(d) && f.sees(d.center, d.radius))
            || gpu.hdr == wgpu::TextureFormat::Rgba16Float && s.sprites.iter().any(|d| d.insts[0].info[0] & crate::scene3d::sprite_flag::SOFT != 0 && f.sees(d.center, d.radius));
        // Something mirrors the scene: it needs a picture of all that is solid, made before it is drawn itself.
        let mirrors = reads_depth && s.draws.iter().any(|d| meshes.shaders.mirrors(meshes.material(d.material).shader) && see_through(d) && f.sees(d.center, d.radius));
        let wants_prepass = s.env.ssao > 0.0 || reads_depth || s.depth_too && gpu.hdr == wgpu::TextureFormat::Rgba16Float;
        self.resize(gpu, size, samples, wants_prepass);
        let t = self.targets.as_mut().unwrap();
        t.solid = if mirrors { t.solid.take().or_else(|| Some(gpu.target("solid", size, gpu.hdr, 1))) } else { None };
        self.sky.bake(gpu, e, &s.env, s.suns.first().map(|x| (x.dir, x.color.max_element())), &self.env_sampler);

        s.lamps.sort_by(|a, b| {
            let near = |l: &crate::scene3d::Lamp| l.pos.distance(s.cam.pos) - l.range;
            near(a).total_cmp(&near(b))
        });
        s.lamps.truncate(MAX_LAMPS);
        let (views, shadow, kept) = self.plan_shadows(gpu, meshes, s, &f, shadow_resolution, cascades.clamp(1, CASCADES), reach);
        let (lamp_data, grid_data) = lights(s, &shadow);
        let mut stats = Stats3d { shadow_maps: views.len() as u32, ..Default::default() };

        // Opaque things in an order that puts equal ones together.
        let opaque = |d: &Draw| !see_through(d);
        let mut order: Vec<u32> = (0..s.draws.len() as u32).filter(|i| opaque(&s.draws[*i as usize])).collect();
        order.sort_by_cached_key(|i| {
            let d = &s.draws[*i as usize];
            (meshes.material(d.material).shader, d.skinned, d.mirrored, d.material, d.mesh, d.part.start, d.part.end)
        });
        let mut insts: Vec<MeshInst> = Vec::with_capacity(s.draws.len());
        let mut sprite_insts: Vec<SpriteInst> = vec![];
        let mut sprite_ranges = vec![];
        for d in &s.sprites {
            let first = sprite_insts.len() as u32;
            sprite_insts.extend(&d.insts);
            sprite_ranges.push(first..sprite_insts.len() as u32);
        }

        // Shadow maps.
        let mut shadow_views = vec![];
        // From here on these are maps of kept lamps, six or one for each job.
        let mut owners = kept.iter().flat_map(|j| self.kept.slot(j.slot).faces.iter().map(move |_| j)).collect::<Vec<_>>().into_iter();
        let ours = views.len() - owners.len();
        for (i, (m, tile, center, radius)) in views.iter().enumerate() {
            let f = Frustum::new(*m);
            if i >= ours {
                let job = owners.next().unwrap();
                // As exact as the map is at half the reach, however far away the camera is.
                let off = *radius / tile[2] as f32;
                self.missed = false;
                let calls = self.calls(gpu, meshes, s, &job.casters, Pass::Shadow, 1, &mut insts, Some((off, 0.0)), &Eye { frustum: &f, from: From::Point(*center), hidden: &|_, _| false }, |d| opaque(d) && f.sees(d.center, d.radius));
                if self.missed {
                    self.kept.redo(job.slot);
                }
                shadow_views.push(ViewCalls { tile: *tile, calls, sprites: vec![] });
                continue;
            }
            // Casters between a sun and its slice of the view count too; they are clamped by range.
            let sees = |c: Vec3, r: f32| f.sees(c, r) && (*radius == 0.0 || c.distance(*center) < radius + r);
            // Size of a texel of the sun's maps in metres; lamps are near what they light.
            let texel = if *radius == 0.0 { 2.0 / m.row(0).truncate().length() / tile[2] as f32 } else { 0.0 };
            let coarse = Some((texel * s.env.coarse, SHADE_ERROR));
            // On rough settings small things lose their shadows sooner than large ones their shape.
            let small = texel * s.env.coarse.powf(1.5);
            let from = if *radius == 0.0 { From::Along(-s.suns[0].dir.normalize_or(Vec3::Y)) } else { From::Point(*center) };
            let eye = Eye { frustum: &f, from, hidden: &|_, _| false };
            let calls = self.calls(gpu, meshes, s, &order, Pass::Shadow, 1, &mut insts, coarse, &eye, |d| d.casts && (!d.unseen || *radius > 0.0) && sees(d.center, d.radius) && (d.skinned || size_of_copy(meshes, d) > small));
            let mut sprites = vec![];
            for (d, r) in s.sprites.iter().zip(&sprite_ranges).filter(|(d, _)| d.casts && sees(d.center, d.radius)) {
                sprites.push(self.sprite_call(gpu, tex, d, r.clone(), Pass::Shadow, 1));
            }
            shadow_views.push(ViewCalls { tile: *tile, calls, sprites });
        }

        order.retain(|i| !s.draws[*i as usize].unseen);

        // What the camera sees.
        let surface = if meshes.wire() { Pass::Wire } else { Pass::Main };
        // What stands between the camera and the places that should stay in sight.
        let places: Vec<(Vec3, f32)> = s.cam.reveal.iter().filter(|r| r.w > 0.0).map(|r| (r.truncate(), r.w)).collect();
        let hides = |c: Vec3, r: f32| {
            places.iter().any(|(to, wide)| {
                let (p, dir, far) = if s.cam.orthogonal { (c - *to, s.cam.forward, 0.0) } else { (c - s.cam.pos, (*to - s.cam.pos).normalize_or(s.cam.forward), to.distance(s.cam.pos)) };
                let along = p.dot(dir);
                along - r < far && (p - dir * along).length() < r + wide * VEIL_REACH
            })
        };
        // Houses that open for someone hide nothing.
        let covers = crate::covers::Covers::new(&s.cam, s.solids.iter().filter(|b| !hides(b.center(), b.radius())));
        let hidden = |c: Vec3, r: f32| covers.hides(c, r);
        let eye = Eye { frustum: &f, from: if s.cam.orthogonal { From::Along(s.cam.forward) } else { From::Point(s.cam.pos) }, hidden: &hidden };
        let mut main = self.calls(gpu, meshes, s, &order, surface, samples, &mut insts, None, &eye, |d| f.sees(d.center, d.radius) && !covers.hides(d.center, d.radius));
        // What is near first: it spares the light of what it hides.
        main.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        let prepass = if !wants_prepass {
            vec![]
        } else if self.ways.depth_error > 1.0 && surface == Pass::Main && !s.depth_too {
            // What occlusion and shores read may be coarser than the picture, and what is smaller than that does not matter.
            let k = self.ways.depth_error;
            let mut calls = self.calls(gpu, meshes, s, &order, Pass::Prepass, 1, &mut insts, Some((0.0, k)), &eye, |d| f.sees(d.center, d.radius) && !covers.hides(d.center, d.radius) && (d.skinned || size_of_copy(meshes, d) > d.off * k));
            calls.sort_by(|a, b| a.depth.total_cmp(&b.depth));
            calls
        } else {
            self.again(gpu, meshes, &main, Pass::Prepass)
        };
        let veil = if places.is_empty() || surface == Pass::Wire {
            vec![]
        } else {
            self.calls(gpu, meshes, s, &order, Pass::Veil, samples, &mut insts, None, &eye, |d| meshes.shaders.veils(meshes.material(d.material).shader) && f.sees(d.center, d.radius) && hides(d.center, d.radius))
        };
        let veil_depth: Vec<Call> = veil.iter().filter_map(|c| Some(Call { pipeline: self.pipeline(gpu, meshes, (c.material, c.skinned, c.mirrored), Pass::VeilDepth, samples)?, ..c.clone() })).collect();
        // See-through things behind the veil come before it.
        let behind = places.iter().map(|(to, _)| (*to - s.cam.pos).dot(s.cam.forward)).fold(f32::MAX, f32::min) - 4.0;
        let mut late: Vec<(f32, Late)> = vec![];
        let see_through: Vec<u32> = (0..s.draws.len() as u32).filter(|i| !opaque(&s.draws[*i as usize]) && !s.draws[*i as usize].unseen && f.sees(s.draws[*i as usize].center, s.draws[*i as usize].radius)).collect();
        for i in &see_through {
            let depth = s.draws[*i as usize].depth;
            late.extend(self.calls(gpu, meshes, s, &[*i], surface, samples, &mut insts, None, &eye, |_| true).into_iter().map(|c| (depth, Late::Mesh(c))));
        }
        let mut sprite_calls = vec![];
        for (d, r) in s.sprites.iter().zip(&sprite_ranges).filter(|(d, _)| f.sees(d.center, d.radius)) {
            // Things without a depth test go on top of everything.
            let depth = if d.depth_test { d.depth } else { d.depth - 1e9 };
            late.push((depth, Late::Sprite(sprite_calls.len())));
            sprite_calls.push(self.sprite_call(gpu, tex, d, r.clone(), Pass::Main, samples));
        }
        late.sort_by(|a, b| b.0.total_cmp(&a.0));

        // The same again for picking, if someone asks. See-through things write depth there.
        self.ids = main.iter().chain(late.iter().filter_map(|(_, l)| if let Late::Mesh(c) = l { Some(c) } else { None })).cloned().collect();
        self.id_sprites = sprite_calls.clone();
        self.id_sprites.sort_by(|a, b| b.depth.total_cmp(&a.depth));

        // Upload.
        // Gusts and clouds go on from where they are when the wind changes. Speed times time would throw them far away.
        let blown = self.blown.map_or(s.env.wind * s.time, |(way, until)| way + s.env.wind * (s.time - until));
        self.blown = Some((blown, s.time));
        let mut globals = self.globals(s, size, &shadow, soft_edges(gpu, samples), blown);
        let mut bytes: Vec<u8> = vec![];
        let mut put = |g: &Globals| {
            bytes.extend_from_slice(bytemuck::bytes_of(g));
            bytes.resize(bytes.len().next_multiple_of(stride() as usize), 0);
        };
        put(&globals);
        // What opens for the camera still casts its whole shadow, or lets some of the sun through: then it opens along
        // the light instead of along the view.
        let (reveal, camera, forward) = (globals.reveal, globals.camera, globals.forward);
        for v in &views {
            let sun = (v.3 == 0.0 && s.cam.reveal_light > 0.0).then(|| -Vec3::from_slice(&globals.suns[0][0][..3]).normalize_or(Vec3::Y));
            (globals.reveal, globals.camera, globals.forward) = match sun {
                Some(dir) => (reveal, (s.cam.pos - dir * 1000.0).extend(camera[3]).into(), dir.extend(1.0).into()),
                None => ([[0.0; 4]; REVEALS], camera, forward),
            };
            globals.origin[3] = s.cam.reveal_light;
            globals.view_proj = v.0.to_cols_array_2d();
            put(&globals);
        }
        if let Some(x) = &s.shroud {
            self.shroud.write(gpu, &x.map);
        }
        self.globals.write(gpu, &bytes);
        self.insts.write(gpu, bytemuck::cast_slice(&insts));
        self.chosen.write(gpu, bytemuck::cast_slice(&self.picked));
        self.sprite_insts.write(gpu, bytemuck::cast_slice(&sprite_insts));
        self.lamps.write(gpu, &mut lamp_data.clone());
        self.grid.write(gpu, &mut grid_data.clone());
        if s.joints.len() > DataTexture::capacity(gpu) {
            s.joints.truncate(DataTexture::capacity(gpu));
        }
        self.joints.write(gpu, &mut s.joints);
        let size1 = std::num::NonZeroU64::new(size_of::<Globals>() as u64);
        let frame_with = |solid: &wgpu::TextureView| gpu.bind(&self.layouts[0], &[wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.globals.buffer, offset: 0, size: size1 }), wgpu::BindingResource::TextureView(&self.joints.view), wgpu::BindingResource::TextureView(solid), wgpu::BindingResource::TextureView(&self.noise.grid.view), wgpu::BindingResource::TextureView(&self.noise.layers.view), wgpu::BindingResource::Sampler(&self.noise.sampler), wgpu::BindingResource::TextureView(&self.shroud.view), wgpu::BindingResource::Sampler(&self.shroud_sampler)]);
        let frame = frame_with(&self.nothing.view);
        let frame_late = self.targets.as_ref().and_then(|t| t.prepass.as_ref()).map_or_else(|| frame.clone(), |p| frame_with(&p.0.view));

        let tris = |c: &Call| (c.part.len() as u32 / 3) as u64 * c.range.len() as u64;
        let cost = |c: &Call, shadow| Cost { pick: insts[c.range.start as usize].ids[0], mesh: c.mesh, copies: c.range.len() as u32, triangles: tris(c), shadow };
        self.costs.clear();
        self.costs.extend(self.ids.iter().map(|c| cost(c, false)));
        self.costs.extend(shadow_views.iter().flat_map(|v| &v.calls).map(|c| cost(c, true)));
        // Draw.
        let mut count = |c: &Call| {
            stats.draws += 1;
            stats.instances += c.range.len() as u32;
            stats.triangles += tris(c);
        };
        let mut shadow_triangles = 0;
        if !views.is_empty() {
            // Kept maps stay, so only the tiles that are drawn are emptied.
            let wiped = shadow.kept;
            let mut p = depth_pass(e, "shadows", &self.shadow_atlas.view, if wiped { None } else { Some(1.0) });
            for (i, v) in shadow_views.iter().enumerate() {
                let [x, y, n] = v.tile.map(|v| v as f32);
                p.set_viewport(x, y, n, n, 0.0, 1.0);
                p.set_scissor_rect(v.tile[0], v.tile[1], v.tile[2], v.tile[2]);
                if wiped {
                    p.set_pipeline(&self.wipe);
                    p.draw(0..3, 0..1);
                }
                p.set_bind_group(0, &frame, &[(i as u32 + 1) * stride() as u32]);
                v.calls.iter().for_each(&mut count);
                shadow_triangles += v.calls.iter().map(tris).sum::<u64>();
                self.run(&mut p, meshes, v.calls.iter());
                self.run_sprites(&mut p, v.sprites.iter());
            }
        }
        gpu.stamp(e, crate::timing::Moment::Shadows);
        let white = &tex.get(crate::textures::WHITE).view;
        let mut occlusion = white.clone();
        let t = self.targets.as_ref().unwrap();
        if let Some((normals, depth)) = &t.prepass {
            {
                let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("normals"),
                    color_attachments: &[color_attachment(&normals.view, Some(wgpu::Color::TRANSPARENT))],
                    depth_stencil_attachment: Some(depth_attachment(&depth.view, 0.0)),
                    ..Default::default()
                });
                p.set_bind_group(0, &frame, &[0]);
                prepass.iter().for_each(&mut count);
                self.run(&mut p, meshes, prepass.iter());
            }
            if s.env.ssao > 0.0 {
                occlusion = post.ssao(gpu, e, normals, &s.cam, s.env.ssao);
            }
        }
        let lighting_with = |occlusion: &wgpu::TextureView| gpu.bind(&self.layouts[1], &[wgpu::BindingResource::TextureView(&self.lamps.view), wgpu::BindingResource::TextureView(&self.grid.view), wgpu::BindingResource::TextureView(&self.shadow_atlas.view), wgpu::BindingResource::Sampler(&self.shadow_sampler), wgpu::BindingResource::TextureView(&self.sky.env_view), wgpu::BindingResource::TextureView(&self.sky.irradiance.view), wgpu::BindingResource::Sampler(&self.env_sampler), wgpu::BindingResource::TextureView(occlusion)]);
        let lighting = lighting_with(&occlusion);
        let lighting_mirror = self.targets.as_ref().and_then(|t| t.solid.as_ref()).map(|t| lighting_with(&t.view));
        let sky = self.sky_pipeline(gpu, samples);
        {
            let t = self.targets.as_ref().unwrap();
            let many = t.color_ms.is_some();
            let mut color = color_attachment(t.color_ms.as_ref().map_or(&t.color.view, |t| &t.view), Some(wgpu::Color::BLACK)).unwrap();
            if many {
                color.resolve_target = Some(&t.color.view);
                color.ops.store = if t.solid.is_some() { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard };
            }
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("scene"), color_attachments: &[Some(color.clone())], depth_stencil_attachment: Some(depth_attachment(&t.depth.view, 0.0)), ..Default::default() });
            p.set_bind_group(0, &frame_late, &[0]);
            p.set_bind_group(2, &lighting, &[]);
            main.iter().for_each(&mut count);
            self.run(&mut p, meshes, main.iter());
            p.set_pipeline(&sky);
            p.set_bind_group(1, &self.empty_material, &[]);
            p.draw(0..3, 0..1);
            if let (Some(solid), Some(lighting)) = (&t.solid, &lighting_mirror) {
                // Go on where it was left, now that there is a picture of it to look at. It travels with the occlusion:
                // 16 textures are all that a pipeline may have in a browser.
                drop(p);
                post.solid(gpu, e, &t.color, &occlusion, solid);
                color.ops.load = wgpu::LoadOp::Load;
                if many {
                    color.ops.store = wgpu::StoreOp::Discard;
                }
                let mut depth = depth_attachment(&t.depth.view, 0.0);
                depth.depth_ops = Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store });
                p = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("see-through"), color_attachments: &[Some(color)], depth_stencil_attachment: Some(depth), ..Default::default() });
                p.set_bind_group(0, &frame_late, &[0]);
                p.set_bind_group(2, lighting, &[]);
            }
            let first = if veil.is_empty() { 0 } else { late.partition_point(|(depth, _)| *depth > behind) };
            for (part, over) in [(&late[..first], true), (&late[first..], false)] {
                for (_, l) in part {
                    match l {
                        Late::Mesh(c) => {
                            count(c);
                            self.run(&mut p, meshes, std::iter::once(c));
                        }
                        Late::Sprite(i) => self.run_sprites(&mut p, std::iter::once(&sprite_calls[*i])),
                    }
                }
                if over {
                    for calls in [&veil_depth, &veil] {
                        calls.iter().for_each(&mut count);
                        self.run(&mut p, meshes, calls.iter());
                    }
                }
            }
        }
        stats.shadow_triangles = shadow_triangles;
        stats.draws += 1 + sprite_calls.len() as u32;
        stats.instances += sprite_calls.iter().map(|c| c.range.len() as u32).sum::<u32>();
        self.frame_bind = Some(frame);
        self.light_bind = Some(lighting);
        stats
    }

    /// Draw the pick ids of the last frame into `target`.
    pub fn draw_ids(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, meshes: &Meshes, target: &Target, area: [u32; 4]) {
        // These shaders are only made here: games never need them, and browsers take long to translate each.
        let ids = std::mem::take(&mut self.ids);
        self.ids = self.again(gpu, meshes, &ids, Pass::Id);
        for i in 0..self.id_sprites.len() {
            self.id_sprites[i].pipeline = self.sprite_pipeline(gpu, Pass::Id, self.id_sprites[i].depth_test, 1);
        }
        self.id_depth = Some(gpu.target("id depth", target.size, DEPTH, 1));
        let (Some(frame), Some(light), Some(depth)) = (&self.frame_bind, &self.light_bind, &self.id_depth) else { return };
        let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("ids"), color_attachments: &[color_attachment(&target.view, None)], depth_stencil_attachment: Some(depth_attachment(&depth.view, 0.0)), ..Default::default() });
        p.set_viewport(area[0] as f32, area[1] as f32, area[2] as f32, area[3] as f32, 0.0, 1.0);
        p.set_bind_group(2, light, &[]);
        p.set_bind_group(0, frame, &[0]);
        self.run(&mut p, meshes, self.ids.iter());
        self.run_sprites(&mut p, self.id_sprites.iter());
    }

    /// Depths that belong to the last `draw_ids`.
    pub fn id_depth(&self) -> Option<&Target> {
        self.id_depth.as_ref()
    }

    fn run<'a>(&self, p: &mut wgpu::RenderPass, meshes: &Meshes, calls: impl Iterator<Item = &'a Call>) {
        for c in calls {
            let m = meshes.mesh(c.mesh);
            p.set_pipeline(&c.pipeline);
            p.set_bind_group(1, &meshes.material(c.material).bind, &[]);
            p.set_vertex_buffer(0, m.vertices.slice(..));
            p.set_vertex_buffer(1, self.insts.buffer.slice(..));
            if let Some(s) = &m.skin {
                p.set_vertex_buffer(2, s.slice(..));
            }
            let (indices, part) = match (&m.lines, c.wire) {
                (Some((lines, count)), true) => (lines, 0..*count),
                _ if c.chosen => (&self.chosen.buffer, c.part.clone()),
                _ => (&m.indices, c.part.clone()),
            };
            p.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            p.draw_indexed(part, 0, c.range.clone());
        }
    }

    fn run_sprites<'a>(&self, p: &mut wgpu::RenderPass, calls: impl Iterator<Item = &'a SpriteCall>) {
        for c in calls {
            p.set_pipeline(&c.pipeline);
            p.set_bind_group(1, &c.bind, &[]);
            p.set_vertex_buffer(0, self.sprite_insts.buffer.slice(..));
            p.draw(0..4, c.range.clone());
        }
    }

    fn sprite_call(&mut self, gpu: &Gpu, tex: &Textures, d: &crate::scene3d::SpriteDraw, range: Range<u32>, pass: Pass, samples: u32) -> SpriteCall {
        let bind = gpu.bind(&self.sprite_layout.0, &[wgpu::BindingResource::TextureView(&tex.get(d.tex.id).view), wgpu::BindingResource::Sampler(tex.sampler(d.tex.linear, false))]);
        SpriteCall { range, bind, pipeline: self.sprite_pipeline(gpu, pass, d.depth_test, samples), depth: d.depth, depth_test: d.depth_test }
    }

    /// The same things in another pass.
    fn again(&mut self, gpu: &Gpu, meshes: &Meshes, calls: &[Call], pass: Pass) -> Vec<Call> {
        calls.iter().filter_map(|c| Some(Call { pipeline: self.pipeline(gpu, meshes, (c.material, c.skinned, c.mirrored), pass, 1)?, wire: false, ..c.clone() })).collect()
    }

    /// Append the instances of all draws that pass `keep`, merging equal neighbours.
    #[allow(clippy::too_many_arguments)]
    /// `shade`: for shadow maps, metres by which shapes may be off there at least, and how many times more than for the
    /// picture.
    fn calls(&mut self, gpu: &Gpu, meshes: &Meshes, s: &Scene3d, order: &[u32], pass: Pass, samples: u32, insts: &mut Vec<MeshInst>, shade: Option<(f32, f32)>, eye: &Eye, keep: impl Fn(&Draw) -> bool) -> Vec<Call> {
        let mut out: Vec<Call> = vec![];
        let mut last: Option<&Draw> = None;
        for d in order.iter().map(|i| &s.draws[*i as usize]).filter(|d| keep(d)) {
            let n = insts.len() as u32;
            let patches = if self.ways.patches && d.many.is_none() && !d.skinned && !d.fixed && pass != Pass::Wire { meshes.mesh(d.mesh).chunks.get(d.chunk as usize).and_then(|c| c.patches.as_ref()) } else { None };
            let moves = meshes.shaders.moves(meshes.material(d.material).shader);
            if let Some(p) = patches.filter(|_| moves.is_finite()) {
                let first = self.picked.len() as u32;
                let place = Place { rows: d.inst.m, scale: d.scale, moves };
                // As for the whole, but for the distance of each part of it.
                let k = d.off / s.cam.allows(d.center, d.radius, 1.0).max(1e-9);
                let off = |c: Vec3, r: f32| {
                    let off = s.cam.allows(c, r, k);
                    shade.map_or(off, |(m, times)| (off * times).max(m * SHADE_TEXELS))
                };
                p.choose(eye, &place, meshes.material(d.material).double_sided, off, &mut self.picked);
                let part = first..self.picked.len() as u32;
                if part.is_empty() {
                    continue;
                }
                match (last, out.last_mut()) {
                    // The next chunk of the same thing.
                    (Some(l), Some(c)) if c.chosen && (l.mesh, l.material, l.mirrored) == (d.mesh, d.material, d.mirrored) && bytemuck::bytes_of(&l.inst) == bytemuck::bytes_of(&d.inst) => (c.part.end, c.depth) = (part.end, c.depth.min(d.depth)),
                    _ => {
                        let Some(pipeline) = self.pipeline(gpu, meshes, (d.material, d.skinned, d.mirrored), pass, samples) else {
                            self.missed = true;
                            last = None;
                            continue;
                        };
                        insts.push(d.inst);
                        out.push(Call { pipeline, mesh: d.mesh, part, material: d.material, skinned: false, mirrored: d.mirrored, range: n..n + 1, wire: false, chosen: true, depth: d.depth });
                    }
                }
                last = Some(d);
                continue;
            }
            match &d.many {
                Some(f) => insts.extend(f.insts[f.range.clone()].iter().map(|i| MeshInst { ids: d.inst.ids, ..*i })),
                None => insts.push(d.inst),
            }
            let end = insts.len() as u32;
            // The edges of shadows are soft: single tiles of a roof need not be drawn into each.
            let simple = shade.and_then(|(m, k)| Some(meshes.mesh(d.mesh).chunks.get(d.chunk as usize)?.simplest((d.off * k).max(m * SHADE_TEXELS) / d.scale)));
            let part = simple.as_ref().unwrap_or(&d.part);
            match (last, out.last_mut()) {
                (Some(l), Some(c)) if !c.chosen && (l.mesh, &c.part, l.material, l.skinned, l.mirrored) == (d.mesh, part, d.material, d.skinned, d.mirrored) => (c.range.end, c.depth) = (end, c.depth.min(d.depth)),
                _ => {
                    // The next one asks again, and must not join the call before this one.
                    let Some(pipeline) = self.pipeline(gpu, meshes, (d.material, d.skinned, d.mirrored), pass, samples) else {
                        self.missed = true;
                        last = None;
                        continue;
                    };
                    out.push(Call { pipeline, mesh: d.mesh, part: part.clone(), material: d.material, skinned: d.skinned, mirrored: d.mirrored, range: n..end, wire: pass == Pass::Wire, chosen: false, depth: d.depth });
                }
            }
            last = Some(d);
        }
        out
    }

    fn resize(&mut self, gpu: &Gpu, size: (u32, u32), samples: u32, prepass: bool) {
        let fits = self.targets.as_ref().is_some_and(|t| t.size == size && t.samples == samples && t.prepass.is_some() == prepass);
        if !fits {
            self.targets = Some(Targets {
                size,
                samples,
                color_ms: (samples > 1).then(|| gpu.target("scene ms", size, gpu.hdr, samples)),
                color: gpu.target("scene", size, gpu.hdr, 1),
                depth: gpu.target("depth", size, DEPTH, samples),
                solid: None,
                prepass: prepass.then(|| (gpu.target("normals", size, gpu.hdr, 1), gpu.target("prepass depth", size, DEPTH, 1))),
            });
        }
    }

    /// Decide which shadow maps to draw and where they go in the atlas. Views come as matrix,
    /// tile, and the sphere that casters must touch along the light (radius 0: use the matrix).
    #[allow(clippy::too_many_arguments)]
    fn plan_shadows(&mut self, gpu: &Gpu, meshes: &Meshes, s: &Scene3d, view: &Frustum, resolution: u32, cascades: usize, reach: f32) -> (Vec<(Mat4, [u32; 3], Vec3, f32)>, ShadowPlan, Vec<kept::Job>) {
        let mut plan = ShadowPlan { cascades: [Mat4::IDENTITY; CASCADES], info: [[0.0; 4]; CASCADES], distance: 0.0, texel: 1.0, first: vec![None; s.lamps.len()], faces: vec![], cell: 1, small: 1, kept: false, from: vec![None; s.lamps.len()] };
        let mut views = vec![];
        let sun = s.suns.first().and_then(|x| x.shadow.map(|d| (x.dir, d)));
        // Nearest lamps first; 64 faces at most.
        let mut faces = 0;
        for (i, l) in s.lamps.iter().enumerate().filter(|(_, l)| l.shadow && !l.kept) {
            let n = if l.spot.is_some() { 1 } else { 6 };
            if faces + n <= 64 {
                plan.first[i] = Some(faces);
                faces += n;
            }
        }
        let keeps = s.lamps.iter().filter(|l| l.shadow && l.kept).count();
        if sun.is_none() && faces + keeps as u32 == 0 {
            return (views, plan, vec![]);
        }
        let r = resolution.clamp(256, gpu.max_texture / 2);
        let size = if sun.is_some() { r * 2 } else { r };
        // Kept maps lie below, in rows of small tiles. There is room for a dozen lamps more at a time.
        plan.small = (r / 4).clamp(64, 256);
        let columns = size / plan.small;
        let rows = |lamps: usize| (lamps as u32 * 6).div_ceil(columns) * plan.small;
        let room = (1..).map(|k| (k * 12).min(kept::MOST)).find(|n| *n >= keeps.min(kept::MOST)).unwrap();
        let deep = if keeps == 0 { size } else { size + rows(room) }.min(gpu.max_texture);
        let old = self.shadow_atlas.size;
        if old.0 != size || old.1 < deep {
            self.shadow_atlas = gpu.target("shadows", (size, deep), DEPTH, 1);
            self.kept.forget();
        }
        let deep = self.shadow_atlas.size.1;
        let room = ((deep - size) / plan.small * columns / 6) as usize;
        plan.kept = deep > size;
        plan.texel = 1.0 / size as f32;
        if let Some((dir, distance)) = sun {
            let c = &s.cam;
            // Nothing is spent on empty air in front of the camera. In steps, so that edges keep still while it moves.
            let nearest = s.draws.iter().filter(|d| view.sees(d.center, d.radius)).map(|d| nearest(meshes, c, d)).fold(c.far * 0.5, f32::min);
            // However far away all of it is, the nearest things keep their shadows: seen from high above, a town without
            // any would look like a toy.
            let end = (distance * reach).max(nearest * 2.0).min(c.far);
            let near = c.near.max(2f32.powf((nearest.max(1e-3).log2() * 2.0).floor() / 2.0)).min(end * 0.7);
            let start = near.max(end * 0.004);
            plan.distance = end;
            let look = look_to_mat4(Vec3::ZERO, -dir, if dir.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y });
            // Depth range along the light that holds every caster.
            let (lo, hi) = s.draws.iter().map(|d| (d.center, d.radius)).chain(s.sprites.iter().map(|d| (d.center, d.radius))).fold((f32::MAX, f32::MIN), |(lo, hi), (p, r)| {
                let z = look.transform_point3(p).z;
                (lo.min(z - r), hi.max(z + r))
            });
            let mut from = near;
            for i in 0..cascades {
                let k = (i + 1) as f32 / cascades as f32;
                let to = (start * (end / start).powf(k)) * 0.7 + (start + (end - start) * k) * 0.3;
                // The next cascade begins inside this one, so they can blend.
                let corners = c.corners(from * 0.85, to);
                let center = corners.iter().sum::<Vec3>() / 8.0;
                let radius = (corners.iter().map(|p| p.distance(center)).fold(0.0, f32::max) * 16.0).ceil() / 16.0;
                let half = radius * (1.0 + 8.0 / r as f32);
                let step = 2.0 * half / r as f32;
                // Moving in whole texels keeps the edges still while the camera moves.
                let q = look.transform_point3(center);
                let q = Vec3::new((q.x / step).floor() * step, (q.y / step).floor() * step, q.z);
                let (near, far) = (-(hi.max(q.z - radius) + 0.1), -(lo.min(q.z + radius).max(q.z - radius - 1.0) - 0.1));
                let m = directx::orthographic(q.x - half, q.x + half, q.y - half, q.y + half, near, far.max(near + 0.1)) * look;
                let tile = [(i as u32 % 2) * r, (i as u32 / 2) * r, r];
                let place = Vec4::new(tile[0] as f32, tile[1] as f32, r as f32, r as f32) / size as f32;
                plan.cascades[i] = Mat4::from_scale(Vec3::new(1.0, size as f32 / deep as f32, 1.0)) * Mat4::from_translation(Vec3::new(place.x + place.z / 2.0, place.y + place.w / 2.0, 0.0)) * Mat4::from_scale(Vec3::new(place.z / 2.0, -place.w / 2.0, 1.0)) * m;
                plan.info[i] = [to, step, 0.0, 0.0];
                views.push((m, tile, Vec3::ZERO, 0.0));
                from = to;
            }
            // Maps that are left out end where the last one does: the shader never gets to them.
            for i in cascades..CASCADES {
                (plan.cascades[i], plan.info[i]) = (plan.cascades[cascades - 1], plan.info[cascades - 1]);
            }
        }
        if faces > 0 {
            let grid = (1..=8).find(|g| g * g >= faces).unwrap_or(8);
            let cell = r / grid;
            plan.cell = cell;
            let corner = if sun.is_some() { [r, r] } else { [0, 0] };
            for (i, l) in s.lamps.iter().enumerate() {
                let Some(first) = plan.first[i] else { continue };
                for (k, m) in lamp_faces(l, cell).into_iter().enumerate() {
                    let n = first + k as u32;
                    let tile = [corner[0] + n % grid * cell, corner[1] + n / grid * cell, cell];
                    plan.faces.push((m, part(tile, size, deep)));
                    views.push((m, tile, l.pos, l.range));
                }
            }
        }
        if keeps == 0 {
            return (views, plan, vec![]);
        }
        let cell = plan.small;
        let tile = |n: u32| [n % columns * cell, size + n / columns * cell, cell];
        let (slots, jobs) = self.kept.plan(&s.lamps, &s.draws, s.time, room, |l| lamp_faces(l, cell));
        for (i, index) in slots.into_iter().enumerate() {
            let Some(index) = index else { continue };
            let slot = self.kept.slot(index);
            (plan.first[i], plan.from[i]) = (Some(plan.faces.len() as u32), Some(slot.pos));
            plan.faces.extend(slot.faces.iter().zip(index as u32 * 6..).map(|(m, n)| (*m, part(tile(n), size, deep))));
        }
        for j in &jobs {
            let l = &s.lamps[j.lamp];
            views.extend(self.kept.slot(j.slot).faces.iter().zip(j.slot as u32 * 6..).map(|(m, n)| (*m, tile(n), l.pos, l.range)));
        }
        (views, plan, jobs)
    }

    fn globals(&self, s: &Scene3d, (w, h): (u32, u32), plan: &ShadowPlan, soft: bool, blown: Vec2) -> Globals {
        let (c, e) = (&s.cam, &s.env);
        let rgb = |c: Vec3, w: f32| -> [f32; 4] { c.extend(w).into() };
        let mut suns = [[[0.0; 4]; 2]; 4];
        for (i, x) in s.suns.iter().enumerate() {
            suns[i] = [rgb(x.dir, (i == 0 && x.shadow.is_some()) as u32 as f32), rgb(x.color, 0.0)];
        }
        let range = grid_range(c);
        let sky = |c: Vec3, shows: f32| rgb(e.untonemap(c), shows);
        // Those that are there come first: every pixel goes through them until the first that is not.
        let mut open = [(Vec4::ZERO, 0.0); REVEALS];
        let there = c.reveal.into_iter().zip(c.open).filter(|(to, open)| to.w > 0.0 && *open > 0.0);
        open.iter_mut().zip(there).for_each(|(to, from)| *to = from);
        Globals {
            view_proj: c.view_proj.to_cols_array_2d(),
            view: c.view.to_cols_array_2d(),
            inv_view_proj: c.view_proj.inverse().to_cols_array_2d(),
            camera: rgb(c.pos, s.time),
            forward: rgb(c.forward, c.orthogonal as u32 as f32),
            viewport: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
            ambient: rgb(e.ambient.unwrap_or_default() * e.ambient_energy, e.ambient.is_some() as u32 as f32),
            env: [e.ambient_energy, (ENV_LEVELS - 1) as f32, (e.ssao > 0.0) as u32 as f32, e.sky as f32],
            fog: rgb(e.untonemap(e.fog_color), e.fog_density),
            fog_height: [e.fog_height - c.origin.y, e.fog_height_density, plan.distance, plan.texel],
            sky_top: sky(if e.sky == 0 { e.color } else { e.top }, e.sky_shows.x),
            sky_horizon: sky(e.horizon, e.sky_shows.z),
            ground: sky(e.ground, e.sky_shows.y),
            counts: [s.suns.len() as u32, GRID[0], GRID[1], GRID[2]],
            grid: [range.0, range.1, soft as u32 as f32, c.reveal_light],
            haze: [e.fog_sky, blown.x, blown.y, 0.0],
            origin: rgb(c.origin, 1.0),
            wind: [e.wind.x, e.wind.y, e.clouds, e.wetness],
            suns,
            cascades: plan.cascades.map(|m| m.to_cols_array_2d()),
            cascade_info: plan.info,
            reveal: open.map(|o| o.0.into()),
            open: std::array::from_fn(|i| std::array::from_fn(|k| open[i * 4 + k].1)),
            shroud: s.shroud.as_ref().map_or([[0.0; 4]; 4], |x| {
                let at = x.map.corner - c.origin;
                [[at.x, at.z, 1.0 / (x.map.cell * x.map.size as f32), x.strength], rgb(e.untonemap(x.unknown), x.seen_light), rgb(x.memory, x.memory_saturation), [x.seen_saturation, x.fray, x.high, x.lights]]
            }),
        }
    }
}

struct ShadowPlan {
    cascades: [Mat4; CASCADES],
    info: [[f32; 4]; CASCADES],
    distance: f32,
    texel: f32,
    /// First face of each lamp with a shadow.
    first: Vec<Option<u32>>,
    faces: Vec<(Mat4, Vec4)>,
    cell: u32,
    /// Size of a tile for a kept map, and whether there are any.
    small: u32,
    kept: bool,
    /// For lamps with kept maps, from where those were drawn.
    from: Vec<Option<Vec3>>,
}

/// A tile as part of the whole atlas.
fn part([x, y, n]: [u32; 3], w: u32, h: u32) -> Vec4 {
    let (w, h) = (w as f32, h as f32);
    Vec4::new(x as f32 / w, y as f32 / h, n as f32 / w, n as f32 / h)
}

/// The view of each shadow map of a lamp, for maps of `cell` texels.
fn lamp_faces(l: &Lamp, cell: u32) -> Vec<Mat4> {
    // A little more than needed, for the filter at the edges.
    let wide = 1.0 + 7.0 / cell as f32;
    let near = (l.range * 0.01).clamp(0.02, 0.2);
    let face = |dir: Vec3, up: Vec3, tan: f32| directx::perspective(tan.atan() * 2.0, 1.0, near, l.range) * look_to_mat4(l.pos, dir, up);
    match l.spot {
        Some((dir, outer, _)) => vec![face(dir, dir.any_orthonormal_vector(), outer.min(1.5).tan() * wide)],
        None => [(Vec3::X, Vec3::Y), (Vec3::NEG_X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::NEG_Y, Vec3::Z), (Vec3::Z, Vec3::Y), (Vec3::NEG_Z, Vec3::Y)].map(|(dir, up)| face(dir, up, wide)).to_vec(),
    }
}

/// Writes the farthest depth over a tile.
fn wipe(d: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = engine_module(d, "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> { return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 1.0, 1.0); }");
    let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[], ..Default::default() });
    let depth = wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Always), stencil: Default::default(), bias: Default::default() };
    d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("wipe"), layout: Some(&layout), vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        primitive: Default::default(), depth_stencil: Some(depth), multisample: Default::default(), fragment: None, multiview_mask: None, cache: None,
    })
}

/// Radius of the largest copy of what is drawn.
fn size_of_copy(meshes: &Meshes, d: &Draw) -> f32 {
    meshes.mesh(d.mesh).chunks.get(d.chunk as usize).map_or(d.radius, |p| p.radius * d.scale)
}

/// Distance from the camera plane before which nothing of a visible thing can be.
fn nearest(meshes: &Meshes, c: &Camera, d: &Draw) -> f32 {
    let ball = (d.center - c.pos).dot(c.forward) - d.radius;
    let mut top = d.center.y + d.radius;
    if let (None, false, Some(p)) = (&d.many, d.skinned, meshes.mesh(d.mesh).chunks.get(d.chunk as usize)) {
        let row = Vec4::from(d.inst.m[1]);
        let (middle, half) = ((p.low + p.high) / 2.0, (p.high - p.low) / 2.0);
        // Shaders may lift it a little.
        top = top.min(row.dot(middle.extend(1.0)) + row.truncate().abs().dot(half) + 0.5);
    }
    // Wide ground lies around the camera, but it only comes into view where a line of sight reaches its height.
    let mut depth = f32::MAX;
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let aside = c.right * (x * c.half.x) + c.up * (y * c.half.y);
        let (from, dir) = if c.orthogonal { (c.pos + aside, c.forward) } else { (c.pos, c.forward + aside) };
        depth = depth.min(if from.y <= top { 0.0 } else if dir.y < 0.0 { (top - from.y) / dir.y } else { f32::MAX });
    }
    ball.max(depth)
}

/// Scale and offset from log2(depth) to a slice of the light grid.
fn grid_range(c: &Camera) -> (f32, f32) {
    let (near, far) = (c.near.max(0.2).log2(), c.far.clamp(1.0, 500.0).log2());
    let k = GRID[2] as f32 / (far - near).max(0.1);
    (k, -near * k)
}

/// Lamps for the shader, and for every cell of a grid over the view the lamps that reach it.
fn lights(s: &Scene3d, plan: &ShadowPlan) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    let mut data = vec![];
    let base = s.lamps.len() as u32 * 4;
    for ((l, first), from) in s.lamps.iter().zip(&plan.first).zip(&plan.from) {
        let face = first.map_or(-1.0, |f| (base + f * 5) as f32);
        let (dir, outer, soft, tan) = match l.spot {
            Some((d, outer, inner)) => (d, outer.cos(), 1.0 / (inner.cos() - outer.cos()).max(1e-4), outer.min(1.5).tan()),
            // The way to where its maps were drawn from.
            None => (from.map_or(Vec3::ZERO, |p| p - l.pos), -2.0, 0.0, 1.0),
        };
        data.push(l.pos.extend(l.range).into());
        data.push(l.color.extend(face).into());
        data.push(dir.extend(outer).into());
        data.push([soft, 2.0 * tan / if from.is_some() { plan.small } else { plan.cell } as f32, l.size, from.is_some() as u32 as f32]);
    }
    for (m, place) in &plan.faces {
        data.extend(m.to_cols_array_2d());
        data.push((*place).into());
    }

    let [gx, gy, gz] = GRID;
    let cells = (gx * gy * gz) as usize;
    let mut lists: Vec<Vec<u32>> = vec![vec![]; if s.lamps.is_empty() { 0 } else { cells }];
    let (k, o) = grid_range(&s.cam);
    let c = &s.cam;
    for (i, l) in s.lamps.iter().enumerate() {
        let v = l.pos - c.pos;
        let (x, y, z) = (v.dot(c.right), v.dot(c.up), v.dot(c.forward));
        let slice = |d: f32| ((d.max(1e-4).log2() * k + o).floor().max(0.0) as u32).min(gz - 1);
        let (near, far) = ((z - l.range).max(c.near), z + l.range);
        // Extent on screen: widest where the box around the light is nearest or farthest.
        let edge = |v: f32, half: f32| {
            let at = |v: f32, d: f32| v / (half * if c.orthogonal { 1.0 } else { d });
            let (lo, hi) = (v - l.range, v + l.range);
            (at(lo, near).min(at(lo, far)), at(hi, near).max(at(hi, far)))
        };
        let (x0, x1) = edge(x, c.half.x);
        let (y0, y1) = edge(y, c.half.y);
        let tile = |v: f32, n: u32| (((v * 0.5 + 0.5) * n as f32).floor().max(0.0) as u32).min(n - 1);
        for sz in slice(near)..=slice(far) {
            for ty in tile(-y1, gy)..=tile(-y0, gy) {
                for tx in tile(x0, gx)..=tile(x1, gx) {
                    lists[(tx + (ty + sz * gy) * gx) as usize].push(i as u32 * 4);
                }
            }
        }
    }
    let mut grid = vec![[0.0; 4]; cells];
    for (i, l) in lists.iter().enumerate() {
        grid[i] = [grid.len() as f32, l.len() as f32, 0.0, 0.0];
        grid.extend(l.chunks(4).map(|c| std::array::from_fn(|k| c.get(k).copied().unwrap_or(0) as f32)));
    }
    (data, grid)
}

fn depth_state(pass: Pass, write: bool, test: bool) -> wgpu::DepthStencilState {
    let shadow = pass == Pass::Shadow;
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(if !test { wgpu::CompareFunction::Always } else if shadow { wgpu::CompareFunction::LessEqual } else { wgpu::CompareFunction::GreaterEqual }),
        stencil: Default::default(),
        bias: if shadow { wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 } } else { Default::default() },
    }
}

fn depth_attachment(view: &wgpu::TextureView, clear: impl Into<Option<f32>>) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment { view, depth_ops: Some(wgpu::Operations { load: clear.into().map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store }), stencil_ops: None }
}

fn depth_pass<'a>(e: &'a mut wgpu::CommandEncoder, label: &str, view: &wgpu::TextureView, clear: Option<f32>) -> wgpu::RenderPass<'a> {
    e.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(label), color_attachments: &[], depth_stencil_attachment: Some(depth_attachment(view, clear)), ..Default::default() })
}

impl Sky {
    fn new(gpu: &Gpu) -> Sky {
        let layout = gpu.layout(&[entry::uniform(0, false), entry::texture(1), entry::sampler(2, false)]);
        let module = engine_module(&gpu.device, include_str!("shaders/env.wgsl"));
        let pl = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let pipelines = ["fs_sky", "fs_reflection", "fs_irradiance"].map(|entry_point| {
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry_point), compilation_options: Default::default(), targets: &[Some(gpu.hdr.into())] }),
                multiview_mask: None,
                cache: None,
            })
        });
        let env = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sky light"),
            size: wgpu::Extent3d { width: ENV_SIZE.0, height: ENV_SIZE.1, depth_or_array_layers: 1 },
            mip_level_count: ENV_LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.hdr,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Sky { key: None, layout, pipelines, base: gpu.target("sky", ENV_SIZE, gpu.hdr, 1), env_view: env.create_view(&Default::default()), env, irradiance: gpu.target("irradiance", (32, 16), gpu.hdr, 1) }
    }

    fn bake(&mut self, gpu: &Gpu, e: &mut wgpu::CommandEncoder, env: &Env, sun: Option<(Vec3, f32)>, smp: &wgpu::Sampler) {
        let top = if env.sky == 0 { env.color } else { env.top };
        let (dir, energy) = sun.unwrap_or((Vec3::new(0.3, 0.6, 0.4).normalize(), 1.0));
        // The sun only matters to the sky that shows it.
        let sun = if env.sky == 2 { dir.extend(energy.min(4.0)) } else { Vec4::ZERO };
        let key: [f32; 16] = bytemuck::cast([top.extend(0.0), env.horizon.extend(0.0), env.ground.extend(env.sky as f32), sun].map(|v| v.to_array()));
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let v = &key;
        let mut run = |pipeline: usize, src: &wgpu::TextureView, dst: &wgpu::TextureView, roughness: f32| {
            let mut data = v.to_vec();
            data.extend([env.sky as f32, roughness, 0.0, 0.0]);
            let u = gpu.uniform("sky", bytemuck::cast_slice(&data));
            let b = gpu.bind(&self.layout, &[u.as_entire_binding(), wgpu::BindingResource::TextureView(src), wgpu::BindingResource::Sampler(smp)]);
            let mut p = color_pass(e, "sky light", dst, Some(wgpu::Color::BLACK));
            p.set_pipeline(&self.pipelines[pipeline]);
            p.set_bind_group(0, &b, &[]);
            p.draw(0..3, 0..1);
        };
        let level = |i| self.env.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() });
        run(0, &self.irradiance.view, &self.base.view, 0.0);
        // The sharpest reflection is the sky itself.
        run(0, &self.irradiance.view, &level(0), 0.0);
        for i in 1..ENV_LEVELS {
            run(1, &self.base.view, &level(i), i as f32 / (ENV_LEVELS - 1) as f32);
        }
        run(2, &self.base.view, &self.irradiance.view, 0.0);
    }
}
