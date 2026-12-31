//! The engine's reference: declarations, documents and the C# library, searchable.

use crate::commands::{p, Args, Command};
use crate::{expr, play, show, Reply, Session};
use mote_core::registry::suggest;
use mote_core::resources::RESOURCES;
use mote_core::scene::compact;
use mote_core::{registry, Hint, NodeType};

macro_rules! docs {
    ($($name:literal),*) => { &[$(($name, include_str!(concat!("../../../docs/", $name, ".md")))),*] };
}
const DOCS: &[(&str, &str)] = docs!["SCRIPTING", "UI_CSS", "RENDERING", "AUDIO", "ENGINE", "OTHER_PROGRAMS", "LOOT", "HANDS"];

macro_rules! sdk {
    ($($name:literal),*) => { &[$(($name, include_str!(concat!("../../../csharp/Mote.Sdk/", $name)))),*] };
}
const SDK: &[(&str, &str)] = sdk!["Node.cs", "Nodes.cs", "Game.cs", "Input.cs", "Loot.cs", "Variant.cs", "Attributes.cs", "Generated/Globals.cs", "Math/Mathf.cs", "Math/Vectors.cs", "Math/Color.cs", "Math/Rotation.cs"];

const GENERATED: &str = include_str!("../../../csharp/Mote.Sdk/Generated/Nodes.cs");

const SETTINGS: &str = include_str!("../../mote-core/src/settings.rs");
const CANVAS: &str = include_str!("../../mote-render/src/shaders/canvas.wgsl");
const SCENE3D: &str = include_str!("../../mote-render/src/shaders/scene.wgsl");
const MESH: &str = include_str!("../../mote-render/src/shaders/mesh.wgsl");
/// What project shaders may use: a title, the file, its struct and functions.
const SHADERS: &[(&str, &str, &[&str])] = &[
    ("2D, `fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32>`", CANVAS, &["FragmentIn", "sample_texture", "noise2", "fbm2", "hash2", "sd_box", "sd_ellipse", "sd_triangle", "sd_star", "cover", "over"]),
    ("3D, `fn surface(in: SurfaceIn, base: Surface) -> Surface` and `fn displace(position: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, time: f32) -> vec3<f32>`", MESH, &["SurfaceIn", "Surface", "sample_material"]),
    ("3D, functions for both", SCENE3D, &["noise3", "fbm3", "hash3", "plane_noise", "plane_fbm", "plane_noise_at", "plane_fbm_at"]),
];

/// Structs and functions of the engine's shaders that a project shader may use, by name.
fn shader_items() -> Vec<(&'static str, &'static str, String)> {
    let mut out = vec![];
    for (title, text, names) in SHADERS {
        let lines: Vec<&str> = text.lines().collect();
        for name in *names {
            let Some(i) = lines.iter().position(|l| l.starts_with(&format!("fn {name}(")) || *l == format!("struct {name} {{")) else { continue };
            let doc: Vec<&str> = lines[..i].iter().rev().map_while(|l| l.strip_prefix("/// ")).collect();
            let body = if lines[i].starts_with("fn") { lines[i].trim_end_matches(" {").to_string() } else { lines[i..].iter().take_while(|l| **l != "}").copied().collect::<Vec<_>>().join("\n") + "\n}" };
            out.push((*title, *name, if doc.is_empty() { body } else { format!("{body}  // {}", doc.into_iter().rev().collect::<Vec<_>>().join(" ")) }));
        }
    }
    out
}

fn shaders() -> String {
    let (mut out, mut last) = (vec![], "");
    for (title, _, text) in shader_items() {
        if title != last {
            out.push(format!("{title}:"));
            last = title;
        }
        out.push(text);
    }
    out.push("Lengths of `sd_...` are negative inside. `api topic=rendering` has examples.".into());
    out.join("\n")
}

/// A key of mote.toml with its table, default and description, out of the declaration.
struct Key {
    table: String,
    key: String,
    ty: String,
    default: String,
    doc: String,
}

