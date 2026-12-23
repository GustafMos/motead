//! Images as textures: decoding (including SVG), mip levels, and the cache by path.

use crate::gpu::{sampler, Gpu};
use mote_core::draw::AtlasPage;
use mote_core::glam::Vec2;
use mote_core::{registry::suggest, World};
use mote_model::Image;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Index into [`Textures`]. The first three always exist.
pub type TexId = u32;
pub const WHITE: TexId = 0;
/// Shown in place of images that cannot be loaded.
pub const CHECKER: TexId = 1;
pub const FLAT_NORMAL: TexId = 2;

pub struct Texture {
    pub view: wgpu::TextureView,
    /// Size in image pixels. An SVG has more texels than that.
    pub size: Vec2,
}

pub struct Textures {
    list: Vec<Texture>,
    by_path: HashMap<(Arc<str>, bool), TexId>,
    /// Id and uploaded version.
    pages: Vec<(TexId, Option<u64>, wgpu::Texture)>,
    free: Vec<TexId>,
    /// `[repeat][linear]`
    samplers: [[wgpu::Sampler; 2]; 2],
    /// Bumped when an existing id gets a new image.
    pub epoch: u64,
}

impl Textures {
    pub fn new(gpu: &Gpu) -> Self {
        let s = |repeat| [sampler(&gpu.device, false, repeat), sampler(&gpu.device, true, repeat)];
        let mut t = Textures { list: vec![], by_path: HashMap::new(), pages: vec![], free: vec![], samplers: [s(false), s(true)], epoch: 0 };
        let pixel = |c: [u8; 4]| Image { width: 1, height: 1, rgba: c.to_vec() };
        let checker = Image { width: 64, height: 64, rgba: (0..4096).flat_map(|i| if (i % 64 / 8 + i / 64 / 8) % 2 == 0 { [255, 0, 220, 255] } else { [20, 20, 20, 255] }).collect() };
        for (img, srgb) in [(pixel([255; 4]), false), (checker, false), (pixel([128, 128, 255, 255]), false)] {
            t.list.push(upload(gpu, &img, srgb, true, Vec2::new(img.width as f32, img.height as f32)));
        }
        t
    }

    pub fn get(&self, id: TexId) -> &Texture {
        &self.list[id as usize]
    }

    pub fn sampler(&self, linear: bool, repeat: bool) -> &wgpu::Sampler {
        &self.samplers[repeat as usize][linear as usize]
    }

    /// Texture of a project image, or of `model.glb#image:0`. `srgb` makes the GPU convert to
    /// linear light, as 3D colors need. A failure is remembered and reported once.
    pub fn load(&mut self, gpu: &Gpu, w: &World, path: &Arc<str>, srgb: bool, errors: &mut Vec<String>) -> TexId {
        if path.is_empty() {
            return WHITE;
        }
        let key = (path.clone(), srgb);
        if let Some(id) = self.by_path.get(&key) {
            return *id;
        }
        let id = match read(w, path) {
            Ok((img, size)) => {
                let t = upload(gpu, &img, srgb, true, size);
                match self.free.pop() {
                    Some(id) => {
                        self.list[id as usize] = t;
                        id
                    }
                    None => {
                        self.list.push(t);
                        self.list.len() as TexId - 1
                    }
                }
            }
            Err(e) => {
                errors.push(e);
                CHECKER
            }
        };
        self.by_path.insert(key, id);
        id
    }

    /// Texture for a glyph atlas page. Its content arrives with [`Textures::update_pages`].
    pub fn page(&mut self, gpu: &Gpu, pages: &[AtlasPage], index: u32) -> TexId {
        let i = index as usize;
        if i >= pages.len() {
            return WHITE;
        }
        for p in &pages[self.pages.len().min(i + 1)..=i] {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("glyphs"),
                size: wgpu::Extent3d { width: p.size, height: p.size, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.list.push(Texture { view: texture.create_view(&Default::default()), size: Vec2::splat(p.size as f32) });
            self.pages.push((self.list.len() as TexId - 1, None, texture));
        }
        self.pages[i].0
    }

    /// Upload changed pages, once all text of a frame is known.
    pub fn update_pages(&mut self, gpu: &Gpu, pages: &[AtlasPage]) {
        for (p, (_, version, texture)) in pages.iter().zip(&mut self.pages).filter(|(p, t)| t.1 != Some(p.version)) {
            *version = Some(p.version);
            gpu.queue.write_texture(texture.as_image_copy(), &p.rgba, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(p.size * 4), rows_per_image: None }, texture.size());
        }
    }

    /// Drop a changed file, or all files when `path` is empty.
    pub fn invalidate(&mut self, path: &str) {
        let (list, free) = (&mut self.list, &mut self.free);
        self.by_path.retain(|(p, _), id| {
            let keep = !path.is_empty() && !p.starts_with(path);
            if !keep && *id > FLAT_NORMAL {
                list[*id as usize] = Texture { view: list[0].view.clone(), size: Vec2::ONE };
                free.push(*id);
            }
            keep
        });
        self.epoch += 1;
    }
}

