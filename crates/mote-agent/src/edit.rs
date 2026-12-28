//! Changing the running game, and writing changes into scene files.

use crate::commands::{p, Args, Command};
use crate::expr::{read, Cx, Expr};
use crate::{show, Reply, Session};
use mote_core::scene::{compact, SceneDoc};
use mote_core::world::Origin;
use mote_core::{Hint, NodeId, Value, World};
use mote_runtime::{resolve, Edit};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;

/// Change a scene file of the project.
fn edit_file(s: &mut Session, scene: &str, f: impl FnOnce(&mut SceneDoc) -> Result<(), String>) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    return s.game.edit_scene(scene, f);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, f);
        Err(format!("a game in a web page cannot save into {scene}"))
    }
}

/// `"=Player.speed * 2"` is an expression, everything else is itself.
fn arg(s: &mut Session, v: &Json) -> Result<Json, String> {
    if let Some(l) = v.as_array() {
        return l.iter().map(|v| arg(s, v)).collect::<Result<Vec<_>, _>>().map(Json::from);
    }
    let Some(e) = v.as_str().and_then(|t| t.strip_prefix('=')) else { return Ok(v.clone()) };
    let v = Expr::parse(e)?.eval(&mut Cx::new(&mut s.game))?;
    Ok(match v {
        Value::Node(n) if s.game.world.alive(n) => json!({"node": s.game.world.path_of(n)}),
        v => v.to_json(),
    })
}

fn args(s: &mut Session, a: &Args) -> Result<Vec<Json>, String> {
    match a.get("args") {
        None => Ok(vec![]),
        Some(Json::Array(l)) => l.iter().map(|v| arg(s, v)).collect(),
        Some(v) => Ok(vec![arg(s, v)?]),
    }
}

/// Where a node is written. `spawn` with save knows better than the node, whose only origin is
/// the scene it was made from.
pub fn origin(s: &Session, id: NodeId) -> Option<Origin> {
    let n = s.game.world.get_node(id)?;
    s.work.saved.get(&id).or(n.origins.last()).cloned()
}
fn must_origin(s: &Session, id: NodeId) -> Result<Origin, String> {
    origin(s, id).ok_or_else(|| format!("{} was made at run time and is in no scene file, so it cannot be saved. Change what makes it, or `spawn` it with save", show::name(&s.game.world, id)))
}

/// Line of a node or of one of its properties in a scene.
fn line(doc: &SceneDoc, path: &str, key: Option<&str>) -> Option<usize> {
    let n = &doc.nodes[doc.find(path)?];
    match key {
        None => Some(n.line + 1),
        Some(k) => n.props.iter().find(|p| p.key == k).map(|p| p.line + 1),
    }
}

/// `file:line` that gives a live node this property, the outermost scene first, because it wins.
pub fn written_at(w: &World, id: NodeId, prop: &str) -> Option<String> {
    let names: &[&str] = match prop {
        "quaternion" | "rotation" | "rotation_degrees" => &["rotation_degrees", "rotation", "quaternion", "global_rotation"],
        "position" => &["position", "global_position"],
        _ => &[prop],
    };
    let mut chain = vec![];
    let mut up = id;
    while let Some(n) = w.get_node(up) {
        chain.push(up);
        up = n.parent;
    }
    for a in chain.into_iter().rev() {
        let rel = if a == id { String::new() } else { w.path_of(id).strip_prefix(&format!("{}/", w.path_of(a)))?.to_string() + "." };
        for o in w.node(a).origins.iter().rev() {
            let Ok(doc) = w.load_scene(&o.scene) else { continue };
            if let Some(l) = names.iter().find_map(|n| line(&doc, &o.path, Some(&format!("{rel}{n}")))) {
                return Some(format!("{}:{l}", o.scene));
            }
        }
    }
    None
}

/// Property and value as a scene file should say them.
pub(crate) fn as_written(w: &World, id: NodeId, prop: &str, given: Option<&Json>) -> (String, Json) {
    let get = |p: &str| w.get(id, p).unwrap_or_default().to_json();
    match prop {
        "global_position" => ("position".into(), get("position")),
        "quaternion" | "global_rotation" | "rotation" => ("rotation_degrees".into(), get("rotation_degrees")),
        p => (p.into(), given.cloned().unwrap_or_else(|| get(p))),
    }
}

