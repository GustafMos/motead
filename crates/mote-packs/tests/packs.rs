//! Skeletons of three kinds are made here, because packs from stores may not be put into the repository.

use mote_core::glam::{EulerRot, Mat4, Mat3, Quat, Vec3};
use mote_core::AssetSource;
use mote_model::human::BONES;
use mote_model::moves::Move;
use mote_model::Model;
use mote_packs::{import, slug, sync};
use mote_runtime::assets::DirAssets;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Godot's name, parent, place in a T-pose that looks along +z.
const BODY: &[(&str, usize, [f32; 3])] = &[
    ("Hips", 0, [0.0, 1.0, 0.0]),
    ("Spine", 0, [0.0, 1.15, 0.0]),
    ("UpperChest", 1, [0.0, 1.35, 0.0]),
    ("Neck", 2, [0.0, 1.55, 0.0]),
    ("Head", 3, [0.0, 1.65, 0.0]),
    ("LeftUpperArm", 2, [0.2, 1.5, 0.0]),
    ("LeftLowerArm", 5, [0.45, 1.5, 0.0]),
    ("LeftHand", 6, [0.7, 1.5, 0.0]),
    ("RightUpperArm", 2, [-0.2, 1.5, 0.0]),
    ("RightLowerArm", 8, [-0.45, 1.5, 0.0]),
    ("RightHand", 9, [-0.7, 1.5, 0.0]),
    ("LeftUpperLeg", 0, [0.1, 0.95, 0.0]),
    ("LeftLowerLeg", 11, [0.1, 0.5, 0.0]),
    ("LeftFoot", 12, [0.1, 0.1, 0.0]),
    ("RightUpperLeg", 0, [-0.1, 0.95, 0.0]),
    ("RightLowerLeg", 14, [-0.1, 0.5, 0.0]),
    ("RightFoot", 15, [-0.1, 0.1, 0.0]),
];
const MIXAMO: [&str; 17] = ["mixamorig:Hips", "mixamorig:Spine", "mixamorig:Spine1", "mixamorig:Neck", "mixamorig:Head", "mixamorig:LeftArm", "mixamorig:LeftForeArm", "mixamorig:LeftHand", "mixamorig:RightArm", "mixamorig:RightForeArm", "mixamorig:RightHand", "mixamorig:LeftUpLeg", "mixamorig:LeftLeg", "mixamorig:LeftFoot", "mixamorig:RightUpLeg", "mixamorig:RightLeg", "mixamorig:RightFoot"];
const UNREAL: [&str; 17] = ["pelvis", "spine_01", "spine_02", "neck_01", "head", "upperarm_l", "lowerarm_l", "hand_l", "upperarm_r", "lowerarm_r", "hand_r", "thigh_l", "calf_l", "foot_l", "thigh_r", "calf_r", "foot_r"];
const BLENDER: [&str; 17] = ["DEF-hips", "DEF-spine.001", "DEF-spine.003", "DEF-neck", "DEF-head", "DEF-upper_arm.L", "DEF-forearm.L", "DEF-hand.L", "DEF-upper_arm.R", "DEF-forearm.R", "DEF-hand.R", "DEF-thigh.L", "DEF-shin.L", "DEF-foot.L", "DEF-thigh.R", "DEF-shin.R", "DEF-foot.R"];

