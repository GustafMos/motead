use mote_core::glam::{Mat4, Vec3};
use mote_core::world::{MeshRef, World};
use mote_core::*;
use mote_model::*;
use std::rc::Rc;

const ROBOT: &[u8] = include_bytes!("../assets/robot.glb");

fn world(scene: &str) -> World {
    world_of(&[("main.scene", scene)])
}
fn world_of(files: &[(&str, &str)]) -> World {
    let a = MemoryAssets::new(files);
    a.0.borrow_mut().insert("robot.glb".into(), ROBOT.into());
    let mut w = World::new(Settings::default(), Rc::new(a));
    w.add_module(Box::new(Models));
    w.mesh_loader = Some(mesh_loader);
    w.start().unwrap();
    assert!(w.log.is_empty(), "{:?}", w.log);
    w
}

#[test]
fn placements_lean_with_the_ground() {
    let place = |v: &[f32]| mote_model::instance_transform(&Value::from_json(&serde_json::json!(v)));
    let flat = place(&[1.0, 2.0, 3.0, 90.0, 2.0]);
    assert!(place(&[1.0, 2.0, 3.0, 90.0, 2.0, 0.0, 0.0]).abs_diff_eq(flat, 1e-6));
    // The ground rises by half a metre per metre along x.
    let at = Vec3::new(1.0, 2.0, 3.0);
    let m = place(&[1.0, 2.0, 3.0, 90.0, 1.0, 0.5, 0.0]);
    for corner in [Vec3::ZERO, Vec3::X, Vec3::Z, Vec3::new(-1.0, 0.0, 1.0)] {
        let p = m.transform_point3(corner) - at;
        assert!((p.y - 0.5 * p.x).abs() < 1e-5 && (p.length() - corner.length()).abs() < 1e-5, "{p}");
    }
}

const SCENE: &str = "[Node3D] Root\n  [Model3D] Bot\n    model = \"robot.glb\"\n    animation = \"walk\"\n    looping = false\n  [MultiMeshInstance3D] Many\n    instances = [[0, 0, 0], [5, 0, 0, 90, 2]]\n";

/// Outward normals, unit length, counter-clockwise triangles, uvs in range, sizes as asked.
#[test]
fn primitives_are_well_formed() {
    let size = Vec3::new(2.0, 1.0, 1.5);
    for kind in ["box", "sphere", "cylinder", "capsule", "cone", "plane", "quad", "torus", "prism"] {
        let m = primitive(kind, size, 24);
        let extent = m.max - m.min;
        let want = match kind { "plane" => Vec3::new(2.0, 0.0, 1.5), "quad" => Vec3::new(2.0, 1.0, 0.0), _ => size };
        assert!((extent - want).abs().max_element() < 0.03, "{kind}: {extent}");
        for t in m.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| &m.vertices[i as usize]);
            let p = |v: &Vertex| Vec3::from(v.position);
            let face = (p(b) - p(a)).cross(p(c) - p(a));
            assert!(face.length() > 1e-9, "{kind}: empty triangle");
            for v in [a, b, c] {
                let n = Vec3::from(v.normal);
                assert!((n.length() - 1.0).abs() < 1e-3, "{kind}");
                assert!(face.normalize().dot(n) > 0.4, "{kind}: normal {n} against face {}", face.normalize());
                assert!(Vec3::from_slice(&v.tangent).dot(n).abs() < 1e-3, "{kind}: tangent");
                assert!(v.uv.iter().all(|x| (-1e-4..=1.0001).contains(x)), "{kind}: uv {:?}", v.uv);
            }
        }
    }
}

#[test]
fn custom_meshes_are_checked() {
    let v = |j: serde_json::Value| mote_core::resources::resource_def("mesh").unwrap().check(Value::from_json(&j)).and_then(|v| Mesh::from_value(&v));
    let m = v(serde_json::json!({"positions": [[0,0,0],[1,0,0],[0,1,0]]})).unwrap();
    assert_eq!(m.vertices[0].normal, [0.0, 0.0, 1.0]);
    assert!(v(serde_json::json!({"positions": [[0,0,0]], "indices": [0, 0, 3]})).unwrap_err().contains("index 3"));
    assert!(v(serde_json::json!({"positions": [[0,0,0]], "uvs": [[0,0],[1,1]]})).unwrap_err().contains("2 uvs"));
}

