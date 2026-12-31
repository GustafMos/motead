//! Fewer triangles for a model for good, with what they showed kept in its pictures: the finer shape is baked
//! into the normal map of the lighter one. The layout on the texture stays, so all other pictures fit as before.

use crate::afresh;
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageFormat};
use meshopt::{SimplifyOptions as O, SimplifyVertex, VertexDataAdapter};
use mote_core::glam::{Vec2, Vec3};
use mote_core::AssetSource;
use mote_model::save::Glb;
use mote_model::{Image, Mesh, Vertex};
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Part of a model's size by which its surface may be off.
pub const ERROR: f32 = 0.0012;
/// Smaller ones cost about as much as the call that draws them.
pub(crate) const SMALL: usize = 300;
/// Below this it is light enough with the old layout.
const MANY: usize = 800;
/// Normals this much alike become one, and the map shows the edge between them.
const ALIKE: f32 = 0.6;
/// Cosine from which on a face looks another way than before.
const TURNED: f32 = 0.8;
/// Pixels that a picture goes on past the edge of its patches.
const PAST: usize = 12;
/// Part of the picture that two places of the surface may share by accident.
const TWICE: f32 = 0.02;

#[derive(Clone, Debug, PartialEq)]
pub struct Slimmed {
    pub glb: Vec<u8>,
    pub before: usize,
    pub after: usize,
    /// Metres that the new surface is off, and its picture on it, at all but one in a hundred places.
    pub off: f32,
    /// Normal maps that now show the finer shape.
    pub baked: usize,
}

struct One(Arc<[u8]>);
impl AssetSource for One {
    fn read(&self, _: &str) -> Option<Arc<[u8]>> {
        Some(self.0.clone())
    }
    fn list(&self) -> Vec<String> {
        vec![]
    }
}

/// A part of the model with its own material.
struct Work {
    mesh: usize,
    primitive: usize,
    material: Option<usize>,
    fine: Arc<Mesh>,
    new: Lighter,
    /// It has a new layout on new pictures.
    laid: bool,
}

/// Rows of the file that stay, the mesh of them, and how far it is off.
#[derive(Default)]
pub(crate) struct Lighter {
    pub rows: Vec<u32>,
    pub mesh: Mesh,
    pub off: f32,
}

