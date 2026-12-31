//! Reading the running game: `status`, `tree`, `inspect`, `find`, `eval` and what it reported.

use crate::commands::{p, Args, Command};
use crate::expr::{self, Cx, Expr};
use crate::run::{self, section};
use crate::{edit, screen, show, Reply, Session};
use mote_core::world::Level;
use mote_core::{nodes, registry, Hint, NodeId, Value, World};
use mote_runtime::{resolve, Perf};
use std::collections::{BTreeMap, BTreeSet};

fn status(s: &mut Session, _: &Args) -> Result<Reply, String> {
    let g = &s.game;
    let w = &g.world;
    let (first, end) = g.range();
    let mode = match (s.live, s.held) {
        (false, _) => "headless; moves only with `step`".to_string(),
        (true, true) => "window open, held".into(),
        (true, false) => format!("window open, running at {}x", show::num(s.speed)),
    };
    let mut out = format!("{} {} | {} | tick {} ({} s, {} per second) | {mode}", w.settings.name, w.settings.version, w.current_scene, w.tick, show::num(w.time), w.settings.tick_rate);
    if w.paused {
        out += " | paused by the game";
    }
    if w.quit_requested {
        out += " | the game asked to quit; `time` op=restart starts it again";
    }
    out += &format!("\n{}, screen {}x{}, recorded {first} to {end}", show::plural(w.node_count(), "node"), w.settings.window.width, w.settings.window.height);
    let actions: Vec<String> = w.input.active_actions().map(|(a, v)| if v == 1.0 { a.into() } else { format!("{a}*{}", show::num(v as f64)) }).collect();
    if !actions.is_empty() {
        out += &format!("\npressed: {}", actions.join(" "));
    }
    let build;
    #[cfg(target_arch = "wasm32")]
    {
        build = false;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let st = g.script_state();
        let errors: Vec<String> = st.diagnostics.iter().filter(|d| d.error).map(|d| format!("{}:{}:{}: {} {}", d.file, d.line, d.column, d.code, d.message)).collect();
        out += &format!("\nscripts: {}", st.state);
        build = !errors.is_empty();
        if build {
            out += &section("build errors", &show::lines(errors, 12, "fix these first"));
        }
    }
    let new: Vec<_> = w.log.iter().filter(|l| l.seq > s.work.log_seen && l.level >= Level::Warning && !(build && l.source == "build")).cloned().collect();
    if !new.is_empty() {
        out += &section("new warnings and errors", &run::entries(w, &new, 12));
    }
    s.work.log_seen = run::seq(&s.game.world);
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Each problem once, however many ways lead to it.
        let found: Vec<String> = crate::check::changed_files(s).into_iter().filter(|p| !out.contains(p.rsplit(": ").next().unwrap_or(p))).collect();
        if !found.is_empty() {
            out += &section("check of changed files", &show::lines(found, 12, "`project` op=check has all"));
        }
    }
    out += "\n`state` says what the game is now: every script's fields, bodies, user data, the text on screen.";
    if s.playtest.is_some() {
        out += "\nA playtest is running; `playtest` has what the player says.";
    }
    Ok(out.into())
}

/// Properties of a node that are worth a word in an outline.
fn brief(w: &World, id: NodeId) -> String {
    let n = w.node(id);
    let ty = n.node_type();
    let mut out = vec![];
    for (i, p) in ty.props.iter().enumerate() {
        if matches!(p.hint, Hint::State | Hint::Virtual) || n.props[i] == ty.defaults[i] || matches!(p.name, "script" | "groups") {
            continue;
        }
        let (name, v) = match p.name {
            "quaternion" => ("rotation_degrees", w.get(id, "rotation_degrees").unwrap_or_default()),
            "rotation" => ("rotation_degrees", Value::from(n.f64(i).to_degrees())),
            name => (name, n.props[i].clone()),
        };
        let v = show::prop(w, p.hint, &v);
        // Curves, tiles and materials belong to `inspect`.
        out.push(if v.chars().count() > 48 { format!("{name}=...") } else { format!("{name}={v}") });
    }
    let more = out.len().saturating_sub(6);
    out.truncate(6);
    out.join(" ") + &if more > 0 { format!(" +{more}") } else { String::new() }
}

pub fn head(w: &World, id: NodeId) -> String {
    let n = w.node(id);
    let mut t = format!("{} ({})", n.name, n.node_type().name());
    let script = n.str(nodes::Node::script);
    if !script.is_empty() {
        t += &format!(" script={script}");
    }
    let groups: Vec<&str> = n.v(nodes::Node::groups).as_list().iter().map(Value::as_str).collect();
    if !groups.is_empty() {
        t += &format!(" groups={}", groups.join(","));
    }
    if let Some(o) = n.origins.iter().find(|o| &*o.path == ".").filter(|_| n.origins.len() > 1 || n.parent != w.root) {
        t += &format!(" from {}", o.scene);
    }
    t
}

/// Siblings of one kind shown before the rest is folded.
const ALIKE: usize = 4;

struct Outline<'a> {
    w: &'a World,
    depth: usize,
    /// Nodes to show, when there is a filter.
    keep: Option<BTreeSet<NodeId>>,
    fold: bool,
    lines: Vec<String>,
}

/// Nodes with the same type, scene and script, and nothing below that is worth its own line.
fn kind(w: &World, id: NodeId) -> Option<(u16, Option<&str>, &str)> {
    let n = w.node(id);
    let scene = n.origins.first().filter(|o| &*o.path == ".").map(|o| &*o.scene);
    (n.children.is_empty() || scene.is_some()).then(|| (n.ty, scene, n.str(nodes::Node::script)))
}

