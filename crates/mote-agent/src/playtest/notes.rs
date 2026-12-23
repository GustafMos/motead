//! The record of a playtest: every entry goes into `session.jsonl` at once, and `notes.md` is
//! written anew from all of them, to be read by people.

use super::changes::{ChangeSet, State};
use serde_json::{json, Value as Json};

#[derive(Clone, Debug)]
pub struct Entry {
    /// Seconds since the playtest began.
    pub t: f64,
    pub tick: u64,
    /// `player claude change mark scene death goal odd error stutter bug wish feeling decision
    /// open note rewind verdict`
    pub kind: &'static str,
    pub text: String,
    /// Bugs, wishes and open points can be settled by this number.
    pub id: usize,
    pub done: bool,
}

pub struct Mark {
    pub id: usize,
    pub t: f64,
    pub tick: u64,
    pub scene: String,
    pub note: String,
    pub shot: Option<String>,
}

#[derive(Default)]
pub struct Notes {
    pub title: String,
    pub started: String,
    pub entries: Vec<Entry>,
    pub marks: Vec<Mark>,
    pub summary: String,
    /// Entries already in `session.jsonl`.
    written: usize,
    /// Something changed since `notes.md` was made.
    pub dirty: bool,
}

pub const KINDS: &[&str] = &["summary", "bug", "wish", "feeling", "decision", "open", "note", "done"];

/// Facts for the top of the page, worked out when it is written.
pub struct Facts {
    pub seconds: f64,
    pub scenes: Vec<(String, f64, u32, u32)>,
    pub deaths: u32,
    pub hard: Vec<String>,
    pub frames: String,
    pub errors: Vec<(String, u32)>,
    pub takes: usize,
}

