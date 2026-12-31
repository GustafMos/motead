#![forbid(unsafe_code)]
//! 3D models: loads glTF files, builds primitive and custom meshes, samples skeletal poses, and
//! runs the animation state of `Model3D` nodes. Needs no GPU; `mote-render` draws the results.
//!
//! Files are parsed once per thread and shared; call [`invalidate`] when one changes.

pub mod crowd;
pub mod cut;
pub mod extra;
pub mod human;
mod load;
mod material;
mod mesh;
pub mod made;
mod module;
pub mod moves;
mod pose;
pub mod save;
pub mod touch;

pub use bytemuck;
pub use extra::{Chunk, Extra, Level};
pub use load::file_key;
pub use material::{params, to_linear, Material, Param, Transparency};
pub use mesh::{color_or_white, instance_transform, primitive, Mesh, Morph, SkinVertex, Vertex};
pub use module::{anim_state, bone_of, Models};
pub use pose::{AnimState, Animation, Channel, Curve, Pose, Trs};

use glam::{Mat4, Vec3};
use mote_core::world::{MeshRef, TriMesh};
use mote_core::{glam, nodes, AssetSource, NodeId, Value, World};
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, OnceLock};

/// Decoded picture: sRGB, straight alpha, rows from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// PNG, JPEG or WebP.
    pub fn decode(bytes: &[u8]) -> Result<Image, String> {
        let i = image::load_from_memory(bytes).map_err(|e| e.to_string())?.into_rgba8();
        Ok(Image { width: i.width(), height: i.height(), rgba: i.into_raw() })
    }
    /// Half the size, averaged in linear light and weighted by alpha.
    pub fn half(&self) -> Image {
        let (w, h, px) = (&self.width, &self.height, &self.rgba);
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
        Image { width: nw as u32, height: nh as u32, rgba: out }
    }
    /// Down to a single pixel.
    pub fn smaller(&self) -> Vec<Image> {
        std::iter::successors((self.width.max(self.height) > 1).then(|| self.half()), |i| (i.width.max(i.height) > 1).then(|| i.half())).collect()
    }
}

/// Triangles that share a material.
#[derive(Clone, Debug)]
pub struct Part {
    pub mesh: Arc<Mesh>,
    pub material: Arc<Material>,
}

pub struct NamedMesh {
    pub name: String,
    pub parts: Vec<Part>,
    /// Morph weights at rest.
    pub weights: Vec<f32>,
    /// Names of the morph targets, where the file has them.
    pub shapes: Vec<String>,
}

#[derive(Clone)]
pub struct ModelNode {
    pub name: String,
    pub parent: Option<usize>,
    pub rest: Trs,
    /// `"spread"` among the extras of an upper arm in the file: by how many radians every move holds that arm further away
    /// from the body, for people who are wider than those the moves were made for. The model rests like that.
    pub spread: f32,
    /// `"casts": false` among the extras: this node throws no shadow in a crowd.
    pub casts: bool,
    pub mesh: Option<usize>,
    pub skin: Option<usize>,
}

pub struct Skin {
    pub joints: Vec<usize>,
    pub inverse: Vec<Mat4>,
}

pub struct Model {
    pub path: String,
    pub meshes: Vec<NamedMesh>,
    pub nodes: Vec<ModelNode>,
    /// Nodes of the default scene, parents first.
    pub order: Vec<usize>,
    pub skins: Vec<Skin>,
    pub animations: Vec<Arc<Animation>>,
    /// The bones of a person, or what is missing to be one.
    pub human: Result<human::Human, String>,
    /// Moves from packs that a person can use, and those already made for this skeleton.
    pub library: Arc<moves::Library>,
    baked: Mutex<HashMap<String, Arc<Animation>>>,
    pub materials: Vec<Arc<Material>>,
    pub images: Vec<Arc<Image>>,
    /// Each of them in half the size, a quarter and so on, where that was worked out beforehand.
    pub smaller: Vec<Vec<Image>>,
    /// Bounds in the rest pose.
    pub min: Vec3,
    pub max: Vec3,
    /// The rest pose as static geometry, one part per material.
    pub flat: Vec<Part>,
}

type Loaded = (Weak<dyn AssetSource>, Result<Arc<Model>, String>);
type Custom = (Weak<dyn AssetSource>, Result<Arc<Mesh>, String>);