impl Key {
    fn name(&self) -> String {
        if self.table.is_empty() { self.key.clone() } else { format!("{}.{}", self.table, self.key) }
    }
}

fn settings() -> Vec<Key> {
    fn walk(name: &str, table: &str, defaults: &serde_json::Value, out: &mut Vec<Key>) {
        let body = SETTINGS.split(&format!("pub struct {name} {{\n")).nth(1).unwrap_or("").split("\n}").next().unwrap_or("");
        let (mut doc, mut inner) = (String::new(), vec![]);
        for l in body.lines().map(str::trim) {
            if let Some(d) = l.strip_prefix("/// ") {
                doc += &format!("{}{d}", if doc.is_empty() { "" } else { " " });
            } else if let Some((key, ty)) = l.strip_prefix("pub ").and_then(|l| l.trim_end_matches(',').split_once(": ")) {
                let value = &defaults[key];
                let kind = match ty {
                    "String" => "text",
                    "bool" => "true or false",
                    "f32" | "f64" => "number",
                    "u32" | "u64" => "whole number",
                    "Vec<String>" => "list of texts",
                    "[f32; 2]" => "2 numbers",
                    "[f32; 3]" => "3 numbers",
                    "BTreeMap<String, String>" => "table of texts",
                    "BTreeMap<String, Vec<String>>" => "table of lists",
                    "BTreeMap<String, Bus>" | "BTreeMap<String, Make>" => "table of tables",
                    _ => "table",
                };
                let path = if table.is_empty() { key.to_string() } else { format!("{table}.{key}") };
                if kind == "table" {
                    inner.push((ty.to_string(), path));
                } else {
                    let default = match value {
                        serde_json::Value::Object(_) => String::new(),
                        serde_json::Value::Number(n) => show::num(n.as_f64().unwrap_or(0.0)),
                        serde_json::Value::Array(l) => format!("[{}]", l.iter().filter_map(|n| n.as_f64()).map(show::num).collect::<Vec<_>>().join(", ")),
                        v => compact(v),
                    };
                    out.push(Key { table: table.into(), key: key.into(), ty: kind.into(), default, doc: std::mem::take(&mut doc) });
                    if let Some(of) = ty.strip_suffix('>').and_then(|t| t.rsplit(' ').next()).filter(|t| matches!(*t, "Bus" | "Make")) {
                        inner.push((of.into(), format!("{path}.<name>")));
                    }
                }
                doc.clear();
            }
        }
        for (ty, path) in inner {
            let values = match ty.as_str() {
                "Bus" => serde_json::to_value(mote_core::settings::Bus::default()),
                "Make" => serde_json::to_value(mote_core::settings::Make::default()),
                _ => Ok(defaults[path.rsplit('.').next().unwrap()].clone()),
            };
            walk(&ty, &path, &values.unwrap_or_default(), out);
        }
    }
    let mut out = vec![];
    walk("Settings", "", &serde_json::to_value(mote_core::Settings::default()).unwrap(), &mut out);
    out
}

fn key_line(k: &Key, name: &str) -> String {
    format!("{name}: {}{}  # {}", k.ty, if k.default.is_empty() { String::new() } else { format!(" = {}", k.default) }, k.doc)
}

fn settings_text() -> String {
    let (mut out, mut table) = (vec!["mote.toml. Every key may be left out; the values are the defaults. Unknown keys are refused.".to_string()], String::new());
    for k in settings() {
        if k.table != table {
            table = k.table.clone();
            out.push(format!("[{table}]"));
        }
        out.push(key_line(&k, &k.key));
    }
    out.join("\n")
}

/// A public member of the C# library.
struct Member {
    class: String,
    /// Empty for the class itself.
    name: String,
    sig: String,
    doc: String,
}

impl Member {
    fn line(&self) -> String {
        format!("C# {}{}{}", if self.name.is_empty() { String::new() } else { format!("{}: ", self.class) }, self.sig, if self.doc.is_empty() { String::new() } else { format!("  # {}", self.doc) })
    }
}