/// Write one property where the node was written. Returns `file:line`.
fn save(s: &mut Session, id: NodeId, prop: &str, given: Option<&Json>) -> Result<String, String> {
    let o = must_origin(s, id)?;
    let (key, v) = as_written(&s.game.world, id, prop, given);
    edit_file(s, &o.scene, |d| {
        if key == "rotation_degrees" {
            for old in ["rotation", "quaternion"] {
                d.set_prop(&o.path, old, None)?;
            }
        }
        d.set_prop(&o.path, &key, Some(&v))
    })?;
    let doc = s.game.world.load_scene(&o.scene)?;
    Ok(format!("{}:{}", o.scene, line(&doc, &o.path, Some(&key)).unwrap_or(0)))
}

/// `Player.position.x` as node, property and component.
fn target(w: &World, key: &str) -> Result<(NodeId, String, Option<usize>), String> {
    let (node, prop) = key.rsplit_once('.').ok_or_else(|| format!("`{key}`: write it as `Node.property`"))?;
    match resolve(w, node) {
        Ok(id) => Ok((id, prop.into(), None)),
        Err(e) => {
            let part = ["x", "y", "z", "w"].iter().position(|c| *c == prop);
            match (part, node.rsplit_once('.')) {
                (Some(i), Some((n, p))) => Ok((resolve(w, n)?, p.into(), Some(i))),
                _ => Err(e),
            }
        }
    }
}

fn set(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let changes = a.map("changes").filter(|c| !c.is_empty()).ok_or("nothing to change; write changes as {\"Player.speed\": 300}")?.clone();
    let mut out = vec![];
    for (key, v) in &changes {
        let (id, prop, part) = target(&s.game.world, key)?;
        let mut v = arg(s, v)?;
        if let Some(i) = part {
            let mut whole = read(&s.game.world, id, &prop).unwrap_or_default().to_json();
            let slot = whole.as_array_mut().and_then(|a| a.get_mut(i)).ok_or_else(|| format!("`{key}`: {prop} has no such component"))?;
            *slot = v;
            v = whole;
        }
        let w = &s.game.world;
        let before = read(w, id, &prop).unwrap_or_default();
        if a.on("save") && w.get(id, &prop).is_none() && before != Value::Nil {
            return Err(format!("{key}: `{prop}` is not exported, so a scene file cannot hold it; add [Export] or leave out `save`{}", done(&out)));
        }
        let path = w.path_of(id);
        s.game.edit(Edit::Set { node: path, prop: prop.clone(), value: v.clone() }).map_err(|e| format!("{key}: {e}{}", done(&out)))?;
        let w = &s.game.world;
        let after = read(w, id, &prop).unwrap_or_default();
        let mut line = format!("{}.{prop}: {} -> {}", show::name(w, id), show::value(w, &before), show::value(w, &after));
        if a.on("save") {
            let at = save(s, id, &prop, Some(&v)).map_err(|e| format!("{line}, but not saved: {e}{}", done(&out)))?;
            line += &format!("  saved {at}");
        }
        out.push(line);
    }
    Ok(out.join("\n").into())
}

fn done(out: &[String]) -> String {
    if out.is_empty() { String::new() } else { format!("\nDone before that:\n{}", out.join("\n")) }
}

fn result(s: &Session, what: &str, r: Json) -> Reply {
    let w = &s.game.world;
    match &r {
        Json::Null => format!("{what}: done"),
        Json::String(p) if p.starts_with("/root") => format!("{what} -> <{}>", show::short(w, p)),
        v => format!("{what} -> {}", show::value(w, &Value::from_json(v))),
    }
    .into()
}

fn call(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let id = resolve(&s.game.world, a.text("node"))?;
    let (path, method) = (s.game.world.path_of(id), a.text("method").to_string());
    let args = args(s, a)?;
    let r = s.game.edit(Edit::Call { node: path, method: method.clone(), args })?;
    Ok(result(s, &format!("{}.{method}()", a.text("node")), r))
}

fn global(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let args = args(s, a)?;
    let func = a.text("func").to_string();
    let r = s.game.edit(Edit::Global { func: func.clone(), args }).map_err(|e| if e.starts_with("no global") { format!("{e} `api topic=functions` lists them") } else { e })?;
    Ok(result(s, &format!("{func}()"), r))
}