/// `error` is a part of the size of the model.
pub fn slim(bytes: &[u8], error: f32) -> Result<Slimmed, String> {
    let model = mote_model::parse(&One(bytes.into()), "model.glb")?;
    let mut file = Glb::open(bytes)?;
    if !file.doc["asset"]["extras"]["mote_slim"].is_null() {
        return Err("was made lighter before; do it again from the finer model".into());
    }
    let mut work = vec![];
    for (m, named) in model.meshes.iter().enumerate() {
        let list = file.doc["meshes"][m]["primitives"].as_array().cloned().unwrap_or_default();
        if list.len() != named.parts.len() || list.iter().any(|p| p["mode"].as_u64().is_some_and(|m| m != 4) || p["attributes"]["NORMAL"].is_null() || p["indices"].is_null()) {
            return Err(format!("mesh `{}` is not made of triangles with normals", named.name));
        }
        for (k, (p, part)) in list.iter().zip(&named.parts).enumerate() {
            if !p["targets"].is_null() {
                return Err(format!("mesh `{}` changes its shape, which would not fit any more", named.name));
            }
            work.push(Work { mesh: m, primitive: k, material: p["material"].as_u64().map(|m| m as usize), fine: part.mesh.clone(), new: Lighter::default(), laid: false });
        }
    }
    let before = work.iter().map(|w| w.fine.indices.len() / 3).sum();
    let (lo, hi) = work.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), w| (l.min(w.fine.min), h.max(w.fine.max)));
    let most = lo.distance(hi) * error;

    // Where two materials meet, both would move on their own and open a gap.
    let mut meet: HashMap<(usize, [u32; 3]), usize> = HashMap::new();
    let mut both = std::collections::HashSet::new();
    for (n, w) in work.iter().enumerate() {
        for v in &w.fine.vertices {
            let key = (w.mesh, v.position.map(f32::to_bits));
            if *meet.entry(key).or_insert(n) != n {
                both.insert(key);
            }
        }
    }

    // One picture for all parts that use it.
    let mut groups: BTreeMap<Option<usize>, Vec<usize>> = BTreeMap::new();
    for (n, w) in work.iter().enumerate() {
        groups.entry(w.material).or_default().push(n);
    }
    let (mut off, mut baked) = (0.0f32, 0);
    for (material, parts) in groups {
        let picture = material.and_then(|m| Picture::of(&file, m, &parts.iter().map(|n| &*work[*n].fine).collect::<Vec<_>>()));
        let mut all_locks = vec![];
        for n in &parts {
            let w = &mut work[*n];
            let locks: Vec<_> = w.fine.vertices.iter().map(|v| if both.contains(&(w.mesh, v.position.map(f32::to_bits))) { SimplifyVertex::Lock } else { SimplifyVertex::None }).collect();
            w.new = lighter(&w.fine, &locks, most, picture.is_some());
            all_locks.push(locks);
        }
        let fine: Vec<Arc<Mesh>> = parts.iter().map(|n| work[*n].fine.clone()).collect();
        let fine: Vec<&Mesh> = fine.iter().map(|f| &**f).collect();
        let (whole, now) = parts.iter().fold((0, 0), |(a, b), n| (a + work[*n].fine.indices.len() / 3, b + work[*n].new.mesh.indices.len() / 3));
        // Patches of the old picture hold on to their edges. Where that costs too much, all is painted anew.
        if let Some(m) = material.filter(|_| now > MANY && now * 3 > whole) {
            if let Some(f) = afresh::plan(&file, m, &fine, &all_locks, most).filter(|f| f.triangles() * 5 < now * 4) {
                f.paint(&fine, &mut file, m)?;
                baked += 1;
                for (n, l) in parts.iter().zip(f.parts) {
                    off = off.max(l.off);
                    work[*n].new = l;
                    work[*n].laid = true;
                }
                continue;
            }
        }
        off = parts.iter().map(|n| work[*n].new.off).fold(off, f32::max);
        if let (Some(p), Some(m)) = (picture, material) {
            if parts.iter().any(|n| work[*n].new.mesh.indices.len() < work[*n].fine.indices.len()) {
                let pairs: Vec<_> = parts.iter().map(|n| (&*work[*n].fine, &work[*n].new.mesh)).collect();
                p.bake(&pairs).put(&mut file, m)?;
                baked += 1;
            }
        }
    }
    let after = work.iter().map(|w| w.new.mesh.indices.len() / 3).sum();
    for w in work.iter().filter(|_| after < before) {
        let old = file.doc["meshes"][w.mesh]["primitives"][w.primitive].clone();
        let mut attributes = serde_json::Map::new();
        for (name, a) in old["attributes"].as_object().ok_or("a mesh without attributes")? {
            // The engine makes them the way the map was baked for.
            if name == "TANGENT" {
                continue;
            }
            let id = if name == "NORMAL" {
                file.vectors(&w.new.mesh.vertices.iter().map(|v| v.normal.into()).collect::<Vec<_>>())
            } else if name == "POSITION" && w.laid {
                file.vectors(&w.new.mesh.vertices.iter().map(|v| v.position.into()).collect::<Vec<_>>())
            } else if name == "TEXCOORD_0" && w.laid {
                file.pairs(&w.new.mesh.vertices.iter().map(|v| v.uv).collect::<Vec<_>>())
            } else { file.pick(a, &w.new.rows)? };
            attributes.insert(name.clone(), id.into());
        }
        let indices = file.indices(&w.new.mesh.indices);
        let p = &mut file.doc["meshes"][w.mesh]["primitives"][w.primitive];
        p["attributes"] = attributes.into();
        p["indices"] = indices.into();
    }
    file.doc["asset"]["extras"]["mote_slim"] = json!({"from": before, "off": off});
    Ok(Slimmed { glb: file.close()?, before, after, off, baked })
}