fn sdk() -> Vec<Member> {
    let mut out: Vec<Member> = vec![];
    for (_, text) in SDK {
        let mut doc = String::new();
        // Class names with the indentation of their members.
        let mut inside: Vec<(usize, String)> = vec![];
        for l in text.lines() {
            let indent = l.len() - l.trim_start().len();
            let l = l.trim();
            if l.is_empty() || l == "{" {
                continue;
            }
            if let Some(d) = l.strip_prefix("///") {
                let mut d = d.replace("<see cref=\"", "").replace("<inheritdoc cref=\"", "as ").replace("\"/>", "");
                for t in ["<summary>", "</summary>", "<c>", "</c>", "<remarks>", "</remarks>", "<para>", "</para>"] {
                    d = d.replace(t, if t == "<c>" || t == "</c>" { "`" } else { "" });
                }
                doc += &format!("{}{}", if doc.is_empty() { "" } else { " " }, d.trim());
                continue;
            }
            inside.retain(|c| c.0 <= indent);
            if let Some(rest) = l.strip_prefix("public ") {
                let whole = rest.starts_with("enum ");
                let sig = if whole { rest.to_string() } else { rest.split(" => ").next().unwrap().split(" { ").next().unwrap().split(" = new").next().unwrap().trim_end_matches(['{', ';', ' ']).trim_start_matches("override ").to_string() };
                let words: Vec<&str> = sig.split_whitespace().collect();
                let kind = words.iter().position(|w| matches!(*w, "class" | "struct" | "interface" | "record")).filter(|i| *i < 4 && !sig.split('(').next().unwrap().contains('='));
                let class = inside.last().map(|c| c.1.clone()).unwrap_or_default();
                match kind {
                    Some(k) => {
                        let name: String = words[k + if words.get(k + 1) == Some(&"struct") { 2 } else { 1 }..].first().unwrap_or(&"").chars().take_while(|c| c.is_alphanumeric()).collect();
                        inside.push((indent + 4, name.clone()));
                        out.push(Member { class: name, name: String::new(), sig, doc: std::mem::take(&mut doc) });
                    }
                    None => {
                        let head = sig.split(['(', '=', '{']).next().unwrap().trim().split('<').next().unwrap();
                        let name = head.rsplit(' ').next().unwrap_or("").to_string();
                        out.push(Member { class, name, sig, doc: std::mem::take(&mut doc) });
                    }
                }
            }
            doc.clear();
        }
    }
    // Of the generated classes only what the node types do not tell themselves.
    let mut class = "";
    for l in GENERATED.lines().map(str::trim) {
        if let Some((_, c)) = l.split_once(" class ").filter(|_| l.starts_with("public ")) {
            class = c.split([' ', ':', '<']).next().unwrap();
        } else if let Some(e) = l.strip_prefix("public enum ") {
            out.push(Member { class: class.into(), name: e.split(' ').next().unwrap().into(), sig: format!("enum {e}"), doc: String::new() });
        }
    }
    out
}

/// A class of the C# library with its members, or one member as `GD.Print`.
fn csharp(name: &str) -> Option<String> {
    let all = sdk();
    let (class, member) = name.split_once('.').map_or((name, None), |(c, m)| (c, Some(m.trim_end_matches("()"))));
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let hits: Vec<&Member> = all.iter().filter(|m| same(&m.class, class) && member.is_none_or(|n| same(&m.name, n))).collect();
    let head: Vec<String> = hits.iter().filter(|m| m.name.is_empty()).map(|m| m.line()).collect();
    let rest: Vec<String> = hits.iter().filter(|m| !m.name.is_empty()).map(|m| if member.is_some() { m.line() } else { format!("  {}{}", m.sig, if m.doc.is_empty() { String::new() } else { format!("  # {}", m.doc) }) }).collect();
    (!rest.is_empty() || !head.is_empty()).then(|| [head, rest].concat().join("\n"))
}

