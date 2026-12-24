//! What can be put into a scene: the project's scenes, models and pictures, or what `shelf.json` says.

use crate::Session;
use mote_collapse::Set;
use serde_json::{json, Map, Value as Json};

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub name: String,
    pub group: String,
    /// Node type or `.scene` file.
    pub what: String,
    pub props: Map<String, Json>,
}

#[derive(Default)]
pub struct Shelf {
    /// Node that takes new things; the root of the scene when empty.
    pub into: String,
    pub things: Vec<Thing>,
    pub problem: String,
}

/// The list of things that a project wrote itself.
pub const FILE: &str = "shelf.json";

pub fn read(s: &Session, flat: bool) -> Shelf {
    let mut files = s.game.world.assets.list();
    // Scenes of the other kind of space would not be seen.
    let other = if flat { "Node3D" } else { "Node2D" };
    let kinds = mote_core::registry::registry();
    files.retain(|f| !f.ends_with(".scene") || !s.game.world.load_scene(f).is_ok_and(|d| d.nodes.first().and_then(|n| kinds.find(&n.kind)).is_some_and(|t| kinds.find(other).is_some_and(|o| kinds.is_a(t.id, o.id)))));
    let mut shelf = match s.game.world.assets.read(FILE) {
        Some(t) => match serde_json::from_slice::<Json>(&t).map_err(|e| e.to_string()).and_then(|j| listed(&j, &files)) {
            Ok(s) => s,
            Err(e) => Shelf { problem: format!("{FILE}: {e}"), ..found(&files, &s.game.world.current_scene, flat) },
        },
        None => found(&files, &s.game.world.current_scene, flat),
    };
    // Tile sets are for painting whole areas; they are there without being named.
    if !flat {
        // A game can have sets for its own use, whose tiles show nothing.
        let shows = |f: &str| s.game.world.assets.read(f).and_then(|t| Set::parse(std::str::from_utf8(&t).ok()?).ok()).is_none_or(|t| t.tiles.iter().any(|t| !t.1.scene.is_empty() || !t.1.model.is_empty()));
        let more: Vec<Thing> = files.iter().filter(|f| f.ends_with(".tiles") && shows(f) && !shelf.things.iter().any(|t| t.what == **f)).map(|f| Thing { name: spoken(f), group: "Paint an area".into(), what: f.clone(), props: Map::new() }).collect();
        shelf.things.splice(0..0, more);
    }
    shelf
}

/// `models/old_car.glb` is `old car`.
fn spoken(file: &str) -> String {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.split('.').next().unwrap_or(name).replace(['_', '-'], " ")
}

fn found(files: &[String], now: &str, flat: bool) -> Shelf {
    let mut things = vec![];
    let mut add = |group: &str, name: String, what: &str, props: Json| things.push(Thing { name, group: group.into(), what: what.into(), props: props.as_object().cloned().unwrap_or_default() });
    for f in files.iter().filter(|f| f.ends_with(".scene") && *f != now) {
        add("Scenes", spoken(f), f, json!({}));
    }
    if flat {
        for f in files.iter().filter(|f| [".png", ".webp", ".svg", ".jpg"].iter().any(|e| f.ends_with(e))) {
            add("Pictures", spoken(f), "Sprite2D", json!({"texture": f}));
        }
        add("Simple", "light".into(), "PointLight2D", json!({}));
        add("Simple", "shape".into(), "DrawShape2D", json!({"size": [64, 64]}));
        add("Simple", "marker".into(), "Marker2D", json!({}));
    } else {
        for f in files.iter().filter(|f| [".glb", ".gltf"].iter().any(|e| f.ends_with(e))) {
            add("Models", spoken(f), "Model3D", json!({"model": f}));
        }
        add("Simple", "lamp".into(), "OmniLight3D", json!({"omni_range": 8}));
        add("Simple", "box".into(), "MeshInstance3D", json!({"mesh": "box"}));
        add("Simple", "marker".into(), "Marker3D", json!({}));
    }
    Shelf { into: String::new(), things, problem: String::new() }
}

fn listed(j: &Json, files: &[String]) -> Result<Shelf, String> {
    let mut out = Shelf { into: j["into"].as_str().unwrap_or_default().into(), ..Default::default() };
    for (i, t) in j["things"].as_array().ok_or("`things` must be a list")?.iter().enumerate() {
        let text = |k: &str| t[k].as_str().unwrap_or_default().to_string();
        let what = text("what");
        let props = t["props"].as_object().cloned().unwrap_or_default();
        let group = if text("group").is_empty() { "Things".into() } else { text("group") };
        let pattern = text("files");
        if pattern.is_empty() {
            if what.is_empty() {
                return Err(format!("thing {} needs `what`, a node type or a .scene file", i + 1));
            }
            let name = if text("name").is_empty() { spoken(&what) } else { text("name") };
            out.things.push(Thing { name, group, what, props });
            continue;
        }
        let some = files.iter().filter(|f| crate::view::matches(f, &pattern));
        let before = out.things.len();
        for f in some {
            let name = spoken(f);
            let fill = |v: &Json| filled(v, f, &name);
            out.things.push(Thing { what: if what.is_empty() { f.clone() } else { what.replace("$file", f) }, props: props.iter().map(|(k, v)| (k.clone(), fill(v))).collect(), group: group.clone(), name });
        }
        if out.things.len() == before {
            return Err(format!("no file is like `{pattern}`"));
        }
    }
    Ok(out)
}

/// `$file` and `$name` stand for the file that a pattern found.
fn filled(v: &Json, file: &str, name: &str) -> Json {
    match v {
        Json::String(s) => s.replace("$file", file).replace("$name", name).into(),
        Json::Array(a) => a.iter().map(|v| filled(v, file, name)).collect(),
        Json::Object(o) => o.iter().map(|(k, v)| (k.clone(), filled(v, file, name))).collect::<Map<_, _>>().into(),
        v => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shelf_from_patterns() {
        let files = ["a/red_car.glb", "a/tent.glb", "b.scene", "c.png"].map(String::from);
        let s = listed(&json!({"into": "Placed", "things": [
            {"group": "Cars", "files": "a/*car.glb", "what": "MeshInstance3D", "props": {"mesh": "file", "mesh_file": "$file", "meta": {"kind": "$name"}}},
            {"name": "Camp", "what": "b.scene"}]}), &files).unwrap();
        assert_eq!((s.into.as_str(), s.things.len()), ("Placed", 2));
        assert_eq!((s.things[0].name.as_str(), &s.things[0].props["mesh_file"], &s.things[0].props["meta"]["kind"]), ("red car", &json!("a/red_car.glb"), &json!("red car")));
        assert!(listed(&json!({"things": [{"files": "x/*"}]}), &files).is_err());
        let f = found(&files, "b.scene", false);
        assert_eq!(f.things.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["red car", "tent", "lamp", "box", "marker"]);
    }
}