fn lighter(fine: &Mesh, locks: &[SimplifyVertex], most: f32, baked: bool) -> Lighter {
    let v = &fine.vertices;
    // Edges that only the normals have go into the map, so their vertices can be one.
    let mut same: HashMap<([u32; 3], [u32; 2]), Vec<u32>> = HashMap::new();
    let mut to: Vec<u32> = (0..v.len() as u32).collect();
    for i in 0..v.len() {
        let list = same.entry((v[i].position.map(f32::to_bits), v[i].uv.map(f32::to_bits))).or_default();
        let like = list.iter().find(|j| {
            let o = &v[**j as usize];
            Vec3::from(o.normal).dot(v[i].normal.into()) > ALIKE && o.color == v[i].color && (fine.skin.is_empty() || fine.skin[**j as usize] == fine.skin[i])
        });
        match like {
            Some(j) => to[i] = *j,
            None => list.push(i as u32),
        }
    }
    let mut normals = vec![Vec3::ZERO; v.len()];
    for t in fine.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(v[i as usize].position));
        // Large faces decide, or a bevel would bend the board that it ends.
        let area = (b - a).cross(c - a).length();
        for i in t {
            normals[to[*i as usize] as usize] += Vec3::from(v[*i as usize].normal) * area.max(1e-12);
        }
    }
    let of = |i: u32| Vertex { normal: normals[i as usize].normalize_or(v[i as usize].normal.into()).into(), ..v[i as usize] };
    let whole: Vec<Vertex> = (0..v.len() as u32).map(of).collect();
    let all: Vec<u32> = fine.indices.chunks_exact(3).map(|t| [to[t[0] as usize], to[t[1] as usize], to[t[2] as usize]]).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).flatten().collect();

    // Only the vertices in use.
    let pack = |list: &[u32]| {
        let mut new = vec![u32::MAX; v.len()];
        let mut rows = vec![];
        let indices = list.iter().map(|i| {
            if new[*i as usize] == u32::MAX {
                new[*i as usize] = rows.len() as u32;
                rows.push(*i);
            }
            new[*i as usize]
        }).collect::<Vec<u32>>();
        let mut mesh = Mesh::new(rows.iter().map(|i| whole[*i as usize]).collect(), indices);
        mesh.compute_tangents();
        (rows, mesh)
    };
    let untouched = || {
        let all = &fine.indices;
        let mut m = Mesh::new(v.clone(), all.clone());
        m.compute_tangents();
        Lighter { rows: (0..v.len() as u32).collect(), mesh: m, off: 0.0 }
    };
    // Without a map to hold what the shape gives up, it stays.
    if !baked || fine.indices.len() / 3 < SMALL {
        return untouched();
    }
    // Loose pieces, by place and not by picture. Each on its own: a jar can lose less than the board it stands on.
    let mut place: HashMap<[u32; 3], u32> = HashMap::new();
    let same: Vec<u32> = (0..v.len() as u32).map(|i| *place.entry(v[i as usize].position.map(f32::to_bits)).or_insert(i)).collect();
    let mut back: HashMap<[u32; 3], Vec<[u32; 3]>> = HashMap::new();
    for t in all.chunks_exact(3) {
        back.entry([t[0], t[1], t[2]].map(|i| same[i as usize])).or_default().push([t[0], t[1], t[2]]);
    }
    let pieces: Vec<Vec<u32>> = afresh::pieces(&all.iter().map(|i| same[*i as usize]).collect::<Vec<_>>()).into_iter().map(|p| p.chunks_exact(3).flat_map(|t| back.get_mut(&[t[0], t[1], t[2]]).and_then(Vec::pop).expect("came from there")).collect()).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let done = crate::each(threads, pieces.len(), |n| piece(&whole, &pieces[n], locks, most));
    let off = done.iter().map(|d| d.1).fold(0.0, f32::max);
    let list: Vec<u32> = done.into_iter().flat_map(|d| d.0).collect();
    if list.len() * 10 >= all.len() * 9 {
        return untouched();
    }
    let (rows, mesh) = pack(&meshopt::optimize_vertex_cache(&list, v.len()));
    Lighter { rows, mesh, off }
}

