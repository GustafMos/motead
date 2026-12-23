//! The way of a new project through the command line and MCP.

use serde_json::{json, Value as Json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const MOTE: &str = env!("CARGO_BIN_EXE_mote");

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("mote-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }
    /// Run in the project; `Err` has what went to stderr too.
    fn mote(&self, args: &[&str]) -> Result<String, String> {
        let o = Command::new(MOTE).args(args).current_dir(&self.0).output().unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if o.status.success() { Ok(text) } else { Err(text) }
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        if self.0.is_dir() {
            let _ = self.mote(&["stop"]);
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn create(name: &str, template: &str) -> Dir {
    let d = Dir::new(name);
    let o = Command::new(MOTE).args(["new", d.0.to_str().unwrap(), "--template", template]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    d
}

#[test]
fn every_template_is_free_of_problems_and_passes_its_tests() {
    for t in ["2d", "3d", "ui", "empty"] {
        let d = create(t, t);
        let c = d.mote(&["check"]).unwrap_or_else(|e| panic!("{t}: {e}"));
        assert!(c.contains("0 errors, 0 warnings"), "{t}: {c}");
        d.mote(&["test"]).unwrap_or_else(|e| panic!("{t}: {e}"));
        let guide = std::fs::read_to_string(d.0.join("CLAUDE.md")).unwrap();
        assert!(guide.lines().count() < 80 && !guide.contains("{TITLE}"));
        let mcp: Json = serde_json::from_str(&std::fs::read_to_string(d.0.join(".mcp.json")).unwrap()).unwrap();
        assert_eq!(mcp["mcpServers"]["mote"]["args"][0], "mcp");
    }
}

#[test]
fn a_folder_with_files_is_left_alone_and_failures_are_exit_codes() {
    let d = create("taken", "empty");
    let main = d.0.join("main.scene");
    std::fs::write(&main, "[Node] Mine\n  scrpt = \"Main\"\n").unwrap();
    assert!(!Command::new(MOTE).args(["new", d.0.to_str().unwrap()]).output().unwrap().status.success());
    assert!(std::fs::read_to_string(&main).unwrap().contains("Mine"));
    let e = d.mote(&["check"]).unwrap_err();
    assert!(e.contains("main.scene:2") && e.contains("`script`"), "{e}");
    assert!(d.mote(&["test"]).is_err());
}

#[test]
fn calls_in_a_row_go_on_with_the_same_game() {
    let d = create("row", "2d");
    let t = d.mote(&["do", "step", "right 30"]).unwrap();
    assert!(t.starts_with("tick 0 -> 30"), "{t}");
    let t = d.mote(&["do", "step", "wait 5"]).unwrap();
    assert!(t.starts_with("tick 30 -> 35"), "{t}");
    d.mote(&["do", "set", "Player.speed=500"]).unwrap();
    assert_eq!(d.mote(&["do", "eval", "Player.speed"]).unwrap().trim(), "500");
    // The names that replies and MCP use work here too.
    d.mote(&["do", "time", "op=rewind", "to=start"]).unwrap();
    assert_eq!(d.mote(&["do", "eval", "tick", "Player.speed"]).unwrap().trim(), "tick = 0\nPlayer.speed = 320");
    assert!(d.mote(&["do", "stepp"]).unwrap_err().contains("`step`"));
    d.mote(&["stop"]).unwrap();
    assert_eq!(d.mote(&["do", "eval", "tick"]).unwrap().trim(), "0");
}

#[test]
fn mcp_works_over_stdio() {
    let d = create("stdio", "2d");
    let mut p = Command::new(MOTE).args(["mcp", "."]).current_dir(&d.0).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut to, mut from) = (p.stdin.take().unwrap(), BufReader::new(p.stdout.take().unwrap()));
    let mut ask = |m: Json| {
        writeln!(to, "{m}").unwrap();
        let mut l = String::new();
        from.read_line(&mut l).unwrap();
        serde_json::from_str::<Json>(&l).unwrap_or_else(|e| panic!("{e}: {l}"))
    };
    let r = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}));
    assert_eq!(r["result"]["serverInfo"]["name"], "mote");
    let r = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "step", "arguments": {"input": "right 30", "shot": true}}}));
    let c = r["result"]["content"].as_array().unwrap();
    assert!(c.iter().any(|c| c["type"] == "text" && c["text"].as_str().unwrap().starts_with("tick 0 -> 30")), "{r}");
    assert!(c.iter().any(|c| c["type"] == "image" && c["mimeType"] == "image/png"));
    let r = ask(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "edit", "arguments": {"op": "set", "changes": {"Player.sped": 1}}}}));
    assert_eq!(r["result"]["isError"], true);
    drop(to);
    assert!(p.wait().unwrap().success());
}
