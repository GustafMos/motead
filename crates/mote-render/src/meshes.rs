//! GPU copies of meshes and materials, and which of them each node uses.
//!
//! Color, metallic, roughness and glow travel with the instance, so nodes that differ only in
//! those share one material and one draw call.

use crate::gpu::{entry, Gpu};
use crate::patches::{self, Patches};
use crate::shader::{param_data, ShaderId, Shaders, MESH};
use crate::textures::{FLAT_NORMAL, WHITE};
use crate::Shared;
use mote_core::glam::{Vec3, Vec4};
use mote_core::nodes::{CrowdInstance3D, GeometryInstance3D, MeshInstance3D};
use mote_core::{NodeId, Value, World};
use mote_model::{bytemuck, Material, Mesh, Model, Transparency};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

pub type MeshId = u64;
pub type MaterialId = u32;

pub struct GpuMesh {
    pub vertices: wgpu::Buffer,
    pub skin: Option<wgpu::Buffer>,
    pub indices: wgpu::Buffer,
    pub count: u32,
    /// What is drawn or left out by itself.
    pub chunks: Rc<[Piece]>,
    /// Edges, when the wireframe is on.
    pub lines: Option<(wgpu::Buffer, u32)>,
    used: u64,
}

pub struct GpuMaterial {
    pub bind: wgpu::BindGroup,
    pub shader: ShaderId,
    pub transparency: Transparency,
    pub double_sided: bool,
}

/// One mesh with its material as a node shows it.
#[derive(Clone)]
pub struct NodePart {
    pub mesh: MeshId,
    pub material: MaterialId,
    pub albedo: Vec4,
    pub emission: Vec3,
    pub metallic: f32,
    pub roughness: f32,
    pub skinned: bool,
    pub chunks: Rc<[Piece]>,
}

/// A chunk of a mesh: a ball around it and its places in the indices.
pub struct Piece {
    pub center: Vec3,
    pub radius: f32,
    /// Bounds of the whole mesh.
    pub low: Vec3,
    pub high: Vec3,
    pub full: Range<u32>,
    /// Simpler versions and how far each is off.
    pub levels: Vec<(f32, Range<u32>)>,
    /// The same in patches, if it is large and those are wanted.
    pub patches: Option<Patches>,
}

impl Piece {
    /// Indices of the simplest version that is off by no more than this, in metres of the mesh.
    pub fn simplest(&self, off: f32) -> Range<u32> {
        self.levels.iter().rev().find(|l| l.0 <= off).map_or(&self.full, |l| &l.1).clone()
    }
}

pub type ModelParts = Rc<Vec<Vec<NodePart>>>;

struct Cached<T> {
    key: Vec<Value>,
    epoch: u64,
    value: T,
}

pub struct Meshes {
    pub shaders: Shaders,
    pub material_layout: wgpu::BindGroupLayout,
    gpu: HashMap<MeshId, GpuMesh>,
    materials: Vec<GpuMaterial>,
    by_key: HashMap<String, MaterialId>,
    nodes: HashMap<NodeId, Cached<Rc<Vec<NodePart>>>>,
    models: HashMap<(NodeId, usize), Cached<Option<(Arc<Model>, ModelParts)>>>,
    pub batches: HashMap<NodeId, Rc<crate::scene3d::Batch>>,
    pub settled: HashMap<NodeId, Rc<crate::scene3d::Heap>>,
    /// Models that `next_body` loaded.
    bodies: HashSet<String>,
    frame: u64,
    /// Bumped to look at every node again.
    epoch: u64,
    wire: bool,
    /// Meshes come with patches.
    patched: bool,
}

fn same(a: &[Value], b: &[Value]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|p| match p {
            (Value::Map(x), Value::Map(y)) => Arc::ptr_eq(x, y),
            (a, b) => a == b,
        })
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialData {
    uv: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
}

