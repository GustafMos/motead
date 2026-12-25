//! A game together with what tools need around it.

use crate::commands;
use crate::play::Down;
use crate::run::Job;
use crate::state::State;
use mote_core::input::InputEvent;
use mote_core::world::Origin;
use mote_core::NodeId;
use mote_render::Renderer;
use mote_runtime::Game;
use serde_json::Value as Json;
use std::collections::BTreeMap;

/// Answer to one command.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    /// Compact text or JSON for the agent to read.
    pub body: Json,
    /// PNG files shown to the agent, with a caption.
    pub images: Vec<(String, Vec<u8>)>,
    /// Not finished: the server keeps the request and runs the same command again at its next
    /// poll, with [`Session::waited`] telling how long that has been going on.
    pub pending: bool,
}

impl Reply {
    pub fn text(s: impl Into<String>) -> Reply {
        Reply { body: Json::String(s.into()), ..Default::default() }
    }
    pub fn pending() -> Reply {
        Reply { pending: true, ..Default::default() }
    }
    /// Pending, but the command has not begun: [`Session::waited`] stays 0.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn queued() -> Reply {
        Reply { body: "queued".into(), pending: true, ..Default::default() }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn is_queued(&self) -> bool {
        self.pending && self.body == "queued"
    }
    /// The body as an agent reads it.
    pub fn show(&self) -> String {
        match &self.body {
            Json::String(s) => s.clone(),
            Json::Null => String::new(),
            v => serde_json::to_string(v).unwrap_or_default(),
        }
    }
}

impl From<String> for Reply {
    fn from(s: String) -> Reply {
        Reply::text(s)
    }
}
impl From<Json> for Reply {
    fn from(body: Json) -> Reply {
        Reply { body, ..Default::default() }
    }
}

pub struct Session {
    pub game: Game,
    /// Made on first use when the host has no window.
    pub renderer: Option<Renderer>,
    /// The host does not advance the game by itself; only `step` and similar commands do.
    pub held: bool,
    /// Speed of the host's clock while not held.
    pub speed: f64,
    /// The live playtest, when a person is playing.
    pub playtest: Option<Box<crate::playtest::Playtest>>,
    /// The playtest that begins when the player first opens the chat with F1.
    pub chat: Option<crate::playtest::PlaytestOptions>,
    /// Editing the scene by hand, once somebody has pressed F6.
    #[cfg(not(target_arch = "wasm32"))]
    pub editor: Option<Box<crate::scene_edit::Editor>>,
    /// A window or page shows this game and advances it with [`Session::tick`] while not held.
    /// Hosts with a window set this.
    pub live: bool,
    /// Seconds since the command that is being handled arrived; above 0 only for one that
    /// answered [`Reply::pending`] before.
    pub waited: f64,
    pub(crate) work: Work,
}

/// What the commands remember between calls.
#[derive(Default)]
pub(crate) struct Work {
    /// Draws for agents while the host's own renderer belongs to a window.
    pub shots: Option<Renderer>,
    /// A `step` or `trace` that the host's ticks advance.
    pub job: Option<Job>,
    /// Sources that agents hold down in a live game.
    pub down: Down,
    pub marks: BTreeMap<String, Mark>,
    /// Applied file changes that no reply has told yet.
    pub changes: Vec<String>,
    /// Log entries up to this one were shown.
    pub log_seen: u64,
    /// Nodes made by `spawn` that were written into a scene.
    pub saved: BTreeMap<NodeId, Origin>,
    /// Files at the last check that `status` made.
    #[cfg(not(target_arch = "wasm32"))]
    pub checked: Option<BTreeMap<String, (u64, std::time::SystemTime)>>,
    /// Warnings that `status` has told.
    #[cfg(not(target_arch = "wasm32"))]
    pub warned: std::collections::BTreeSet<String>,
    /// Game for the tests, kept because opening one takes long.
    #[cfg(not(target_arch = "wasm32"))]
    pub tester: Option<Box<Session>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub suite: Option<crate::test::Suite>,
    #[cfg(not(target_arch = "wasm32"))]
    pub link: crate::link::Link,
    /// The audio monitor runs.
    pub listening: bool,
}

/// A named tick and what the game looked like then.
pub(crate) struct Mark {
    pub tick: u64,
    pub state: State,
}