impl Outline<'_> {
    fn node(&mut self, id: NodeId, d: usize) {
        let w = self.w;
        let n = w.node(id);
        let pad = "  ".repeat(d);
        let mut t = format!("{pad}{}", head(w, id));
        let b = brief(w, id);
        if !b.is_empty() {
            t += &format!("  {b}");
        }
        if d >= self.depth && !n.children.is_empty() {
            t += &format!("  ({} below)", show::plural(w.subtree(id).len() - 1, "node"));
        }
        self.lines.push(t);
        if d >= self.depth {
            return;
        }
        let mut seen: Vec<((u16, Option<&str>, &str), usize, NodeId)> = vec![];
        let kids: Vec<NodeId> = n.children.iter().filter(|c| self.keep.as_ref().is_none_or(|k| k.contains(c))).copied().collect();
        for c in &kids {
            if self.fold {
                if let Some(k) = kind(w, *c) {
                    let total = n.children.iter().filter(|c| kind(w, **c) == Some(k)).count();
                    match seen.iter_mut().find(|s| s.0 == k) {
                        Some(s) => {
                            s.1 += 1;
                            s.2 = *c;
                            if total > ALIKE + 1 && s.1 > ALIKE {
                                if s.1 == total {
                                    self.lines.push(format!("{pad}  ... {} more alike, to {}", total - ALIKE, w.node(*c).name));
                                }
                                continue;
                            }
                        }
                        None => seen.push((k, 1, *c)),
                    }
                }
            }
            self.node(*c, d + 1);
        }
    }
}

fn tree(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let w = &s.game.world;
    let from = match a.str("node") {
        Some(n) => resolve(w, n)?,
        None => w.root,
    };
    let word = a.text("filter");
    let mut o = Outline { w, depth: a.count("depth", 64), keep: None, fold: word.is_empty() && !a.on("all"), lines: vec![] };
    if !word.is_empty() {
        let ty = registry().find(word);
        let low = word.to_lowercase();
        // Parents stay, to show where the hits are.
        let mut keep = BTreeSet::new();
        for id in w.subtree(from) {
            if head(w, id).to_lowercase().contains(&low) || ty.is_some_and(|t| w.node(id).is(t.id)) {
                let mut up = id;
                while !up.is_none() && keep.insert(up) && up != from {
                    up = w.node(up).parent;
                }
            }
        }
        if keep.is_empty() {
            return Err(format!("no node matches `{word}`"));
        }
        o.keep = Some(keep);
    }
    o.node(from, 0);
    Ok(show::lines(o.lines, a.count("max", 100), "use `node`, `depth` or `filter`, or raise `max`").into())
}

/// One property or script field with everything known about it.
fn property(s: &mut Session, id: NodeId, name: &str) -> Result<Reply, String> {
    let w = &s.game.world;
    let private = || w.host()?.state(w, id).into_iter().find(|f| f.0 == name).map(|f| f.1);
    let v = w.get(id, name).or_else(private).ok_or_else(|| format!("{} has no property or script field `{name}`; `inspect node={}` lists them", show::name(w, id), show::name(w, id)))?;
    let n = w.node(id);
    let mut out = format!("{}.{name} = ", show::name(w, id));
    match n.node_type().prop(name) {
        Some(i) => {
            let p = &n.node_type().props[i];
            let d = &n.node_type().defaults[i];
            out += &format!("{}\n{} Default {}.", show::prop(w, p.hint, &v), p.doc, show::prop(w, p.hint, d));
        }
        None => {
            out += &show::value(w, &v);
            let class = w.host().and_then(|h| h.classes().into_iter().find(|c| c.name == n.str(nodes::Node::script)));
            if let Some((c, e)) = class.as_ref().and_then(|c| Some((c, c.exports.iter().find(|e| e.name == name)?))) {
                let line = crate::project::declared(w, &c.file, name).map(|l| format!(":{l}")).unwrap_or_default();
                out += &format!("\n{} exported by {} ({}{line}). {}", e.ty, c.name, c.file, e.doc);
            }
        }
    }
    if let Some(at) = edit::written_at(w, id, name) {
        out += &format!("\nwritten at {at}");
    }
    Ok(out.trim_end().to_string().into())
}