/// The triangles of a loose piece with fewer of them, and how far that is off.
fn piece(v: &[Vertex], all: &[u32], locks: &[SimplifyVertex], most: f32) -> (Vec<u32>, f32) {
    if all.len() <= 36 {
        return (all.to_vec(), 0.0);
    }
    let mut new: HashMap<u32, u32> = HashMap::new();
    let mut old = vec![];
    let list: Vec<u32> = all.iter().map(|i| *new.entry(*i).or_insert_with(|| { old.push(*i); old.len() as u32 - 1 })).collect();
    let v: Vec<Vertex> = old.iter().map(|i| v[*i as usize]).collect();
    let locks: Vec<SimplifyVertex> = old.iter().map(|i| locks[*i as usize]).collect();
    let Ok(positions) = VertexDataAdapter::new(mote_model::bytemuck::cast_slice(&v), size_of::<Vertex>(), 0) else { return (all.to_vec(), 0.0) };
    let size = afresh::extent(&v, &list);
    let attributes: Vec<f32> = v.iter().flat_map(|v| { let [x, y, z] = v.normal; let c = v.color.map(|c| c as f32 / 255.0); [x, y, z, v.uv[0], v.uv[1], c[0], c[1], c[2]] }).collect();
    // Normals count little when a map takes over; a picture that slides on its surface does.
    let weights = [0.08, 0.08, 0.08, 1.0, 1.0, 0.4, 0.4, 0.4];
    let most = most.min(afresh::allowed(&v, &list));
    let mut best: Option<(Vec<u32>, f32)> = None;
    let (mut few, mut many) = (0.0f32, 1.0f32);
    for _ in 0..8 {
        let part = (few + many) / 2.0;
        let target = (list.len() as f32 * part) as usize / 3 * 3;
        let found = meshopt::simplify_with_attributes_and_locks(&list, &positions, &attributes, &weights, 8 * size_of::<f32>(), &locks, target, size * 0.05, O::ErrorAbsolute | O::ErrorClamped, None);
        let (far, turned) = apart((&v, &list), (&v, &found), size, true);
        if !found.is_empty() && far <= most && turned <= afresh::ROUND {
            // It cannot come down to that.
            let stuck = found.len() > target * 5 / 4 + 12;
            if best.as_ref().is_none_or(|b| found.len() < b.0.len()) {
                best = Some((found, far));
            }
            if stuck {
                break;
            }
            many = part;
        } else {
            few = part;
        }
    }
    best.map_or_else(|| (all.to_vec(), 0.0), |(l, far)| (l.iter().map(|i| old[*i as usize]).collect(), far))
}

/// How far the same point of the picture is from where it was, at all but one in a hundred places: that counts
/// both a surface that moved and a picture that slid on it. Without a picture, only the surface. And the part of the
/// surface that looks another way than before.
pub(crate) fn apart((v, fine): (&[Vertex], &[u32]), (l, light): (&[Vertex], &[u32]), size: f32, picture: bool) -> (f32, f32) {
    let (at, to) = (|i: u32| Vec3::from(v[i as usize].position), |i: u32| Vec3::from(l[i as usize].position));
    // Places of the light surface to look from, about as many for each piece of it; every vertex that went is one too.
    let grid = (size / 64.0).max(1e-6);
    let cell = |p: Vec3| (p / grid).floor().as_ivec3().to_array();
    let mut near: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    for (n, t) in light.chunks_exact(3).enumerate() {
        let (a, b, c) = (to(t[0]), to(t[1]), to(t[2]));
        let (lo, hi) = (cell(a.min(b).min(c)), cell(a.max(b).max(c)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    near.entry([x, y, z]).or_default().push(n as u32);
                }
            }
        }
    }
    let mut far: Vec<(f32, f32)> = vec![];
    let mut turned = 0.0;
    for t in fine.chunks_exact(3) {
        let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
        let across = (b - a).cross(c - a);
        let area = across.length();
        let uv = [t[0], t[1], t[2]].map(|i| Vec2::from(v[i as usize].uv));
        // Metres for a step on the picture.
        let flat = (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs();
        let scale = if picture && flat > 1e-12 { (area / flat).sqrt() } else { 0.0 };
        for w in [[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], [0.8, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.8]] {
            let p = a * w[0] + b * w[1] + c * w[2];
            let q = uv[0] * w[0] + uv[1] * w[1] + uv[2] * w[2];
            let k = cell(p);
            let (mut least, mut way) = (grid, Vec3::ZERO);
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        for n in near.get(&[k[0] + x, k[1] + y, k[2] + z]).into_iter().flatten() {
                            let c = &light[*n as usize * 3..][..3];
                            let (e, w) = closest(p, to(c[0]), to(c[1]), to(c[2]));
                            let u = Vec2::from(l[c[0] as usize].uv) * w[0] + Vec2::from(l[c[1] as usize].uv) * w[1] + Vec2::from(l[c[2] as usize].uv) * w[2];
                            let e = e.max(u.distance(q) * scale);
                            // At an edge the face that looks more the same way counts.
                            let new = (to(c[1]) - to(c[0])).cross(to(c[2]) - to(c[0])).normalize_or_zero();
                            if e < least - 1e-6 || e < least + 1e-6 && new.dot(across) > way.dot(across) {
                                (least, way) = (e, new);
                            }
                        }
                    }
                }
            }
            if way.dot(across) < area * TURNED {
                turned += area;
            }
            far.push((least, area));
        }
    }
    far.sort_by(|a, b| b.0.total_cmp(&a.0));
    let whole: f32 = far.iter().map(|f| f.1).sum();
    let mut sum = 0.0;
    (far.iter().find(|f| { sum += f.1; sum >= whole * 0.01 }).map_or(0.0, |f| f.0), turned / whole.max(1e-20))
}