#[test]
fn nodes_with_the_same_mesh_file_share_the_mesh() {
    let node = |n: &str| format!("  [MeshInstance3D] {n}\n    mesh = \"custom\"\n    custom = \"wall.mesh\"\n");
    let a = Rc::new(MemoryAssets::new(&[("main.scene", &format!("[Node3D] Root\n{}{}", node("A"), node("B"))), ("wall.mesh", "{\"positions\": [[0,0,0],[1,0,0],[0,1,0]]}")]));
    let mut w = World::new(Settings::default(), a.clone());
    w.start().unwrap();
    let mesh = |w: &World, n: &str| node_parts(w, w.find(w.scene_root(), n).unwrap()).unwrap()[0].mesh.clone();
    let first = mesh(&w, "A");
    assert_eq!(first.id, mesh(&w, "B").id);
    // A changed file is read again.
    a.0.borrow_mut().insert("wall.mesh".into(), b"{\"positions\": [[0,0,0],[2,0,0],[0,1,0]]}"[..].into());
    invalidate("wall.mesh");
    assert_eq!((mesh(&w, "A").max.x, mesh(&w, "A").id), (2.0, mesh(&w, "B").id));
}

#[test]
fn robot_moves_and_blends() {
    let w = world(SCENE);
    let m = load(&w.assets, "robot.glb").unwrap();
    // The bind pose must reproduce the vertices.
    let rest = m.globals(&m.rest_pose());
    for j in m.joint_matrices(0, &rest) {
        assert!(j.abs_diff_eq(Mat4::IDENTITY, 1e-5));
    }
    assert!((m.max.y - m.min.y - 2.0).abs() < 0.05, "{} {}", m.min, m.max);
    // Early in a walk one foot is in front (-z), later the other.
    let foot = |t: f32, n: &str| m.globals(&m.sample("walk", t))[m.nodes.iter().position(|x| x.name == n).unwrap()].w_axis;
    assert!(foot(0.25, "FootL").z * foot(0.25, "FootR").z < 0.0);
    assert!((foot(0.25, "FootL").z - foot(0.75, "FootR").z).abs() < 0.02);
    let s = |blend| AnimState { animation: "walk".into(), time: 0.25, previous: "idle".into(), previous_time: 1.0, blend };
    // Rounding differs with the math library.
    let same = |a: &Pose, b: &Pose| m.globals(a).iter().zip(m.globals(b)).all(|(a, b)| a.abs_diff_eq(b, 1e-5));
    assert!(same(&m.pose(&s(0.0)), &m.sample("idle", 1.0)));
    assert_eq!(m.pose(&s(1.0)), m.sample("walk", 0.25));
    let blink = m.sample("idle", 1.5).weights.iter().flatten().copied().fold(0.0, f32::max);
    assert_eq!(blink, 1.0);
}

#[test]
fn module_plays_fades_ends_and_rewinds() {
    let mut w = world(SCENE);
    let bot = w.find(w.scene_root(), "Bot").unwrap();
    let ends = |w: &World| w.events.iter().filter(|e| e.detail == "animation_finished").map(|e| e.args[0].clone()).collect::<Vec<_>>();
    for _ in 0..30 {
        w.step(vec![]);
    }
    let t = w.get(bot, "animation_time").unwrap().as_f64();
    assert!((t - 29.0 / 60.0).abs() < 1e-6, "{t}");
    let snap = w.save_snapshot();
    let run = |w: &mut World| {
        w.call(bot, "play", &["run".into()]).unwrap();
        (0..80).map(|_| { w.step(vec![]); w.state_hash() }).collect::<Vec<_>>()
    };
    let a = run(&mut w);
    assert_eq!(ends(&w), [serde_json::json!("run")], "one signal, for the animation that ended");
    assert_eq!(w.get(bot, "blend"), Some(1.0.into()));
    w.load_snapshot(&snap).unwrap();
    assert_eq!(run(&mut w), a);
    let e = w.call(bot, "play", &["dance".into()]).unwrap_err();
    assert!(e.contains("idle, walk, run"), "{e}");
    assert_eq!(w.call(bot, "get_animation_list", &[]).unwrap().as_list().len(), 5);
    w.set(bot, "animation", "danec".into()).unwrap();
    w.step(vec![]);
    assert!(w.log.back().unwrap().message.contains("danec"));
}

