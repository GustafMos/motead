//! A small model of two balls, a floor and a bush, written, worked out, loaded and drawn.

use mote_core::glam::{Vec2, Vec3};
use mote_core::world::MeshRef;
use mote_core::{Settings, World};
use mote_import::{sync, Maker};
use mote_model::{extra, Mesh, Vertex};
use mote_runtime::assets::DirAssets;
use serde_json::{json, Value as Json};
use std::path::PathBuf;
use std::rc::Rc;

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("mote-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("models")).unwrap();
        std::fs::write(d.join("main.scene"), "[Node3D] Root\n  [Model3D] Yard\n    model = \"models/yard.gltf\"\n  [Camera3D] Cam\n    position = [0, 1, 6]\n").unwrap();
        let d = Dir(d);
        d.toml("");
        d
    }
    fn toml(&self, t: &str) {
        std::fs::write(self.0.join("mote.toml"), format!("main_scene = \"main.scene\"\n[models]\nshade_distance = 2.0\n{t}")).unwrap();
    }
    fn world(&self) -> World {
        let settings = Settings::parse(&std::fs::read_to_string(self.0.join("mote.toml")).unwrap()).unwrap();
        let mut w = World::new(settings, Rc::new(DirAssets(self.0.clone())));
        w.add_module(Box::new(mote_model::Models));
        w.mesh_loader = Some(mote_model::mesh_loader);
        w.start().unwrap();
        assert!(w.log.is_empty(), "{:?}", w.log);
        w
    }
    fn extra(&self) -> PathBuf {
        self.0.join(extra::file("models/yard.gltf"))
    }
    /// Balls at different places, the second kind written once more as some programs do.
    fn model(&self, meshes: &[(&str, &Mesh, &str)], nodes: Json) {
        let (mut bin, mut views, mut accessors, mut list) = (vec![], vec![], vec![], vec![]);
        for (name, m, material) in meshes {
            let mut put = |bytes: &[u8], kind: &str, component: u32, count: usize, more: Json| {
                views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
                bin.extend(bytes);
                let mut a = json!({"bufferView": views.len() - 1, "componentType": component, "count": count, "type": kind});
                a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                accessors.push(a);
                accessors.len() - 1
            };
            let floats = |f: &dyn Fn(&Vertex) -> Vec<f32>| m.vertices.iter().flat_map(f).flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
            let n = m.vertices.len();
            let p = put(&floats(&|v| v.position.to_vec()), "VEC3", 5126, n, json!({"min": m.min.to_array(), "max": m.max.to_array()}));
            let normal = put(&floats(&|v| v.normal.to_vec()), "VEC3", 5126, n, json!({}));
            let uv = put(&floats(&|v| v.uv.to_vec()), "VEC2", 5126, n, json!({}));
            let i = put(&m.indices.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(), "SCALAR", 5125, m.indices.len(), json!({}));
            list.push(json!({"name": name, "primitives": [{"attributes": {"POSITION": p, "NORMAL": normal, "TEXCOORD_0": uv}, "indices": i, "material": (*material == "leaf") as u32}]}));
        }
        let count = nodes.as_array().unwrap().len();
        let doc = json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": (0..count).collect::<Vec<_>>()}], "nodes": nodes, "meshes": list,
            "materials": [{"name": "stone"}, {"name": "leaf", "alphaMode": "MASK", "doubleSided": true}],
            "accessors": accessors, "bufferViews": views, "buffers": [{"uri": "yard.bin", "byteLength": bin.len()}],
        });
        std::fs::write(self.0.join("models/yard.bin"), bin).unwrap();
        std::fs::write(self.0.join("models/yard.gltf"), doc.to_string()).unwrap();
    }
    fn yard(&self) {
        let (ball, bush) = (mote_model::primitive("sphere", Vec3::splat(1.0), 48), bush());
        let floor = grid(40, 8.0);
        self.model(
            &[("ball", &ball, "stone"), ("again", &ball, "stone"), ("floor", &floor, "stone"), ("bush", &bush, "leaf")],
            json!([
                {"mesh": 0, "translation": [0, 0.5, 0]}, {"mesh": 0, "translation": [2, 0.5, 0], "scale": [1, -1, 1]}, {"mesh": 1, "translation": [-2, 0.5, 0]},
                {"mesh": 2}, {"mesh": 3, "translation": [0, 0, -2]},
            ]),
        );
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn vertex(position: Vec3, normal: Vec3, uv: Vec2) -> Vertex {
    Vertex { position: position.into(), normal: normal.into(), uv: uv.into(), ..mote_model::primitive("quad", Vec3::ONE, 1).vertices[0] }
}

fn grid(n: u32, size: f32) -> Mesh {
    let v = (0..=n).flat_map(|z| (0..=n).map(move |x| Vec2::new(x as f32, z as f32) / n as f32)).map(|uv| vertex(Vec3::new(uv.x - 0.5, 0.0, uv.y - 0.5) * size, Vec3::Y, uv)).collect();
    let i = (0..n).flat_map(|z| (0..n).flat_map(move |x| { let a = z * (n + 1) + x; [a, a + n + 1, a + 1, a + 1, a + n + 1, a + n + 2] })).collect();
    Mesh::new(v, i)
}

/// 500 leaves around a point.
fn bush() -> Mesh {
    let (mut v, mut i) = (vec![], vec![]);
    for k in 0..500 {
        let a = k as f32 * 2.4;
        let y = 1.0 - k as f32 / 250.0;
        let c = Vec3::new(a.cos() * (1.0 - y * y).sqrt(), y + 1.0, a.sin() * (1.0 - y * y).sqrt());
        let n = v.len() as u32;
        v.extend([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| vertex(c + Vec3::new(x, y, 0.0) * 0.05, Vec3::Z, Vec2::new(x, y))));
        i.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
    }
    Mesh::new(v, i)
}

fn area(m: &Mesh, i: &[u32]) -> f32 {
    i.chunks_exact(3).map(|t| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(m.vertices[i as usize].position));
        (b - a).cross(c - a).length() / 2.0
    }).sum()
}

