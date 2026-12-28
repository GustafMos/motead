//! Model Context Protocol, independent of the transport: one JSON-RPC message in, at most one out.
//!
//! Speaks the stateless revision 2026-07-28 and, for older clients, the ones that begin with
//! `initialize`. <https://modelcontextprotocol.io/specification/2026-07-28>

use crate::commands::{commands, Command, Param};
use crate::Reply;
use mote_core::registry::suggest;
use serde_json::{json, Map, Value as Json};

const MODERN: &str = "2026-07-28";
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

/// The tools, in the order a client lists them. Their parameters come from the command table.
/// Few enough to choose from at a glance; rare commands share a tool and are chosen by `op`.
pub const TOOLS: &[(&str, &str, bool)] = &[
    ("status", "Where the game is now: scene, tick, players' input, script build, new errors, file changes applied since the last call. Start here.", true),
    ("tree", "The running node tree as an indented outline with non-default properties.", true),
    ("inspect", "Everything about one node: properties with the scene file line that sets each, script fields (private too), connections, screen position.", true),
    ("query", "Ask about the running game: what it is now in words (`state`), what can be done with a node (`can`), evaluate an expression, or find nodes.", true),
    ("step", "Advance the game while playing input, then report what changed and what happened. The main way to play and test.", false),
    ("trace", "Watch expressions over time as a table: jump arcs, speeds, timing. Works on the future (plays input) or on recorded past ticks.", false),
    ("edit", "Change the running game at once; with `save` also in the scene file.", false),
    ("time", "Move through the recording: rewind, marks, compare moments, try variants of one moment, replays, restart, pause or run a live window.", false),
    ("screenshot", "A picture of the game: whole, cropped to a node, annotated, from a free camera, a sheet of several moments, or compared with another moment.", true),
    ("look", "The screen in words, cheaper than a picture: what is visible, where, how large, what is covered, what is off screen; or what is under a point.", true),
    ("ui", "The HTML interface: elements, computed styles with their source, layout problems.", true),
    ("log", "What the game reported: log, events, sound, performance.", true),
    ("api", "Engine reference: node types, properties, signals, functions, resources, CSS, C#. Search here instead of guessing or using the web.", true),
    ("project", "The project's files: check everything for mistakes, run tests, get a one-page map, describe a 3D model.", false),
    ("playtest", "A person plays in a window and talks with you: read and answer messages, take notes.", false),
];

pub const INSTRUCTIONS: &str = "Mote is a game engine you work inside of. The project is files (mote.toml, *.scene, ui/*.html, *.css, *.cs); edit them with your file tools, and the running game takes the change over before the next command. \
Loop: `status`, edit files or `edit` live values, `step` with input to play, read what changed, `trace` or `look` or `screenshot` to judge, `time` op=rewind to try again, `project` op=check and op=test before you finish. \
Nodes are named by path from the scene root (`Player/Sprite`), by unique name, or absolutely (`/root/Level/Player`). Expressions look like `Player.position.x > 300 && count(\"enemies\") == 0`. \
Input is written as `right 60; right+jump 4; wait 20; click #play` in ticks (60 per second unless mote.toml says otherwise).";

pub type Call<'a> = &'a mut dyn FnMut(&str, Json) -> Result<Reply, String>;

/// The request headers that repeat parts of the body in HTTP.
#[derive(Clone, Debug, Default)]
pub struct Http {
    /// `MCP-Protocol-Version`
    pub version: Option<String>,
    /// `Mcp-Method`
    pub method: Option<String>,
    /// `Mcp-Name`
    pub name: Option<String>,
}