#[test]
fn physics_gets_triangles() {
    let w = world(SCENE);
    let whole = mesh_loader(&w, MeshRef::File("robot.glb")).unwrap();
    let named = mesh_loader(&w, MeshRef::File("robot.glb#Robot")).unwrap();
    assert_eq!(whole.indices.len(), named.indices.len());
    let many = mesh_loader(&w, MeshRef::Node(w.find(w.scene_root(), "Many").unwrap())).unwrap();
    assert_eq!(many.positions.len(), 48);
    assert!(many.positions.iter().any(|p| p.x > 5.9));
    assert!(mesh_loader(&w, MeshRef::File("robot.glb#Arm")).unwrap_err().contains("Meshes: Robot"));
    assert!(mesh_loader(&w, MeshRef::File("robo.glb")).unwrap_err().contains("Did you mean `robot.glb`"));
}

#[test]
fn describe_tells_what_is_inside() {
    let w = world(SCENE);
    let d = load(&w.assets, "robot.glb").unwrap().describe();
    assert_eq!(d["animations"][1], serde_json::json!({"name": "walk", "seconds": 1.0}));
    assert_eq!(d["meshes"][0]["use_as"], "robot.glb#Robot");
    assert_eq!(d["joints"], serde_json::json!([13]));
}

/// Damaged files must give an error, never a panic.
#[test]
fn damaged_files_are_refused() {
    for cut in (0..ROBOT.len()).step_by(997) {
        let a = MemoryAssets::default();
        a.0.borrow_mut().insert("a.glb".into(), ROBOT[..cut].into());
        let a: Rc<dyn AssetSource> = Rc::new(a);
        assert!(load(&a, "a.glb").is_err());
    }
    let mut x = 1u32;
    for _ in 0..300 {
        let mut b = ROBOT.to_vec();
        for _ in 0..4 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = x as usize % 6000;
            b[i] = (x >> 24) as u8;
        }
        let a = MemoryAssets::default();
        a.0.borrow_mut().insert("a.glb".into(), b.into());
        let a: Rc<dyn AssetSource> = Rc::new(a);
        if let Ok(m) = load(&a, "a.glb") {
            m.pose(&AnimState { animation: "walk".into(), time: 0.3, ..Default::default() });
        }
    }
}

#[test]
fn attachments_follow_their_bone() {
    let mut w = world("[Node3D] Root\n  [Model3D] Bot\n    model = \"robot.glb\"\n    animation = \"walk\"\n    position = [5, 0, 0]\n    [BoneAttachment3D] Hand\n      bone_name = \"ForearmR\"\n      [Node3D] Sword\n        position = [0, -0.3, 0]\n    [BoneAttachment3D] Hat\n      bone_name = \"Hed\"\n");
    let [bot, sword, hat] = ["Bot", "Bot/Hand/Sword", "Bot/Hat"].map(|p| w.find(w.scene_root(), p).unwrap());
    let snap = w.save_snapshot();
    let run = |w: &mut World| (0..40).map(|_| { w.step(vec![]); (w.state_hash(), w.xform3(sword).w_axis) }).collect::<Vec<_>>();
    let a = run(&mut w);
    let m = load(&w.assets, "robot.glb").unwrap();
    let bone = m.nodes.iter().position(|n| n.name == "ForearmR").unwrap();
    let want = w.xform3(bot) * m.globals(&m.pose(&anim_state(&w, bot)))[bone] * Vec3::new(0.0, -0.3, 0.0).extend(1.0);
    assert!(a[39].1.distance(want) < 1e-5, "{} but {want}", a[39].1);
    assert!(a.windows(2).any(|p| p[0].1.distance(p[1].1) > 0.005), "it moves");
    assert!(w.log.iter().any(|l| l.message.contains("no bone `Hed`. Did you mean `Head`?")), "{:?}", w.log);
    w.free_now(hat);
    w.load_snapshot(&snap).unwrap();
    assert!(run(&mut w) == a, "the same again after a rewind");
}

/// Where every vertex is at a moment of an animation.
fn posed(m: &Model, animation: &str, t: f32) -> Vec<Vec3> {
    let pose = m.sample(animation, t);
    let g = m.globals(&pose);
    let mut out = vec![];
    for i in m.order.iter().copied().filter(|i| m.nodes[*i].mesh.is_some()) {
        let n = &m.nodes[i];
        for p in &m.meshes[n.mesh.unwrap()].parts {
            for (k, v) in p.mesh.vertices.iter().enumerate() {
                let at = p.mesh.morphs.iter().zip(&pose.weights[i]).fold(Vec3::from(v.position), |a, (m, w)| a + m.points.iter().position(|p| *p as usize == k).map_or(Vec3::ZERO, |j| m.positions[j]) * *w);
                out.push(match n.skin.filter(|_| !p.mesh.skin.is_empty()) {
                    None => g[i].transform_point3(at),
                    Some(s) => {
                        let (s, v) = (&m.skins[s], &p.mesh.skin[k]);
                        (0..4).map(|b| (g[s.joints[v.joints[b] as usize]] * s.inverse[v.joints[b] as usize]).transform_point3(at) * v.weights[b]).sum()
                    }
                });
            }
        }
    }
    out
}