fn emit(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let id = resolve(&s.game.world, a.text("node"))?;
    let signal = a.text("signal").to_string();
    let args = args(s, a)?;
    let from = crate::run::seq(&s.game.world);
    s.game.edit(Edit::Emit { node: s.game.world.path_of(id), signal: signal.clone(), args })?;
    let w = &s.game.world;
    let hears: Vec<String> = w.node(id).connections.iter().filter(|c| *c.signal == *signal).map(|c| format!("{}.{}", show::name(w, c.target), c.method)).collect();
    let errors: Vec<_> = w.log.iter().filter(|l| l.seq > from).cloned().collect();
    let mut out = format!("emitted {}.{signal}; connected: {}", show::name(w, id), if hears.is_empty() { "nothing from scenes or `connect`".into() } else { hears.join(", ") });
    if !errors.is_empty() {
        out += &crate::run::section("log", &crate::run::entries(w, &errors, 10));
    }
    Ok(out.into())
}

fn spawn(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let w = &s.game.world;
    let parent = resolve(w, a.text("parent"))?;
    let what = a.text("what").to_string();
    let given = a.map("props").cloned().unwrap_or_default();
    let props: BTreeMap<String, Json> = given.iter().map(|(k, v)| Ok((k.clone(), arg(s, v)?))).collect::<Result<_, String>>()?;
    let at = a.on("save").then(|| must_origin(s, parent)).transpose()?;
    let path = s.game.edit(Edit::Spawn { what: what.clone(), parent: s.game.world.path_of(parent), name: a.text("name").into(), props: props.clone() })?;
    let id = resolve(&s.game.world, path.as_str().unwrap_or(""))?;
    let name = s.game.world.node(id).name.to_string();
    let mut out = format!("spawned {} ({what})", show::name(&s.game.world, id));
    if let Some(o) = at {
        let list: Vec<(String, Json)> = props.into_iter().collect();
        edit_file(s, &o.scene, |d| d.add_node(&o.path, &what, &name, &list)).map_err(|e| format!("{out}, but not saved: {e}"))?;
        let path = if &*o.path == "." { name } else { format!("{}/{name}", o.path) };
        let doc = s.game.world.load_scene(&o.scene)?;
        out += &format!("  saved {}:{}", o.scene, line(&doc, &path, None).unwrap_or(0));
        s.work.saved.insert(id, Origin { scene: o.scene, path: path.into() });
    }
    Ok(out.into())
}

fn free(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let id = resolve(&s.game.world, a.text("node"))?;
    let (path, name, n) = (s.game.world.path_of(id), show::name(&s.game.world, id), s.game.world.subtree(id).len());
    let at = a.on("save").then(|| must_origin(s, id)).transpose()?;
    if at.as_ref().is_some_and(|o| &*o.path == ".") {
        return Err(format!("{name} is the root of its scene file and cannot be removed from it"));
    }
    s.game.edit(Edit::Free { node: path })?;
    let mut out = format!("freed {name} ({})", show::plural(n, "node"));
    if let Some(o) = at {
        edit_file(s, &o.scene, |d| d.remove_node(&o.path)).map_err(|e| format!("{out}, but not saved: {e}"))?;
        out += &format!("  removed `{}` from {}", o.path, o.scene);
    }
    Ok(out.into())
}

fn reparent(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let (id, to) = (resolve(&s.game.world, a.text("node"))?, resolve(&s.game.world, a.text("parent"))?);
    let old = show::name(&s.game.world, id);
    let at = a.on("save").then(|| Ok::<_, String>((must_origin(s, id)?, must_origin(s, to)?))).transpose()?;
    if at.as_ref().is_some_and(|(a, b)| a.scene != b.scene) {
        return Err("the node and its new parent are written in different scene files; use `free` and `spawn` with save instead".into());
    }
    let w = &s.game.world;
    let e = Edit::Reparent { node: w.path_of(id), parent: w.path_of(to) };
    let before: Vec<Option<Value>> = MOVED.iter().map(|p| w.get(id, p)).collect();
    s.game.edit(e)?;
    let w = &s.game.world;
    let mut out = format!("{old} is now {}; it stayed where it was on the screen", show::name(w, id));
    if let Some((o, p)) = at {
        let moved: Vec<(String, Json)> = MOVED.iter().zip(before).filter(|(k, b)| w.get(id, k) != *b).map(|(k, _)| as_written(w, id, k, None)).collect();
        let name = w.node(id).name.to_string();
        edit_file(s, &o.scene, |d| move_node(d, &o.path, &p.path, &name)).map_err(|e| format!("{out}, but not saved: {e}"))?;
        let path = if &*p.path == "." { name } else { format!("{}/{name}", p.path) };
        edit_file(s, &o.scene, |d| moved.iter().try_for_each(|(k, v)| d.set_prop(&path, k, Some(v))))?;
        let doc = s.game.world.load_scene(&o.scene)?;
        out += &format!("  saved {}:{}. Connections that name it by path are not rewritten; `check` finds them", o.scene, line(&doc, &path, None).unwrap_or(0));
        s.work.saved.insert(id, Origin { scene: o.scene, path: path.into() });
    }
    Ok(out.into())
}
const MOVED: &[&str] = &["position", "rotation_degrees", "scale"];