/// Distance to a triangle, and the weights of its corners there.
pub(crate) fn closest(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (f32, [f32; 3]) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d00, d01, d11, d20, d21) = (ab.dot(ab), ab.dot(ac), ac.dot(ac), ap.dot(ab), ap.dot(ac));
    let den = d00 * d11 - d01 * d01;
    let (y, z) = if den > 1e-20 { ((d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den) } else { (-1.0, -1.0) };
    let on = |w: [f32; 3]| (p.distance(a * w[0] + b * w[1] + c * w[2]), w);
    if y >= 0.0 && z >= 0.0 && y + z <= 1.0 {
        return on([1.0 - y - z, y, z]);
    }
    let edge = |a: Vec3, b: Vec3| ((p - a).dot(b - a) / a.distance_squared(b).max(1e-20)).clamp(0.0, 1.0);
    let (x, y, z) = (edge(a, b), edge(b, c), edge(c, a));
    [on([1.0 - x, x, 0.0]), on([0.0, 1.0 - y, y]), on([z, 0.0, 1.0 - z])].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).expect("three")
}

/// The normal map of a material, or room for one.
struct Picture {
    old: Option<Image>,
    scale: f32,
    width: usize,
    height: usize,
    jpeg: bool,
    /// Index of the picture in the file, when only this material has it.
    image: Option<usize>,
    out: Vec<[u8; 3]>,
}

impl Picture {
    /// Only when every place of the picture is one place of the surface.
    fn of(file: &Glb, material: usize, parts: &[&Mesh]) -> Option<Picture> {
        let m = &file.doc["materials"][material];
        let image = |t: &Json| {
            // Moved or turned pictures would need the same here.
            if t["index"].is_null() || t["texCoord"].as_u64().unwrap_or(0) != 0 || !t["extensions"].is_null() {
                return None;
            }
            let i = file.doc["textures"][t["index"].as_u64()? as usize]["source"].as_u64()? as usize;
            let bytes = file.bytes(&file.doc["images"][i]["bufferView"])?;
            Some((i, bytes.starts_with(&[0xff, 0xd8]), Image::decode(bytes).ok()?))
        };
        let normal = &m["normalTexture"];
        let (index, jpeg, old, (width, height)) = match image(normal) {
            Some((i, jpeg, p)) => { let size = (p.width as usize, p.height as usize); (Some(i), jpeg, Some(p), size) }
            None if normal.is_null() => { let (_, jpeg, p) = image(&m["pbrMetallicRoughness"]["baseColorTexture"])?; (None, jpeg, None, (p.width as usize, p.height as usize)) }
            None => return None,
        };
        let count = |v: &str| file.doc[v].as_array().map_or(0, Vec::len);
        let shared = index.is_some_and(|i| (0..count("materials")).filter(|k| *k != material).any(|k| file.doc["textures"][file.doc["materials"][k]["normalTexture"]["index"].as_u64().unwrap_or(u64::MAX) as usize]["source"].as_u64() == Some(i as u64)));
        let mut hit = vec![0u8; width * height];
        for p in parts {
            if p.vertices.iter().any(|v| v.uv.iter().any(|u| !(-0.001..=1.001).contains(u))) {
                return None;
            }
            for t in p.indices.chunks_exact(3) {
                // Not the middle, which is often right on an edge and then in two triangles.
                fill_at(t.iter().map(|i| p.vertices[*i as usize].uv), width, height, Vec2::new(0.437, 0.541), |at, _| hit[at] = hit[at].saturating_add(1));
            }
        }
        let used = hit.iter().filter(|h| **h > 0).count();
        let twice = hit.iter().filter(|h| **h > 1).count();
        if used == 0 || twice as f32 > used as f32 * TWICE {
            return None;
        }
        Some(Picture { old, scale: normal["scale"].as_f64().unwrap_or(1.0) as f32, width, height, jpeg, image: index.filter(|_| !shared), out: vec![] })
    }

