//! Changes to the running game, as sets that can be told in a few words, kept or taken back.

use mote_core::scene::{compact, SceneDoc};
use mote_runtime::{Applied, Edit};
use serde_json::{json, Value as Json};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Live,
    Kept,
    Undone,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Live => "live",
            State::Kept => "kept",
            State::Undone => "undone",
        }
    }
}

pub struct FileChange {
    pub file: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Everything that was changed for one message of the player.
pub struct ChangeSet {
    pub id: usize,
    pub t: f64,
    pub tick: u64,
    pub state: State,
    /// What the player had said.
    pub asked: String,
    pub files: Vec<FileChange>,
    pub edits: Vec<Applied>,
    /// The live edits that took it back.
    pub undoing: Vec<Edit>,
}

impl ChangeSet {
    pub fn new(id: usize, t: f64, tick: u64, asked: String) -> ChangeSet {
        ChangeSet { id, t, tick, state: State::Live, asked, files: vec![], edits: vec![], undoing: vec![] }
    }
    pub fn add_file(&mut self, file: &str, before: Option<String>, after: Option<String>) {
        match self.files.iter_mut().find(|f| f.file == file) {
            Some(f) => f.after = after,
            None => self.files.push(FileChange { file: file.into(), before, after }),
        }
    }
    pub fn add_edit(&mut self, a: Applied) {
        if let Edit::Set { node, prop, .. } = &a.edit {
            let same = |x: &Applied| matches!(&x.edit, Edit::Set { node: n, prop: p, .. } if n == node && p == prop);
            if let Some(old) = self.edits.iter_mut().find(|x| same(x)) {
                (old.edit, old.tick) = (a.edit, a.tick);
                return;
            }
        }
        self.edits.push(a);
    }

    /// One line per change. A value that was set live and saved to its scene is told once.
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.edits.iter().map(tell_edit).collect();
        for f in &self.files {
            for l in tell_file(&f.file, f.before.as_deref(), f.after.as_deref()) {
                // `Player speed = 330` in the file, after `Player speed 220 → 330` live.
                let same = |o: &String| *o == l || l.split_once(" = ").is_some_and(|(what, value)| o.starts_with(&format!("{what} ")) && o.ends_with(&format!(" → {value}")));
                if !out.iter().any(same) {
                    out.push(l);
                }
            }
        }
        out
    }
    /// Not when files are back to what they were.
    pub fn has_effect(&self) -> bool {
        !self.edits.is_empty() || self.files.iter().any(|f| f.before != f.after || f.before.is_none())
    }
    pub fn title(&self) -> String {
        short(&self.lines(), 3)
    }
    pub fn diff(&self) -> String {
        self.files.iter().filter(|f| f.before != f.after).filter_map(|f| Some(format!("{}\n{}", f.file, line_diff(f.before.as_deref()?, f.after.as_deref()?, 14)))).collect::<Vec<_>>().join("\n")
    }
    pub fn json(&self) -> Json {
        json!({"id": self.id, "tick": self.tick, "state": self.state.name(), "what": self.lines(), "files": self.files.iter().map(|f| &f.file).collect::<Vec<_>>()})
    }
}

pub fn short(lines: &[String], max: usize) -> String {
    let mut s = lines.iter().take(max).cloned().collect::<Vec<_>>().join(", ");
    if lines.len() > max {
        s += &format!(" and {} more", lines.len() - max);
    }
    s
}