const SCENE: &str = "\
Scene files. Two spaces of indentation per level; values are JSON on one or more lines; `#` begins a comment line.
  [Node2D] Level
    [CharacterBody2D] Player
      script = \"Player\"                 name of the C# class
      groups = [\"heroes\"]
      position = [100, 200]
      jump_speed = 500                  exported field of the script, in snake_case
      on died -> ../Hud.OnPlayerDied    signal to a method of another node; `-> .Method` for the node itself; arguments: Method(1, \"a\")
      [Sprite2D] Sprite
        texture = \"art/hero.png\"
      [CollisionShape2D] Shape
        shape = \"circle\"
        radius = 12
    [coin.scene] Coin1                  an instance of another scene
      position = [300, 200]
      Sprite.modulate = \"#ffcc00\"       overrides a node inside it";

fn topic(t: &str) -> Option<String> {
    Some(match t {
        "input" => format!("{}\n\n{}", play::HELP, mote_core::input::NAMES),
        "settings" => settings_text(),
        "shaders" => shaders(),
        "expressions" => expr::HELP.into(),
        #[cfg(not(target_arch = "wasm32"))]
        "tests" => crate::test::HELP.into(),
        "scene" => SCENE.into(),
        "types" => types(),
        "functions" => functions(),
        "resources" => RESOURCES.iter().map(|r| format!("{}: {}", r.name, r.doc)).collect::<Vec<_>>().join("\n"),
        "scripting" => DOCS[0].1.into(),
        "csharp" => sdk().iter().filter(|m| m.name.is_empty() && registry().find(&m.class).is_none()).map(Member::line).collect::<Vec<_>>().join("\n"),
        "css" => DOCS[1].1.into(),
        "rendering" => DOCS[2].1.into(),
        "audio" => DOCS[3].1.into(),
        "engine" => DOCS[4].1.into(),
        "programs" => DOCS[5].1.into(),
        "loot" => DOCS[6].1.into(),
        _ => return None,
    })
}
const TOPICS: &str = "input, settings, expressions, tests, scene, types, functions, resources, scripting, csharp, css, rendering, shaders, audio, loot, engine, programs";

fn types() -> String {
    fn walk(base: Option<u16>, d: usize, out: &mut Vec<String>) {
        for t in registry().types.iter().filter(|t| t.base == base) {
            out.push(format!("{}{}: {}", "  ".repeat(d), t.name(), t.def.doc.split(". ").next().unwrap_or("").trim_end_matches('.')));
            walk(Some(t.id), d + 1, out);
        }
    }
    let mut out = vec![];
    walk(None, 0, &mut out);
    out.join("\n")
}

fn globals() -> Vec<mote_core::world::GlobalDef> {
    #[cfg(not(target_arch = "wasm32"))]
    return mote_script::codegen::all_globals();
    #[cfg(target_arch = "wasm32")]
    vec![]
}

fn functions() -> String {
    globals().iter().map(|g| format!("{}{}  # {}", g.name, g.sig, g.doc)).collect::<Vec<_>>().join("\n")
}

fn hint(h: Hint) -> String {
    match h {
        Hint::None => String::new(),
        Hint::Range(a, b) => format!(" {}..{}", show::num(a), show::num(b)),
        Hint::Enum(e) => format!(" one of {}", e.join(" ")),
        Hint::File(e) => format!(" file .{}", e.join(" .")),
        Hint::Layers => " layer names or bit mask".into(),
        Hint::State => " read only state".into(),
        Hint::Virtual => " computed, not in scene files".into(),
        Hint::Resource(r) => format!(" resource {r}, inline or a file"),
    }
}

fn property(t: &NodeType, i: usize) -> String {
    let p = t.props[i];
    let default = compact(&t.defaults[i].to_json());
    format!("{}: {} = {default}{}  # {}", p.name, p.ty.name(), hint(p.hint), p.doc)
}

/// A type with what it adds itself; inherited members by name.
fn node_type(t: &NodeType, all: bool) -> String {
    let r = registry();
    let mut bases = vec![];
    let mut up = t.base;
    while let Some(b) = up {
        bases.push(r.get(b));
        up = r.get(b).base;
    }
    let mut out = format!("{}{}\n{}", t.name(), if bases.is_empty() { String::new() } else { format!(" < {}", bases.iter().map(|b| b.name()).collect::<Vec<_>>().join(" < ")) }, t.def.doc);
    let first = if all { 0 } else { t.props.len() - t.def.props.len() };
    let mut section = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out += &format!("\n{title}\n  {}", lines.join("\n  "));
        }
    };
    section("PROPERTIES", (first..t.props.len()).map(|i| property(t, i)).collect());
    section("SIGNALS", if all { t.signals.clone() } else { t.def.signals.iter().collect() }.iter().map(|s| format!("{}({})  # {}", s.name, s.args, s.doc)).collect());
    section("METHODS", if all { t.methods.clone() } else { t.def.methods.iter().collect() }.iter().map(|m| format!("{}{}  # {}", m.name, m.sig, m.doc)).collect());
    if !all {
        section("INHERITED (all=true explains them)", bases.iter().map(|b| {
            let names: Vec<&str> = b.def.props.iter().filter(|p| p.hint != Hint::State).map(|p| p.name).chain(b.def.signals.iter().map(|s| s.name)).collect();
            let methods: Vec<String> = b.def.methods.iter().map(|m| format!("{}()", m.name)).collect();
            format!("{}: {}", b.name(), names.into_iter().map(str::to_string).chain(methods).collect::<Vec<_>>().join(" "))
        }).collect());
    }
    let below: Vec<&str> = r.types.iter().filter(|x| x.base == Some(t.id)).map(|x| x.name()).collect();
    section("DERIVED", if below.is_empty() { vec![] } else { vec![below.join(" ")] });
    out
}