/// Two skins in different units and a thing on a bone become one skin, and everything still moves alike.
#[test]
fn saved_characters_have_one_skin_and_move_alike() {
    let word = |at: usize| u32::from_le_bytes(ROBOT[at..at + 4].try_into().unwrap()) as usize;
    let (json, bin) = (&ROBOT[20..20 + word(12)], &ROBOT[28 + word(12)..]);
    let mut j: serde_json::Value = serde_json::from_slice(json).unwrap();
    let list = |j: &serde_json::Value, k: &str| j[k].as_array().unwrap().clone();
    let (mut nodes, mut meshes, mut skins, mut bin) = (list(&j, "nodes"), list(&j, "meshes"), list(&j, "skins"), bin.to_vec());
    let body = nodes.iter().position(|n| n["skin"] == 0).unwrap();
    // Again, with a skin that reads its vertices in centimetres.
    let m = load(&world(SCENE).assets, "robot.glb").unwrap();
    let from = bin.len();
    m.skins[0].inverse.iter().flat_map(|m| (*m * Mat4::from_scale(Vec3::splat(0.01))).to_cols_array()).for_each(|f| bin.extend(f.to_le_bytes()));
    j["bufferViews"].as_array_mut().unwrap().push(serde_json::json!({"buffer": 0, "byteOffset": from, "byteLength": bin.len() - from}));
    let view = list(&j, "bufferViews").len() - 1;
    j["accessors"].as_array_mut().unwrap().push(serde_json::json!({"bufferView": view, "componentType": 5126, "count": m.skins[0].joints.len(), "type": "MAT4"}));
    skins.push(skins[0].clone());
    skins[1]["inverseBindMatrices"] = (list(&j, "accessors").len() - 1).into();
    nodes.push(serde_json::json!({"name": "Small", "mesh": nodes[body]["mesh"], "skin": 1}));
    // A hat.
    let mut hat = meshes[nodes[body]["mesh"].as_u64().unwrap() as usize].clone();
    for p in hat["primitives"].as_array_mut().unwrap() {
        p["attributes"].as_object_mut().unwrap().retain(|k, _| k != "JOINTS_0" && k != "WEIGHTS_0");
        p.as_object_mut().unwrap().remove("targets");
    }
    hat.as_object_mut().unwrap().remove("weights");
    meshes.push(hat);
    nodes.push(serde_json::json!({"name": "Hat", "mesh": meshes.len() - 1, "translation": [0.1, 0.2, 0.3], "rotation": [0.6, 0.0, 0.0, 0.8], "scale": [0.2, 0.2, 0.2]}));
    let foot = nodes.iter().position(|n| n["name"] == "FootL").unwrap();
    nodes[foot]["children"] = serde_json::json!([nodes.len() - 1]);
    j["scenes"][0]["nodes"].as_array_mut().unwrap().push((nodes.len() - 2).into());
    (j["nodes"], j["meshes"], j["skins"]) = (nodes.into(), meshes.into(), skins.into());
    j["buffers"] = serde_json::json!([{"byteLength": bin.len(), "uri": "all.bin"}]);
    let a = MemoryAssets::new(&[("a.gltf", &j.to_string())]);
    a.0.borrow_mut().insert("all.bin".into(), bin.as_slice().into());

    let old = parse(&a, "a.gltf").unwrap();
    let wave = Animation { name: "wave".into(), length: 1.0, channels: vec![Channel { node: foot, times: vec![0.0, 1.0], curve: Curve::Rotation(vec![mote_core::glam::Vec4::W, mote_core::glam::Vec4::X]), step: false, cubic: false }] };
    let glb = save::glb(&a, &old, &[&wave]).unwrap();
    a.0.borrow_mut().insert("b.glb".into(), glb.as_slice().into());
    let new = parse(&a, "b.glb").unwrap();
    assert_eq!(new.skins.len(), 1);
    assert_eq!(new.animations.iter().map(|a| &*a.name).collect::<Vec<_>>(), ["wave", "idle", "walk", "run", "jump"]);
    assert!(new.order.iter().filter(|i| new.nodes[**i].mesh.is_some()).all(|i| new.nodes[*i].skin == Some(0)));
    for (animation, t) in [("", 0.0), ("walk", 0.25), ("idle", 1.5)] {
        let (x, y) = (posed(&old, animation, t), posed(&new, animation, t));
        assert_eq!(x.len(), y.len());
        for (x, y) in x.iter().zip(&y) {
            assert!(x.distance(*y) < 1e-3, "{animation}: {x} is not {y}");
        }
    }
    // Vertices stand where the character stands, in metres, for programs that do not ask the bones.
    assert!((new.max.y - old.max.y).abs() < 1e-3);
    assert!(glb.len() < 3 * ROBOT.len(), "{} of {}", glb.len(), ROBOT.len());
}

