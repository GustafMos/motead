//! What every model of the kit promises: it can be read, is the same each time, and says what is wrong with a description.

use mote_kit::build;

fn kinds() -> Vec<String> {
    let mut all: Vec<String> = [
        r#"{"kind": "house"}"#,
        r#"{"kind": "house", "seed": 3, "shop": true, "tower": {"corner": "front-right"}, "ivy": 0.4, "lit": 0.5}"#,
        r#"{"kind": "house", "seed": 4, "collapse": 0.5}"#,
        r#"{"kind": "house", "seed": 5, "roof": {"shape": "none"}, "storeys": 3}"#,
        r#"{"kind": "house", "seed": 6, "roof": {"shape": "flat"}}"#,
        r#"{"kind": "rubble"}"#,
        r#"{"kind": "weapon"}"#,
        r#"{"kind": "weapon", "what": "rifle"}"#,
        r##"{"kind": "person", "coat": 1.2, "hat": "#333333", "hat_style": "brim", "pack": "#665533"}"##,
        r#"{"kind": "person", "age": "child", "dead": true}"#,
        r#"{"kind": "person", "age": "baby", "dead": 0.8}"#,
        r#"{"kind": "person", "age": "old", "gas_mask": true, "fingers": false, "triangles": 1000}"#,
        r#"{"kind": "person", "fingers": "few", "triangles": 1500}"#,
        r##"{"kind": "person", "age": "old", "glasses": "#222222"}"##,
    ].map(String::from).into();
    all.extend([
        r#"{"kind": "animal", "breed": "noriker", "triangles": 1500, "texture": 256}"#,
        r#"{"kind": "animal", "species": "dog", "seed": 5, "dead": true, "triangles": 800, "texture": 128}"#,
        r#"{"kind": "animal", "species": "cat", "age": "young", "dead": true, "texture": 256}"#,
        r#"{"kind": "animal", "species": "horse", "age": "young", "triangles": 400, "texture": 128}"#,
    ].map(String::from));
    all.extend(["bohemian", "alpine", "coast"].map(|s| format!(r#"{{"kind": "house", "style": "{s}", "width": 8, "depth": 7}}"#)));
    all.extend(["worker", "farmer", "farmer-woman", "town", "town-woman", "refugee", "partisan", "soldier", "nurse"].map(|o| format!(r#"{{"kind": "person", "outfit": "{o}"}}"#)));
    all.extend(["left-arm", "right-arm", "left-leg", "right-leg"].map(|l| format!(r#"{{"kind": "person", "seed": 9, "without": "{l}"}}"#)));
    all
}

/// The JSON part of the file.
fn head(glb: &[u8]) -> serde_json::Value {
    assert_eq!(&glb[..4], b"glTF");
    assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
    let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&glb[20..20 + n]).unwrap()
}

#[test]
fn every_kind_can_be_read_and_is_the_same_each_time() {
    std::thread::scope(|s| {
        for text in kinds() {
            s.spawn(move || {
                let a = build(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
                assert!(a == build(&text).unwrap(), "{text} differs from run to run");
                let j = head(&a);
                assert!(!j["meshes"].as_array().unwrap().is_empty());
                // Every place is a number, and nothing is far away.
                for x in j["accessors"].as_array().unwrap().iter().filter_map(|x| x.get("min").zip(x.get("max"))) {
                    for v in [x.0, x.1].iter().flat_map(|v| v.as_array().unwrap()) {
                        assert!(v.as_f64().is_some_and(|v| v.abs() < 100.0), "{text}: {v}");
                    }
                }
                let files = mote_core::MemoryAssets::default();
                files.0.borrow_mut().insert("a.glb".into(), a.into());
                let model = mote_model::parse(&files, "a.glb").unwrap_or_else(|e| panic!("{text}: {e}"));
                assert!(!model.parts(None).unwrap().is_empty());
            });
        }
    });
}

#[test]
fn repeated_pieces_share_a_mesh() {
    let j = head(&build(r#"{"kind": "house", "seed": 2}"#).unwrap());
    let (nodes, meshes) = (j["nodes"].as_array().unwrap(), j["meshes"].as_array().unwrap());
    let drawn = nodes.iter().filter(|n| n.get("mesh").is_some()).count();
    assert!(drawn > meshes.len() * 5, "{drawn} pieces from {} meshes", meshes.len());
}

#[test]
fn people_have_the_bones_of_animation_packs() {
    let j = head(&build(r#"{"kind": "person"}"#).unwrap());
    let names: Vec<&str> = j["nodes"].as_array().unwrap().iter().filter_map(|n| n["name"].as_str()).collect();
    for bone in ["Hips", "Spine", "Chest", "UpperChest", "Neck", "Head", "LeftUpperArm", "LeftLowerArm", "LeftHand", "RightUpperLeg", "RightLowerLeg", "RightFoot", "LeftIndexProximal", "RightThumbDistal"] {
        assert!(names.contains(&bone), "{bone} is missing");
    }
    assert_eq!(j["skins"].as_array().unwrap().len(), 1);
}

/// Moves are made for one body. On a wide one they let the arms hang inside the hips, so its arms are held away.
#[test]
fn wide_bodies_hold_their_arms_away() {
    let away = |text: &str| {
        let j = head(&mote_kit::build(&format!(r#"{{"kind": "person", "outfit": "nurse", "figure": 0.5, "triangles": 1000, "fingers": false, {text}}}"#)).unwrap());
        let of = |name: &str| j["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).unwrap()["extras"]["spread"].as_f64().unwrap_or(0.0);
        assert_eq!(of("LeftUpperArm"), of("RightUpperArm"));
        of("LeftUpperArm")
    };
    let (thin, wide) = (away(r#""weight": -0.6, "hips": -1"#), away(r#""weight": 0.7, "hips": 1, "shoulders": -1"#));
    assert!(wide > 0.1 && wide <= 0.25 && thin < wide * 0.6, "{thin} {wide}");
}

/// What hangs behind of a coat has bones that a move can turn; trousers need none.
#[test]
fn a_coat_has_bones_behind() {
    let of = |text: &str| head(&mote_kit::build(text).unwrap());
    let has = |j: &serde_json::Value| ["CoatBack", "LeftCoatBack", "RightCoatBack", "CoatHem", "LeftCoatHem", "RightCoatHem"].iter().filter(|n| j["nodes"].as_array().unwrap().iter().any(|x| x["name"] == **n)).count();
    let coat = of(r##"{"kind": "person", "coat": 1.2, "triangles": 2500}"##);
    assert_eq!(has(&coat), 6);
    assert_eq!(coat["skins"][0]["joints"].as_array().unwrap().len() as u64, coat["accessors"][coat["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize]["count"].as_u64().unwrap());
    assert_eq!(has(&of(r##"{"kind": "person", "figure": "man", "triangles": 2500}"##)), 0);
}

#[test]
fn a_missing_leg_keeps_its_bones() {
    let bones = |t: &str| head(&build(t).unwrap())["skins"][0]["joints"].as_array().unwrap().len();
    assert_eq!(bones(r#"{"kind": "person", "without": "left-leg"}"#), bones(r#"{"kind": "person"}"#));
}

#[test]
fn a_person_keeps_to_the_triangles_and_can_have_a_moving_face() {
    let j = head(&build(r#"{"kind": "person", "triangles": 2500, "faces": true}"#).unwrap());
    assert!((2400..=2550).contains(&triangles(&j).iter().sum::<u64>()), "{:?} triangles", triangles(&j));
    // The face is what moves: its shapes are on the head, the body has none.
    let face = j["meshes"].as_array().unwrap().iter().find(|m| m["name"] == "head").unwrap();
    let names = face["extras"]["targetNames"].as_array().unwrap();
    assert_eq!(names.len(), face["primitives"][0]["targets"].as_array().unwrap().len());
    assert_eq!(names.len(), 52);
    assert!(names.iter().any(|n| n == "jawOpen"));
    assert!(j["meshes"][0]["primitives"][0].get("targets").is_none());
}

/// A head for close up: the same bones, few shapes, and hairs that throw no shadow.
#[test]
fn a_portrait_fits_the_usual_body() {
    let of = |more: &str| head(&mote_kit::build(&format!(r#"{{"kind": "person", "seed": 3, "triangles": 6000{more}}}"#)).unwrap());
    let (usual, near) = (of(""), of(r#", "portrait": true"#));
    let bones = |j: &serde_json::Value| j["skins"][0]["joints"].as_array().unwrap().iter().map(|i| j["nodes"][i.as_u64().unwrap() as usize]["name"].clone()).collect::<Vec<_>>();
    assert_eq!(bones(&usual), bones(&near));
    let face = near["meshes"].as_array().unwrap().iter().find(|m| m["name"] == "head").unwrap();
    let names = face["extras"]["targetNames"].as_array().unwrap();
    for shape in ["jawOpen", "eyeBlink", "eyeLookRight", "mouthSmileLeft", "browInnerUp"] {
        assert!(names.iter().any(|n| n == shape), "{shape} is missing");
    }
    let strands = near["nodes"].as_array().unwrap().iter().find(|n| n["name"] == "strands").unwrap();
    assert_eq!(strands["extras"]["casts"], false);
    // Locks with a picture that has holes, so that they end in single hairs. The usual body has none of it.
    let has = |j: &serde_json::Value, name: &str| j["meshes"].as_array().unwrap().iter().any(|m| m["name"] == name);
    let part = &near["meshes"].as_array().unwrap().iter().find(|m| m["name"] == "hair").unwrap()["primitives"][0];
    assert_eq!(near["materials"][part["material"].as_u64().unwrap() as usize]["alphaMode"], "MASK");
    assert!(!has(&usual, "hair"));
}

/// Hairstyles have locks up close, plaits aside, and a beard goes along with the chin.
#[test]
fn hair_up_close_is_made_of_locks() {
    let of = |more: &str| head(&mote_kit::build(&format!(r#"{{"kind": "person", "seed": 5, "hat": null, "triangles": 6000, "portrait": true, {more}}}"#)).unwrap());
    let many = |j: &serde_json::Value, name: &str| j["meshes"].as_array().unwrap().iter().position(|m| m["name"] == name).map_or(0, |i| triangles(j)[i]);
    for style in ["short", "long", "curls"] {
        let n = many(&of(&format!(r#""hair_style": "{style}""#)), "hair");
        assert!((1000..40_000).contains(&n), "{style} has {n} triangles");
    }
    assert_eq!(many(&of(r#""hair_style": "rows""#), "hair"), 0);
    // The little that a headscarf shows is parted and combed back: locks, and no single hairs that would hang through the cloth.
    let below = head(&mote_kit::build(r##"{"kind": "person", "seed": 102, "figure": "woman", "hat": "#8c3f33", "hat_style": "headscarf", "triangles": 6000, "portrait": true}"##).unwrap());
    assert!((100..20_000).contains(&many(&below, "hair")) && many(&below, "strands") == 0);
    let beard = of(r#""figure": "man", "beard": "full""#);
    let mesh = beard["meshes"].as_array().unwrap().iter().find(|m| m["name"] == "beard").unwrap();
    assert!(mesh["extras"]["targetNames"].as_array().unwrap().iter().any(|n| n == "jawOpen"));
}

/// How many triangles each mesh has.
fn triangles(j: &serde_json::Value) -> Vec<u64> {
    j["meshes"].as_array().unwrap().iter().map(|m| m["primitives"].as_array().unwrap().iter().map(|p| j["accessors"][p["indices"].as_u64().unwrap() as usize]["count"].as_u64().unwrap() / 3).sum()).collect()
}

#[test]
fn a_person_is_a_body_and_a_painted_head_at_any_size() {
    // A crowd swaps the near model for the far one: both need the same meshes and parts.
    for (most, picture) in [(24_000u64, 320_000u64), (8000, 80_000), (2500, 8_000), (1000, 4_000)] {
        for more in ["", r#", "figure": "man", "age": "old", "hat": null"#, r#", "age": "baby", "dead": 0.7"#, r#", "gas_mask": true"#, r##", "glasses": "#222222""##] {
            let j = head(&build(&format!(r#"{{"kind": "person", "seed": 5, "triangles": {most}{more}}}"#)).unwrap());
            let meshes = j["meshes"].as_array().unwrap();
            assert_eq!(meshes.iter().map(|m| m["name"].as_str().unwrap()).collect::<Vec<_>>(), ["body", "head"], "{most}{more}");
            assert!(meshes.iter().all(|m| m["primitives"].as_array().unwrap().len() == 1));
            let all = triangles(&j).iter().sum::<u64>();
            assert!(all <= most + most / 50 && all >= most / 2, "{all} of {most}{more}");
            // The picture of the head is the last one, and small enough to be sent fifty times.
            let image = j["images"].as_array().unwrap().last().unwrap();
            let bytes = j["bufferViews"][image["bufferView"].as_u64().unwrap() as usize]["byteLength"].as_u64().unwrap();
            assert!(bytes < picture, "{bytes} bytes of picture at {most}{more}");
        }
    }
}

#[test]
fn a_head_has_no_stray_points_and_no_empty_triangles() {
    for text in [r#"{"kind": "person", "seed": 20, "outfit": "town-woman"}"#, r#"{"kind": "person", "seed": 8, "figure": "man", "beard": "full", "hat": null}"#, r#"{"kind": "person", "seed": 3, "age": "child", "hair_style": "long"}"#] {
        let glb = build(text).unwrap();
        let j = head(&glb);
        let start = 20 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize + 8;
        let bytes = |a: &serde_json::Value| { let v = &j["bufferViews"][a["bufferView"].as_u64().unwrap() as usize]; &glb[start + v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize..] };
        let part = &j["meshes"].as_array().unwrap().iter().find(|m| m["name"] == "head").unwrap()["primitives"][0];
        let (pa, ia) = (&j["accessors"][part["attributes"]["POSITION"].as_u64().unwrap() as usize], &j["accessors"][part["indices"].as_u64().unwrap() as usize]);
        let wide = ia["componentType"] == 5125;
        let p: Vec<[f32; 3]> = bytes(pa).chunks(12).take(pa["count"].as_u64().unwrap() as usize).map(|c| [0, 4, 8].map(|o| f32::from_le_bytes(c[o..o + 4].try_into().unwrap()))).collect();
        let i: Vec<usize> = bytes(ia).chunks(if wide { 4 } else { 2 }).take(ia["count"].as_u64().unwrap() as usize).map(|c| if wide { u32::from_le_bytes(c.try_into().unwrap()) as usize } else { u16::from_le_bytes(c.try_into().unwrap()) as usize }).collect();
        let mut used = vec![false; p.len()];
        let (mut least, mut sharp) = (f32::MAX, 0);
        for t in i.chunks(3) {
            t.iter().for_each(|&v| used[v] = true);
            let at = |k: usize| glam::Vec3::from_array(p[t[k]]);
            let (a, b, c) = (at(0).distance(at(1)), at(1).distance(at(2)), at(2).distance(at(0)));
            let area = (at(1) - at(0)).cross(at(2) - at(0)).length() / 2.0;
            least = least.min(area);
            // A sliver is far longer than it is high.
            if area * 2.0 / a.max(b).max(c) < a.max(b).max(c) * 0.02 { sharp += 1 }
        }
        assert!(used.iter().all(|&u| u), "points that no triangle uses: {text}");
        assert!(least > 1e-10, "an empty triangle: {text}");
        assert!(sharp * 50 < i.len() / 3, "{sharp} slivers of {}: {text}", i.len() / 3);
    }
}

#[test]
fn an_outfit_gives_way_to_the_description() {
    let hat = r##"{"kind": "person", "outfit": "town", "figure": "man"}"##;
    let bare = r##"{"kind": "person", "outfit": "town", "figure": "man", "hat": null}"##;
    assert!(build(hat).unwrap() != build(bare).unwrap());
    let e = build("{\n \"kind\": \"person\",\n \"outfit\": \"king\"\n}").unwrap_err();
    assert_eq!(e.line, 3);
    assert!(e.message.contains("king") && e.message.contains("partisan"), "{}", e.message);
}

#[test]
fn a_style_gives_way_to_the_description() {
    let plain = build(r#"{"kind": "house", "style": "coast", "width": 6, "depth": 6}"#).unwrap();
    let own = build(r##"{"kind": "house", "style": "coast", "width": 6, "depth": 6, "roof": {"tiles": "slate"}}"##).unwrap();
    assert!(plain != own);
    let j = head(&build(r#"{"kind": "house", "style": "alpine", "width": 6, "depth": 6, "balcony": false}"#).unwrap());
    assert!(!j["nodes"].as_array().unwrap().iter().any(|n| n["name"] == "balcony"));
}

#[test]
fn mistakes_name_their_line() {
    for (text, line, word) in [
        ("{\n \"kind\": \"house\",\n \"widht\": 5\n}", 3, "widht"),
        ("{\n \"kind\": \"house\",\n \"width\": 500\n}", 3, "width"),
        ("{\n \"kind\": \"house\",\n\n \"plaster\": \"red\"\n}", 4, "color"),
        ("{\n \"kind\": \"castle\"\n}", 2, "castle"),
        ("{\n \"seed\": 1\n}", 1, "kind"),
        ("{\n \"kind\": \"person\",\n \"height\": 9\n}", 3, "height"),
        ("{\n \"kind\": \"house\",\n \"style\": \"french\"\n}", 3, "french"),
        ("{\n \"kind\": \"animal\",\n \"breed\": \"lion\"\n}", 3, "lion"),
        ("{\n \"kind\": \"animal\",\n \"species\": \"cat\",\n \"breed\": \"hound\"\n}", 4, "another species"),
        ("{\n \"kind\": \"animal\",\n \"species\": \"cat\",\n \"coat\": \"plaid\"\n}", 4, "plaid"),
        ("{\n \"kind\": \"house\"\n", 2, "EOF"),
    ] {
        let e = build(text).expect_err(text);
        assert!(e.line.abs_diff(line) <= usize::from(word == "EOF"), "{text}: line {} and not {line}", e.line);
        assert!(e.message.contains(word), "{text}: {}", e.message);
    }
}

#[test]
fn animals_bring_their_moves_and_differ() {
    let names = |t: &str| head(&build(t).unwrap())["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let dog = names(r#"{"kind": "animal", "species": "dog", "dead": true, "triangles": 500, "texture": 128}"#);
    for m in ["Idle", "Walk", "Trot", "Run", "Eat", "Sit", "Lie", "Attack", "Die", "DeadIdle", "DeadWalk"] {
        assert!(dog.iter().any(|n| n == m), "{m} is missing");
    }
    assert!(!names(r#"{"kind": "animal", "species": "horse", "triangles": 500, "texture": 128}"#).contains(&"Sit".to_string()));
    // Farm and wild animals, also young ones and those that have died.
    for of in ["cow", "pig", "sheep", "goat", "deer", "hare"] {
        for more in ["", r#", "age": "young""#, r#", "dead": true"#] {
            let has = names(&format!(r#"{{"kind": "animal", "species": "{of}", "triangles": 500, "texture": 128{more}}}"#));
            assert!(has.contains(&"Eat".to_string()) && !has.contains(&"Sit".to_string()), "{of}{more}");
        }
    }
    // The big ones threaten before they attack.
    for (of, sits) in [("bison", false), ("bear", true)] {
        for more in ["", r#", "age": "young""#, r#", "dead": true"#] {
            let has = names(&format!(r#"{{"kind": "animal", "species": "{of}", "triangles": 500, "texture": 128{more}}}"#));
            assert!(has.contains(&"Threat".to_string()) && has.contains(&"Sit".to_string()) == sits, "{of}{more}");
        }
    }
    let one = |seed: u32| build(&format!(r#"{{"kind": "animal", "breed": "house-cat", "seed": {seed}, "triangles": 500, "texture": 128}}"#)).unwrap();
    assert!(one(1) != one(2));
}

/// Hands are never made simpler with the rest: a few triangles for a whole person used to leave splinters of them.
#[test]
fn hands_keep_five_fingers() {
    for (triangles, least) in [(2500, 180), (12000, 700)] {
        let files = mote_core::MemoryAssets::default();
        files.0.borrow_mut().insert("a.glb".into(), build(&format!(r#"{{"kind": "person", "outfit": "town", "fingers": true, "triangles": {triangles}}}"#)).unwrap().into());
        let model = mote_model::parse(&files, "a.glb").unwrap();
        let skin = &model.skins[0];
        let names: Vec<&str> = skin.joints.iter().map(|j| model.nodes[*j].name.as_str()).collect();
        let mut of_hand = 0;
        for finger in ["Thumb", "Index", "Middle", "Ring", "Little"] {
            let tip = format!("Left{finger}Distal");
            let bone = names.iter().position(|n| *n == tip).unwrap() as u32;
            let n = held(&model, bone);
            assert!(n >= 5, "{tip} has {n} corners of triangles with {triangles} triangles");
        }
        for (i, n) in names.iter().enumerate() {
            if n.starts_with("Left") && ["Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|p| n.contains(p)) { of_hand += held(&model, i as u32) / 3; }
        }
        assert!(of_hand >= least, "a hand of {of_hand} triangles with {triangles}");
    }
}

#[test]
fn bare_shins_reach_the_feet() {
    let files = mote_core::MemoryAssets::default();
    files.0.borrow_mut().insert("a.glb".into(), build(r#"{"kind": "person", "outfit": "worker", "barefoot": true, "triangles": 2500}"#).unwrap().into());
    let model = mote_model::parse(&files, "a.glb").unwrap();
    let mesh = &model.meshes.iter().find(|m| m.name == "body").unwrap().parts[0].mesh;
    for y in [0.15, 0.2, 0.25, 0.3] {
        let through = mesh.indices.chunks(3).filter(|t| t.iter().any(|&i| mesh.vertices[i as usize].position[1] < y) && t.iter().any(|&i| mesh.vertices[i as usize].position[1] > y)).count();
        assert!(through >= 6, "{through} triangles at {y} m");
    }
}

/// The strap over a thick coat used to lose its outer side in the middle of the back, and the coat showed through.
#[test]
fn a_strap_crosses_the_whole_back_of_a_coat() {
    let files = mote_core::MemoryAssets::default();
    files.0.borrow_mut().insert("a.glb".into(), build(r##"{"kind": "person", "outfit": "farmer", "figure": "man", "age": "adult", "seed": 48, "height": 1.78, "muscle": 0.6, "weight": -0.2, "jacket": "#d8ccb0", "coat": 0.8, "vest": "#2b2430", "boots": true, "strap": "#ff0000", "triangles": 16000, "fingers": false}"##).unwrap().into());
    let model = mote_model::parse(&files, "a.glb").unwrap();
    let mesh = &model.meshes.iter().find(|m| m.name == "body").unwrap().parts[0].mesh;
    for height in [1.10, 1.15, 1.20, 1.25, 1.30, 1.35] {
        let seen: f32 = mesh.indices.chunks(3).map(|t| {
            let v = [0, 1, 2].map(|i| &mesh.vertices[t[i] as usize]);
            let red = v.iter().all(|v| v.color[0] > 50 && v.color[1] < v.color[0] / 10);
            let p = v.map(|v| mote_core::glam::Vec3::from(v.position));
            let (n, y) = ((p[1] - p[0]).cross(p[2] - p[0]) / 2.0, (p[0].y + p[1].y + p[2].y) / 3.0);
            if red && (y - height).abs() < 0.05 { (-n.z).max(0.0) } else { 0.0 }
        }).sum();
        assert!(seen > 0.002, "{seen} square metres of strap around {height} m");
    }
}

/// How many corners of triangles belong to a bone more than to any other.
fn held(model: &mote_model::Model, bone: u32) -> usize {
    let mesh = &model.meshes.iter().find(|m| m.name == "body").unwrap().parts[0].mesh;
    mesh.indices.iter().filter(|&&i| {
        let s = mesh.skin[i as usize];
        let most = (0..4).max_by(|&a, &b| s.weights[a].total_cmp(&s.weights[b])).unwrap();
        s.joints[most] as u32 == bone
    }).count()
}

/// An arm that is held out does not pull a waistcoat along: it hung like a tent from the elbow, and the shirt came through.
#[test]
fn a_raised_arm_leaves_the_cloth_at_the_side() {
    use mote_core::glam::{Quat, Vec3};
    for (outfit, triangles) in [("farmer", 2500), ("farmer", 12000), ("worker", 2500)] {
        let files = mote_core::MemoryAssets::default();
        files.0.borrow_mut().insert("a.glb".into(), build(&format!(r#"{{"kind": "person", "outfit": "{outfit}", "age": "adult", "seed": 5, "triangles": {triangles}}}"#)).unwrap().into());
        let model = mote_model::parse(&files, "a.glb").unwrap();
        let node = |n: &str| model.nodes.iter().position(|x| x.name == n).unwrap();
        let rest = model.rest_pose();
        let shoulder = model.globals(&rest)[node("LeftUpperArm")].w_axis.truncate();
        let mut pose = rest.clone();
        pose.locals[node("LeftUpperArm")].r = Quat::from_rotation_arc(Vec3::X, Vec3::Z);
        let part = &model.meshes.iter().find(|m| m.name == "body").unwrap().parts[0].mesh;
        let at = |pose: &mote_model::Pose| {
            let j = model.joint_matrices(0, &model.globals(pose));
            part.vertices.iter().zip(&part.skin).map(|(v, s)| (0..4).map(|i| j[s.joints[i] as usize].transform_point3(v.position.into()) * s.weights[i]).sum::<Vec3>()).collect::<Vec<_>>()
        };
        // Off the arm, and a hand's breadth and more below the armpit.
        let (before, after) = (at(&rest), at(&pose));
        let side = |p: &Vec3| p.x > 0.0 && p.x < shoulder.x + 0.1 && p.y < shoulder.y - 0.12 && p.y > shoulder.y - 0.35;
        let most = before.iter().zip(&after).filter(|(p, _)| side(p)).map(|(p, q)| p.distance(*q)).fold(0.0f32, f32::max);
        assert!(most < 0.015, "{outfit} with {triangles} triangles: the cloth at the side moves by {:.0} mm", most * 1000.0);
    }
}

/// With few bones the forefinger follows the middle one, whose joints lie further out: its end used to fold over. The little
/// finger is too short to follow another and has bones of its own.
#[test]
fn a_finger_that_follows_bends_where_its_neighbour_does() {
    let files = mote_core::MemoryAssets::default();
    files.0.borrow_mut().insert("a.glb".into(), build(r#"{"kind": "person", "outfit": "town", "fingers": "few", "triangles": 12000}"#).unwrap().into());
    let model = mote_model::parse(&files, "a.glb").unwrap();
    let skin = &model.skins[0];
    let bone = |name: &str| skin.joints.iter().position(|j| model.nodes[*j].name == name).unwrap();
    let (joint, end) = (bone("LeftMiddleIntermediate"), bone("LeftMiddleDistal"));
    assert!(bone("LeftLittleDistal") != bone("LeftRingDistal"));
    let at = |b: usize| skin.inverse[b].inverse().w_axis.truncate();
    let way = (at(end) - at(joint)).normalize();
    let mut behind = 0.0f32;
    for part in model.meshes.iter().flat_map(|m| &m.parts) {
        for (v, s) in part.mesh.vertices.iter().zip(&part.mesh.skin) {
            if (0..4).any(|i| s.joints[i] as usize == end && s.weights[i] > 0.5) { behind = behind.max((at(end) - mote_core::glam::Vec3::from(v.position)).dot(way)); }
        }
    }
    assert!(behind < 0.004, "{behind} m before the joint hangs on what is behind it");
}