thread_local! {
    static MODELS: RefCell<HashMap<String, Loaded>> = Default::default();
    /// Models that were given back, until the renderer knows.
    static FORGOTTEN: RefCell<Vec<String>> = Default::default();
    static CUSTOM: RefCell<HashMap<String, Custom>> = Default::default();
    static LIBRARY: RefCell<Option<(Weak<dyn AssetSource>, Arc<moves::Library>)>> = Default::default();
    static PRIMITIVES: RefCell<HashMap<(String, [u32; 3], u32), Arc<Mesh>>> = Default::default();
}

/// A made model as the only file there is: it needs no other.
struct One<'a>(&'a str, Arc<[u8]>);
impl AssetSource for One<'_> {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        (path == self.0).then(|| self.1.clone())
    }
    fn list(&self) -> Vec<String> {
        vec![self.0.to_string()]
    }
}

/// A few files that were read already.
struct Few(Vec<(String, Arc<[u8]>)>);
impl AssetSource for Few {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        self.0.iter().find(|f| f.0 == path).map(|f| f.1.clone())
    }
    fn list(&self) -> Vec<String> {
        self.0.iter().map(|f| f.0.clone()).collect()
    }
}

/// Parsed model file, from the cache when possible. Failures are cached too.
pub fn load(assets: &Rc<dyn AssetSource>, path: &str) -> Result<Arc<Model>, String> {
    MODELS.with_borrow_mut(|c| {
        if let Some((src, m)) = c.get(path) {
            if src.ptr_eq(&Rc::downgrade(assets)) {
                return m.clone();
            }
        }
        let m = if path.starts_with("made/") { made::read(path).and_then(|bytes| made::take(path).map_or_else(|| load::load(&One(path, bytes), path, true), Ok)) } else { load::load(&**assets, path, true) }.map(|m| Arc::new(Model { library: library(assets), ..m }));
        // A made model that was asked for too early may well be there the next time.
        if m.is_ok() || !path.starts_with("made/") {
            c.insert(path.into(), (Rc::downgrade(assets), m.clone()));
        }
        m
    })
}

/// The mesh in a file of a `custom` mesh. All nodes that show the same file share it, on the graphics card too.
pub fn custom(w: &World, path: &str) -> Result<Arc<Mesh>, String> {
    let source = Rc::downgrade(&w.assets);
    if let Some(m) = CUSTOM.with_borrow(|c| c.get(path).filter(|(src, _)| src.ptr_eq(&source)).map(|(_, m)| m.clone())) {
        return m;
    }
    let m = w.read_resource(path, "mesh").and_then(|v| Mesh::from_value(&v)).map(|m| Arc::new(lighter(&*w.assets, path, m)));
    CUSTOM.with_borrow_mut(|c| c.insert(path.into(), (source, m.clone())));
    m
}

/// The mesh of a `.mesh` file as it is written, for tools.
pub fn written(assets: &dyn AssetSource, path: &str) -> Result<Mesh, String> {
    let bytes = assets.read(path).ok_or_else(|| format!("{path} does not exist"))?;
    World::parse_resource(path, &bytes, "mesh").and_then(|v| Mesh::from_value(&v))
}

/// With the versions for far away that `mote-import` has made, unless the file brings its own.
fn lighter(assets: &dyn AssetSource, path: &str, mut m: Mesh) -> Mesh {
    if m.chunks.is_empty() && path.ends_with(".mesh") {
        if let Some(e) = file_key(assets, path).and_then(|key| extra::find(assets, path, key)).and_then(|e| e.into_iter().next()) {
            e.apply(&mut m);
        }
    }
    m
}

/// A file that [`ahead`] can read before a picture needs it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Need {
    Model(String),
    /// Of a `custom` mesh.
    Mesh(String),
}

/// The files of models and meshes that nodes show and that nobody has read yet, each once.
pub fn needs(w: &World) -> Vec<Need> {
    use nodes::{CrowdInstance3D as C, MeshInstance3D as M, Model3D as D};
    let mut seen = std::collections::HashSet::new();
    let mut all = vec![];
    let mut add = |n: Need| {
        let (Need::Model(path) | Need::Mesh(path)) = &n;
        if path.is_empty() || path.starts_with("made/") || seen.contains(&n) {
            return;
        }
        let read = match &n {
            Need::Model(p) => MODELS.with_borrow(|c| c.get(p).is_some_and(|m| m.0.ptr_eq(&Rc::downgrade(&w.assets)))),
            Need::Mesh(p) => CUSTOM.with_borrow(|c| c.get(p).is_some_and(|m| m.0.ptr_eq(&Rc::downgrade(&w.assets)))),
        };
        seen.insert(n.clone());
        if !read {
            all.push(n);
        }
    };
    for id in w.of_type(M::ID) {
        let n = w.node(id);
        match (n.str(M::mesh), n.v(M::custom)) {
            ("file", _) => add(Need::Model(split(n.str(M::mesh_file)).0.into())),
            ("custom", Value::Str(p)) => add(Need::Mesh(p.to_string())),
            _ => {}
        }
    }
    w.of_type(D::ID).into_iter().for_each(|id| add(Need::Model(w.node(id).str(D::model).into())));
    w.of_type(C::ID).into_iter().for_each(|id| [C::model, C::far_model].into_iter().for_each(|m| add(Need::Model(w.node(id).str(m).into()))));
    all
}

