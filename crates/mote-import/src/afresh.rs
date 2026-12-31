//! The stronger way to make a model lighter: a new shape without the edges of the old picture, a new layout,
//! and all pictures painted once more from the finer model.

use crate::slim::{apart, closest, encode, fill_at, frame, spread, Lighter};
use meshopt::{SimplifyOptions as O, SimplifyVertex};
use mote_core::glam::{Vec2, Vec3};
use mote_model::save::Glb;
use mote_model::{Image, Mesh, Vertex};
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, HashMap};

/// Faces that differ less than this (cosine) share a smooth normal.
const SMOOTH: f32 = 0.75;
/// A patch of the picture has only faces that look about its way.
const FLAT: f32 = 0.72;
/// A board may be off by this part of how thick it is.
const THICK: f32 = 0.15;
/// So much of a piece may look another way afterwards: the edges of a box, not the sides of a bottle.
pub(crate) const ROUND: f32 = 0.25;
/// Part of the reach that a look at the finer model begins before the lighter one.
const OUTSIDE: f32 = 0.4;
/// Pixels between patches, on the side of one.
const GAP: f32 = 2.0;
/// The new pictures have at least this part of the old one's pixels for a metre, and are at most so wide.
const SHARP: f32 = 0.7;
const WIDEST: usize = 2048;

pub struct Fresh {
    pub parts: Vec<Lighter>,
    old: BTreeMap<usize, Image>,
    /// Slots of the material and the pictures in them.
    slots: Vec<(&'static [&'static str], usize)>,
    normal: Option<usize>,
    /// Those whose files were pictures with losses may be so again.
    jpeg: Vec<usize>,
    side: usize,
    reach: f32,
}

const SLOTS: [&[&str]; 4] = [&["pbrMetallicRoughness", "baseColorTexture"], &["pbrMetallicRoughness", "metallicRoughnessTexture"], &["occlusionTexture"], &["emissiveTexture"]];

fn slot<'a>(m: &'a Json, path: &[&str]) -> &'a Json {
    path.iter().fold(m, |m, p| &m[*p])
}

/// The shapes and the layout; `None` when the model cannot be painted anew as sharp as it is.
pub fn plan(file: &Glb, material: usize, fine: &[&Mesh], locks: &[Vec<SimplifyVertex>], most: f32) -> Option<Fresh> {
    let m = &file.doc["materials"][material];
    // Holes and glass need their old edges.
    if m["alphaMode"].as_str().is_some_and(|a| a != "OPAQUE") {
        return None;
    }
    let (mut old, mut slots, mut normal, mut jpeg) = (BTreeMap::new(), vec![], None, vec![]);
    for path in SLOTS.into_iter().chain([&["normalTexture"][..]]) {
        let t = slot(m, path);
        if t.is_null() {
            continue;
        }
        if t["texCoord"].as_u64().unwrap_or(0) != 0 || !t["extensions"].is_null() {
            return None;
        }
        let i = file.doc["textures"][t["index"].as_u64()? as usize]["source"].as_u64()? as usize;
        if let std::collections::btree_map::Entry::Vacant(e) = old.entry(i) {
            let bytes = file.bytes(&file.doc["images"][i]["bufferView"])?;
            if bytes.starts_with(&[0xff, 0xd8]) {
                jpeg.push(i);
            }
            e.insert(Image::decode(bytes).ok()?);
        }
        if path == ["normalTexture"] { normal = Some(i) } else { slots.push((path, i)) }
    }
    let widest = old.values().max_by_key(|i| i.width * i.height)?;
    let (mut surface, mut picture) = (0.0f64, 0.0f64);
    for t in fine.iter().flat_map(|f| f.indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]].map(|i| &f.vertices[i as usize]))) {
        let [a, b, c] = t.map(|v| Vec3::from(v.position));
        let [u, v, w] = t.map(|v| Vec2::from(v.uv));
        surface += (b - a).cross(c - a).length() as f64;
        picture += (v - u).perp_dot(w - u).abs() as f64;
    }
    let dense = (picture / surface.max(1e-12) * widest.width as f64 * widest.height as f64).sqrt() as f32;
    let mut parts: Vec<Lighter> = fine.iter().zip(locks).map(|(f, l)| lighter(f, l, most)).collect();
    
    // Patches of all parts on one picture.
    let mut patches = vec![];
    for (n, p) in parts.iter_mut().enumerate() {
        patches.extend(cut(&mut p.rows, &mut p.mesh, dense).into_iter().map(|c| (n, c)));
    }
    
    let side = pack(&mut patches, dense, widest.width.max(widest.height).next_power_of_two() as usize)?;
    
    for (n, c) in &patches {
        for (v, at) in c.vertices.iter().zip(&c.flat) {
            parts[*n].mesh.vertices[*v as usize].uv = (*at / side as f32).to_array();
        }
    }
    parts.iter_mut().for_each(|p| p.mesh.compute_tangents());
    Some(Fresh { parts, old, slots, normal, jpeg, side, reach: most * 4.0 })
}

