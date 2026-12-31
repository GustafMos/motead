//! glTF 2.0 files (`.glb`, or `.gltf` with buffers and images beside it) to a [`Model`].

use crate::material::{Material, Transparency};
use crate::mesh::{next_id, Mesh, Morph, SkinVertex, Vertex};
use crate::pose::{Animation, Channel, Curve, Trs};
use crate::{Chunk, Image, Level, Model, ModelNode, NamedMesh, Part, Skin};
use glam::{Mat4, Vec3, Vec4};
use mote_core::snapshot::fingerprint;
use mote_core::{glam, AssetSource};
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) fn load(src: &dyn AssetSource, path: &str, extras: bool) -> Result<Model, String> {
    let bytes = src.read(path).ok_or_else(|| {
        let files = src.list();
        let models = files.iter().map(String::as_str).filter(|f| f.ends_with(".glb") || f.ends_with(".gltf"));
        let hint = mote_core::registry::suggest(path, models).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        format!("model file `{path}` not found.{hint}")
    })?;
    parse(src, path, &bytes, extras).map_err(|e| format!("{path}: {e}"))
}

/// Changes whenever something in the file changes that `mote-import` works with.
pub fn file_key(src: &dyn AssetSource, path: &str) -> Option<u64> {
    let bytes = src.read(path)?;
    if path.ends_with(".glb") || path.ends_with(".mesh") {
        return Some(fingerprint(&bytes));
    }
    open(src, path, &bytes).ok().map(|o| o.2)
}

pub(crate) type Opened = (gltf::Document, Vec<Arc<[u8]>>, u64);

/// The document with its checked buffers and its key.
pub(crate) fn open(src: &dyn AssetSource, path: &str, bytes: &[u8]) -> Result<Opened, String> {
    let gltf::Gltf { document: doc, blob } = gltf::Gltf::from_slice(bytes).map_err(|e| match e {
        gltf::Error::Validation(v) => format!("unsupported or invalid glTF: {}", v.iter().map(|(p, e)| format!("{p}: {e}")).take(3).collect::<Vec<_>>().join("; ")),
        e => e.to_string(),
    })?;
    // The crate accepts these, but their data would be read as garbage or silently missing.
    if let Some(e) = doc.extensions_required().find(|e| e.contains("draco") || e.contains("meshopt") || e.contains("basisu")) {
        return Err(format!("needs the compression extension {e}; export the model without compression"));
    }
    let mut buffers: Vec<Arc<[u8]>> = Vec::new();
    for b in doc.buffers() {
        let data = match b.source() {
            gltf::buffer::Source::Bin => blob.as_deref().ok_or("the binary part is missing")?.into(),
            gltf::buffer::Source::Uri(u) => read_uri(src, path, u)?,
        };
        if data.len() < b.length() {
            return Err(format!("buffer {} has {} bytes, {} expected", b.index(), data.len(), b.length()));
        }
        buffers.push(data);
    }
    for v in doc.views() {
        if v.offset() + v.length() > v.buffer().length() {
            return Err(format!("buffer view {} reaches past its buffer", v.index()));
        }
    }
    for a in doc.accessors() {
        if let Some(v) = a.view() {
            let stride = v.stride().unwrap_or(a.size());
            if a.count() > 0 && a.offset() + (a.count() - 1) * stride + a.size() > v.length() {
                return Err(format!("accessor {} reaches past its buffer view", a.index()));
            }
        }
    }
    let key = buffers.iter().fold(fingerprint(bytes), |k, b| if path.ends_with(".glb") { k } else { k.rotate_left(7) ^ fingerprint(b) });
    Ok((doc, buffers, key))
}

pub(crate) fn read_uri(src: &dyn AssetSource, path: &str, uri: &str) -> Result<Arc<[u8]>, String> {
    if let Some(d) = uri.strip_prefix("data:") {
        return base64(d.split_once("base64,").ok_or("only base64 data URIs are supported")?.1).map(Into::into);
    }
    let dir = path.rfind('/').map_or("", |i| &path[..=i]);
    let file = format!("{dir}{}", uri.replace("%20", " "));
    src.read(&file).ok_or_else(|| format!("refers to `{file}`, which does not exist"))
}

