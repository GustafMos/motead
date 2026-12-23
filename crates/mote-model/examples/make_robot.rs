//! Writes `assets/robot.glb`: a small skinned, animated character made of primitives, facing -z.
//! It is our own work, so tests and sample projects may use it freely.
//! Run: `cargo run -p mote-model --example make_robot`

use mote_core::glam::{EulerRot, Mat4, Quat, Vec3};
use mote_model::{primitive, Vertex};
use serde_json::{json, Value as Json};
use std::f32::consts::TAU;

/// Name, parent, position in the model.
const JOINTS: &[(&str, usize, [f32; 3])] = &[
    ("Hips", 99, [0.0, 0.86, 0.0]),
    ("Spine", 0, [0.0, 1.0, 0.0]),
    ("Head", 1, [0.0, 1.42, 0.0]),
    ("ArmL", 1, [-0.3, 1.32, 0.0]),
    ("ForearmL", 3, [-0.33, 1.05, 0.0]),
    ("ArmR", 1, [0.3, 1.32, 0.0]),
    ("ForearmR", 5, [0.33, 1.05, 0.0]),
    ("LegL", 0, [-0.13, 0.82, 0.0]),
    ("ShinL", 7, [-0.13, 0.46, 0.0]),
    ("FootL", 8, [-0.13, 0.1, 0.0]),
    ("LegR", 0, [0.13, 0.82, 0.0]),
    ("ShinR", 10, [0.13, 0.46, 0.0]),
    ("FootR", 11, [0.13, 0.1, 0.0]),
];