fn lighter(fine: &Mesh, locks: &[SimplifyVertex], most: f32) -> Lighter {
    let v = &fine.vertices;
    let at = |i: u32| Vec3::from(v[i as usize].position);
    let mut same: HashMap<([u32; 3], [u8; 4]), u32> = HashMap::new();
    let to: Vec<u32> = (0..v.len() as u32).map(|i| *same.entry((v[i as usize].position.map(f32::to_bits), v[i as usize].color)).or_insert(i)).collect();
    let all: Vec<u32> = fine.indices.chunks_exact(3).map(|t| [to[t[0] as usize], to[t[1] as usize], to[t[2] as usize]]).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).flatten().collect();
    // Every loose piece on its own: a jar on a shelf can lose more than the board under it.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let pieces = pieces(&all);
    let done = crate::each(threads, pieces.len(), |n| piece(v, &pieces[n], locks, most));
    let mut moved: Vec<Vec3> = (0..v.len() as u32).map(at).collect();
    let (mut list, mut off) = (vec![], 0.0f32);
    for (l, new, far) in done {
        list.extend(l);
        off = off.max(far);
        new.into_iter().for_each(|(i, p)| moved[i as usize] = p);
    }
    let at = |i: u32| moved[i as usize];
    // Normals of the new faces: smooth where it is round, and hard edges stay hard.
    let faces: Vec<Vec3> = list.chunks_exact(3).map(|t| (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0]))).collect();
    let mut around: HashMap<u32, Vec<usize>> = HashMap::new();
    for (n, t) in list.chunks_exact(3).enumerate() {
        t.iter().for_each(|i| around.entry(*i).or_default().push(n));
    }
    let (mut rows, mut vertices, mut indices) = (vec![], vec![], vec![]);
    let mut made: HashMap<(u32, [i32; 3]), u32> = HashMap::new();
    for (n, t) in list.chunks_exact(3).enumerate() {
        let own = faces[n].normalize_or_zero();
        for i in t {
            let sum: Vec3 = around[i].iter().map(|f| faces[*f]).filter(|f| f.normalize_or_zero().dot(own) > SMOOTH).sum();
            let normal = sum.normalize_or(v[*i as usize].normal.into());
            indices.push(*made.entry((*i, (normal * 500.0).round().as_ivec3().to_array())).or_insert_with(|| {
                rows.push(*i);
                vertices.push(Vertex { position: at(*i).into(), normal: normal.into(), ..v[*i as usize] });
                rows.len() as u32 - 1
            }));
        }
    }
    Lighter { rows, mesh: Mesh::new(vertices, indices), off }
}

/// Triangles that hang together.
pub(crate) fn pieces(all: &[u32]) -> Vec<Vec<u32>> {
    let mut up: HashMap<u32, u32> = HashMap::new();
    fn top(up: &mut HashMap<u32, u32>, i: u32) -> u32 {
        let next = *up.entry(i).or_insert(i);
        if next == i {
            return i;
        }
        let t = top(up, next);
        up.insert(i, t);
        t
    }
    for t in all.chunks_exact(3) {
        for i in &t[1..] {
            let (a, b) = (top(&mut up, t[0]), top(&mut up, *i));
            up.insert(a.max(b), a.min(b));
        }
    }
    let mut out: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for t in all.chunks_exact(3) {
        out.entry(top(&mut up, t[0])).or_default().extend(t);
    }
    out.into_values().collect()
}

pub(crate) fn extent(v: &[Vertex], list: &[u32]) -> f32 {
    let (lo, hi) = list.iter().map(|i| Vec3::from(v[*i as usize].position)).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
    lo.distance(hi)
}

