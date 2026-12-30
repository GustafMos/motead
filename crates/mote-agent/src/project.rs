//! A project at a glance, and models.

use crate::commands::{p, Args, Command};
use crate::{show, Reply, Session};
use mote_core::scene::{compact, SceneDoc};
use mote_core::World;
use std::collections::BTreeMap;

/// Properties of nodes that the map shows.
const TELLING: [&str; 3] = ["script", "groups", "document"];

fn map(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let w = &s.game.world;
    if !a.text("files").is_empty() {
        return script_files(w, a.text("files"), a.count("max", 100));
    }
    let files = w.assets.list();
    let text = |f: &str| w.assets.read(f).and_then(|b| String::from_utf8(b.to_vec()).ok()).unwrap_or_default();
    let st = &w.settings;
    let full = a.on("full");
    let mut out = format!("{} {}: main scene {}, {}x{} {}, {} ticks per second, seed {}", st.name, st.version, st.main_scene, st.window.width, st.window.height, st.window.stretch, st.tick_rate, st.seed);
    if !st.description.is_empty() {
        out += &format!("\n{}", st.description.trim());
    }
    let mut section = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out += &format!("\n\n{title}\n  {}", lines.join("\n").replace('\n', "\n  "));
        }
    };
    section("INPUT", st.input.iter().map(|(k, v)| format!("{k}: {}", v.join(" "))).collect());
    section("PHYSICS LAYERS", if st.physics.layers.is_empty() { vec![] } else { vec![st.physics.layers.iter().enumerate().map(|(i, l)| format!("{}={l}", i + 1)).collect::<Vec<_>>().join(" ")] });
    section("AUTOLOAD", st.autoload.iter().map(|(k, v)| format!("{k}: {v}")).collect());

    let scenes: BTreeMap<&String, Option<SceneDoc>> = files.iter().filter(|f| f.ends_with(".scene")).map(|f| (f, SceneDoc::parse(&text(f)).ok())).collect();
    let mut users: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut lines = vec![];
    for (f, d) in &scenes {
        let Some(d) = d else {
            lines.push(format!("{f}  does not parse; op=check tells why"));
            continue;
        };
        let used: Vec<&str> = scenes.iter().filter(|(g, x)| *g != f && x.as_ref().is_some_and(|x| x.nodes.iter().any(|n| n.kind == **f || n.props.iter().any(|p| p.value.as_str() == Some(f))))).map(|(g, _)| g.as_str()).collect();
        lines.push(format!("{f}{}", if used.is_empty() { String::new() } else { format!("  <- {}", used.join(", ")) }));
        for n in &d.nodes {
            for p in n.props.iter().filter(|p| p.key == "script" || p.key.ends_with(".script")) {
                users.entry(p.value.as_str().unwrap_or("").into()).or_default().push(format!("{}:{}", f.rsplit('/').next().unwrap().trim_end_matches(".scene"), n.name));
            }
        }
        // Nodes that say how the game works, and those above them. Shapes, meshes and the like are only counted.
        let mut show = vec![full; d.nodes.len()];
        for (i, n) in d.nodes.iter().enumerate() {
            if n.kind.ends_with(".scene") || !n.connections.is_empty() || n.props.iter().any(|p| TELLING.contains(&p.key.as_str())) {
                let mut up = Some(i);
                while let Some(u) = up {
                    show[u] = true;
                    up = d.nodes[u].parent;
                }
            }
        }
        if let Some(root) = show.first_mut() {
            *root = true;
        }
        let mut rows: BTreeMap<(Option<usize>, String), usize> = BTreeMap::new();
        for (i, n) in d.nodes.iter().enumerate() {
            let get = |k: &str| n.props.iter().find(|p| p.key == k).map(|p| compact(&p.value));
            // Rows of the same thing are counted, not listed; what is below a hidden node is hidden too.
            if show[i] && !full {
                let c = rows.entry((n.parent, format!("{} {}", n.kind, get("script").unwrap_or_default()))).or_default();
                *c += 1;
                show[i] = *c <= 3 && n.parent.is_none_or(|p| show[p]);
            }
            if !show[i] {
                continue;
            }
            let mut l = format!("{}{} ({})", "  ".repeat(n.depth + 1), n.name, n.kind);
            for k in TELLING {
                if let Some(v) = get(k) {
                    l += &format!(" {k}={}", v.replace('"', ""));
                }
            }
            for c in &n.connections {
                l += &format!("  {} -> {}.{}", c.signal, if c.target.is_empty() { "self" } else { &c.target }, c.method);
            }
            lines.push(l);
        }
        let hidden = show.iter().filter(|s| !**s).count();
        if hidden > 0 {
            lines.push(format!("  +{}", show::plural(hidden, "more node")));
        }
    }
    let scene_lines = lines;

    let classes = w.host().map(|h| h.classes()).unwrap_or_default();
    let code: Vec<(String, String)> = files.iter().filter(|f| f.ends_with(".cs")).map(|f| (f.clone(), text(f))).collect();
    let mut lines = vec![];
    // Files of classes that are written in several of them.
    let mut parts: Vec<(String, Vec<&str>)> = vec![];
    for c in &classes {
        let own: Vec<&str> = code.iter().filter(|(_, t)| declares_part(t, &c.name)).map(|(f, _)| f.as_str()).collect();
        // Of a class in several files, the one with its name speaks for it.
        let named = format!("scripts/{}.cs", c.name);
        let main = if own.len() > 1 { own.iter().find(|f| **f == named).copied() } else { None };
        let file = main.unwrap_or(&c.file);
        let mut l = format!("{} : {}", c.name, c.base);
        if file != named {
            l += &format!("  {file}");
        }
        let on = users.get(&c.name).cloned().unwrap_or_default();
        l += &if on.is_empty() { "  (on no node of a scene)".to_string() } else { format!("  on {}{}", on.iter().take(4).cloned().collect::<Vec<_>>().join(", "), if on.len() > 4 { format!(" +{}", on.len() - 4) } else { String::new() }) };
        let doc = if own.len() > 1 { main.map(|m| about(&text(m))).unwrap_or_default() } else { c.doc.lines().next().unwrap_or("").to_string() };
        if !doc.is_empty() {
            l += &format!("\n    {}", show::cut(&doc, 160));
        }
        if !c.exports.is_empty() {
            l += &format!("\n    exports {}", c.exports.iter().map(|e| format!("{}={}", e.name, e.default.as_f64().map_or_else(|| compact(&e.default), show::num))).collect::<Vec<_>>().join(" "));
        }
        if !c.signals.is_empty() {
            l += &format!("\n    signals {}", c.signals.iter().map(|m| format!("{}{}", m.name, m.ty)).collect::<Vec<_>>().join(" "));
        }
        let names = |t: &str| t.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == c.name);
        let refs: Vec<&str> = code.iter().filter(|(f, t)| *f != c.file && !own.contains(&f.as_str()) && names(t)).map(|(f, _)| stem(f)).collect();
        if !refs.is_empty() {
            l += &format!("\n    used by {}", some(&refs, 12));
        }
        if own.len() > 1 {
            l += &format!("\n    written in {} files, listed under SCRIPT FILES", own.len());
            parts.push((c.name.clone(), own));
        }
        lines.push(l);
    }
    let in_parts: std::collections::BTreeSet<&str> = parts.iter().flat_map(|p| p.1.iter().copied()).collect();
    let known: Vec<&str> = classes.iter().map(|c| c.file.as_str()).chain(in_parts.iter().copied()).collect();
    let rest: Vec<&(String, String)> = code.iter().filter(|(f, _)| !known.contains(&f.as_str())).collect();
    let line = |f: &str, t: &str| format!("{f}  {} lines  {}", t.lines().count(), show::cut(&about(t), 90));
    lines.extend(rest.iter().take(SPELLED).map(|(f, t)| line(f, t)));
    let mut files_of = vec![];
    for (name, own) in &parts {
        files_of.push(format!("{name}, {} files:", own.len()));
        files_of.extend(wrap(own.iter().map(|f| stem(f))));
    }
    if rest.len() > SPELLED {
        lines.push(format!("+{} more files without a node class, listed under SCRIPT FILES", rest.len() - SPELLED));
        files_of.push("other classes:".into());
        files_of.extend(wrap(rest[SPELLED..].iter().map(|(f, _)| stem(f))));
    }
    if !files_of.is_empty() {
        files_of.push("What each says about itself: map files=<part of a name or of that line>".into());
    }
    section("SCRIPTS (scripts/Name.cs, if no other file is told)", lines);
    section("SCRIPT FILES", files_of);
    section("SCENES (what runs, listens or is an instance)", scene_lines);

    section("INTERFACE", files.iter().filter(|f| f.ends_with(".html") || f.ends_with(".css")).map(|f| {
        let t = text(f);
        let mut ids: Vec<&str> = vec![];
        for id in t.split("id=\"").skip(1).filter_map(|r| r.split('"').next()) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let vars: std::collections::BTreeSet<&str> = t.split("{{").skip(1).filter_map(|r| r.split("}}").next()).map(str::trim).filter(|v| v.chars().all(|c| c.is_alphanumeric() || "_.".contains(c))).collect();
        let mut l = f.clone();
        if !ids.is_empty() {
            l += &format!("  #{}", show::cut(&ids.join(" #"), 160));
        }
        if !vars.is_empty() {
            l += &format!("\n    data {}", show::cut(&vars.into_iter().collect::<Vec<_>>().join(", "), 160));
        }
        l
    }).filter(|l| !l.ends_with(".css")).collect());
    section("TESTS", files.iter().filter(|f| f.ends_with(".test")).map(|f| {
        let t = text(f);
        format!("{f}: {}", t.lines().filter_map(|l| l.trim().strip_prefix("test ")).map(|n| n.trim_matches('"')).collect::<Vec<_>>().join(", "))
    }).map(|l| show::cut(&l, 300)).collect());
    let mut other: BTreeMap<(String, String), Vec<&str>> = BTreeMap::new();
    for f in &files {
        let (dir, name) = f.rsplit_once('/').unwrap_or((".", f));
        let e = name.rsplit_once('.').map_or("", |n| n.1);
        if !["scene", "cs", "html", "css", "test", "toml", "csproj", "md"].contains(&e) {
            other.entry((dir.into(), e.into())).or_default().push(name);
        }
    }
    section("OTHER FILES", other.into_iter().map(|((d, e), n)| if n.len() > 12 && !full { format!("{d}/  {} .{e}, such as {}", n.len(), n[..4].join(" ")) } else { format!("{d}/  {}", n.join(" ")) }).collect());
    let lines: Vec<String> = out.lines().map(str::to_string).collect();
    Ok(show::lines(lines, a.count("max", 250), "raise `max`").into())
}

