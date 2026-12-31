//! Simpler versions of a mesh for far away, by meshoptimizer.

use meshopt::{SimplifyOptions as O, SimplifyVertex, VertexDataAdapter};
use mote_core::glam::Vec3;
use mote_model::{Level, Mesh, Vertex};
use std::collections::HashMap;

/// Smaller meshes cost about as much as the call that draws them.
const SMALL: usize = 300;
/// A version is worth it when it has this part of the triangles of the one before, or less.
const STEP: f32 = 0.6;
/// It also keeps this part of the surface. The leaves of a tree could go one by one without any being far off, and
/// then the tree is bare.
const SURFACE: f32 = 0.85;
/// Chunks have no more triangles than this, unless they are this small in metres.
const CHUNK: usize = 12_000;
const NEAR: f32 = 8.0;

/// Triangles of a mesh in chunks near each other; one when it is small in size or number.
pub fn cut(m: &Mesh) -> Vec<Vec<u32>> {
    let at = |i: u32| Vec3::from(m.vertices[i as usize].position);
    let mut tris: Vec<(Vec3, [u32; 3])> = m.indices.chunks_exact(3).map(|t| ((at(t[0]) + at(t[1]) + at(t[2])) / 3.0, [t[0], t[1], t[2]])).collect();
    let mut out = vec![];
    let mut todo = vec![&mut tris[..]];
    while let Some(t) = todo.pop() {
        let (lo, hi) = t.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), t| (l.min(t.0), h.max(t.0)));
        // A skin may put its triangles anywhere.
        if t.len() <= CHUNK || (hi - lo).max_element() < NEAR || !m.skin.is_empty() {
            out.push(t.iter().flat_map(|t| t.1).collect());
            continue;
        }
        let axis = (hi - lo).max_position();
        let half = t.len() / 2;
        t.select_nth_unstable_by(half, |a, b| a.0[axis].total_cmp(&b.0[axis]));
        let (a, b) = t.split_at_mut(half);
        todo.extend([a, b]);
    }
    out
}

