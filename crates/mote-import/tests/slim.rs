//! A plate with waves becomes nearly flat, and its normal map still shows them.

use mote_core::glam::{Vec2, Vec3};
use mote_core::AssetSource;
use mote_import::slim::{command, slim};
use mote_model::{save, Image, Model};
use serde_json::json;
use std::sync::Arc;

struct One(Vec<u8>);
impl AssetSource for One {
    fn read(&self, _: &str) -> Option<Arc<[u8]>> {
        Some(self.0.clone().into())
    }
    fn list(&self) -> Vec<String> {
        vec![]
    }
}

fn height(x: f32, z: f32) -> f32 {
    0.004 * ((x * 30.0).sin() + (z * 30.0).cos())
}

fn normal(x: f32, z: f32) -> Vec3 {
    Vec3::new(-0.12 * (x * 30.0).cos(), 1.0, 0.12 * (z * 30.0).sin()).normalize()
}

/// A plate of one metre, red on the left and blue on the right; its picture is there `times` times.
fn plate(times: f32) -> Vec<u8> {
    let n = 60u32;
    let (mut p, mut nn, mut uv) = (vec![], vec![], vec![]);
    for (x, z) in (0..=n).flat_map(|z| (0..=n).map(move |x| (x as f32 / n as f32, z as f32 / n as f32))) {
        p.extend([x, height(x, z), z]);
        nn.extend(normal(x, z).to_array());
        uv.extend([x * times, z * times]);
    }
    let i: Vec<u32> = (0..n).flat_map(|z| (0..n).flat_map(move |x| { let a = z * (n + 1) + x; [a, a + n + 1, a + 1, a + 1, a + n + 1, a + n + 2] })).collect();
    let side = 256u32;
    let raw: Vec<u8> = (0..side * side).flat_map(|k| if k % side < side / 2 { [200u8, 10, 10] } else { [10, 10, 200] }).collect();
    let mut png = std::io::Cursor::new(vec![]);
    image::write_buffer_with_format(&mut png, &raw, side, side, image::ExtendedColorType::Rgb8, image::ImageFormat::Png).unwrap();
    let mut bin = vec![];
    let mut views = vec![];
    let bytes = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    for d in [bytes(&p), bytes(&nn), bytes(&uv), i.iter().flat_map(|i| i.to_le_bytes()).collect(), png.into_inner()] {
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": d.len()}));
        bin.extend(d);
        bin.resize(bin.len().next_multiple_of(4), 0);
    }
    let count = p.len() / 3;
    let mut text = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}, "indices": 3, "material": 0}]}],
        "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}], "textures": [{"source": 0}], "images": [{"bufferView": 4, "mimeType": "image/png"}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": count, "type": "VEC3", "min": [0, -0.01, 0], "max": [1, 0.01, 1]},
            {"bufferView": 1, "componentType": 5126, "count": count, "type": "VEC3"}, {"bufferView": 2, "componentType": 5126, "count": count, "type": "VEC2"},
            {"bufferView": 3, "componentType": 5125, "count": i.len(), "type": "SCALAR"},
        ],
        "bufferViews": views, "buffers": [{"byteLength": bin.len()}],
    }).to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    out.extend([2, 28 + text.len() as u32 + bin.len() as u32, text.len() as u32].iter().flat_map(|n: &u32| n.to_le_bytes()));
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

/// Normal and color at the middle of every large enough triangle: what the shader makes of it, and where that is.
fn seen(glb: &[u8]) -> Vec<(Vec3, Vec3, [u8; 4])> {
    let m: Model = mote_model::parse(&One(glb.to_vec()), "a.glb").unwrap();
    let file = save::Glb::open(glb).unwrap();
    let picture = |t: &serde_json::Value| {
        let source = &file.doc["textures"][t["index"].as_u64().unwrap() as usize]["source"];
        Image::decode(file.bytes(&file.doc["images"][source.as_u64().unwrap() as usize]["bufferView"]).unwrap()).unwrap()
    };
    let material = &file.doc["materials"][0];
    let (map, color) = (picture(&material["normalTexture"]), picture(&material["pbrMetallicRoughness"]["baseColorTexture"]));
    let look = |i: &Image, uv: Vec2| { let at = ((uv.y * i.height as f32) as usize * i.width as usize + (uv.x * i.width as f32) as usize) * 4; [i.rgba[at], i.rgba[at + 1], i.rgba[at + 2], 255] };
    let mesh = &m.meshes[0].parts[0].mesh;
    mesh.indices.chunks_exact(3).filter_map(|t| {
        let v = [t[0], t[1], t[2]].map(|i| &mesh.vertices[i as usize]);
        let p = v.map(|v| Vec3::from(v.position));
        if (p[1] - p[0]).cross(p[2] - p[0]).length() < 0.002 {
            return None;
        }
        let mix = |f: &dyn Fn(usize) -> Vec3| (f(0) + f(1) + f(2)) / 3.0;
        let uv = mix(&|k| Vec2::from(v[k].uv).extend(0.0)).truncate();
        let n = mix(&|k| v[k].normal.into()).normalize();
        let t = mix(&|k| Vec3::from_slice(&v[k].tangent[..3]));
        let t = (t - n * n.dot(t)).normalize();
        let b = n.cross(t) * v[0].tangent[3];
        let c = look(&map, uv).map(|c| c as f32 / 127.5 - 1.0);
        Some((mix(&|k| p[k]), (t * c[0] + b * c[1] + n * c[2]).normalize(), look(&color, uv)))
    }).collect()
}

#[test]
fn waves_go_into_the_normal_map() {
    // Once with the picture as it lies, and once painted anew, because it repeats.
    for times in [1.0, 2.0] {
        let glb = plate(times);
        assert_eq!(save::triangles(&glb[..]), Some((7200, false)));
        let s = slim(&glb, 0.007).unwrap();
        assert!(s.after * 5 < s.before && s.baked == 1 && s.off < 0.01, "{} of {}, {} off", s.after, s.before, s.off);
        assert_eq!(save::triangles(&s.glb[..]), Some((s.after, true)));
        let seen = seen(&s.glb);
        assert!(seen.len() > 10, "{}", seen.len());
        for (p, n, c) in &seen {
            let off = n.angle_between(normal(p.x, p.z)).to_degrees();
            assert!(off < 3.0, "{times}: {off} degrees at {p}");
            let u = (p.x * times).fract();
            if (u - 0.5).abs() > 0.05 && u > 0.05 && u < 0.95 {
                assert!((c[0] > c[2]) == (u < 0.5), "{times}: {c:?} at {p}");
            }
        }
        assert!(slim(&s.glb, 0.007).unwrap_err().contains("before"));
    }
}

#[test]
fn files_change_in_place() {
    let f = std::env::temp_dir().join(format!("mote-slim-{}.glb", std::process::id()));
    std::fs::write(&f, plate(1.0)).unwrap();
    let told = command(&["error=0.007".into(), f.to_string_lossy().into(), "missing.glb".into()]).unwrap();
    assert!(told[0].contains("before 7200") && told[1].contains("left as it is"), "{told:?}");
    assert!(save::triangles(std::fs::File::open(&f).unwrap()).unwrap().1);
    std::fs::remove_file(f).unwrap();
}