/// Every edge of the triangles once.
fn edges(indices: &[u32]) -> Vec<u32> {
    let mut e: Vec<[u32; 2]> = indices.chunks_exact(3).flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]).map(|[a, b]| [a.min(b), a.max(b)]).collect();
    e.sort_unstable();
    e.dedup();
    e.into_flattened()
}

impl Meshes {
    pub fn new(gpu: &Gpu) -> Meshes {
        let shaders = Shaders::new(&gpu.device, MESH);
        let mut entries = vec![entry::uniform(0, false), entry::uniform(1, false)];
        entries.extend((2..7).map(entry::texture));
        entries.push(entry::sampler(7, false));
        Meshes { shaders, material_layout: gpu.layout(&entries), gpu: HashMap::new(), materials: vec![], by_key: HashMap::new(), nodes: HashMap::new(), models: HashMap::new(), batches: HashMap::new(), settled: HashMap::new(), bodies: HashSet::new(), frame: 0, epoch: 0, wire: false, patched: false }
    }

    pub fn mesh(&self, id: MeshId) -> &GpuMesh {
        &self.gpu[&id]
    }
    pub fn material(&self, id: MaterialId) -> &GpuMaterial {
        &self.materials[id as usize]
    }

    /// Start of a frame: drop what has not been drawn for a while.
    pub fn begin(&mut self, w: &World) {
        self.frame += 1;
        if self.frame.is_multiple_of(120) {
            let old = self.frame - 120;
            self.nodes.retain(|id, _| w.alive(*id));
            self.models.retain(|(id, _), _| w.alive(*id));
            self.batches.retain(|id, _| w.alive(*id));
            self.settled.retain(|id, _| w.alive(*id));
            self.gpu.retain(|_, m| m.used >= old);
        }
        // Scripts that set new materials all the time would fill this for ever.
        if self.materials.len() > 4096 {
            self.invalidate();
        }
    }

    pub fn wire(&self) -> bool {
        self.wire
    }
    /// Draw edges instead of surfaces.
    pub fn set_wire(&mut self, on: bool) {
        if self.wire != on {
            self.wire = on;
            self.gpu.clear();
            self.epoch += 1;
        }
    }

    /// From now on there are patches. The meshes that are there are made once more; they keep theirs when nobody wants them later.
    pub fn need_patches(&mut self) {
        if !std::mem::replace(&mut self.patched, true) {
            self.gpu.clear();
            self.epoch += 1;
        }
    }

    /// Let go of a model that was given back, and only of that.
    pub fn forget(&mut self, model: &str) {
        self.models.retain(|_, c| c.value.as_ref().is_none_or(|(m, _)| m.path != model));
        let path = format!("{model}#image:");
        let gone: Vec<usize> = self.by_key.extract_if(|key, _| key.contains(&path)).map(|(_, id)| id as usize).collect();
        // Their places stay, because others are counted from them, but the pictures are free.
        if let Some(bind) = (0..self.materials.len()).find(|i| !gone.contains(i)).map(|i| self.materials[i].bind.clone()) {
            gone.iter().for_each(|i| self.materials[*i].bind = bind.clone());
        }
    }

    pub fn invalidate(&mut self) {
        self.materials.clear();
        self.by_key.clear();
        self.epoch += 1;
    }