struct Rig {
    names: [&'static str; 17],
    /// Degrees that the arms hang down at rest.
    hang: f32,
    /// Bones have their own axes.
    twisted: bool,
    turned: f32,
    size: f32,
    /// As old packs by Quaternius: feet are targets beside the body and come first, and the legs do not hang on the hips.
    loose: bool,
}

/// Local places and rotations of every bone, for the rest and for each key.
struct Baked {
    rest: Vec<(Vec3, Quat)>,
    keys: Vec<Vec<(Vec3, Quat)>>,
}

impl Rig {
    fn new(names: [&'static str; 17]) -> Rig {
        Rig { names, hang: 0.0, twisted: false, turned: 0.0, size: 1.0, loose: false }
    }
    fn at(&self, i: usize) -> Vec3 {
        Vec3::from(BODY[i].2)
    }
    /// The move: within a second the left arm goes up, the right shin back, and the hips sink by a tenth.
    fn turns(&self, k: f32) -> Vec<Quat> {
        let mut out = vec![Quat::IDENTITY; 17];
        out[5..8].fill(Quat::from_rotation_z(90f32.to_radians() * k));
        out[15..17].fill(Quat::from_rotation_x(80f32.to_radians() * k));
        out
    }
    fn locals(&self, turn: &[Quat], sink: f32) -> Vec<(Vec3, Quat)> {
        let face = Quat::from_rotation_y(self.turned.to_radians());
        let axes = |i: usize| if self.twisted { Quat::from_euler(EulerRot::YXZ, i as f32, i as f32 * 0.7, 1.0) } else { Quat::IDENTITY };
        let mut global: Vec<(Vec3, Quat)> = vec![];
        for i in 0..17 {
            let parent = BODY[i].1;
            let place = if i == 0 { (self.at(0) - Vec3::Y * sink) * self.size } else { global[parent].0 + turn[parent] * (self.at(i) - self.at(parent)) * self.size };
            global.push((place, turn[i]));
        }
        let whole: Vec<(Vec3, Quat)> = global.iter().enumerate().map(|(i, (p, q))| (face * *p, face * *q * axes(i))).collect();
        (0..17).map(|i| if i == 0 { whole[0] } else { let (p, q) = whole[BODY[i].1]; (q.conjugate() * (whole[i].0 - p), (q.conjugate() * whole[i].1).normalize()) }).collect()
    }
    fn bake(&self) -> Baked {
        let mut rest = vec![Quat::IDENTITY; 17];
        rest[5..8].fill(Quat::from_rotation_z(-self.hang.to_radians()));
        rest[8..11].fill(Quat::from_rotation_z(self.hang.to_radians()));
        Baked { rest: self.locals(&rest, 0.0), keys: (0..=10).map(|k| self.locals(&self.turns(k as f32 / 10.0), k as f32 / 100.0)).collect() }
    }
    /// Text of a .gltf file, with the move under this name.
    fn gltf(&self, clip: Option<&str>) -> String {
        let b = self.bake();
        let children = |i: usize| (1..17).filter(|c| BODY[*c].1 == i).collect::<Vec<_>>();
        let mut nodes: Vec<serde_json::Value> = (0..17).map(|i| {
            let mut n = serde_json::json!({"name": self.names[i], "translation": b.rest[i].0.to_array(), "rotation": b.rest[i].1.to_array()});
            if !children(i).is_empty() {
                n["children"] = children(i).into();
            }
            n
        }).collect();
        let mut roots = vec![0];
        if self.loose {
            for foot in [13, 16] {
                let shin = foot - 1;
                nodes[shin].as_object_mut().unwrap().remove("children");
                let chain = [0, foot - 2, shin, foot].iter().fold((Vec3::ZERO, Quat::IDENTITY), |(p, q), i| (p + q * b.rest[*i].0, q * b.rest[*i].1));
                nodes[foot]["translation"] = chain.0.to_array().to_vec().into();
                nodes[foot]["rotation"] = chain.1.to_array().to_vec().into();
            }
            roots = vec![16, 0, 13];
            nodes[0]["name"] = "Body".into();
            nodes[0]["children"] = vec![11, 14, 17].into();
            nodes.push(serde_json::json!({"name": self.names[0], "children": [1]}));
        }
        let mut data: Vec<f32> = (0..=10).map(|k| k as f32 / 10.0).collect();
        let (mut accessors, mut views) = (vec![serde_json::json!({"bufferView": 0, "componentType": 5126, "count": 11, "type": "SCALAR", "min": [0.0], "max": [1.0]})], vec![serde_json::json!({"buffer": 0, "byteOffset": 0, "byteLength": 44})]);
        let (mut channels, mut samplers) = (vec![], vec![]);
        for i in 0..17 {
            for path in ["translation", "rotation"] {
                let from = data.len() * 4;
                b.keys.iter().for_each(|k| if path == "rotation" { data.extend(k[i].1.to_array()) } else { data.extend(k[i].0.to_array()) });
                views.push(serde_json::json!({"buffer": 0, "byteOffset": from, "byteLength": data.len() * 4 - from}));
                accessors.push(serde_json::json!({"bufferView": views.len() - 1, "componentType": 5126, "count": 11, "type": if path == "rotation" { "VEC4" } else { "VEC3" }}));
                samplers.push(serde_json::json!({"input": 0, "output": accessors.len() - 1}));
                channels.push(serde_json::json!({"sampler": samplers.len() - 1, "target": {"node": i, "path": path}}));
            }
        }
        let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        let animations = clip.map(|n| serde_json::json!([{"name": n, "channels": channels, "samplers": samplers}])).unwrap_or(serde_json::json!([]));
        serde_json::json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": roots}], "nodes": nodes, "animations": animations,
            "accessors": accessors, "bufferViews": views,
            "buffers": [{"byteLength": bytes.len(), "uri": format!("data:application/octet-stream;base64,{}", base64(&bytes))}],
        }).to_string()
    }
    /// Text of an .fbx file in centimetres, whose bones stand as in the last picture of the move.
    fn fbx(&self, clip: &str) -> String {
        let b = self.bake();
        let degrees = |q: Quat| { let (z, y, x) = q.to_euler(EulerRot::ZYX); [x.to_degrees(), y.to_degrees(), z.to_degrees()] };
        let (mut objects, mut links) = (String::new(), String::new());
        let time = |k: usize| k as i64 * 4_618_615_800;
        for i in 0..17 {
            let (p, r) = (b.keys[10][i].0 * 100.0, degrees(b.keys[10][i].1));
            let _ = write!(objects, "Model: {}, \"Model::{}\", \"LimbNode\" {{\n Version: 232\n Properties70: {{\n P: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",{},{},{}\n P: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",{},{},{}\n }}\n}}\n", 100 + i, self.names[i], p.x, p.y, p.z, r[0], r[1], r[2]);
            let _ = writeln!(links, "C: \"OO\",{},{}", 100 + i, if i == 0 { 0 } else { 100 + BODY[i].1 });
            for (n, path) in ["Lcl Translation", "Lcl Rotation"].iter().enumerate() {
                let node = 1000 + i * 10 + n;
                let _ = write!(objects, "AnimationCurveNode: {node}, \"AnimCurveNode::{}\", \"\" {{\n Properties70: {{\n P: \"d|X\", \"Number\", \"\", \"A\",0\n P: \"d|Y\", \"Number\", \"\", \"A\",0\n P: \"d|Z\", \"Number\", \"\", \"A\",0\n }}\n}}\n", if n == 0 { "T" } else { "R" });
                let _ = write!(links, "C: \"OO\",{node},50\nC: \"OP\",{node},{}, \"{path}\"\n", 100 + i);
                for (a, axis) in ["X", "Y", "Z"].iter().enumerate() {
                    let curve = 10000 + (i * 2 + n) * 10 + a;
                    let values: Vec<String> = b.keys.iter().map(|k| if n == 0 { k[i].0[a] * 100.0 } else { degrees(k[i].1)[a] }.to_string()).collect();
                    let times: Vec<String> = (0..=10).map(|k| time(k).to_string()).collect();
                    let _ = write!(objects, "AnimationCurve: {curve}, \"AnimCurve::\", \"\" {{\n Default: 0\n KeyVer: 4009\n KeyTime: *11 {{\n a: {}\n }}\n KeyValueFloat: *11 {{\n a: {}\n }}\n KeyAttrFlags: *1 {{\n a: 4\n }}\n KeyAttrDataFloat: *4 {{\n a: 0,0,0,0\n }}\n KeyAttrRefCount: *1 {{\n a: 11\n }}\n}}\n", times.join(","), values.join(","));
                    let _ = writeln!(links, "C: \"OP\",{curve},{node}, \"d|{axis}\"");
                }
            }
        }
        let mut poses = String::new();
        let mut global: Vec<(Vec3, Quat)> = vec![];
        for (i, (p, q)) in b.rest.iter().enumerate() {
            let g = if i == 0 { (*p, *q) } else { let (a, r) = global[BODY[i].1]; (a + r * *p, r * *q) };
            global.push(g);
            let (m, t) = (Mat3::from_quat(g.1), g.0 * 100.0);
            let _ = write!(poses, "PoseNode: {{\n Node: {}\n Matrix: *16 {{\n a: {},{},{},0,{},{},{},0,{},{},{},0,{},{},{},1\n }}\n}}\n", 100 + i, m.x_axis.x, m.x_axis.y, m.x_axis.z, m.y_axis.x, m.y_axis.y, m.y_axis.z, m.z_axis.x, m.z_axis.y, m.z_axis.z, t.x, t.y, t.z);
        }
        format!("; FBX 7.4.0 project file\nFBXHeaderExtension: {{\n FBXHeaderVersion: 1003\n FBXVersion: 7400\n}}\nGlobalSettings: {{\n Version: 1000\n Properties70: {{\n P: \"UpAxis\", \"int\", \"Integer\", \"\",1\n P: \"UpAxisSign\", \"int\", \"Integer\", \"\",1\n P: \"FrontAxis\", \"int\", \"Integer\", \"\",2\n P: \"FrontAxisSign\", \"int\", \"Integer\", \"\",1\n P: \"CoordAxis\", \"int\", \"Integer\", \"\",0\n P: \"CoordAxisSign\", \"int\", \"Integer\", \"\",1\n P: \"UnitScaleFactor\", \"double\", \"Number\", \"\",1\n }}\n}}\nObjects: {{\n{objects}Pose: 70, \"Pose::Bind\", \"BindPose\" {{\n Type: \"BindPose\"\n Version: 100\n NbPoseNodes: 17\n{poses}}}\nAnimationStack: 60, \"AnimStack::{clip}\", \"\" {{\n Properties70: {{\n P: \"LocalStart\", \"KTime\", \"Time\", \"\",0\n P: \"LocalStop\", \"KTime\", \"Time\", \"\",{}\n }}\n}}\nAnimationLayer: 50, \"AnimLayer::Layer0\", \"\" {{\n}}\n}}\nConnections: {{\nC: \"OO\",50,60\n{links}}}\n", time(10))
    }
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes.chunks(3).flat_map(|c| {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        (0..4).map(move |i| if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
    }).collect()
}

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("mote-packs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("packs")).unwrap();
        std::fs::write(d.join("mote.toml"), "").unwrap();
        Dir(d)
    }
    fn write(&self, file: &str, data: impl AsRef<[u8]>) {
        let f = self.0.join(file);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, data).unwrap();
    }
    fn model(&self, file: &str) -> Arc<Model> {
        mote_model::invalidate(file);
        mote_model::invalidate("packs/x.moves");
        let a: Rc<dyn AssetSource> = Rc::new(DirAssets(self.0.clone()));
        mote_model::load(&a, file).unwrap()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The model does the move as it was made: arm up, shin back, hips lower.
fn does_it(m: &Model, name: &str, rig: &Rig) {
    let human = m.human.as_ref().unwrap();
    let face = Quat::from_rotation_y(rig.turned.to_radians());
    let at = |time: f32, bone: &str| {
        let animation = m.animation(name).unwrap_or_else(|| panic!("{}", m.no_animation(name)));
        let g = m.globals(&m.sample(name, time));
        assert!((animation.length - 1.0).abs() < 0.01, "{}", animation.length);
        g[human.bone(bone).unwrap_or_else(|| panic!("no {bone}"))].w_axis.truncate()
    };
    let way = |time: f32, a: &str, b: &str| face.conjugate() * (at(time, b) - at(time, a)).normalize();
    let near = |a: Vec3, b: Vec3, what: &str| assert!(a.distance(b) < 0.02, "{what}: {a} is not {b}");
    near(way(0.0, "LeftUpperArm", "LeftHand"), Vec3::X, "left arm at first");
    near(way(1.0, "LeftUpperArm", "LeftHand"), Vec3::Y, "left arm up");
    near(way(0.5, "LeftLowerArm", "LeftHand"), Vec3::new(0.5f32.sqrt(), 0.5f32.sqrt(), 0.0), "forearm on its way");
    near(way(1.0, "RightUpperArm", "RightHand"), Vec3::NEG_X, "right arm");
    let shin = Quat::from_rotation_x(80f32.to_radians()) * Vec3::NEG_Y;
    near(way(1.0, "RightLowerLeg", "RightFoot"), shin, "right shin back");
    near(way(1.0, "LeftUpperLeg", "LeftFoot"), Vec3::NEG_Y, "left leg");
    // What is held points the same way whatever the axes of the hand are.
    let held = |grip: &str| {
        let (hand, on) = human.grip(grip).unwrap();
        let g = m.globals(&m.sample(name, 1.0))[hand] * on;
        (face.conjugate() * g.y_axis.truncate(), face.conjugate() * -g.z_axis.truncate())
    };
    near(held("RightGrip").0, Vec3::Z, "stick in the right hand");
    near(held("RightGrip").1, Vec3::NEG_X, "barrel in the right hand");
    near(held("LeftGrip").0, Vec3::Z, "stick in the left hand");
    near(held("LeftGrip").1, Vec3::Y, "barrel in the left hand");
    // A tenth of a metre for legs of 0.9 m.
    near((at(0.0, "RightUpperLeg") - at(1.0, "RightUpperLeg")) / rig.size, Vec3::Y * 0.1, "legs under the hips");
    near((at(0.0, "Hips") - at(1.0, "Hips")) / rig.size, Vec3::Y * 0.1, "hips");
}

fn unreal() -> Rig {
    Rig { hang: 50.0, twisted: true, turned: 180.0, size: 1.7, ..Rig::new(UNREAL) }
}

/// From one skeleton to another with other names, axes, size, resting pose and direction, and back.
#[test]
fn moves_fit_other_skeletons() {
    let d = Dir::new("fit");
    d.write("packs/one.gltf", Rig::new(MIXAMO).gltf(Some("Armature|Greet")));
    d.write("packs/two.gltf", unreal().gltf(Some("Kick")));
    d.write("unreal.gltf", unreal().gltf(None));
    let blender = Rig { hang: 20.0, size: 0.4, turned: 90.0, ..Rig::new(BLENDER) };
    d.write("blender.gltf", blender.gltf(None));
    let loose = Rig { loose: true, ..Rig::new(BLENDER) };
    d.write("loose.gltf", loose.gltf(None));
    let packs = sync(&d.0, &["one".into(), "two".into()]);
    assert_eq!(packs.iter().map(|p| (p.name.as_str(), p.moves.len())).collect::<Vec<_>>(), [("one", 1), ("two", 1)]);
    for (file, rig) in [("unreal.gltf", unreal()), ("blender.gltf", blender), ("loose.gltf", loose)] {
        let m = d.model(file);
        does_it(&m, "Greet", &rig);
        does_it(&m, "two/Kick", &rig);
        // Other programs get the move as an animation of the file.
        let glb = mote_model::save::glb(&DirAssets(d.0.clone()), &m, &[&m.animation("Greet").unwrap()]).unwrap();
        d.write("saved.glb", glb);
        let saved = mote_model::parse(&DirAssets(d.0.clone()), "saved.glb").unwrap();
        assert_eq!(saved.animations.len(), 1);
        does_it(&saved, "Greet", &rig);
    }
}

/// Half the way with each step in the same time: feet on the ground stay there, and nothing breaks.
#[test]
fn a_run_can_have_shorter_steps() {
    let d = Dir::new("short");
    let rig = Rig::new(UNREAL);
    d.write("man.gltf", rig.gltf(None));
    let m = d.model("man.gltf");
    let human = m.human.as_ref().unwrap();
    // A round of two steps: a leg swings, and its knee bends on the way forward.
    let stand = m.rest_pose();
    let run = Move::record("Run_Loop", 0.8, &m.nodes, &m.order, human, |t| {
        let mut p = stand.clone();
        for (thigh, shin, half) in [(11, 12, 0.0), (14, 15, 0.5)] {
            let a = (t / 0.8 + half) * std::f32::consts::TAU;
            for (i, q) in [(thigh, a.cos() * -0.6), (shin, 0.3 + (-a.sin()).max(0.0) * 1.2)] {
                let node = human.bones[BONES.iter().position(|b| *b == BODY[i].0).unwrap()].unwrap();
                p.locals[node].r *= Quat::from_rotation_x(q);
            }
        }
        p
    });
    assert!(run.loops && run.pace > 1.0, "{} {}", run.loops, run.pace);
    let short = run.shorter(0.5);
    assert!((short.pace / run.pace - 0.5).abs() < 1e-3 && short.seconds == run.seconds && short.loops);
    let path = |r: &Move, bone: &str| {
        let clip = human.bake(&m, r);
        (0..=24).map(|k| {
            let mut p = stand.clone();
            clip.apply(k as f32 / 24.0 * r.seconds, &mut p);
            m.globals(&p)[human.bone(bone).unwrap()].w_axis.truncate()
        }).collect::<Vec<Vec3>>()
    };
    let span = |p: &[Vec3], c: usize| p.iter().map(|v| v[c]).fold(f32::MIN, f32::max) - p.iter().map(|v| v[c]).fold(f32::MAX, f32::min);
    let low = |p: &[Vec3]| p.iter().map(|v| v.y).fold(f32::MAX, f32::min);
    for foot in ["LeftFoot", "RightFoot"] {
        let (long, less) = (path(&run, foot), path(&short, foot));
        // Not quite, because the thighs of this one are longer than its shins.
        assert!((span(&less, 2) / span(&long, 2) - 0.5).abs() < 0.06, "{} of {}", span(&less, 2), span(&long, 2));
        assert!((low(&less) - low(&long)).abs() < 0.02, "the ground is at {} and was at {}", low(&less), low(&long));
        assert!(span(&less, 1) < span(&long, 1));
        // From picture to picture it goes on evenly, without a jerk.
        let jerk = |p: &[Vec3]| p.windows(2).map(|w| w[0].distance(w[1])).fold(0.0, f32::max);
        assert!(jerk(&less) < jerk(&long), "{} {}", jerk(&less), jerk(&long));
    }
    let knee = path(&short, "LeftLowerLeg").iter().zip(path(&short, "LeftFoot")).zip(path(&short, "LeftUpperLeg")).map(|((k, f), h)| k.z - (f.z + h.z) / 2.0).fold(f32::MAX, f32::min);
    assert!(knee > -0.01, "the knee bends backwards by {knee}");
    // On other legs: hips and feet are where those of longer or shorter ones would be, until the leg is straight.
    for part in [0.9, 1.05] {
        let other = run.as_on_legs(part);
        let deep = |r: &Move| path(r, "Hips").iter().zip(path(r, "LeftFoot")).map(|(h, f)| h.y - f.y).sum::<f32>() / 25.0;
        assert!((deep(&other) / deep(&run) - part).abs() < 0.03, "{} {}", deep(&other), deep(&run));
        assert!((path(&other, "Hips")[0].y - path(&run, "Hips")[0].y - (part - 1.0) * human.leg).abs() < 0.03);
    }
}

/// A program saved the character in the middle of a move, placed and scaled, as RSMPS does. How it
/// stands with straight limbs is only in its skin.
#[test]
fn moves_fit_a_character_saved_in_a_pose() {
    let d = Dir::new("posed");
    d.write("packs/one.gltf", Rig::new(MIXAMO).gltf(Some("Greet")));
    let rig = unreal();
    let mut j: serde_json::Value = serde_json::from_str(&rig.gltf(None)).unwrap();
    let mut whole = vec![Mat4::IDENTITY; 17];
    let mut data = vec![];
    for (i, (p, q)) in rig.bake().rest.iter().enumerate() {
        whole[i] = if i == 0 { Mat4::IDENTITY } else { whole[BODY[i].1] } * Mat4::from_rotation_translation(*q, *p);
        data.extend(whole[i].inverse().to_cols_array().iter().flat_map(|f| f.to_le_bytes()));
    }
    let mut turns = rig.turns(0.7);
    turns[9] = Quat::from_rotation_x(1.4) * turns[9];
    turns[10] = turns[9];
    for (i, (p, q)) in rig.locals(&turns, 0.05).iter().enumerate() {
        j["nodes"][i]["translation"] = p.to_array().to_vec().into();
        j["nodes"][i]["rotation"] = q.to_array().to_vec().into();
    }
    j["nodes"].as_array_mut().unwrap().push(serde_json::json!({"name": "Stage", "children": [0], "scale": [1.5, 1.5, 1.5], "translation": [3, 0, 1]}));
    j["scenes"][0]["nodes"] = vec![17].into();
    j["buffers"].as_array_mut().unwrap().push(serde_json::json!({"byteLength": data.len(), "uri": format!("data:application/octet-stream;base64,{}", base64(&data))}));
    j["bufferViews"].as_array_mut().unwrap().push(serde_json::json!({"buffer": 1, "byteOffset": 0, "byteLength": data.len()}));
    let (views, accessors) = (j["bufferViews"].as_array().unwrap().len(), j["accessors"].as_array().unwrap().len());
    j["accessors"].as_array_mut().unwrap().push(serde_json::json!({"bufferView": views - 1, "componentType": 5126, "count": 17, "type": "MAT4"}));
    j["skins"] = serde_json::json!([{"joints": (0..17).collect::<Vec<_>>(), "inverseBindMatrices": accessors}]);
    d.write("posed.gltf", j.to_string());
    d.write("straight.gltf", rig.gltf(None));
    sync(&d.0, &["one".into()]);
    does_it(&d.model("posed.gltf"), "Greet", &Rig { size: rig.size * 1.5, ..rig });
    // Also around their own axis, the bones turn as if it had never moved.
    let [posed, straight] = ["posed.gltf", "straight.gltf"].map(|f| {
        let m = d.model(f);
        m.globals(&m.sample("Greet", 0.5))
    });
    for i in 0..17 {
        let [a, b] = [posed[i], straight[i]].map(|m| m.to_scale_rotation_translation().1);
        assert!(a.angle_between(b) < 0.02, "{}: {}", rig.names[i], a.angle_between(b));
    }
}

/// Mote has no packs of its own, so a move that is not there tells where moves come from.
#[test]
fn a_missing_pack_is_explained() {
    let d = Dir::new("none");
    d.write("body.gltf", unreal().gltf(None));
    let text = d.model("body.gltf").no_animation("Walk_Loop");
    assert!(text.contains("optional extra") && text.contains("https://quaternius.itch.io/universal-animation-library "), "{text}");
    d.write("packs/one.gltf", Rig::new(MIXAMO).gltf(Some("Greet")));
    sync(&d.0, &["one".into()]);
    let m = d.model("body.gltf");
    assert!(m.no_animation("other/Sit").contains("The pack `other` is not there."), "{}", m.no_animation("other/Sit"));
    let near = m.no_animation("Greeet");
    assert!(near.contains("Did you mean `Greet`?") && !near.contains("optional"), "{near}");
}

/// The skeleton of an old zombie by Quaternius rests looking to its side; its moves look ahead.
#[test]
fn moves_know_the_front_better_than_the_rest() {
    let d = Dir::new("side");
    let mut j: serde_json::Value = serde_json::from_str(&Rig::new(MIXAMO).gltf(Some("Greet"))).unwrap();
    j["nodes"][0]["rotation"] = serde_json::json!(Quat::from_rotation_y(90f32.to_radians()).to_array());
    let mut again = j["animations"][0].clone();
    again["name"] = "Again".into();
    j["animations"].as_array_mut().unwrap().push(again);
    d.write("packs/side.gltf", j.to_string());
    d.write("hero.gltf", unreal().gltf(None));
    assert_eq!(sync(&d.0, &["side".into()])[0].moves.len(), 2);
    does_it(&d.model("hero.gltf"), "Greet", &unreal());
}

/// Names that say which moves go round are believed, and the same moves are there once.
#[test]
fn names_tell_loops_and_editions_share_moves() {
    let d = Dir::new("once");
    let mut j: serde_json::Value = serde_json::from_str(&Rig::new(MIXAMO).gltf(Some("Greet"))).unwrap();
    let mut again = j["animations"][0].clone();
    again["name"] = "Greet_Loop".into();
    j["animations"].as_array_mut().unwrap().push(again);
    d.write("packs/Set[Pro].gltf", j.to_string());
    d.write("packs/Set[Source].gltf", j.to_string());
    let p = sync(&d.0, &["set-pro".into(), "set-source".into()]);
    assert_eq!(p[0].moves.iter().map(|m| (&*m.name, m.loops)).collect::<Vec<_>>(), [("Greet", false), ("Greet_Loop", true)]);
    assert!(p[1].moves.is_empty() && p[1].notes[0].contains("set-pro"), "{:?}", p[1].notes);
}

#[test]
fn fbx_uses_the_binding_not_the_first_picture() {
    let d = Dir::new("fbx");
    let rig = Rig { hang: 40.0, twisted: true, ..Rig::new(MIXAMO) };
    // Every file from Mixamo calls its clip the same.
    d.write("packs/mix/Arm Up.fbx", rig.fbx("mixamo.com"));
    d.write("hero.gltf", unreal().gltf(None));
    let packs = sync(&d.0, &["mix".into()]);
    assert_eq!(packs[0].moves.iter().map(|m| &*m.name).collect::<Vec<_>>(), ["Arm Up"], "{:?}", packs[0].notes);
    does_it(&d.model("hero.gltf"), "Arm Up", &unreal());
}

#[test]
fn a_zip_is_read_once_and_followed() {
    let d = Dir::new("zip");
    let zip = |clip: &str| {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (name, text) in [
            ("Set/License.txt", "License: CC0\nmore".to_string()),
            ("Set/Unity/All_RootMotion.gltf", Rig::new(UNREAL).gltf(Some("Walks"))),
            ("Set/Godot/All.gltf", Rig::new(UNREAL).gltf(Some(clip))),
            ("Set/Props/Tree.gltf", r#"{"asset":{"version":"2.0"}}"#.into()),
            ("__MACOSX/Set/._All.gltf", "nonsense".into()),
        ] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    };
    let set = ["my-set-pro".to_string()];
    let names = |p: &[mote_packs::Pack]| p.iter().flat_map(|p| p.moves.iter().map(|m| m.name.clone())).collect::<Vec<_>>();
    d.write("packs/My Set[Pro].zip", zip("Wave"));
    let first = sync(&d.0, &set);
    assert_eq!((names(&first), first[0].license.as_str()), (vec!["Walks".into(), "Wave".into()], "License: CC0\nmore"));
    assert_eq!(first[0].notes.len(), 1, "{:?}", first[0].notes);
    // The game sees the moves, not the pack; nothing is written again without need.
    assert_eq!(DirAssets(d.0.clone()).list(), ["mote.toml", "packs/my-set-pro.moves"]);
    let made = d.0.join(".mote/packs/my-set-pro.moves");
    let time = |p: &Path| p.metadata().unwrap().modified().unwrap();
    let before = time(&made);
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(names(&sync(&d.0, &set)), ["Walks", "Wave"]);
    assert_eq!(time(&made), before);
    // Another computer makes the same file from the same pack, or the two could not play together.
    let other = Dir::new("zip-elsewhere");
    other.write("packs/My Set[Pro].zip", zip("Wave"));
    sync(&other.0, &set);
    assert!(std::fs::read(other.0.join(".mote/packs/my-set-pro.moves")).unwrap() == std::fs::read(&made).unwrap());
    d.write("packs/My Set[Pro].zip", zip("Wave_Again"));
    assert_eq!(names(&sync(&d.0, &set)), ["Walks", "Wave_Again"]);
    std::fs::remove_file(d.0.join("packs/My Set[Pro].zip")).unwrap();
    assert!(sync(&d.0, &set).is_empty() && !made.exists());
}

#[test]
fn what_is_no_pack_says_so() {
    let d = Dir::new("bad");
    d.write("packs/broken.zip", "not a zip");
    d.write("packs/tree.gltf", r#"{"asset":{"version":"2.0"}}"#);
    d.write("packs/notes/readme.txt", "");
    let p = sync(&d.0, &["broken".into(), "tree".into(), "notes".into()]);
    assert_eq!(p.len(), 3);
    assert!(p.iter().all(|p| p.moves.is_empty() && p.notes.len() == 1), "{:?}", p.iter().map(|p| &p.notes).collect::<Vec<_>>());
    assert!(import(&d.0.join("packs/notes")).unwrap_err().contains("no .glb"));
    assert_eq!(slug("Universal Animation Library[Standard]"), "universal-animation-library-standard");
    assert_eq!(slug("Zombie by @Q-20261223T105104Z-1-001"), "zombie-by-q");
    assert_eq!(slug("Jazz-1-2"), "jazz-1-2");
    assert!(BONES.contains(&"LeftUpperArm"));
}