/// By how much a piece may be off: what is thin itself, by less.
pub(crate) fn allowed(v: &[Vertex], list: &[u32]) -> f32 {
    let at = |i: u32| Vec3::from(v[i as usize].position);
    let middle = list.iter().map(|i| at(*i)).sum::<Vec3>() / list.len() as f32;
    let (volume, surface) = list.chunks_exact(3).map(|t| [t[0], t[1], t[2]].map(|i| at(i) - middle)).fold((0.0, 0.0), |(v, s), [a, b, c]| (v + a.dot(b.cross(c)) / 6.0, s + (b - a).cross(c - a).length() / 2.0));
    // Cloth and paper have an edge, and no thickness.
    let mut edges: HashMap<[[u32; 3]; 2], i32> = HashMap::new();
    let key = |i: u32| v[i as usize].position.map(f32::to_bits);
    for t in list.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            *edges.entry(if a < b { [a, b] } else { [b, a] }).or_default() += if a < b { 1 } else { -1 };
        }
    }
    if edges.values().any(|n| *n != 0) { extent(v, list) * 0.02 } else { 2.0 * volume.abs() / surface.max(1e-12) * THICK }
}

/// The triangles of a piece with fewer of them, the new places of its vertices, and how far that is off.
fn piece(v: &[Vertex], all: &[u32], locks: &[SimplifyVertex], most: f32) -> (Vec<u32>, Vec<(u32, Vec3)>, f32) {
    let mut new: HashMap<u32, u32> = HashMap::new();
    let mut old = vec![];
    let list: Vec<u32> = all.iter().map(|i| *new.entry(*i).or_insert_with(|| { old.push(*i); old.len() as u32 - 1 })).collect();
    let fine: Vec<Vertex> = old.iter().map(|i| v[*i as usize]).collect();
    let locks: Vec<SimplifyVertex> = old.iter().map(|i| locks[*i as usize]).collect();
    let size = extent(&fine, &list);
    let most = most.min(allowed(&fine, &list));
    let colors: Vec<f32> = fine.iter().flat_map(|v| [v.color[0], v.color[1], v.color[2]].map(|c| c as f32 / 255.0)).collect();
    // It counts a step to where a vertex is, and then puts that one where it fits best; so it is asked for more, and checked.
    for part in [8.0, 5.0, 3.0, 2.0, 1.4, 1.0, 0.6, 0.3] {
        if all.len() <= 36 {
            break;
        }
        let (mut places, mut found, mut colors) = (fine.iter().map(|v| v.position).collect::<Vec<_>>(), list.clone(), colors.clone());
        let n = meshopt::simplify_with_update(&mut found, &mut places, &mut colors, &[0.05; 3], 12, Some(&locks), 12, most * part, O::ErrorAbsolute | O::ErrorClamped, None);
        found.truncate(n);
        if n == 0 || n >= list.len() {
            continue;
        }
        let light: Vec<Vertex> = fine.iter().zip(places).map(|(v, position)| Vertex { position, ..*v }).collect();
        let ((there, turned), (back, _)) = (apart((&fine, &list), (&light, &found), size, false), apart((&light, &found), (&fine, &list), size, false));
        let far = there.max(back);
        if far <= most && turned <= ROUND {
            return (found.iter().map(|i| old[*i as usize]).collect(), found.iter().map(|i| (old[*i as usize], light[*i as usize].position.into())).collect(), far);
        }
    }
    (all.to_vec(), vec![], 0.0)
}

struct Patch {
    vertices: Vec<u32>,
    /// Where they are, in pixels.
    flat: Vec<Vec2>,
    size: Vec2,
}