    /// What the light surface needs at every pixel to look as the fine one there.
    fn bake(mut self, parts: &[(&Mesh, &Mesh)]) -> Picture {
        let (w, h) = (self.width, self.height);
        let mut want = vec![Vec3::ZERO; w * h];
        // Four looks at every pixel, for shapes finer than that.
        for (fine, _) in parts {
            for t in fine.indices.chunks_exact(3) {
                let c = [t[0], t[1], t[2]].map(|i| &fine.vertices[i as usize]);
                for (x, y) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    fill_at(c.iter().map(|v| v.uv), w, h, Vec2::new(x, y), |at, b| {
                        let (n, t, s) = frame(&c, b);
                        want[at] += match &self.old {
                            Some(o) => {
                                let m = [0, 1, 2].map(|k| o.rgba[at * 4 + k] as f32 / 127.5 - 1.0);
                                (t * m[0] * self.scale + s * m[1] * self.scale + n * m[2]).normalize_or(n)
                            }
                            None => n,
                        };
                    });
                }
            }
        }
        spread(&mut want, w, h, true);
        let mut out = vec![Vec3::ZERO; w * h];
        for (_, light) in parts {
            for t in light.indices.chunks_exact(3) {
                let c = [t[0], t[1], t[2]].map(|i| &light.vertices[i as usize]);
                // A little wider, so that pixels only touched by an edge have it too.
                fill_at(c.iter().map(|v| v.uv), w, h, Vec2::splat(0.5), |at, b| {
                    let (n, t, s) = frame(&c, b);
                    let v = want[at].normalize_or(n);
                    // A map cannot turn a surface away from itself.
                    out[at] = Vec3::new(v.dot(t), v.dot(s), v.dot(n).max(0.05)).normalize();
                });
            }
        }
        spread(&mut out, w, h, true);
        self.out = out.iter().map(|v| if *v == Vec3::ZERO { [128, 128, 255] } else { v.to_array().map(|x| ((x + 1.0) * 127.5).round() as u8) }).collect();
        self
    }

    fn put(self, file: &mut Glb, material: usize) -> Result<(), String> {
        let raw = self.out.as_flattened();
        let out = encode(raw, self.width, self.height, self.jpeg)?;
        let view = file.add(&out);
        let picture = json!({"bufferView": view, "mimeType": if self.jpeg { "image/jpeg" } else { "image/png" }});
        if let Some(i) = self.image {
            let name = file.doc["images"][i]["name"].clone();
            file.doc["images"][i] = picture;
            if !name.is_null() {
                file.doc["images"][i]["name"] = name;
            }
        } else {
            let mut add = |k: &str, v: Json| {
                let list = file.doc[k].as_array_mut().ok_or(format!("no {k}"))?;
                list.push(v);
                Ok::<_, String>(list.len() - 1)
            };
            let image = add("images", picture)?;
            let texture = add("textures", json!({"source": image}))?;
            file.doc["materials"][material]["normalTexture"] = json!({"index": texture});
        }
        if let Some(o) = file.doc["materials"][material]["normalTexture"].as_object_mut() {
            o.remove("scale");
        }
        Ok(())
    }
}

pub(crate) fn encode(raw: &[u8], w: usize, h: usize, jpeg: bool) -> Result<Vec<u8>, String> {
    let (w, h) = (w as u32, h as u32);
    let mut out = std::io::Cursor::new(vec![]);
    if jpeg {
        JpegEncoder::new_with_quality(&mut out, 90).encode(raw, w, h, ExtendedColorType::Rgb8)
    } else {
        image::write_buffer_with_format(&mut out, raw, w, h, ExtendedColorType::Rgb8, ImageFormat::Png)
    }.map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Normal, tangent and bitangent at a place of a triangle, as the shader has them.
pub(crate) fn frame(c: &[&Vertex; 3], b: [f32; 3]) -> (Vec3, Vec3, Vec3) {
    let mix = |f: fn(&Vertex) -> Vec3| f(c[0]) * b[0] + f(c[1]) * b[1] + f(c[2]) * b[2];
    let n = mix(|v| v.normal.into()).normalize_or(Vec3::Y);
    let t = mix(|v| Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2]));
    let t = (t - n * n.dot(t)).normalize_or(n.any_orthonormal_vector());
    (n, t, n.cross(t) * (c[0].tangent[3] * b[0] + c[1].tangent[3] * b[1] + c[2].tangent[3] * b[2]))
}