#[test]
fn simpler_versions_keep_the_shape() {
    let d = Dir::new("shape");
    d.yard();
    let made = sync(&d.0, 3);
    assert!(made.len() == 1 && made[0].result.as_ref().unwrap().contains("triangles, down to"), "{made:?}");
    let w = d.world();
    let m = mote_model::load(&w.assets, "models/yard.gltf").unwrap();
    let mesh = |i: usize| m.meshes[i].parts[0].mesh.clone();
    for (i, least) in [(0, 0.95), (3, 0.9)] {
        let (m, levels) = (mesh(i), &mesh(i).chunks[0].levels);
        assert!(levels.len() >= 3, "{}", levels.len());
        let (mut n, mut error) = (m.indices.len(), 0.0);
        for l in levels {
            assert!(l.indices.len() * 10 <= n * 6 && l.error >= error, "{} of {n}", l.indices.len());
            (n, error) = (l.indices.len(), l.error);
        }
        // Balls stay round and bushes dense.
        let half = &levels[0].indices;
        assert!((area(&m, half) / area(&m, &m.indices) - 1.0).abs() < 1.0 - least, "{} {}", area(&m, half), area(&m, &m.indices));
    }
    // The whole model as one mesh has them too, also the mirrored ball.
    let flat = m.flat.iter().find(|p| p.material.name == "stone").unwrap();
    let level = &flat.mesh.chunks[0].levels[0].indices;
    assert!(level.len() * 4 < flat.mesh.indices.len() * 3);
    let out = level.chunks_exact(3).filter(|t| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(flat.mesh.vertices[i as usize].position));
        a.x > 1.4 && a.x < 2.6 && a.y > 0.1 && (b - a).cross(c - a).dot(a - Vec3::new(2.0, 0.5, 0.0)) < 0.0
    }).count();
    assert_eq!(out, 0, "triangles of the mirrored ball face outwards");
    // The same data written twice is one mesh.
    assert_eq!(mesh(0).id, mesh(1).id);
    assert_ne!(mesh(0).id, mesh(2).id);
}

/// Nothing that is only for the eye changes the game.
#[test]
fn physics_sees_the_whole_model() {
    let d = Dir::new("physics");
    d.yard();
    let shape = |w: &World| mote_model::mesh_loader(w, MeshRef::File("models/yard.gltf")).unwrap();
    let before = shape(&d.world());
    sync(&d.0, 2);
    let w = d.world();
    assert!(!mote_model::load(&w.assets, "models/yard.gltf").unwrap().flat[0].mesh.chunks.is_empty());
    let after = shape(&w);
    assert!(before.positions == after.positions && before.indices == after.indices);
}

#[test]
fn soft_shade_is_under_the_balls() {
    let d = Dir::new("shade");
    d.yard();
    d.toml("shade = [\"models/*\"]\nsimpler = false\n");
    assert!(sync(&d.0, 2)[0].result.as_ref().unwrap().contains("soft shade"));
    let w = d.world();
    let m = mote_model::load(&w.assets, "models/yard.gltf").unwrap();
    let floor = &m.meshes[2].parts[0].mesh;
    let at = |x: f32, z: f32| floor.vertices.iter().min_by(|a, b| { let d = |v: &Vertex| (v.position[0] - x).hypot(v.position[2] - z); d(a).total_cmp(&d(b)) }).unwrap().shade[0];
    assert!(at(0.0, 0.0) < 40 && at(3.8, 3.8) > 250, "{} {}", at(0.0, 0.0), at(3.8, 3.8));
    assert!(at(0.6, 0.0) > at(0.2, 0.0) && at(0.6, 0.0) < 240);
    // Seen from above and below, a ball on the floor is lighter on top. The mirrored one turns that around for a third.
    let ball = &m.meshes[1].parts[0].mesh;
    let pole = |y: f32| ball.vertices.iter().find(|v| (v.position[1] - y).abs() < 0.03).unwrap().shade[0];
    assert!(pole(0.4) > pole(-0.4) + 50, "{} {}", pole(0.4), pole(-0.4));
}