/// `jump_power`, `_jumpPower` and `JumpPower` read as `Jump power`.
pub fn human(name: &str) -> String {
    let mut out = String::new();
    let mut last = ' ';
    for c in name.trim_matches(['_', '-']).chars() {
        if matches!(c, '_' | '-' | '.') {
            out.push(' ');
        } else {
            if c.is_uppercase() && (last.is_lowercase() || last.is_ascii_digit()) {
                out.push(' ');
            }
            out.extend(c.to_lowercase());
        }
        last = c;
    }
    let mut c = out.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn show(v: &Json) -> String {
    match v {
        Json::String(s) => cut(s, 40),
        Json::Number(n) => n.as_f64().map_or(n.to_string(), |f| crate::show::num(f)),
        Json::Array(a) if a.iter().all(Json::is_number) => a.iter().map(show).collect::<Vec<_>>().join(", "),
        v => cut(&compact(v), 40),
    }
}
pub fn cut(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max { s.into() } else { s.chars().take(max - 1).collect::<String>().trim_end().to_string() + "…" }
}
fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn tell_edit(a: &Applied) -> String {
    match &a.edit {
        Edit::Set { node, prop, value } => match &a.before {
            Some(b) => format!("{} {} {} → {}", last(node), human(prop).to_lowercase(), show(b), show(value)),
            None => format!("{} {} = {}", last(node), human(prop).to_lowercase(), show(value)),
        },
        Edit::Call { node, method, .. } => format!("{}: {}()", last(node), method),
        Edit::Global { func, .. } => format!("{func}()"),
        Edit::Emit { node, signal, .. } => format!("{}: signal {signal}", last(node)),
        Edit::Spawn { what, name, .. } => format!("new {}", if name.is_empty() { what } else { name }),
        Edit::Free { node } => format!("removed {}", last(node)),
        Edit::Reparent { node, parent } => format!("{} moved to {}", last(node), last(parent)),
        Edit::File { file, before, after, .. } => tell_file(file, before.as_deref(), after.as_deref()).join(", "),
        Edit::Saved { slot, info: Some(_) } => format!("game saved as {slot}"),
        Edit::Saved { slot, info: None } => format!("saved game {slot} deleted"),
        Edit::Scripts { .. } => "scripts replaced".into(),
    }
}

/// What a file change means, in the words of the player rather than of the file.
pub fn tell_file(file: &str, before: Option<&str>, after: Option<&str>) -> Vec<String> {
    let name = last(file);
    let (a, b) = match (before, after) {
        (Some(a), Some(b)) if a == b => return vec![format!("{name} is as it was")],
        (Some(a), Some(b)) => (a, b),
        (None, Some(_)) => return vec![format!("new file {name}")],
        (Some(_), None) => return vec![format!("deleted {name}")],
        (None, None) => return vec![format!("new version of {name}")],
    };
    if file.ends_with(".scene") {
        if let (Ok(a), Ok(b)) = (SceneDoc::parse(a), SceneDoc::parse(b)) {
            return tell_scene(&a, &b, name);
        }
    }
    let (minus, plus) = changed_lines(a, b);
    let lines = |n: usize| if n == 1 { "one line".to_string() } else { format!("{n} lines") };
    if minus.len() == plus.len() {
        let told: Option<Vec<String>> = minus.iter().zip(&plus).map(|(a, b)| one_value(a, b)).collect();
        if let Some(t) = told.filter(|t| !t.is_empty() && t.len() <= 6) {
            return t;
        }
    }
    vec![match (plus.len(), minus.len()) {
        (0, 0) => format!("{name}: spacing"),
        (p, 0) => format!("{name}: {} new", lines(p)),
        (0, m) => format!("{name}: {} removed", lines(m)),
        (p, m) => format!("{name}: {} changed", lines(p.max(m))),
    }]
}

fn tell_scene(a: &SceneDoc, b: &SceneDoc, file: &str) -> Vec<String> {
    let mut out = vec![];
    let names = |d: &SceneDoc| (0..d.nodes.len()).map(|i| d.path(i)).collect::<Vec<_>>();
    let (old, new) = (names(a), names(b));
    // Only the top of a removed or added branch.
    let top = |p: &String, other: &Vec<String>| !other.contains(p) && p.rsplit_once('/').is_none_or(|(up, _)| other.iter().any(|o| o == up));
    out.extend(old.iter().filter(|p| top(p, &new)).map(|p| format!("removed {}", last(p))));
    out.extend(new.iter().filter(|p| top(p, &old)).map(|p| format!("new {}", last(p))));
    for (i, p) in new.iter().enumerate() {
        let Some(o) = a.find(p) else { continue };
        let (was, is) = (&a.nodes[o], &b.nodes[i]);
        for x in &is.props {
            match was.props.iter().find(|y| y.key == x.key) {
                Some(y) if y.value == x.value => {}
                Some(y) => out.push(format!("{} {} {} → {}", is.name, human(&x.key).to_lowercase(), show(&y.value), show(&x.value))),
                None => out.push(format!("{} {} = {}", is.name, human(&x.key).to_lowercase(), show(&x.value))),
            }
        }
        out.extend(was.props.iter().filter(|y| !is.props.iter().any(|x| x.key == y.key)).map(|y| format!("{} {} back to default", is.name, human(&y.key).to_lowercase())));
    }
    if out.is_empty() {
        out.push(format!("{file}: connections or comments"));
    }
    out
}

fn words(s: &str) -> Vec<&str> {
    let kind = |c: char| if c.is_alphanumeric() || matches!(c, '_' | '.' | '#' | '%') { 1 } else if c.is_whitespace() { 0 } else { 2 };
    let mut out = vec![];
    let mut start = 0;
    let mut prev = None;
    for (i, c) in s.char_indices() {
        let k = kind(c);
        if prev.is_some_and(|p| p != k || k == 2) {
            out.push(&s[start..i]);
            start = i;
        }
        prev = Some(k);
    }
    out.push(&s[start..]);
    out.into_iter().filter(|w| !w.trim().is_empty()).collect()
}

/// `float _jump = 400f;` and the same with 460: "Jump 400 → 460".
fn one_value(a: &str, b: &str) -> Option<String> {
    let (a, b) = (words(a), words(b));
    if a.len() != b.len() {
        return None;
    }
    let mut diff = (0..a.len()).filter(|i| a[*i] != b[*i]);
    let (i, None) = (diff.next()?, diff.next()) else { return None };
    let name = a[..i].iter().rev().find(|w| w.trim_start_matches(['-', '_']).starts_with(char::is_alphabetic) && !matches!(**w, "return" | "if" | "float" | "int" | "double"))?;
    let name = match name.rsplit_once('.') { Some((_, n)) => n, None => name };
    let clean = |w: &str| if w.starts_with(|c: char| c.is_ascii_digit() || c == '.') { w.trim_end_matches(['f', 'd', 'm']).to_string() } else { w.to_string() };
    Some(format!("{} {} → {}", human(name), clean(a[i]), clean(b[i])))
}

/// Longest common part by lines; files with very long differences count as replaced there.
fn script<'a>(a: &'a str, b: &'a str) -> Vec<(char, &'a str)> {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out: Vec<(char, &str)> = a[..head].iter().map(|l| (' ', *l)).collect();
    if ma.len() * mb.len() > 4_000_000 {
        out.extend(ma.iter().map(|l| ('-', *l)));
        out.extend(mb.iter().map(|l| ('+', *l)));
    } else {
        let w = mb.len() + 1;
        let mut t = vec![0u32; (ma.len() + 1) * w];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                t[i * w + j] = if ma[i] == mb[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() || j < mb.len() {
            if i < ma.len() && j < mb.len() && ma[i] == mb[j] {
                out.push((' ', ma[i]));
                (i, j) = (i + 1, j + 1);
            } else if i < ma.len() && (j == mb.len() || t[(i + 1) * w + j] >= t[i * w + j + 1]) {
                out.push(('-', ma[i]));
                i += 1;
            } else {
                out.push(('+', mb[j]));
                j += 1;
            }
        }
    }
    out.extend(a[a.len() - tail..].iter().map(|l| (' ', *l)));
    out
}

fn changed_lines<'a>(a: &'a str, b: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
    let s = script(a, b);
    let of = |k: char| s.iter().filter(|(c, l)| *c == k && !l.trim().is_empty()).map(|x| x.1).collect();
    (of('-'), of('+'))
}