    fn upload(&mut self, gpu: &Gpu, m: &Mesh) {
        let (frame, wire, patched) = (self.frame, self.wire, self.patched);
        self.gpu.entry(m.id).and_modify(|g| g.used = frame).or_insert_with(|| {
            let vertex = wgpu::BufferUsages::VERTEX;
            let mut all = std::borrow::Cow::Borrowed(&m.indices);
            let mut vertices = std::borrow::Cow::Borrowed(&m.vertices);
            let ball = |i: &[u32]| {
                let (lo, hi) = i.iter().map(|i| Vec3::from(m.vertices[*i as usize].position)).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
                ((lo + hi) / 2.0, lo.distance(hi) / 2.0)
            };
            let mut place = |i: &[u32]| {
                let first = all.len() as u32;
                all.to_mut().extend(i);
                first..all.len() as u32
            };
            let whole = 0..m.indices.len() as u32;
            let mut chunks: Vec<Piece> = m.chunks.iter().map(|c| {
                let (center, radius) = if c.indices.is_empty() { ((m.min + m.max) / 2.0, m.min.distance(m.max) / 2.0) } else { ball(&c.indices) };
                let full = if c.indices.is_empty() { whole.clone() } else { place(&c.indices) };
                let triangles = if c.indices.is_empty() { &m.indices } else { &c.indices };
                let patches = (patched && m.skin.is_empty() && triangles.len() / 3 >= patches::LEAST).then(|| {
                    let versions: Vec<(f32, &[u32])> = std::iter::once((0.0, &triangles[..])).chain(c.levels.iter().map(|l| (l.error, &l.indices[..]))).collect();
                    Patches::new(vertices.to_mut(), &versions)
                });
                Piece { center, radius, low: m.min, high: m.max, full, patches, levels: c.levels.iter().map(|l| (l.error, place(&l.indices))).collect() }
            }).collect();
            if chunks.is_empty() {
                let patches = (patched && m.skin.is_empty() && m.indices.len() / 3 >= patches::LEAST).then(|| Patches::new(vertices.to_mut(), &[(0.0, &m.indices)]));
                chunks.push(Piece { center: (m.min + m.max) / 2.0, radius: m.min.distance(m.max) / 2.0, low: m.min, high: m.max, full: whole, levels: vec![], patches });
            }
            GpuMesh {
                vertices: gpu.static_buffer("vertices", bytemuck::cast_slice(&vertices), vertex | wgpu::BufferUsages::COPY_DST),
                skin: (!m.skin.is_empty()).then(|| gpu.static_buffer("skin", bytemuck::cast_slice(&m.skin), vertex)),
                indices: gpu.static_buffer("indices", bytemuck::cast_slice(&all), wgpu::BufferUsages::INDEX),
                count: m.indices.len() as u32,
                chunks: chunks.into(),
                lines: wire.then(|| edges(&m.indices)).map(|l| (gpu.static_buffer("edges", bytemuck::cast_slice(&l), wgpu::BufferUsages::INDEX), l.len() as u32)),
                used: frame,
            }
        });
    }

    fn add_material(&mut self, w: &World, sh: &mut Shared, node: NodeId, m: &Material) -> MaterialId {
        // Everything but what the instance carries.
        let key = format!("{:?}", Material { name: String::new(), albedo: Vec4::ONE, emission: Vec3::ONE, metallic: 1.0, roughness: 1.0, ..m.clone() });
        if let Some(id) = self.by_key.get(&key) {
            return *id;
        }
        let mut errors = vec![];
        let shader = self.shaders.load(&sh.gpu.device, w, &m.shader, &m.params, &mut errors);
        sh.problems.add(node, &mut errors);
        let mut tex = |p: &Arc<str>, srgb| sh.texture(w, node, p, srgb);
        let ids = [tex(&m.albedo_texture, true), tex(&m.metallic_roughness_texture, false), tex(&m.normal_texture, false), tex(&m.emission_texture, true), tex(&m.occlusion_texture, false)];
        let has_normal = ids[2] != WHITE;
        let data = MaterialData {
            uv: [m.uv_scale.x, m.uv_scale.y, m.uv_offset.x, m.uv_offset.y],
            a: [if m.transparency == Transparency::Mask { m.alpha_cutoff } else { 0.0 }, m.normal_scale, m.unshaded as u32 as f32, m.triplanar as u32 as f32],
            b: [has_normal as u32 as f32, match m.transparency { Transparency::Blend => 1.0, Transparency::Add => 2.0, _ => 0.0 }, m.lamp_limit.max(0.0), ids.iter().enumerate().map(|(i, id)| ((*id != WHITE) as u32) << i).sum::<u32>() as f32],
        };
        let (a, b) = (sh.gpu.uniform("material", bytemuck::bytes_of(&data)), sh.gpu.uniform("params", bytemuck::cast_slice(&param_data(&m.params))));
        let mut r = vec![a.as_entire_binding(), b.as_entire_binding()];
        r.extend(ids.iter().enumerate().map(|(i, id)| wgpu::BindingResource::TextureView(&sh.textures.get(if i == 2 && !has_normal { FLAT_NORMAL } else { *id }).view)));
        r.push(wgpu::BindingResource::Sampler(sh.textures.sampler(!m.nearest, true)));
        let bind = sh.gpu.bind(&self.material_layout, &r);
        self.materials.push(GpuMaterial { bind, shader, transparency: m.transparency, double_sided: m.double_sided });
        let id = self.materials.len() as MaterialId - 1;
        self.by_key.insert(key, id);
        id
    }