fn resource(r: &mote_core::resources::ResourceDef) -> String {
    let mut out = format!("{} (resource)\n{}", r.name, r.doc);
    if let Some(i) = r.items {
        out += &format!("\nEach value is a {i}.");
    }
    for f in r.fields {
        out += &format!("\n  {}: {} = {}  # {}", f.name.trim_start_matches("r#"), f.ty.name(), f.default, f.doc);
    }
    out + &format!("\nexample: {}", r.example)
}

/// One thing by its exact name.
fn exact(name: &str, all: bool) -> Option<String> {
    let r = registry();
    if let Some(t) = r.types.iter().find(|t| t.name().eq_ignore_ascii_case(name)) {
        return Some(node_type(t, all));
    }
    if let Some((t, m)) = name.rsplit_once('.') {
        if let Some(t) = r.types.iter().find(|x| x.name().eq_ignore_ascii_case(t)) {
            let m = m.trim_end_matches("()");
            if let Some(i) = t.prop(m) {
                return Some(format!("{}.{}\naccepts {}", t.name(), property(t, i), t.props[i].ty.syntax()));
            }
            if let Some(x) = t.methods.iter().find(|x| x.name == m) {
                return Some(format!("{}.{}{}  # {}", t.name(), x.name, x.sig, x.doc));
            }
            if let Some(x) = t.signals.iter().find(|x| x.name == m) {
                return Some(format!("{}.{}({})  # {}", t.name(), x.name, x.args, x.doc));
            }
        }
    }
    if let Some(d) = RESOURCES.iter().find(|d| d.name == name) {
        return Some(resource(d));
    }
    if let Some(g) = globals().iter().find(|g| g.name == name) {
        return Some(format!("{}{}\n{}", g.name, g.sig, g.doc));
    }
    if let Some(p) = mote_ui::props::PROPS.iter().find(|p| p.name == name) {
        return Some(format!("{} (CSS): initial {}{}\n{}", p.name, p.initial, if p.inherited { ", inherited" } else { "" }, sections("UI_CSS", name).join("\n")));
    }
    if let Some((_, _, t)) = shader_items().into_iter().find(|i| i.1 == name) {
        return Some(format!("WGSL {t}"));
    }
    let keys: Vec<String> = settings().iter().filter(|k| k.name() == name || k.table == name.trim_matches(['[', ']'])).map(|k| key_line(k, &k.name())).collect();
    (!keys.is_empty()).then(|| format!("mote.toml\n{}", keys.join("\n")))
}

