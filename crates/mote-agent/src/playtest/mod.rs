//! Live playtesting: a person plays, talks to Claude over the running game, sees changes
//! arrive, marks and repeats moments, and everything ends up in `playtests/<date>/`.
//! For people: `docs/PLAYTEST.md`.
//!
//! The host calls [`Playtest`] around its loop. `talk` moves messages between the player and
//! [`link`] ([`claude`] or another agent), `watch` notices things, [`changes`] tells and undoes,
//! `notes` and `store` write. The game's state never contains any of this.

pub mod changes;
#[cfg(not(target_arch = "wasm32"))]
pub mod claude;
mod commands;
#[cfg(not(target_arch = "wasm32"))]
pub mod digest;
mod link;
mod notes;
pub(crate) mod overlay;
#[cfg(not(target_arch = "wasm32"))]
mod record;
#[cfg(not(target_arch = "wasm32"))]
pub mod speech;
mod store;
mod talk;
mod time;
mod watch;

pub use commands::COMMANDS;

use crate::Session;
use changes::{ChangeSet, State};
use link::Link;
use mote_core::draw::DrawList;
use mote_core::glam::Vec4;
use mote_core::input::InputEvent;
use mote_core::{NodeId, Value};
use mote_render::Renderer;
use mote_runtime::Course;
use mote_text::TextEngine;
use notes::{Facts, Notes};
use overlay::{Act, Overlay};
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use store::{Job, Store};
use watch::{Watch, What};

#[derive(Clone, Debug)]
pub struct PlaytestOptions {
    /// Start the installed `claude` program when the player writes. Other agents can take part
    /// with `playtest_wait` either way.
    pub claude: bool,
    /// Path of that program, if it is not to be searched.
    pub program: Option<std::path::PathBuf>,
    pub model: String,
    /// Name of the session's folder; the local date and time if empty.
    pub name: String,
    /// Longest time that closing waits for Claude's summary, in seconds.
    pub farewell: f64,
    /// Nobody asked for a playtest yet: no greeting, `claude` starts only with the first message, and
    /// a session in which nothing was said, marked or changed leaves no notes.
    pub quiet: bool,
    /// A recorded test from the first moment: every action, values and pictures at random moments on one
    /// clock, and a few questions when the player leaves. See `record.rs`.
    pub record: bool,
    /// The recorded test has the player's voice too.
    pub mic: bool,
    /// Longest time between two of the pictures at random moments, in seconds; they come after a third of it at
    /// the earliest.
    pub pictures: f64,
}

impl Default for PlaytestOptions {
    fn default() -> Self {
        PlaytestOptions { claude: true, program: None, model: "claude-opus-5-6".into(), name: String::new(), farewell: 20.0, quiet: false, record: false, mic: true, pictures: 60.0 }
    }
}

impl PlaytestOptions {
    /// For a chat that waits behind F1 in plain play. None without a `claude` program, or when the game uses F1.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn chat(root: &std::path::Path) -> Option<PlaytestOptions> {
        // A broken mote.toml is reported when the game opens.
        let settings = mote_core::Settings::parse(&std::fs::read_to_string(root.join("mote.toml")).ok()?).ok()?;
        let used = settings.input.values().flatten().any(|b| b == "key:F1");
        (!used && claude::find().is_some()).then(|| PlaytestOptions { quiet: true, ..Default::default() })
    }
}

static KEPT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Playtests of this process are written into this folder instead of `playtests` in the project.
pub fn keep_in(folder: std::path::PathBuf) {
    let _ = KEPT.set(folder);
}

/// Where the playtests of a project are.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn folder(root: &std::path::Path) -> std::path::PathBuf {
    KEPT.get().cloned().unwrap_or_else(|| root.join("playtests"))
}

/// Begin the playtest that waits in `Session::chat`, if there is one.
pub fn begin(s: &mut Session) -> Result<(), String> {
    if let (Some(o), None) = (s.chat.clone(), &s.playtest) {
        s.playtest = Some(Box::new(Playtest::new(s, o)?));
        s.chat = None;
    }
    Ok(())
}

/// A line of the conversation.
struct Line {
    kind: &'static str,
    text: String,
    change: Option<usize>,
}

struct Toast {
    id: u64,
    kind: &'static str,
    from: &'static str,
    text: String,
    hint: &'static str,
    until: f64,
    /// The set that it tells of.
    change: Option<usize>,
}

/// An object that the player points at.
struct Target {
    node: NodeId,
    path: String,
    kind: String,
    values: Vec<(String, String)>,
    /// On screen, in design pixels.
    rect: Option<Vec4>,
}

/// What a picture was taken for.
enum Shot {
    Mark(usize),
    Message,
    /// At a moment that nobody chose, into the named file.
    Random(String),
}

struct Rewind {
    since: f64,
    next: f64,
    from: u64,
}

struct Saved {
    id: usize,
    course: Course,
}

