//! The command table. Help, MCP schemas, `docs/AGENT_TOOLS.md` and argument checks all come from
//! here, so a command exists once it has a row.

use crate::{Reply, Session};
use mote_core::registry::suggest;
use serde_json::{json, Map, Value as Json};

pub type Run = fn(&mut Session, &Args) -> Result<Reply, String>;

pub struct Command {
    pub name: &'static str,
    /// MCP tool that offers it. A tool with several commands selects by `op`.
    pub tool: &'static str,
    pub params: &'static [Param],
    /// First sentence: what it is for. The rest: what the answer holds and what to do next.
    pub doc: &'static str,
    /// Parameters of a typical call, as JSON.
    pub example: &'static str,
    pub run: Run,
}

/// `ty` is `string int number bool json map strings args`, with `!` when required. `args` are the
/// arguments of a call: a list, also one written as text, is the list of them; anything else is one.
pub struct Param {
    pub name: &'static str,
    pub ty: &'static str,
    pub doc: &'static str,
}

pub const fn p(name: &'static str, ty: &'static str, doc: &'static str) -> Param {
    Param { name, ty, doc }
}

impl Param {
    pub fn required(&self) -> bool {
        self.ty.ends_with('!')
    }
    pub fn kind(&self) -> &'static str {
        self.ty.trim_end_matches('!')
    }
    pub fn schema(&self) -> Json {
        let doc = self.doc;
        match self.kind() {
            "int" => json!({"type": "integer", "description": doc}),
            "number" => json!({"type": "number", "description": doc}),
            "bool" => json!({"type": "boolean", "description": doc}),
            "map" => json!({"type": "object", "description": doc}),
            "strings" => json!({"type": "array", "items": {"type": "string"}, "description": doc}),
            "json" | "args" => json!({"description": doc}),
            _ => json!({"type": "string", "description": doc}),
        }
    }
    /// Accept what models and command lines write: numbers as text, one string for a list.
    fn check(&self, v: Json) -> Result<Json, String> {
        let bad = |v: &Json| Err(format!("`{}` must be {}, got {v}", self.name, match self.kind() {
            "int" => "a whole number",
            "number" => "a number",
            "bool" => "true or false",
            "map" => "an object {...}",
            "strings" => "a list of strings",
            _ => "a string",
        }));
        let parsed = || v.as_str().and_then(|s| serde_json::from_str::<Json>(s).ok());
        Ok(match self.kind() {
            "int" => match v.as_f64().or_else(|| parsed()?.as_f64()) {
                Some(f) if f.fract() == 0.0 => json!(f as i64),
                _ => return bad(&v),
            },
            "number" => match v.as_f64().or_else(|| parsed()?.as_f64()) {
                Some(f) => json!(f),
                None => return bad(&v),
            },
            "bool" => match v.as_bool().or_else(|| parsed()?.as_bool()) {
                Some(b) => json!(b),
                None => return bad(&v),
            },
            "map" => match if v.is_object() { Some(v.clone()) } else { parsed() } {
                Some(m) if m.is_object() => m,
                _ => return bad(&v),
            },
            "strings" => match &v {
                Json::Array(a) if a.iter().all(Json::is_string) => v,
                Json::String(s) => match parsed() {
                    Some(Json::Array(a)) if a.iter().all(Json::is_string) => json!(a),
                    _ => json!([s]),
                },
                _ => return bad(&v),
            },
            "args" => match &v {
                Json::Array(_) => v,
                Json::String(_) => match parsed() {
                    Some(Json::Array(a)) => json!(a),
                    _ => json!([v]),
                },
                _ => json!([v]),
            },
            "string" => match &v {
                Json::String(_) => v,
                Json::Number(n) => json!(n.to_string()),
                Json::Bool(b) => json!(b.to_string()),
                _ => return bad(&v),
            },
            _ => v,
        })
    }
}

/// Checked parameters of one call.
#[derive(Default, Debug)]
pub struct Args(pub Map<String, Json>);

impl Args {
    pub fn get(&self, k: &str) -> Option<&Json> {
        self.0.get(k)
    }
    pub fn str(&self, k: &str) -> Option<&str> {
        self.0.get(k)?.as_str()
    }
    pub fn text(&self, k: &str) -> &str {
        self.str(k).unwrap_or("")
    }
    pub fn int(&self, k: &str) -> Option<i64> {
        self.0.get(k)?.as_i64()
    }
    /// A count, never negative.
    pub fn count(&self, k: &str, default: usize) -> usize {
        self.int(k).map_or(default, |v| v.max(0) as usize)
    }
    pub fn num(&self, k: &str) -> Option<f64> {
        self.0.get(k)?.as_f64()
    }
    pub fn on(&self, k: &str) -> bool {
        self.0.get(k).and_then(Json::as_bool).unwrap_or(false)
    }
    pub fn list(&self, k: &str) -> Vec<&str> {
        self.0.get(k).and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_str).collect()).unwrap_or_default()
    }
    pub fn map(&self, k: &str) -> Option<&Map<String, Json>> {
        self.0.get(k)?.as_object()
    }
}