/// Paragraphs of a document that contain a word.
fn sections(doc: &str, word: &str) -> Vec<String> {
    let text = DOCS.iter().find(|d| d.0 == doc).map_or("", |d| d.1);
    text.lines().filter(|l| l.to_lowercase().contains(&word.to_lowercase())).map(str::to_string).collect()
}

fn search(word: &str) -> Vec<String> {
    // "how to save the game" asks for saving: words that every sentence has say nothing.
    const EMPTY: &[&str] = &["a", "an", "the", "to", "of", "in", "on", "my", "is", "do", "how", "i", "can"];
    let lower = word.to_lowercase();
    let mut words: Vec<String> = lower.split_whitespace().filter(|w| !EMPTY.contains(w)).map(str::to_string).collect();
    if words.is_empty() {
        words = lower.split_whitespace().map(str::to_string).collect();
    }
    let hit = |t: &str| {
        let t = t.to_lowercase();
        words.iter().all(|w| t.contains(w))
    };
    // Names count more than descriptions: all words in a name first, then the more of them the better.
    let mut found: Vec<(usize, String)> = vec![];
    let mut add = |name: String, line: String| {
        if hit(&line) {
            let name = name.to_lowercase();
            let rank = if hit(&name) { words.len() + 1 } else { words.iter().filter(|w| name.contains(*w)).count() };
            found.push((rank, line));
        }
    };
    for t in &registry().types {
        add(t.name().into(), format!("{}  # {}", t.name(), t.def.doc));
        for p in t.def.props {
            add(p.name.into(), format!("{}.{}: {}  # {}", t.name(), p.name, p.ty.name(), p.doc));
        }
        for s in t.def.signals {
            add(s.name.into(), format!("{}.{}({}) signal  # {}", t.name(), s.name, s.args, s.doc));
        }
        for m in t.def.methods {
            add(m.name.into(), format!("{}.{}{}  # {}", t.name(), m.name, m.sig, m.doc));
        }
    }
    for g in globals() {
        add(g.name.into(), format!("{}{}  # {}", g.name, g.sig, g.doc));
    }
    for r in RESOURCES {
        add(r.name.into(), format!("{} resource  # {}", r.name, r.doc));
        for f in r.fields {
            add(f.name.into(), format!("{}.{}: {}  # {}", r.name, f.name, f.ty.name(), f.doc));
        }
    }
    for p in mote_ui::props::PROPS {
        add(p.name.into(), format!("{} CSS property, initial {}", p.name, p.initial));
    }
    for k in settings() {
        add(k.name(), format!("mote.toml {}", key_line(&k, &k.name())));
    }
    for (_, name, t) in shader_items() {
        add(name.into(), format!("WGSL {}", t.lines().next().unwrap()));
    }
    found.sort_by_key(|(rank, line)| (std::cmp::Reverse(*rank), if *rank > words.len() { line.len() } else { 0 }));
    let mut names: Vec<String> = found.into_iter().map(|f| f.1).collect();
    for m in sdk() {
        let line = m.line();
        if hit(&line) {
            names.push(line);
        }
    }
    for (f, t) in DOCS {
        let mut head = "";
        for l in t.lines() {
            if l.starts_with('#') {
                head = l.trim_start_matches('#').trim();
            }
            if hit(l) {
                names.push(format!("docs/{f}.md, {head}: {}", l.trim().chars().take(220).collect::<String>()));
            }
        }
    }
    names
}

fn api(s: &mut Session, a: &Args) -> Result<Reply, String> {
    lookup(a, &s.game.world.host().map(|h| h.classes()).unwrap_or_default())
}