/// Cut the surface into patches that lie flat, each with vertices of its own.
fn cut(rows: &mut Vec<u32>, m: &mut Mesh, dense: f32) -> Vec<Patch> {
    let at = |m: &Mesh, i: u32| Vec3::from(m.vertices[i as usize].position);
    let tris: Vec<[u32; 3]> = m.indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
    let face: Vec<Vec3> = tris.iter().map(|t| (at(m, t[1]) - at(m, t[0])).cross(at(m, t[2]) - at(m, t[0]))).collect();
    let mut beside: HashMap<[u32; 2], Vec<usize>> = HashMap::new();
    // Edges by place, so a hard edge does not end a patch where its two faces look about the same way.
    let mut place: HashMap<[u32; 3], u32> = HashMap::new();
    let same: Vec<u32> = (0..m.vertices.len() as u32).map(|i| *place.entry(m.vertices[i as usize].position.map(f32::to_bits)).or_insert(i)).collect();
    let edges = |t: &[u32; 3]| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]].map(|[a, b]| { let (a, b) = (same[a as usize], same[b as usize]); [a.min(b), a.max(b)] });
    for (n, t) in tris.iter().enumerate() {
        edges(t).into_iter().for_each(|e| beside.entry(e).or_default().push(n));
    }
    let mut order: Vec<usize> = (0..tris.len()).collect();
    order.sort_by(|a, b| face[*b].length().total_cmp(&face[*a].length()));
    let mut taken = vec![false; tris.len()];
    let mut groups: Vec<(Vec<usize>, Vec3)> = vec![];
    for first in order {
        if taken[first] {
            continue;
        }
        let axis = face[first].normalize_or(Vec3::Y);
        for like in [FLAT, 0.95, 0.9999, 2.0] {
            let (mut list, mut next) = (vec![first], 0);
            let mut seen = std::collections::HashSet::from([first]);
            while next < list.len() {
                for e in edges(&tris[list[next]]) {
                    for n in &beside[&e] {
                        if !taken[*n] && face[*n].normalize_or(axis).dot(axis) > like && seen.insert(*n) {
                            list.push(*n);
                        }
                    }
                }
                next += 1;
            }
            // A patch that lies over itself would have two places for one pixel.
            if list.len() > 1 && over(&list, &tris, &m.vertices, axis) {
                continue;
            }
            list.iter().for_each(|n| taken[*n] = true);
            groups.push((list, axis));
            break;
        }
    }
    let (mut vertices, mut new_rows, mut indices, mut out) = (vec![], vec![], vec![], vec![]);
    for (list, axis) in groups {
        let mut new: HashMap<u32, u32> = HashMap::new();
        let mut patch = Patch { vertices: vec![], flat: vec![], size: Vec2::ZERO };
        let (x, y) = axis.any_orthonormal_pair();
        for n in &list {
            for i in tris[*n] {
                indices.push(*new.entry(i).or_insert_with(|| {
                    let id = vertices.len() as u32;
                    vertices.push(m.vertices[i as usize]);
                    new_rows.push(rows[i as usize]);
                    patch.vertices.push(id);
                    let p = at(m, i);
                    patch.flat.push(Vec2::new(p.dot(x), p.dot(y)) * dense);
                    id
                }));
            }
        }
        // Along the side of its outline that gives the smallest box. A long straight edge then follows a row of
        // pixels, and a narrow slope beside it does not break up into beads.
        let mut outline: HashMap<[u32; 2], (u32, [u32; 2])> = HashMap::new();
        for t in list.iter().map(|n| tris[*n]) {
            for (e, ends) in edges(&t).into_iter().zip([[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]) {
                outline.entry(e).or_insert((0, ends)).0 += 1;
            }
        }
        let first = patch.vertices.first().copied().unwrap_or(0);
        let mut sides: Vec<Vec2> = outline.values().filter(|(n, _)| *n == 1).map(|(_, e)| patch.flat[(new[&e[1]] - first) as usize] - patch.flat[(new[&e[0]] - first) as usize]).filter(|d| d.length() > 1e-6).collect();
        sides.sort_by(|a, b| b.length().total_cmp(&a.length()).then(a.x.total_cmp(&b.x)).then(a.y.total_cmp(&b.y)));
        sides.truncate(64);
        let turned = |turn: Vec2| patch.flat.iter().map(|p| Vec2::new(p.dot(turn), turn.perp_dot(*p))).collect::<Vec<_>>();
        let room = |turn: Vec2| { let (lo, hi) = turned(turn).iter().fold((Vec2::MAX, Vec2::MIN), |(l, h), p| (l.min(*p), h.max(*p))); hi - lo };
        let mut best = (f32::MAX, Vec2::X);
        for turn in sides.into_iter().map(|d| d.normalize()) {
            let r = room(turn);
            // Clearly smaller, or the longer side stays.
            if r.x * r.y < best.0 * 0.98 {
                best = (r.x * r.y, if r.y > r.x { turn.perp() } else { turn });
            }
        }
        let flat = turned(best.1);
        patch.flat = flat;
        let (lo, hi) = patch.flat.iter().fold((Vec2::MAX, Vec2::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
        patch.flat.iter_mut().for_each(|p| *p -= lo);
        patch.size = hi - lo;
        out.push(patch);
    }
    *rows = new_rows;
    *m = Mesh::new(vertices, indices);
    out
}

fn over(list: &[usize], tris: &[[u32; 3]], v: &[Vertex], axis: Vec3) -> bool {
    let (x, y) = axis.any_orthonormal_pair();
    let flat = |i: u32| { let p = Vec3::from(v[i as usize].position); Vec2::new(p.dot(x), p.dot(y)) };
    let all = || list.iter().flat_map(|n| tris[*n]).map(flat);
    let (lo, hi) = all().fold((Vec2::MAX, Vec2::MIN), |(l, h), p| (l.min(p), h.max(p)));
    let side = 96;
    let scale = 1.0 / (hi - lo).max_element().max(1e-9);
    let mut hit = vec![0u8; side * side];
    for n in list {
        fill_at(tris[*n].iter().map(|i| ((flat(*i) - lo) * scale).to_array()), side, side, Vec2::new(0.437, 0.541), |at, _| hit[at] = hit[at].saturating_add(1));
    }
    hit.iter().filter(|h| **h > 1).count() * 100 > hit.iter().filter(|h| **h > 0).count()
}

/// Lay the patches beside each other. Gives the side of the picture; the places are in its pixels.
fn pack(patches: &mut [(usize, Patch)], dense: f32, first: usize) -> Option<usize> {
    let _ = dense;
    let mut order: Vec<usize> = (0..patches.len()).collect();
    order.sort_by(|a, b| patches[*b].1.size.y.total_cmp(&patches[*a].1.size.y));
    let attempt = |scale: f32, side: f32| -> Option<Vec<Vec2>> {
        let mut out = vec![Vec2::ZERO; patches.len()];
        // Free edge from the top: pieces of (from, height).
        let mut line: Vec<(f32, f32)> = vec![(0.0, 0.0)];
        for n in &order {
            let need = (patches[*n].1.size * scale).ceil() + 2.0 * GAP;
            if need.x > side || need.y > side {
                return None;
            }
            let mut best: Option<(f32, usize)> = None;
            for i in 0..line.len() {
                let end = line[i].0 + need.x;
                if end > side {
                    break;
                }
                let y = line[i..].iter().take_while(|l| l.0 < end).map(|l| l.1).fold(0.0, f32::max);
                if y + need.y <= side && best.is_none_or(|b| y < b.0) {
                    best = Some((y, i));
                }
            }
            let (y, i) = best?;
            let x = line[i].0;
            out[*n] = Vec2::new(x, y) + GAP;
            let end = x + need.x;
            let last = line[i..].iter().take_while(|l| l.0 < end).count();
            let after = line[i + last - 1].1;
            let rest = line.get(i + last).map_or(side, |l| l.0);
            line.splice(i..i + last, std::iter::once((x, y + need.y)).chain((end < rest).then_some((end, after))));
        }
        Some(out)
    };
    let mut side = first.min(WIDEST);
    let (scale, places) = loop {
        if let Some(p) = attempt(SHARP, side as f32) {
            // As large as fits, but no sharper than it was.
            let mut best = (SHARP, p);
            for _ in 0..6 {
                let s = best.0 * 1.07;
                if s > 1.0 {
                    break;
                }
                let Some(p) = attempt(s, side as f32) else { break };
                best = (s, p);
            }
            break best;
        }
        side *= 2;
        if side > WIDEST {
            return None;
        }
    };
    for ((_, p), at) in patches.iter_mut().zip(places) {
        p.flat.iter_mut().for_each(|f| *f = *f * scale + at);
    }
    Some(side)
}

impl Fresh {
    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|p| p.mesh.indices.len() / 3).sum()
    }

    /// A picture that had fewer pixels than the largest of the material has so again.
    fn smaller(&self, d: Vec<Vec3>, old: usize) -> (Vec<Vec3>, usize) {
        let widest = self.old.values().map(|i| i.width.max(i.height)).max().unwrap_or(1);
        let step = (widest / self.old[&old].width.max(self.old[&old].height)).clamp(1, 16).next_power_of_two() as usize;
        let side = self.side / step;
        let mean = |at: usize| {
            let (x, y) = (at % side * step, at / side * step);
            (0..step * step).map(|k| d[(y + k / step) * self.side + x + k % step]).sum::<Vec3>() / (step * step) as f32
        };
        ((0..side * side).map(mean).collect(), side)
    }

    /// Paint the pictures and put them into the material.
    pub fn paint(&self, fine: &[&Mesh], file: &mut Glb, material: usize) -> Result<(), String> {
        let side = self.side;
        let mut normals = vec![Vec3::ZERO; side * side];
        let mut others: BTreeMap<usize, Vec<Vec3>> = self.slots.iter().map(|s| (s.1, vec![Vec3::ZERO; side * side])).collect();
        let mut count = vec![0.0f32; side * side];
        for (part, fine) in self.parts.iter().zip(fine) {
            let near = Near::new(fine, self.reach);
            let light = &part.mesh;
            let tris: Vec<&[u32]> = light.indices.chunks_exact(3).collect();
            let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
            let looks = crate::each(threads, tris.len(), |n| {
                let c = [tris[n][0], tris[n][1], tris[n][2]].map(|i| &light.vertices[i as usize]);
                let mut out: Vec<(usize, Vec3, Vec<Vec3>)> = vec![];
                for k in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    fill_at(c.iter().map(|v| v.uv), side, side, Vec2::new(k.0, k.1), |at, b| {
                        let (n, t, s) = frame(&c, b);
                        let p = mix(&c, b, |v| v.position.into());
                        let Some((f, w)) = near.find(p, n) else { return };
                        let f = [f[0], f[1], f[2]].map(|i| &fine.vertices[i as usize]);
                        let uv = Vec2::from(f[0].uv) * w[0] + Vec2::from(f[1].uv) * w[1] + Vec2::from(f[2].uv) * w[2];
                        let (fnormal, ft, fs) = frame(&f, w);
                        let want = match self.normal {
                            Some(i) => { let m = look(&self.old[&i], uv) * 2.0 - 1.0; let k = file.doc["materials"][material]["normalTexture"]["scale"].as_f64().unwrap_or(1.0) as f32; (ft * m.x * k + fs * m.y * k + fnormal * m.z).normalize_or(fnormal) }
                            None => fnormal,
                        };
                        let m = Vec3::new(want.dot(t), want.dot(s), want.dot(n).max(0.05)).normalize();
                        out.push((at, m, others.keys().map(|i| look(&self.old[i], uv) + 1e-4).collect()));
                    });
                }
                out
            });
            for (at, m, more) in looks.into_iter().flatten() {
                normals[at] += m;
                count[at] += 1.0;
                others.values_mut().zip(more).for_each(|(o, c)| o[at] += c);
            }
        }
        let name = |file: &Glb, i: usize| file.doc["images"][i]["name"].clone();
        let add = |file: &mut Glb, d: Vec<u8>, name: Json| -> Result<usize, String> {
            let jpeg = d.starts_with(&[0xff, 0xd8]);
            let view = file.add(&d);
            let mut image = json!({"bufferView": view, "mimeType": if jpeg { "image/jpeg" } else { "image/png" }});
            if !name.is_null() {
                image["name"] = name;
            }
            let mut put = |k: &str, v: Json| {
                let list = file.doc[k].as_array_mut().ok_or(format!("no {k}"))?;
                list.push(v);
                Ok::<_, String>(list.len() - 1)
            };
            let source = put("images", image)?;
            put("textures", json!({"source": source}))
        };
        // The same picture may be in two slots.
        let mut done: BTreeMap<usize, usize> = BTreeMap::new();
        for (i, mut d) in others {
            d.iter_mut().zip(&count).filter(|(_, n)| **n > 0.0).for_each(|(c, n)| *c /= *n);
            spread(&mut d, side, side, false);
            let (d, side) = self.smaller(d, i);
            let raw: Vec<u8> = d.iter().flat_map(|c| c.to_array().map(|x| (x * 255.0).round().clamp(0.0, 255.0) as u8)).collect();
            let n = name(file, i);
            done.insert(i, add(file, encode(&raw, side, side, self.jpeg.contains(&i))?, n)?);
        }
        for (path, i) in &self.slots {
            let t = path.iter().fold(&mut file.doc["materials"][material], |m, p| &mut m[*p]);
            t["index"] = done[i].into();
        }
        // Edges that were shapes are in it now, so this one gets every pixel there is.
        spread(&mut normals, side, side, true);
        let raw: Vec<u8> = normals.iter().flat_map(|v| if *v == Vec3::ZERO { [128, 128, 255] } else { v.normalize_or(Vec3::Z).to_array().map(|x| ((x + 1.0) * 127.5).round() as u8) }).collect();
        let n = self.normal.map_or(Json::Null, |i| name(file, i));
        let texture = add(file, encode(&raw, side, side, self.normal.map_or(!self.jpeg.is_empty(), |i| self.jpeg.contains(&i)))?, n)?;
        file.doc["materials"][material]["normalTexture"] = json!({"index": texture});
        Ok(())
    }
}

