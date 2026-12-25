//! Other programs: which are there, their tools, and files made from their projects.

use crate::commands::{p, Args, Command};
use crate::{show, Reply, Session};
use mote_link::make::{self, Outcome};
use mote_link::mcp::{Answer, Client};
use mote_link::Tool;
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc;

/// Connections and the call that is under way.
#[derive(Default)]
pub(crate) struct Link {
    clients: BTreeMap<String, Client>,
    call: Option<mpsc::Receiver<Done>>,
    pub maker: Option<make::Maker>,
    pub models: mote_import::Maker,
    /// Nothing changed since their last look at the project, so they need no other.
    pub rest: bool,
}
struct Done {
    tool: String,
    client: Option<Client>,
    result: Result<Answer, String>,
}

/// Longest a tool of another program may take.
const SECONDS: u64 = 300;

/// Make the files of other programs that are missing or old, and tell it on the terminal and here.
pub fn sync(root: &Path) -> Vec<Outcome> {
    let made = make::sync(root);
    made.iter().for_each(|o| eprintln!("{o}"));
    made
}

impl Session {
    /// What happened before the game opened is told with the first answer.
    pub fn opened_after(mut self, made: Vec<Outcome>) -> Session {
        self.work.changes.extend(made.iter().map(told));
        self
    }

    /// Files that were saved in other programs; the game sees what came of them with its next look.
    pub(crate) fn poll_makers(&mut self) -> Vec<Outcome> {
        let Some(root) = self.game.root() else { return vec![] };
        self.work.link.maker.get_or_insert_with(|| make::Maker::new(&root)).poll(&root)
    }
}

impl Session {
    /// Simpler versions and soft shade that were worked out in the meantime.
    pub(crate) fn poll_models(&mut self) {
        let Some(root) = self.game.root() else { return };
        for m in self.work.link.models.poll(&root) {
            mote_model::invalidate(&m.model);
            for r in [&mut self.renderer, &mut self.work.shots].into_iter().flatten() {
                r.invalidate(&m.model);
            }
            if let Err(e) = m.result {
                self.work.changes.push(format!("  {}: no simpler versions: {e}", m.model));
            }
        }
    }
}

fn overview(tools: &[Tool]) -> String {
    let mut out = String::new();
    for t in tools {
        out += &format!("{}  {}\n", t.name, t.doc);
        if !t.files.is_empty() {
            out += &format!("  *{} in a project {}\n", t.files.join(", *"), if t.run.is_empty() { format!("would become files of the game, but the program was not found; {}", t.hint) } else { format!("become files of the game, made by {}", t.run.join(" ")) });
        }
        if t.files.is_empty() && t.run.is_empty() && t.mcp.is_none() {
            out += &format!("  not found; {}\n", t.hint);
        }
        if let Some(m) = &t.mcp {
            let at: Vec<String> = m.url.iter().cloned().chain((!m.run.is_empty()).then(|| m.run.join(" "))).collect();
            out += &format!("  tools at {}; `name: \"{}\"` lists them\n", at.join(" or "), t.name);
        }
    }
    out + &format!("Other programs and other places go into {}", mote_link::user_file().map(|f| f.display().to_string()).unwrap_or("tools.toml, which MOTE_TOOLS names".into()))
}

fn describe(all: &[Json], one: Option<&str>) -> Result<String, String> {
    let name = |t: &Json| t["name"].as_str().unwrap_or("").to_string();
    let Some(one) = one else {
        return Ok(all.iter().map(|t| format!("{}  {}", name(t), show::cut(t["description"].as_str().unwrap_or("").lines().next().unwrap_or(""), 200))).collect::<Vec<_>>().join("\n"));
    };
    let t = all.iter().find(|t| name(t) == one).ok_or_else(|| {
        let near = mote_core::registry::suggest(one, all.iter().map(|t| t["name"].as_str().unwrap_or("")));
        format!("no tool `{one}`.{} Tools: {}", near.map(|n| format!(" Did you mean `{n}`?")).unwrap_or_default(), all.iter().map(name).collect::<Vec<_>>().join(", "))
    })?;
    Ok(format!("{}\nparameters: {}", t["description"].as_str().unwrap_or(""), t["inputSchema"]))
}