impl Command {
    /// Check a call. `null` counts as absent.
    pub fn args(&self, params: Json) -> Result<Args, String> {
        let given = match params {
            Json::Object(m) => m,
            Json::Null => Map::new(),
            other => return Err(format!("{}: parameters must be an object, got {other}", self.name)),
        };
        let mut out = Map::new();
        for (k, v) in given.into_iter().filter(|(_, v)| !v.is_null()) {
            match self.params.iter().find(|p| p.name == k) {
                Some(p) => {
                    out.insert(k, p.check(v).map_err(|e| format!("{}: {e}", self.name))?);
                }
                // `set Player.speed=3`
                None if k.contains('.') && self.params.iter().any(|p| p.name == "changes") => {
                    let m = out.entry("changes").or_insert_with(|| json!({}));
                    m[k] = v;
                }
                None => {
                    let hint = suggest(&k, self.params.iter().map(|p| p.name)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                    return Err(format!("{} has no parameter `{k}`.{hint} {}", self.name, self.usage()));
                }
            }
        }
        // `call Player.heal` and `emit Coin.collected`
        if let Some(p) = self.params.iter().find(|p| matches!(p.name, "method" | "signal") && p.required() && !out.contains_key(p.name)) {
            if let Some((n, m)) = out.get("node").and_then(|n| n.as_str()).and_then(|n| n.rsplit_once('.')).filter(|(n, m)| !n.is_empty() && !m.contains('/')).map(|(n, m)| (n.to_string(), m.to_string())) {
                out.insert("node".into(), n.into());
                out.insert(p.name.into(), m.into());
            }
        }
        for p in self.params.iter().filter(|p| p.required() && !out.contains_key(p.name)) {
            return Err(format!("{} needs `{}`: {} {}", self.name, p.name, p.doc, self.usage()));
        }
        Ok(Args(out))
    }

    /// What it does. Commands that are a tool of their own are described there.
    pub fn about(&self) -> String {
        let tool = crate::mcp::TOOLS.iter().find(|t| t.0 == self.name).map_or("", |t| t.1);
        [tool, self.doc].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
    }

    pub fn usage(&self) -> String {
        if self.params.is_empty() {
            return "It takes no parameters.".into();
        }
        let list: Vec<String> = self.params.iter().map(|p| format!("{}{}", p.name, if p.required() { " (required)" } else { "" })).collect();
        format!("Parameters: {}. Example: {}", list.join(", "), self.example)
    }
}

pub fn commands() -> impl Iterator<Item = &'static Command> {
    TABLES.iter().flat_map(|t| t.iter())
}

pub fn find(name: &str) -> Result<&'static Command, String> {
    // `mote shot` has the short name.
    let name = if name == "shot" { "screenshot" } else { name };
    commands().find(|c| c.name == name).ok_or_else(|| {
        // The MCP tools group commands; in a shell each goes by its own name.
        let under: Vec<&str> = commands().filter(|c| c.tool == name).map(|c| c.name).collect();
        if !under.is_empty() {
            return format!("`{name}` is a tool with several commands, and in a shell each has its own name: {}", under.join(" "));
        }
        let hint = suggest(name, commands().map(|c| c.name)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        format!("no command `{name}`.{hint} Commands: {}", commands().map(|c| c.name).collect::<Vec<_>>().join(" "))
    })
}

static TABLES: &[&[Command]] = &[
    crate::view::COMMANDS,
    crate::run::COMMANDS,
    crate::edit::COMMANDS,
    crate::time::COMMANDS,
    #[cfg(not(target_arch = "wasm32"))]
    crate::shot::COMMANDS,
    crate::ui::COMMANDS,
    crate::api::COMMANDS,
    #[cfg(not(target_arch = "wasm32"))]
    crate::check::COMMANDS,
    #[cfg(not(target_arch = "wasm32"))]
    crate::test::COMMANDS,
    crate::project::COMMANDS,
    #[cfg(not(target_arch = "wasm32"))]
    crate::packs::COMMANDS,
    #[cfg(not(target_arch = "wasm32"))]
    crate::link::COMMANDS,
    crate::playtest::COMMANDS,
];