fn mix(c: &[&Vertex; 3], b: [f32; 3], f: fn(&Vertex) -> Vec3) -> Vec3 {
    f(c[0]) * b[0] + f(c[1]) * b[1] + f(c[2]) * b[2]
}

/// Color of a picture between its pixels; it repeats.
fn look(i: &Image, uv: Vec2) -> Vec3 {
    let p = uv * Vec2::new(i.width as f32, i.height as f32) - 0.5;
    let (f, k) = (p.floor(), p - p.floor());
    let at = |x: i64, y: i64| {
        let n = (y.rem_euclid(i.height as i64) * i.width as i64 + x.rem_euclid(i.width as i64)) as usize * 4;
        Vec3::new(i.rgba[n] as f32, i.rgba[n + 1] as f32, i.rgba[n + 2] as f32) / 255.0
    };
    let (x, y) = (f.x as i64, f.y as i64);
    at(x, y).lerp(at(x + 1, y), k.x).lerp(at(x, y + 1).lerp(at(x + 1, y + 1), k.x), k.y)
}

/// Finds the nearest place of the fine surface.
struct Near<'a> {
    fine: &'a Mesh,
    cells: HashMap<[i32; 3], Vec<u32>>,
    grid: f32,
    reach: f32,
}

impl Near<'_> {
    fn new(fine: &Mesh, reach: f32) -> Near<'_> {
        let grid = (fine.min.distance(fine.max) / 100.0).max(reach).max(1e-6);
        let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        for (n, t) in fine.indices.chunks_exact(3).enumerate() {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(fine.vertices[i as usize].position));
            let lo = ((a.min(b).min(c) - reach) / grid).floor().as_ivec3();
            let hi = ((a.max(b).max(c) + reach) / grid).floor().as_ivec3();
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        cells.entry([x, y, z]).or_default().push(n as u32);
                    }
                }
            }
        }
        Near { fine, cells, grid, reach }
    }

    /// What is seen when one looks at the light surface from just before it. Labels and hinges lie on others with
    /// next to nothing between, so the nearest may be what they cover.
    fn find(&self, p: Vec3, n: Vec3) -> Option<(&[u32], [f32; 3])> {
        let list = self.cells.get(&(p / self.grid).floor().as_ivec3().to_array())?;
        let (mut seen, mut near) = ((f32::MIN, None), (f32::MAX, None));
        for i in list {
            let t = &self.fine.indices[*i as usize * 3..][..3];
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(self.fine.vertices[i as usize].position));
            let across = (b - a).cross(c - a);
            let facing = across.normalize_or_zero().dot(n);
            // The other side of a thin board is near too, but it is not this one.
            if facing < 0.05 {
                continue;
            }
            let (d, w) = closest(p, a, b, c);
            if d < near.0 {
                near = (d, Some((t, w)));
            }
            if facing > 0.3 {
                let high = (a - p).dot(across) / n.dot(across);
                let q = p + n * high;
                let w = [(b - q).cross(c - q), (c - q).cross(a - q), (a - q).cross(b - q)].map(|k| k.dot(across) / across.length_squared());
                if high < self.reach * OUTSIDE && high > -self.reach && high > seen.0 && w.iter().all(|w| *w >= -1e-4) {
                    seen = (high, Some((t, w)));
                }
            }
        }
        seen.1.or(near.1)
    }
}