/// Read these files on all cores of the processor and keep them as [`load`] and [`custom`] do. What does not work this
/// way, such as a model in several files, is left for them.
pub fn ahead(w: &World, needs: &[Need]) {
    enum Done {
        Model(Result<Model, String>),
        Mesh(Result<Arc<Mesh>, String>),
    }
    // Files are read here, because their source belongs to this thread.
    let files: Vec<Few> = needs.iter().map(|n| Few(match n {
        Need::Model(p) | Need::Mesh(p) => [p.clone(), extra::file(p)],
    }.into_iter().filter_map(|p| w.assets.read(&p).map(|b| (p, b))).collect())).collect();
    let one = |i: usize| match &needs[i] {
        Need::Model(p) => Done::Model(load::load(&files[i], p, true)),
        Need::Mesh(p) => Done::Mesh(written(&files[i], p).map(|m| Arc::new(lighter(&files[i], p, m)))),
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || std::iter::from_fn(|| Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).filter(|i| *i < needs.len())).map(|i| (i, one(i))).collect::<Vec<_>>();
    #[cfg(target_arch = "wasm32")]
    let done = work();
    #[cfg(not(target_arch = "wasm32"))]
    let done = std::thread::scope(|s| {
        let others: Vec<_> = (1..std::thread::available_parallelism().map_or(1, |n| n.get()).min(needs.len())).map(|_| s.spawn(work)).collect();
        let mut done = work();
        done.extend(others.into_iter().flat_map(|t| t.join().unwrap_or_default()));
        done
    });
    let source = Rc::downgrade(&w.assets);
    for (i, d) in done {
        match (&needs[i], d) {
            (Need::Model(p), Done::Model(Ok(m))) => drop(MODELS.with_borrow_mut(|c| c.insert(p.clone(), (source.clone(), Ok(Arc::new(Model { library: library(&w.assets), ..m })))))),
            (Need::Mesh(p), Done::Mesh(Ok(m))) => drop(CUSTOM.with_borrow_mut(|c| c.insert(p.clone(), (source.clone(), Ok(m))))),
            // The usual way says what is wrong.
            (Need::Model(p), _) => drop(load(&w.assets, p)),
            (Need::Mesh(p), _) => drop(custom(w, p)),
        }
    }
}

/// A model without the cache and without what was worked out for it before, for tools.
pub fn parse(assets: &dyn AssetSource, path: &str) -> Result<Model, String> {
    load::load(assets, path, false)
}

/// Give a made model back. Everything about it is freed, here and on the graphics card.
pub fn forget(path: &str) {
    made::forget(path);
    MODELS.with_borrow_mut(|c| c.remove(path));
    FORGOTTEN.with_borrow_mut(|f| f.push(path.into()));
}
/// The paths given back since the last question.
pub fn forgotten() -> Vec<String> {
    FORGOTTEN.take()
}

/// The moves of all packs of a game.
pub fn library(assets: &Rc<dyn AssetSource>) -> Arc<moves::Library> {
    LIBRARY.with_borrow_mut(|l| match l {
        Some((src, l)) if src.ptr_eq(&Rc::downgrade(assets)) => l.clone(),
        _ => {
            let new = Arc::new(moves::Library::open(&**assets));
            *l = Some((Rc::downgrade(assets), new.clone()));
            new
        }
    })
}

/// Forget a changed file, or everything when `path` is empty.
pub fn invalidate(path: &str) {
    if path.is_empty() || path.starts_with("packs/") {
        LIBRARY.take();
        MODELS.take();
        CUSTOM.take();
        return;
    }
    CUSTOM.with_borrow_mut(|c| c.remove(path));
    // A `.gltf` also depends on the files beside it, so any change there drops it.
    let dir = path.rfind('/').map_or("", |i| &path[..=i]);
    MODELS.with_borrow_mut(|c| c.retain(|k, _| k != path && !(k.ends_with(".gltf") && k.starts_with(dir))));
}