fn parse(src: &dyn AssetSource, path: &str, bytes: &[u8], extras: bool) -> Result<Model, String> {
    let (doc, buffers, key) = open(src, path, bytes)?;
    let mut extras = if extras { crate::extra::find(src, path, key) } else { None }.unwrap_or_default().into_iter();
    let get = |b: gltf::Buffer| buffers.get(b.index()).map(|b| &b[..]);

    let images = doc
        .images()
        .map(|i| {
            let data: Arc<[u8]> = match i.source() {
                gltf::image::Source::View { view, .. } => buffers[view.buffer().index()][view.offset()..view.offset() + view.length()].into(),
                gltf::image::Source::Uri { uri, .. } => read_uri(src, path, uri)?,
            };
            Image::decode(&data).map(Arc::new).map_err(|e| format!("image {}: {e}", i.index()))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let materials: Vec<Arc<Material>> = doc.materials().map(|m| Arc::new(material(path, &m))).collect();
    let default_material = Arc::new(Material { roughness: 1.0, metallic: 1.0, name: "default".into(), ..Default::default() });

    let mut meshes = Vec::new();
    // Many programs write the same brick again for every place it is in.
    let mut known: HashMap<u64, Vec<Arc<Mesh>>> = HashMap::new();
    for m in doc.meshes() {
        let name = m.name().map_or_else(|| format!("mesh{}", m.index()), str::to_string);
        let mut parts = Vec::new();
        for p in m.primitives() {
            let r = p.reader(get);
            let positions: Vec<[f32; 3]> = r.read_positions().ok_or_else(|| format!("mesh `{name}` has no positions"))?.collect();
            let raw: Vec<u32> = match r.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..positions.len() as u32).collect(),
            };
            if raw.iter().any(|i| *i as usize >= positions.len()) {
                return Err(format!("mesh `{name}` has an index past its vertices"));
            }
            let indices = match p.mode() {
                gltf::mesh::Mode::Triangles => raw[..raw.len() / 3 * 3].to_vec(),
                gltf::mesh::Mode::TriangleStrip => raw.windows(3).enumerate().flat_map(|(i, t)| if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] }).collect(),
                gltf::mesh::Mode::TriangleFan => raw.windows(2).skip(1).flat_map(|t| [raw[0], t[0], t[1]]).collect(),
                // Points and lines have no surface.
                _ => continue,
            };
            let n = positions.len();
            let normals: Option<Vec<_>> = r.read_normals().map(|i| i.collect());
            let tangents: Option<Vec<_>> = r.read_tangents().map(|i| i.collect());
            let uvs: Option<Vec<_>> = r.read_tex_coords(0).map(|i| i.into_f32().collect());
            let colors: Option<Vec<_>> = r.read_colors(0).map(|i| i.into_rgba_u8().collect());
            let vertices = (0..n)
                .map(|i| Vertex {
                    position: positions[i],
                    normal: normals.as_ref().and_then(|v| v.get(i)).copied().unwrap_or([0.0, 1.0, 0.0]),
                    tangent: tangents.as_ref().and_then(|v| v.get(i)).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]),
                    uv: uvs.as_ref().and_then(|v| v.get(i)).copied().unwrap_or_default(),
                    color: colors.as_ref().and_then(|v| v.get(i)).copied().unwrap_or([255; 4]),
                    shade: [255; 4],
                })
                .collect();
            let mut mesh = Mesh::new(vertices, indices);
            if let (Some(j), Some(w)) = (r.read_joints(0), r.read_weights(0)) {
                mesh.skin = j
                    .into_u16()
                    .zip(w.into_f32())
                    .map(|(joints, w)| {
                        let sum: f32 = w.iter().sum();
                        SkinVertex { joints, weights: if sum > 0.0 { w.map(|x| x / sum) } else { [1.0, 0.0, 0.0, 0.0] } }
                    })
                    .collect();
                mesh.skin.resize(n, SkinVertex { joints: [0; 4], weights: [1.0, 0.0, 0.0, 0.0] });
            }
            mesh.morphs = r
                .read_morph_targets()
                .map(|(p, nrm, _)| {
                    let v3 = |i: Option<Vec<Vec3>>| i.filter(|v| v.len() == n).unwrap_or_else(|| vec![Vec3::ZERO; n]);
                    Morph::new(&v3(p.map(|i| i.map(Vec3::from).collect())), &v3(nrm.map(|i| i.map(Vec3::from).collect())))
                })
                .collect();
            if normals.is_none() {
                // The format asks for flat shading then.
                if mesh.skin.is_empty() && mesh.morphs.is_empty() {
                    mesh.unweld();
                }
                mesh.compute_normals();
            }
            if tangents.is_none() {
                mesh.compute_tangents();
            }
            let material = p.material().index().map_or_else(|| default_material.clone(), |i| materials[i].clone());
            if let Some(e) = extras.next() {
                e.apply(&mut mesh);
            }
            let same = known.entry(fingerprint(bytemuck::cast_slice(&mesh.vertices)) ^ fingerprint(bytemuck::cast_slice(&mesh.indices))).or_default();
            let mesh = same.iter().find(|m| mesh.morphs.is_empty() && m.morphs.is_empty() && m.vertices == mesh.vertices && m.indices == mesh.indices && m.skin == mesh.skin).cloned().unwrap_or_else(|| {
                same.push(Arc::new(mesh));
                same[same.len() - 1].clone()
            });
            parts.push(Part { mesh, material });
        }
        let shapes = m.extras().as_ref().and_then(|e| serde_json::from_str::<serde_json::Value>(e.get()).ok()?["targetNames"].as_array().map(|a| a.iter().map(|n| n.as_str().unwrap_or_default().to_string()).collect())).unwrap_or_default();
        meshes.push(NamedMesh { name, parts, weights: m.weights().map(<[f32]>::to_vec).unwrap_or_default(), shapes });
    }

    let mut parents = vec![None; doc.nodes().len()];
    for n in doc.nodes() {
        for c in n.children() {
            parents[c.index()] = Some(n.index());
        }
    }
    let nodes: Vec<ModelNode> = doc
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            ModelNode {
                name: n.name().map_or_else(|| format!("node{}", n.index()), str::to_string),
                parent: parents[n.index()],
                rest: Trs { t: t.into(), r: glam::Quat::from_array(r).normalize(), s: s.into() },
                casts: n.extras().as_ref().and_then(|e| serde_json::from_str::<serde_json::Value>(e.get()).ok()?["casts"].as_bool()).unwrap_or(true),
                spread: n.extras().as_ref().and_then(|e| serde_json::from_str::<serde_json::Value>(e.get()).ok()?["spread"].as_f64()).map_or(0.0, |s| s.clamp(-0.5, 0.5) as f32),
                mesh: n.mesh().map(|m| m.index()),
                skin: n.skin().map(|s| s.index()),
            }
        })
        .collect();
    // Parents first; the file may list nodes in any order. Only nodes of the default scene are drawn.
    let mut order = Vec::new();
    let scene = doc.default_scene().or_else(|| doc.scenes().next());
    let mut stack: Vec<usize> = match scene {
        Some(s) => s.nodes().map(|n| n.index()).collect(),
        None => (0..nodes.len()).filter(|i| parents[*i].is_none()).collect(),
    };
    stack.reverse();
    let children: Vec<Vec<usize>> = doc.nodes().map(|n| n.children().map(|c| c.index()).collect()).collect();
    while let Some(i) = stack.pop() {
        if order.len() > nodes.len() {
            return Err("the node hierarchy contains a loop".into());
        }
        order.push(i);
        stack.extend(children[i].iter().rev());
    }

    let skins = doc
        .skins()
        .map(|s| {
            let joints: Vec<usize> = s.joints().map(|j| j.index()).collect();
            let mut inverse: Vec<Mat4> = s.reader(get).read_inverse_bind_matrices().map(|i| i.map(|m| Mat4::from_cols_array_2d(&m)).collect()).unwrap_or_default();
            inverse.resize(joints.len(), Mat4::IDENTITY);
            Skin { joints, inverse }
        })
        .collect::<Vec<_>>();
    for n in &nodes {
        if let (Some(m), Some(s)) = (n.mesh, n.skin) {
            let count = skins[s].joints.len();
            if meshes[m].parts.iter().flat_map(|p| &p.mesh.skin).any(|v| v.joints.iter().zip(v.weights).any(|(j, w)| w > 0.0 && *j as usize >= count)) {
                return Err(format!("mesh `{}` uses a joint its skin does not have", meshes[m].name));
            }
        }
    }

    let mut animations: Vec<Arc<Animation>> = Vec::new();
    let mut taken: HashMap<String, usize> = HashMap::new();
    for a in doc.animations() {
        let base = a.name().map_or_else(|| format!("animation{}", a.index()), str::to_string);
        let count = taken.entry(base.clone()).or_default();
        *count += 1;
        let name = if *count > 1 { format!("{base}_{count}") } else { base };
        let mut channels = Vec::new();
        for c in a.channels() {
            let r = c.reader(get);
            let (Some(times), Some(out)) = (r.read_inputs(), r.read_outputs()) else { continue };
            let times: Vec<f32> = times.collect();
            use gltf::animation::util::ReadOutputs as O;
            let v3 = |v: Vec<[f32; 3]>| v.into_iter().map(|v| Vec3::from(v).extend(0.0)).collect::<Vec<Vec4>>();
            let curve = match out {
                O::Translations(i) => Curve::Translation(v3(i.collect())),
                O::Scales(i) => Curve::Scale(v3(i.collect())),
                O::Rotations(i) => Curve::Rotation(i.into_f32().map(Vec4::from).collect()),
                O::MorphTargetWeights(i) => Curve::Weights(i.into_f32().collect()),
            };
            use gltf::animation::Interpolation as I;
            let interpolation = c.sampler().interpolation();
            let per_key = if interpolation == I::CubicSpline { 3 } else { 1 };
            let keys = match &curve {
                Curve::Translation(v) | Curve::Scale(v) | Curve::Rotation(v) => v.len() / per_key,
                Curve::Weights(v) => {
                    let targets = c.target().node().mesh().and_then(|m| meshes[m.index()].parts.first().map(|p| p.mesh.morphs.len())).unwrap_or(0);
                    v.len().checked_div(targets * per_key).unwrap_or(0)
                }
            };
            if times.is_empty() || keys < times.len() {
                continue;
            }
            channels.push(Channel { node: c.target().node().index(), times, curve, step: interpolation == I::Step, cubic: interpolation == I::CubicSpline });
        }
        let length = channels.iter().map(|c| *c.times.last().unwrap()).fold(0.0, f32::max);
        animations.push(Arc::new(Animation { name, length, channels }));
    }

    let mut model = Model { path: path.into(), meshes, nodes, order, skins, animations, materials, images, smaller: vec![], min: Vec3::ZERO, max: Vec3::ZERO, flat: vec![], human: Err(String::new()), library: Default::default(), baked: Default::default() };
    let mut rest = model.globals(&model.rest_pose());
    let find = |rest: &[Mat4]| crate::human::Human::find(&model.nodes, &model.order, rest);
    let bound = crate::human::bound(&model.nodes, &model.order, &model.skins, &rest).and_then(|b| Some((find(&b).ok()?, b)));
    model.human = match bound {
        Some((h, b)) => {
            rest = b;
            Ok(h)
        }
        None => find(&rest),
    };
    let middles: Vec<_> = model.animations.iter().map(|a| model.sample(&a.name, a.length / 2.0)).collect();
    if let Ok(h) = &mut model.human {
        h.face(&model.nodes, &model.order, &rest, middles.into_iter());
    }
    model.flatten();
    Ok(model)
}

