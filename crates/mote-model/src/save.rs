//! Writes a model for other programs: one `.glb` with everything in it, and moves from packs as
//! ordinary animations of its skeleton. A character gets one skin that also carries its hat and
//! sword, in metres, because many programs read no more than that. The rest stays as it was made.

use crate::load::{open, read_uri};
use crate::{Animation, Curve, Model};
use glam::{Mat3, Mat4, Vec3};
use mote_core::{glam, AssetSource};
use serde_json::{json, Map, Value as Json};
use std::collections::BTreeMap;
use std::io::Read;

/// The binary part while it grows.
#[derive(Default)]
struct Data {
    bytes: Vec<u8>,
    views: Vec<Json>,
    accessors: Vec<Json>,
}

impl Data {
    fn view(&mut self, d: &[u8]) -> usize {
        pad(&mut self.bytes, 0);
        self.views.push(json!({"buffer": 0, "byteOffset": self.bytes.len(), "byteLength": d.len()}));
        self.bytes.extend(d);
        self.views.len() - 1
    }
    fn floats(&mut self, v: &[f32], width: usize) -> usize {
        let raw: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
        let kind = match width { 1 => "SCALAR", 2 => "VEC2", 3 => "VEC3", 4 => "VEC4", _ => "MAT4" };
        let edge = |f: fn(f32, f32) -> f32| (0..width).map(|i| v.iter().skip(i).step_by(width).copied().reduce(f).unwrap_or(0.0)).collect::<Vec<_>>();
        let (min, max) = (edge(f32::min), edge(f32::max));
        let view = self.view(&raw);
        self.accessors.push(json!({"bufferView": view, "componentType": 5126, "count": v.len() / width, "type": kind, "min": min, "max": max}));
        self.accessors.len() - 1
    }
    fn vectors(&mut self, v: &[Vec3]) -> usize {
        self.floats(&v.iter().flat_map(|v| v.to_array()).collect::<Vec<_>>(), 3)
    }
}

fn list(doc: &Json, k: &str) -> Vec<Json> {
    doc[k].as_array().cloned().unwrap_or_default()
}

/// `add` become the first animations of the file.
pub fn glb(src: &dyn AssetSource, model: &Model, add: &[&Animation]) -> Result<Vec<u8>, String> {
    let path = &*model.path;
    let bytes = src.read(path).ok_or_else(|| format!("{path} does not exist"))?;
    let (mut doc, blob) = parts(&bytes)?;
    let mut data = Data::default();

    // One buffer for all.
    let mut from = vec![];
    for b in list(&doc, "buffers") {
        pad(&mut data.bytes, 0);
        from.push(data.bytes.len());
        match b["uri"].as_str() {
            Some(u) => data.bytes.extend(&*read_uri(src, path, u)?),
            None => data.bytes.extend(blob),
        }
    }
    data.views = list(&doc, "bufferViews");
    for v in &mut data.views {
        let b = v["buffer"].as_u64().and_then(|b| from.get(b as usize)).ok_or("a buffer view without a buffer")?;
        v["byteOffset"] = (v["byteOffset"].as_u64().unwrap_or(0) + *b as u64).into();
        v["buffer"] = 0.into();
    }
    data.accessors = list(&doc, "accessors");
    let mut images = list(&doc, "images");
    for i in &mut images {
        let Some(u) = i["uri"].as_str().map(str::to_string) else { continue };
        let d = read_uri(src, path, &u)?;
        let kind = if d.starts_with(b"\x89PNG") { "image/png" } else if d.starts_with(b"RIFF") { "image/webp" } else { "image/jpeg" };
        let o = i.as_object_mut().expect("has a uri");
        o.remove("uri");
        o.insert("mimeType".into(), kind.into());
        o.insert("bufferView".into(), data.view(&d).into());
    }

    let mut animations: Vec<Json> = add.iter().map(|a| animation(a, &mut data)).collect();
    animations.extend(list(&doc, "animations").into_iter().filter(|o| !add.iter().any(|a| o["name"] == a.name.as_str())));
    if !model.skins.is_empty() {
        one_skin(src, model, &bytes, &mut doc, &mut data, &mut animations)?;
    }

    let o: &mut Map<String, Json> = doc.as_object_mut().ok_or("is no glTF")?;
    o.insert("animations".into(), animations.into());
    o.insert("images".into(), images.into());
    close(doc, data)
}

