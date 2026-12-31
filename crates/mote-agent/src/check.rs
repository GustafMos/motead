//! Mistakes in a project's files, found without running the game.

use crate::commands::{p, Args, Command};
use crate::{edit, Reply, Session};
use mote_core::registry::suggest;
use mote_core::resources::strip_comments;
use mote_core::scene::SceneDoc;
use mote_core::world::{Level, ScriptClass};
use mote_core::{nodes, registry, AssetSource, Hint, NodeId, Settings, Value, World};
use mote_model::Param;
use mote_runtime::assets::DirAssets;
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Problem {
    pub file: String,
    pub line: usize,
    /// `error` or `warning`.
    pub level: &'static str,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.file)?;
        if self.line > 0 {
            write!(f, ":{}", self.line)?;
        }
        write!(f, ": {}: {}", self.level, self.message)
    }
}

struct Checker {
    files: Vec<String>,
    assets: Rc<DirAssets>,
    classes: Vec<ScriptClass>,
    /// Scripts were compiled, so `classes` is complete.
    scripts: bool,
    out: BTreeSet<Problem>,
    /// Parameters that materials give to shaders.
    params: BTreeMap<String, Vec<(String, Param)>>,
    /// Style sheets and sample data of the layers that show a document.
    documents: BTreeMap<String, (Vec<String>, Value)>,
    /// Groups that nodes of the scenes are in.
    groups: BTreeSet<String>,
}

impl Checker {
    fn add(&mut self, level: &'static str, file: &str, line: usize, message: impl Into<String>) {
        self.out.insert(Problem { file: file.into(), line, level, message: message.into() });
    }
    fn error(&mut self, at: &(String, usize), message: impl Into<String>) {
        self.add("error", &at.0, at.1, message);
    }
    fn text(&self, f: &str) -> Option<String> {
        String::from_utf8(self.assets.read(f)?.to_vec()).ok()
    }
    fn exists(&self, f: &str) -> bool {
        self.files.iter().any(|x| x == f)
    }
    fn missing(&self, f: &str) -> String {
        let same = |x: &&String| x.eq_ignore_ascii_case(f);
        if let Some(x) = self.files.iter().find(same) {
            return format!("no file `{f}`; it is called `{x}`, and other systems tell the letters' case apart");
        }
        let name = f.rsplit('/').next().unwrap_or(f);
        let near = self.files.iter().find(|x| x.rsplit('/').next() == Some(name)).map(String::as_str).or_else(|| suggest(f, self.files.iter().map(String::as_str)));
        format!("no file `{f}`.{}", near.map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default())
    }

    // ------------------------------------------------------------ mote.toml