/// Most script files that the map spells out one by one.
const SPELLED: usize = 40;

/// One line for each script file whose path or first comment has `part`.
fn script_files(w: &World, part: &str, max: usize) -> Result<Reply, String> {
    let part_low = part.to_lowercase();
    let lines: Vec<String> = w.assets.list().iter().filter(|f| f.ends_with(".cs")).filter_map(|f| {
        let t = String::from_utf8(w.assets.read(f)?.to_vec()).ok()?;
        let l = format!("{f}  {} lines  {}", t.lines().count(), show::cut(&about(&t), 120));
        l.to_lowercase().contains(&part_low).then_some(l)
    }).collect();
    if lines.is_empty() {
        return Err(format!("no script has `{part}` in its path or first comment; `search {part}` looks inside"));
    }
    Ok(show::lines(lines, max, "say more of the name, or raise `max`").into())
}

/// What a script says about itself: its first comment, as one sentence.
fn about(t: &str) -> String {
    let mut out = String::new();
    for l in t.lines().map(str::trim) {
        let Some(c) = l.strip_prefix("//") else {
            if out.is_empty() {
                continue;
            }
            break;
        };
        let c = c.trim_start_matches('/').replace("<summary>", "").replace("</summary>", "");
        let c = c.trim();
        if !c.is_empty() {
            out += if out.is_empty() { "" } else { " " };
            out += c;
        }
        if let Some(end) = out.find(". ") {
            out.truncate(end + 1);
            break;
        }
        if l.ends_with("</summary>") {
            break;
        }
    }
    out
}