fn move_node(d: &mut SceneDoc, from: &str, to: &str, name: &str) -> Result<(), String> {
    let get = |d: &SceneDoc, p: &str| d.find(p).map(|i| d.nodes[i].clone()).ok_or_else(|| format!("no node `{p}` in the scene"));
    let (n, p) = (get(d, from)?, get(d, to)?);
    let block: Vec<String> = d.lines[n.line..n.end].to_vec();
    let shift = (p.depth + 1) as i64 - n.depth as i64;
    let mut new: Vec<String> = block.iter().map(|l| match shift {
        _ if l.trim().is_empty() => l.clone(),
        k if k >= 0 => "  ".repeat(k as usize) + l,
        k => l.get((-k * 2) as usize..).unwrap_or(l.trim_start()).into(),
    }).collect();
    new[0] = format!("{}[{}] {name}", "  ".repeat(p.depth + 1), n.kind);
    let mut lines = d.lines.clone();
    let at = p.end;
    if at >= n.end {
        lines.splice(at..at, new);
        lines.drain(n.line..n.end);
    } else {
        lines.drain(n.line..n.end);
        lines.splice(at..at, new);
    }
    *d = SceneDoc::parse(&lines.join("\n")).map_err(|e| e.to_string())?;
    Ok(())
}

/// Properties whose live value is not what the files say: name, file value, live value.
fn tuned(w: &World, id: NodeId) -> Vec<(String, Json, Json)> {
    let n = w.node(id);
    let ty = n.node_type();
    let mut names: Vec<String> = (0..ty.props.len()).filter(|p| World::is_saved_prop(ty, *p)).map(|p| ty.props[p].name.to_string()).collect();
    if let Some(h) = w.host() {
        let class = n.str(mote_core::nodes::Node::script);
        names.extend(h.classes().into_iter().filter(|c| c.name == class).flat_map(|c| c.exports).map(|e| e.name));
    }
    let fresh = fresh_value(w, id);
    names.into_iter().filter_map(|k| {
        let live = w.get(id, &k)?;
        let file = fresh(&k)?;
        // Alike when written with three digits, but not where a long value is only cut.
        let same = file == live || !matches!(live, Value::List(_) | Value::Map(_)) && show::value(w, &file) == show::value(w, &live);
        (!same).then(|| {
            let (key, v) = as_written(w, id, &k, None);
            (key, file.to_json(), v)
        })
    }).collect()
}

/// What a property would be if the node was loaded again.
fn fresh_value(w: &World, id: NodeId) -> impl Fn(&str) -> Option<Value> + '_ {
    move |k| {
        let n = w.get_node(id)?;
        let default = w.default_of(id, k)?;
        let Some(at) = written_at(w, id, k) else { return Some(default) };
        let (scene, l) = at.rsplit_once(':')?;
        let l: usize = l.parse().ok()?;
        let doc = w.load_scene(scene).ok()?;
        let p = doc.nodes.iter().flat_map(|n| &n.props).find(|p| p.line + 1 == l)?;
        let v = Value::from_json(&p.value);
        let key = p.key.rsplit('.').next().unwrap_or(&p.key);
        let deg = std::f32::consts::PI / 180.0;
        match (k, key) {
            ("quaternion", "rotation_degrees") => return Some(mote_core::value::euler_to_quat(v.as_vec3() * deg).into()),
            ("quaternion", "rotation") => return Some(mote_core::value::euler_to_quat(v.as_vec3()).into()),
            ("rotation", "rotation_degrees") => return Some((v.as_f64().to_radians()).into()),
            _ => {}
        }
        match n.node_type().prop(k) {
            // Names of layers are resolved by the world; compare them only when they are numbers.
            Some(i) if n.node_type().props[i].hint == Hint::Layers && v.as_i64() == 0 => None,
            Some(i) => World::check_prop(n.node_type(), i, v).ok(),
            None => v.coerce(default.ty()).ok(),
        }
    }
}