fn material(path: &str, m: &gltf::Material) -> Material {
    let pbr = m.pbr_metallic_roughness();
    let tex = |i: usize| -> Arc<str> { format!("{path}#image:{i}").into() };
    let base = pbr.base_color_texture();
    let (uv_scale, uv_offset) = base.as_ref().and_then(|t| t.texture_transform()).map_or(([1.0, 1.0], [0.0, 0.0]), |t| (t.scale(), t.offset()));
    let nearest = base.as_ref().is_some_and(|t| t.texture().sampler().mag_filter() == Some(gltf::texture::MagFilter::Nearest));
    // Glass: what is behind shows through, and reflections stay. The darker its color, the less comes through.
    let clear = m.transmission().map_or(0.0, |t| t.transmission_factor()).clamp(0.0, 1.0);
    let mut albedo = glam::Vec4::from(pbr.base_color_factor());
    if let Some(v) = m.volume().filter(|v| clear > 0.0 && v.attenuation_distance().is_finite() && v.attenuation_distance() > 0.0) {
        // The color of thick glass is in the glass, not on it.
        let depth = (v.thickness_factor() / v.attenuation_distance()).clamp(0.0, 8.0);
        let through = Vec3::from(v.attenuation_color()).clamp(Vec3::ZERO, Vec3::ONE).powf(depth);
        albedo *= Vec3::ONE.lerp(through, clear).extend(1.0);
    }
    albedo.w *= 1.0 - 0.85 * clear * albedo.truncate().max_element().clamp(0.0, 1.0).sqrt();
    Material {
        name: m.name().unwrap_or("").into(),
        albedo,
        albedo_texture: base.map_or("".into(), |t| tex(t.texture().source().index())),
        metallic: pbr.metallic_factor(),
        roughness: pbr.roughness_factor(),
        metallic_roughness_texture: pbr.metallic_roughness_texture().map_or("".into(), |t| tex(t.texture().source().index())),
        normal_scale: m.normal_texture().map_or(1.0, |t| t.scale()),
        normal_texture: m.normal_texture().map_or("".into(), |t| tex(t.texture().source().index())),
        occlusion_texture: m.occlusion_texture().map_or("".into(), |t| tex(t.texture().source().index())),
        emission: Vec3::from(m.emissive_factor()) * m.emissive_strength().unwrap_or(1.0),
        emission_texture: m.emissive_texture().map_or("".into(), |t| tex(t.texture().source().index())),
        transparency: match m.alpha_mode() {
            gltf::material::AlphaMode::Opaque if clear > 0.0 => Transparency::Blend,
            gltf::material::AlphaMode::Opaque => Transparency::Opaque,
            gltf::material::AlphaMode::Mask => Transparency::Mask,
            gltf::material::AlphaMode::Blend => Transparency::Blend,
        },
        alpha_cutoff: m.alpha_cutoff().unwrap_or(0.5),
        unshaded: m.unlit(),
        double_sided: m.double_sided(),
        uv_scale: uv_scale.into(),
        uv_offset: uv_offset.into(),
        nearest,
        ..Default::default()
    }
}