fn tools(s: &mut Session, a: &Args) -> Result<Reply, String> {
    if let Some(rx) = s.work.link.call.take() {
        if s.waited > 0.0 {
            return match rx.try_recv() {
                Ok(d) => finish(s, a, d),
                Err(mpsc::TryRecvError::Empty) => {
                    s.work.link.call = Some(rx);
                    Ok(Reply::pending())
                }
                Err(_) => Err("the call was lost".into()),
            };
        }
        // Whoever asked has left.
    }
    let all = mote_link::tools()?;
    let name = a.text("name");
    if name.is_empty() {
        return Ok(overview(&all).into());
    }
    let (program, tool) = name.split_once('.').map_or((name, None), |(p, t)| (p, Some(t.to_string())));
    let t = all.iter().find(|t| t.name == program).ok_or_else(|| format!("no program `{program}`; there are {}", all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")))?;
    let server = t.mcp.clone().ok_or_else(|| format!("{program} has no MCP server; name one in tools.toml: [{program}] mcp = \"http://127.0.0.1:port/mcp\""))?;
    let args = a.get("args").cloned();
    let old = s.work.link.clients.remove(program);
    let (tx, rx) = mpsc::channel();
    let program = program.to_string();
    std::thread::spawn(move || {
        let ask = |c: &mut Client| match (&tool, &args) {
            (Some(t), Some(v)) => c.call(t, v.clone(), SECONDS),
            _ => c.tools().and_then(|all| describe(&all, tool.as_deref())).map(|text| Answer { text, images: vec![] }),
        };
        // An old connection may be to a program that was closed since.
        let mut client = old;
        if client.as_mut().is_some_and(|c| c.tools().is_err()) {
            client = None;
        }
        let result = match client {
            Some(_) => Ok(()),
            None => Client::connect(&server).map(|c| client = Some(c)),
        };
        let result = result.and_then(|_| ask(client.as_mut().expect("connected")));
        let _ = tx.send(Done { tool: program, client, result });
    });
    if s.live {
        s.work.link.call = Some(rx);
        return Ok(Reply::pending());
    }
    let d = rx.recv().map_err(|_| "the call was lost")?;
    finish(s, a, d)
}

/// Write a file into the project, and what comes of it when it is one of another program.
fn keep(root: &Path, save: &str, data: &[u8]) -> Result<String, String> {
    let inside = !save.starts_with(['/', '.']) && !save.contains([':', '\\']) && !save.split('/').any(|p| p.is_empty() || p.starts_with('.'));
    if !inside {
        return Err(format!("save: `{save}` is no file in the project"));
    }
    let to = root.join(save);
    let fail = |e: std::io::Error| format!("{save}: {e}");
    std::fs::create_dir_all(to.parent().unwrap_or(root)).map_err(fail)?;
    std::fs::write(&to, data).map_err(fail)?;
    let mut text = format!("saved {save}\n");
    if mote_link::tools().is_ok_and(|t| make::tool_of(&t, save).is_some()) {
        make::sync(root).iter().for_each(|o| text += &format!("{o}\n"));
    }
    Ok(text)
}

/// A model for other programs, with moves as animations of its own.
pub(crate) fn save_model(s: &mut Session, file: &str, moves: &[&str], save: &str) -> Result<String, String> {
    let root = s.game.root().ok_or("a packed game has no folder to save into")?;
    let assets = s.game.world.assets.clone();
    let m = mote_model::load(&assets, file)?;
    let mut list = vec![];
    for n in moves {
        list.push(m.animation(n).ok_or_else(|| m.no_animation(n))?);
    }
    let graph = save.ends_with(".rsmps.json");
    let glb = if graph { save.replace(".rsmps.json", ".glb") } else { save.to_string() };
    if !glb.ends_with(".glb") {
        return Err("save: a `.glb`, or a `.rsmps.json` for a graph of RSMPS that shows it".into());
    }
    if glb == file {
        return Err(format!("save: {file} is the model itself; give another name"));
    }
    let data = mote_model::save::glb(&*assets, &m, &list.iter().map(|a| &**a).collect::<Vec<_>>())?;
    let mut text = keep(&root, &glb, &data)?;
    let names: Vec<String> = list.iter().chain(m.animations.iter().filter(|a| !list.iter().any(|l| l.name == a.name))).enumerate().map(|(i, a)| format!("{} {}", i + 1, a.name)).collect();
    text += &format!("animations: {}\n", if names.is_empty() { "none".into() } else { names.join(", ") });
    if graph {
        let seconds = list.first().or(m.animations.first()).map_or(1.0, |a| a.length);
        text += &keep(&root, save, mote_link::character_graph(&glb, seconds).as_bytes())?;
        text += &format!("To go on by hand: open {save} in RSMPS and drop {glb} on its 3D Character.\n");
    }
    Ok(text)
}

fn finish(s: &mut Session, a: &Args, d: Done) -> Result<Reply, String> {
    if let Some(c) = d.client {
        s.work.link.clients.insert(d.tool.clone(), c);
    }
    let answer = d.result.map_err(|e| format!("{}: {e}", d.tool))?;
    let mut text = answer.text.clone();
    let save = a.text("save");
    if !save.is_empty() {
        let root = s.game.root().ok_or("a packed game has no folder to save into")?;
        let data = if save.ends_with(".rsmps.json") {
            mote_link::graph_of_link(&answer.text).ok_or_else(|| format!("the answer has no link with a graph:\n{}", answer.text))?.into_bytes()
        } else if let Some((_, d)) = answer.images.first() {
            d.clone()
        } else {
            answer.text.clone().into_bytes()
        };
        text = format!("{}\n{}", keep(&root, save, &data)?, answer.text);
    }
    // The agent sees pictures as PNG.
    let images = answer.images.into_iter().filter(|(t, _)| t == "image/png").enumerate().map(|(i, (_, d))| (format!("picture {}", i + 1), d)).collect();
    Ok(Reply { images, ..Reply::text(text) })
}

pub static COMMANDS: &[Command] = &[Command {
    tool: "project",
    name: "tools",
    doc: "Other programs on this computer, such as RSMPS for pictures, video and sound, Blender or Aseprite. Without `name`: which there are and which of their files become files of the game. With `name`: the tools of its MCP server, what one of them takes, or a call.",
    params: &[
        p("name", "string", "`rsmps` lists its tools, `rsmps.build_graph` describes one; with `args` it is called."),
        p("args", "map", "Parameters of the tool; {} for none."),
        p("save", "string", "File in the project for the answer: a picture, text, or as `.rsmps.json` the graph that RSMPS made, which is then rendered into the game."),
    ],
    example: r#"{"name": "rsmps.find_nodes", "args": {"query": "fire"}}"#,
    run: tools,
}];

pub(crate) fn told(o: &Outcome) -> String {
    format!("  {o}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tools_are_described_and_guessed() {
        let all = [json!({"name": "find_nodes", "description": "Search.\nMore", "inputSchema": {"type": "object"}})];
        assert_eq!(describe(&all, None).unwrap(), "find_nodes  Search.");
        assert!(describe(&all, Some("find_nodes")).unwrap().contains("More\nparameters: {\"type\":\"object\"}"));
        assert!(describe(&all, Some("find_node")).unwrap_err().contains("Did you mean `find_nodes`?"));
    }
}