/// Answer a message; `None` for notifications. `http` is given for messages that came by HTTP.
pub fn handle(msg: &Json, http: Option<&Http>, call: Call) -> Option<Json> {
    let id = msg.get("id").cloned();
    let error = |code: i64, message: &str, data: Json| {
        let mut e = json!({"code": code, "message": message});
        if !data.is_null() {
            e["data"] = data;
        }
        Some(json!({"jsonrpc": "2.0", "id": id, "error": e}))
    };
    let Some(method) = msg["method"].as_str().filter(|_| msg.is_object()) else {
        return error(-32600, "expected a JSON-RPC 2.0 request", Json::Null);
    };
    if id.is_none() {
        return None;
    }
    let params = &msg["params"];
    let version = params["_meta"][META_VERSION].as_str();
    if let Some(v) = version {
        if v != MODERN && !LEGACY.contains(&v) {
            let supported: Vec<&str> = std::iter::once(&MODERN).chain(LEGACY).copied().collect();
            return error(-32022, "Unsupported protocol version", json!({"supported": supported, "requested": v}));
        }
    }
    let modern = version == Some(MODERN);
    if let Some(h) = http {
        let tool = (method == "tools/call").then(|| params["name"].as_str()).flatten();
        for (header, given, want) in [("MCP-Protocol-Version", &h.version, version), ("Mcp-Method", &h.method, Some(method)), ("Mcp-Name", &h.name, tool)] {
            let ok = match given {
                Some(g) => want.is_none_or(|w| w == g),
                // Clients of the older revisions do not send them.
                None => !modern || want.is_none(),
            };
            if !ok {
                return error(-32020, &format!("Header mismatch: {header} must be `{}`, got {given:?}", want.unwrap_or("")), Json::Null);
            }
        }
    }
    let server = json!({"name": "mote", "version": env!("CARGO_PKG_VERSION")});
    let mut result = match method {
        "initialize" => {
            let want = params["protocolVersion"].as_str().unwrap_or("");
            let v = LEGACY.iter().find(|v| **v == want).unwrap_or(&LEGACY[0]);
            json!({"protocolVersion": v, "capabilities": {"tools": {}}, "serverInfo": server, "instructions": INSTRUCTIONS})
        }
        "server/discover" => json!({"supportedVersions": [MODERN], "capabilities": {"tools": {}}, "instructions": INSTRUCTIONS, "ttlMs": 3_600_000, "cacheScope": "public"}),
        "ping" => json!({}),
        "tools/list" => {
            let mut r = json!({"tools": tools()});
            if modern {
                r["ttlMs"] = json!(3_600_000);
                r["cacheScope"] = json!("public");
            }
            r
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            match resolve(name, params["arguments"].clone()) {
                Ok((cmd, args)) => tool_result(call(cmd.name, args)),
                Err(e) if TOOLS.iter().any(|t| t.0 == name) => tool_result(Err(e)),
                Err(e) => return error(-32602, &e, Json::Null),
            }
        }
        _ => return error(-32601, &format!("Method not found: {method}"), Json::Null),
    };
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server});
    }
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn tool_result(r: Result<Reply, String>) -> Json {
    match r {
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
        Ok(r) => {
            let text = r.show();
            let mut content = vec![];
            if !text.is_empty() || r.images.is_empty() {
                content.push(json!({"type": "text", "text": text}));
            }
            for (caption, png) in &r.images {
                if !caption.is_empty() {
                    content.push(json!({"type": "text", "text": caption}));
                }
                content.push(json!({"type": "image", "data": base64(png), "mimeType": "image/png"}));
            }
            json!({"content": content, "isError": false})
        }
    }
}

fn ops(tool: &str) -> Vec<&'static Command> {
    commands().filter(|c| c.tool == tool).collect()
}