fn base64(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|c| *c != b'=' && !c.is_ascii_whitespace()) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err("bad base64 data".into()),
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

/// A mesh at its place in a larger one.
struct Piece {
    mesh: Arc<Mesh>,
    base: u32,
    mirrored: bool,
    scale: f32,
}
impl Piece {
    fn add(&self, indices: &[u32], out: &mut Vec<u32>) {
        out.extend(indices.chunks_exact(3).flat_map(|t| if self.mirrored { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] }).map(|x| x + self.base));
    }
    fn moved(&self, indices: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(indices.len());
        self.add(indices, &mut out);
        out
    }
    fn levels(&self) -> &[Level] {
        self.mesh.chunks.first().map_or(&[], |c| &c.levels)
    }
    /// The simplest version that is off by no more than `error`.
    fn at(&self, error: f32) -> Option<&Level> {
        self.levels().iter().rev().find(|l| l.error * self.scale <= error)
    }
}

/// Chunks of a mesh from those of its pieces.
fn together(from: &[Piece], full: usize) -> Vec<Chunk> {
    if from.iter().any(|p| p.mesh.chunks.len() > 1) {
        let whole = |p: &Piece| vec![Chunk { indices: p.moved(&p.mesh.indices), levels: vec![] }];
        let cut = |p: &Piece| p.mesh.chunks.iter().map(|c| Chunk {
            indices: p.moved(if c.indices.is_empty() { &p.mesh.indices } else { &c.indices }),
            levels: c.levels.iter().map(|l| Level { error: l.error * p.scale, indices: p.moved(&l.indices) }).collect(),
        }).collect();
        return from.iter().flat_map(|p| if p.mesh.chunks.is_empty() { whole(p) } else { cut(p) }).collect();
    }
    // One chunk, whose versions are equally far off in all pieces.
    let errors = || from.iter().flat_map(|p| p.levels().iter().map(|l| l.error * p.scale));
    let (Some(mut e), Some(last)) = (errors().reduce(f32::min), errors().reduce(f32::max)) else { return vec![] };
    let mut levels: Vec<Level> = vec![];
    e = e.max(last * 1e-3) * 1.5;
    loop {
        let mut indices = vec![];
        for p in from {
            p.add(p.at(e).map_or(&p.mesh.indices, |l| &l.indices), &mut indices);
        }
        if indices.len() * 4 < levels.last().map_or(full, |l| l.indices.len()) * 3 {
            levels.push(Level { error: from.iter().filter_map(|p| p.at(e).map(|l| l.error * p.scale)).fold(0.0, f32::max), indices });
        }
        if e >= last {
            return vec![Chunk { indices: vec![], levels }];
        }
        e *= 2.0;
    }
}