/// Whether this file holds a part of the class.
fn declares_part(t: &str, class: &str) -> bool {
    t.match_indices("partial class ").any(|(i, m)| t[i + m.len()..].split(|c: char| !c.is_alphanumeric() && c != '_').next() == Some(class))
}

fn stem(f: &str) -> &str {
    f.rsplit('/').next().unwrap().trim_end_matches(".cs")
}

fn some(names: &[&str], most: usize) -> String {
    if names.len() <= most {
        return names.join(", ");
    }
    format!("{} +{}", names[..most].join(", "), names.len() - most)
}

/// Names side by side, in lines of about 100 characters.
fn wrap<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in names {
        match out.last_mut().filter(|l| l.len() + n.len() < 100) {
            Some(l) => *l += &format!(" {n}"),
            None => out.push(format!("  {n}")),
        }
    }
    out
}

/// Line of a script that declares a field, given in any spelling.
pub fn declared(w: &World, file: &str, field: &str) -> Option<usize> {
    let plain = |t: &str| t.replace('_', "").to_lowercase();
    let text = String::from_utf8(w.assets.read(file)?.to_vec()).ok()?;
    let at = text.lines().position(|l| l.contains("[Export") && l.split(|c: char| !c.is_alphanumeric() && c != '_').any(|t| plain(t) == plain(field)))?;
    Some(at + 1)
}