/// Lives in `Session::playtest`. The host takes it out while it calls it:
/// `let mut p = session.playtest.take(); p.update(&mut session, dt); session.playtest = p;`
pub struct Playtest {
    o: PlaytestOptions,
    ui: Overlay,
    store: Store,
    notes: Notes,
    watch: Watch,
    link: Link,
    changes: Vec<ChangeSet>,
    /// The set that further changes belong to.
    open_set: Option<usize>,
    /// Lines of sets that the notes have.
    told: BTreeSet<(usize, String)>,
    /// What the player last asked for.
    asked: String,
    /// Seconds since the start, in real time.
    t: f64,
    tick: u64,

    // What the overlay shows.
    open: bool,
    /// The chat has been opened, so its other keys are the tools' too.
    engaged: bool,
    #[cfg(not(target_arch = "wasm32"))]
    rec: Option<record::Recording>,
    /// The questions at the end are on screen, and whether they are done with.
    form: bool,
    left: bool,
    questions: Vec<String>,
    answers: Vec<String>,
    rating: u64,
    noting: Option<usize>,
    inspecting: bool,
    target: Option<Target>,
    /// Name of the node below the mouse when the chat opened.
    under: Option<String>,
    lines: Vec<Line>,
    writing: String,
    said: String,
    toasts: VecDeque<Toast>,
    banner: Option<(String, f64)>,
    help_until: f64,
    pausing: bool,

    // Pictures: the next frame is drawn without overlay, then read.
    shots: Vec<(u64, Shot)>,
    clean: bool,
    next_id: u64,
    pictures: BTreeMap<u64, Vec<u8>>,
    moment_shot: Option<u64>,

    // Input and time.
    mouse: (f32, f32),
    /// Keys and buttons that were pressed for the game and are still down.
    down: BTreeMap<String, InputEvent>,
    hot: BTreeSet<String>,
    inject: Vec<InputEvent>,
    select: bool,
    swallow_text: bool,
    rewind: Option<Rewind>,
    /// Time travel is followed by a short moment to get ready.
    resume_at: f64,
    held: bool,
    /// An agent holds the game, not the player.
    foreign_hold: bool,
    /// Someone else held the game before.
    held_before: bool,
    saved: Vec<Saved>,
    marked_at: f64,

    // Notes about the session.
    /// What the player did about changes, told to Claude with the next message.
    news: Vec<String>,
    /// Texts that an undo has written, which are not new changes.
    expected: Vec<(String, Option<String>)>,
    last_change: f64,
    turn_ended: f64,
    errors_until: f64,
    pending_errors: Vec<String>,
    replay_at: f64,
    takes: usize,
    page_at: f64,
    calm_from: f64,
    frames: Vec<f32>,
    stutters: Vec<(f64, f32)>,
    /// Milliseconds that the playtest itself took, by frame.
    pub cost: VecDeque<f64>,
    spent: f64,
    clock: fn() -> f64,
}

impl Playtest {
    pub fn new(s: &mut Session, o: PlaytestOptions) -> Result<Playtest, String> {
        let settings = s.game.world.settings.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let (store, name) = {
            let root = s.game.root().ok_or("a playtest needs a project folder, not a pack")?;
            let base = if o.name.is_empty() { chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string() } else { o.name.clone() };
            let mut name = base.clone();
            for n in 2.. {
                if !folder(&root).join(&name).exists() {
                    break;
                }
                name = format!("{base}_{n}");
            }
            (Store::new(folder(&root).join(&name))?, name)
        };
        #[cfg(target_arch = "wasm32")]
        let (store, name) = (Store::default(), o.name.clone());
        let mut p = Playtest {
            ui: Overlay::new(s.game.text.clone(), overlay::TALK)?,
            store,
            notes: Notes::new(&settings.name, &name),
            watch: Watch::default(),
            link: Link::default(),
            changes: vec![],
            open_set: None,
            told: BTreeSet::new(),
            asked: String::new(),
            t: 0.0,
            open: false,
            engaged: false,
            #[cfg(not(target_arch = "wasm32"))]
            rec: None,
            form: false,
            left: false,
            questions: vec![],
            answers: vec![],
            rating: 0,
            noting: None,
            inspecting: false,
            target: None,
            under: None,
            lines: vec![],
            writing: String::new(),
            said: String::new(),
            toasts: VecDeque::new(),
            banner: None,
            help_until: if o.quiet { 0.0 } else { 9.0 },
            pausing: false,
            shots: vec![],
            clean: false,
            next_id: 1,
            pictures: BTreeMap::new(),
            moment_shot: None,
            mouse: (0.0, 0.0),
            down: BTreeMap::new(),
            hot: BTreeSet::new(),
            inject: vec![],
            select: false,
            swallow_text: false,
            rewind: None,
            resume_at: 0.0,
            held: false,
            foreign_hold: false,
            held_before: false,
            saved: vec![],
            marked_at: f64::NEG_INFINITY,
            news: vec![],
            expected: vec![],
            last_change: f64::NEG_INFINITY,
            turn_ended: f64::NEG_INFINITY,
            tick: s.game.world.tick,
            errors_until: 0.0,
            pending_errors: vec![],
            replay_at: 60.0,
            takes: 0,
            page_at: 0.0,
            calm_from: 3.0,
            frames: vec![],
            stutters: vec![],
            cost: VecDeque::new(),
            spent: 0.0,
            clock: s.game.options.clock,
            o,
        };
        p.load_settings(s);
        #[cfg(not(target_arch = "wasm32"))]
        if p.o.record {
            let off = s.game.root().and_then(|r| std::fs::read_to_string(r.join(".mote/playtest.json")).ok()).and_then(|t| serde_json::from_str::<Json>(&t).ok()).is_some_and(|j| j["mic_off"] == true);
            p.rec = Some(record::Recording::new(s, p.o.mic && !off, p.o.pictures));
            p.help_until = 0.0;
            p.questions = talk::questions(s);
            p.answers = vec![String::new(); p.questions.len()];
            p.banner(if p.o.mic && !off { "This test is recorded: your actions and your voice. F10 turns the microphone off." } else { "This test is recorded: your actions, no voice. F10 turns the microphone on." }, 8.0);
        }
        s.game.take_applied();
        s.game.take_abandoned();
        p.store.put(Job::Append("session.jsonl".into(), json!({"game": settings.name, "version": settings.version, "started": p.notes.started, "tick": s.game.world.tick, "rate": s.game.world.settings.tick_rate}).to_string() + "\n"));
        Ok(p)
    }