/// A `.glb` with everything in it, to change and to write again.
pub struct Glb {
    pub doc: Json,
    data: Data,
}

impl Glb {
    pub fn open(bytes: &[u8]) -> Result<Glb, String> {
        let (doc, blob) = parts(bytes)?;
        if list(&doc, "buffers").iter().chain(&list(&doc, "images")).any(|b| b["uri"].is_string()) {
            return Err("has files of its own beside it; only a .glb with everything in it can be changed".into());
        }
        let data = Data { bytes: blob.to_vec(), views: list(&doc, "bufferViews"), accessors: list(&doc, "accessors") };
        Ok(Glb { doc, data })
    }

    /// The bytes of a buffer view.
    pub fn bytes(&self, view: &Json) -> Option<&[u8]> {
        let v = self.data.views.get(view.as_u64()? as usize)?;
        let at = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        self.data.bytes.get(at..at + v["byteLength"].as_u64()? as usize)
    }

    /// A new buffer view.
    pub fn add(&mut self, bytes: &[u8]) -> usize {
        self.data.view(bytes)
    }

    /// A new accessor with these rows of an old one.
    pub fn pick(&mut self, accessor: &Json, rows: &[u32]) -> Result<usize, String> {
        let mut a = accessor.as_u64().and_then(|i| self.data.accessors.get(i as usize)).cloned().ok_or("an accessor that is not there")?;
        if !a["sparse"].is_null() {
            return Err("has sparse accessors".into());
        }
        let part = match a["componentType"].as_u64() { Some(5120 | 5121) => 1, Some(5122 | 5123) => 2, _ => 4 };
        let row = part * match a["type"].as_str() { Some("SCALAR") => 1, Some("VEC2") => 2, Some("VEC3") => 3, _ => 4 };
        let from = self.bytes(&a["bufferView"]).ok_or("a buffer view that is not there")?;
        let step = a["bufferView"].as_u64().and_then(|v| self.data.views[v as usize]["byteStride"].as_u64()).map_or(row, |s| s as usize);
        let first = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        // Rows of a buffer for vertices start at multiples of four.
        let wide = row.next_multiple_of(4);
        let mut out = Vec::with_capacity(rows.len() * wide);
        for r in rows {
            let at = first + *r as usize * step;
            out.extend(from.get(at..at + row).ok_or("the file is cut off")?);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        let view = self.add(&out);
        if wide != row {
            self.data.views[view]["byteStride"] = wide.into();
        }
        a["bufferView"] = view.into();
        a["count"] = rows.len().into();
        let o = a.as_object_mut().expect("is an accessor");
        o.remove("byteOffset");
        // The edges of what is left are not wider; positions must name them exactly.
        if o.remove("min").is_some() | o.remove("max").is_some() && a["componentType"] == 5126 {
            let v: Vec<f32> = out.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().expect("four"))).collect();
            let edge = |f: fn(f32, f32) -> f32| (0..row / 4).map(|i| v.iter().skip(i).step_by(row / 4).copied().reduce(f).unwrap_or(0.0)).collect::<Vec<_>>();
            a["min"] = edge(f32::min).into();
            a["max"] = edge(f32::max).into();
        }
        self.data.accessors.push(a);
        Ok(self.data.accessors.len() - 1)
    }

    /// A new accessor of vectors with three parts.
    pub fn vectors(&mut self, v: &[Vec3]) -> usize {
        self.data.vectors(v)
    }

    /// A new accessor of vectors with two parts.
    pub fn pairs(&mut self, v: &[[f32; 2]]) -> usize {
        self.data.floats(v.as_flattened(), 2)
    }

    /// A new accessor for the corners of triangles.
    pub fn indices(&mut self, list: &[u32]) -> usize {
        let short = list.iter().all(|i| *i < 65535);
        let bytes: Vec<u8> = if short { list.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect() } else { list.iter().flat_map(|i| i.to_le_bytes()).collect() };
        let view = self.add(&bytes);
        self.data.accessors.push(json!({"bufferView": view, "componentType": if short { 5123 } else { 5125 }, "count": list.len(), "type": "SCALAR"}));
        self.data.accessors.len() - 1
    }

    /// The file, without what nothing in it names any more.
    pub fn close(self) -> Result<Vec<u8>, String> {
        close(self.doc, self.data)
    }
}