/// Split `models/a.glb#Mesh` into file and mesh name.
fn split(path: &str) -> (&str, Option<&str>) {
    path.split_once('#').map_or((path, None), |(f, m)| (f, Some(m)))
}

impl Model {
    /// Parts of one mesh by mesh or node name, or of the whole model.
    pub fn parts(&self, name: Option<&str>) -> Result<&[Part], String> {
        let Some(name) = name else { return Ok(&self.flat) };
        let by_node = || self.nodes.iter().find(|n| n.name == name).and_then(|n| n.mesh);
        let mesh = self.meshes.iter().position(|m| m.name == name).or_else(by_node);
        mesh.map(|m| &self.meshes[m].parts[..]).ok_or_else(|| format!("{} has no mesh `{name}`. Meshes: {}", self.path, self.meshes.iter().map(|m| &*m.name).collect::<Vec<_>>().join(", ")))
    }

    /// What the file contains, for agents: sizes, meshes, animations, materials and problems.
    pub fn describe(&self) -> serde_json::Value {
        let v = |v: Vec3| json!(v.to_array().map(|x| (x as f64 * 1e4).round() / 1e4));
        let size = self.max - self.min;
        let mut notes = Vec::new();
        if size.max_element() > 100.0 {
            notes.push(format!("The model is {:.0} m large; it may be in centimetres. Use a scale of 0.01.", size.max_element()));
        } else if size.max_element() < 0.05 {
            notes.push(format!("The model is only {:.4} m large.", size.max_element()));
        }
        if self.flat.is_empty() {
            notes.push("The default scene contains no triangles.".into());
        }
        let tree = |i: &usize| {
            let n = &self.nodes[*i];
            json!({"name": n.name, "parent": n.parent.map(|p| &self.nodes[p].name), "mesh": n.mesh.map(|m| &self.meshes[m].name)})
        };
        json!({
            "file": self.path,
            "bounds": {"min": v(self.min), "max": v(self.max), "size": v(size)},
            "triangles": self.flat.iter().map(|p| p.mesh.indices.len() / 3).sum::<usize>(),
            "animations": self.animations.iter().map(|a| json!({"name": a.name, "seconds": (a.length as f64 * 1e3).round() / 1e3})).collect::<Vec<_>>(),
            "person": match &self.human {
                Ok(h) => json!({"leg": (h.leg as f64 * 1e3).round() / 1e3, "moves_from_packs": self.library.names().count()}),
                Err(missing) => json!(format!("no; bones not found: {missing}")),
            },
            "meshes": self.meshes.iter().map(|m| {
                let bound = |f: fn(Vec3, Vec3) -> Vec3, g: fn(&Mesh) -> Vec3| m.parts.iter().map(|p| g(&p.mesh)).reduce(f).unwrap_or_default();
                let (lo, hi) = (bound(Vec3::min, |m| m.min), bound(Vec3::max, |m| m.max));
                json!({
                    "name": m.name, "use_as": format!("{}#{}", self.path, m.name), "min": v(lo), "max": v(hi),
                    "triangles": m.parts.iter().map(|p| p.mesh.indices.len() / 3).sum::<usize>(),
                    "triangles_far_away": m.parts.iter().map(|p| p.mesh.least() / 3).sum::<usize>(),
                    "vertices": m.parts.iter().map(|p| p.mesh.vertices.len()).sum::<usize>(),
                    "materials": m.parts.iter().map(|p| &p.material.name).collect::<Vec<_>>(),
                    "skinned": m.parts.iter().any(|p| !p.mesh.skin.is_empty()),
                    "morph_targets": m.parts.first().map_or(0, |p| p.mesh.morphs.len()),
                })
            }).collect::<Vec<_>>(),
            "materials": self.materials.iter().map(|m| json!({"name": m.name, "albedo": m.albedo.to_array(), "albedo_texture": &*m.albedo_texture, "metallic": m.metallic, "roughness": m.roughness})).collect::<Vec<_>>(),
            "images": self.images.iter().map(|i| [i.width, i.height]).collect::<Vec<_>>(),
            "nodes": self.order.iter().map(tree).collect::<Vec<_>>(),
            "joints": self.skins.iter().map(|s| s.joints.len()).collect::<Vec<_>>(),
            "notes": notes,
        })
    }
}

