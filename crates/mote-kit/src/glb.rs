//! Collects materials, shared meshes and nodes, and writes them as one binary glTF file.

use crate::maths::*;
use crate::mesh::Mesh;
use crate::paint::Painted;
use serde_json::{Value, json};
use std::collections::HashMap;

pub struct Look {
    pub name: &'static str,
    /// The colors are multiplied by this where it is above 0: for a game that lights the model once more.
    pub light: f32,
    pub paint: Option<Painted>,
    /// Size of the picture on the model; 1 where `uv` runs from 0 to 1.
    pub metres: f32,
    pub rough: f32,
    pub metal: f32,
    /// Light that it gives off.
    pub glow: Vec3,
    pub double: bool,
    /// Only the colors of the picture: no relief and no gloss.
    pub plain: bool,
    /// Directions (x right, y up, z out) and roughness of every pixel of `paint`, where they are known.
    pub skin: Option<(Vec<Vec3>, Vec<f32>)>,
}

impl Default for Look {
    fn default() -> Look { Look { name: "", paint: None, metres: 1.0, rough: 1.0, metal: 0.0, glow: Vec3::ZERO, double: false, plain: false, skin: None, light: 0.0 } }
}

/// Bones of a person: node numbers, and for every vertex of the mesh four bones and weights.
pub struct Skin {
    pub joints: Vec<usize>,
    pub bones: Vec<[u8; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// From where the vertices stand to every bone at rest.
    pub binds: Vec<Mat4>,
    /// Shapes that a face can take: name, and how far every vertex moves.
    pub faces: Vec<(String, Vec<Vec3>)>,
    /// Further meshes on the same bones.
    pub also: Vec<Hung>,
}

/// A mesh on the bones of a [`Skin`]: for every vertex four bones and weights, and the shapes of its face.
pub struct Hung {
    pub mesh: MeshId,
    pub bones: Vec<[u8; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub faces: Vec<(String, Vec<Vec3>)>,
    /// How the directions turn with each of `faces`, or nothing.
    pub bends: Vec<Vec<Vec3>>,
}

/// A move: the turns and places of nodes at the same times. The last key of a loop is its first one.
pub struct Motion {
    pub name: String,
    /// Seconds.
    pub times: Vec<f32>,
    pub turns: Vec<(usize, Vec<Quat>)>,
    pub places: Vec<(usize, Vec<Vec3>)>,
    /// Metres in a second at which feet do not slide, 0 for moves on the spot.
    pub speed: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeshId(usize);
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LookId(usize);

struct Node {
    name: String,
    parent: Option<usize>,
    at: Mat4,
    mesh: Option<MeshId>,
    /// How far every move holds this arm away from the body, in radians.
    spread: f32,
    casts: bool,
}

#[derive(Default)]
pub struct Scene {
    looks: Vec<Look>,
    meshes: Vec<(String, Vec<(Mesh, LookId)>)>,
    nodes: Vec<Node>,
    named: HashMap<String, MeshId>,
    pub skin: Option<Skin>,
    pub motions: Vec<Motion>,
}

impl Scene {
    pub fn look(&mut self, look: Look) -> LookId {
        self.looks.push(look);
        LookId(self.looks.len() - 1)
    }
    /// The mesh of this name, made on first use.
    pub fn shared(&mut self, name: &str, look: LookId, make: impl FnOnce() -> Mesh) -> MeshId {
        if let Some(&id) = self.named.get(name) {
            return id;
        }
        let id = self.mesh(name, vec![(make(), look)]);
        self.named.insert(name.into(), id);
        id
    }
    pub fn mesh(&mut self, name: &str, parts: Vec<(Mesh, LookId)>) -> MeshId {
        self.meshes.push((name.into(), parts.into_iter().filter(|p| !p.0.v.is_empty()).collect()));
        MeshId(self.meshes.len() - 1)
    }
    pub fn node(&mut self, name: &str, parent: Option<usize>, at: Mat4, mesh: Option<MeshId>) -> usize {
        // glTF allows no mesh without triangles.
        let mesh = mesh.filter(|m| !self.meshes[m.0].1.is_empty());
        self.nodes.push(Node { name: name.into(), parent, at, mesh, spread: 0.0, casts: true });
        self.nodes.len() - 1
    }