#[test]
fn only_what_changed_is_worked_out() {
    let d = Dir::new("again");
    d.yard();
    assert_eq!(sync(&d.0, 2).len(), 1);
    assert!(sync(&d.0, 2).is_empty());
    // Another buffer beside the same .gltf.
    let bin = d.0.join("models/yard.bin");
    let mut b = std::fs::read(&bin).unwrap();
    b[0] ^= 1;
    std::fs::write(&bin, &b).unwrap();
    let w = d.world();
    assert!(mote_model::load(&w.assets, "models/yard.gltf").unwrap().meshes[0].parts[0].mesh.chunks.is_empty(), "old results are not used");
    let mut maker = Maker::default();
    let mut wait = || (0..1000).find_map(|_| { std::thread::sleep(std::time::Duration::from_millis(10)); maker.poll(&d.0).pop() }).expect("made");
    assert_eq!(wait().model, "models/yard.gltf");
    d.toml("shade = [\"models/yard*\"]\n");
    assert!(wait().result.unwrap().contains("soft shade"));
    // Damage is no trouble.
    let whole = std::fs::read(d.extra()).unwrap();
    for n in [0, 7, 20, 40, whole.len() / 2] {
        std::fs::write(d.extra(), &whole[..n]).unwrap();
        mote_model::invalidate("");
        assert!(mote_model::load(&w.assets, "models/yard.gltf").is_ok());
    }
    std::fs::remove_file(d.0.join("models/yard.gltf")).unwrap();
    sync(&d.0, 1);
    assert!(!d.extra().exists());
}

#[test]
fn far_away_fewer_triangles_are_drawn() {
    let d = Dir::new("draw");
    d.yard();
    sync(&d.0, 2);
    let mut w = d.world();
    let mut r = mote_render::Renderer::new_headless(320, 180).unwrap();
    let mut text = mote_text::TextEngine::new();
    let cam = w.find(w.scene_root(), "Cam").unwrap();
    let mut at = |w: &mut World, z: f32| {
        w.set(cam, "position", Vec3::new(0.0, 1.0, z).into()).unwrap();
        w.step(vec![]);
        r.after_tick(w);
        text.begin_frame();
        r.render(w, &[], &mut text, &Default::default()).unwrap();
        (r.stats().triangles, r.stats().draw_calls)
    };
    let (near, far) = (at(&mut w, 1.5), at(&mut w, 60.0));
    assert!(far.0 * 4 < near.0, "{near:?} {far:?}");
    // Three balls from two meshes in one call; then floor and bush.
    let yard = w.find(w.scene_root(), "Yard").unwrap();
    w.set(yard, "lod_bias", 0.0.into()).unwrap();
    let full = at(&mut w, 60.0);
    assert!(full.0 > near.0 * 9 / 10 && full.1 <= 5, "{full:?}");
}

#[test]
fn mesh_files_get_versions_too() {
    let d = Dir::new("mesh");
    let g = grid(120, 40.0);
    let height = |p: [f32; 3]| [p[0], 0.02 * (p[0].sin() + p[2].cos()), p[2]];
    // One half is another stone to the shader, which it reads out of `uv`.
    let file = |more: Json| {
        let (mut p, mut uv, mut i) = (vec![], vec![], vec![]);
        let mut known = std::collections::HashMap::new();
        for t in g.indices.chunks_exact(3) {
            let left = t.iter().all(|i| g.vertices[*i as usize].position[0] <= 0.0);
            for k in t {
                let v = &g.vertices[*k as usize];
                i.push(*known.entry((*k, left)).or_insert_with(|| {
                    p.push(height(v.position));
                    uv.push([if left { 100.0 } else { 0.0 }, 0.0]);
                    p.len() - 1
                }));
            }
        }
        let mut o = json!({"positions": p, "uvs": uv, "indices": i});
        o.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        o.to_string()
    };
    std::fs::write(d.0.join("models/cave.mesh"), file(json!({}))).unwrap();
    std::fs::write(d.0.join("models/own.mesh"), file(json!({"far": [{"count": 30, "off": 1.0}]}))).unwrap();
    let made = sync(&d.0, 3);
    assert!(made.len() == 1 && made[0].model == "models/cave.mesh" && made[0].result.as_ref().unwrap().contains("28800 triangles, down to"), "{made:?}");
    let w = d.world();
    let m = mote_model::custom(&w, "models/cave.mesh").unwrap();
    assert!(m.chunks.len() >= 3 && m.least() * 10 < 28800, "{} {}", m.chunks.len(), m.least());
    for t in m.chunks.iter().flat_map(|c| &c.levels).flat_map(|l| l.indices.chunks_exact(3)) {
        assert!(t.iter().all(|i| m.vertices[*i as usize].uv == m.vertices[t[0] as usize].uv), "stones are mixed");
    }
    let own = mote_model::custom(&w, "models/own.mesh").unwrap();
    assert!(own.chunks.len() == 1 && own.chunks[0].levels[0].indices.len() == 30);
    // Nothing is worked out twice.
    assert_eq!(sync(&d.0, 3), []);
}