impl Model {
    /// Bounds, and the whole model as static parts in its rest pose, one per material.
    fn flatten(&mut self) {
        let pose = self.rest_pose();
        let globals = self.globals(&pose);
        let mut flat: Vec<Part> = Vec::new();
        // What each part is put together from, for its simpler versions.
        let mut from: Vec<Vec<Piece>> = Vec::new();
        for i in &self.order {
            let node = &self.nodes[*i];
            let Some(m) = node.mesh else { continue };
            let joints = node.skin.map(|s| self.joint_matrices(s, &globals));
            for p in &self.meshes[m].parts {
                let first = |f: &Part| Arc::ptr_eq(&f.material, &p.material);
                let at = flat.iter().position(first).unwrap_or_else(|| {
                    flat.push(Part { mesh: Arc::new(Mesh { id: next_id(), ..Default::default() }), material: p.material.clone() });
                    from.push(vec![]);
                    flat.len() - 1
                });
                let out = Arc::get_mut(&mut flat[at].mesh).expect("not shared yet");
                let base = out.vertices.len() as u32;
                for (k, v) in p.mesh.vertices.iter().enumerate() {
                    let m = match (&joints, p.mesh.skin.get(k)) {
                        (Some(j), Some(s)) => s.joints.iter().zip(s.weights).filter(|(_, w)| *w > 0.0).fold(Mat4::ZERO, |a, (i, w)| a + j[*i as usize] * w),
                        _ => globals[*i],
                    };
                    let t = m.transform_vector3(Vec4::from(v.tangent).truncate()).normalize_or(Vec3::X);
                    out.vertices.push(Vertex {
                        position: m.transform_point3(v.position.into()).into(),
                        normal: m.inverse().transpose().transform_vector3(v.normal.into()).normalize_or(Vec3::Y).into(),
                        tangent: [t.x, t.y, t.z, v.tangent[3]],
                        ..*v
                    });
                }
                let mirrored = joints.is_none() && globals[*i].determinant() < 0.0;
                let piece = Piece { mesh: p.mesh.clone(), base, mirrored, scale: if joints.is_some() { 1.0 } else { globals[*i].to_scale_rotation_translation().0.abs().max_element() } };
                piece.add(&p.mesh.indices, &mut out.indices);
                from[at].push(piece);
            }
        }
        for (p, from) in flat.iter_mut().zip(&from) {
            let m = Arc::get_mut(&mut p.mesh).expect("not shared yet");
            m.update_bounds();
            m.chunks = together(from, m.indices.len());
        }
        let filled = || flat.iter().filter(|p| !p.mesh.vertices.is_empty());
        self.min = filled().map(|p| p.mesh.min).reduce(Vec3::min).unwrap_or_default();
        self.max = filled().map(|p| p.mesh.max).reduce(Vec3::max).unwrap_or_default();
        self.flat = flat;
    }
}
