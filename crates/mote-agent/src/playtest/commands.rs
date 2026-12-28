//! `playtest_*` commands: the door for agents, and for the Claude that plays along.

use super::notes::KINDS;
use super::Playtest;
use crate::commands::{p, Args, Command};
use crate::{Reply, Session};
#[cfg(not(target_arch = "wasm32"))]
use serde_json::json;

pub static COMMANDS: &[Command] = &[
    Command {
        name: "playtest_status",
        tool: "playtest",
        params: &[],
        doc: "What goes on in the playtest: who is connected, waiting messages, marks, changes with their ids, open points, recent timeline.",
        example: "{}",
        run: |s, _| with(s, |p, s| Ok(p.status(s).into())),
    },
    Command {
        name: "playtest_wait",
        tool: "playtest",
        params: &[p("timeout", "number", "Seconds to wait; 50 if left out.")],
        doc: "Get the player's next message with its moment and picture; waits until there is one. Then make the change, answer with op=say, and wait again. While you do this, messages come to you instead of the Claude that the game starts itself.",
        example: r#"{"timeout": 50}"#,
        run: |s, a| {
            let limit = a.num("timeout").unwrap_or(50.0).clamp(0.0, 600.0);
            with(s, |p, s| p.wait(s, limit))
        },
    },
    Command {
        name: "playtest_say",
        tool: "playtest",
        params: &[p("text", "string!", "One or two plain sentences in the player's language."), p("working", "bool", "true: you go on working on the same message.")],
        doc: "Say something to the player; it appears over the game.",
        example: r#"{"text": "Jumps go a third higher now. Try the gap again."}"#,
        run: |s, a| with(s, |p, s| p.say(s, a.text("text"), a.on("working"))),
    },
    Command {
        name: "playtest_note",
        tool: "playtest",
        params: &[p("kind", "string!", "summary, bug, wish, feeling, decision, open, note, or done."), p("text", "string", "One sentence; for `summary` a short paragraph."), p("id", "int", "With `done`: number of the bug, wish or open point that is settled.")],
        doc: "Write into the playtest's notes. Answers with the id of the note.",
        example: r#"{"kind": "bug", "text": "The player gets stuck on the edge of the second platform."}"#,
        run: |s, a| with(s, |p, s| p.note(s, a)),
    },
    Command {
        name: "playtest_undo",
        tool: "playtest",
        params: &[p("id", "int", "Number of the change; the last one if left out.")],
        doc: "Take a set of changes back, files and live values together.",
        example: "{}",
        run: |s, a| with(s, |p, s| p.undo(s, a.int("id").map(|i| i.max(0) as usize), "Claude").map(Reply::text)),
    },
    Command {
        name: "playtest_retry",
        tool: "playtest",
        params: &[p("mark", "int", "Number of the mark; the last one if left out.")],
        doc: "Put the player back to a marked moment, with all changes in force. Only when they want to try again.",
        example: "{}",
        run: |s, a| with(s, |p, s| p.retry(s, a.int("mark").map(|i| i.max(0) as usize)).map(Reply::text)),
    },
    Command {
        name: "playtest_report",
        tool: "playtest",
        params: &[
            p("session", "string", "Name of a session's folder, or `last`; without it, all sessions are listed."),
            p("from", "string", "Recorded tests: every line from this moment, as `1:20`."),
            p("to", "string", "Up to this moment; a minute after `from` if left out."),
            p("at", "string", "Recorded tests: the tick of this moment and how to see the game as it was."),
        ],
        doc: "Read the notes of earlier playtests, to build on them. A recorded test answers with a short summary first: what the player said and did, their answers at the end and pictures from random moments.",
        example: r#"{"session": "last"}"#,
        run: report,
    },
];

fn with(s: &mut Session, f: impl FnOnce(&mut Playtest, &mut Session) -> Result<Reply, String>) -> Result<Reply, String> {
    super::begin(s)?;
    let mut p = s.playtest.take().ok_or("nobody is playing with the chat; `mote play` has it behind F1, `mote play --playtest` from the start")?;
    let r = f(&mut p, s);
    s.playtest = Some(p);
    r
}

#[cfg(not(target_arch = "wasm32"))]
const REPORT: usize = 24_000;

fn report(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let session = a.text("session");
    #[cfg(target_arch = "wasm32")]
    {
        let _ = session;
        return with(s, |p, _| Ok(p.files().into()));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let root = s.game.root().ok_or("a packed game has no playtests folder")?;
        let all = sessions(&root);
        if all.is_empty() {
            return Ok(Reply::text("no playtests yet; they go into playtests/"));
        }
        if session.is_empty() {
            let rows: Vec<_> = all.iter().rev().map(|n| json!({"session": n, "summary": summary(&root, n)})).collect();
            return Ok(json!({ "sessions": rows }).into());
        }
        let name = if session == "last" { all.last().unwrap().as_str() } else { session };
        if !all.iter().any(|n| n == name) {
            return Err(format!("no session `{name}`. There are: {}", all.join(", ")));
        }
        let file = super::folder(&root).join(name);
        if file.join("actions.jsonl").is_file() {
            use super::digest;
            let (from, to, at) = (a.text("from"), a.text("to"), a.text("at"));
            return Ok(Reply::text(if !at.is_empty() {
                digest::at(&file, digest::seconds(at)?)
            } else if !from.is_empty() || !to.is_empty() {
                let from = if from.is_empty() { 0.0 } else { digest::seconds(from)? };
                digest::window(&file, from, if to.is_empty() { from + 60.0 } else { digest::seconds(to)? })
            } else if s.playtest.as_ref().is_some_and(|p| p.store.dir == file) {
                digest::summary(&file)
            } else {
                digest::write(&file)
            }));
        }
        // The present session is ahead of its file.
        let mut t = match &s.playtest {
            Some(p) if p.store.dir == file => p.page(),
            _ => std::fs::read_to_string(file.join("notes.md")).map_err(|e| format!("playtests/{name}/notes.md: {e}"))?,
        };
        if t.len() > REPORT {
            let cut = t.floor_char_boundary(REPORT);
            t.truncate(cut);
            t += &format!("\n… the rest is in playtests/{name}/notes.md");
        }
        Ok(Reply::text(format!("playtests/{name}/notes.md\n\n{t}")))
    }
}

/// Folder names, oldest first.
#[cfg(not(target_arch = "wasm32"))]
pub fn sessions(root: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(super::folder(root)).into_iter().flatten().flatten().filter(|e| e.path().join("notes.md").is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// First paragraph below the head.
#[cfg(not(target_arch = "wasm32"))]
pub fn summary(root: &std::path::Path, name: &str) -> String {
    let t = std::fs::read_to_string(super::folder(root).join(name).join("notes.md")).unwrap_or_default();
    t.split("\n\n").nth(2).unwrap_or("").trim().to_string()
}

pub fn check_kind(k: &str) -> Result<&'static str, String> {
    KINDS.iter().find(|x| **x == k).copied().ok_or_else(|| format!("`kind` must be one of {}, got `{k}`", KINDS.join(", ")))
}