/// Marks vertices where chunks meet: they stay, or there would be gaps.
pub fn shared(m: &Mesh, chunks: &[Vec<u32>]) -> Vec<SimplifyVertex> {
    let mut out = vec![SimplifyVertex::None; m.vertices.len()];
    if chunks.len() > 1 {
        let key = |i: u32| m.vertices[i as usize].position.map(f32::to_bits);
        let mut of: HashMap<[u32; 3], usize> = HashMap::new();
        let mut both = std::collections::HashSet::new();
        for (c, list) in chunks.iter().enumerate() {
            both.extend(list.iter().map(|i| key(*i)).filter(|k| *of.entry(*k).or_insert(c) != c));
        }
        for i in 0..m.vertices.len() {
            if both.contains(&key(i as u32)) {
                out[i] = SimplifyVertex::Lock;
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Usual,
    /// With holes in the picture.
    Leaves,
    /// The mesh of a game, whose shader may read anything out of colors and `uv`: across a seam nothing is mixed.
    Data,
}

/// Versions of a chunk, and vertices for them at other places; those count on from the vertices of the mesh.
pub fn levels(m: &Mesh, all: &[u32], shared: &[SimplifyVertex], kind: Kind) -> (Vec<Level>, Vec<(u32, [f32; 3])>) {
    if all.len() / 3 < SMALL {
        return Default::default();
    }
    if kind == Kind::Leaves {
        let (levels, moved) = thinner(m, all);
        if !levels.is_empty() {
            return (levels, moved);
        }
    }
    (simplified(m, all, shared, kind), vec![])
}

/// Leaves, grass and the like: fewer but larger ones, so that a tree stays as dense as it was.
fn thinner(m: &Mesh, all: &[u32]) -> (Vec<Level>, Vec<(u32, [f32; 3])>) {
    // Triangles that share a place belong together.
    let mut at: HashMap<[u32; 3], usize> = HashMap::new();
    let ids: Vec<usize> = all.iter().map(|i| {
        let n = at.len();
        *at.entry(m.vertices[*i as usize].position.map(f32::to_bits)).or_insert(n)
    }).collect();
    let mut up: Vec<usize> = (0..at.len()).collect();
    fn top(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    for t in ids.chunks_exact(3) {
        for i in &t[1..] {
            let (a, b) = (top(&mut up, t[0]), top(&mut up, *i));
            up[a.max(b)] = a.min(b);
        }
    }
    let mut leaves: HashMap<usize, Vec<u32>> = HashMap::new();
    for (t, id) in all.chunks_exact(3).zip(ids.chunks_exact(3)) {
        leaves.entry(top(&mut up, id[0])).or_default().extend(t);
    }
    if leaves.len() < 64 || all.len() / 3 > leaves.len() * 24 {
        return Default::default();
    }
    // Which ones stay looks like chance and is always the same.
    let mut leaves: Vec<(u64, Vec<u32>)> = leaves.into_iter().map(|(k, l)| ((k as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29).wrapping_mul(0xbf58_476d_1ce4_e5b9), l)).collect();
    leaves.sort_unstable();
    let ball = |l: &[u32]| {
        let p = || l.iter().map(|i| Vec3::from(m.vertices[*i as usize].position));
        let c = p().sum::<Vec3>() / l.len() as f32;
        (c, p().map(|p| p.distance(c)).fold(0.0, f32::max))
    };
    let mut sizes: Vec<f32> = leaves.iter().map(|l| ball(&l.1).1).collect();
    sizes.sort_by(f32::total_cmp);
    let usual = sizes[sizes.len() / 2];
    let (mut levels, mut moved) = (vec![], vec![]);
    for k in 1..=5 {
        let keep = leaves.len() >> k;
        if keep < 16 {
            break;
        }
        let scale = ((1 << k) as f32).sqrt();
        let mut indices = vec![];
        for (_, l) in &leaves[..keep] {
            let (c, _) = ball(l);
            let mut new: HashMap<u32, u32> = HashMap::new();
            for i in l {
                indices.push(*new.entry(*i).or_insert_with(|| {
                    moved.push((*i, (c + (Vec3::from(m.vertices[*i as usize].position) - c) * scale).to_array()));
                    (m.vertices.len() + moved.len() - 1) as u32
                }));
            }
        }
        levels.push(Level { error: usual * (scale - 1.0), indices });
    }
    (levels, moved)
}

fn simplified(m: &Mesh, all: &[u32], shared: &[SimplifyVertex], kind: Kind) -> Vec<Level> {
    let mut out: Vec<Level> = vec![];
    // Only the vertices of this chunk.
    let mut new = vec![u32::MAX; m.vertices.len()];
    let mut old: Vec<u32> = vec![];
    let indices: Vec<u32> = all.iter().map(|i| {
        if new[*i as usize] == u32::MAX {
            new[*i as usize] = old.len() as u32;
            old.push(*i);
        }
        new[*i as usize]
    }).collect();
    let vertices: Vec<Vertex> = old.iter().map(|i| m.vertices[*i as usize]).collect();
    let locks: Vec<SimplifyVertex> = old.iter().map(|i| shared[*i as usize]).collect();
    let bytes = mote_model::bytemuck::cast_slice(&vertices);
    let Ok(positions) = VertexDataAdapter::new(bytes, size_of::<Vertex>(), 0) else { return out };
    // Shading and texture count too.
    let attributes: Vec<f32> = vertices.iter().flat_map(|v| { let [x, y, z] = v.normal; let c = v.color; [x, y, z, v.uv[0], v.uv[1], c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0] }).collect();
    let weights = [0.5, 0.5, 0.5, 0.2, 0.2, 0.4, 0.4, 0.4];
    let (lo, hi) = vertices.iter().map(|v| Vec3::from(v.position)).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
    let size = lo.distance(hi);
    let area = |l: &[u32]| l.chunks_exact(3).map(|t| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(vertices[i as usize].position));
        (b - a).cross(c - a).length()
    }).sum::<f32>();
    let whole = area(&indices);
    let mut target = all.len();
    while out.len() < 6 && target > 3 * 40 {
        target = target / 2 / 3 * 3;
        let last = out.last().map_or(all.len(), |l| l.indices.len());
        let good = |l: &[u32]| !l.is_empty() && (l.len() as f32) < last as f32 * STEP && area(l) >= whole * SURFACE;
        let mut error = 0.0;
        let mut find = |o: O| meshopt::simplify_with_attributes_and_locks(&indices, &positions, &attributes, &weights, 8 * size_of::<f32>(), &locks, target, size * 0.1, o | O::ErrorAbsolute | O::ErrorClamped, Some(&mut error));
        // Seams of the texture and hard edges stay as long as that is possible.
        let mut found = find(O::None);
        if !good(&found) && kind != Kind::Data {
            found = find(O::Permissive);
        }
        if !good(&found) {
            break;
        }
        // Later ones are never closer than those before.
        let error = error.max(out.last().map_or(0.0, |l| l.error));
        target = target.min(found.len());
        out.push(Level { error, indices: meshopt::optimize_vertex_cache(&found, vertices.len()).into_iter().map(|i| old[i as usize]).collect() });
    }
    out
}