fn close(mut doc: Json, mut data: Data) -> Result<Vec<u8>, String> {
    let o: &mut Map<String, Json> = doc.as_object_mut().ok_or("is no glTF")?;
    tidy(o, &mut data);
    o.insert("accessors".into(), data.accessors.into());
    o.insert("bufferViews".into(), data.views.into());
    o.insert("buffers".into(), json!([{"byteLength": data.bytes.len()}]));
    // Empty lists are not allowed.
    o.retain(|_, v| !v.as_array().is_some_and(|a| a.is_empty()));
    let mut text = doc.to_string().into_bytes();
    pad(&mut text, b' ');
    let mut out = Vec::with_capacity(28 + text.len() + data.bytes.len());
    out.extend(b"glTF");
    [2, (28 + text.len() + data.bytes.len()) as u32].iter().for_each(|n: &u32| out.extend(n.to_le_bytes()));
    for (kind, d) in [(b"JSON", &text), (b"BIN\0", &data.bytes)] {
        out.extend((d.len() as u32).to_le_bytes());
        out.extend(kind);
        out.extend(d);
    }
    Ok(out)
}

fn animation(a: &Animation, data: &mut Data) -> Json {
    let (mut channels, mut samplers) = (vec![], vec![]);
    let mut times: Vec<(&[f32], usize)> = vec![];
    for c in &a.channels {
        let (path, v, width) = match &c.curve {
            Curve::Translation(v) => ("translation", v.iter().flat_map(|v| [v.x, v.y, v.z]).collect::<Vec<_>>(), 3),
            Curve::Scale(v) => ("scale", v.iter().flat_map(|v| [v.x, v.y, v.z]).collect(), 3),
            Curve::Rotation(v) => ("rotation", v.iter().flat_map(|v| v.to_array()).collect(), 4),
            Curve::Weights(v) => ("weights", v.clone(), 1),
        };
        // A bone that never moves needs one key.
        let still = !c.cubic && path != "weights" && v.chunks(width).all(|k| k.iter().zip(&v).all(|(a, b)| (a - b).abs() < 1e-6));
        let (keys, v) = if still { (&c.times[..1], &v[..width]) } else { (&c.times[..], &v[..]) };
        let input = match times.iter().find(|t| t.0 == keys) {
            Some(t) => t.1,
            None => {
                times.push((keys, data.floats(keys, 1)));
                times[times.len() - 1].1
            }
        };
        samplers.push(json!({"input": input, "output": data.floats(v, width), "interpolation": if c.cubic { "CUBICSPLINE" } else if c.step { "STEP" } else { "LINEAR" }}));
        channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": c.node, "path": path}}));
    }
    json!({"name": a.name, "channels": channels, "samplers": samplers})
}