    fn load_settings(&mut self, s: &Session) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(t) = s.game.root().and_then(|r| std::fs::read_to_string(r.join(".mote/playtest.json")).ok()) {
            self.pausing = serde_json::from_str::<Json>(&t).is_ok_and(|j| j["stay_paused"] == true);
        }
        let _ = s;
    }
    fn save_settings(&self, s: &Session) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = s.game.root() {
            // The choice about the microphone stays as it is outside a recorded test.
            let file = r.join(".mote/playtest.json");
            let mut j = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Json>(&t).ok()).unwrap_or_else(|| json!({}));
            j["stay_paused"] = json!(self.pausing);
            if let Some(rec) = &self.rec {
                j["mic_off"] = json!(!rec.wants_mic);
            }
            let _ = std::fs::create_dir_all(r.join(".mote")).and_then(|_| std::fs::write(file, j.to_string()));
        }
        let _ = s;
    }

    // ------------------------------------------------------------ for the host

    /// Input that the game must get before anything else in its next tick, such as releases of
    /// keys that went up while the chat was open. Ask before each tick.
    pub fn take_input(&mut self) -> Vec<InputEvent> {
        std::mem::take(&mut self.inject)
    }
    /// The overlay needs a visible, free mouse pointer, also when the game has captured it.
    pub fn wants_pointer(&self) -> bool {
        self.open || self.inspecting || self.noting.is_some() || self.form
    }
    /// A text field has focus: allow IME and send typed text.
    pub fn wants_text(&self) -> bool {
        let focused = self.ui.focused();
        (self.open || self.noting.is_some()) && matches!(focused.as_str(), "say" | "note") || self.form && focused.starts_with("answer-")
    }
    /// Text copied in the overlay, for the system clipboard.
    pub fn take_copied(&mut self) -> Option<String> {
        self.ui.copied()
    }
    /// CSS name of the mouse cursor while [`Playtest::wants_pointer`].
    pub fn cursor(&mut self) -> &'static str {
        match self.ui.cursor() {
            "default" if self.open || self.inspecting => "crosshair",
            c => c,
        }
    }

    /// Give every window event here first, in design pixels. True: the overlay used it.
    pub fn event(&mut self, s: &mut Session, e: &InputEvent) -> bool {
        let used = self.take_event(s, e);
        #[cfg(not(target_arch = "wasm32"))]
        if let (false, Some(rec)) = (used, &mut self.rec) {
            rec.input(s, &mut self.store, e, self.mouse);
        }
        // At once, so that no tick runs between a key and its effect.
        self.hold(s);
        used
    }

    fn take_event(&mut self, s: &mut Session, e: &InputEvent) -> bool {
        if let InputEvent::MouseMove { x, y, .. } = e {
            self.mouse = (*x, *y);
        }
        self.track(e);
        let mine = self.wants_pointer();
        #[cfg(not(target_arch = "wasm32"))]
        let others = self.rec.is_some() && self.o.quiet && !self.engaged;
        #[cfg(target_arch = "wasm32")]
        let others = false;
        match e {
            #[cfg(not(target_arch = "wasm32"))]
            InputEvent::Key { key, pressed } if key == "F10" && self.rec.is_some() => {
                if *pressed {
                    self.switch_microphone(s);
                }
                return true;
            }
            // In a recorded test these are the game's until the player has opened the chat.
            InputEvent::Key { key, pressed } if matches!(key.as_str(), "F1" | "F2" | "F3" | "F4" | "F5") && !self.form && (key == "F1" || !others) => {
                self.hotkey(s, key, *pressed);
                return true;
            }
            InputEvent::Key { key, pressed: true } if key == "Backquote" && !mine => {
                self.toggle(s);
                self.swallow_text = true;
                return true;
            }
            InputEvent::Text { text } if std::mem::take(&mut self.swallow_text) && text.chars().count() == 1 => return true,
            InputEvent::PadButton { button, value, .. } if button == "select" => self.select = *value > 0.0,
            InputEvent::PadButton { button, value, .. } if button == "north" && self.select && *value > 0.0 => {
                self.toggle(s);
                return true;
            }
            _ => {}
        }
        if !mine {
            return false;
        }
        match e {
            InputEvent::Key { key, pressed: true } if key == "Escape" => {
                if self.form {
                    self.answered(s, true);
                } else if self.noting.is_some() {
                    self.end_note("");
                } else if self.open {
                    self.close(s);
                } else {
                    self.inspecting = false;
                }
                return true;
            }
            InputEvent::MouseButton { button, pressed: true } if button == "left" => {
                self.ui.update(0.0, true);
                let (x, y) = self.mouse;
                if (self.inspecting || self.open) && !self.ui.covers(x, y) {
                    self.point(s, x, y);
                    return true;
                }
            }
            InputEvent::ReleaseAll => {
                self.down.clear();
                self.ui.event(e);
                return false;
            }
            _ => {}
        }
        // The game keeps its axes; everything else is for the overlay alone.
        self.ui.event(e);
        true
    }

    /// After each tick of the game.
    pub fn ticked(&mut self, s: &Session) {
        let c = (s.game.options.clock)();
        let tick = s.game.world.tick;
        for seen in self.watch.tick(&s.game) {
            let kind = match seen.what {
                What::Scene => "scene",
                What::Death => "death",
                What::Goal => "goal",
                What::Odd => "odd",
                What::Error => {
                    self.error(&seen.text);
                    "error"
                }
            };
            self.notes.add(self.t, tick, kind, seen.text);
        }
        self.spent += (s.game.options.clock)() - c;
    }

    /// What `Game::poll_changes` returned.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn changed(&mut self, s: &mut Session, list: &[mote_runtime::Change]) {
        self.calm_from = self.t + 1.0;
        let mut told = false;
        for c in list {
            if c.file.starts_with("playtests/") || c.file.ends_with(".md") {
                continue;
            }
            if let Some(i) = self.expected.iter().position(|(f, t)| *f == c.file && *t == c.after) {
                self.expected.remove(i);
                continue;
            }
            if c.file == "(scripts)" {
                if let Some(e) = c.effects.iter().find(|e| e.starts_with("not replaced")) {
                    self.report(s, e.clone());
                } else if c.effects.first().is_some_and(|e| e.starts_with("does not compile")) {
                    self.report(s, format!("The scripts do not compile; the old ones keep running.\n{}", c.effects[1..].iter().take(12).cloned().collect::<Vec<_>>().join("\n")));
                } else {
                    // The change itself was told when its file was saved.
                    self.errors_until = self.t + 3.0;
                }
                continue;
            }
            let set = self.change_set(s);
            set.add_file(&c.file, c.before.clone(), c.after.clone());
            told = true;
        }
        if told {
            self.tell_change(s);
        }
    }

    /// Once per frame, after the ticks and before drawing. `dt` is real time in seconds.
    pub fn update(&mut self, s: &mut Session, dt: f64) {
        let c = (s.game.options.clock)();
        self.t += dt;
        self.tick = s.game.world.tick;
        #[cfg(not(target_arch = "wasm32"))]
        self.record(s);
        self.frame_time(s, dt);
        self.take_shots(s);
        for (id, small) in self.store.pictures() {
            self.pictures.insert(id, small);
        }
        while self.pictures.len() > 40 {
            self.pictures.pop_first();
        }
        self.live_edits(s);
        self.late_errors(s);
        self.move_time(s);
        self.keep_takes(s);
        self.talk(s);
        self.hold(s);

        self.toasts.retain(|t| self.t < t.until + 0.7);
        if self.banner.as_ref().is_some_and(|b| self.t > b.1) {
            self.banner = None;
        }
        if self.shown() || s.held {
            let data = self.view(s);
            self.ui.show(data);
            for a in self.ui.update(dt, false) {
                self.act(s, a);
            }
        }
        if self.notes.dirty && self.t >= self.page_at {
            self.save_page();
        }
        if self.t >= self.replay_at {
            self.replay_at = self.t + 60.0;
            self.store.put(Job::Replay("replay.json".into(), Box::new(s.game.recording())));
        }
        if let Some(e) = self.store.problem() {
            self.toast("bad", "", format!("The notes cannot be written: {e}"), "", 8.0);
        }
        let ms = self.spent + (s.game.options.clock)() - c;
        self.spent = 0.0;
        if self.cost.len() == 600 {
            self.cost.pop_front();
        }
        self.cost.push_back(ms);
    }

    /// The part of a recorded test that happens between frames.
    #[cfg(not(target_arch = "wasm32"))]
    fn record(&mut self, s: &mut Session) {
        let Some(rec) = &mut self.rec else { return };
        // One clock for everything, the voice too.
        self.t = rec.now();
        rec.microphone(&mut self.store, self.t, s.game.world.tick);
        if let Some(e) = rec.trouble.take() {
            self.toast("bad", "", format!("No voice: {e}"), "", 8.0);
        }
        let Some(rec) = &mut self.rec else { return };
        if rec.update(s, &mut self.store, self.t) && s.renderer.is_some() && self.shots.is_empty() {
            let shot = rec.pictured(s, &mut self.store, self.t);
            self.next_id += 1;
            self.shots.push((self.next_id, shot));
            // Reading the picture back is no stutter of the game's.
            self.calm_from = self.t + 0.5;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn switch_microphone(&mut self, s: &mut Session) {
        let tick = s.game.world.tick;
        let Some(rec) = &mut self.rec else { return };
        rec.wants_mic = !rec.wants_mic;
        rec.microphone(&mut self.store, rec.now(), tick);
        let on = rec.wants_mic;
        self.save_settings(s);
        self.toast("", "", if on { "Microphone on: your voice is recorded" } else { "Microphone off" }, "F10", 3.0);
    }

    /// The player wants to leave. True: there are questions first, and the game stays until [`Playtest::left`].
    /// A second try to leave does not ask again.
    pub fn closing(&mut self, s: &mut Session) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.rec.is_some() && !self.form && !self.left {
            (self.open, self.inspecting, self.noting, self.form) = (false, false, None, true);
            self.toasts.clear();
            self.ui.focus("answer-0");
            self.hold(s);
            return true;
        }
        let _ = s;
        false
    }
    /// The questions are done with: the game may close.
    pub fn left(&self) -> bool {
        self.left
    }

    fn answered(&mut self, s: &mut Session, skipped: bool) {
        let answers: Vec<Json> = self.questions.iter().zip(&self.answers).map(|(q, a)| json!({"q": q, "a": a.trim()})).collect();
        let skipped = skipped && self.rating == 0 && self.answers.iter().all(|a| a.trim().is_empty());
        let rating = (self.rating > 0).then_some(self.rating);
        self.store.put(Job::Write("feedback.json".into(), json!({"t": self.t, "tick": s.game.world.tick, "skipped": skipped, "rating": rating, "answers": answers}).to_string().into_bytes()));
        (self.form, self.left) = (false, true);
    }

    /// For the last argument of `Game::draw`.
    /// The picture that is being drawn is one for the notes: no tool may be in it. Ask after [`Playtest::overlay`].
    pub fn wants_clean(&self) -> bool {
        self.clean
    }
    pub fn overlay(&mut self, r: &Renderer, text: &Rc<RefCell<TextEngine>>) -> Vec<DrawList> {
        let c = (self.clock)();
        let lists = self.lists(r, text);
        self.spent += (self.clock)() - c;
        lists
    }

    fn lists(&mut self, r: &Renderer, text: &Rc<RefCell<TextEngine>>) -> Vec<DrawList> {
        if !self.ui.same_text(text) {
            // The game has started anew and brought a new text engine.
            let focus = self.ui.focused();
            if let Ok(ui) = Overlay::new(text.clone(), overlay::TALK) {
                self.ui = ui;
                self.ui.fit(r);
                self.ui.update(0.0, true);
                self.ui.focus(&focus);
                self.ui.call("set_value", &["#say".into(), self.said.as_str().into()]);
            }
        }
        if !self.shots.is_empty() && !self.clean {
            self.clean = true;
            return vec![];
        }
        if !self.shown() && !self.foreign_hold {
            return vec![];
        }
        if self.ui.fit(r) {
            self.ui.update(0.0, true);
        }
        self.ui.draw()
    }

    /// When the window closes. Writes the summary; may wait some seconds for Claude's words.
    pub fn finish(&mut self, s: &mut Session) {
        self.live_edits(s);
        #[cfg(not(target_arch = "wasm32"))]
        if self.form {
            // Left without the button: what was typed still counts.
            self.answered(s, true);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rec) = &mut self.rec {
            rec.stop(&mut self.store, s.game.world.tick);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.o.record && self.o.quiet && self.lines.is_empty() && self.changes.is_empty() && self.notes.marks.is_empty() {
            self.store.close();
            let _ = std::fs::remove_dir_all(&self.store.dir);
            return;
        }
        self.store.put(Job::Replay("replay.json".into(), Box::new(s.game.recording())));
        // Everything is safe before the wait for the last words.
        self.save_page();
        #[cfg(not(target_arch = "wasm32"))]
        self.farewell();
        let facts = self.facts();
        if self.notes.summary.is_empty() {
            self.notes.summary = self.notes.plain_summary(&facts, &self.changes);
        }
        self.store.put(Job::Append("session.jsonl".into(), json!({"t": self.t, "kind": "end", "summary": self.notes.summary, "changes": self.changes.iter().map(ChangeSet::json).collect::<Vec<_>>(), "scenes": facts.scenes, "deaths": facts.deaths, "frames": facts.frames}).to_string() + "\n"));
        self.save_page();
        self.store.close();
        #[cfg(not(target_arch = "wasm32"))]
        if self.rec.is_some() {
            digest::write(&self.store.dir);
            speech::behind(&self.store.dir);
        }
    }

    // ------------------------------------------------------------ what is on screen

    fn shown(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.rec.is_some() {
            return true;
        }
        self.open || self.inspecting || self.noting.is_some() || !self.toasts.is_empty() || self.banner.is_some() || self.link.busy.is_some() || self.t < self.help_until
    }

    fn view(&self, s: &Session) -> Json {
        const LINES: usize = 60;
        let lines: Vec<Json> = self.lines[self.lines.len().saturating_sub(LINES)..].iter().map(|l| {
            let mut j = json!({"kind": l.kind, "text": l.text, "change": null, "live": false, "retry": false, "state": ""});
            if let Some(c) = l.change.and_then(|id| self.changes.iter().find(|c| c.id == id)) {
                j["change"] = json!(c.id);
                j["text"] = json!(c.lines().iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
                j["live"] = json!(c.state == State::Live && c.has_effect());
                j["retry"] = json!(c.state != State::Undone && c.has_effect() && !self.saved.is_empty());
                j["state"] = json!(match c.state { State::Live => "", State::Kept => "Kept", State::Undone => "Undone" });
                if c.state == State::Undone {
                    j["kind"] = json!("change undone");
                }
            }
            j
        }).collect();
        let toasts: Vec<Json> = self.toasts.iter().map(|t| json!({"id": t.id, "kind": t.kind, "from": t.from, "text": t.text, "hint": t.hint, "old": self.t > t.until})).collect();
        let inspect = self.inspecting.then(|| match &self.target {
            Some(t) => json!({"path": t.path, "type": t.kind, "values": t.values.iter().map(|(n, v)| json!({"name": n, "value": v})).collect::<Vec<_>>()}),
            None => json!({"path": "", "type": "", "values": []}),
        });
        let rect = self.target.as_ref().filter(|_| self.inspecting || self.open).and_then(|t| t.rect).map(|r| {
            let r = self.ui.rect(r);
            json!({"x": r.x - 3.0, "y": r.y - 3.0, "w": r.z + 6.0, "h": r.w + 6.0})
        });
        let status = if self.link.guest(self.t) { "another Claude is connected" } else if self.link.trouble.is_some() { "not connected" } else if self.held { "game paused" } else { "" };
        let banner = self.banner.as_ref().map(|b| b.0.clone()).or_else(|| self.foreign_hold.then(|| "Claude has paused the game. F1 twice goes on".into())).unwrap_or_default();
        json!({
            "open": self.open, "busy": self.link.busy.clone().unwrap_or_default(), "status": status, "lines": lines, "writing": self.writing, "toasts": toasts,
            "banner": banner, "help": self.t < self.help_until && !self.open && self.noting.is_none() && !self.inspecting, "noting": self.noting, "inspect": inspect, "box": rect,
            "trouble": self.link.trouble, "signed_out": self.link.signed_out && self.link.trouble.is_some(), "together": s.game.before_a_change(), "attached": self.target.as_ref().map(|t| t.path.clone()), "pausing": self.pausing,
            "placeholder": if self.link.busy.is_some() { "Say more" } else { "Talk to Claude" },
            "rec": self.recorded(), "form": self.form.then(|| json!({
                "rates": (1..=5).map(|n| json!({"n": n, "on": if self.rating == n { "on" } else { "" }})).collect::<Vec<_>>(),
                "questions": self.questions.iter().enumerate().map(|(i, q)| json!({"i": i, "q": q})).collect::<Vec<_>>(),
            })),
            "dictate": if cfg!(windows) { "press Win+H and talk" } else if cfg!(target_os = "macos") { "press the microphone key, or Control twice" } else { "use the dictation of your system" },
        })
    }

    /// The sign that a recorded test is running, with a level of three steps for the microphone.
    fn recorded(&self) -> Option<Json> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.rec.as_ref().map(|r| {
            let level = r.level();
            json!({"mic": level.is_some(), "level": level.map_or(0, |l| if l > 0.2 { 3 } else if l > 0.05 { 2 } else if l > 0.01 { 1 } else { 0 })})
        });
        #[cfg(target_arch = "wasm32")]
        None
    }

    fn toast(&mut self, kind: &'static str, from: &'static str, text: impl Into<String>, hint: &'static str, seconds: f64) {
        self.next_id += 1;
        self.toasts.push_back(Toast { id: self.next_id, kind, from, text: text.into(), hint, until: self.t + seconds, change: None });
        while self.toasts.len() > 4 {
            self.toasts.pop_front();
        }
    }
    fn banner(&mut self, text: impl Into<String>, seconds: f64) {
        self.banner = Some((text.into(), self.t + seconds));
    }
    fn line(&mut self, kind: &'static str, text: impl Into<String>) {
        self.lines.push(Line { kind, text: text.into(), change: None });
    }

    /// Press a button of the overlay by its id, such as `undo-2`, `keep-2`, `stop` or `close`.
    pub fn press(&mut self, s: &mut Session, id: &str) {
        self.act(s, Act::Click(id.into()));
    }

    fn act(&mut self, s: &mut Session, a: Act) {
        match a {
            Act::Change(id, v) if id == "say" => {
                self.said = v.as_str().into();
                // The field grows and covers the newest lines.
                self.ui.scroll_down();
            }
            Act::Change(id, v) if id == "pausing" => {
                self.pausing = v.as_bool();
                self.save_settings(s);
            }
            Act::Change(id, v) if id.starts_with("answer-") => {
                if let Some(a) = id["answer-".len()..].parse::<usize>().ok().and_then(|i| self.answers.get_mut(i)) {
                    *a = v.as_str().into();
                }
            }
            Act::Click(id) if id.starts_with("rate-") => self.rating = id["rate-".len()..].parse().unwrap_or(0),
            Act::Click(id) if id == "leave" || id == "skip" => self.answered(s, id == "skip"),
            #[cfg(not(target_arch = "wasm32"))]
            Act::Click(id) if id == "microphone" => self.switch_microphone(s),
            Act::Submit(id, text) if id == "say" => self.send(s, &text),
            Act::Submit(id, text) if id == "note" => self.end_note(&text),
            Act::Click(id) => match id.as_str() {
                "send" => {
                    let t = self.said.clone();
                    self.send(s, &t);
                }
                "close" => self.close(s),
                "stop" => self.stop(),
                "again" => self.try_again(),
                #[cfg(not(target_arch = "wasm32"))]
                "sign-in" => self.sign_in(),
                "detach" => self.target = None,
                other => {
                    let Some((what, id)) = other.split_once('-').and_then(|(w, n)| Some((w, n.parse::<usize>().ok()?))) else { return };
                    let r = match what {
                        "undo" => self.undo(s, Some(id), "You").map(drop),
                        "keep" => self.keep(s, id),
                        "try" => {
                            let r = self.retry(s, None);
                            self.close(s);
                            r.map(drop)
                        }
                        _ => return,
                    };
                    if let Err(e) = r {
                        self.line("bad", e);
                    }
                }
            },
            _ => {}
        }
    }

    // ------------------------------------------------------------ pictures and pointing

    /// Ask for a picture of the game alone. Its number.
    fn shoot(&mut self, s: &Session, why: Shot) -> Option<u64> {
        s.renderer.as_ref()?;
        if cfg!(target_arch = "wasm32") {
            return None;
        }
        self.next_id += 1;
        self.shots.push((self.next_id, why));
        self.calm_from = self.t + 0.5;
        Some(self.next_id)
    }

    fn take_shots(&mut self, s: &mut Session) {
        if !std::mem::take(&mut self.clean) {
            return;
        }
        let Some(image) = s.renderer.as_ref().and_then(capture) else {
            self.shots.clear();
            return;
        };
        for (id, why) in std::mem::take(&mut self.shots) {
            let file = match why {
                Shot::Mark(n) => format!("shots/mark-{n}.png"),
                Shot::Message => format!("shots/message-{id}.png"),
                Shot::Random(file) => {
                    // Only for later reading, so no small copy is made or kept.
                    self.store.put(Job::Keep(file, mote_render::Image { width: image.width, height: image.height, rgba: image.rgba.clone() }));
                    continue;
                }
            };
            if let Shot::Mark(n) = why {
                if let Some(m) = self.notes.marks.iter_mut().find(|m| m.id == n) {
                    m.shot = Some(file.clone());
                    self.notes.dirty = true;
                }
            }
            self.store.put(Job::Picture { id, file, image: mote_render::Image { width: image.width, height: image.height, rgba: image.rgba.clone() } });
        }
    }

    fn point(&mut self, s: &mut Session, x: f32, y: f32) {
        self.calm_from = self.t + 0.5;
        let hit = pick(s, x, y);
        let w = &s.game.world;
        // A second click on the same thing means what it belongs to.
        let node = match (hit, &self.target) {
            (Some(n), Some(t)) if n == t.node || w.alive(t.node) && w.subtree(t.node).contains(&n) && w.node(t.node).parent != w.root => w.node(t.node).parent,
            (Some(n), _) => n,
            (None, _) => {
                self.target = None;
                return;
            }
        };
        if !w.alive(node) || node == w.root {
            return;
        }
        let inside: Vec<NodeId> = w.subtree(node);
        let rect = covered(s, &inside);
        let (kind, mut values) = facts_of(s, node);
        if s.game.world.node(node).is(mote_core::nodes::UILayer::ID) {
            let e = s.game.ui(|w, u| u.element_at(w, x, y));
            if let Some(k) = e["key"].as_str().or(e["id"].as_str()) {
                values.insert(0, ("element".into(), k.into()));
            }
        }
        self.target = Some(Target { node, path: crate::show::name(&s.game.world, node), kind, values, rect });
    }

    // ------------------------------------------------------------ measuring

    fn frame_time(&mut self, s: &Session, dt: f64) {
        if s.held || self.t < self.calm_from || dt <= 0.0 {
            return;
        }
        if self.frames.len() < 400_000 {
            self.frames.push(dt as f32);
        }
        if dt < 0.1 || self.stutters.last().is_some_and(|x| self.t - x.0 < 1.0) {
            return;
        }
        self.stutters.push((self.t, dt as f32));
        let top = |v: &VecDeque<f64>, n: usize| v.iter().rev().take(n).fold(0.0f64, |a, b| a.max(*b));
        let (tick, draw) = (top(&s.game.perf.tick, 4), top(&s.game.perf.draw, 1));
        let why = if tick > dt * 400.0 { format!("game logic took {tick:.0} ms in one tick") } else if draw > dt * 400.0 { format!("drawing took {draw:.0} ms") } else { "the computer was busy elsewhere".into() };
        if self.stutters.len() <= 30 {
            self.notes.add(self.t, s.game.world.tick, "stutter", format!("a frame of {:.0} ms in {}: {why}", dt * 1000.0, watch::scene_name(&s.game.world.current_scene)));
        }
    }

    fn facts(&self) -> Facts {
        let mut f = self.frames.clone();
        f.sort_by(f32::total_cmp);
        let frames = if f.is_empty() { "no frames measured".into() } else {
            let mean = f.iter().sum::<f32>() / f.len() as f32;
            format!("{:.0} frames per second, slowest 1% {:.0} ms, {}", 1.0 / mean, f[f.len() * 99 / 100] * 1000.0, notes::count(self.stutters.len(), "stutter"))
        };
        Facts { seconds: self.t, scenes: self.watch.table(60), deaths: self.watch.deaths, hard: self.watch.hard_places(), frames, errors: self.watch.errors.iter().map(|(k, v)| (k.clone(), *v)).collect(), takes: self.takes }
    }

    fn save_page(&mut self) {
        self.page_at = self.t + 1.0;
        self.notes.dirty = false;
        let lines = self.notes.new_lines();
        if !lines.is_empty() {
            self.store.put(Job::Append("session.jsonl".into(), lines));
        }
        let page = self.page();
        self.store.put(Job::Write("notes.md".into(), page.into_bytes()));
    }
    fn page(&self) -> String {
        self.notes.page(&self.facts(), &self.changes)
    }

    #[cfg(target_arch = "wasm32")]
    fn files(&mut self) -> Json {
        self.save_page();
        json!(self.store.files.iter().map(|(k, v)| (k.clone(), if k.ends_with(".png") { json!({"base64": crate::mcp::base64(v)}) } else { json!(String::from_utf8_lossy(v)) })).collect::<BTreeMap<_, _>>())
    }
}

// Browsers hand out pixels only later, so there are no pictures and no pointing there.

fn capture(r: &Renderer) -> Option<mote_render::Image> {
    #[cfg(not(target_arch = "wasm32"))]
    return r.capture().ok();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = r;
        None
    }
}
/// What is drawn at a place.
fn pick(s: &mut Session, x: f32, y: f32) -> Option<NodeId> {
    #[cfg(not(target_arch = "wasm32"))]
    return s.renderer.as_mut()?.pick(x, y).ok().flatten();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, x, y);
        None
    }
}
/// The part of the screen that some nodes cover together.
fn covered(s: &mut Session, nodes: &[NodeId]) -> Option<Vec4> {
    #[cfg(not(target_arch = "wasm32"))]
    return s.renderer.as_mut()?.visible().ok()?.iter().filter(|v| nodes.contains(&v.node)).map(|v| v.rect).reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Vec4::new(x, y, (a.x + a.z).max(b.x + b.z) - x, (a.y + a.w).max(b.y + b.w) - y)
    });
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, nodes);
        None
    }
}

/// Type, script and the values that say most about a node.
fn facts_of(s: &Session, id: NodeId) -> (String, Vec<(String, String)>) {
    let w = &s.game.world;
    let n = w.node(id);
    let script = n.str(mote_core::nodes::Node::script);
    let kind = if script.is_empty() { n.node_type().name().to_string() } else { format!("{} · {script}", n.node_type().name()) };
    let mut out: Vec<(String, String)> = vec![];
    let mut add = |k: &str, v: &Value| {
        if out.len() < 9 && *v != Value::Nil {
            out.push((k.into(), changes::cut(&crate::show::value(w, v), 34)));
        }
    };
    if let Some(p) = w.get(id, "position") {
        add("position", &p);
    }
    if let Some(h) = w.host().filter(|_| n.script_attached) {
        h.state(w, id).iter().take(6).for_each(|(k, v)| add(k, v));
    }
    let ty = n.node_type();
    for (i, p) in ty.props.iter().enumerate() {
        if n.props[i] != ty.defaults[i] && !matches!(p.name, "position" | "script" | "groups" | "meta" | "overrides" | "initialized") {
            add(p.name, &n.props[i]);
        }
    }
    (kind, out)
}