/// The pixels whose point `at` is in a triangle of the picture, and the weights of the corners there.
pub(crate) fn fill_at(uv: impl Iterator<Item = [f32; 2]>, w: usize, h: usize, at: Vec2, mut f: impl FnMut(usize, [f32; 3])) {
    let p: Vec<Vec2> = uv.map(|u| Vec2::from(u) * Vec2::new(w as f32, h as f32) - at).collect();
    let [a, b, c] = p[..] else { return };
    let area = (b - a).perp_dot(c - a);
    if area.abs() < 1e-9 {
        return;
    }
    let (lo, hi) = (a.min(b).min(c).ceil().max(Vec2::ZERO), a.max(b).max(c).floor().min(Vec2::new(w as f32 - 1.0, h as f32 - 1.0)));
    for y in lo.y as i64..=hi.y as i64 {
        for x in lo.x as i64..=hi.x as i64 {
            let q = Vec2::new(x as f32, y as f32);
            let k = [(c - b).perp_dot(q - b) / area, (a - c).perp_dot(q - c) / area, (b - a).perp_dot(q - a) / area];
            if k.iter().all(|k| *k >= 0.0) {
                f(y as usize * w + x as usize, k);
            }
        }
    }
}

/// Carry the edge of what is there outwards, so that nothing else shines in from beside it.
pub(crate) fn spread(d: &mut [Vec3], w: usize, h: usize, turns: bool) {
    let mut has: Vec<bool> = d.iter().map(|v| *v != Vec3::ZERO).collect();
    for _ in 0..PAST {
        let mut new = vec![];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if has[i] {
                    continue;
                }
                let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (x, y) = (x as i64 + dx, y as i64 + dy);
                    if x >= 0 && y >= 0 && x < w as i64 && y < h as i64 {
                        let j = y as usize * w + x as usize;
                        if has[j] {
                            sum += if turns { d[j].normalize_or_zero() } else { d[j] };
                            count += 1.0;
                        }
                    }
                }
                if sum != Vec3::ZERO {
                    new.push((i, if turns { sum.normalize_or_zero() } else { sum / count }));
                }
            }
        }
        if new.is_empty() {
            break;
        }
        for (i, v) in new {
            d[i] = v;
            has[i] = v != Vec3::ZERO;
        }
    }
}

/// `mote slim`: files of any project, changed in place.
pub fn command(args: &[String]) -> Result<Vec<String>, String> {
    let mut error = ERROR;
    let mut out = vec![];
    let files: Vec<&String> = args.iter().filter(|a| match a.strip_prefix("error=").map(str::parse) {
        Some(Ok(e)) => { error = e; false }
        _ => true,
    }).collect();
    if files.is_empty() || !(0.0001..=0.05).contains(&error) {
        return Err("mote slim <file.glb> ... [error=0.0012]; the error is a part of the model's size, from 0.0001 to 0.05".into());
    }
    for f in files {
        let one = || -> Result<String, String> {
            let bytes = std::fs::read(f).map_err(|e| e.to_string())?;
            let s = slim(&bytes, error)?;
            // Whole or not at all.
            let part = format!("{f}.part");
            std::fs::write(&part, &s.glb).and_then(|_| std::fs::rename(&part, f)).map_err(|e| e.to_string())?;
            Ok(match s.after < s.before {
                true => format!("{} triangles, before {}; at most {:.1} mm off, {} kB, before {}", s.after, s.before, s.off * 1000.0, s.glb.len() / 1000, bytes.len() / 1000),
                false => format!("{} triangles, and none that it could lose unseen", s.before),
            })
        };
        out.push(format!("{f}: {}", one().unwrap_or_else(|e| format!("left as it is: {e}"))));
    }
    Ok(out)
}