/// Every mesh of the scene on one skin whose vertices stand in the scene, in metres. A mesh that hangs on a
/// bone gets its node as a bone.
fn one_skin(src: &dyn AssetSource, model: &Model, bytes: &[u8], doc: &mut Json, data: &mut Data, animations: &mut [Json]) -> Result<(), String> {
    let (gltf, buffers, _) = open(src, &model.path, bytes)?;
    let rest = model.globals(&model.rest_pose());
    let same = |a: &Mat4, b: &Mat4| a.abs_diff_eq(*b, 1e-3 * (1.0 + b.w_axis.truncate().length()));
    // Where each skin's vertices are, as its first bone sees it.
    let places: Vec<Mat4> = model.skins.iter().map(|s| s.joints.first().zip(s.inverse.first()).map_or(Mat4::IDENTITY, |(j, i)| rest[*j] * *i)).collect();
    let used: Vec<usize> = model.order.iter().copied().filter(|i| model.nodes[*i].mesh.is_some()).collect();
    let mut joints: Vec<usize> = vec![];
    let mut inverse: Vec<Mat4> = vec![];
    let mut agree = true;
    for s in used.iter().filter_map(|i| model.nodes[*i].skin) {
        for (j, i) in model.skins[s].joints.iter().zip(&model.skins[s].inverse) {
            let i = *i * places[s].inverse();
            match joints.iter().position(|x| x == j) {
                Some(at) => agree &= same(&inverse[at], &i),
                None => {
                    joints.push(*j);
                    inverse.push(i);
                }
            }
        }
    }
    // Skins that were bound in different poses meet in the pose at rest.
    if !agree {
        inverse = joints.iter().map(|j| rest[*j].inverse()).collect();
    }
    let rigid = |i: usize| {
        let n = &model.nodes[i];
        n.skin.is_none() || list(&doc["meshes"][n.mesh.expect("has one")], "primitives").iter().any(|p| p["attributes"]["JOINTS_0"].is_null())
    };
    for i in used.iter().filter(|i| rigid(**i)) {
        match joints.iter().position(|j| j == i) {
            Some(at) => inverse[at] = if agree { inverse[at] } else { rest[*i].inverse() },
            None => {
                joints.push(*i);
                inverse.push(rest[*i].inverse());
            }
        }
    }
    let place = |j: usize| place_of(&joints, j);
    let get = |b: gltf::Buffer| buffers.get(b.index()).map(|b| &b[..]);
    let (mut meshes, mut nodes, mut roots) = (vec![], list(doc, "nodes"), vec![]);
    let mut moved: BTreeMap<u64, usize> = BTreeMap::new();
    for n in used {
        let index = model.nodes[n].mesh.expect("has one");
        let mut mesh = doc["meshes"][index].clone();
        let skin = model.nodes[n].skin;
        let parts = gltf.meshes().nth(index).ok_or("a mesh is missing")?;
        for (k, p) in parts.primitives().enumerate() {
            let r = p.reader(get);
            let Some(at) = r.read_positions() else { continue };
            let at: Vec<Vec3> = at.map(Vec3::from).collect();
            let bones: Vec<([u16; 4], [f32; 4])> = match (skin, r.read_joints(0), r.read_weights(0)) {
                (Some(_), Some(j), Some(w)) => j.into_u16().zip(w.into_f32()).map(|(j, w)| {
                    let sum: f32 = w.iter().sum();
                    (j, if sum > 0.0 { w.map(|w| w / sum) } else { [1.0, 0.0, 0.0, 0.0] })
                }).collect(),
                _ => vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); at.len()],
            };
            let own = skin.filter(|_| r.read_joints(0).is_some()).map(|s| (s, &model.skins[s]));
            let to: Vec<Mat4> = bones.iter().map(|(j, w)| match own {
                None => inverse[place(n)].inverse(),
                Some((s, _)) if agree => places[s],
                Some((_, s)) => (0..4).fold(Mat4::ZERO, |m, i| if w[i] > 0.0 { m + rest[s.joints[j[i] as usize]] * s.inverse[j[i] as usize] * w[i] } else { m }),
            }).collect();
            let turn: Vec<Mat3> = to.iter().map(|m| Mat3::from_mat4(*m).inverse().transpose()).collect();
            let new: Vec<([u16; 4], [f32; 4])> = bones.iter().map(|(j, w)| match own {
                None => ([place(n) as u16, 0, 0, 0], *w),
                Some((_, s)) => (std::array::from_fn(|i| if w[i] > 0.0 { place(s.joints[j[i] as usize]) as u16 } else { 0 }), *w),
            }).collect();
            let a = &mut mesh["primitives"][k]["attributes"];
            a["POSITION"] = data.vectors(&at.iter().zip(&to).map(|(p, m)| m.transform_point3(*p)).collect::<Vec<_>>()).into();
            if let Some(v) = r.read_normals() {
                a["NORMAL"] = data.vectors(&v.zip(&turn).map(|(v, m)| (*m * Vec3::from(v)).normalize_or_zero()).collect::<Vec<_>>()).into();
            }
            if let Some(v) = r.read_tangents() {
                a["TANGENT"] = data.floats(&v.zip(&to).flat_map(|(v, m)| m.transform_vector3(Vec3::new(v[0], v[1], v[2])).normalize_or_zero().extend(v[3]).to_array()).collect::<Vec<_>>(), 4).into();
            }
            let view = data.view(&new.iter().flat_map(|(j, _)| j.iter().flat_map(|j| j.to_le_bytes())).collect::<Vec<_>>());
            data.accessors.push(json!({"bufferView": view, "componentType": 5123, "count": new.len(), "type": "VEC4"}));
            a["JOINTS_0"] = (data.accessors.len() - 1).into();
            a["WEIGHTS_0"] = data.floats(&new.iter().flat_map(|(_, w)| *w).collect::<Vec<_>>(), 4).into();
            let a = a.as_object_mut().expect("just written");
            a.remove("JOINTS_1");
            a.remove("WEIGHTS_1");
            for (t, (p, nor, _)) in r.read_morph_targets().enumerate() {
                let mut o = Map::new();
                if let Some(p) = p {
                    o.insert("POSITION".into(), data.vectors(&p.zip(&to).map(|(p, m)| m.transform_vector3(p.into())).collect::<Vec<_>>()).into());
                }
                if let Some(v) = nor {
                    o.insert("NORMAL".into(), data.vectors(&v.zip(&turn).map(|(v, m)| *m * Vec3::from(v)).collect::<Vec<_>>()).into());
                }
                mesh["primitives"][k]["targets"][t] = o.into();
            }
        }
        meshes.push(mesh);
        let old = nodes[n].as_object_mut().ok_or("a node is missing")?;
        old.remove("skin");
        old.remove("mesh");
        let mut new = json!({"name": format!("{} mesh", model.nodes[n].name), "mesh": meshes.len() - 1, "skin": 0});
        if let Some(w) = old.remove("weights") {
            new["weights"] = w;
        }
        moved.insert(n as u64, nodes.len());
        roots.push(nodes.len());
        nodes.push(new);
    }
    for c in animations.iter_mut().flat_map(|a| a["channels"].as_array_mut()).flatten().filter(|c| c["target"]["path"] == "weights") {
        if let Some(to) = c["target"]["node"].as_u64().and_then(|n| moved.get(&n)) {
            c["target"]["node"] = (*to).into();
        }
    }
    let matrices = data.floats(&inverse.iter().flat_map(|m| m.to_cols_array()).collect::<Vec<_>>(), 16);
    doc["skins"] = json!([{"joints": joints, "inverseBindMatrices": matrices}]);
    doc["meshes"] = meshes.into();
    doc["nodes"] = nodes.into();
    let scene = doc["scene"].as_u64().unwrap_or(0) as usize;
    let all = doc["scenes"][scene]["nodes"].as_array_mut().ok_or("has no scene")?;
    all.extend(roots.into_iter().map(Json::from));
    // Others would show meshes that are gone.
    let scene = doc["scenes"][scene].clone();
    doc["scenes"] = json!([scene]);
    doc["scene"] = 0.into();
    Ok(())
}

