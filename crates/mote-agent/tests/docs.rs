//! `docs/AGENT_TOOLS.md` is written from the command table.
//! `MOTE_UPDATE_DOCS=1 cargo test -p mote-agent --test docs` renews it.

use mote_agent::{api, commands, mcp};
use serde_json::json;

const INTRO: &str = "\
# Tools for agents

Generated from the command table in `crates/mote-agent`; do not edit by hand.
`MOTE_UPDATE_DOCS=1 cargo test -p mote-agent --test docs` renews it.

One set of commands reaches a game in three ways:

- **MCP**: `mote mcp <project>`, as `.mcp.json` of every new project starts it. Commands are grouped
  into the tools below; `op` chooses one. While a window from `mote play` is open the tools act on
  that game, otherwise on one that runs without a window. When a window opens or closes they move
  over, and the next answer says so.
- **Shell**: `mote do <command> name=value ...`. The first call starts the game in the background and
  later calls continue it, because a process keeps the exact state, the recording and the compiled
  scripts; replaying a file of earlier calls would be slower with each one. It ends by itself after
  30 minutes, or with `mote stop`. With an open window the calls go there.
- **HTTP**: a running game listens on 127.0.0.1. `.mote/live.json` has its address and token.
  `POST /mcp` speaks MCP, `POST /call` takes `{\"cmd\": \"eval\", \"params\": {\"exprs\": \"tick\"}}`. Requests
  without the token, with a foreign `Host` or with an `Origin` are refused.

A headless game stands still between commands; only `step` and `trace` move it. In a window that is
running they wait while it plays on, unless `hold` stopped it. An answer begins with what changed
files did to the running game.
";

fn document() -> String {
    let mut out = INTRO.to_string();
    for t in mcp::tools() {
        let name = t["name"].as_str().unwrap();
        let list: Vec<_> = commands::commands().filter(|c| c.tool == name).collect();
        out += &format!("\n## {name}\n\n{}\n", t["description"].as_str().unwrap().lines().next().unwrap());
        for c in list {
            if c.name != name {
                out += &format!("\n### {}\n\n`op`: `{}`. {}\n", c.name, mcp::short(c), c.doc);
            } else if !c.doc.is_empty() {
                out += &format!("\n{}\n", c.doc);
            }
            if !c.params.is_empty() {
                out += "\n| parameter | type | |\n|---|---|---|\n";
                for p in c.params {
                    out += &format!("| `{}` | {}{} | {} |\n", p.name, p.kind(), if p.required() { ", required" } else { "" }, p.doc.replace('|', "\\|"));
                }
            }
            out += &format!("\n```json\n{}\n```\n", c.example);
        }
    }
    let api_args = |t: &str| commands::find("api").unwrap().args(json!({"topic": t})).unwrap();
    for (title, topic) in [("Input", "input"), ("Expressions", "expressions"), ("Tests", "tests")] {
        out += &format!("\n## {title}\n\n```text\n{}\n```\n", api::lookup(&api_args(topic), &[]).unwrap().show().trim_end());
    }
    out
}

#[test]
fn the_document_is_what_the_table_says() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/AGENT_TOOLS.md");
    let now = document();
    if std::env::var_os("MOTE_UPDATE_DOCS").is_some() {
        std::fs::write(file, &now).unwrap();
    }
    let there = std::fs::read_to_string(file).unwrap_or_default().replace("\r\n", "\n");
    assert!(there == now, "docs/AGENT_TOOLS.md is out of date; run `MOTE_UPDATE_DOCS=1 cargo test -p mote-agent --test docs`");
}
