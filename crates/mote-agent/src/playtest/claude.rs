//! The `claude` program as a long-lived partner: messages go in and events come out as JSON
//! lines. It signs in with the login it already has. Threads do all reading and writing.

use serde_json::{json, Value as Json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;

pub const PROMPT: &str = include_str!("prompt.md");

/// Why there is no answer, and what helps.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    Missing,
    Login,
    Outdated(String),
    /// Ended without being asked to.
    Crashed(String),
}

impl Trouble {
    pub fn advice(&self) -> String {
        match self {
            Trouble::Missing => "Claude Code is not installed on this computer. Install it from claude.com/claude-code, sign in once by running claude in a terminal, then press Try again.".into(),
            Trouble::Login => "Claude is not signed in on this computer, or the sign-in has run out. Press Sign in and follow the page in your browser. Your message is kept and goes out by itself afterwards.".into(),
            Trouble::Outdated(e) => format!("This version of Claude Code is too old for playtesting ({e}). Run claude update in a terminal, then press Try again."),
            Trouble::Crashed(e) => format!("Claude stopped unexpectedly{}. Press Try again.", if e.is_empty() { String::new() } else { format!(" ({e})") }),
        }
    }
}

/// Words of `claude` that mean a missing or expired login. Not every version and not every kind of failure says so in a field.
fn signed_out(text: &str) -> bool {
    let t = text.to_lowercase();
    ["failed to authenticate", "auth login", "/login", "not logged in", "sign in again"].iter().any(|w| t.contains(w))
}

#[derive(Debug, PartialEq)]
pub enum Said {
    Session(String),
    /// More of the text that is being written.
    Delta(String),
    /// A finished piece of text.
    Text(String),
    Tool { name: String, input: Json },
    /// The turn has ended. `more`: another queued message is being worked on.
    Done { text: String, error: bool, more: bool },
    Trouble(Trouble),
}

pub struct Config<'a> {
    pub root: &'a Path,
    pub program: Option<PathBuf>,
    pub model: &'a str,
    /// Conversation to go on with after a crash.
    pub resume: Option<&'a str>,
    /// Added to the prompt: what earlier playtests left open.
    pub notes: String,
}

pub struct ClaudeProcess {
    child: Child,
    input: Option<mpsc::Sender<String>>,
    output: mpsc::Receiver<Out>,
    stderr: Vec<String>,
    ended: bool,
    asked: u32,
}

enum Out {
    Line(String),
    Error(String),
    End,
}

/// `MOTE_CLAUDE`, `PATH`, then where installers put it; programs started from a desktop icon
/// often have a short `PATH`.
pub fn find() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MOTE_CLAUDE") {
        return Some(p.into());
    }
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").iter().flat_map(std::env::split_paths).collect();
    if let Some(h) = std::env::var_os("HOME").or(std::env::var_os("USERPROFILE")).map(PathBuf::from) {
        dirs.extend([".local/bin", ".claude/local", "AppData/Roaming/npm", ".npm-global/bin"].map(|d| h.join(d)));
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    dirs.iter().flat_map(|d| names.iter().map(|n| d.join(n))).find(|p| p.is_file())
}

/// Ends a program and whatever it started: `claude.cmd` on Windows starts another one that would survive it.
fn kill(child: &mut Child) {
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = child.kill();
    let _ = child.wait();
}

/// The game may itself have been started from a Claude Code session.
fn on_its_own(cmd: &mut Command) {
    for k in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION"] {
        cmd.env_remove(k);
    }
}

/// `claude auth login`: it opens the browser and ends when the player has signed in there. On Windows it has a window
/// of its own, because it may ask for a code from the page.
pub struct SignIn(Child);

impl SignIn {
    pub fn start(program: Option<PathBuf>) -> Result<SignIn, Trouble> {
        let program = program.or_else(find).ok_or(Trouble::Missing)?;
        let mut cmd = Command::new(&program);
        cmd.args(["auth", "login"]);
        on_its_own(&mut cmd);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0000_0010);
        #[cfg(not(windows))]
        cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().map(SignIn).map_err(|e| Trouble::Crashed(format!("{}: {e}", program.display())))
    }
    /// Whether it worked, once it has ended.
    pub fn ended(&mut self) -> Option<bool> {
        match self.0.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => Some(status.success()),
            Err(_) => Some(false),
        }
    }
}

impl Drop for SignIn {
    fn drop(&mut self) {
        if self.ended().is_none() {
            kill(&mut self.0);
        }
    }
}