impl Session {
    pub fn new(game: Game) -> Session {
        Session { game, renderer: None, held: false, speed: 1.0, playtest: None, chat: None, #[cfg(not(target_arch = "wasm32"))] editor: None, live: false, waited: 0.0, work: Work::default() }
    }

    /// Run one command of [`commands::commands`]. Changed project files are taken over first,
    /// and the reply begins with what that did.
    pub fn handle(&mut self, cmd: &str, params: Json) -> Result<Reply, String> {
        let (c, params) = if params.get("op").is_some() { crate::mcp::resolve(cmd, params)? } else { (commands::find(cmd)?, params) };
        let args = c.args(params)?;
        #[cfg(not(target_arch = "wasm32"))]
        if self.waited == 0.0 {
            self.poll_files();
            // Commands about the running game must not answer for scripts that are gone.
            while self.game.is_building() && !matches!(c.tool, "playtest" | "log" | "api") {
                if self.live {
                    return Ok(Reply::queued());
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
                self.poll_files();
            }
        }
        if !self.work.listening {
            self.work.listening = true;
            self.game.audio(|_, a| a.set_monitor(20.0));
        }
        let mut r = (c.run)(self, &args);
        if matches!(&r, Ok(r) if r.pending) || self.work.changes.is_empty() {
            return r;
        }
        let list = std::mem::take(&mut self.work.changes);
        let note = crate::show::lines(list, 12, "`status` has the rest");
        match &mut r {
            Ok(Reply { body: Json::String(s), .. }) | Err(s) => *s = format!("files applied:\n{note}\n\n{s}"),
            Ok(Reply { body: Json::Object(o), .. }) => {
                o.insert("files_applied".into(), note.into());
            }
            Ok(_) => {}
        }
        r
    }

    /// Take over changed project files. Hosts call this some times per second instead of
    /// `Game::poll_changes`, so that agents and the playtest hear of it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll_files(&mut self) {
        // Both go through the whole folder, which a game in a window would show as a jerk.
        if !(self.live && self.work.link.rest) {
            self.poll_models();
            let made = self.poll_makers();
            self.work.changes.extend(made.iter().map(crate::link::told));
        }
        let changes = self.game.poll_changes(self.renderer.as_mut());
        let busy = self.work.link.models.is_busy() || self.work.link.maker.as_ref().is_some_and(|m| m.is_busy());
        self.work.link.rest = changes.is_empty() && !busy;
        if changes.is_empty() {
            return;
        }
        if let Some(r) = &mut self.work.shots {
            changes.iter().for_each(|c| r.invalidate(&c.file));
        }
        for c in &changes {
            // Projects of other programs count by what is made from them.
            let plays = [".replay", ".test", ".md", ".rsmps.json", mote_link::make::RECORD].iter().any(|e| c.file.ends_with(e));
            if !plays && c.effects.iter().any(|e| e != "compiling") {
                let more = c.effects.len().saturating_sub(4);
                let list: Vec<String> = c.effects.iter().take(4).map(|e| crate::show::cut(e, 160)).collect();
                self.work.changes.push(format!("  {}: {}{}", c.file, list.join("; "), if more > 0 { format!("; ... {more} more effects") } else { String::new() }));
            }
        }
        let extra = self.work.changes.len().saturating_sub(200);
        self.work.changes.drain(..extra);
        if let Some(mut p) = self.playtest.take() {
            p.changed(self, &changes);
            self.playtest = Some(p);
        }
    }

    /// Advance one tick. Hosts call this instead of `Game::step`, because agents may be adding
    /// input of their own or waiting for something to happen.
    pub fn tick(&mut self, mut events: Vec<InputEvent>) {
        let job = self.work.job.take().map(|mut j| {
            events.extend(j.input(&mut self.game, &mut self.work.down));
            j
        });
        self.game.step(events);
        for r in [&mut self.renderer, &mut self.work.shots].into_iter().flatten() {
            r.after_tick(&self.game.world);
        }
        self.work.job = job.map(|mut j| {
            j.ticked(&mut self.game);
            j
        });
    }

    /// Commands advance the game themselves.
    pub(crate) fn stepping(&self) -> bool {
        !self.live || self.held
    }
}
