//! The conversation: messages with their moment, answers, and changes that are told, kept or
//! taken back.

use super::changes::{short, ChangeSet, State};
use super::link::Message;
use super::watch::{input_summary, near, point, position, scene_name};
use super::{commands, notes, Line, Playtest, Toast};
use crate::commands::Args;
use crate::expr::{Cx, Expr};
use crate::{Reply, Session};
use mote_runtime::Edit;
use serde_json::{json, Value as Json};

/// Changes this close together belong together, when Claude is not at work.
const TOGETHER: f64 = 3.0;
/// Automatic error reports for one message of the player; then a person has to look.
const REPORTS: u32 = 3;
/// How long a message waits for another agent that has shown itself before.
#[cfg(not(target_arch = "wasm32"))]
const PATIENCE: f64 = 20.0;

/// `talk.md` of a project: what Claude should know about the game, and from its lines `show: <expression>` the values
/// that go along with every message.
#[cfg(not(target_arch = "wasm32"))]
fn guide(root: &std::path::Path) -> (String, Vec<String>) {
    let text = std::fs::read_to_string(root.join("talk.md")).unwrap_or_default();
    let (show, rest): (Vec<&str>, Vec<&str>) = text.lines().filter(|l| !l.starts_with("ask:")).partition(|l| l.starts_with("show:"));
    (rest.join("\n").trim().into(), show.iter().map(|l| l[5..].trim().into()).collect())
}

/// Those values now. One that cannot be read says why, so that the file gets corrected.
fn shown(s: &mut Session) -> Vec<String> {
    #[cfg(not(target_arch = "wasm32"))]
    let list = s.game.root().map(|r| guide(&r).1).unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    let list: Vec<String> = vec![];
    list.into_iter().map(|t| {
        let v = Expr::parse(&t).and_then(|e| e.eval(&mut Cx::new(&mut s.game)));
        format!("{t} = {}", v.map_or_else(|e| format!("? ({e})"), |v| crate::show::value(&s.game.world, &v)))
    }).collect()
}

/// What a recorded test asks at the end: the lines `ask: <question>` of `talk.md`, or three of its own.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn questions(s: &Session) -> Vec<String> {
    let text = s.game.root().and_then(|r| std::fs::read_to_string(r.join("talk.md")).ok()).unwrap_or_default();
    let own: Vec<String> = text.lines().filter_map(|l| l.strip_prefix("ask:")).map(|q| q.trim().to_string()).filter(|q| !q.is_empty()).take(5).collect();
    if own.is_empty() {
        ["What was the best moment?", "What annoyed or confused you?", "What do you wish for?"].map(String::from).to_vec()
    } else {
        own
    }
}

/// The game at this moment in one line, for recorded tests: where, the player, what `talk.md` shows and what
/// the game's own `GetDebugText` says.
pub(super) fn values(s: &mut Session) -> String {
    let mut o = vec![];
    let w = &s.game.world;
    o.push(format!("scene {}{}", w.current_scene, if w.paused { " (paused)" } else { "" }));
    if let Some((p, at)) = super::watch::Watch::default().who(w).and_then(|p| Some((p, position(w, p)?))) {
        o.push(format!("{} at {}", crate::show::name(w, p), point(w, at)));
    }
    o.extend(shown(s));
    let w = &mut s.game.world;
    for id in w.node(w.root).children.clone() {
        let Some(host) = w.host() else { break };
        if w.get_node(id).is_some_and(|n| n.script_attached) && host.has_method(w, id, "GetDebugText") {
            if let Ok(v) = w.call(id, "GetDebugText", &[]) {
                o.extend(v.as_str().lines().map(str::to_string));
            }
        }
    }
    let mut o = o.join("; ");
    if o.len() > 600 {
        o.truncate(o.floor_char_boundary(600));
        o.push('…');
    }
    o
}

impl Playtest {
    // ------------------------------------------------------------ from the player