/// The command that a tool call means. Command names work as tool names too.
pub fn resolve(tool: &str, mut args: Json) -> Result<(&'static Command, Json), String> {
    let list = ops(tool);
    match list.len() {
        0 => commands().find(|c| c.name == tool).map(|c| (c, args)).ok_or_else(|| format!("Unknown tool: {tool}")),
        1 => Ok((list[0], args)),
        _ => {
            let names: Vec<&str> = list.iter().map(|c| c.name).collect();
            let op = args.as_object_mut().and_then(|a| a.remove("op"));
            let op = op.as_ref().and_then(Json::as_str).unwrap_or(tool);
            let hit = list.iter().find(|c| c.name == op || short(c) == op);
            hit.map(|c| (*c, args)).ok_or_else(|| {
                let hint = suggest(op, names.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                format!("{tool}: `op` must be one of {}.{hint}", list.iter().map(|c| short(c)).collect::<Vec<_>>().join(", "))
            })
        }
    }
}

/// Name of a command inside its tool: `ui_tree` is `tree` in `ui`.
pub fn short(c: &Command) -> &'static str {
    c.name.strip_prefix(c.tool).and_then(|n| n.strip_prefix('_')).unwrap_or(c.name)
}

pub fn tools() -> Vec<Json> {
    TOOLS.iter().filter_map(|(name, doc, read_only)| {
        let list = ops(name);
        let (description, schema) = match list.len() {
            0 => return None,
            1 => (format!("{doc} {}\nExample: {}", list[0].doc, list[0].example), schema(&list)),
            _ => {
                let lines: Vec<String> = list.iter().map(|c| {
                    let mut e: Map<String, Json> = Map::from_iter([("op".to_string(), json!(short(c)))]);
                    e.extend(serde_json::from_str::<Map<String, Json>>(c.example).unwrap_or_default());
                    format!("- {}: {} e.g. {}", short(c), c.doc, Json::Object(e))
                }).collect();
                (format!("{doc}\n{}", lines.join("\n")), schema(&list))
            }
        };
        Some(json!({"name": name, "description": description, "inputSchema": schema, "annotations": {"readOnlyHint": read_only, "openWorldHint": false}}))
    }).collect()
}

/// Parameters of a tool. One that several commands share says what it means to each.
fn schema(list: &[&Command]) -> Json {
    let mut props = Map::new();
    let mut required: Vec<&str> = vec![];
    if list.len() > 1 {
        props.insert("op".into(), json!({"type": "string", "enum": list.iter().map(|c| short(c)).collect::<Vec<_>>()}));
        if !list.iter().any(|c| c.name == c.tool) {
            required.push("op");
        }
    } else {
        required.extend(list[0].params.iter().filter(|p| p.required()).map(|p| p.name));
    }
    let mut seen: Vec<(&Param, Vec<(&str, &str)>)> = vec![];
    for (c, p) in list.iter().flat_map(|c| c.params.iter().map(move |p| (c, p))) {
        match seen.iter_mut().find(|(q, _)| q.name == p.name) {
            Some((_, docs)) => docs.push((short(c), p.doc)),
            None => seen.push((p, vec![(short(c), p.doc)])),
        }
    }
    for (p, docs) in seen {
        let mut s = p.schema();
        if list.len() > 1 {
            let mut parts: Vec<(String, &str)> = vec![];
            for (c, d) in docs {
                match parts.iter_mut().find(|(_, e)| *e == d) {
                    Some((names, _)) => *names += &format!(", {c}"),
                    None => parts.push((c.into(), d)),
                }
            }
            s["description"] = json!(parts.iter().map(|(c, d)| format!("[{c}] {d}")).collect::<Vec<_>>().join(" "));
        }
        props.insert(p.name.into(), s);
    }
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": list.iter().any(|c| c.params.iter().any(|p| p.name == "changes"))})
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { DIGITS[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

pub fn unbase64(text: &str) -> Vec<u8> {
    let (mut out, mut n, mut bits) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for d in text.bytes().filter_map(|b| DIGITS.iter().position(|d| *d == b)) {
        n = n << 6 | d as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips() {
        for n in 0..40u8 {
            let d: Vec<u8> = (0..n).map(|i| i.wrapping_mul(77)).collect();
            assert_eq!(unbase64(&base64(&d)), d);
        }
        assert_eq!(base64(b"Ma"), "TWE=");
    }
}