    fn settings(&mut self) -> Option<Settings> {
        let text = self.text("mote.toml").unwrap_or_default();
        let line = |word: &str| text.lines().position(|l| l.contains(word)).map_or(0, |l| l + 1);
        let s = match Settings::parse(&text) {
            Ok(s) => s,
            Err(e) => {
                let l = e.split("line ").nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse().ok()).unwrap_or(0);
                let e = e.trim_start_matches("mote.toml: ").trim();
                self.add("error", "mote.toml", l, e.strip_prefix(&format!("line {l}: ")).unwrap_or(e));
                return None;
            }
        };
        for f in std::iter::once(&s.main_scene).chain(s.autoload.values()).chain((!s.window.icon.is_empty()).then_some(&s.window.icon)) {
            if !self.exists(f) {
                self.add("error", "mote.toml", line(f), self.missing(f));
            }
        }
        for p in &s.packs.only {
            if !self.exists(&format!("packs/{p}.moves")) {
                self.add("error", "mote.toml", line(p), format!("the animation pack `{p}` is not there. {}", mote_model::moves::GET));
            }
        }
        Some(s)
    }

    // ------------------------------------------------------------ scenes

    fn scene(&mut self, w: &mut World, f: &str) {
        let doc = match SceneDoc::parse(&self.text(f).unwrap_or_default()) {
            Ok(d) => d,
            Err(e) => return self.add("error", f, e.line, e.message),
        };
        w.log.clear();
        let root = match w.instantiate_orphan(f) {
            Ok(r) => r,
            Err(e) => {
                let (at, m) = located(f, &e);
                return self.error(&at, m);
            }
        };
        for l in std::mem::take(&mut w.log).into_iter().filter(|l| l.level == Level::Error) {
            // Reported with its line below.
            if l.message.contains("has no property") {
                continue;
            }
            let (at, m) = located(f, &l.message);
            self.error(&at, m);
        }
        // What belongs to an instanced scene is reported there, when that scene is checked.
        let mine: BTreeMap<String, NodeId> = w.subtree(root).into_iter().filter_map(|id| Some((w.node(id).origins.iter().find(|o| &*o.scene == f)?.path.to_string(), id))).collect();
        for (i, n) in doc.nodes.iter().enumerate() {
            let Some(id) = mine.get(&doc.path(i)).copied() else { continue };
            for c in &n.connections {
                self.connection(w, f, id, c);
            }
        }
        for id in w.subtree(root) {
            self.node(w, f, id);
        }
        w.free_now(root);
    }

    fn class(&self, name: &str) -> Option<&ScriptClass> {
        self.classes.iter().find(|c| c.name == name)
    }

    fn node(&mut self, w: &World, f: &str, id: NodeId) {
        let n = w.node(id);
        let ty = n.node_type();
        let at = |p: &str| edit::written_at(w, id, p).and_then(|a| a.rsplit_once(':').map(|(f, l)| (f.to_string(), l.parse().unwrap_or(0)))).filter(|a| a.0 == f);
        self.groups.extend(n.v(nodes::Node::groups).as_list().iter().map(|g| g.as_str().to_string()));
        let script = n.str(nodes::Node::script);
        if let Some(a) = at("script").filter(|_| self.scripts && !script.is_empty()) {
            match self.class(script) {
                None => {
                    let hint = suggest(script, self.classes.iter().map(|c| c.name.as_str())).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                    let hint = if script.ends_with(".cs") { " Give the name of the class, not of the file.".into() } else { hint };
                    self.error(&a, format!("no script class `{script}`.{hint}"));
                }
                Some(c) => {
                    if registry().find(&c.base).is_some_and(|b| !n.is(b.id)) {
                        self.error(&a, format!("`{script}` derives from {}, so it cannot be on a {}", c.base, ty.name()));
                    }
                }
            }
        }
        for (k, v) in &n.script_props {
            let Some(a) = at(k) else { continue };
            let class = self.class(script);
            let found = class.and_then(|c| c.exports.iter().find(|e| e.name.replace('_', "").eq_ignore_ascii_case(&k.replace('_', ""))));
            match found {
                Some(e) => {
                    if let Some(t) = mote_core::Ty::parse(&e.ty).filter(|t| *t != mote_core::Ty::Node) {
                        if let Err(m) = v.clone().coerce(t) {
                            self.error(&a, format!("{k}: {m}"));
                        }
                    }
                }
                None if !script.is_empty() && class.is_none() => {}
                None => {
                    let names: Vec<&str> = ty.props.iter().map(|p| p.name).chain(class.iter().flat_map(|c| &c.exports).map(|e| e.name.as_str())).collect();
                    let hint = suggest(k, names.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                    let hint = if hint.is_empty() && class.is_some() { format!(" Exports of {script}: {}", class.unwrap().exports.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ")) } else if hint.is_empty() { format!(" It has: {}", ty.props[ty.base.map_or(0, |b| registry().get(b).props.len())..].iter().map(|p| p.name).collect::<Vec<_>>().join(", ")) } else { hint };
                    self.error(&a, format!("{} has no property `{k}`{}.{hint}", ty.name(), if script.is_empty() { " and no script".into() } else { format!(", nor does {script} export it") }));
                }
            }
        }
        for (i, p) in ty.props.iter().enumerate() {
            if n.props[i] == ty.defaults[i] {
                continue;
            }
            let Some(a) = at(p.name) else { continue };
            match p.hint {
                Hint::File(_) => self.file(&a, n.str(i)),
                Hint::Resource(schema) => self.resource(w, &a, schema, &n.props[i]),
                _ => {}
            }
        }
        if n.is(nodes::Model3D::ID) && !n.str(nodes::Model3D::animation).is_empty() {
            let name = n.str(nodes::Model3D::animation);
            // A model that is missing or broken is reported above, or when the scene is made.
            if let (Some(a), Ok(m)) = (at("animation"), mote_model::load(&w.assets, n.str(nodes::Model3D::model))) {
                if m.animation(name).is_none() {
                    self.error(&a, m.no_animation(name));
                }
            }
        }
        if n.is(nodes::UILayer::ID) {
            let sheets = n.v(nodes::UILayer::stylesheets).as_list().iter().map(|s| s.as_str().to_string()).collect::<Vec<_>>();
            for s in &sheets {
                if let Some(a) = at("stylesheets") {
                    self.file(&a, s);
                }
            }
            let d = n.str(nodes::UILayer::document);
            if !d.is_empty() {
                self.documents.insert(d.into(), (sheets, n.v(nodes::UILayer::data).clone()));
            }
        }
    }

    fn file(&mut self, at: &(String, usize), f: &str) {
        let f = f.split('#').next().unwrap_or("");
        if !f.is_empty() && !self.exists(f) {
            self.error(at, self.missing(f));
        }
    }

    /// A map or the file that holds it, with the files it names.
    fn resource(&mut self, w: &World, at: &(String, usize), schema: &str, v: &Value) {
        let map = match v {
            Value::Str(f) => {
                if !self.exists(f.split('#').next().unwrap_or("")) {
                    return self.file(at, f);
                }
                match w.load_resource(f, schema) {
                    Ok(m) => m,
                    Err(e) => return self.error(&located(f, &e).0, located(f, &e).1),
                }
            }
            v => v.clone(),
        };
        self.references(at, &map);
        let shader = map.field("shader").as_str();
        if let Ok(p) = mote_model::params(map.field("params"), false) {
            self.params.insert(shader.into(), p);
        }
    }

    /// Texts in a resource that look like files of the project.
    fn references(&mut self, at: &(String, usize), v: &Value) {
        match v {
            Value::Str(s) if is_path(s) => self.file(at, s),
            Value::List(l) => l.iter().for_each(|v| self.references(at, v)),
            Value::Map(m) => m.values().for_each(|v| self.references(at, v)),
            _ => {}
        }
    }

    fn connection(&mut self, w: &World, f: &str, id: NodeId, c: &mote_core::scene::SceneConnection) {
        let at = (f.to_string(), c.line + 1);
        let signals = |id: NodeId| {
            let n = w.node(id);
            let own = self.class(n.str(nodes::Node::script)).into_iter().flat_map(|c| c.signals.iter().map(|s| s.name.clone()));
            n.node_type().signals.iter().map(|s| s.name.to_string()).chain(own).collect::<Vec<_>>()
        };
        let unknown = |c: &Checker, id: NodeId| {
            let s = w.node(id).str(nodes::Node::script);
            !s.is_empty() && c.class(s).is_none()
        };
        let list = signals(id);
        if !list.contains(&c.signal) && !unknown(self, id) {
            let hint = suggest(&c.signal, list.iter().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or(format!(" Signals: {}", list.join(", ")));
            self.error(&at, format!("{} has no signal `{}`.{hint}", w.node(id).name, c.signal));
        }
        let Some(t) = w.find(id, &c.target) else { return };
        if unknown(self, t) {
            return;
        }
        let n = w.node(t);
        let mut methods: Vec<String> = n.node_type().methods.iter().map(|m| m.name.to_string()).collect();
        methods.extend(self.class(n.str(nodes::Node::script)).into_iter().flat_map(|c| c.methods.iter().map(|m| m.name.clone())));
        let same = |a: &str| a.replace('_', "").eq_ignore_ascii_case(&c.method.replace('_', ""));
        if !methods.iter().any(|m| same(m)) && w.host().is_none() {
            // Private methods may be connected too, but the class list has only public ones.
            let class = self.class(n.str(nodes::Node::script)).cloned();
            let source = class.as_ref().and_then(|c| self.text(&c.file)).unwrap_or_default();
            if source.contains(&format!(" {}(", c.method)) {
                return;
            }
            let hint = suggest(&c.method, methods.iter().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            self.error(&at, format!("{} has no method `{}`.{hint}", n.name, c.method));
        }
    }

    // ------------------------------------------------------------ other files

    fn others(&mut self, w: &World) {
        let shaders: Vec<_> = self.files.iter().filter(|f| f.ends_with(".wgsl")).map(|f| (f.clone(), self.text(f).unwrap_or_default())).collect();
        // What a material file hands to its shader, where no scene has said it already.
        for f in self.files.iter().filter(|f| f.ends_with(".mat")) {
            let Some(v) = self.text(f).and_then(|t| serde_json::from_str::<serde_json::Value>(&strip_comments(&t)).ok()) else { continue };
            if let (Some(shader), Ok(p)) = (v["shader"].as_str(), mote_model::params(&mote_core::Value::from_json(&v["params"]), false)) {
                self.params.entry(shader.into()).or_insert(p);
            }
        }
        for (f, text) in &shaders {
            // A file that others include is checked with them.
            if shaders.iter().any(|(_, t)| t.lines().any(|l| l.trim().strip_prefix("#include").is_some_and(|n| n.trim().trim_matches('"') == f.as_str()))) {
                continue;
            }
            let params = self.params.get(f).cloned().unwrap_or_default();
            let whole = mote_render::with_includes(f, text, &|p| shaders.iter().find(|(f, _)| f == p).map(|(_, t)| t.clone()));
            if let Err(e) = whole.and_then(|text| mote_render::check_shader(f, &text, &params)) {
                let (at, m) = located(f, &e);
                self.error(&at, m);
            }
        }
        for f in self.files.clone().iter().filter(|f| [".json", ".anim", ".frames", ".tileset", ".mat", ".env", ".loot"].iter().any(|e| f.ends_with(e))) {
            if let Err(e) = serde_json::from_str::<serde_json::Value>(&strip_comments(&self.text(f).unwrap_or_default())) {
                self.add("error", f, e.line(), e.to_string());
            }
        }
        for f in self.files.clone().iter().filter(|f| f.ends_with(".loot")) {
            self.loot(f);
        }
        self.interface(w);
        for f in self.files.clone().iter().filter(|f| f.ends_with(".test")) {
            for (line, m) in crate::test::parse(f, &self.text(f).unwrap_or_default()).err().unwrap_or_default() {
                self.add("error", f, line, m);
            }
        }
    }

    /// A table of random loot, see LOOT.md. The game reads it with `LootTable.Parse` of the C# library.
    fn loot(&mut self, file: &str) {
        const USUAL: &[&str] = &["legendary", "epic", "rare", "uncommon", "common"];
        let text = self.text(file).unwrap_or_default();
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&strip_comments(&text)) else { return };
        let line = |name: &str| text.lines().position(|l| l.contains(&format!("\"{name}\""))).map_or(0, |i| i + 1);
        let Some(table) = v.as_object() else {
            return self.add("error", file, 1, "a table is { \"legendary\": [\"crown\"], \"common\": [\"bread\"] }");
        };
        let own = table.get("tiers").map(|t| t.as_object());
        if own == Some(None) {
            return self.add("error", file, line("tiers"), "\"tiers\" is { \"name\": chance }, the rarest first");
        }
        let own = own.flatten();
        for (tier, _) in own.into_iter().flatten().filter(|(_, c)| !c.as_f64().is_some_and(|c| (0.0..=1.0).contains(&c))) {
            self.add("error", file, line(tier), format!("the chance of tier \"{tier}\" is a number from 0 to 1"));
        }
        let tiers: Vec<&str> = own.map_or(USUAL.to_vec(), |t| t.keys().map(String::as_str).collect());
        let whole = |c: &serde_json::Value| c.as_i64().is_some_and(|c| (1..=i32::MAX as i64).contains(&c));
        for (tier, items) in table.iter().filter(|(k, _)| *k != "tiers") {
            if !tiers.contains(&tier.as_str()) {
                let hint = suggest(tier, tiers.iter().copied()).map_or_else(|| format!(" There are: {}", tiers.join(", ")), |s| format!(" Did you mean `{s}`?"));
                self.add("error", file, line(tier), format!("no tier \"{tier}\".{hint}"));
            }
            let mut names = vec![];
            match items {
                serde_json::Value::Array(l) if l.iter().all(|i| i.is_string()) => names.extend(l.iter().filter_map(|i| i.as_str())),
                serde_json::Value::Object(o) => {
                    for (item, v) in o {
                        names.push(item.as_str());
                        let weight = |v: &serde_json::Value| v.as_f64().is_some_and(|w| w > 0.0);
                        let fine = v.as_object().map_or(weight(v), |o| o.iter().all(|(k, v)| match (k.as_str(), v.as_array()) {
                            ("weight", _) => weight(v),
                            ("count", Some(c)) => c.len() == 2 && c.iter().all(whole) && c[0].as_i64() <= c[1].as_i64(),
                            ("count", None) => whole(v),
                            _ => false,
                        }));
                        if !fine {
                            self.add("error", file, line(item), format!("\"{item}\" takes a weight above 0, or {{ \"weight\": 2, \"count\": [1, 6] }}"));
                        }
                    }
                }
                _ => self.add("error", file, line(tier), format!("\"{tier}\" is a list of names, or {{ \"name\": weight }}")),
            }
            for other in names.into_iter().filter(|n| n.ends_with(".loot") && !self.exists(n)).collect::<Vec<_>>() {
                let m = self.missing(other);
                self.add("error", file, line(other), m);
            }
        }
    }

    fn interface(&mut self, w: &World) {
        let html: Vec<(String, String)> = self.files.iter().filter(|f| f.ends_with(".html")).filter_map(|f| Some((f.clone(), self.text(f)?))).collect();
        // Parts are checked where they are put in, with the styles and data they get there.
        let part = |f: &str| html.iter().any(|(g, t)| g != f && ["<component", "<include"].iter().any(|tag| t.split(tag).skip(1).any(|r| r.split('>').next().is_some_and(|r| r.contains(f)))));
        let words: BTreeSet<String> = self.files.iter().filter(|f| f.ends_with(".cs")).filter_map(|f| self.text(f)).flat_map(|t| t.split('"').skip(1).step_by(2).flat_map(str::split_whitespace).map(String::from).collect::<Vec<_>>()).collect();
        let mut ui = mote_ui::Ui::new(Rc::new(RefCell::new(mote_text::TextEngine::new())));
        // A rule is unused when every document that has its style sheet says so.
        let mut unused: BTreeMap<Problem, usize> = BTreeMap::new();
        let mut users: BTreeMap<String, usize> = BTreeMap::new();
        for (f, t) in &html {
            let shown = self.documents.get(f).cloned();
            if shown.is_none() && part(f) {
                continue;
            }
            let bare = shown.is_none() && !t.contains("<link") && !t.contains("<style");
            let (sheets, data) = shown.unwrap_or_default();
            for css in self.sheets(t, &sheets) {
                *users.entry(css).or_default() += 1;
            }
            // Scripts fill in the data later, so only the document itself can be judged here.
            for d in ui.check(w, f, &sheets, &data) {
                let p = Problem { file: d.file.clone(), line: d.line as usize, level: d.level, message: d.message };
                if p.message.starts_with("rule `") && p.message.contains(" is unused: ") {
                    let name = p.message.split(" is unused: ").nth(1).and_then(|m| m.split('`').nth(1)).unwrap_or("");
                    // A script adds it.
                    if !words.contains(name) {
                        // The hint differs by document.
                        let message = p.message.split(" Did you mean").next().unwrap_or("").to_string();
                        *unused.entry(Problem { message, ..p }).or_default() += 1;
                    }
                } else if !(bare && p.message.starts_with("no rule styles")) {
                    self.out.insert(p);
                }
            }
        }
        self.out.extend(unused.into_iter().filter(|(p, n)| *n >= users.get(&p.file).copied().unwrap_or(1)).map(|p| p.0));
    }

    /// Style sheets of a document, with those that they import.
    fn sheets(&self, html: &str, given: &[String]) -> BTreeSet<String> {
        let css: Vec<&String> = self.files.iter().filter(|f| f.ends_with(".css")).collect();
        let named = |t: &str, f: &str| t.contains(f.rsplit('/').next().unwrap_or(f));
        let mut out: BTreeSet<String> = css.iter().filter(|f| given.contains(f) || named(html, f)).map(|f| f.to_string()).collect();
        let mut todo: Vec<String> = out.iter().cloned().collect();
        while let Some(t) = todo.pop().and_then(|f| self.text(&f)) {
            for l in t.lines().filter(|l| l.contains("@import")) {
                todo.extend(css.iter().filter(|f| named(l, f) && out.insert(f.to_string())).map(|f| f.to_string()));
            }
        }
        out
    }

    /// Names in C# strings that must exist somewhere else: actions, groups, sounds, files.
    fn names_in_code(&mut self, w: &World) {
        const ACTIONS: &[&str] = &["IsActionPressed", "IsActionJustPressed", "IsActionJustReleased", "GetActionStrength", "GetAxis", "GetVector"];
        const GROUPS: &[&str] = &["GetNodesInGroup", "GetFirstNodeInGroup", "GetNodeCountInGroup", "CallGroup", "IsInGroup"];
        let code: Vec<(String, String)> = self.files.iter().filter(|f| f.ends_with(".cs")).filter_map(|f| Some((f.clone(), self.text(f)?))).collect();
        let all: Vec<(usize, Call)> = code.iter().enumerate().flat_map(|(i, (_, t))| calls(t).into_iter().map(move |c| (i, c))).collect();
        self.groups.extend(all.iter().filter(|c| c.1.func == "AddToGroup").flat_map(|c| c.1.args.iter().map(|s| s.to_string())));
        let sounds = mote_audio::presets();
        for (i, Call { line, of, func, args }) in all {
            let at = (code[i].0.clone(), line);
            let hint = |s: &str, of: Vec<&str>| suggest(s, of.iter().copied()).map_or_else(|| format!(" There are: {}", of.join(", ")), |s| format!(" Did you mean `{s}`?"));
            let first = args.first().copied().unwrap_or("");
            // Another class may have a method of the same name: `Save.Load("slot")` names no file.
            if ACTIONS.contains(&func) && (of == "Input" || func.starts_with("IsAction")) {
                for a in args.iter().filter(|a| !w.input.bindings.contains_key(**a)) {
                    let own = w.input.bindings.keys().map(String::as_str).filter(|k| !k.starts_with("ui_")).collect();
                    self.error(&at, format!("no input action `{a}` in mote.toml.{}", hint(a, own)));
                }
            } else if GROUPS.contains(&func) && !first.is_empty() && !self.groups.contains(first) {
                let known: Vec<String> = self.groups.iter().cloned().collect();
                self.add("warning", &at.0, line, format!("no node of any scene is in the group `{first}`, and no script adds one.{}", hint(first, known.iter().map(String::as_str).collect())));
            } else if (of, func) == ("Audio", "PlayOnce") && !first.is_empty() && !first.starts_with('{') && !sounds.contains_key(first) && !self.exists(first) {
                let m = if first.contains('.') { self.missing(first) } else { format!("no synth preset `{first}`.{}", hint(first, sounds.keys().map(String::as_str).collect())) };
                self.error(&at, m);
            } else if (func == "ChangeSceneToFile" || of == "GD" && matches!(func, "Load" | "LoadText" | "LoadJson" | "LoadBytes")) && !first.is_empty() {
                let f = first.strip_prefix("res://").unwrap_or(first);
                if !f.contains("://") && !self.exists(f) {
                    let m = self.missing(f);
                    self.error(&at, m);
                }
            }
        }
    }

    /// Files that no text of the project names.
    fn unused(&mut self) {
        // What other programs read, and the list of what they made, is no use of a file by the game.
        let tools = mote_link::tools().unwrap_or_default();
        let foreign = |f: &String| mote_link::make::is_source(&tools, f);
        let texts: Vec<(String, String)> = self.files.iter().filter(|f| !foreign(f)).filter(|f| ["scene", "toml", "json", "anim", "frames", "tileset", "tiles", "mat", "env", "loot", "html", "css", "cs", "wgsl", "test", "gltf"].contains(&ext(f))).filter_map(|f| Some((f.clone(), self.text(f)?))).collect();
        let open: BTreeSet<(&str, &str)> = texts.iter().flat_map(|(g, t)| openings(t).into_iter().map(move |p| (g.as_str(), p))).collect();
        for f in self.files.clone() {
            let e = ext(&f);
            if !["scene", "json", "anim", "frames", "tileset", "mat", "env", "loot", "html", "css", "wgsl", "png", "jpg", "jpeg", "webp", "svg", "wav", "ogg", "mp3", "flac", "glb", "gltf", "bin", "ttf", "otf", "woff2"].contains(&e) || f.starts_with("tests/") || foreign(&f) || !f.contains('/') && e == "json" {
                continue;
            }
            let name = f.rsplit('/').next().unwrap();
            let stem = name.rsplit_once('.').map_or(name, |n| n.0);
            let built = || open.iter().any(|(g, p)| *g != f && f.match_indices('/').map(|(i, _)| &f[i + 1..]).chain([f.as_str()]).any(|tail| tail.starts_with(p)));
            let all = f.rsplit_once('/').map(|(dir, _)| format!("{dir}/*.{e}"));
            if !texts.iter().any(|(g, t)| *g != f && (t.contains(name) || all.as_ref().is_some_and(|a| t.contains(a)) || t.contains(&format!("{stem}{{")))) && !built() {
                self.add("warning", &f, 0, "nothing in the project names this file");
            }
        }
    }

    /// Shapes with more triangles than they show, which cost speed in every picture.
    fn heavy(&mut self) {
        const MANY: usize = 4000;
        for f in self.files.clone() {
            if ext(&f) != "glb" {
                continue;
            }
            let Some((n, false)) = std::fs::File::open(self.assets.0.join(&f)).ok().and_then(mote_model::save::triangles) else { continue };
            if n > MANY {
                self.add("warning", &f, 0, format!("{n} triangles; `mote slim {f}` leaves out those that show nothing and bakes their detail into its pictures"));
            }
        }
    }
}

/// A call whose arguments begin with string literals.
struct Call<'a> {
    line: usize,
    /// What stands before the dot.
    of: &'a str,
    func: &'a str,
    /// The literals directly in it. A literal that is only the beginning of a text does not count.
    args: Vec<&'a str>,
}

fn calls(text: &str) -> Vec<Call<'_>> {
    let mut out = vec![];
    for (i, l) in text.lines().enumerate() {
        if l.trim_start().starts_with("//") {
            continue;
        }
        for (open, _) in l.match_indices("(\"") {
            let mut name = &l[..open];
            if name.ends_with('>') {
                name = name.rfind('<').map_or(name, |i| &name[..i]);
            }
            let word = |t: &str| t.rfind(|c: char| !c.is_alphanumeric() && c != '_').map_or(0, |i| i + 1);
            let start = word(name);
            let before = name[..start].strip_suffix('.').unwrap_or("");
            let mut args = vec![];
            let mut rest = &l[open + 1..];
            while let Some((s, r)) = rest.strip_prefix('"').and_then(|r| r.split_once('"')) {
                let r = r.trim_start();
                if !r.starts_with([',', ')']) {
                    break;
                }
                args.push(s);
                rest = r.strip_prefix(',').unwrap_or("").trim_start();
            }
            out.push(Call { line: i + 1, of: &before[word(before)..], func: &name[start..], args });
        }
    }
    out
}

/// Beginnings of paths that a text goes on building: `"ui/lang/" + code`, `art/{{name}}.png`.
fn openings(text: &str) -> BTreeSet<&str> {
    text.match_indices(['{', '"', '\'', '`']).filter_map(|(i, _)| {
        let t = &text[..i];
        let from = t.rfind(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.' | '/')).map_or(0, |i| i + t[i..].chars().next().map_or(1, char::len_utf8));
        let t = t[from..].trim_start_matches(['/', '.']);
        t.contains('/').then_some(t)
    }).collect()
}

fn ext(f: &str) -> &str {
    f.rsplit_once('.').map_or("", |e| e.1)
}

fn is_path(s: &str) -> bool {
    !s.contains([' ', '\n', ':']) && ["png", "jpg", "jpeg", "webp", "svg", "wav", "ogg", "mp3", "flac", "glb", "gltf", "wgsl", "scene", "json", "anim", "frames", "tileset", "mat", "env", "loot"].contains(&ext(s.split('#').next().unwrap_or(s)))
}

/// `a.scene: line 3: text` or `a.wgsl:3: text` as place and text.
fn located(file: &str, m: &str) -> ((String, usize), String) {
    if let Some((f, rest)) = m.split_once(": line ") {
        if let Some((n, t)) = rest.split_once(": ") {
            if let Ok(n) = n.parse() {
                return ((f.into(), n), t.into());
            }
        }
    }
    let rest = m.strip_prefix(file).unwrap_or(m);
    if let Some((n, t)) = rest.strip_prefix(':').and_then(|r| r.split_once(": ")) {
        if let Ok(n) = n.trim().parse() {
            return ((file.into(), n), t.into());
        }
    }
    ((file.into(), 0), rest.trim_start_matches(": ").into())
}

/// Check the whole project of a session.
pub fn project(s: &mut Session) -> Result<Vec<Problem>, String> {
    let root = s.game.root().ok_or("a packed game has no files to check")?;
    let st = s.game.script_state().clone();
    let assets = Rc::new(DirAssets(root));
    let mut c = Checker {
        files: assets.list(),
        assets: assets.clone(),
        classes: s.game.world.host().map(|h| h.classes()).unwrap_or_default(),
        scripts: st.state == "ok" || st.state == "none",
        out: BTreeSet::new(),
        params: BTreeMap::new(),
        documents: BTreeMap::new(),
        groups: BTreeSet::new(),
    };
    for d in &st.diagnostics {
        c.add(if d.error { "error" } else { "warning" }, &d.file, d.line as usize, format!("{} {}", d.code, d.message));
    }
    // Without settings everything else would seem wrong too.
    let Some(settings) = c.settings() else { return Ok(c.out.into_iter().collect()) };
    let mut w = World::new(settings, assets);
    for f in c.files.clone().iter().filter(|f| f.ends_with(".scene")) {
        c.scene(&mut w, f);
    }
    c.others(&w);
    c.names_in_code(&w);
    c.unused();
    c.heavy();
    Ok(c.out.into_iter().collect())
}

/// Problems in the project, if a file changed since this was last asked.
pub fn changed_files(s: &mut Session) -> Vec<String> {
    let Some(root) = s.game.root() else { return vec![] };
    let now = DirAssets(root).scan();
    if s.work.checked.as_ref() == Some(&now) {
        return vec![];
    }
    s.work.checked = Some(now);
    let found = project(s).unwrap_or_default();
    // Errors stay until they are gone; warnings are told once.
    let warnings: BTreeSet<String> = found.iter().filter(|p| p.level == "warning").map(|p| p.message.clone()).collect();
    let told = std::mem::replace(&mut s.work.warned, warnings);
    found.into_iter().filter(|p| p.level == "error" || !told.contains(&p.message)).map(|p| p.to_string()).collect()
}

fn check(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let list = project(s)?;
    if a.on("json") {
        return Ok(serde_json::to_value(&list).unwrap().into());
    }
    let errors = list.iter().filter(|p| p.level == "error").count();
    let head = format!("{}, {}", crate::show::plural(errors, "error"), crate::show::plural(list.len() - errors, "warning"));
    let mut lines: Vec<&Problem> = list.iter().collect();
    lines.sort_by_key(|p| p.level != "error");
    Ok(if list.is_empty() { "no problems".into() } else { format!("{head}\n{}", crate::show::lines(lines.into_iter().map(Problem::to_string).collect(), 100, "fix these first")) }.into())
}

pub static COMMANDS: &[Command] = &[Command {
    name: "check",
    tool: "project",
    params: &[p("json", "bool", "As a list of {file, line, level, message}.")],
    doc: "Check all files without running them: scenes, connections, resources, missing assets, C#, UI, shaders, tests, unused files. `status` does it by itself after changes.",
    example: "{}",
    run: check,
}];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_know_whose_they_are_and_what_is_only_a_beginning() {
        let c = calls("Save.Load(\"slot\"); GD.Load<PackedScene>(\"a.scene\"); GD.LoadJson(\"ui/lang/\" + code); Input.GetVector(\"l\", \"r\", \"u\", \"d\");");
        let seen: Vec<_> = c.iter().map(|c| (c.of, c.func, c.args.len())).collect();
        assert_eq!(seen, [("Save", "Load", 1), ("GD", "Load", 1), ("GD", "LoadJson", 0), ("Input", "GetVector", 4)]);
    }

    #[test]
    fn built_paths_are_seen() {
        let has = |t: &str, p: &str| openings(t).contains(p);
        assert!(has("Load(\"ui/lang/\" + Code)", "ui/lang/"));
        assert!(has("<img src=\"art/{{x}}.png\">", "art/"));
        assert!(has("GD.Load($\"res://levels/level{n}.scene\")", "levels/level"));
        assert!(!has("\"plain\" + x", "plain"));
    }
}