/// Files for `claude` in `.mote`: how to reach this game, and the role. The first holds the
/// token of the server, so only the user may read it.
fn prepare(c: &Config) -> Result<(PathBuf, PathBuf), String> {
    let dir = c.root.join(".mote");
    let live: Json = std::fs::read_to_string(dir.join("live.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut servers = json!({});
    if let (Some(url), Some(token)) = (live["url"].as_str(), live["token"].as_str()) {
        servers["mote"] = json!({"type": "http", "url": format!("{url}/mcp"), "headers": {"Authorization": format!("Bearer {token}")}});
    }
    let (config, prompt) = (dir.join("claude-mcp.json"), dir.join("claude-prompt.md"));
    let fail = |p: &Path| { let p = p.display().to_string(); move |e: std::io::Error| format!("{p}: {e}") };
    std::fs::create_dir_all(&dir).map_err(fail(&dir))?;
    let _ = std::fs::remove_file(&config);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&config).and_then(|mut f| f.write_all(json!({"mcpServers": servers}).to_string().as_bytes())).map_err(fail(&config))?;
    std::fs::write(&prompt, format!("{PROMPT}\n{}", c.notes)).map_err(fail(&prompt))?;
    Ok((config, prompt))
}

pub fn arguments(c: &Config, config: &Path, prompt: &Path) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--model", c.model,
        // Files inside the project and this game; no shell, no web, nobody to ask for more.
        "--restricted", "--strict-mcp-config", "--tools", "Read,Edit,Write,Glob,Grep", "--allowedTools", "mcp__mote", "--permission-mode", "acceptEdits", "--permission-prompts", "none",
    ].map(String::from).into();
    a.extend(["--mcp-config".into(), config.display().to_string(), "--append-system-prompt-file".into(), prompt.display().to_string()]);
    if let Some(r) = c.resume {
        a.extend(["--resume".into(), r.into()]);
    }
    a
}

impl ClaudeProcess {
    pub fn start(c: &Config) -> Result<ClaudeProcess, Trouble> {
        let program = c.program.clone().or_else(find).ok_or(Trouble::Missing)?;
        let (config, prompt) = prepare(c).map_err(Trouble::Crashed)?;
        let mut cmd = Command::new(&program);
        cmd.args(arguments(c, &config, &prompt)).current_dir(c.root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        on_its_own(&mut cmd);
        // A tool call may wait for a build.
        cmd.env("MCP_TOOL_TIMEOUT", "180000");
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        let mut child = cmd.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Trouble::Missing } else { Trouble::Crashed(format!("{}: {e}", program.display())) })?;
        let (tx, output) = mpsc::channel();
        let (out, err, mut stdin) = (child.stdout.take().unwrap(), child.stderr.take().unwrap(), child.stdin.take().unwrap());
        let etx = tx.clone();
        let errors = std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = etx.send(Out::Error(l));
            }
        });
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(Out::Line(l));
            }
            let _ = errors.join();
            let _ = tx.send(Out::End);
        });
        let (input, lines) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for l in lines {
                if stdin.write_all(l.as_bytes()).and_then(|()| stdin.write_all(b"\n")).and_then(|()| stdin.flush()).is_err() {
                    return;
                }
            }
        });
        Ok(ClaudeProcess { child, input: Some(input), output, stderr: vec![], ended: false, asked: 0 })
    }

    fn write(&self, j: Json) {
        if let Some(i) = &self.input {
            let _ = i.send(j.to_string());
        }
    }

    pub fn send(&mut self, text: &str, png: Option<&[u8]>) {
        let mut content = vec![json!({"type": "text", "text": text})];
        if let Some(p) = png.filter(|p| !p.is_empty()) {
            content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": crate::mcp::base64(p)}}));
        }
        self.write(json!({"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": null}));
    }

    /// Stop the present turn; the conversation goes on.
    pub fn interrupt(&mut self) {
        self.asked += 1;
        self.write(json!({"type": "control_request", "request_id": format!("mote-{}", self.asked), "request": {"subtype": "interrupt"}}));
    }

    pub fn poll(&mut self) -> Vec<Said> {
        let mut said = vec![];
        while let Ok(o) = self.output.try_recv() {
            match o {
                Out::Line(l) => said.extend(serde_json::from_str(&l).ok().iter().flat_map(understand)),
                Out::Error(l) => {
                    self.stderr.push(l);
                    if self.stderr.len() > 50 {
                        self.stderr.remove(0);
                    }
                }
                Out::End if !self.ended => {
                    self.ended = true;
                    let text = self.stderr.iter().rev().find(|l| !l.trim().is_empty()).cloned().unwrap_or_default();
                    let text = super::changes::cut(&text, 160);
                    said.push(Said::Trouble(if text.contains("unknown option") { Trouble::Outdated(text) } else if signed_out(&text) { Trouble::Login } else { Trouble::Crashed(text) }));
                }
                Out::End => {}
            }
        }
        said
    }

    /// Closing its input ends it; the rest is for the case that it hangs.
    fn stop(&mut self) {
        self.input = None;
        if self.ended {
            let _ = self.child.wait();
            return;
        }
        kill(&mut self.child);
    }
}