fn place_of(joints: &[usize], n: usize) -> usize {
    joints.iter().position(|x| *x == n).expect("all are in it")
}

/// Take out textures and images that nothing shows.
fn unused(doc: &mut Map<String, Json>) {
    fn each(v: &mut Json, key: &str, f: &mut impl FnMut(&mut Json)) {
        match v {
            Json::Object(o) => o.iter_mut().for_each(|(k, v)| if k == key && v.is_u64() { f(v) } else { each(v, key, f) }),
            Json::Array(a) => a.iter_mut().for_each(|v| each(v, key, f)),
            _ => {}
        }
    }
    // Only textures have an `index` in a material, and only images are a `source` of a texture.
    for (from, key, to) in [("materials", "index", "textures"), ("textures", "source", "images")] {
        let old = doc.get(to).and_then(Json::as_array).cloned().unwrap_or_default();
        let (mut keep, mut new): (BTreeMap<u64, usize>, Vec<Json>) = (BTreeMap::new(), vec![]);
        if let Some(v) = doc.get_mut(from) {
            each(v, key, &mut |i| {
                if let Some((n, t)) = i.as_u64().and_then(|n| Some((n, old.get(n as usize)?))) {
                    *i = (*keep.entry(n).or_insert_with(|| { new.push(t.clone()); new.len() - 1 })).into();
                }
            });
        }
        if !old.is_empty() {
            doc.insert(to.into(), new.into());
        }
    }
}