pub fn line_diff(a: &str, b: &str, max: usize) -> String {
    let all: Vec<String> = script(a, b).into_iter().filter(|(c, l)| *c != ' ' && !l.trim().is_empty()).map(|(c, l)| format!("{c} {}", cut(l, 110))).collect();
    let mut out = all.iter().take(max).cloned().collect::<Vec<_>>().join("\n");
    if all.len() > max {
        out += &format!("\n… {} more lines", all.len() - max);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_told_in_a_few_words() {
        let t = |f: &str, a: &str, b: &str| tell_file(f, Some(a), Some(b));
        assert_eq!(t("Player.cs", "class P {\n  float _jumpPower = 400f;\n}", "class P {\n  float _jumpPower = 460f;\n}"), ["Jump power 400 → 460"]);
        assert_eq!(t("a.css", ".hp { color: #f00; }", ".hp { color: #00ff00; }"), ["Color #f00 → #00ff00"]);
        assert_eq!(t("a.cs", "a\nb\n", "a\nx y\nz\n"), ["a.cs: 2 lines changed"]);
        assert_eq!(t("a.cs", "a\nc\n", "a\nb\nc\n"), ["a.cs: one line new"]);
        let scene = "[Node2D] L\n  [CharacterBody2D] Player\n    speed = 100\n    position = [1, 2]\n  [Marker2D] Old\n    [Node2D] Sub\n";
        let new = "[Node2D] L\n  [CharacterBody2D] Player\n    speed = 120.5\n    z_index = 3\n  [Marker2D] Coin\n    [Node2D] Sub\n";
        assert_eq!(t("m.scene", scene, new), ["removed Old", "new Coin", "Player speed 100 → 120.5", "Player z index = 3", "Player position back to default"]);
        assert_eq!(line_diff("a\nb\nc", "a\nx\nc", 9), "- b\n+ x");
        assert_eq!(human("maxHP_left"), "Max hp left");
    }
}