    fn part(&mut self, w: &World, sh: &mut Shared, node: NodeId, mesh: &Mesh, m: &Material) -> NodePart {
        NodePart {
            mesh: mesh.id,
            material: self.add_material(w, sh, node, m),
            albedo: m.albedo,
            emission: m.emission,
            metallic: m.metallic,
            roughness: m.roughness,
            skinned: !mesh.skin.is_empty(),
            chunks: self.gpu[&mesh.id].chunks.clone(),
        }
    }

    pub fn own_material(w: &World, sh: &mut Shared, id: NodeId) -> Option<Material> {
        mote_model::node_material(w, id).unwrap_or_else(|e| {
            sh.error(id, e);
            None
        })
    }

    /// Parts of a `MeshInstance3D`.
    pub fn of_node(&mut self, w: &World, sh: &mut Shared, id: NodeId) -> Rc<Vec<NodePart>> {
        use MeshInstance3D as M;
        let n = w.node(id);
        let key = [GeometryInstance3D::material, M::mesh, M::size, M::segments, M::mesh_file, M::custom, M::cuts].map(|p| n.v(p));
        let epoch = self.epoch + sh.textures.epoch;
        let cached = self.nodes.get(&id).filter(|c| c.epoch == epoch && c.key.iter().zip(key).all(|(a, b)| same(std::slice::from_ref(a), std::slice::from_ref(b)))).map(|c| c.value.clone());
        if let Some(v) = cached {
            if v.iter().all(|p| self.touch(p.mesh)) {
                return v;
            }
        }
        let parts = mote_model::node_parts(w, id).unwrap_or_else(|e| {
            sh.error(id, e);
            vec![]
        });
        let own = Self::own_material(w, sh, id);
        let value = Rc::new(parts.iter().filter(|p| !p.mesh.indices.is_empty()).map(|p| {
            self.upload(&sh.gpu, &p.mesh);
            self.part(w, sh, id, &p.mesh, &own.as_ref().map_or_else(|| (*p.material).clone(), |o| o.on(&p.material)))
        }).collect::<Vec<_>>());
        // Loading images may have changed the epoch.
        self.nodes.insert(id, Cached { key: key.map(Value::clone).into(), epoch: self.epoch + sh.textures.epoch, value: value.clone() });
        value
    }

    /// A mesh that a module made for a node.
    pub fn made(&mut self, w: &World, sh: &mut Shared, node: NodeId, mesh: &Mesh, material: &Material) -> NodePart {
        self.upload(&sh.gpu, mesh);
        self.part(w, sh, node, mesh, material)
    }

    fn touch(&mut self, id: MeshId) -> bool {
        let frame = self.frame;
        self.gpu.get_mut(&id).map(|m| m.used = frame).is_some()
    }

