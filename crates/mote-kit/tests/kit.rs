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

#[test]
fn a_missing_leg_keeps_its_bones() {
    let bones = |t: &str| head(&build(t).unwrap())["skins"][0]["joints"].as_array().unwrap().len();
    assert_eq!(bones(r#"{"kind": "person", "without": "left-leg"}"#), bones(r#"{"kind": "person"}"#));
}

#[test]
fn a_person_keeps_to_the_triangles_and_can_have_a_moving_face() {
    let j = head(&build(r#"{"kind": "person", "triangles": 2500, "faces": true}"#).unwrap());
    let part = &j["meshes"][0]["primitives"][0];
    let points = j["accessors"][part["indices"].as_u64().unwrap() as usize]["count"].as_u64().unwrap();
    assert!((1500..=2600).contains(&(points / 3)), "{} triangles", points / 3);
    let names = j["meshes"][0]["extras"]["targetNames"].as_array().unwrap();
    assert_eq!(names.len(), part["targets"].as_array().unwrap().len());
    assert_eq!(names.len(), 52);
    assert!(names.iter().any(|n| n == "jawOpen"));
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
    for of in ["cow", "pig", "sheep", "goat", "deer"] {
        for more in ["", r#", "age": "young""#, r#", "dead": true"#] {
            let has = names(&format!(r#"{{"kind": "animal", "species": "{of}", "triangles": 500, "texture": 128{more}}}"#));
            assert!(has.contains(&"Eat".to_string()) && !has.contains(&"Sit".to_string()), "{of}{more}");
        }
    }
    let one = |seed: u32| build(&format!(r#"{{"kind": "animal", "breed": "house-cat", "seed": {seed}, "triangles": 500, "texture": 128}}"#)).unwrap();
    assert!(one(1) != one(2));
}
