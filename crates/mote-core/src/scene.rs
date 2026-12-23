//! Scene files. One node per header line, children indented by two spaces, one property per
//! line with a JSON value, so a change is always a one-line diff:
//!
//! ```text
//! # Comments start with a hash.
//! [Node2D] Level
//!   [CharacterBody2D] Player
//!     script = "Player"
//!     position = [100, 200]
//!     on body_entered -> ../Hud.ShowMessage("ouch")
//!     [Sprite2D] Body
//!       texture = "art/player.png"
//!   [enemies/slime.scene] Slime1
//!     position = [400, 200]
//!     Body.modulate = "#f00"
//! ```
//!
//! `SceneDoc` keeps the text, so edits preserve comments and layout.

use serde_json::Value as Json;

#[derive(Clone, Debug, PartialEq)]
pub struct SceneProp {
    /// `position`, or `Child/Path.property` to override inside an instanced scene.
    pub key: String,
    pub value: Json,
    pub line: usize,
    /// Lines used by the value.
    pub lines: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneConnection {
    pub signal: String,
    /// Relative to the node with the signal; empty means that node itself.
    pub target: String,
    pub method: String,
    /// Extra arguments passed after the signal's own.
    pub args: Vec<Json>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneNode {
    /// Node type, or a `.scene` file to instance.
    pub kind: String,
    pub name: String,
    pub parent: Option<usize>,
    pub depth: usize,
    pub props: Vec<SceneProp>,
    pub connections: Vec<SceneConnection>,
    /// Zero-based header line.
    pub line: usize,
    /// Line after the last line of the node and its children.
    pub end: usize,
}

impl SceneNode {
    pub fn is_instance(&self) -> bool {
        self.kind.ends_with(".scene")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneError {
    /// One-based.
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneDoc {
    pub lines: Vec<String>,
    /// In file order; the first is the root.
    pub nodes: Vec<SceneNode>,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

impl SceneDoc {
    pub fn parse(text: &str) -> Result<SceneDoc, SceneError> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let mut nodes: Vec<SceneNode> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            let raw = &lines[i];
            let err = |message: String| SceneError { line: i + 1, message };
            let body = raw.trim_start();
            if body.is_empty() || body.starts_with('#') {
                i += 1;
                continue;
            }
            let indent = raw.len() - body.len();
            if raw[..indent].contains('\t') || indent % 2 != 0 {
                return Err(err("indent with two spaces per level".into()));
            }
            let depth = indent / 2;
            let body = body.trim_end();
            if let Some(rest) = body.strip_prefix('[') {
                let (kind, name) = rest.split_once(']').ok_or_else(|| err("expected `[Type] Name`".into()))?;
                let (kind, name) = (kind.trim(), name.trim());
                if !valid_name(name) {
                    return Err(err(format!("`{name}` is not a node name: use letters, digits, _ and -")));
                }
                if depth > stack.len() {
                    return Err(err("node is indented deeper than a child of the node above".into()));
                }
                if depth == 0 && !nodes.is_empty() {
                    return Err(err("a scene has one root; indent this node to make it a child".into()));
                }
                stack.truncate(depth);
                let parent = stack.last().copied();
                if nodes.iter().any(|n: &SceneNode| n.parent == parent && n.name == name) {
                    return Err(err(format!("a sibling is already called `{name}`")));
                }
                stack.push(nodes.len());
                nodes.push(SceneNode {
                    kind: kind.into(), name: name.into(), parent, depth, props: vec![], connections: vec![], line: i, end: 0,
                });
                i += 1;
                continue;
            }
            // Properties belong to the node one level up. They must come before its children.
            let owner = match depth.checked_sub(1).and_then(|d| stack.get(d)) {
                Some(o) if stack.len() == depth => *o,
                Some(_) => return Err(err("properties must come directly under their node, before its children".into())),
                None => return Err(err("expected a node header such as `[Node2D] Level`".into())),
            };
            if let Some(rest) = body.strip_prefix("on ") {
                nodes[owner].connections.push(parse_connection(rest, i).map_err(err)?);
                i += 1;
                continue;
            }
            let (key, first) = body.split_once('=').ok_or_else(|| err(format!("expected `property = value`, got `{body}`")))?;
            let key = key.trim().to_string();
            if nodes[owner].props.iter().any(|p| p.key == key) {
                return Err(err(format!("`{key}` is set twice")));
            }
            let mut text = first.trim().to_string();
            let mut used = 1;
            let value = loop {
                match serde_json::from_str::<Json>(&text) {
                    Ok(v) => break v,
                    Err(e) if e.is_eof() && i + used < lines.len() && !text.is_empty() => {
                        text.push('\n');
                        text.push_str(&lines[i + used]);
                        used += 1;
                    }
                    Err(e) => return Err(err(format!("`{key}` is not a JSON value: {e}. Strings need quotes"))),
                }
            };
            nodes[owner].props.push(SceneProp { key, value, line: i, lines: used });
            i += used;
        }
        if nodes.is_empty() {
            return Err(SceneError { line: 1, message: "a scene needs a root node such as `[Node2D] Main`".into() });
        }
        for i in 0..nodes.len() {
            let next = nodes[i + 1..].iter().find(|n| n.depth <= nodes[i].depth).map(|n| n.line);
            let mut end = next.unwrap_or(lines.len());
            // Comments and blank lines above the next node belong to that node.
            while end > nodes[i].line + 1 && (lines[end - 1].trim().is_empty() || lines[end - 1].trim_start().starts_with('#')) {
                end -= 1;
            }
            nodes[i].end = end;
        }
        Ok(SceneDoc { lines, nodes })
    }

    pub fn text(&self) -> String {
        let mut s = self.lines.join("\n");
        s.push('\n');
        s
    }

    /// Path below the root; the root itself is `.`.
    pub fn path(&self, mut i: usize) -> String {
        let mut parts = Vec::new();
        while let Some(p) = self.nodes[i].parent {
            parts.push(self.nodes[i].name.as_str());
            i = p;
        }
        parts.reverse();
        if parts.is_empty() { ".".into() } else { parts.join("/") }
    }

    pub fn find(&self, path: &str) -> Option<usize> {
        let path = if path.is_empty() { "." } else { path };
        (0..self.nodes.len()).find(|i| self.path(*i) == path)
    }

    fn reparse(&mut self) -> Result<(), String> {
        *self = SceneDoc::parse(&self.lines.join("\n")).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn edit(&mut self, f: impl FnOnce(&mut SceneDoc) -> Result<(), String>) -> Result<(), String> {
        let mut copy = self.clone();
        f(&mut copy)?;
        copy.reparse()?;
        *self = copy;
        Ok(())
    }

    /// Set or, with `None`, remove a property.
    pub fn set_prop(&mut self, path: &str, key: &str, value: Option<&Json>) -> Result<(), String> {
        let n = self.find(path).ok_or_else(|| format!("no node `{path}` in the scene"))?;
        self.edit(|d| {
            let node = d.nodes[n].clone();
            let line = value.map(|v| format!("{}{key} = {}", "  ".repeat(node.depth + 1), compact(v)));
            match node.props.iter().find(|p| p.key == key) {
                Some(p) => {
                    d.lines.splice(p.line..p.line + p.lines, line);
                }
                None => {
                    if let Some(l) = line {
                        let at = node.props.last().map(|p| p.line + p.lines).unwrap_or(node.line + 1);
                        d.lines.insert(at, l);
                    }
                }
            }
            Ok(())
        })
    }

    /// Append a child. Properties and connections are written as given.
    pub fn add_node(&mut self, parent: &str, kind: &str, name: &str, props: &[(String, Json)]) -> Result<(), String> {
        let n = self.find(parent).ok_or_else(|| format!("no node `{parent}` in the scene"))?;
        self.edit(|d| {
            let (depth, end) = (d.nodes[n].depth + 1, d.nodes[n].end);
            let pad = "  ".repeat(depth);
            let mut new = vec![format!("{pad}[{kind}] {name}")];
            new.extend(props.iter().map(|(k, v)| format!("{pad}  {k} = {}", compact(v))));
            d.lines.splice(end..end, new);
            Ok(())
        })
    }

    pub fn remove_node(&mut self, path: &str) -> Result<(), String> {
        let n = self.find(path).ok_or_else(|| format!("no node `{path}` in the scene"))?;
        if n == 0 {
            return Err("the root cannot be removed".into());
        }
        self.edit(|d| {
            d.lines.drain(d.nodes[n].line..d.nodes[n].end);
            Ok(())
        })
    }

    pub fn rename_node(&mut self, path: &str, name: &str) -> Result<(), String> {
        let n = self.find(path).ok_or_else(|| format!("no node `{path}` in the scene"))?;
        self.edit(|d| {
            let node = &d.nodes[n];
            d.lines[node.line] = format!("{}[{}] {name}", "  ".repeat(node.depth), node.kind);
            Ok(())
        })
    }
}

fn parse_connection(rest: &str, line: usize) -> Result<SceneConnection, String> {
    let usage = "expected `on signal -> Node/Path.Method` with optional `(args)`";
    let (signal, to) = rest.split_once("->").ok_or(usage)?;
    let to = to.trim();
    let (to, args) = match to.split_once('(') {
        Some((t, a)) => {
            let a = a.strip_suffix(')').ok_or(usage)?;
            (t.trim(), serde_json::from_str(&format!("[{a}]")).map_err(|e| format!("arguments: {e}"))?)
        }
        None => (to, vec![]),
    };
    let (target, method) = to.rsplit_once('.').ok_or(usage)?;
    if method.is_empty() {
        return Err(usage.into());
    }
    Ok(SceneConnection { signal: signal.trim().into(), target: target.into(), method: method.into(), args, line })
}

/// JSON on one line with spaces after separators.
pub fn compact(v: &Json) -> String {
    match v {
        Json::Array(a) => format!("[{}]", a.iter().map(compact).collect::<Vec<_>>().join(", ")),
        Json::Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", Json::from(k.as_str()), compact(v))).collect::<Vec<_>>().join(", ")),
        v => v.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const S: &str = "# top\n[Node2D] Level\n  y_sort_enabled = true\n  [Sprite2D] A\n    position = [1, 2]\n    on ready -> ../B.Go(1, \"x\")\n\n  # about B\n  [Node2D] B\n    meta = {\n      \"k\": [1,\n        2]}\n    [Timer] T\n";

    #[test]
    fn parses_and_round_trips() {
        let d = SceneDoc::parse(S).unwrap();
        assert_eq!(d.text(), S);
        assert_eq!(d.nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["Level", "A", "B", "T"]);
        assert_eq!(d.path(3), "B/T");
        assert_eq!(d.nodes[2].props[0].value, json!({"k": [1, 2]}));
        let c = &d.nodes[1].connections[0];
        assert_eq!((c.target.as_str(), c.method.as_str(), c.args.len()), ("../B", "Go", 2));
    }

    #[test]
    fn edits_keep_comments() {
        let mut d = SceneDoc::parse(S).unwrap();
        d.set_prop("A", "position", Some(&json!([5, 6]))).unwrap();
        d.set_prop("B", "meta", None).unwrap();
        d.add_node("A", "Marker2D", "M", &[("position".into(), json!([0, 1]))]).unwrap();
        d.remove_node("B/T").unwrap();
        let t = d.text();
        assert!(t.contains("position = [5, 6]") && t.contains("# about B") && !t.contains("Timer") && !t.contains("meta"));
        assert!(t.contains("    [Marker2D] M\n      position = [0, 1]\n\n  # about B"), "{t}");
        assert!(d.rename_node("A", "bad name").is_err());
        assert_eq!(d.text(), t);
    }

    #[test]
    fn errors_name_the_line() {
        let e = SceneDoc::parse("[Node] A\n  x = hello\n").unwrap_err();
        assert_eq!(e.line, 2);
        assert!(SceneDoc::parse("[Node] A\n    x = 1\n").is_err());
        assert!(SceneDoc::parse("[Node] A\n[Node] B\n").is_err());
        assert!(SceneDoc::parse("").is_err());
    }
}