fn inspect(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let id = match resolve(&s.game.world, a.text("node")) {
        Ok(id) => id,
        Err(e) => match a.text("node").rsplit_once('.').and_then(|(n, p)| Some((resolve(&s.game.world, n).ok()?, p))) {
            Some((id, p)) => return property(s, id, p),
            None => return Err(e),
        },
    };
    let (all, docs) = (a.on("all"), a.on("docs"));
    let w = &s.game.world;
    let n = w.node(id);
    let ty = n.node_type();
    let mut out = format!("{}  {}", w.path_of(id), head(w, id));
    let from: Vec<String> = n.origins.iter().rev().map(|o| {
        let l = w.load_scene(&o.scene).ok().and_then(|d| Some(d.nodes[d.find(&o.path)?].line + 1));
        format!("{}:{}", o.scene, l.unwrap_or(0))
    }).collect();
    out += &if from.is_empty() { "\nmade at run time".to_string() } else { format!("\nwritten at {}", from.join(", in the instanced scene ")) };
    if let Some(p) = screen::place(w, id) {
        out += &format!("\nworld position {}", show::value(w, &p));
        if let Some((a, b)) = screen::world_size3(w, id) {
            out += &format!(", size {} m", show::nums(&(b - a).to_array()));
        }
        match screen::bounds(w, id) {
            Some(b) => out += &format!(", on screen x {} y {} {}x{}", show::num(b.x as f64), show::num(b.y as f64), show::num(b.z as f64), show::num(b.w as f64)),
            None => match screen::position(w, id) {
                Some(p) => out += &format!(", on screen {}", show::nums(&p.to_array())),
                None => out += ", not in front of the camera",
            },
        }
    }
    if !w.visible_in_tree(id) {
        out += "\nnot visible: it or a parent has visible = false";
    }
    if !w.can_process(id) {
        out += "\nnot processing: paused or process_mode";
    }
    let (mut set, mut state) = (vec![], vec![]);
    for (i, p) in ty.props.iter().enumerate() {
        if p.hint == Hint::Virtual && !matches!(p.name, "rotation_degrees") || matches!(p.name, "script" | "groups" | "quaternion") {
            continue;
        }
        let v = w.get(id, p.name).unwrap_or_default();
        let plain = v == ty.defaults[i] || p.name == "rotation_degrees" && n.props[ty.prop("quaternion").or(ty.prop("rotation")).unwrap()] == ty.defaults[ty.prop("quaternion").or(ty.prop("rotation")).unwrap()] || p.name == "rotation" && ty.prop("rotation_degrees").is_some();
        if plain && !all {
            continue;
        }
        let mut line = format!("{} = {}", p.name, show::prop(w, p.hint, &v));
        if p.hint == Hint::State {
            state.push(line);
            continue;
        }
        match edit::written_at(w, id, p.name) {
            Some(at) => line += &format!("   {at}"),
            None if !plain => line += "   (changed while running)",
            None => {}
        }
        if docs {
            line += &format!("   # {}", p.doc);
        }
        set.push(line);
    }
    if !set.is_empty() {
        out += &section(if all { "properties" } else { "properties that are not default" }, &set.join("\n"));
    }
    if !state.is_empty() {
        out += &section("state", &state.join("\n"));
    }
    let script = n.str(nodes::Node::script);
    if !script.is_empty() {
        let host = w.host();
        let class = host.as_ref().and_then(|h| h.classes().into_iter().find(|c| c.name == script));
        let mut lines = vec![];
        if let Some(c) = &class {
            for e in &c.exports {
                let v = w.get(id, &e.name).unwrap_or_default();
                let mut line = format!("{} = {}", e.name, show::value(w, &v));
                if let Some(at) = edit::written_at(w, id, &e.name) {
                    line += &format!("   {at}");
                }
                if docs && !e.doc.is_empty() {
                    line += &format!("   # {}", e.doc);
                }
                lines.push(line);
            }
        }
        let title = format!("script {script}{} exports", class.as_ref().map(|c| format!(" ({})", c.file)).unwrap_or_default());
        if !lines.is_empty() {
            out += &section(&title, &lines.join("\n"));
        } else if class.is_none() {
            out += &format!("\nscript {script} is not loaded; `status` shows build errors");
        }
        if n.script_attached {
            let known: Vec<String> = class.iter().flat_map(|c| &c.exports).map(|e| e.name.replace('_', "").to_lowercase()).collect();
            let fields: Vec<String> = host.map(|h| h.state(w, id)).unwrap_or_default().into_iter().filter(|(k, _)| !known.contains(&k.replace('_', "").to_lowercase())).map(|(k, v)| format!("{k} = {}", show::value(w, &v))).collect();
            if !fields.is_empty() {
                out += &section("script fields", &fields.join("\n"));
            }
        }
        if let Some(c) = class.filter(|c| docs || !c.signals.is_empty() || !c.methods.is_empty()) {
            let list = |m: &[mote_core::world::ScriptMember]| m.iter().map(|m| format!("{}{}", m.name, m.ty)).collect::<Vec<_>>().join(", ");
            if !c.signals.is_empty() {
                out += &format!("\nscript signals: {}", list(&c.signals));
            }
            if !c.methods.is_empty() {
                out += &format!("\nscript methods: {}   (`search` words={}.{} shows the code)", list(&c.methods), c.name, c.methods[0].name);
            }
        }
    }
    let mut links: Vec<String> = n.connections.iter().map(|c| format!("{} -> {}.{}", c.signal, if c.target == id { "self".into() } else { show::name(w, c.target) }, c.method)).collect();
    for o in w.subtree(w.root) {
        if o != id {
            links.extend(w.node(o).connections.iter().filter(|c| c.target == id).map(|c| format!("{} <- {}.{}", c.method, show::name(w, o), c.signal)));
        }
    }
    if !links.is_empty() {
        out += &section("connections", &show::lines(links, 20, "the rest is alike"));
    }
    if !n.children.is_empty() {
        // Those with a script first, and rows of plain ones counted.
        let kind = |c: NodeId| w.node(c).node_type().name();
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        let plain = |c: NodeId| !w.node(c).script_attached && w.node(c).children.is_empty();
        n.children.iter().filter(|c| plain(**c)).for_each(|c| *kinds.entry(kind(*c)).or_default() += 1);
        let (own, rest): (Vec<NodeId>, Vec<NodeId>) = n.children.iter().filter(|c| !plain(**c) || kinds[kind(**c)] <= 4).partition(|c| w.node(**c).script_attached);
        let mut list: Vec<String> = own.iter().chain(&rest).map(|c| format!("{} ({})", w.node(*c).name, kind(*c))).collect();
        let more = list.len().saturating_sub(20);
        list.truncate(20);
        list.extend((more > 0).then(|| format!("{more} more")));
        list.extend(kinds.iter().filter(|k| *k.1 > 4).map(|(k, n)| format!("{n} {k}")));
        out += &format!("\nchildren: {}", list.join(", "));
    }
    Ok(out.into())
}