fn read(w: &World, path: &str) -> Result<(Image, Vec2), String> {
    let natural = |i: &Image| Vec2::new(i.width as f32, i.height as f32);
    if let Some((model, n)) = path.split_once("#image:") {
        let m = mote_model::load(&w.assets, model)?;
        let img = n.parse().ok().and_then(|n: usize| m.images.get(n)).ok_or_else(|| format!("{path}: the model has {} images", m.images.len()))?;
        return Ok(((**img).clone(), natural(img)));
    }
    let bytes = w.assets.read(path).ok_or_else(|| {
        let files = w.assets.list();
        let images = files.iter().map(String::as_str).filter(|f| [".png", ".jpg", ".jpeg", ".webp", ".svg"].iter().any(|e| f.ends_with(e)));
        let hint = suggest(path, images).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        format!("image `{path}` not found.{hint}")
    })?;
    if path.to_ascii_lowercase().ends_with(".svg") {
        return svg(&bytes).map_err(|e| format!("{path}: {e}"));
    }
    let img = Image::decode(&bytes).map_err(|e| format!("{path}: {e}"))?;
    let size = natural(&img);
    Ok((img, size))
}

/// Small drawings get four times their size, so they stay sharp when shown larger.
fn svg(bytes: &[u8]) -> Result<(Image, Vec2), String> {
    use resvg::{tiny_skia, usvg};
    // Drawings must not reach files outside the project.
    let image_href = usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() };
    let tree = usvg::Tree::from_data(bytes, &Default::default(), &usvg::Resolvers { image_href }).map_err(|e| e.to_string())?;
    let size = Vec2::new(tree.size().width(), tree.size().height());
    let scale = (1024.0 / size.max_element()).clamp(1.0, 4.0).min(4096.0 / size.max_element());
    let (w, h) = ((size.x * scale).ceil().max(1.0) as u32, (size.y * scale).ceil().max(1.0) as u32);
    let mut map = tiny_skia::Pixmap::new(w, h).ok_or("empty drawing")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(w as f32 / size.x, h as f32 / size.y), &mut map.as_mut());
    let rgba = map.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    Ok((Image { width: w, height: h, rgba }, size))
}

fn upload(gpu: &Gpu, img: &Image, srgb: bool, mips: bool, size: Vec2) -> Texture {
    let mut levels = vec![(img.width, img.height, img.rgba.clone())];
    if img.rgba.chunks_exact(4).any(|p| p[3] == 0) {
        bleed(&mut levels[0]);
    }
    while mips || levels.last().unwrap().0.max(levels.last().unwrap().1) > gpu.max_texture {
        let last = levels.last().unwrap();
        if last.0 == 1 && last.1 == 1 {
            break;
        }
        levels.push(halve(last));
    }
    // Pictures larger than the GPU accepts lose their finest levels.
    levels.retain(|l| l.0.max(l.1) <= gpu.max_texture);
    let extent = |l: &(u32, u32, Vec<u8>)| wgpu::Extent3d { width: l.0, height: l.1, depth_or_array_layers: 1 };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent(&levels[0]),
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (i, l) in levels.iter().enumerate() {
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo { mip_level: i as u32, ..texture.as_image_copy() },
            &l.2,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(l.0 * 4), rows_per_image: None },
            extent(l),
        );
    }
    Texture { view: texture.create_view(&Default::default()), size }
}

/// Give fully transparent texels the color of their neighbours. Linear filtering mixes them in
/// at the edges, and their usual black would draw a dark fringe.
fn bleed((w, h, px): &mut (u32, u32, Vec<u8>)) {
    let (w, h) = (*w as usize, *h as usize);
    let src = px.clone();
    for i in (0..w * h).filter(|i| src[i * 4 + 3] == 0) {
        let (x, y) = (i % w, i / w);
        let (mut sum, mut n) = ([0u32; 3], 0);
        for ny in y.saturating_sub(1)..(y + 2).min(h) {
            for nx in x.saturating_sub(1)..(x + 2).min(w) {
                let j = (ny * w + nx) * 4;
                if src[j + 3] > 0 {
                    (0..3).for_each(|c| sum[c] += src[j + c] as u32);
                    n += 1;
                }
            }
        }
        if n > 0 {
            (0..3).for_each(|c| px[i * 4 + c] = (sum[c] / n) as u8);
        }
    }
}

/// Next mip level, averaged in linear light and weighted by alpha.
fn halve((w, h, px): &(u32, u32, Vec<u8>)) -> (u32, u32, Vec<u8>) {
    static TO_LINEAR: OnceLock<Vec<f32>> = OnceLock::new();
    static TO_SRGB: OnceLock<Vec<u8>> = OnceLock::new();
    let lin = TO_LINEAR.get_or_init(|| (0..256).map(|i| { let x = i as f32 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }).collect());
    let srgb = TO_SRGB.get_or_init(|| (0..=4095).map(|i| { let x = i as f32 / 4095.0; ((if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8 }).collect());
    let (w, h) = (*w as usize, *h as usize);
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let (mut c, mut plain, mut a) = ([0.0f32; 3], [0.0f32; 3], 0u32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = ((y * 2 + dy).min(h - 1) * w + (x * 2 + dx).min(w - 1)) * 4;
                let alpha = px[i + 3] as u32;
                a += alpha;
                for k in 0..3 {
                    let l = lin[px[i + k] as usize];
                    c[k] += l * alpha as f32;
                    plain[k] += l;
                }
            }
            for k in 0..3 {
                let l = if a > 0 { c[k] / a as f32 } else { plain[k] / 4.0 };
                out.push(srgb[(l * 4095.0 + 0.5) as usize]);
            }
            out.push(((a + 2) / 4) as u8);
        }
    }
    (nw as u32, nh as u32, out)
}