/// `api` without a game, for the command line.
pub fn lookup(a: &Args, classes: &[mote_core::world::ScriptClass]) -> Result<Reply, String> {
    let max = a.count("max", 30);
    if let Some(t) = a.str("topic") {
        return topic(t).map(Into::into).ok_or_else(|| format!("no topic `{t}`. Topics: {TOPICS}"));
    }
    if let Some(n) = a.str("name") {
        if let Some(mut t) = exact(n, a.on("all")) {
            // What scripts of this type can do beyond the engine's own members.
            if let Some(c) = csharp(n).filter(|_| !n.contains('.')) {
                t += &format!("\nC# ONLY\n{}", c.lines().filter(|l| l.starts_with("  ")).collect::<Vec<_>>().join("\n"));
            }
            return Ok(t.into());
        }
        if let Some(t) = topic(n).or_else(|| csharp(n)) {
            return Ok(t.into());
        }
        if let Some(c) = classes.iter().find(|c| c.name == n) {
            return Ok(compact(&serde_json::to_value(c).unwrap()).into());
        }
        if let Some(here) = mote_core::methods::godot_name(n) {
            let doc = exact(here, false).unwrap_or_else(|| here.to_string());
            return Ok(format!("Mote calls this `{here}` (in C# the Godot name works too)\n{doc}").into());
        }
        let found = search(n);
        if !found.is_empty() {
            return Ok(format!("nothing is called exactly `{n}`; it occurs in\n{}", show::lines(found, max, "use more words")).into());
        }
        let r = registry();
        let near = suggest(n, r.types.iter().map(|t| t.name()).chain(RESOURCES.iter().map(|r| r.name))).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        return Err(format!("nothing is called `{n}`.{near} Topics: {TOPICS}"));
    }
    if let Some(q) = a.str("search") {
        let found = search(q);
        return if found.is_empty() { Err(format!("nothing about `{q}`. Topics: {TOPICS}")) } else { Ok(show::lines(found, max, "use more words or raise `max`").into()) };
    }
    Ok(format!("Give `name` (node type, `Type.member`, function, resource, CSS property), `search`, or `topic`: {TOPICS}").into())
}

pub static COMMANDS: &[Command] = &[Command {
    name: "api",
    tool: "api",
    params: &[
        p("name", "string", "Exact name: `CharacterBody2D`, `Sprite2D.frame`, `physics2d.raycast`, `material`, `flex-wrap`, or a C# class: `Input`, `GD`, `Mathf.Lerp`."),
        p("search", "string", "Words that must all occur in names, descriptions, C# library or docs."),
        p("topic", "string", "input, settings (every key of mote.toml), expressions, tests, scene, types, functions, resources, scripting, csharp, css, rendering, shaders (what WGSL code can call), audio, loot, engine, programs (RSMPS, Blender and others)."),
        p("all", "bool", "With a type: explain inherited members too."),
        p("max", "int", "Most hits; default 30."),
    ],
    doc: "",
    example: r#"{"name": "CharacterBody2D"}"#,
    run: api,
}];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_of_mote_toml_is_explained() {
        let keys = settings();
        // Read out of the source text: nothing may be missing.
        let all = serde_json::to_value(mote_core::Settings::default()).unwrap();
        for (k, v) in all.as_object().unwrap() {
            assert!(keys.iter().any(|x| x.key == *k || x.table == *k), "{k}");
            for inner in v.as_object().into_iter().flatten().map(|x| x.0).filter(|_| !matches!(k.as_str(), "input" | "autoload")) {
                assert!(keys.iter().any(|x| x.table == *k && x.key == *inner), "{k}.{inner}");
            }
        }
        for k in &keys {
            assert!(!k.doc.is_empty() || k.key == "width", "{} has no description", k.name());
        }
        assert!(exact("window.stretch", false).unwrap().contains("`expand`"));
        assert!(exact("audio.buses.<name>.send", false).is_some());
    }

    #[test]
    fn shader_functions_and_enums_are_found() {
        assert_eq!(shader_items().len(), SHADERS.iter().map(|s| s.2.len()).sum::<usize>());
        assert!(exact("fbm2", false).unwrap().contains("p: vec2<f32>) -> f32"));
        assert!(csharp("CharacterBody2D").unwrap().contains("enum MotionModeEnum { Grounded, Floating }"));
        assert!(csharp("Input").unwrap().contains("{ Visible, Captured }"));
    }
}