    /// Model and parts of a `Model3D` or another node with a `model`, by mesh of the file.
    pub fn of_model(&mut self, w: &World, sh: &mut Shared, id: NodeId, model: usize) -> Option<(Arc<Model>, ModelParts)> {
        let n = w.node(id);
        let key = [n.v(GeometryInstance3D::material).clone(), n.v(model).clone()];
        let epoch = self.epoch + sh.textures.epoch;
        let cached = self.models.get(&(id, model)).filter(|c| c.epoch == epoch && same(&c.key, &key)).map(|c| c.value.clone());
        if let Some(v) = cached {
            let ready = v.as_ref().is_none_or(|(_, p)| p.iter().flatten().all(|p| self.touch(p.mesh)));
            if ready {
                return v;
            }
        }
        let value = match mote_model::load(&w.assets, n.str(model)) {
            Ok(m) => {
                let own = Self::own_material(w, sh, id);
                let parts = m.meshes.iter().map(|mesh| mesh.parts.iter().map(|p| {
                    self.upload(&sh.gpu, &p.mesh);
                    self.part(w, sh, id, &p.mesh, &own.as_ref().map_or_else(|| (*p.material).clone(), |o| o.on(&p.material)))
                }).collect()).collect();
                Some((m, Rc::new(parts)))
            }
            Err(e) => {
                sh.error(id, e);
                None
            }
        };
        self.models.insert((id, model), Cached { key: key.into(), epoch: self.epoch + sh.textures.epoch, value: value.clone() });
        value
    }

    /// The models that crowds wear and that are not loaded yet.
    fn waiting_bodies<'a>(&'a self, w: &'a World) -> impl Iterator<Item = (NodeId, usize, &'a str)> + 'a {
        use CrowdInstance3D as C;
        w.of_type(C::ID).into_iter().flat_map(move |id| [C::model, C::far_model].map(|model| (id, model, w.node(id).str(model)))).filter(|b| !b.2.is_empty() && !self.bodies.contains(b.2))
    }

    /// How many calls of [`Meshes::next_body`] have something to load.
    pub fn bodies_waiting(&self, w: &World) -> usize {
        self.waiting_bodies(w).map(|b| b.2).collect::<HashSet<_>>().len()
    }

    /// Load one more model that a crowd wears. False when all were loaded.
    pub fn next_body(&mut self, w: &World, sh: &mut Shared) -> bool {
        let Some((id, model, file)) = self.waiting_bodies(w).next().map(|(id, model, file)| (id, model, file.to_string())) else { return false };
        self.bodies.insert(file.into());
        self.of_model(w, sh, id, model);
        true
    }

    /// A copy of a mesh with morph targets applied, kept per node and part.
    pub fn morphed(&mut self, gpu: &Gpu, node: NodeId, part: (usize, usize), mesh: &Mesh, weights: &[f32]) -> MeshId {
        // Ids from the model crate count up from 1; the top bit keeps these apart.
        let id = 1 << 63 | node.0.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 1 ^ ((part.0 as u64) << 8 | part.1 as u64);
        let mut v = mesh.vertices.clone();
        for (m, w) in mesh.morphs.iter().zip(weights).filter(|(_, w)| **w != 0.0) {
            for ((i, p), n) in m.points.iter().zip(&m.positions).zip(&m.normals) {
                let x = &mut v[*i as usize];
                x.position = (Vec3::from(x.position) + *p * *w).into();
                x.normal = (Vec3::from(x.normal) + *n * *w).into();
            }
        }
        match self.gpu.get_mut(&id) {
            Some(g) if g.vertices.size() as usize == size_of_val(&v[..]) && g.count as usize == mesh.indices.len() => {
                g.used = self.frame;
                gpu.queue.write_buffer(&g.vertices, 0, bytemuck::cast_slice(&v));
            }
            _ => {
                self.gpu.remove(&id);
                self.upload(gpu, &Mesh { id, vertices: v, indices: mesh.indices.clone(), skin: mesh.skin.clone(), ..Default::default() });
            }
        }
        id
    }
}