/// Leave out what nothing points to any more.
fn tidy(doc: &mut Map<String, Json>, data: &mut Data) {
    unused(doc);
    fn each(v: &mut Json, f: &mut impl FnMut(&mut Json)) {
        if v.is_u64() {
            f(v);
        } else if let Some(o) = v.as_object_mut() {
            o.values_mut().for_each(|v| each(v, f));
        }
    }
    let mut keep: BTreeMap<u64, usize> = BTreeMap::new();
    let mut accessors = vec![];
    let mut take = |v: &mut Json| {
        if let Some(i) = v.as_u64() {
            let at = *keep.entry(i).or_insert_with(|| {
                accessors.push(data.accessors[i as usize].clone());
                accessors.len() - 1
            });
            *v = at.into();
        }
    };
    fn many(v: Option<&mut Json>) -> Vec<&mut Json> {
        v.and_then(Json::as_array_mut).map(|a| a.iter_mut().collect()).unwrap_or_default()
    }
    for m in many(doc.get_mut("meshes")) {
        for p in many(m.get_mut("primitives")) {
            each(&mut p["attributes"], &mut take);
            many(p.get_mut("targets")).into_iter().for_each(|t| each(t, &mut take));
            p.get_mut("indices").into_iter().for_each(&mut take);
        }
    }
    many(doc.get_mut("skins")).into_iter().filter_map(|s| s.get_mut("inverseBindMatrices")).for_each(&mut take);
    for a in many(doc.get_mut("animations")) {
        for s in many(a.get_mut("samplers")) {
            take(&mut s["input"]);
            take(&mut s["output"]);
        }
    }
    let (old, bytes) = (std::mem::take(&mut data.views), std::mem::take(&mut data.bytes));
    let mut keep: BTreeMap<u64, usize> = BTreeMap::new();
    let mut take = |v: &mut Json| {
        if let Some(i) = v.as_u64() {
            let at = *keep.entry(i).or_insert_with(|| {
                let mut view = old[i as usize].clone();
                let n = |k: &str| view[k].as_u64().unwrap_or(0) as usize;
                let part = &bytes[n("byteOffset")..n("byteOffset") + n("byteLength")];
                pad(&mut data.bytes, 0);
                view["byteOffset"] = data.bytes.len().into();
                data.bytes.extend(part);
                data.views.push(view);
                data.views.len() - 1
            });
            *v = at.into();
        }
    };
    for a in &mut accessors {
        a.get_mut("bufferView").into_iter().for_each(&mut take);
        if let Some(s) = a.get_mut("sparse") {
            take(&mut s["indices"]["bufferView"]);
            take(&mut s["values"]["bufferView"]);
        }
    }
    many(doc.get_mut("images")).into_iter().filter_map(|i| i.get_mut("bufferView")).for_each(&mut take);
    pad(&mut data.bytes, 0);
    data.accessors = accessors;
}

fn pad(d: &mut Vec<u8>, with: u8) {
    d.resize(d.len().next_multiple_of(4), with);
}

/// Triangles of a `.glb`, and whether it was made lighter before; from the beginning of the file, without loading it.
pub fn triangles(mut file: impl Read) -> Option<(usize, bool)> {
    let mut head = [0; 20];
    file.read_exact(&mut head).ok()?;
    if !head.starts_with(b"glTF") {
        return None;
    }
    let mut text = vec![];
    file.take(u32::from_le_bytes(head[12..16].try_into().ok()?) as u64).read_to_end(&mut text).ok()?;
    let doc: Json = serde_json::from_slice(&text).ok()?;
    let mut n = 0;
    for p in doc["meshes"].as_array()?.iter().filter_map(|m| m["primitives"].as_array()).flatten() {
        let a = if p["indices"].is_null() { &p["attributes"]["POSITION"] } else { &p["indices"] };
        n += doc["accessors"][a.as_u64()? as usize]["count"].as_u64()? as usize / 3;
    }
    Some((n, !doc["asset"]["extras"]["mote_slim"].is_null()))
}

/// JSON and binary part of a `.glb`, or a `.gltf` alone.
fn parts(bytes: &[u8]) -> Result<(Json, &[u8]), String> {
    let (mut text, mut blob) = (bytes, &[][..]);
    if bytes.starts_with(b"glTF") {
        let mut rest = bytes.get(12..).unwrap_or_default();
        while let Some((head, tail)) = rest.split_at_checked(8) {
            let n = u32::from_le_bytes(head[..4].try_into().expect("four")) as usize;
            let d = tail.get(..n).ok_or("the file is cut off")?;
            match &head[4..] {
                b"JSON" => text = d,
                b"BIN\0" => blob = d,
                _ => {}
            }
            rest = &tail[n..];
        }
    }
    Ok((serde_json::from_slice(text).map_err(|e| format!("is no glTF: {e}"))?, blob))
}