struct Out {
    bin: Vec<u8>,
    views: Vec<Json>,
    accessors: Vec<Json>,
}
impl Out {
    fn put(&mut self, data: &[u8], count: usize, component: u32, ty: &str, bounds: Option<(Vec<f32>, Vec<f32>)>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.views.push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": data.len()}));
        self.bin.extend(data);
        let mut a = json!({"bufferView": self.views.len() - 1, "componentType": component, "count": count, "type": ty});
        if let Some((lo, hi)) = bounds {
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    fn floats<const N: usize>(&mut self, v: &[[f32; N]], ty: &str, bounds: bool) -> usize {
        let b = bounds.then(|| ((0..N).map(|i| v.iter().map(|x| x[i]).fold(f32::MAX, f32::min)).collect(), (0..N).map(|i| v.iter().map(|x| x[i]).fold(f32::MIN, f32::max)).collect()));
        self.put(mote_model::bytemuck::cast_slice(v.as_flattened()), v.len(), 5126, ty, b)
    }
}

#[derive(Default)]
struct Geo {
    v: Vec<Vertex>,
    i: Vec<u16>,
    joint: Vec<[u16; 4]>,
}
impl Geo {
    fn add(&mut self, joint: u16, kind: &str, size: [f32; 3], at: [f32; 3], turn: Quat) {
        let m = primitive(kind, size.into(), 16);
        let base = self.v.len() as u16;
        for v in &m.vertices {
            self.v.push(Vertex { position: (turn * Vec3::from(v.position) + Vec3::from(at)).into(), normal: (turn * Vec3::from(v.normal)).into(), ..*v });
            self.joint.push([joint, 0, 0, 0]);
        }
        self.i.extend(m.indices.iter().map(|i| *i as u16 + base));
    }
    fn primitive(&self, o: &mut Out, material: usize) -> Json {
        let col = |f: fn(&Vertex) -> [f32; 3]| self.v.iter().map(f).collect::<Vec<_>>();
        let i = o.put(mote_model::bytemuck::cast_slice(&self.i), self.i.len(), 5123, "SCALAR", None);
        json!({"material": material, "indices": i, "attributes": {
            "POSITION": o.floats(&col(|v| v.position), "VEC3", true), "NORMAL": o.floats(&col(|v| v.normal), "VEC3", false),
            "TEXCOORD_0": o.floats(&self.v.iter().map(|v| v.uv).collect::<Vec<_>>(), "VEC2", false),
            "JOINTS_0": o.put(mote_model::bytemuck::cast_slice(&self.joint), self.v.len(), 5123, "VEC4", None),
            "WEIGHTS_0": o.floats(&vec![[1.0f32, 0.0, 0.0, 0.0]; self.v.len()], "VEC4", false)}})
    }
}

/// Euler degrees (x, y, z) of a joint, and its lift for the hips, at a phase 0..1.
type Motion = fn(&str, f32) -> ([f32; 3], f32);

fn gait(j: &str, t: f32, swing: f32, knee: f32, arm: f32, elbow: f32, lean: f32, bob: f32) -> ([f32; 3], f32) {
    let s = |p: f32| (TAU * (t + p)).sin();
    // Positive x turns a hanging limb forward (towards -z is negative y-down, so the sign flips).
    let leg = |p: f32| -swing * s(p) * -1.0;
    let bend = |p: f32| -knee * (0.15 + 0.85 * (TAU * (t + p)).cos().max(0.0));
    match j {
        "Hips" => ([-lean, 0.0, 0.0], bob * ((2.0 * TAU * t).cos() - 1.0) / 2.0),
        "Spine" => ([0.0, 6.0 * s(0.0), 0.0], 0.0),
        "Head" => ([lean * 0.7, -6.0 * s(0.0), 0.0], 0.0),
        "LegL" => ([leg(0.0), 0.0, 0.0], 0.0),
        "LegR" => ([leg(0.5), 0.0, 0.0], 0.0),
        "ShinL" => ([bend(0.0), 0.0, 0.0], 0.0),
        "ShinR" => ([bend(0.5), 0.0, 0.0], 0.0),
        "ArmL" => ([arm * s(0.5), 0.0, -6.0], 0.0),
        "ArmR" => ([arm * s(0.0), 0.0, 6.0], 0.0),
        "ForearmL" | "ForearmR" => ([elbow, 0.0, 0.0], 0.0),
        _ => ([0.0; 3], 0.0),
    }
}

const ANIMATIONS: &[(&str, f32, Motion)] = &[
    ("idle", 2.0, |j, t| {
        let s = (TAU * t).sin();
        match j {
            "Hips" => ([0.0; 3], -0.01 + 0.01 * s),
            "Head" => ([2.0 * s, 6.0 * (TAU * t).cos(), 0.0], 0.0),
            "ArmL" => ([2.0 * s, 0.0, -7.0 - 2.0 * s], 0.0),
            "ArmR" => ([2.0 * s, 0.0, 7.0 + 2.0 * s], 0.0),
            "ForearmL" | "ForearmR" => ([12.0, 0.0, 0.0], 0.0),
            _ => ([0.0; 3], 0.0),
        }
    }),
    ("walk", 1.0, |j, t| gait(j, t, 28.0, 45.0, 24.0, 18.0, 3.0, 0.03)),
    ("run", 0.6, |j, t| gait(j, t, 46.0, 95.0, 50.0, 85.0, 12.0, 0.07)),
    ("jump", 0.8, |j, t| {
        let up = (TAU / 2.0 * t).sin();
        match j {
            "Hips" => ([0.0; 3], 0.45 * up),
            "LegL" => ([50.0 * up, 0.0, 0.0], 0.0),
            "ShinL" => ([-80.0 * up, 0.0, 0.0], 0.0),
            "LegR" => ([15.0 * up, 0.0, 0.0], 0.0),
            "ShinR" => ([-40.0 * up, 0.0, 0.0], 0.0),
            "ArmL" => ([60.0 * up, 0.0, -8.0 - 30.0 * up], 0.0),
            "ArmR" => ([60.0 * up, 0.0, 8.0 + 30.0 * up], 0.0),
            _ => ([0.0; 3], 0.0),
        }
    }),
    ("wave", 1.2, |j, t| match j {
        "ArmR" => ([0.0, 0.0, 150.0], 0.0),
        "ForearmR" => ([0.0, 0.0, 25.0 * (2.0 * TAU * t).sin()], 0.0),
        "ArmL" => ([0.0, 0.0, -7.0], 0.0),
        _ => ([0.0; 3], 0.0),
    }),
];

fn main() {
    let mut o = Out { bin: vec![], views: vec![], accessors: vec![] };
    let q = Quat::IDENTITY;
    let (mut body, mut dark, mut visor) = (Geo::default(), Geo::default(), Geo::default());
    dark.add(0, "capsule", [0.3, 0.3, 0.24], [0.0, 0.88, 0.0], Quat::from_rotation_z(TAU / 4.0));
    body.add(1, "capsule", [0.46, 0.56, 0.34], [0.0, 1.17, 0.0], q);
    dark.add(1, "cylinder", [0.16, 0.1, 0.16], [0.0, 1.44, 0.0], q);
    body.add(2, "sphere", [0.44, 0.4, 0.42], [0.0, 1.64, 0.0], q);
    dark.add(2, "cylinder", [0.03, 0.16, 0.03], [0.0, 1.88, 0.0], q);
    visor.add(2, "sphere", [0.06, 0.06, 0.06], [0.0, 1.97, 0.0], q);
    for (side, x) in [(0, -1.0f32), (1, 1.0)] {
        let j = |base: u16| base + side * 2;
        let leg = |base: u16| base + side * 3;
        dark.add(2, "cylinder", [0.12, 0.05, 0.12], [0.22 * x, 1.64, 0.0], Quat::from_rotation_z(TAU / 4.0));
        dark.add(j(3), "sphere", [0.17, 0.17, 0.17], [0.3 * x, 1.32, 0.0], q);
        dark.add(j(3), "capsule", [0.1, 0.32, 0.1], [0.32 * x, 1.18, 0.0], q);
        body.add(j(4), "capsule", [0.14, 0.34, 0.14], [0.33 * x, 0.92, 0.0], q);
        dark.add(j(4), "sphere", [0.13, 0.13, 0.13], [0.33 * x, 0.74, 0.0], q);
        dark.add(leg(7), "capsule", [0.13, 0.44, 0.13], [0.13 * x, 0.66, 0.0], q);
        body.add(leg(8), "capsule", [0.17, 0.42, 0.17], [0.13 * x, 0.29, 0.0], q);
        dark.add(leg(9), "box", [0.16, 0.09, 0.28], [0.13 * x, 0.045, -0.04], q);
        visor.add(2, "sphere", [0.09, 0.12, 0.05], [0.09 * x, 1.66, -0.195], q);
    }
    let mut prims = vec![body.primitive(&mut o, 0), dark.primitive(&mut o, 1), visor.primitive(&mut o, 2)];
    // Morph target "blink" flattens the eyes. Every primitive of a mesh needs the same targets.
    for (p, g) in prims.iter_mut().zip([&body, &dark, &visor]) {
        let d: Vec<[f32; 3]> = g.v.iter().map(|v| if v.position[1] < 1.8 && std::ptr::eq(g, &visor) { [0.0, (1.66 - v.position[1]) * 0.9, 0.0] } else { [0.0; 3] }).collect();
        p["targets"] = json!([{"POSITION": o.floats(&d, "VEC3", true)}]);
    }

    let inverse: Vec<[f32; 16]> = JOINTS.iter().map(|j| Mat4::from_translation(-Vec3::from(j.2)).to_cols_array()).collect();
    let inverse = o.floats(&inverse, "MAT4", false);
    let local = |i: usize| Vec3::from(JOINTS[i].2) - JOINTS.get(JOINTS[i].1).map_or(Vec3::ZERO, |p| Vec3::from(p.2));
    let mut nodes: Vec<Json> = (0..JOINTS.len())
        .map(|i| {
            let children: Vec<usize> = (0..JOINTS.len()).filter(|c| JOINTS[*c].1 == i).collect();
            let mut n = json!({"name": JOINTS[i].0, "translation": local(i).to_array()});
            if !children.is_empty() {
                n["children"] = json!(children);
            }
            n
        })
        .collect();
    nodes.push(json!({"name": "Body", "mesh": 0, "skin": 0}));
    nodes.push(json!({"name": "Robot", "children": [0, JOINTS.len()]}));

    let mut animations = Vec::new();
    for (name, length, motion) in ANIMATIONS {
        const KEYS: usize = 17;
        let times: Vec<[f32; 1]> = (0..KEYS).map(|k| [length * k as f32 / (KEYS - 1) as f32]).collect();
        let input = o.floats(&times, "SCALAR", true);
        let (mut samplers, mut channels) = (Vec::new(), Vec::new());
        let mut track = |output: usize, node: usize, path: &str| {
            channels.push(json!({"sampler": samplers.len(), "target": {"node": node, "path": path}}));
            samplers.push(json!({"input": input, "output": output}));
        };
        let phases = || (0..KEYS).map(|k| k as f32 / (KEYS - 1) as f32);
        for (i, j) in JOINTS.iter().enumerate() {
            let rot: Vec<[f32; 4]> = phases().map(|t| { let e = motion(j.0, t).0.map(f32::to_radians); Quat::from_euler(EulerRot::YXZ, e[1], e[0], e[2]).to_array() }).collect();
            track(o.floats(&rot, "VEC4", false), i, "rotation");
        }
        let hips: Vec<[f32; 3]> = phases().map(|t| (local(0) + Vec3::Y * motion("Hips", t).1).to_array()).collect();
        track(o.floats(&hips, "VEC3", false), 0, "translation");
        if *name == "idle" {
            let blink: Vec<[f32; 1]> = (0..KEYS).map(|k| [if k == 12 { 1.0 } else { 0.0 }]).collect();
            track(o.floats(&blink, "SCALAR", false), JOINTS.len(), "weights");
        }
        animations.push(json!({"name": name, "samplers": samplers, "channels": channels}));
    }

    let mat = |name: &str, c: [f32; 3], metallic: f32, rough: f32, glow: f32| json!({"name": name, "pbrMetallicRoughness": {"baseColorFactor": [c[0], c[1], c[2], 1.0], "metallicFactor": metallic, "roughnessFactor": rough}, "emissiveFactor": c.map(|x| x * glow)});
    let doc = json!({
        "asset": {"version": "2.0", "generator": "mote make_robot"},
        "scene": 0, "scenes": [{"nodes": [JOINTS.len() + 1]}], "nodes": nodes,
        "meshes": [{"name": "Robot", "primitives": prims, "weights": [0.0], "extras": {"targetNames": ["blink"]}}],
        "skins": [{"joints": (0..JOINTS.len()).collect::<Vec<_>>(), "inverseBindMatrices": inverse, "skeleton": 0}],
        "materials": [mat("Shell", [0.9, 0.33, 0.06], 0.0, 0.35, 0.0), mat("Joints", [0.06, 0.065, 0.08], 0.6, 0.45, 0.0), mat("Glow", [0.3, 0.95, 1.0], 0.0, 0.4, 1.0)],
        "animations": animations, "accessors": o.accessors, "bufferViews": o.views, "buffers": [{"byteLength": o.bin.len()}],
    });
    let mut text = doc.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    o.bin.resize(o.bin.len().next_multiple_of(4), 0);
    let mut glb = Vec::new();
    let total = 12 + 8 + text.len() + 8 + o.bin.len();
    for x in [0x46546C67, 2, total as u32, text.len() as u32, 0x4E4F534A] {
        glb.extend(x.to_le_bytes());
    }
    glb.extend(text);
    glb.extend((o.bin.len() as u32).to_le_bytes());
    glb.extend(0x004E4942u32.to_le_bytes());
    glb.extend(o.bin);
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/robot.glb");
    std::fs::write(path, &glb).unwrap();
    println!("{path}: {} KiB", glb.len() / 1024);
}