    /// Moves of the engine hold the arm that begins with this node further away from the body.
    pub fn spread(&mut self, node: usize, radians: f32) { self.nodes[node].spread = radians; }

    /// This node throws no shadow in the engine.
    pub fn casts_none(&mut self, node: usize) { self.nodes[node].casts = false; }

    pub fn finish(self) -> Vec<u8> {
        let mut w = Writer::default();
        let used: Vec<bool> = (0..self.looks.len()).map(|i| self.meshes.iter().any(|m| m.1.iter().any(|p| p.1.0 == i))).collect();
        let mut place = vec![0; self.looks.len()];
        let mut materials = vec![];
        for (i, look) in self.looks.iter().enumerate().filter(|(i, _)| used[*i]) {
            place[i] = materials.len();
            materials.push(w.material(look));
        }
        let mut used_mesh: Vec<Option<usize>> = vec![None; self.meshes.len()];
        let mut meshes = vec![];
        for n in &self.nodes {
            let Some(MeshId(m)) = n.mesh else { continue };
            if used_mesh[m].is_some() {
                continue;
            }
            used_mesh[m] = Some(meshes.len());
            let (name, parts) = &self.meshes[m];
            let hung: Option<Bound> = self.skin.as_ref().map(|s| s.also.iter().find(|h| h.mesh.0 == m).map_or((&s.bones[..], &s.weights[..], &s.faces[..], &[][..]), |h| (&h.bones[..], &h.weights[..], &h.faces[..], &h.bends[..])));
            let prims: Vec<Value> = parts.iter().map(|(mesh, LookId(l))| w.primitive(mesh, self.looks[*l].metres, hung, place[*l])).collect();
            let mut mesh = json!({ "name": name, "primitives": prims });
            if let Some((_, _, faces, _)) = hung.filter(|h| !h.2.is_empty()) {
                mesh["weights"] = json!(vec![0; faces.len()]);
                mesh["extras"] = json!({ "targetNames": faces.iter().map(|f| &f.0).collect::<Vec<_>>() });
            }
            meshes.push(mesh);
        }
        let mut nodes: Vec<Value> = vec![];
        for (i, n) in self.nodes.iter().enumerate() {
            let mut o = json!({ "name": n.name });
            let (s, r, t) = n.at.to_scale_rotation_translation();
            if t != Vec3::ZERO {
                o["translation"] = nums(&t.to_array(), 1e4);
            }
            if r != Quat::IDENTITY {
                o["rotation"] = nums(&r.normalize().to_array(), 1e6);
            }
            if (s - Vec3::ONE).abs().max_element() > 1e-4 {
                o["scale"] = nums(&s.to_array(), 1e5);
            }
            if let Some(MeshId(m)) = n.mesh {
                o["mesh"] = json!(used_mesh[m]);
                if self.skin.is_some() {
                    o["skin"] = json!(0);
                }
            }
            let kids: Vec<usize> = if n.mesh.is_some() { vec![] } else { (i + 1..self.nodes.len()).filter(|&k| self.nodes[k].parent == Some(i)).collect() };
            if !kids.is_empty() {
                o["children"] = json!(kids);
            }
            if n.spread != 0.0 { o["extras"] = json!({ "spread": (n.spread as f64 * 1000.0).round() / 1000.0 }); }
            if !n.casts { o["extras"] = json!({ "casts": false }); }
            nodes.push(o);
        }
        let roots: Vec<usize> = (0..self.nodes.len()).filter(|&i| self.nodes[i].parent.is_none()).collect();
        let mut js = json!({
            "asset": { "version": "2.0", "generator": "mote-kit" },
            "scene": 0, "scenes": [{ "nodes": roots }],
            "nodes": nodes, "meshes": meshes, "materials": materials,
        });
        if let Some(s) = &self.skin {
            let inverse: Vec<f32> = s.binds.iter().flat_map(|m| m.to_cols_array()).collect();
            let a = w.accessor(bytes(&inverse), 5126, "MAT4", s.joints.len(), None);
            js["skins"] = json!([{ "joints": s.joints, "inverseBindMatrices": a }]);
        }
        if !self.motions.is_empty() {
            js["animations"] = self.motions.iter().map(|m| w.motion(m)).collect();
        }
        if !w.images.is_empty() {
            js["images"] = json!(w.images);
            js["textures"] = json!((0..w.images.len()).map(|i| json!({ "source": i, "sampler": 0 })).collect::<Vec<_>>());
            js["samplers"] = json!([{ "wrapS": 10497, "wrapT": 10497, "magFilter": 9729, "minFilter": 9987 }]);
        }
        js["accessors"] = json!(w.accessors);
        js["bufferViews"] = json!(w.views);
        w.blob.resize(w.blob.len().next_multiple_of(4), 0);
        js["buffers"] = json!([{ "byteLength": w.blob.len() }]);
        let mut text = js.to_string().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let mut out = Vec::with_capacity(28 + text.len() + w.blob.len());
        for v in [0x4654_6C67, 2, (28 + text.len() + w.blob.len()) as u32, text.len() as u32, 0x4E4F_534A] {
            out.extend(v.to_le_bytes());
        }
        out.extend(text);
        out.extend((w.blob.len() as u32).to_le_bytes());
        out.extend(0x004E_4942u32.to_le_bytes());
        out.extend(w.blob);
        out
    }
}

fn nums(v: &[f32], per: f64) -> Value { json!(v.iter().map(|&x| (x as f64 * per).round() / per).collect::<Vec<f64>>()) }
fn bytes(v: &[f32]) -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() }

/// Bones, weights and face shapes of the vertices of one mesh.
type Bound<'a> = (&'a [[u8; 4]], &'a [[f32; 4]], &'a [(String, Vec<Vec3>)], &'a [Vec<Vec3>]);

#[derive(Default)]
struct Writer {
    blob: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    images: Vec<Value>,
}

impl Writer {
    fn view(&mut self, b: Vec<u8>, target: Option<u32>) -> usize {
        self.blob.resize(self.blob.len().next_multiple_of(4), 0);
        let mut v = json!({ "buffer": 0, "byteOffset": self.blob.len(), "byteLength": b.len() });
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.blob.extend(b);
        self.views.push(v);
        self.views.len() - 1
    }
    fn accessor(&mut self, b: Vec<u8>, component: u32, kind: &str, count: usize, target: Option<u32>) -> usize {
        let view = self.view(b, target);
        let mut a = json!({ "bufferView": view, "componentType": component, "count": count, "type": kind });
        if component == 5121 && kind == "VEC4" {
            a["normalized"] = json!(true);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    /// Mostly nothing: only what differs from it is written.
    fn sparse(&mut self, all: &[Vec3]) -> usize {
        let some: Vec<usize> = (0..all.len()).filter(|&i| all[i].abs().max_element() > 1e-6).collect();
        if some.is_empty() || some.len() * 4 > all.len() * 3 { return self.accessor(bytes(&all.iter().flat_map(|v| v.to_array()).collect::<Vec<f32>>()), 5126, "VEC3", all.len(), Some(34962)); }
        let at = self.view(some.iter().flat_map(|&i| (i as u32).to_le_bytes()).collect(), None);
        let values = self.view(bytes(&some.iter().flat_map(|&i| all[i].to_array()).collect::<Vec<f32>>()), None);
        self.accessors.push(json!({ "componentType": 5126, "count": all.len(), "type": "VEC3", "sparse": { "count": some.len(), "indices": { "bufferView": at, "componentType": 5125 }, "values": { "bufferView": values } } }));
        self.accessors.len() - 1
    }
    fn image(&mut self, (data, mime): (Vec<u8>, &str)) -> Value {
        let view = self.view(data, None);
        self.images.push(json!({ "bufferView": view, "mimeType": mime }));
        json!({ "index": self.images.len() - 1 })
    }

    fn motion(&mut self, m: &Motion) -> Value {
        let n = m.times.len();
        let time = self.accessor(bytes(&m.times), 5126, "SCALAR", n, None);
        self.accessors[time]["min"] = json!([m.times[0]]);
        self.accessors[time]["max"] = json!([m.times[n - 1]]);
        let (mut samplers, mut channels) = (vec![], vec![]);
        let mut add = |node: usize, path: &str, output: usize| {
            channels.push(json!({ "sampler": samplers.len(), "target": { "node": node, "path": path } }));
            samplers.push(json!({ "input": time, "output": output }));
        };
        for (node, q) in &m.turns {
            // 16 bits are enough for a turn and take half the room.
            let b = q.iter().flat_map(|q| q.to_array()).flat_map(|v| ((v * 32767.0).round() as i16).to_le_bytes()).collect();
            let a = self.accessor(b, 5122, "VEC4", n, None);
            self.accessors[a]["normalized"] = json!(true);
            add(*node, "rotation", a);
        }
        for (node, p) in &m.places {
            add(*node, "translation", self.accessor(bytes(&p.iter().flat_map(|p| p.to_array()).collect::<Vec<f32>>()), 5126, "VEC3", n, None));
        }
        let mut out = json!({ "name": m.name, "samplers": samplers, "channels": channels });
        if m.speed > 0.0 {
            out["extras"] = json!({ "speed": (m.speed as f64 * 100.0).round() / 100.0 });
        }
        out
    }

    fn material(&mut self, l: &Look) -> Value {
        let mut pbr = json!({ "metallicFactor": nums(&[l.metal], 1e3)[0], "roughnessFactor": nums(&[l.rough], 1e3)[0] });
        let mut m = json!({ "name": l.name });
        if let Some(p) = &l.paint {
            pbr["baseColorTexture"] = self.image(p.color_file());
            if let Some((way, rough)) = &l.skin {
                let way = p.pixels(way.iter().flat_map(|n| (*n * 0.5 + 0.5).to_array().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect());
                m["normalTexture"] = self.image(way);
                // Above 1: so deep inside that less light of the sky gets there, at 2 hardly any.
                // Half the size is enough for how much something shines.
                let half = |i: usize| { let (x, y) = (i % (p.w / 2) * 2, i / (p.w / 2) * 2); [0, 1, p.w, p.w + 1].map(|d| rough[y * p.w + x + d]) };
                let small = crate::paint::Painted { w: p.w / 2, h: p.h / 2, color: vec![], height: vec![], rough: vec![], metal: 0.0, alpha: None, per_metre: 1.0, wraps: true };
                let orm = self.image(small.pixels((0..small.w * small.h).map(half).map(|r| r.iter().sum::<f32>() / 4.0).flat_map(|r| [(255.0 - 235.0 * (r - 1.0).clamp(0.0, 1.0).sqrt()) as u8, (if r > 1.0 { 0.45 } else { r.max(0.0) } * 255.0) as u8, 0]).collect()));
                m["occlusionTexture"] = orm.clone();
                pbr["metallicRoughnessTexture"] = orm;
                pbr["roughnessFactor"] = json!(1);
            } else if l.plain {
            } else if p.alpha.is_some() {
                m["alphaMode"] = json!("MASK");
                m["alphaCutoff"] = json!(0.45);
            } else {
                m["normalTexture"] = self.image(p.normal_file());
                let orm = self.image(p.orm_file());
                m["occlusionTexture"] = orm.clone();
                pbr["metallicRoughnessTexture"] = orm;
                pbr["roughnessFactor"] = json!(1);
                pbr["metallicFactor"] = json!(if l.metal > 0.0 { 1 } else { 0 });
            }
        }
        if l.glow != Vec3::ZERO {
            m["emissiveFactor"] = nums(&l.glow.to_array(), 1e3);
        }
        if l.double {
            m["doubleSided"] = json!(true);
        }
        if l.light > 0.0 && l.light != 1.0 {
            pbr["baseColorFactor"] = nums(&[l.light, l.light, l.light, 1.0], 1e3);
        }
        m["pbrMetallicRoughness"] = pbr;
        m
    }

    fn primitive(&mut self, mesh: &Mesh, metres: f32, skin: Option<Bound>, material: usize) -> Value {
        // The same place, direction, picture and color: one vertex.
        let mut seen: HashMap<[i32; 11], u32> = HashMap::new();
        let mut first = vec![];
        let mut index: Vec<u32> = vec![];
        for (i, v) in mesh.v.iter().enumerate() {
            let q = |x: f32, k: f32| (x * k).round() as i32;
            let key = [q(v.p.x, 1e4), q(v.p.y, 1e4), q(v.p.z, 1e4), q(v.n.x, 100.0), q(v.n.y, 100.0), q(v.n.z, 100.0), q(v.uv.x, 1e4), q(v.uv.y, 1e4), q(v.c.x, 255.0), q(v.c.y, 255.0), q(v.c.z, 255.0)];
            index.push(*seen.entry(key).or_insert_with(|| {
                first.push(i);
                first.len() as u32 - 1
            }));
        }
        let n = first.len();
        let floats = |f: &dyn Fn(usize) -> Vec<f32>| bytes(&first.iter().flat_map(|&i| f(i)).collect::<Vec<f32>>());
        let vertex = Some(34962);
        let p = self.accessor(floats(&|i| mesh.v[i].p.to_array().to_vec()), 5126, "VEC3", n, vertex);
        let (lo, hi) = first.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &i| (a.min(mesh.v[i].p), b.max(mesh.v[i].p)));
        self.accessors[p]["min"] = json!(lo.to_array());
        self.accessors[p]["max"] = json!(hi.to_array());
        let normal = self.accessor(floats(&|i| mesh.v[i].n.to_array().to_vec()), 5126, "VEC3", n, vertex);
        // Pictures start at the top, metres at the bottom.
        let uv = self.accessor(floats(&|i| if metres == 1.0 { mesh.v[i].uv.to_array().to_vec() } else { vec![mesh.v[i].uv.x / metres, -mesh.v[i].uv.y / metres] }), 5126, "VEC2", n, vertex);
        let c = first.iter().flat_map(|&i| { let c = mesh.v[i].c.clamp(Vec3::ZERO, Vec3::ONE) * 255.0 + 0.5; [c.x as u8, c.y as u8, c.z as u8, 255] }).collect();
        let c = self.accessor(c, 5121, "VEC4", n, vertex);
        let mut at = json!({ "POSITION": p, "NORMAL": normal, "TEXCOORD_0": uv, "COLOR_0": c });
        if let Some((bones, weights, _, _)) = skin {
            let j = self.accessor(first.iter().flat_map(|&i| bones[i]).collect(), 5121, "VEC4", n, vertex);
            self.accessors[j].as_object_mut().expect("object").remove("normalized");
            at["JOINTS_0"] = json!(j);
            at["WEIGHTS_0"] = json!(self.accessor(floats(&|i| weights[i].to_vec()), 5126, "VEC4", n, vertex));
        }
        let count = index.len();
        let i = self.accessor(index.iter().flat_map(|i| i.to_le_bytes()).collect(), 5125, "SCALAR", count, Some(34963));
        let mut out = json!({ "attributes": at, "indices": i, "material": material });
        if let Some((_, _, faces, bends)) = skin.filter(|s| !s.2.is_empty()) {
            out["targets"] = faces.iter().enumerate().map(|(k, (_, move_))| {
                let (lo, hi) = first.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &i| (a.min(move_[i]), b.max(move_[i])));
                let a = self.sparse(&first.iter().map(|&i| move_[i]).collect::<Vec<_>>());
                self.accessors[a]["min"] = json!(lo.to_array());
                self.accessors[a]["max"] = json!(hi.to_array());
                match bends.get(k) { Some(b) => json!({ "POSITION": a, "NORMAL": self.sparse(&first.iter().map(|&i| b[i]).collect::<Vec<_>>()) }), None => json!({ "POSITION": a }) }
            }).collect();
        }
        out
    }
}