fn save_node(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let root = resolve(&s.game.world, a.text("node"))?;
    let want = a.list("props");
    let nodes = if a.on("children") { s.game.world.subtree(root) } else { vec![root] };
    let mut out = vec![];
    for id in nodes {
        if origin(s, id).is_none() {
            continue;
        }
        let list = tuned(&s.game.world, id);
        for w in want.iter().filter(|w| **w != "*" && id == root && !list.iter().any(|t| t.0 == **w)) {
            if s.game.world.get(id, w).is_none() {
                return Err(format!("{n} has no property `{w}`; `inspect node={n} all=true` lists them", n = show::name(&s.game.world, id)));
            }
            out.push(format!("{}.{w} is already what the file says", show::name(&s.game.world, id)));
        }
        for (k, file, live) in list {
            let name = format!("{}.{k}", show::name(&s.game.world, id));
            let at = if want.iter().any(|w| *w == "*" || *w == k) { format!("  saved {}", save(s, id, &k, None)?) } else { String::new() };
            out.push(format!("{name}: {} -> {}{at}", compact(&file), compact(&live)));
        }
    }
    if out.is_empty() {
        return Ok(format!("{} is as its scene file says", show::name(&s.game.world, root)).into());
    }
    if want.is_empty() {
        out.insert(0, "Live values that differ from the files (file -> live). Nothing is saved yet: name the ones to keep in `props`, or \"*\".".into());
    }
    Ok(out.join("\n").into())
}

const SAVE: crate::commands::Param = p("save", "bool", "Also write it into the scene file; the reply says file:line.");
const ARGS: crate::commands::Param = p("args", "args", "The arguments as a list; a single one may stand alone, unless it is a list itself: [[1, 2]]. A node is {\"node\": \"Player\"}; \"=Player.position\" is evaluated.");

pub static COMMANDS: &[Command] = &[
    Command {
        name: "set",
        tool: "edit",
        params: &[p("changes", "map!", "Values by `Node.property`, also script fields, private ones too, and components such as `Player.position.x`. A text that starts with `=` is an expression: \"=Player.speed * 1.2\"."), SAVE],
        doc: "Set properties of live nodes. Recorded: rewinding before the change undoes it.",
        example: r##"{"changes": {"Player.speed": 320, "Player/Body.modulate": "#ff8800"}, "save": true}"##,
        run: set,
    },
    Command {
        name: "call",
        tool: "edit",
        params: &[p("node", "string!", "Node."), p("method", "string!", "Engine or public script method."), ARGS],
        doc: "Call a method of a node.",
        example: r#"{"node": "Player", "method": "take_damage", "args": [5]}"#,
        run: call,
    },
    Command {
        name: "global",
        tool: "edit",
        params: &[p("func", "string!", "Such as `tree.change_scene`; `api` lists them."), ARGS],
        doc: "Call an engine function that needs no node.",
        example: r#"{"func": "tree.set_time_scale", "args": [0.5]}"#,
        run: global,
    },
    Command {
        name: "emit",
        tool: "edit",
        params: &[p("node", "string!", "Node."), p("signal", "string!", "Signal."), ARGS],
        doc: "Emit a signal of a node, to test what listens.",
        example: r#"{"node": "Player", "signal": "died"}"#,
        run: emit,
    },
    Command {
        name: "spawn",
        tool: "edit",
        params: &[
            p("what", "string!", "Node type or `.scene` file."),
            p("parent", "string", "Parent node; default the scene root."),
            p("name", "string", "Name; made unique when taken."),
            p("props", "map", "Properties, as in a scene file."),
            SAVE,
        ],
        doc: "Add a node or a scene.",
        example: r#"{"what": "coin.scene", "parent": "Coins", "props": {"position": [400, 200]}, "save": true}"#,
        run: spawn,
    },
    Command {
        name: "free",
        tool: "edit",
        params: &[p("node", "string!", "Node; its children go too."), SAVE],
        doc: "Remove a node.",
        example: r#"{"node": "Coins/Coin3"}"#,
        run: free,
    },
    Command {
        name: "reparent",
        tool: "edit",
        params: &[p("node", "string!", "Node to move."), p("parent", "string!", "New parent."), SAVE],
        doc: "Move a node under another parent without moving it on the screen.",
        example: r#"{"node": "Sword", "parent": "Player/Hand"}"#,
        run: reparent,
    },
    Command {
        name: "save_node",
        tool: "edit",
        params: &[p("node", "string!", "Node."), p("props", "strings", "Properties to save, or \"*\" for all that differ. Without it, only list them."), p("children", "bool", "Include its children.")],
        doc: "Compare live values with the scene file and write the ones you want to keep, after tuning by hand.",
        example: r#"{"node": "Player", "props": ["jump_speed"]}"#,
        run: save_node,
    },
];