/// Meshes and own materials of a `MeshInstance3D` or `MultiMeshInstance3D`. The node's
/// `material` property is not applied here.
pub fn node_parts(w: &World, id: NodeId) -> Result<Vec<Part>, String> {
    let mut parts = whole_parts(w, id)?;
    let cuts = cut::cuts(w.node(id).v(nodes::MeshInstance3D::cuts))?;
    if !cuts.is_empty() {
        for p in &mut parts {
            p.mesh = Arc::new(cut::cut(&p.mesh, &cuts));
        }
    }
    Ok(parts)
}

fn whole_parts(w: &World, id: NodeId) -> Result<Vec<Part>, String> {
    use nodes::MeshInstance3D as M;
    let n = w.node(id);
    let one = |mesh| Ok(vec![Part { mesh, material: default_material() }]);
    match n.str(M::mesh) {
        "file" => {
            let (file, mesh) = split(n.str(M::mesh_file));
            if file.is_empty() {
                return Err("mesh is `file` but mesh_file is empty".into());
            }
            Ok(load(&w.assets, file)?.parts(mesh)?.to_vec())
        }
        "custom" => one(match n.v(M::custom) {
            Value::Str(path) if !path.is_empty() => custom(w, path)?,
            _ => Arc::new(Mesh::from_value(&w.resource(id, M::custom)?)?),
        }),
        kind => {
            let (size, seg) = (n.vec3(M::size), n.i64(M::segments) as u32);
            let key = (kind.to_string(), size.to_array().map(f32::to_bits), seg);
            one(PRIMITIVES.with_borrow_mut(|c| {
                // Tweened sizes would otherwise pile up.
                if c.len() > 512 {
                    c.clear();
                }
                c.entry(key).or_insert_with(|| Arc::new(primitive(kind, size, seg))).clone()
            }))
        }
    }
}

fn default_material() -> Arc<Material> {
    thread_local!(static M: Arc<Material> = Default::default());
    M.with(Arc::clone)
}

/// For `World::mesh_loader`: triangles in the node's or file's local space.
pub fn mesh_loader(w: &World, r: MeshRef) -> Result<TriMesh, String> {
    let parts = match r {
        MeshRef::File(p) => {
            let (file, mesh) = split(p);
            load(&w.assets, file)?.parts(mesh)?.to_vec()
        }
        MeshRef::Node(id) => {
            let n = w.get_node(id).ok_or("the node no longer exists")?;
            if n.is(nodes::Model3D::ID) {
                load(&w.assets, n.str(nodes::Model3D::model))?.flat.clone()
            } else if n.is(nodes::MeshInstance3D::ID) {
                node_parts(w, id)?
            } else {
                return Err(format!("{} is a {}, not a MeshInstance3D or Model3D", w.path_of(id), n.node_type().name()));
            }
        }
    };
    let mut out = TriMesh::default();
    let mut add = |m: Mat4| {
        for p in &parts {
            let base = out.positions.len() as u32;
            out.positions.extend(p.mesh.vertices.iter().map(|v| m.transform_point3(v.position.into())));
            out.indices.extend(p.mesh.indices.iter().map(|i| i + base));
        }
    };
    match r {
        MeshRef::Node(id) if w.node(id).is(nodes::MultiMeshInstance3D::ID) => {
            w.node(id).v(nodes::MultiMeshInstance3D::instances).as_list().iter().for_each(|v| add(instance_transform(v)));
        }
        _ => add(Mat4::IDENTITY),
    }
    if out.indices.is_empty() {
        return Err("the mesh has no triangles".into());
    }
    // Vertices of simpler versions would change shapes, and nothing that is only for the eye may do so.
    let mut used = vec![false; out.positions.len()];
    out.indices.iter().for_each(|i| used[*i as usize] = true);
    let mut n = 0;
    let new: Vec<u32> = used.iter().map(|u| { n += *u as u32; n.wrapping_sub(1) }).collect();
    out.indices.iter_mut().for_each(|i| *i = new[*i as usize]);
    let mut u = used.iter();
    out.positions.retain(|_| *u.next().expect("one each"));
    Ok(out)
}

/// The node's `material` property when it is set.
pub fn node_material(w: &World, id: NodeId) -> Result<Option<Material>, String> {
    let v = w.resource(id, nodes::GeometryInstance3D::material)?;
    match &v {
        Value::Map(m) if !m.is_empty() => Material::from_value(&v).map(Some),
        _ => Ok(None),
    }
}
