//! What `mote-import` worked out for a model file beforehand: simpler versions for far away, and
//! soft shade. Kept beside the project's own files; a model without it is simply drawn in full.

use crate::mesh::Mesh;
use mote_core::value::Reader;
use mote_core::AssetSource;

const MAGIC: &[u8; 8] = b"MOTEMX01";

/// A simpler version of a mesh, made of some of its vertices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Level {
    /// How far it is off at most, in units of the mesh.
    pub error: f32,
    pub indices: Vec<u32>,
}

/// A piece of a mesh that is drawn or left out by itself. Large things are cut into several, so that the
/// far end can be simple while the near end is not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chunk {
    /// Triangles of the mesh; empty when the chunk is all of it.
    pub indices: Vec<u32>,
    /// From fine to coarse.
    pub levels: Vec<Level>,
}

/// For one part of a mesh of the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub chunks: Vec<Chunk>,
    /// More vertices for the simpler versions: copies of these, at other places.
    pub moved: Vec<(u32, [f32; 3])>,
    /// How much of the light from all around reaches each vertex, 255 for all; empty when it was not worked out.
    pub shade: Vec<u8>,
}

/// Name of the file for a model.
pub fn file(model: &str) -> String {
    format!(".mote/models/{model}.extra")
}

/// `key` is [`crate::file_key`] of the model, `recipe` tells how the parts were made.
pub fn write(key: u64, recipe: u64, parts: &[Extra]) -> Vec<u8> {
    let mut o = vec![];
    for p in parts {
        o.extend((p.chunks.len() as u32).to_le_bytes());
        for c in &p.chunks {
            put(&c.indices, &mut o);
            o.extend((c.levels.len() as u32).to_le_bytes());
            for l in &c.levels {
                o.extend(l.error.to_le_bytes());
                put(&l.indices, &mut o);
            }
        }
        o.extend((p.moved.len() as u32).to_le_bytes());
        for (i, at) in &p.moved {
            o.extend(i.to_le_bytes());
            at.iter().for_each(|x| o.extend(x.to_le_bytes()));
        }
        o.extend((p.shade.len() as u32).to_le_bytes());
        o.extend(&p.shade);
    }
    let head = [key, recipe, o.len() as u64].map(u64::to_le_bytes).concat();
    [&MAGIC[..], &head, &(parts.len() as u32).to_le_bytes(), &miniz_oxide::deflate::compress_to_vec(&o, 6)].concat()
}

/// Neighbours in the list are neighbours in the mesh, so steps are small.
fn put(indices: &[u32], o: &mut Vec<u8>) {
    o.extend((indices.len() as u32).to_le_bytes());
    let mut last = 0;
    for i in indices {
        o.extend(i.wrapping_sub(last).to_le_bytes());
        last = *i;
    }
}
fn get(r: &mut Reader) -> Option<Vec<u32>> {
    let n = r.u32()? as usize;
    let mut last = 0u32;
    Some(r.take(n.checked_mul(4)?)?.chunks_exact(4).map(|b| {
        last = last.wrapping_add(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        last
    }).collect())
}

/// Key and recipe of a file.
pub fn made_from(data: &[u8]) -> Option<(u64, u64)> {
    let mut r = Reader::new(data);
    (r.take(8)? == MAGIC).then_some(())?;
    Some((r.u64()?, r.u64()?))
}

pub(crate) fn read(data: &[u8]) -> Option<Vec<Extra>> {
    made_from(data)?;
    let mut r = Reader::new(data.get(24..)?);
    let (len, count) = (r.u64()? as usize, r.u32()? as usize);
    let body = miniz_oxide::inflate::decompress_to_vec_with_limit(data.get(36..)?, len.min(1 << 31)).ok()?;
    let mut r = Reader::new(&body);
    let mut out = vec![];
    for _ in 0..count {
        let mut e = Extra::default();
        for _ in 0..r.u32()? {
            let mut c = Chunk { indices: get(&mut r)?, levels: vec![] };
            for _ in 0..r.u32()? {
                c.levels.push(Level { error: f32::from_bits(r.u32()?), indices: get(&mut r)? });
            }
            e.chunks.push(c);
        }
        for _ in 0..r.u32()? {
            let i = r.u32()?;
            e.moved.push((i, [f32::from_bits(r.u32()?), f32::from_bits(r.u32()?), f32::from_bits(r.u32()?)]));
        }
        let n = r.u32()? as usize;
        e.shade = r.take(n)?.to_vec();
        out.push(e);
    }
    Some(out)
}

/// The parts of a model file in the order of the file, if they were made from just this file.
pub(crate) fn find(src: &dyn AssetSource, path: &str, key: u64) -> Option<Vec<Extra>> {
    let data = src.read(&file(path))?;
    (made_from(&data)?.0 == key).then_some(())?;
    read(&data)
}

impl Extra {
    pub(crate) fn apply(self, m: &mut Mesh) {
        let n = m.vertices.len();
        if self.shade.len() == n {
            m.vertices.iter_mut().zip(self.shade).for_each(|(v, s)| v.shade[0] = s);
        }
        let all = n + self.moved.len();
        let fits = |i: &Vec<u32>| i.len() % 3 == 0 && i.iter().all(|i| (*i as usize) < all);
        // A mesh with morphs or a skin has more for each vertex.
        let plain = m.skin.is_empty() && m.morphs.is_empty() || self.moved.is_empty();
        if !plain || self.moved.iter().any(|v| v.0 as usize >= n) {
            return;
        }
        if self.chunks.iter().all(|c| fits(&c.indices) && c.levels.iter().all(|l| fits(&l.indices))) {
            for (i, position) in self.moved {
                m.vertices.push(crate::Vertex { position, ..m.vertices[i as usize] });
            }
            m.chunks = self.chunks;
        }
    }
}