fn find(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let cond = run::exprs(a, "where")?;
    let near = a.str("near").map(Expr::parse).transpose()?;
    let shown = a.list("show").iter().map(|e| Expr::parse(e)).collect::<Result<Vec<_>, _>>()?;
    let w = &mut s.game.world;
    let ty = a.str("type").map(|t| {
        registry().find(t).map(|t| t.id).ok_or_else(|| {
            let hint = mote_core::registry::suggest(t, registry().types.iter().map(|t| t.name())).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            format!("no node type `{t}`.{hint}")
        })
    }).transpose()?;
    let (group, name, script) = (a.text("group"), a.text("name").to_lowercase(), a.text("script"));
    let under = a.str("under").map(|u| resolve(w, u)).transpose()?.unwrap_or(w.root);
    let mut ids = w.subtree(under);
    ids.retain(|id| {
        let n = w.node(*id);
        ty.is_none_or(|t| n.is(t))
            && (group.is_empty() || w.in_group(*id, group))
            && (script.is_empty() || n.str(nodes::Node::script).eq_ignore_ascii_case(script))
            && (name.is_empty() || matches(&n.name.to_lowercase(), &name))
    });
    let mut cx = Cx { strict: false, ..Cx::new(&mut s.game) };
    let mut rows: Vec<(f64, Vec<String>)> = vec![];
    for id in ids {
        cx.me = Some(id);
        let mut ok = true;
        for c in &cond {
            ok &= c.holds(&mut cx)?;
        }
        if !ok {
            continue;
        }
        let mut d = 0.0;
        if let Some(e) = &near {
            cx.me = None;
            let at = e.eval(&mut cx)?;
            cx.me = Some(id);
            let v = expr::gap(&cx, &at, &id.into());
            if at == Value::Nil {
                return Err(format!("`near`: {} is no node or position", e.text));
            }
            let Some(v) = v else { continue };
            d = v;
        }
        let vals = shown.iter().map(|e| e.eval(&mut cx).map(|v| show::value(&cx.game.world, &v))).collect::<Result<Vec<_>, _>>()?;
        let w = &cx.game.world;
        let n = w.node(id);
        let mut row = vec![show::name(w, id), n.node_type().name().into()];
        if near.is_some() {
            row.push(format!("{} away", show::num(d)));
        }
        if shown.is_empty() {
            row.push(screen::place(w, id).map_or(String::new(), |p| format!("at {}", show::value(w, &p))));
            row.push(n.str(nodes::Node::script).into());
        } else {
            row.extend(shown.iter().zip(vals).map(|(e, v)| format!("{}={v}", e.text)));
        }
        rows.push((d, row));
    }
    if near.is_some() {
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let n = rows.len();
    if n == 0 {
        return Ok("no node matches".to_string().into());
    }
    let max = a.count("max", 40);
    let lines = show::table(&rows.into_iter().take(max).map(|r| r.1).collect::<Vec<_>>());
    Ok(format!("{}\n{lines}{}", show::plural(n, "node"), if n > max { format!("\n... {} more; raise `max`", n - max) } else { String::new() }).into())
}

/// `*` stands for anything; without it, a part of the name is enough.
pub(crate) fn matches(name: &str, pattern: &str) -> bool {
    if !pattern.contains('*') {
        return name.contains(pattern);
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let Some(mut rest) = name.strip_prefix(parts[0]) else { return false };
    for (i, p) in parts[1..].iter().enumerate() {
        if i + 2 == parts.len() {
            return rest.ends_with(p);
        }
        let Some(at) = rest.find(p) else { return false };
        rest = &rest[at + p.len()..];
    }
    true
}

fn eval(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let list = a.list("exprs");
    let mut values = vec![];
    for t in &list {
        values.push(Expr::parse(t)?.eval(&mut Cx::new(&mut s.game))?);
    }
    if a.on("json") {
        let json = if let [v] = &values[..] { v.to_json() } else { list.iter().map(|t| t.to_string()).zip(values.iter().map(Value::to_json)).collect::<serde_json::Map<_, _>>().into() };
        return Ok(json.to_string().into());
    }
    let w = &s.game.world;
    let mut short = false;
    let mut out: Vec<String> = values.iter().zip(&list).map(|(value, t)| {
        let v = match value {
            // A list on its own deserves lines.
            Value::List(l) if l.len() > 8 && list.len() == 1 => format!("{}\n{}", show::plural(l.len(), "item"), show::lines(l.iter().map(|v| show::value(w, v)).collect(), 40, "filter with count(x, condition)")),
            Value::Map(m) if m.len() > 8 && list.len() == 1 => show::lines(m.iter().map(|(k, v)| format!("{k}: {}", show::inner(w, v))).collect(), 40, "ask for one key"),
            v => show::value(w, v),
        };
        short |= matches!(value, Value::List(_) | Value::Map(_)) && (v.contains(" keys}") || v.contains(" items]") || v.contains("... +"));
        if list.len() == 1 { v } else { format!("{t} = {v}") }
    }).collect();
    if short {
        out.push("(shortened; `json=true` shows all)".into());
    }
    Ok(out.join("\n").into())
}

fn log(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let w = &s.game.world;
    let level = match a.str("level") {
        None => Level::Debug,
        Some(l) => serde_level(l)?,
    };
    let (text, since) = (a.text("filter").to_lowercase(), a.int("since").map_or(0, |t| if t < 0 { w.tick.saturating_add_signed(t) } else { t as u64 }));
    let list: Vec<_> = w.log.iter().filter(|l| l.level >= level && l.tick >= since && (text.is_empty() || format!("{} {} {}", l.source, l.node, l.message).to_lowercase().contains(&text))).cloned().collect();
    let out = if list.is_empty() { "nothing".into() } else { run::entries(w, &list, a.count("max", 50)) };
    s.work.log_seen = run::seq(w);
    Ok(out.into())
}

fn serde_level(l: &str) -> Result<Level, String> {
    Ok(match l {
        "debug" => Level::Debug,
        "info" => Level::Info,
        "warning" => Level::Warning,
        "error" => Level::Error,
        _ => return Err(format!("level must be debug, info, warning or error, got `{l}`")),
    })
}

fn events(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let w = &s.game.world;
    let since = a.int("since").map_or(0, |t| if t < 0 { w.tick.saturating_add_signed(t) } else { t as u64 });
    let filter = a.text("filter").to_lowercase();
    let max = a.count("max", 60);
    let list: Vec<_> = w.events.iter().filter(|e| e.tick >= since && (filter.is_empty() || format!("{} {}.{}", e.kind, e.node, e.detail).to_lowercase().contains(&filter))).collect();
    Ok(if list.is_empty() { "nothing".to_string() } else { run::events(w, &list, 0, max) }.into())
}

fn perf(s: &mut Session, a: &Args) -> Result<Reply, String> {
    if a.on("reset") {
        s.game.perf = Perf::default();
        return Ok("measuring from now on".to_string().into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let gpu = if a.on("gpu") { Some(s.time_pictures(20)?) } else { None };
    #[cfg(target_arch = "wasm32")]
    let gpu: Option<Vec<(f64, f64)>> = if a.on("gpu") { return Err("a browser does not tell when the graphics device is done".into()) } else { None };
    let g = &s.game;
    let budget = 1000.0 / g.world.settings.tick_rate as f64;
    let mut out = vec![format!("budget {} ms per tick", show::num(budget))];
    let drawing = if s.live { "drawing (processor only; may include waiting for the screen)" } else { "drawing (processor only)" };
    for (name, v) in [("tick", &g.perf.tick), (drawing, &g.perf.draw), ("snapshot for going back in time", &g.perf.snapshot)] {
        let j = Perf::summary(v);
        if !j.is_null() {
            out.push(format!("{name}: median {} ms, 95% below {}, longest {}, of the last {}", j["median_ms"], j["p95_ms"], j["max_ms"], j["samples"]));
        }
    }
    match gpu {
        Some(mut t) => {
            t.sort_by(|a, b| a.1.total_cmp(&b.1));
            let size = crate::screen::size(&g.world);
            out.push(format!("graphics device: median {} ms after the processor handed a picture over, longest {}, of {} at {}x{}", show::num(t[t.len() / 2].1), show::num(t[t.len() - 1].1), t.len(), size.x, size.y));
        }
        None => out.push("graphics device: not in these times; `gpu=true` draws 20 pictures and measures it".into()),
    }
    let r = s.renderer.as_ref().or(s.work.shots.as_ref());
    if let Some(r) = r {
        let t = r.stats();
        out.push(format!("last picture: {} draw calls, {} instances, {} triangles, {} lights, {} shadow maps, on {}", t.draw_calls, t.instances, t.triangles, t.lights, t.shadow_maps, r.adapter()));
        let heavy = r.heavy();
        let all: u64 = heavy.iter().map(|h| h.triangles + h.shadow_triangles).sum();
        for h in heavy.iter().take(5).filter(|h| (h.triangles + h.shadow_triangles) * 20 > all && all > 200_000) {
            out.push(format!("  {}% of its triangles: {}, {} times {} triangles", (h.triangles + h.shadow_triangles) * 100 / all.max(1), g.world.path_of(h.node), h.copies, h.whole));
        }
    }
    let mut types: BTreeMap<&str, usize> = BTreeMap::new();
    for id in g.world.subtree(g.world.root) {
        *types.entry(g.world.node(id).node_type().name()).or_default() += 1;
    }
    let mut types: Vec<_> = types.into_iter().collect();
    types.sort_by_key(|t| std::cmp::Reverse(t.1));
    out.push(format!("{}: {}", show::plural(g.world.node_count(), "node"), types.iter().take(10).map(|(t, n)| format!("{n} {t}")).collect::<Vec<_>>().join(", ")));
    if cfg!(debug_assertions) {
        out.push("This is a debug build of the engine; released games are several times faster.".into());
    }
    Ok(out.join("\n").into())
}

fn sound(s: &mut Session, a: &Args) -> Result<Reply, String> {
    if let Some(what) = a.get("analyze") {
        let mut r = Reply::default();
        let (channels, rate) = match what.as_str() {
            Some(f) if !f.trim_start().starts_with('{') => mote_audio::analyze::render_file(&s.game.world, f)?,
            Some(t) => mote_audio::analyze::render_map(&Value::from_json(&serde_json::from_str(t).map_err(|e| format!("`analyze`: {e}"))?))?,
            None => mote_audio::analyze::render_map(&Value::from_json(what))?,
        };
        r.body = mote_audio::analyze::analyze(&channels, rate);
        if a.on("picture") {
            r.images.push(("spectrogram: time to the right, pitch upwards".into(), mote_audio::analyze::spectrogram_png(&channels, rate, 800)));
        }
        return Ok(r);
    }
    let n = a.count("ticks", 300) as u64;
    let start = s.game.world.tick.saturating_sub(n);
    let j = s.game.audio(|_, a| a.describe_recent(n));
    let t = |v: &serde_json::Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    let mut out = format!("the last {} ticks", s.game.world.tick.saturating_sub(start));
    let ev: Vec<String> = j["events"].as_array().into_iter().flatten().map(|e| format!("{} {} {} on {}{}{}", e["tick"], t(&e["event"]), t(&e["sound"]), t(&e["bus"]), e["node"].as_str().map(|n| format!(" by {}", show::short(&s.game.world, n))).unwrap_or_default(), e["note"].as_str().map(|n| format!(" ({n})")).unwrap_or_default())).collect();
    out += &section("events", &if ev.is_empty() { "none".into() } else { show::lines(ev, 40, "ask for fewer `ticks`") });
    let playing: Vec<String> = j["playing"].as_array().into_iter().flatten().map(|v| {
        let flags: Vec<&str> = ["looping", "paused", "fading_out"].into_iter().filter(|k| v[*k] == true).collect();
        format!("{} on {}: {} of {} s, {} dB, balance {} {}", t(&v["sound"]), t(&v["bus"]), v["position"], v["length"], v["loudness_db"], v["balance"], flags.join(" "))
    }).collect();
    if !playing.is_empty() {
        out += &section("playing", &playing.join("\n"));
    }
    let buses: Vec<String> = j["buses"].as_object().into_iter().flatten().map(|(k, b)| format!("{k}: {}", b.as_object().into_iter().flatten().map(|(k, v)| format!("{k} {}", t(v))).collect::<Vec<_>>().join(", "))).collect();
    out += &section("buses", &buses.join("\n"));
    if let Some(o) = j.get("output") {
        out += &format!("\noutput: peak {} dB before the limiter, which takes away {} dB", o["peak_before_limiter_db"], o["limiter_db"]);
    }
    let warn: Vec<String> = j["warnings"].as_array().into_iter().flatten().map(t).collect();
    if !warn.is_empty() {
        out += &section("warnings", &warn.join("\n"));
    }
    Ok(out.into())
}

/// What can be done with one thing, as it is now: each line with the command that does it.
fn can(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let id = resolve(&s.game.world, a.text("node"))?;
    let w = &s.game.world;
    let (n, name) = (w.node(id), show::name(w, id));
    let ty = n.node_type();
    let script = n.str(nodes::Node::script);
    // A script and the scripts it is built on.
    let classes = w.host().map(|h| h.classes()).unwrap_or_default();
    let mut chain = vec![];
    let mut at = script;
    while let Some(c) = classes.iter().find(|c| c.name == at).filter(|_| chain.len() < 8) {
        chain.push(c);
        at = &c.base;
    }
    let script_line = if script.is_empty() { String::new() } else { format!(", script {script}") };
    let mut out = format!("{name}  ({}{script_line})", ty.name());

    // A large script has hundreds: words narrow them, and a limit keeps the answer readable.
    let filter = a.text("filter").to_lowercase();
    let mut own = vec![];
    for c in &chain {
        for m in c.methods.iter().filter(|m| format!("{} {}", m.name, m.doc).to_lowercase().contains(&filter)) {
            own.push(format!("{}{}{}", m.name, m.ty, if m.doc.is_empty() { String::new() } else { format!("  # {}", m.doc) }));
        }
    }
    let (max, found) = (a.count("max", 40), own.len());
    if found > max {
        own.truncate(max);
        own.push(format!("... {} more: `can {name} filter=<word>`", found - max));
    }
    let engine: Vec<String> = ty.methods.iter().filter(|m| m.name.contains(&filter)).map(|m| format!("{}{}", m.name, m.sig)).collect();
    if !filter.is_empty() && own.is_empty() && engine.is_empty() {
        out += &format!("\nCALL  no method has `{filter}`");
    }
    if !own.is_empty() || !engine.is_empty() {
        out += &format!("\nCALL  call {name} <method> '[arguments]'   in a test: call {name}.method(arguments)");
        if !own.is_empty() {
            out += &format!("\n  of its script:\n    {}", own.join("\n    "));
        }
        if !engine.is_empty() {
            out += &format!("\n  of the engine (`api {}.<method>` explains one):\n    {}", ty.name(), engine.join("  "));
        }
    }

    let exports: Vec<String> = chain.iter().flat_map(|c| &c.exports).map(|e| format!("{} = {}", e.name, w.get(id, &e.name).map_or_else(|| "?".to_string(), |v| show::value(w, &v)))).collect();
    if !exports.is_empty() {
        out += &format!("\nTUNE  set {name}.<name>=<value> (save=true writes the scene file)\n    {}", exports.join("\n    "));
    }
    out += &format!("\n  every other property: inspect {name} all=true");

    let mut signals: Vec<(String, String)> = chain.iter().flat_map(|c| &c.signals).map(|m| (m.name.clone(), m.ty.clone())).collect();
    signals.extend(ty.signals.iter().map(|m| (m.name.to_string(), m.args.to_string())));
    if !signals.is_empty() {
        out += &format!("\nSIGNALS  emit {name} <signal> '[arguments]'");
        for (signal, args) in &signals {
            let hears: Vec<String> = n.connections.iter().filter(|c| *c.signal == **signal).map(|c| format!("{}.{}", show::name(w, c.target), c.method)).collect();
            let hears = if hears.is_empty() { String::new() } else { format!("  -> {}", hears.join(", ")) };
            let args = if args.starts_with('(') { args.clone() } else { format!("({args})") };
            out += &format!("\n    {signal}{args}{hears}");
        }
    }

    let input: Vec<String> = w.settings.input.iter().map(|(action, keys)| format!("{action} ({})", keys.first().map_or("", String::as_str))).collect();
    if !input.is_empty() {
        out += &format!("\nPLAYER INPUT  step \"<action> <ticks>\"\n    {}", input.join(", "));
    }
    Ok(out.into())
}

/// Most lines of nodes that say the same, before the rest is counted.
const SAME: usize = 3;

/// A scripted node or a body, as the game has it now.
struct Now {
    name: String,
    class: String,
    at: Option<Value>,
    speed: Option<Value>,
    floor: Option<bool>,
    hidden: bool,
    fields: Vec<(String, Value)>,
    /// What the script says of itself with `GetStateForAgents`.
    says: Option<String>,
}

/// Method with which a script says in its own words what matters of it.
const SAYS: &str = "GetStateForAgents";

/// A value, or of a long list or table only how much is in it: `inspect` has the whole.
fn in_short(w: &World, v: &Value) -> String {
    let shown = show::value(w, v);
    if shown.len() <= 60 {
        return shown;
    }
    match v.to_json() {
        serde_json::Value::Array(l) => format!("[{} items]", l.len()),
        serde_json::Value::Object(m) => format!("{{{} entries}}", m.len()),
        _ => show::cut(&shown, 60),
    }
}

/// Nothing, no, zero or empty: said last, when there is room.
fn empty(v: &Value) -> bool {
    matches!(v.to_json(), serde_json::Value::Null | serde_json::Value::Bool(false)) || matches!(v.to_json(), serde_json::Value::Number(n) if n.as_f64() == Some(0.0)) || matches!(v.to_json(), serde_json::Value::String(t) if t.is_empty()) || matches!(v.to_json(), serde_json::Value::Array(l) if l.iter().all(|x| x.as_f64() == Some(0.0))) || matches!(v.to_json(), serde_json::Value::Object(m) if m.is_empty())
}

fn state(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let under = match a.str("node") {
        Some(n) => resolve(&s.game.world, n)?,
        None => s.game.world.root,
    };
    let (all, json) = (a.on("all"), a.on("json"));
    let ui = crate::ui::lines(s, false);
    let mut floors = BTreeMap::new();
    let bodies: Vec<(NodeId, String)> = s.game.world.subtree(under).into_iter().filter(|id| s.game.world.node(*id).node_type().name().starts_with("CharacterBody")).map(|id| (id, s.game.world.path_of(id))).collect();
    for (id, path) in bodies {
        if let Ok(v) = Expr::parse(&format!("{path}.is_on_floor()")).and_then(|e| e.eval(&mut Cx::new(&mut s.game))) {
            floors.insert(id, v.as_bool());
        }
    }

    // Scripts that say themselves what matters are asked.
    let own: Vec<(NodeId, String)> = {
        let w = &s.game.world;
        let speaking: BTreeSet<String> = w.host().map(|h| h.classes()).unwrap_or_default().into_iter().filter(|c| c.methods.iter().any(|m| m.name == SAYS)).map(|c| c.name).collect();
        w.subtree(under).into_iter().filter(|id| w.node(*id).script_attached && speaking.contains(w.node(*id).str(nodes::Node::script))).map(|id| (id, w.path_of(id))).collect()
    };
    let mut said = BTreeMap::new();
    for (id, path) in own {
        let v = Expr::parse(&format!("{path}.{SAYS}()")).and_then(|e| e.eval(&mut Cx::new(&mut s.game)));
        said.insert(id, v.map_or_else(|e| format!("{SAYS} failed: {e}"), |v| v.as_str().to_string()));
    }

    let w = &s.game.world;
    let host = w.host();
    let classes = host.as_ref().map(|h| h.classes()).unwrap_or_default();
    let mut nodes = vec![];
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    for id in w.subtree(under) {
        let n = w.node(id);
        for g in n.v(nodes::Node::groups).as_list() {
            *groups.entry(g.as_str().to_string()).or_default() += 1;
        }
        let kind = n.node_type().name();
        let body = kind.starts_with("CharacterBody") || kind.starts_with("RigidBody");
        if !n.script_attached && !body {
            continue;
        }
        let class = n.str(nodes::Node::script).to_string();
        let mut fields: Vec<(String, Value)> = match &host {
            Some(h) if n.script_attached => h.state(w, id).into_iter().filter(|(k, v)| (all || !k.starts_with('_')) && *v != Value::Nil).collect(),
            _ => vec![],
        };
        // What the game changes by itself before what was set up in the scene.
        let exports: BTreeSet<String> = classes.iter().find(|c| c.name == class).map(|c| c.exports.iter().map(|e| e.name.replace('_', "").to_lowercase()).collect()).unwrap_or_default();
        fields.sort_by_key(|(k, v)| (empty(v), exports.contains(&k.replace('_', "").to_lowercase())));
        let velocity = if kind.starts_with("RigidBody") { "linear_velocity" } else { "velocity" };
        nodes.push(Now {
            name: show::name(w, id),
            class: if class.is_empty() { kind.to_string() } else { class },
            at: screen::place(w, id),
            speed: body.then(|| w.get(id, velocity)).flatten(),
            floor: floors.get(&id).copied(),
            hidden: !w.visible_in_tree(id),
            fields,
            says: said.remove(&id),
        });
    }
    let pressed: Vec<&str> = w.input.active_actions().map(|(a, _)| a).collect();
    let ui: Vec<String> = ui.into_iter().map(|u| u.0).collect();

    if json {
        let list: Vec<serde_json::Value> = nodes.iter().map(|n| {
            let fields: serde_json::Map<String, serde_json::Value> = n.fields.iter().map(|(k, v)| (k.clone(), v.to_json())).collect();
            serde_json::json!({"node": n.name, "class": n.class, "position": n.at.as_ref().map(Value::to_json), "velocity": n.speed.as_ref().map(Value::to_json), "on_floor": n.floor, "hidden": n.hidden, "fields": fields, "says": n.says})
        }).collect();
        let saved: serde_json::Map<String, serde_json::Value> = w.user.data.iter().map(|(k, v)| (k.to_string(), v.to_json())).collect();
        return Ok(serde_json::json!({"tick": w.tick, "scene": &*w.current_scene, "paused": w.paused, "pressed": pressed, "nodes": list, "groups": groups, "user_data": saved, "ui": ui}).to_string().into());
    }

    let max = a.count("max", 60);
    let mut out = format!("tick {} ({} s) | {}{}", w.tick, show::num(w.time), w.current_scene, if w.paused { " | paused by the game" } else { "" });
    if !pressed.is_empty() {
        out += &format!(" | pressed: {}", pressed.join(" "));
    }
    // Nodes of one class that say the same, apart from where they are, are counted after a few.
    let says = |n: &Now| format!("{} {} {:?} {:?}", n.class, n.hidden, n.fields, n.says);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let total: BTreeMap<String, usize> = nodes.iter().fold(BTreeMap::new(), |mut m, n| {
        *m.entry(says(n)).or_default() += 1;
        m
    });
    // A game with few scripts has room to say more about each.
    let room = if nodes.len() <= 3 { 1200 } else { 240 };
    let mut lines = vec![];
    for n in &nodes {
        let key = says(n);
        let count = seen.entry(key.clone()).or_default();
        *count += 1;
        if total[&key] > SAME + 1 && *count > SAME {
            if *count == total[&key] {
                lines.push(format!("... {} more {} say the same as {}: `find script={}`", *count - SAME, n.class, n.name, n.class));
            }
            continue;
        }
        let mut t = if n.name == n.class { n.name.clone() } else { format!("{} ({})", n.name, n.class) };
        if let Some(p) = &n.at {
            t += &format!(" at {}", show::value(w, p));
        }
        if let Some(v) = n.speed.as_ref().map(|v| show::value(w, v)).filter(|v| v != "[0, 0]" && v != "[0, 0, 0]") {
            t += &format!(" moving {v}");
        }
        if n.floor == Some(false) {
            t += " in the air";
        }
        if n.hidden {
            t += " hidden";
        }
        let mut fields = String::new();
        for (i, (k, v)) in n.fields.iter().enumerate() {
            // A script that speaks for itself needs none of its fields here.
            if n.says.is_some() {
                break;
            }
            if fields.len() > room {
                fields += &format!(", +{} more (`inspect {}`)", n.fields.len() - i, n.name);
                break;
            }
            fields += &format!("{}{k}={}", if i == 0 { "" } else { ", " }, in_short(w, v));
        }
        if !fields.is_empty() {
            t += &format!(" | {fields}");
        }
        lines.push(t);
        lines.extend(n.says.iter().flat_map(|t| t.lines().map(|l| format!("  {l}"))));
    }
    if !lines.is_empty() {
        out += &section("scripts and bodies", &show::lines(lines, max, "`node` narrows it, or raise `max`"));
    }
    if !groups.is_empty() {
        out += &format!("\ngroups: {}", groups.iter().map(|(g, n)| format!("{g} {n}")).collect::<Vec<_>>().join(", "));
    }
    if !w.user.data.is_empty() {
        out += &format!("\nuser_data: {}", w.user.data.iter().map(|(k, v)| format!("{k}={}", show::value(w, v))).collect::<Vec<_>>().join(", "));
    }
    if !ui.is_empty() {
        out += &section("on screen", &show::lines(ui, 30, "`ui_tree` has all"));
    }
    Ok(out.into())
}

pub static COMMANDS: &[Command] = &[
    Command { name: "status", tool: "status", params: &[], doc: "", example: "{}", run: status },
    Command {
        name: "tree",
        tool: "tree",
        params: &[
            p("node", "string", "Start here instead of at the root."),
            p("depth", "int", "Levels below the start."),
            p("filter", "string", "Only nodes whose name, type, script or group contains this, with their parents. A type includes its descendants."),
            p("all", "bool", "Do not fold long rows of similar nodes."),
            p("max", "int", "Most lines; default 100."),
        ],
        doc: "One line per node: name, type, script, groups, instanced scene, properties that are not default.",
        example: r#"{"node": "Player", "depth": 2}"#,
        run: tree,
    },
    Command {
        name: "inspect",
        tool: "inspect",
        params: &[p("node", "string!", "Node: `Player/Sprite`, a unique name, or `/root/...`."), p("all", "bool", "Also properties that have their default value."), p("docs", "bool", "Explain each property.")],
        doc: "",
        example: r#"{"node": "Player"}"#,
        run: inspect,
    },
    Command {
        name: "state",
        tool: "query",
        params: &[
            p("node", "string", "Only this node and what is below it."),
            p("all", "bool", "Also private script fields, which start with `_`."),
            p("json", "bool", "Everything as JSON, nothing counted or cut."),
            p("max", "int", "Most lines of nodes; default 60."),
        ],
        doc: "What the game is now, in words: every scripted node and body with where it is and its script's fields (those that hold something first), groups, user data and the text on screen. A script with a method `string GetStateForAgents()` says there in its own words what matters, instead of its fields. Ask this before taking a picture; pictures are for how it looks.",
        example: r#"{}"#,
        run: state,
    },
    Command {
        name: "can",
        tool: "query",
        params: &[p("node", "string!", "Node: `Player`, a path, or `/root/...`."), p("filter", "string", "Only methods whose name or description has this."), p("max", "int", "Most script methods; default 40.")],
        doc: "What can be done with a node now: the methods to call (its script's first), the values to tune, the signals to emit and who hears them, and the player's input actions.",
        example: r#"{"node": "Player"}"#,
        run: can,
    },
    Command {
        name: "eval",
        tool: "query",
        params: &[p("exprs", "strings!", "One expression or a list of them."), p("json", "bool", "Whole values as JSON, however long.")],
        doc: "Values of expressions. `api topic=expressions` explains the language.",
        example: r#"{"exprs": ["Player.velocity", "count(\"enemies\", health < 3)", "distance(Player, Boss)"]}"#,
        run: eval,
    },
    Command {
        name: "find",
        tool: "query",
        params: &[
            p("name", "string", "Part of the name, or a pattern with `*`."),
            p("type", "string", "Node type, with its descendants."),
            p("group", "string", "Group."),
            p("script", "string", "Script class."),
            p("where", "string", "Expression over each node's own properties: `health < 3 && distance(self, Player) < 200`."),
            p("near", "string", "Sort by distance from this node or position: `Player` or `[100, 200]`."),
            p("under", "string", "Only below this node."),
            p("show", "strings", "Properties or expressions to show for each."),
            p("max", "int", "Most lines; default 40."),
        ],
        doc: "Nodes that match all the given conditions.",
        example: r#"{"group": "enemies", "near": "Player", "show": ["health", "position"]}"#,
        run: find,
    },
    Command {
        name: "log",
        tool: "log",
        params: &[p("level", "string", "At least debug, info, warning or error."), p("filter", "string", "Text in message, source or node."), p("since", "int", "From this tick; negative counts back."), p("max", "int", "Most entries, the newest; default 50.")],
        doc: "Messages of scripts and engine.",
        example: r#"{"level": "warning"}"#,
        run: log,
    },
    Command {
        name: "events",
        tool: "log",
        params: &[p("filter", "string", "Such as `spawn`, `Player` or `body_entered`."), p("since", "int", "From this tick; negative counts back."), p("max", "int", "Most lines; default 60.")],
        doc: "Signals, spawns, frees and scene changes, equal ones counted.",
        example: r#"{"filter": "died", "since": -600}"#,
        run: events,
    },
    Command {
        name: "sound",
        tool: "log",
        params: &[p("ticks", "int", "How far to look back; default 300."), p("analyze", "json", "Instead: a sound file, or a synth sound as an object. Loudness, pitch, length, clipping."), p("picture", "bool", "With `analyze`: a spectrogram.")],
        doc: "What could be heard: sounds, buses, levels and mistakes such as silent buses or clipping.",
        example: r#"{"ticks": 120}"#,
        run: sound,
    },
    Command { name: "perf", tool: "log", params: &[p("reset", "bool", "Forget the times so far: reset, play, then ask again."), p("gpu", "bool", "Also draw 20 pictures of this moment and wait for the graphics device.")], doc: "Time per tick and picture, draw calls, lights, node counts.", example: "{}", run: perf },
];