/// The code of `Class.Method`.
fn code(files: &[(String, String)], class: &str, name: &str) -> Vec<String> {
    let mut out = vec![];
    for (f, t) in files {
        let lines: Vec<&str> = t.lines().collect();
        let mut inside = "";
        for (i, l) in lines.iter().enumerate() {
            let Some(m) = method(l.trim()) else { continue };
            if l.contains("class ") {
                inside = m;
            } else if m.eq_ignore_ascii_case(name) && inside.eq_ignore_ascii_case(class) {
                let indent = |l: &str| l.len() - l.trim_start().len();
                let same = |l: &str| !l.trim().is_empty() && indent(l) <= indent(lines[i]);
                // To the closing brace, or to whatever comes after a method of one line.
                let next = lines[i + 1..].iter().position(|x| same(x)).map_or(lines.len(), |n| i + 1 + n);
                let braces = lines.get(next).is_some_and(|l| l.trim() == "{");
                let end = if braces { lines[next + 1..].iter().position(|x| same(x)).map_or(lines.len(), |n| next + 2 + n) } else { next };
                let from = lines[..i].iter().rposition(|l| !l.trim().starts_with("///")).map_or(0, |n| n + 1);
                out.push(f.clone());
                out.extend((from..end).filter(|n| !lines[*n].trim().is_empty()).map(|n| format!("  {}: {}", n + 1, lines[n].get(indent(lines[i])..).unwrap_or(""))));
            }
        }
    }
    out
}

/// Lines of the project's text files with all the words, each with where it is: the class and
/// method, or the node.
fn search(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let w = &s.game.world;
    let mut words: Vec<String> = a.text("words").split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return Err("`words` is empty".into());
    }
    let only = a.text("file");
    // Code and scenes answer most questions.
    let rank = |f: &str| ["cs", "scene", "toml", "html", "css", "json", "wgsl", "test"].iter().position(|e| f.rsplit('.').next() == Some(e));
    let mut list: Vec<String> = w.assets.list().into_iter().filter(|f| rank(f).is_some() && f.contains(only)).collect();
    list.sort_by_key(|f| rank(f));
    let read = |list: Vec<String>| -> Vec<(String, String)> { list.into_iter().filter_map(|f| Some((f.clone(), String::from_utf8(w.assets.read(&f)?.to_vec()).ok()?))).collect() };
    let mut files = read(list);
    // `search jump speed`: a second word without a path lands in `file`. If that finds nothing, it was a word.
    if !only.is_empty() && !only.contains(['/', '.']) && lines(&files, &words, false).is_empty() {
        words.push(only.to_string());
        let mut all: Vec<String> = w.assets.list().into_iter().filter(|f| rank(f).is_some()).collect();
        all.sort_by_key(|f| rank(f));
        files = read(all);
    }
    let max = a.count("max", 60);
    if let [one] = &words[..] {
        if let Some((class, name)) = one.trim_end_matches("()").split_once('.') {
            let found = code(&files, class, name);
            if !found.is_empty() {
                return Ok(show::lines(found, max.max(120), "raise `max`").into());
            }
        }
    }
    // At the beginnings of words if there are such places, else anywhere.
    let mut out = lines(&files, &words, true);
    if out.is_empty() {
        out = lines(&files, &words, false);
    }
    // Nowhere all of them: the lines with most of them.
    if out.is_empty() && words.len() > 1 {
        for n in (1..words.len()).rev() {
            let some: Vec<Vec<String>> = subsets(&words, n);
            let mut found: Vec<(usize, Vec<String>)> = some.into_iter().map(|w| lines(&files, &w, true)).zip(0..).map(|(l, i)| (i, l)).filter(|(_, l)| !l.is_empty()).collect();
            if found.is_empty() {
                continue;
            }
            let sets = subsets(&words, n);
            let share = (max / found.len()).max(5);
            out.push(format!("no line has all of {}; lines with {n} of them:", words.join(" ")));
            for (i, l) in found.drain(..) {
                out.push(format!("WITH {}", sets[i].join(" ")));
                out.extend(show::lines(l, share, "search these words alone").lines().map(str::to_string));
            }
            break;
        }
    }
    if out.is_empty() {
        return Err(format!("no line of the project has {}{}", words.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(" and "), if words.len() > 1 { "; try one of them" } else { "" }));
    }
    Ok(show::lines(out, max, "use more words, or `file=scripts/`").into())
}