    pub(super) fn send(&mut self, s: &mut Session, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.live_edits(s);
        let moment = self.moment(s);
        self.line("player", text);
        self.notes.add(self.t, s.game.world.tick, "player", text);
        self.asked = text.into();
        self.open_set = None;
        self.link.reports = 0;
        self.link.trouble = None;
        self.link.queue.push_back(Message { text: text.into(), from_player: true, moment, picture: self.moment_shot, png: None, t: self.t });
        self.said.clear();
        self.ui.call("set_value", &["#say".into(), "".into()]);
        (self.target, self.under, self.inspecting) = (None, None, false);
        self.news.clear();
        if !self.pausing {
            self.close(s);
            self.toast("", "You", super::changes::cut(text, 90), "", 2.5);
        }
    }

    /// What a developer would want to know who looks over the player's shoulder.
    fn moment(&mut self, s: &mut Session) -> String {
        let shown = shown(s);
        let w = &s.game.world;
        let rate = w.settings.tick_rate as u64;
        let mut o = vec![format!("tick {} ({} into the session), scene {}{}", w.tick, notes::clock(self.t), w.current_scene, if w.paused { ", paused by the game itself" } else { "" })];
        if let Some((p, at)) = self.watch.who(w).and_then(|p| Some((p, position(w, p)?))) {
            let near = near(w, at, p).map(|n| format!(", nearest: {n}")).unwrap_or_default();
            o.push(format!("player: {} at {}{near}", crate::show::name(w, p), point(w, at)));
        }
        if let Some(t) = &self.target {
            o.push(format!("the player points at: {} ({}) {}", t.path, t.kind, t.values.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")));
        } else if let Some(u) = &self.under {
            o.push(format!("under the mouse: {u}"));
        }
        if !shown.is_empty() {
            o.push(format!("values: {}", shown.join("; ")));
        }
        o.push(format!("input, last 10 s: {}", input_summary(&s.game, 10 * rate)));
        let since = w.tick.saturating_sub(10 * rate);
        let mut events: Vec<String> = w.events.iter().rev().filter(|e| e.tick >= since.max(1) && matches!(e.kind, "signal" | "scene" | "spawn" | "free")).take(12).map(|e| format!("{} {} {} {}", e.tick, e.kind, e.node, e.detail).trim_end().to_string()).collect();
        if !events.is_empty() {
            events.reverse();
            o.push(format!("events: {}", events.join("; ")));
        }
        let seen: Vec<String> = self.notes.entries.iter().filter(|e| e.t > self.link.last && matches!(e.kind, "death" | "goal" | "odd" | "error" | "mark" | "rewind" | "stutter")).map(|e| format!("{} {}", e.tick, e.text)).collect();
        if !seen.is_empty() {
            o.push(format!("since the last message: {}", seen[seen.len().saturating_sub(12)..].join("; ")));
        }
        let changes: Vec<String> = self.changes.iter().filter(|c| c.t >= self.link.last).map(|c| format!("{} {} ({})", c.id, c.title(), c.state.name())).collect();
        if !changes.is_empty() {
            o.push(format!("changes since then: {}", changes.join("; ")));
        }
        o.extend(self.news.iter().map(|n| format!("note: {n}")));
        if let Some(m) = self.notes.marks.last() {
            o.push(format!("last mark: mark-{} at tick {}{}", m.id, m.tick, if m.note.is_empty() { String::new() } else { format!(" ({})", m.note) }));
        }
        self.link.last = self.t;
        o.join("\n")
    }

    /// The game speaks to Claude by itself, if Claude is there.
    pub(super) fn report(&mut self, s: &mut Session, text: String) {
        self.notes.add(self.t, s.game.world.tick, "error", text.clone());
        self.line("bad", super::changes::cut(&text, 300));
        #[allow(unused_mut)]
        let mut there = self.link.guest(self.t);
        #[cfg(not(target_arch = "wasm32"))]
        {
            there |= self.link.claude.process.is_some();
        }
        if !there || self.link.reports >= REPORTS {
            self.toast("bad", "", super::changes::cut(&text, 160), "", 7.0);
            return;
        }
        self.link.reports += 1;
        self.toast("bad", "", super::changes::cut(&text, 110), "Claude has been told", 5.0);
        let moment = self.moment(s);
        self.link.queue.push_back(Message { text: format!("After the last change:\n{text}"), from_player: false, moment, picture: None, png: None, t: self.t });
    }

    pub(super) fn error(&mut self, text: &str) {
        if self.t < self.errors_until && self.pending_errors.len() < 5 {
            self.pending_errors.push(text.into());
        }
    }
    /// Errors that follow a change, collected for a moment.
    pub(super) fn late_errors(&mut self, s: &mut Session) {
        if self.pending_errors.is_empty() || self.t < self.last_change + 0.7 {
            return;
        }
        let list = std::mem::take(&mut self.pending_errors);
        self.report(s, list.join("\n"));
    }

    // ------------------------------------------------------------ from Claude

    fn reply(&mut self, s: &mut Session, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.notes.add(self.t, s.game.world.tick, "claude", text);
        self.line("claude", text);
        if !self.open {
            let seconds = (3.0 + text.chars().count() as f64 / 14.0).min(16.0);
            self.toast("claude", "Claude", super::changes::cut(text, 320), "F1 answers", seconds);
        }
    }

    /// The turn is over: what Claude held is let go, and the next change starts a new set.
    fn turn_over(&mut self, s: &mut Session) {
        self.link.busy = None;
        self.turn_ended = self.t;
        self.writing.clear();
        self.go_on(s);
    }

    pub(super) fn talk(&mut self, s: &mut Session) {
        for m in &mut self.link.queue {
            if let Some(p) = m.picture.filter(|_| m.png.is_none()).and_then(|id| self.pictures.get(&id)) {
                m.png = Some(p.clone());
            }
        }
        if self.link.seen.is_some_and(|x| self.t - x > 600.0) {
            self.link.seen = None;
            self.link.busy = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.signs_in();
            self.deliver(s);
            self.listen(s);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = s;
            self.nobody();
        }
    }

    /// Without the program, an agent has to ask for the messages.
    fn nobody(&mut self) {
        if self.link.trouble.is_none() && !self.link.guest(self.t) && self.link.queue.front().is_some_and(|m| self.t - m.t > 3.0) {
            self.link.trouble = Some("Nobody is connected yet. Ask Claude Code to join this playtest: it calls playtest with op=wait and gets this message.".into());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn deliver(&mut self, s: &Session) {
        let Some(first) = self.link.queue.front() else { return };
        if !first.ready(self.t) || self.link.trouble.is_some() {
            return;
        }
        if self.link.guest(self.t) {
            if self.t - first.t < PATIENCE || !self.o.claude {
                return;
            }
            (self.link.seen, self.link.asked) = (None, None);
        }
        if !self.o.claude {
            return self.nobody();
        }
        self.start_claude(s);
        let Some(p) = &mut self.link.claude.process else { return };
        while self.link.queue.front().is_some_and(|m| m.ready(self.t)) {
            let m = self.link.queue.pop_front().unwrap();
            p.send(&m.body(), m.png.as_deref());
            self.link.claude.talked += m.from_player as usize;
            self.link.claude.sent.push(m);
            self.link.claude.stopping = false;
            self.link.busy = Some("thinking".into());
        }
    }

    /// Starting takes a second or two, so it begins when the chat opens, if a playtest was asked for.
    pub(super) fn prepare_claude(&mut self, s: &Session) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.o.claude && !self.o.quiet && self.link.trouble.is_none() && !self.link.guest(self.t) {
            self.start_claude(s);
        }
        let _ = s;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_claude(&mut self, s: &Session) {
        use super::claude::{ClaudeProcess, Config};
        let Some(root) = s.game.root().filter(|_| self.link.claude.process.is_none()) else { return };
        let me = self.store.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut notes = String::new();
        if let Some(last) = commands::sessions(&root).iter().rev().find(|n| **n != me) {
            let page = std::fs::read_to_string(super::folder(&root).join(last).join("notes.md")).unwrap_or_default();
            let open: Vec<&str> = page.lines().filter(|l| l.starts_with("- [ ]")).take(20).collect();
            notes = format!("\nThe playtest before this one ({last}; `playtest` op=report reads it): {}\n{}\n", commands::summary(&root, last), open.join("\n"));
        }
        let (about, _) = guide(&root);
        if !about.is_empty() {
            notes += &format!("\nAbout this game, from its talk.md:\n{about}\n");
        }
        let c = Config { root: &root, program: self.o.program.clone(), model: &self.o.model, resume: self.link.claude.session.as_deref(), notes };
        match ClaudeProcess::start(&c) {
            Ok(p) => self.link.claude.process = Some(p),
            Err(e) => self.trouble(e),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trouble(&mut self, e: super::claude::Trouble) {
        use super::claude::Trouble;
        let c = &mut self.link.claude;
        c.process = None;
        // What it had not answered is asked again.
        for m in std::mem::take(&mut c.sent).into_iter().rev() {
            self.link.queue.push_front(m);
        }
        self.link.busy = None;
        self.writing.clear();
        if let Trouble::Crashed(_) = e {
            c.crashes.retain(|t| self.t - t < 60.0);
            c.crashes.push(self.t);
            if c.crashes.len() == 2 {
                // Perhaps the old conversation is what it stumbles over.
                c.session = None;
            }
            if c.crashes.len() < 3 {
                return;
            }
        }
        self.link.signed_out = e == Trouble::Login;
        let text = e.advice();
        if !self.open && !self.link.queue.is_empty() {
            self.toast("bad", "", text.clone(), "F1 opens the chat", 9.0);
        }
        self.notes.add(self.t, self.tick, "error", text.clone());
        self.link.trouble = Some(text);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn listen(&mut self, s: &mut Session) {
        use super::claude::{activity, Said};
        let Some(p) = &mut self.link.claude.process else { return };
        for said in p.poll() {
            match said {
                Said::Session(id) => self.link.claude.session = Some(id),
                Said::Delta(t) => self.writing += &t,
                Said::Text(t) => self.writing = t,
                Said::Tool { name, input } => {
                    self.writing.clear();
                    self.link.busy = Some(activity(&name, &input));
                }
                Said::Done { text, error, more } => {
                    self.link.claude.crashes.clear();
                    if std::mem::take(&mut self.link.claude.stopping) {
                        self.line("info", "Stopped");
                    } else if error {
                        self.line("bad", format!("Claude could not finish: {text}"));
                        self.toast("bad", "", format!("Claude could not finish: {}", super::changes::cut(&text, 160)), "", 7.0);
                        self.notes.add(self.t, s.game.world.tick, "error", format!("Claude could not finish: {text}"));
                    } else {
                        self.reply(s, &text);
                    }
                    if more {
                        self.link.busy = Some("thinking".into());
                        self.writing.clear();
                    } else {
                        self.link.claude.sent.clear();
                        self.turn_over(s);
                    }
                }
                Said::Trouble(t) => return self.trouble(t),
            }
        }
    }

    pub(super) fn stop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(p) = &mut self.link.claude.process {
            p.interrupt();
            self.link.claude.stopping = true;
            self.link.busy = Some("stopping".into());
            return;
        }
        self.link.busy = None;
    }

    /// The button for a login that is missing or has run out.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn sign_in(&mut self) {
        use super::claude::SignIn;
        // Pressed twice, it starts from the beginning.
        self.link.claude.sign_in = None;
        match SignIn::start(self.o.program.clone()) {
            Ok(p) => {
                self.link.claude.sign_in = Some(p);
                self.link.trouble = Some("Sign in on the page that opens in your browser, then come back here. If no page opens, press Sign in once more.".into());
            }
            Err(e) => self.link.trouble = Some(e.advice()),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn signs_in(&mut self) {
        let Some(worked) = self.link.claude.sign_in.as_mut().and_then(|p| p.ended()) else { return };
        self.link.claude.sign_in = None;
        if worked {
            self.line("info", if self.link.queue.is_empty() { "Signed in" } else { "Signed in. Claude gets your message now" });
            self.try_again();
        } else {
            self.link.trouble = Some("The sign-in did not finish. Press Sign in to start it again, or run claude auth login in a terminal and then press Try again.".into());
        }
    }

    pub(super) fn try_again(&mut self) {
        self.link.trouble = None;
        self.link.signed_out = false;
        #[cfg(not(target_arch = "wasm32"))]
        self.link.claude.crashes.clear();
        for m in &mut self.link.queue {
            m.t = self.t;
        }
    }

    /// Ask for closing words. The server does not answer any more, so Claude has only its memory.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn farewell(&mut self) {
        use super::claude::Said;
        let c = &mut self.link.claude;
        let Some(p) = c.process.as_mut().filter(|_| c.talked > 0) else { return };
        if self.link.busy.is_some() {
            p.interrupt();
        }
        p.send(&format!("<game>\nThe player has closed the game; the session is over and the game's tools are gone. Do not use any tool. Write the summary for the top of the notes, in the player's language, plain text, at most 120 words: what was tried, what changed and why, how it felt to the player, what is left to do.\n\nTimeline:\n{}\n</game>", self.notes.to_json().as_array().into_iter().flatten().filter_map(Json::as_str).collect::<Vec<_>>().join("\n")), None);
        let start = std::time::Instant::now();
        let (mut text, mut done_at) = (String::new(), None::<f64>);
        loop {
            let now = start.elapsed().as_secs_f64();
            // An earlier turn may end first; the last one counts.
            if now > self.o.farewell || done_at.is_some_and(|t| now - t > 0.3 && (self.link.busy.is_none() || now - t > 4.0)) {
                break;
            }
            for said in p.poll() {
                match said {
                    Said::Done { text: t, error, more } => {
                        if !error {
                            text = t;
                        }
                        if done_at.is_some() {
                            self.link.busy = None;
                        }
                        done_at = (!more).then_some(now);
                    }
                    Said::Trouble(_) => done_at = Some(now - 9.0),
                    _ => {}
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !text.trim().is_empty() {
            self.notes.summary = text.trim().into();
        }
        c.process = None;
    }

    // ------------------------------------------------------------ changes

    pub(super) fn change_set(&mut self, s: &Session) -> &mut ChangeSet {
        // The last file of a turn may be noticed after its end.
        let claude = self.link.busy.is_some() || self.t - self.turn_ended < 1.5;
        let together = claude || self.t - self.last_change < TOGETHER;
        let i = self.open_set.filter(|_| together).and_then(|id| self.changes.iter().position(|c| c.id == id && c.state == State::Live)).unwrap_or_else(|| {
            let asked = if claude { self.asked.clone() } else { String::new() };
            let id = self.changes.len() + 1;
            self.changes.push(ChangeSet::new(id, self.t, s.game.world.tick, asked));
            self.open_set = Some(id);
            self.changes.len() - 1
        });
        &mut self.changes[i]
    }

    /// Say what the open set does now.
    pub(super) fn tell_change(&mut self, s: &Session) {
        self.last_change = self.t;
        self.errors_until = self.t + 3.0;
        let Some(c) = self.open_set.and_then(|id| self.changes.iter().find(|c| c.id == id)) else { return };
        let (id, lines) = (c.id, c.lines());
        let new: Vec<String> = lines.iter().filter(|l| !self.told.contains(&(id, l.to_string()))).cloned().collect();
        if new.is_empty() {
            return;
        }
        self.told.extend(new.iter().map(|l| (id, l.clone())));
        self.notes.add(self.t, s.game.world.tick, "change", short(&new, 6));
        if !self.lines.iter().any(|l| l.change == Some(id)) {
            self.lines.push(Line { kind: "change", text: String::new(), change: Some(id) });
        }
        self.toasts.retain(|t| t.change != Some(id));
        self.next_id += 1;
        self.toasts.push_back(Toast { id: self.next_id, kind: "change", from: "", text: short(&lines, 3), hint: "", until: self.t + 5.0, change: Some(id) });
    }

    /// Take in what agents changed in the running game.
    pub(super) fn live_edits(&mut self, s: &mut Session) {
        let list = s.game.take_applied();
        let mut told = false;
        for a in list {
            // The game saves by itself all the time, and tells the player in its own way.
            if matches!(a.edit, Edit::Saved { .. }) {
                continue;
            }
            // Trials that were taken back at once are no changes.
            if !s.game.recorded().1.get(&a.tick).is_some_and(|l| l.contains(&a.edit)) {
                continue;
            }
            let set = self.change_set(s);
            match a.edit {
                Edit::File { file, before, after, .. } => set.add_file(&file, before, after),
                Edit::Scripts { .. } => continue,
                _ => set.add_edit(a),
            }
            told = true;
        }
        if told {
            self.tell_change(s);
        }
    }

    fn find_set(&self, id: Option<usize>) -> Result<usize, String> {
        let list = || self.changes.iter().filter(|c| c.state != State::Undone).map(|c| format!("{} {}", c.id, c.title())).collect::<Vec<_>>().join("; ");
        match id {
            Some(id) => self.changes.iter().position(|c| c.id == id && c.state != State::Undone).ok_or_else(|| format!("no change {id} to take back. There are: {}", list())),
            None => self.changes.iter().rposition(|c| c.state == State::Live).ok_or_else(|| "there is no change to take back".into()),
        }
    }

    /// Take a set back. Nothing is touched when a later change builds on it.
    pub(super) fn undo(&mut self, s: &mut Session, id: Option<usize>, who: &str) -> Result<String, String> {
        self.live_edits(s);
        let i = self.find_set(id)?;
        let mut left: Vec<String> = vec![];
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = s.game.root().ok_or("a packed game cannot be changed")?;
            let now = |f: &str| std::fs::read(root.join(f)).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
            for f in &self.changes[i].files {
                if now(&f.file) != f.after && (f.before.is_some() || f.after.is_some()) {
                    let later: Vec<String> = self.changes[i + 1..].iter().filter(|c| c.state != State::Undone && c.files.iter().any(|x| x.file == f.file)).map(|c| c.id.to_string()).collect();
                    return Err(format!("{} was changed again after change {}{}", f.file, self.changes[i].id, if later.is_empty() { "; undo it in the file itself".into() } else { format!("; undo change {} first", later.last().unwrap()) }));
                }
            }
            for f in &self.changes[i].files {
                let to = root.join(&f.file);
                let r = match (&f.before, &f.after) {
                    (Some(b), _) => std::fs::write(&to, b),
                    (None, Some(_)) => std::fs::remove_file(&to),
                    (None, None) => {
                        left.push(format!("{} is not a text file and stays as it is", f.file));
                        continue;
                    }
                };
                r.map_err(|e| format!("{}: {e}", f.file))?;
                self.expected.push((f.file.clone(), f.before.clone()));
            }
        }
        let mut undoing = vec![];
        for a in self.changes[i].edits.iter().rev() {
            let e = match (&a.edit, &a.before) {
                (Edit::Set { node, prop, .. }, Some(b)) => Edit::Set { node: node.clone(), prop: prop.clone(), value: b.clone() },
                (Edit::Spawn { .. }, _) if a.result.is_string() => Edit::Free { node: a.result.as_str().unwrap().into() },
                (e, _) => {
                    left.push(match e {
                        Edit::Free { node } => format!("{node} comes back when the scene starts again"),
                        Edit::Reparent { node, .. } => format!("{node} stays where it was moved to"),
                        Edit::Call { method, .. } => format!("what {method}() did stays"),
                        Edit::Global { func, .. } => format!("what {func}() did stays"),
                        _ => "a signal cannot be taken back".into(),
                    });
                    continue;
                }
            };
            // The node may be gone by now, and its value with it.
            if s.game.edit(e.clone()).is_ok() {
                undoing.push(e);
            }
        }
        s.game.take_applied();
        let c = &mut self.changes[i];
        c.state = State::Undone;
        c.undoing = undoing;
        let (id, title) = (c.id, c.title());
        if self.open_set == Some(id) {
            self.open_set = None;
        }
        self.toasts.retain(|t| t.change != Some(id));
        self.notes.add(self.t, s.game.world.tick, "verdict", format!("{who} took change {id} back: {title}"));
        if who == "You" {
            self.news.push(format!("the player took change {id} back ({title}); do not make it again"));
        }
        self.toast("undone", "", format!("Undone: {title}"), "", 3.5);
        Ok(format!("change {id} is undone: {title}{}", if left.is_empty() { String::new() } else { format!(". But: {}", left.join("; ")) }))
    }

    /// Accept a set. Values that were only set live go into their scene files.
    pub(super) fn keep(&mut self, s: &mut Session, id: usize) -> Result<(), String> {
        self.live_edits(s);
        let i = self.find_set(Some(id))?;
        #[allow(unused_mut)]
        let mut only_now: Vec<String> = vec![];
        #[cfg(not(target_arch = "wasm32"))]
        for a in self.changes[i].edits.iter().map(|a| a.edit.clone()).collect::<Vec<_>>() {
            let Edit::Set { node, prop, value } = a else { continue };
            let saved = mote_runtime::resolve(&s.game.world, &node).and_then(|id| s.game.save_prop(id, &prop, Some(&value)));
            if saved.is_err() {
                only_now.push(format!("{} {prop}", node.rsplit('/').next().unwrap_or(&node)));
            }
        }
        for a in s.game.take_applied() {
            if let Edit::File { file, before, after, .. } = a.edit {
                if before != after {
                    self.changes[i].add_file(&file, before, after);
                }
            }
        }
        let c = &mut self.changes[i];
        c.state = State::Kept;
        let title = c.title();
        self.told.extend(c.lines().into_iter().map(|l| (id, l)));
        self.notes.add(self.t, s.game.world.tick, "verdict", format!("You kept change {id}: {title}"));
        self.news.push(format!("the player keeps change {id} ({title})"));
        if !only_now.is_empty() {
            let what = only_now.join(", ");
            self.line("info", format!("Only in this session, not in the project's files: {what}"));
            self.news.push(format!("these values exist only live, put them into the code or scene: {what}"));
        }
        Ok(())
    }

    // ------------------------------------------------------------ commands

    pub(super) fn status(&mut self, s: &mut Session) -> Json {
        self.live_edits(s);
        let mut cost: Vec<f64> = self.cost.iter().copied().collect();
        cost.sort_by(f64::total_cmp);
        let at = |q: f64| cost.get(((cost.len().max(1) - 1) as f64 * q) as usize).map_or(0.0, |x| (x * 1000.0).round() / 1000.0);
        #[allow(unused_mut)]
        let mut who = if self.link.guest(self.t) { "an agent with playtest_wait" } else { "nobody yet" };
        #[cfg(not(target_arch = "wasm32"))]
        if self.link.claude.process.is_some() {
            who = "the claude program of this game";
        }
        json!({
            "seconds": self.t.round(), "tick": s.game.world.tick, "scene": scene_name(&s.game.world.current_scene), "paused_by_player": self.held,
            "partner": who, "busy": self.link.busy, "trouble": self.link.trouble,
            "waiting_messages": self.link.queue.iter().map(|m| &m.text).collect::<Vec<_>>(),
            "marks": self.notes.marks.iter().map(|m| format!("mark-{} tick {} {} {}", m.id, m.tick, scene_name(&m.scene), m.note).trim_end().to_string()).collect::<Vec<_>>(),
            "changes": self.changes.iter().map(ChangeSet::json).collect::<Vec<_>>(),
            "open_points": self.notes.open_points(), "timeline": self.notes.to_json(),
            "overlay_ms": {"median": at(0.5), "p95": at(0.95), "max": at(1.0)},
        })
    }

    pub(super) fn wait(&mut self, s: &mut Session, limit: f64) -> Result<Reply, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.link.claude.process.is_some() && (self.link.busy.is_some() || !self.link.claude.sent.is_empty()) {
            return Err("messages reach the Claude that this game has started directly; the end of your turn is the answer".into());
        }
        self.link.trouble = None;
        if !self.link.queue.front().is_some_and(|m| m.ready(self.t)) {
            self.link.asked = Some(self.t);
            if self.link.seen.take().is_some() || self.link.busy.is_some() {
                self.turn_over(s);
            }
            return Ok(if s.waited >= limit { Reply::text("no message yet; the player is playing. Call playtest op=wait again.") } else { Reply::pending() });
        }
        (self.link.asked, self.link.seen) = (None, Some(self.t));
        let mut r = Reply::default();
        let mut text = vec![];
        while self.link.queue.front().is_some_and(|m| m.ready(self.t)) {
            let m = self.link.queue.pop_front().unwrap();
            text.push(m.body());
            r.images.extend(m.png.filter(|p| !p.is_empty()).map(|p| ("what the player saw".into(), p)));
        }
        self.open_set = None;
        self.link.busy = Some("thinking".into());
        r.body = text.join("\n\n").into();
        Ok(r)
    }

    pub(super) fn say(&mut self, s: &mut Session, text: &str, working: bool) -> Result<Reply, String> {
        if text.trim().is_empty() {
            return Err("`text` is empty; say one or two sentences".into());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let own = self.link.claude.process.is_some() && self.link.busy.is_some();
        #[cfg(target_arch = "wasm32")]
        let own = false;
        self.live_edits(s);
        self.reply(s, text);
        if !own {
            self.link.seen = Some(self.t);
            if working {
                self.link.busy = Some("working".into());
            } else {
                self.turn_over(s);
            }
        }
        Ok(Reply::text(if self.open { "shown in the chat" } else { "shown over the game" }))
    }

    pub(super) fn note(&mut self, s: &mut Session, a: &Args) -> Result<Reply, String> {
        let kind = commands::check_kind(a.text("kind"))?;
        let text = a.text("text").trim();
        if kind == "done" {
            let id = a.int("id").ok_or("`done` needs `id`, the number of the bug, wish or open point")?;
            let what = self.notes.settle(id.max(0) as usize)?;
            self.notes.add(self.t, s.game.world.tick, "note", format!("Settled: {what}"));
            return Ok(Reply::text(format!("{id} is settled: {what}")));
        }
        if text.is_empty() {
            return Err("`text` is empty; write one sentence".into());
        }
        if kind == "summary" {
            self.notes.summary = text.into();
            self.notes.dirty = true;
            return Ok(Reply::text("this is now the summary at the top of the notes"));
        }
        let id = self.notes.add(self.t, s.game.world.tick, kind, text);
        self.line("info", format!("{}: {text}", super::changes::human(kind)));
        Ok(Reply::text(format!("noted as {id}")))
    }
}