pub fn clock(t: f64) -> String {
    let s = t.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
pub fn count(n: usize, one: &str) -> String {
    match n {
        0 => format!("no {one}s"),
        1 => format!("one {one}"),
        n => format!("{n} {one}s"),
    }
}

/// Text of others must not turn into headings or pictures.
fn safe(s: &str) -> String {
    let s = s.replace(['\r', '\n'], " ").replace("![", "! [").replace('<', "&lt;");
    s.trim().to_string()
}

impl Notes {
    /// `name` is that of the folder, `2026-05-01_18-30-00`.
    pub fn new(title: &str, name: &str) -> Notes {
        let started = name.split_once('_').map_or(name.to_string(), |(day, time)| format!("{day} {}", time.replacen('-', ":", 1).split('-').next().unwrap_or("")));
        Notes { title: title.into(), started, ..Default::default() }
    }

    pub fn add(&mut self, t: f64, tick: u64, kind: &'static str, text: impl Into<String>) -> usize {
        let id = self.entries.len() + 1;
        self.entries.push(Entry { t, tick, kind, text: text.into(), id, done: false });
        self.dirty = true;
        id
    }

    /// Lines for `session.jsonl` that are not there yet.
    pub fn new_lines(&mut self) -> String {
        let out = self.entries[self.written..].iter().map(|e| json!({"t": (e.t * 100.0).round() / 100.0, "tick": e.tick, "kind": e.kind, "text": e.text, "id": e.id}).to_string() + "\n").collect();
        self.written = self.entries.len();
        out
    }

    pub fn settle(&mut self, id: usize) -> Result<String, String> {
        let list = self.open_points();
        match self.entries.iter_mut().find(|e| e.id == id && matches!(e.kind, "bug" | "wish" | "open")) {
            Some(e) => {
                e.done = true;
                self.dirty = true;
                Ok(e.text.clone())
            }
            None => Err(format!("no bug, wish or open point has the id {id}. There are: {}", if list.is_empty() { "none".into() } else { list.join("; ") })),
        }
    }

    pub fn open_points(&self) -> Vec<String> {
        self.entries.iter().filter(|e| !e.done && matches!(e.kind, "bug" | "wish" | "open")).map(|e| format!("{} {}: {}", e.id, e.kind, e.text)).collect()
    }

    /// A summary from the data alone.
    pub fn plain_summary(&self, f: &Facts, changes: &[ChangeSet]) -> String {
        let n = |k: &str| self.entries.iter().filter(|e| e.kind == k).count();
        let mut s = format!("{} of play", if f.seconds < 90.0 { format!("{:.0} seconds", f.seconds) } else { format!("{:.0} minutes", f.seconds / 60.0) });
        if f.deaths > 0 {
            s += &format!(", {}", count(f.deaths as usize, "failure"));
        }
        s += ".";
        if let Some(h) = f.hard.first() {
            s += &format!(" Hardest place: {h}.");
        }
        let live = changes.iter().filter(|c| c.state != State::Undone).count();
        if !changes.is_empty() {
            s += &format!(" {} made", count(changes.len(), "change"));
            s += &match changes.len() - live { 0 => ".".to_string(), u => format!(", {u} of them undone.") };
        }
        let open = self.open_points().len();
        if n("bug") + n("wish") + open > 0 {
            s += &format!(" Noted: {}, {}; {} open.", count(n("bug"), "bug"), if n("wish") == 1 { "one wish".into() } else { format!("{} wishes", n("wish")) }, if open == 1 { "one is".into() } else { format!("{open} are") });
        }
        if !f.errors.is_empty() {
            s += &format!(" The game reported {}.", count(f.errors.len(), "error"));
        }
        s
    }

    pub fn page(&self, f: &Facts, changes: &[ChangeSet]) -> String {
        let mut o = format!("# Playtest of {}\n\n{} · {} · {}\n\n", safe(&self.title), self.started, clock(f.seconds), f.frames);
        let summary = if self.summary.is_empty() { self.plain_summary(f, changes) } else { self.summary.trim().replace('<', "&lt;") };
        o += &format!("{summary}\n");
        let mut list = |head: &str, kinds: &[&str]| {
            let rows: Vec<&Entry> = self.entries.iter().filter(|e| kinds.contains(&e.kind)).collect();
            if !rows.is_empty() {
                o += &format!("\n## {head}\n\n");
                for e in rows {
                    let boxed = matches!(e.kind, "bug" | "wish" | "open");
                    let mark = if !boxed { "" } else if e.done { "[x] " } else { "[ ] " };
                    o += &format!("- {mark}{} <sub>{} · #{}</sub>\n", safe(&e.text), clock(e.t), e.id);
                }
            }
        };
        list("Open points", &["open"]);
        list("Bugs", &["bug"]);
        list("Wishes", &["wish"]);
        list("How it felt", &["feeling"]);
        list("Decisions", &["decision"]);
        if !changes.is_empty() {
            o += "\n## Changes\n\n";
            for c in changes {
                let tag = if c.state == State::Live { "" } else { c.state.name() };
                o += &format!("**{}. {}**{} <sub>{}</sub>\n", c.id, safe(&c.title()), if tag.is_empty() { String::new() } else { format!(" ({tag})") }, clock(c.t));
                if !c.asked.is_empty() {
                    o += &format!("asked: “{}”\n", safe(&super::changes::cut(&c.asked, 160)));
                }
                let d = c.diff();
                o += &if d.is_empty() { "\n".to_string() } else { format!("\n```diff\n{}\n```\n\n", d.replace("```", "'''")) };
            }
        }
        if !self.marks.is_empty() {
            o += "\n## Marked moments\n\n";
            for m in &self.marks {
                o += &format!("### Mark {} · {} · {}\n\n{}", m.id, clock(m.t), super::watch::scene_name(&m.scene), if m.note.is_empty() { String::new() } else { format!("{}\n\n", safe(&m.note)) });
                if let Some(s) = &m.shot {
                    o += &format!("![Mark {}]({s})\n\n", m.id);
                }
            }
        }
        let odd: Vec<&Entry> = self.entries.iter().filter(|e| e.kind == "odd" && !e.text.starts_with("Failed")).collect();
        if f.scenes.len() > 1 || f.deaths > 0 || f.takes > 0 || !odd.is_empty() {
            o += "\n## What the numbers say\n\n";
            if f.scenes.len() > 1 || f.deaths > 0 {
                o += "| Scene | Time | Failures | Visits |\n|---|---|---|---|\n";
                for (n, t, d, v) in &f.scenes {
                    o += &format!("| {} | {} | {d} | {v} |\n", safe(n), clock(*t));
                }
                o += "\n";
            }
            f.hard.iter().for_each(|h| o += &format!("- Failed {}\n", safe(h)));
            odd.iter().for_each(|e| o += &format!("- {} <sub>{}</sub>\n", safe(&e.text), clock(e.t)));
            if f.takes > 0 {
                o += &format!("- Went back in time and played on differently {}; the attempts are in `takes/`\n", if f.takes == 1 { "once".into() } else { format!("{} times", f.takes) });
            }
        }
        if !f.errors.is_empty() {
            o += "\n## Errors\n\n";
            f.errors.iter().for_each(|(m, n)| o += &format!("- {}{}\n", safe(m), if *n > 1 { format!(" (×{n})") } else { String::new() }));
        }
        o += "\n## Timeline\n\n";
        for e in &self.entries {
            let text = safe(&e.text);
            let line = match e.kind {
                "player" => format!("**You:** {text}"),
                "claude" => format!("**Claude:** {text}"),
                "change" => format!("*Changed:* {text}"),
                "verdict" => format!("*{text}*"),
                "mark" => format!("⚑ {text}"),
                "scene" | "goal" | "rewind" | "note" | "odd" => text,
                "death" => format!("✕ {text}"),
                "error" => format!("⚠ {text}"),
                "stutter" => format!("Stutter: {text}"),
                k => format!("{}: {text}", super::changes::human(k)),
            };
            o += &format!("- `{}` {line}\n", clock(e.t));
        }
        o = o.replace("\n\n\n", "\n\n");
        o += "\n<sub>`replay.json` repeats the session exactly, with the files as they were at each moment; `mote replay load <this folder>/replay.json` opens it. `session.jsonl` has every entry with its tick.</sub>\n";
        o
    }

    pub fn to_json(&self) -> Json {
        json!(self.entries.iter().rev().take(40).rev().map(|e| format!("{} {} {}: {}", clock(e.t), e.tick, e.kind, e.text)).collect::<Vec<_>>())
    }
}