impl Drop for ClaudeProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One line of `--output-format stream-json`.
pub fn understand(j: &Json) -> Vec<Said> {
    let login = |j: &Json| j["error"] == "authentication_failed" || matches!(j["api_error"].as_str(), Some("no_credential" | "authentication_error"));
    // Work of helpers that Claude starts is not meant for the player.
    if !j["parent_tool_use_id"].is_null() {
        return vec![];
    }
    match j["type"].as_str() {
        Some("system") if j["subtype"] == "init" => j["session_id"].as_str().map(|s| Said::Session(s.into())).into_iter().collect(),
        Some("stream_event") => j["event"]["delta"]["text"].as_str().filter(|_| j["event"]["delta"]["type"] == "text_delta").map(|t| Said::Delta(t.into())).into_iter().collect(),
        Some("assistant") if login(j) => vec![],
        Some("assistant") => j["message"]["content"].as_array().into_iter().flatten().filter_map(|c| match c["type"].as_str()? {
            "text" => Some(Said::Text(c["text"].as_str()?.into())),
            "tool_use" => Some(Said::Tool { name: c["name"].as_str()?.into(), input: c["input"].clone() }),
            _ => None,
        }).collect(),
        Some("result") if login(j) => vec![Said::Trouble(Trouble::Login)],
        Some("result") => {
            let error = j["is_error"] == true || j["subtype"].as_str().is_some_and(|s| s.starts_with("error"));
            let text = j["result"].as_str().map(String::from).unwrap_or_else(|| j["errors"].as_array().into_iter().flatten().filter_map(Json::as_str).collect::<Vec<_>>().join("; "));
            if error && signed_out(&text) {
                return vec![Said::Trouble(Trouble::Login)];
            }
            vec![Said::Done { text, error, more: j["queued_turn_count"].as_u64().unwrap_or(0) > 0 }]
        }
        _ => vec![],
    }
}

/// What a tool call means, for the state line.
pub fn activity(name: &str, input: &Json) -> String {
    let file = || input["file_path"].as_str().or(input["path"].as_str()).and_then(|p| p.rsplit(['/', '\\']).next()).unwrap_or("files").to_string();
    let op = input["op"].as_str().unwrap_or("");
    match name.strip_prefix("mcp__mote__").unwrap_or(name) {
        "Read" => format!("reading {}", file()),
        "Edit" | "Write" => format!("changing {}", file()),
        "Glob" | "Grep" => "searching the project".into(),
        "edit" => "changing the running game".into(),
        "step" | "trace" => "trying it out".into(),
        "time" if op == "rewind" => "going back in time".into(),
        "time" => "comparing moments".into(),
        "screenshot" | "look" => "looking at the picture".into(),
        "tree" | "inspect" | "query" | "status" | "ui" => match input["node"].as_str().filter(|n| !n.is_empty()) {
            Some(n) => format!("looking at {}", n.rsplit('/').next().unwrap_or(n)),
            None => "looking at the game".into(),
        },
        "log" => "reading the log".into(),
        "api" => "looking something up".into(),
        "project" => "checking the project".into(),
        "playtest" if op == "note" => "taking notes".into(),
        "playtest" if op == "undo" => "taking a change back".into(),
        "playtest" => "reading the notes".into(),
        other => format!("using {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of `claude` 2.1.356; the login failure is a real one, shortened.
    #[test]
    fn stream_lines_are_understood() {
        let u = |s: &str| understand(&serde_json::from_str(s).unwrap());
        assert_eq!(u(r#"{"type":"system","subtype":"init","session_id":"abc","tools":[]}"#), [Said::Session("abc".into())]);
        assert_eq!(u(r#"{"type":"assistant","message":{"model":"<synthetic>","role":"assistant","content":[{"type":"text","text":"Not logged in · Please run /login"}]},"parent_tool_use_id":null,"error":"authentication_failed","api_error":"no_credential"}"#), []);
        assert_eq!(u(r#"{"type":"result","subtype":"success","is_error":true,"api_error":"no_credential","result":"Not logged in · Please run /login","queued_turn_count":0}"#), [Said::Trouble(Trouble::Login)]);
        assert_eq!(u(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}},"parent_tool_use_id":null}"#), [Said::Delta("Hi".into())]);
        assert_eq!(u(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{"}},"parent_tool_use_id":null}"#), []);
        assert_eq!(u(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["overloaded"]}"#), [Said::Done { text: "overloaded".into(), error: true, more: false }]);
        // A login that ran out, in the words a player got, without a field that says so.
        assert_eq!(u(r#"{"type":"result","subtype":"success","is_error":true,"result":"Failed to authenticate: this login reached its time limit and cannot be renewed. Run `claude auth login` to sign in again, or use `claude setup-token` and set CLAUDE_CODE_OAUTH_TOKEN for unattended jobs","queued_turn_count":0}"#), [Said::Trouble(Trouble::Login)]);
        // The same words in an answer mean nothing.
        assert!(matches!(u(r#"{"type":"result","subtype":"success","is_error":false,"result":"The button now says: sign in again"}"#)[..], [Said::Done { error: false, .. }]));
        assert_eq!(activity("Edit", &json!({"file_path": "/g/scripts/Player.cs"})), "changing Player.cs");
        assert_eq!(activity("mcp__mote__inspect", &json!({"node": "Level/Player"})), "looking at Player");
    }
}