/// All choices of `n` of the words, at most 6.
fn subsets(words: &[String], n: usize) -> Vec<Vec<String>> {
    let words = &words[..words.len().min(8)];
    let mut out = vec![];
    for bits in 0u32..1 << words.len() {
        if bits.count_ones() as usize == n {
            out.push(words.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|x| x.1.clone()).collect());
        }
    }
    out.truncate(6);
    out
}

/// Where a word begins in a line: also `Speed` in `JumpSpeed` and `speed` in `jump_speed`.
fn find(line: &str, word: &str, begin: bool) -> Option<usize> {
    let low = line.to_ascii_lowercase();
    low.match_indices(&word.to_ascii_lowercase()).map(|m| m.0).find(|at| {
        let before = line[..*at].chars().next_back();
        !begin || before.is_none_or(|c| !c.is_alphanumeric()) || line[*at..].starts_with(char::is_uppercase) && before.is_some_and(|c| !c.is_uppercase())
    })
}

fn lines(files: &[(String, String)], words: &[String], begin: bool) -> Vec<String> {
    let mut out = vec![];
    for (f, t) in files {
        let (cs, scene) = (f.ends_with(".cs"), f.ends_with(".scene"));
        let mut place: Vec<(usize, &str)> = vec![];
        let mut last = String::new();
        let mut any = false;
        for (i, l) in t.lines().enumerate() {
            let line = l.trim();
            let indent = l.len() - l.trim_start().len();
            let head = if cs { method(line) } else if scene && line.starts_with('[') { line.split_once("] ").map(|x| x.1.trim()) } else { None };
            // Code as far left as a method comes after it.
            if (cs || scene) && !line.is_empty() && (head.is_some() || cs && !line.starts_with('{')) {
                place.retain(|p| p.0 < indent);
            }
            place.extend(head.map(|h| (indent, h)));
            if !words.iter().all(|w| find(line, w, begin).is_some()) {
                continue;
            }
            // Data files may be one long line; show the part around the word.
            let at = find(line, &words[0], begin).unwrap_or(0);
            let cut = if line.len() > 200 && at > 80 { format!("...{}", show::cut(&line[line.floor_char_boundary(at - 60)..], 160)) } else { show::cut(line, 200) };
            if !std::mem::replace(&mut any, true) {
                out.push(f.clone());
            }
            let here = place.iter().map(|p| p.1).collect::<Vec<_>>().join(if cs { "." } else { "/" });
            if here != last && !here.is_empty() && head.is_none() {
                out.push(format!("  in {here}"));
            }
            last = here;
            out.push(format!("  {}: {cut}", i + 1));
        }
    }
    out
}

/// The name that a line of C# declares: a class or a method.
fn method(l: &str) -> Option<&str> {
    let name = |t: &'static str| l.split_once(t).filter(|(a, _)| a.is_empty() || a.ends_with(' ')).map(|x| x.1.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap());
    if let Some(c) = name("class ").filter(|_| !l.starts_with("//")) {
        return Some(c);
    }
    let (head, _) = l.split_once('(')?;
    let words: Vec<&str> = head.split(' ').collect();
    let plain = words.iter().all(|w| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || "_<>[],?.".contains(c)));
    (words.len() > 1 && plain && !l.ends_with(';') || l.contains(") =>") && words.len() > 1 && plain).then_some(())?;
    (!matches!(words[0], "return" | "if" | "else" | "new" | "await" | "foreach" | "for" | "while" | "switch" | "using" | "case" | "var" | "yield" | "throw")).then(|| *words.last().unwrap())
}