#[test]
fn glass_is_clear() {
    let n = u32::from_le_bytes(ROBOT[12..16].try_into().unwrap()) as usize;
    let mut j: serde_json::Value = serde_json::from_slice(&ROBOT[20..20 + n]).unwrap();
    j["materials"][0]["extensions"] = serde_json::json!({"KHR_materials_transmission": {"transmissionFactor": 1.0}});
    j["buffers"][0]["uri"] = "all.bin".into();
    let a = MemoryAssets::new(&[("a.gltf", &j.to_string())]);
    a.0.borrow_mut().insert("all.bin".into(), ROBOT[28 + n..].into());
    let m = parse(&a, "a.gltf").unwrap();
    assert!(m.materials[0].transparency == Transparency::Blend && m.materials[0].albedo.w < 0.2);
    assert!(m.materials[1..].iter().all(|m| m.transparency == Transparency::Opaque));
}

#[test]
fn a_mesh_of_a_project_can_leave_out_its_last_triangles_far_away() {
    let mesh = |far: serde_json::Value| {
        let v = serde_json::json!({"positions": [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1]], "far": far});
        mote_core::resources::resource_def("mesh").unwrap().check(Value::from_json(&v)).and_then(|v| Mesh::from_value(&v))
    };
    let m = mesh(serde_json::json!([{"count": 3, "off": 0.04}])).unwrap();
    assert_eq!((m.indices.len(), m.chunks.len()), (6, 1));
    assert!(m.chunks[0].indices.is_empty());
    assert_eq!((&m.chunks[0].levels[0].indices[..], m.chunks[0].levels[0].error), (&[0, 1, 2][..], 0.04));
    // Or have others there.
    let m = mesh(serde_json::json!([{"indices": [0, 1, 5], "off": 0.1}])).unwrap();
    assert_eq!((&m.chunks[0].levels[0].indices[..], m.chunks[0].levels[0].error), (&[0, 1, 5][..], 0.1));
    for bad in [serde_json::json!([{"indices": [0, 1], "off": 1}]), serde_json::json!([{"indices": [0, 1, 6], "off": 1}]), serde_json::json!([{"count": 4, "off": 1}]), serde_json::json!([{"count": 9, "off": 1}]), serde_json::json!([{"count": 3, "off": 0}])] {
        assert!(mesh(bad).unwrap_err().contains("`far`"));
    }
}

#[test]
fn files_that_were_read_ahead_are_there() {
    let node = |n: &str, file: &str| format!("  [MeshInstance3D] {n}\n    mesh = \"custom\"\n    custom = \"{file}\"\n");
    let w = world_of(&[("main.scene", &format!("[Node3D] Root\n  [Model3D] Bot\n    model = \"robot.glb\"\n{}{}{}", node("A", "wall.mesh"), node("B", "wall.mesh"), node("C", "none.mesh"))), ("wall.mesh", "{\"positions\": [[0,0,0],[1,0,0],[0,1,0]]}")]);
    let all = needs(&w);
    assert_eq!(all.len(), 3, "{all:?}");
    ahead(&w, &all);
    // What is missing was asked for too, and is not asked for again.
    assert_eq!(needs(&w), []);
    let mesh = |n: &str| node_parts(&w, w.find(w.scene_root(), n).unwrap());
    assert_eq!(mesh("A").unwrap()[0].mesh.id, mesh("B").unwrap()[0].mesh.id);
    assert!(mesh("C").unwrap_err().contains("not found"));
    let m = load(&w.assets, "robot.glb").unwrap();
    assert!(m.animations.iter().any(|a| a.name == "walk"));
}
