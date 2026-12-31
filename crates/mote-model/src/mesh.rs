//! Triangle meshes: the vertex format shared with the renderer, primitives, custom meshes, and
//! normals and tangents for data that lacks them. Front faces are counter-clockwise.

use glam::{Vec2, Vec3, Vec4};
use mote_core::anim::points3;
use mote_core::world::TriMesh;
use mote_core::{glam, Value};
use std::f32::consts::{PI, TAU};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// w is the handedness of the bitangent.
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    /// Linear tint, 0..255.
    pub color: [u8; 4],
    /// First: how much light from all around arrives, 255 for all. The rest is for project shaders: in low plants the
    /// height and the slope of the ground, see `plants.rs` of mote-land.
    pub shade: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkinVertex {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

/// Offsets added to the vertices by one morph target at weight 1.
#[derive(Clone, Debug, Default)]
pub struct Morph {
    /// The vertices it moves; `positions` and `normals` are theirs, in the same order.
    pub points: Vec<u32>,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
}

impl Morph {
    /// From offsets of all vertices, most of which stay where they are.
    pub fn new(positions: &[Vec3], normals: &[Vec3]) -> Morph {
        let points: Vec<u32> = (0..positions.len()).filter(|&i| positions[i] != Vec3::ZERO || normals[i] != Vec3::ZERO).map(|i| i as u32).collect();
        Morph { positions: points.iter().map(|&i| positions[i as usize]).collect(), normals: points.iter().map(|&i| normals[i as usize]).collect(), points }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// Unique per process, so a renderer can key its copy.
    pub id: u64,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Empty, or one per vertex.
    pub skin: Vec<SkinVertex>,
    pub morphs: Vec<Morph>,
    /// With simpler versions for far away; none when it is only drawn as it is.
    pub chunks: Vec<crate::Chunk>,
    pub min: Vec3,
    pub max: Vec3,
}

pub(crate) fn next_id() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn vertex(position: Vec3, normal: Vec3, uv: Vec2) -> Vertex {
    Vertex { position: position.into(), normal: normal.into(), tangent: [1.0, 0.0, 0.0, 1.0], uv: uv.into(), color: [255; 4], shade: [255; 4] }
}

impl Mesh {
    pub fn new(vertices: Vec<Vertex>, indices: Vec<u32>) -> Mesh {
        let mut m = Mesh { id: next_id(), vertices, indices, ..Default::default() };
        m.update_bounds();
        m
    }

    pub fn update_bounds(&mut self) {
        let mut it = self.vertices.iter().map(|v| Vec3::from(v.position));
        let first = it.next().unwrap_or_default();
        (self.min, self.max) = it.fold((first, first), |(a, b), p| (a.min(p), b.max(p)));
    }

    pub fn triangles(&self) -> TriMesh {
        TriMesh { positions: self.vertices.iter().map(|v| v.position.into()).collect(), indices: self.indices.clone() }
    }

    /// Indices of the simplest version.
    pub fn least(&self) -> usize {
        let of = |c: &crate::Chunk| c.levels.last().map_or(if c.indices.is_empty() { self.indices.len() } else { c.indices.len() }, |l| l.indices.len());
        if self.chunks.is_empty() { self.indices.len() } else { self.chunks.iter().map(of).sum() }
    }

    /// Smooth normals, weighted by triangle area.
    pub fn compute_normals(&mut self) {
        let mut n = vec![Vec3::ZERO; self.vertices.len()];
        for t in self.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(self.vertices[i as usize].position));
            let face = (b - a).cross(c - a);
            for i in t {
                n[*i as usize] += face;
            }
        }
        for (v, n) in self.vertices.iter_mut().zip(n) {
            v.normal = n.normalize_or(Vec3::Y).into();
        }
    }

    /// Give every triangle its own vertices, so `compute_normals` makes flat faces.
    pub fn unweld(&mut self) {
        self.vertices = self.indices.iter().map(|i| self.vertices[*i as usize]).collect();
        self.indices = (0..self.vertices.len() as u32).collect();
    }

    /// Tangents for normal maps, from positions and uvs.
    pub fn compute_tangents(&mut self) {
        let mut acc = vec![(Vec3::ZERO, Vec3::ZERO); self.vertices.len()];
        for t in self.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| &self.vertices[i as usize]);
            let (e1, e2) = (Vec3::from(b.position) - Vec3::from(a.position), Vec3::from(c.position) - Vec3::from(a.position));
            let (d1, d2) = (Vec2::from(b.uv) - Vec2::from(a.uv), Vec2::from(c.uv) - Vec2::from(a.uv));
            let det = d1.perp_dot(d2);
            if det.abs() < 1e-12 {
                continue;
            }
            // Dividing by |det| would let tiny uv areas dominate; its sign is all that is needed.
            let s = det.signum();
            let (tan, bit) = ((e1 * d2.y - e2 * d1.y) * s, (e2 * d1.x - e1 * d2.x) * s);
            for i in t {
                acc[*i as usize].0 += tan;
                acc[*i as usize].1 += bit;
            }
        }
        for (v, (t, b)) in self.vertices.iter_mut().zip(acc) {
            let n = Vec3::from(v.normal);
            let t = (t - n * n.dot(t)).normalize_or(n.any_orthonormal_vector());
            // v runs down in images, so the map's green axis is -bitangent of increasing v.
            let w = if n.cross(t).dot(b) < 0.0 { 1.0 } else { -1.0 };
            v.tangent = [t.x, t.y, t.z, w];
        }
    }

    /// Mesh of a checked `mesh` resource.
    pub fn from_value(v: &Value) -> Result<Mesh, String> {
        let pos = points3(v.field("positions"));
        let normals = points3(v.field("normals"));
        let uvs = points3(v.field("uvs"));
        let colors = v.field("colors").as_list();
        let shades = v.field("shades").as_list();
        for (name, n) in [("normals", normals.len()), ("uvs", uvs.len()), ("colors", colors.len()), ("shades", shades.len())] {
            if n != 0 && n != pos.len() {
                return Err(format!("custom mesh: {n} {name} for {} positions; give one each or none", pos.len()));
            }
        }
        let vertices = pos
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut x = vertex(*p, normals.get(i).copied().unwrap_or(Vec3::Y).normalize_or(Vec3::Y), uvs.get(i).copied().unwrap_or_default().truncate());
                if let Some(c) = colors.get(i) {
                    let c = c.clone().coerce(mote_core::Ty::Color).map_err(|e| format!("custom mesh: colors[{i}]: {e}"))?;
                    x.color = crate::to_linear(c.as_vec4()).to_array().map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
                if let Some(s) = shades.get(i) {
                    let s = s.clone().coerce(mote_core::Ty::Vec4).map_err(|e| format!("custom mesh: shades[{i}]: {e}"))?;
                    x.shade = s.as_vec4().to_array().map(|s| (s.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
                Ok(x)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut indices: Vec<u32> = v.field("indices").as_list().iter().map(|i| i.as_i64().clamp(0, u32::MAX as i64) as u32).collect();
        if indices.is_empty() {
            indices = (0..pos.len() as u32).collect();
        }
        if !indices.len().is_multiple_of(3) {
            return Err(format!("custom mesh: {} indices; triangles need a multiple of 3", indices.len()));
        }
        if let Some(i) = indices.iter().find(|i| **i as usize >= pos.len()) {
            return Err(format!("custom mesh: index {i} but there are {} positions", pos.len()));
        }
        let mut levels = vec![];
        for l in v.field("far").as_list().iter() {
            let (count, off) = (l.field("count").as_i64(), l.field("off").as_f32());
            let own: Vec<u32> = l.field("indices").as_list().iter().map(|i| i.as_i64().clamp(0, u32::MAX as i64) as u32).collect();
            if !own.is_empty() {
                if own.len() % 3 != 0 || own.iter().any(|i| *i as usize >= pos.len()) || !(off > 0.0) {
                    return Err(format!("custom mesh: `far` needs `indices` below {}, a multiple of 3 of them, and `off` in metres above 0", pos.len()));
                }
                levels.push(crate::Level { error: off, indices: own });
                continue;
            }
            if count < 3 || count % 3 != 0 || count as usize > indices.len() || !(off > 0.0) {
                return Err(format!("custom mesh: `far` needs a `count` of indices from 3 to {}, a multiple of 3, and `off` in metres above 0, not {count} and {off}", indices.len()));
            }
            levels.push(crate::Level { error: off, indices: indices[..count as usize].to_vec() });
        }
        let mut m = Mesh::new(vertices, indices);
        if !levels.is_empty() {
            m.chunks = vec![crate::Chunk { indices: vec![], levels }];
        }
        if normals.is_empty() {
            m.compute_normals();
        }
        m.compute_tangents();
        Ok(m)
    }
}

/// A primitive of `MeshInstance3D`, centered on the origin. Unknown kinds give an empty mesh.
pub fn primitive(kind: &str, size: Vec3, segments: u32) -> Mesh {
    let seg = segments.clamp(3, 256);
    let half = (size / 2.0).abs().max(Vec3::splat(1e-5));
    let mut m = match kind {
        "box" => {
            let mut b = Mesh::default();
            for (n, u) in [(Vec3::X, Vec3::NEG_Z), (Vec3::NEG_X, Vec3::Z), (Vec3::Y, Vec3::X), (Vec3::NEG_Y, Vec3::X), (Vec3::Z, Vec3::X), (Vec3::NEG_Z, Vec3::NEG_X)] {
                quad(&mut b, n * half, u * half, n.cross(u) * half, n);
            }
            b
        }
        "plane" | "quad" => {
            let (n, u) = if kind == "plane" { (Vec3::Y, Vec3::X) } else { (Vec3::Z, Vec3::X) };
            let mut b = Mesh::default();
            quad(&mut b, Vec3::ZERO, u * half, n.cross(u) * half, n);
            b
        }
        "sphere" => {
            let rings = (seg / 2).max(2);
            let p: Vec<_> = (0..=rings).map(|i| { let (s, c) = (PI * i as f32 / rings as f32).sin_cos(); (s, c, s / half.x, c / half.y, i as f32 / rings as f32) }).collect();
            lathe(&p, seg, half)
        }
        "cylinder" => lathe(&[(0.0, 1.0, 0.0, 1.0, CAP), (1.0, 1.0, 0.0, 1.0, CAP), (1.0, 1.0, 1.0, 0.0, 0.0), (1.0, -1.0, 1.0, 0.0, 1.0), (1.0, -1.0, 0.0, -1.0, CAP), (0.0, -1.0, 0.0, -1.0, CAP)], seg, half),
        "cone" => lathe(&[(0.0, 1.0, half.y * 2.0, half.x, 0.0), (1.0, -1.0, half.y * 2.0, half.x, 1.0), (1.0, -1.0, 0.0, -1.0, CAP), (0.0, -1.0, 0.0, -1.0, CAP)], seg, half),
        "capsule" => {
            // Round caps of radius r (in units of half height) on a straight part.
            let r = (half.x.min(half.y)) / half.y;
            let rings = (seg / 4).max(2);
            let mut p = Vec::new();
            for (sign, from) in [(1.0, 0.0), (-1.0, PI / 2.0)] {
                for i in 0..=rings {
                    let (s, c) = (from + PI / 2.0 * i as f32 / rings as f32).sin_cos();
                    let y = sign * (1.0 - r) + c * r;
                    p.push((s, y, s, c, (1.0 - y) / 2.0));
                }
            }
            lathe(&p, seg, half)
        }
        "torus" => {
            // size.y is the thickness of the tube, size.x and size.z the outer diameters.
            let tube = half.y.min(half.x * 0.999);
            let ring = half.x - tube;
            let sides = (seg / 2).max(3);
            let p: Vec<_> = (0..=sides).map(|i| { let (s, c) = (TAU * i as f32 / sides as f32).sin_cos(); ((ring - c * tube) / half.x, s * tube / half.y, -c, s, i as f32 / sides as f32) }).collect();
            lathe(&p, seg, half)
        }
        "prism" => {
            let mut b = Mesh::default();
            let (l, r, t) = (Vec3::new(-half.x, -half.y, 0.0), Vec3::new(half.x, -half.y, 0.0), Vec3::new(0.0, half.y, 0.0));
            let z = Vec3::Z * half.z;
            for (s, tri) in [(1.0, [l, r, t]), (-1.0, [r, l, t])] {
                let first = b.vertices.len() as u32;
                b.vertices.extend(tri.iter().zip([Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(0.5, 0.0)]).map(|(p, uv)| vertex(*p + z * s, Vec3::Z * s, uv)));
                b.indices.extend([first, first + 1, first + 2]);
            }
            let slope = Vec3::new(2.0 * half.y, half.x, 0.0).normalize();
            quad(&mut b, (r + t) / 2.0, -z, (t - r) / 2.0, slope);
            quad(&mut b, (l + t) / 2.0, z, (t - l) / 2.0, slope * Vec3::new(-1.0, 1.0, 1.0));
            quad(&mut b, Vec3::NEG_Y * half.y, Vec3::X * half.x, z, Vec3::NEG_Y);
            b
        }
        _ => Mesh::default(),
    };
    m.id = next_id();
    m.update_bounds();
    m.compute_tangents();
    m
}

/// Four vertices around `center`; `u` points right and `v` up, seen from the front.
fn quad(m: &mut Mesh, center: Vec3, u: Vec3, v: Vec3, normal: Vec3) {
    let i = m.vertices.len() as u32;
    for (x, y) in [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)] {
        m.vertices.push(vertex(center + u * x + v * y, normal, Vec2::new(x + 1.0, 1.0 - y) / 2.0));
    }
    m.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
}

/// Marks a profile point on a flat cap, which gets its uv from above.
const CAP: f32 = -1.0;

/// Turn a profile of (radius, y, normal radius, normal y, v), listed from top to bottom on the
/// outside, around the y axis. Radius and y are factors of `scale`; normals are in real units.
fn lathe(profile: &[(f32, f32, f32, f32, f32)], seg: u32, scale: Vec3) -> Mesh {
    let mut m = Mesh::default();
    for (r, y, nr, ny, v) in profile {
        for j in 0..=seg {
            let u = j as f32 / seg as f32;
            let (s, c) = if j == seg { (0.0, 1.0) } else { (TAU * u).sin_cos() };
            let uv = if *v == CAP { Vec2::new(0.5 + r * s / 2.0, 0.5 + r * c / 2.0 * ny) } else { Vec2::new(u, *v) };
            m.vertices.push(vertex(Vec3::new(r * s, *y, r * c) * scale, Vec3::new(nr * s, *ny, nr * c * scale.x / scale.z).normalize_or(Vec3::Y), uv));
        }
    }
    let row = seg + 1;
    for i in 0..profile.len() as u32 - 1 {
        let (a, b) = (profile[i as usize], profile[i as usize + 1]);
        if (a.0, a.1) == (b.0, b.1) {
            continue;
        }
        for j in 0..seg {
            let (tl, bl) = (i * row + j, (i + 1) * row + j);
            if b.0 > 1e-6 {
                m.indices.extend([tl, bl, bl + 1]);
            }
            if a.0 > 1e-6 {
                m.indices.extend([tl, bl + 1, tl + 1]);
            }
        }
    }
    m
}

/// Where a placement of a `MultiMeshInstance3D` is: `[x, y, z]`, `[x, y, z, turn, scale]` or `[x, y, z, turn, scale, rise_x, rise_z]`.
pub fn instance_transform(v: &Value) -> glam::Mat4 {
    if let Value::Vec3(p) = v {
        return glam::Mat4::from_translation(*p);
    }
    let f = |i: usize, d: f32| v.as_list().get(i).map_or(d, Value::as_f32);
    // On ground that rises it leans as the ground does.
    let lean = match (f(5, 0.0), f(6, 0.0)) {
        (0.0, 0.0) => glam::Quat::IDENTITY,
        (x, z) => glam::Quat::from_rotation_arc(Vec3::Y, Vec3::new(-x, 1.0, -z).normalize()),
    };
    mote_core::value::trs(Vec3::new(f(0, 0.0), f(1, 0.0), f(2, 0.0)), lean * glam::Quat::from_rotation_y(f(3, 0.0).to_radians()), Vec3::splat(f(4, 1.0)))
}

pub fn color_or_white(v: Option<&Value>) -> Vec4 {
    v.and_then(|v| v.clone().coerce(mote_core::Ty::Color).ok()).map_or(Vec4::ONE, |c| c.as_vec4())
}