fn model(s: &mut Session, a: &Args) -> Result<Reply, String> {
    if !a.text("save").is_empty() {
        #[cfg(target_arch = "wasm32")]
        return Err("a page has no project to save into".into());
        #[cfg(not(target_arch = "wasm32"))]
        return crate::link::save_model(s, a.text("file"), &a.list("moves"), a.text("save")).map(Into::into);
    }
    let m = mote_model::load(&s.game.world.assets, a.text("file"))?;
    let d = m.describe();
    let mut out = vec![];
    for (k, v) in d.as_object().into_iter().flatten() {
        match v.as_array().filter(|l| l.first().is_some_and(|x| x.is_object())) {
            Some(l) => {
                out.push(format!("{k}: {}", l.len()));
                out.extend(l.iter().take(60).map(|x| format!("  {}", x.as_object().unwrap().iter().map(|(k, v)| format!("{k} {}", compact(v))).collect::<Vec<_>>().join(", "))));
                if l.len() > 60 {
                    out.push(format!("  ... {} more", l.len() - 60));
                }
            }
            None => out.push(format!("{k}: {}", compact(v))),
        }
    }
    Ok(out.join("\n").into())
}

pub static COMMANDS: &[Command] = &[
    Command {
        name: "map",
        tool: "project",
        params: &[p("full", "bool", "List all nodes and files instead of counting the plain ones."), p("files", "string", "Instead: one line per script file whose path or first comment has this, with its length and that comment."), p("max", "int", "Most lines; default 250, with `files` 100.")],
        doc: "The project on one page: settings, input, scripts with what they do, exports, signals and who uses them, the nodes that matter in each scene, interface, tests, other files. Read it first in a project you do not know.",
        example: "{}",
        run: map,
    },
    Command {
        name: "search",
        tool: "project",
        params: &[p("words", "string!", "Words of the line, best all of them: if no line has all, those with most are listed. Upper and lower case do not matter. `Player.Jump` alone shows the code of that method."), p("file", "string", "Only files whose path has this, such as `scripts/` or `Player`."), p("max", "int", "Most lines; default 60.")],
        doc: "Where something is written: lines of scripts, scenes, settings, interface, data and tests with their class and method or node.",
        example: r#"{"words": "jump"}"#,
        run: search,
    },
    Command {
        name: "model",
        tool: "project",
        params: &[
            p("file", "string!", "A .glb or .gltf file."),
            p("save", "string", "Write it for other programs: a `.glb` with everything in it, or `.rsmps.json` for that and a graph of RSMPS that shows it."),
            p("moves", "strings", "With `save`: moves from packs that it gets as its first animations."),
        ],
        doc: "What a 3D model contains: size, meshes, materials, animations, problems. With `save`, a rigged character for Blender, RSMPS and others.",
        example: r#"{"file": "models/hero.glb"}"#,
        run: model,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_are_told_from_calls() {
        for (l, m) in [("public override void _Ready()", "_Ready"), ("void Open() => _open = true;", "Open"), ("public partial class Door : Node3D", "Door"), ("Dictionary<string, int> Count(int a)", "Count")] {
            assert_eq!(method(l), Some(m), "{l}");
        }
        for l in ["if (open) Close();", "return Find(a)", "foreach (var a in b)", "Door.Open();", "var a = Find(b)", "x = y(z)"] {
            assert_eq!(method(l), None, "{l}");
        }
    }

    #[test]
    fn code_is_found_by_name_and_by_words() {
        let cs = "public class Door : Node\n{\n    [Export] public float JumpSpeed = 3;\n    /// Opens.\n    void Open()\n    {\n        if (a)\n            b();\n    }\n    int One() => 1;\n    static int splits = 2;\n}\n";
        let files = [("Door.cs".to_string(), cs.to_string())];
        assert_eq!(code(&files, "door", "open"), ["Door.cs", "  4: /// Opens.", "  5: void Open()", "  6: {", "  7:     if (a)", "  8:         b();", "  9: }"]);
        assert_eq!(code(&files, "Door", "One"), ["Door.cs", "  10: int One() => 1;"]);
        assert_eq!(lines(&files, &["speed".into()], true), ["Door.cs", "  in Door", "  3: [Export] public float JumpSpeed = 3;"]);
        assert!(lines(&files, &["plits".into()], true).is_empty());
        assert_eq!(lines(&files, &["b()".into()], true), ["Door.cs", "  in Door.Open", "  8: b();"]);
    }
}
