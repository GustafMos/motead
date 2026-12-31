//! The part of playing that is the same on every system.

use crate::clock::Pacer;
use crate::crash;
use mote_core::input::{InputEvent, TouchPhase};
use mote_core::world::Level;
use mote_render::{Renderer, View};
#[cfg(not(feature = "tools"))]
use mote_runtime::Game;
use mote_runtime::Replay;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[cfg(feature = "tools")]
pub use mote_agent::Session;
#[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
use mote_agent::scene_edit;

/// A game and its picture. Development builds have the agent's `Session` in this place.
#[cfg(not(feature = "tools"))]
pub struct Session {
    pub game: Game,
    pub renderer: Option<Renderer>,
    pub held: bool,
    pub speed: f64,
}
#[cfg(not(feature = "tools"))]
impl Session {
    pub fn new(game: Game) -> Session {
        Session { game, renderer: None, held: false, speed: 1.0 }
    }
    pub fn tick(&mut self, events: Vec<InputEvent>) {
        self.game.step(events);
        if let Some(r) = &mut self.renderer {
            r.after_tick(&self.game.world);
        }
    }
}

/// Milliseconds of a frame that making up for lost ticks may take. Where one tick takes longer than it lasts, more of
/// them before each picture would only make the next frame longer still, down to a few pictures a second. The
/// game's time then runs slower instead.
const CATCH_UP: f64 = 20.0;
/// The same while others play along: they do not wait, so more of the frame goes into keeping up with them.
const CATCH_UP_TOGETHER: f64 = 50.0;

/// A recording to play instead of taking input.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scripted {
    pub replay: Replay,
    /// Ticks between two pictures. 0 keeps to the clock.
    #[serde(default)]
    pub per_frame: u32,
    /// File for the [`ScriptedReport`]; the last picture lies next to it as `.png`.
    #[serde(default)]
    pub report: String,
}

/// What came out of playing a recording.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScriptedReport {
    pub ticks: u64,
    /// Fingerprints of the state, at the ticks for which the recording has one.
    pub hashes: BTreeMap<u64, String>,
    /// First tick with another fingerprint than recorded.
    pub different_at: Option<u64>,
    /// The state there, as `World::readable_state` has it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub state: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    pub errors: Vec<String>,
    pub adapter: String,
    pub frames: u32,
    /// Milliseconds: median tick and drawing times.
    pub tick_ms: f64,
    pub draw_ms: f64,
    /// Different colors in the last picture; one means that nothing was drawn.
    pub colors: usize,
    /// Most memory the process had, where the system tells.
    pub memory_mb: f64,
}

pub struct Play {
    pub session: Session,
    pub mute: bool,
    /// A loading screen hides the game, so nobody feels how long a picture takes.
    pub covered: bool,
    pacer: Pacer,
    pub(crate) queue: Vec<InputEvent>,
    mouse: Option<(f32, f32)>,
    scripted: Option<(Scripted, ScriptedReport)>,
    shown: u64,
    /// The connection to Steam, for games that have one.
    #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
    pub steam: Option<std::rc::Rc<std::cell::RefCell<mote_steam::Client>>>,
    /// What a test version shows about itself.
    #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
    pub(crate) gauge: Option<crate::gauge::Gauge>,
    #[cfg(feature = "tools")]
    pub(crate) tools: crate::tools::Tools,
}

impl Play {
    /// `session` has a renderer for the window or canvas already.
    pub fn new(session: Session, scripted: Option<Scripted>) -> Play {
        let pacer = Pacer::new(session.game.world.settings.tick_rate);
        let adapter = session.renderer.as_ref().map(Renderer::adapter).unwrap_or_default();
        let mut p = Play {
            session,
            mute: false,
            covered: false,
            pacer,
            queue: vec![],
            mouse: None,
            scripted: scripted.map(|s| (s, ScriptedReport { adapter, ..Default::default() })),
            shown: 0,
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            steam: None,
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            gauge: None,
            #[cfg(feature = "tools")]
            tools: Default::default(),
        };
        p.compare();
        p
    }

    // ------------------------------------------------------------ input

    /// Input for the next tick. Positions are in design pixels; see [`Play::at`].
    pub fn input(&mut self, e: InputEvent) {
        if self.scripted.is_some() {
            return;
        }
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if self.gauge.as_mut().is_some_and(|g| g.event(&self.session.game.world.settings, &e)) {
            return;
        }
        #[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
        {
            let before = scene_edit::is_open(&self.session);
            let used = scene_edit::event(&mut self.session, &e);
            if !before && scene_edit::is_open(&self.session) {
                // Keys that are down now go up unseen by the game.
                self.queue.push(InputEvent::ReleaseAll);
            }
            if used {
                return;
            }
        }
        #[cfg(feature = "tools")]
        if self.tools.event(&mut self.session, &e) {
            return;
        }
        // While the game stands still only the end of things is remembered, so that no key
        // hangs when it goes on.
        let ends = match &e {
            InputEvent::Key { pressed, .. } | InputEvent::MouseButton { pressed, .. } => !pressed,
            InputEvent::PadButton { value, .. } => *value == 0.0,
            InputEvent::Touch { phase, .. } => *phase == TouchPhase::End,
            InputEvent::MouseMove { .. } | InputEvent::PadAxis { .. } | InputEvent::ReleaseAll => true,
            _ => false,
        };
        if self.session.held && !ends {
            return;
        }
        // Mice report up to eight times per millisecond; a tick only sees the sum.
        match (self.queue.last_mut(), &e) {
            (Some(InputEvent::MouseMove { x, y, dx, dy }), InputEvent::MouseMove { x: x2, y: y2, dx: dx2, dy: dy2 }) => {
                (*x, *y, *dx, *dy) = (*x2, *y2, *dx + dx2, *dy + dy2);
            }
            (Some(InputEvent::PadAxis { pad, axis, value }), InputEvent::PadAxis { pad: p2, axis: a2, value: v2 }) if pad == p2 && axis == a2 => *value = *v2,
            _ => self.queue.push(e),
        }
    }

    /// Window pixels to design pixels.
    pub fn at(&self, x: f64, y: f64) -> (f32, f32) {
        let p = mote_core::glam::Vec2::new(x as f32, y as f32);
        let p = self.session.renderer.as_ref().map_or(p, |r| r.viewport().to_design(p));
        (p.x, p.y)
    }

    /// The mouse is at this window pixel.
    pub fn mouse_at(&mut self, x: f64, y: f64) {
        if self.captured() {
            return;
        }
        let (x, y) = self.at(x, y);
        let (ox, oy) = self.mouse.replace((x, y)).unwrap_or((x, y));
        self.input(InputEvent::MouseMove { x, y, dx: x - ox, dy: y - oy });
    }

    /// The captured mouse was pushed.
    pub fn mouse_pushed(&mut self, dx: f64, dy: f64) {
        let (x, y) = self.mouse.unwrap_or_default();
        self.input(InputEvent::MouseMove { x, y, dx: dx as f32, dy: dy as f32 });
    }

    // ------------------------------------------------------------ what the host must show

    /// The game wants the mouse for itself.
    pub fn captured(&self) -> bool {
        #[cfg(feature = "tools")]
        if self.session.playtest.as_ref().is_some_and(|p| p.wants_pointer()) {
            return false;
        }
        #[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
        if scene_edit::is_open(&self.session) {
            return false;
        }
        self.session.game.world.input.mouse_captured && self.scripted.is_none()
    }
    /// CSS name of the mouse cursor.
    pub fn cursor(&mut self) -> &'static str {
        #[cfg(feature = "tools")]
        if let Some(p) = self.session.playtest.as_mut().filter(|p| p.wants_pointer()) {
            return p.cursor();
        }
        #[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
        if let Some(e) = self.session.editor.as_mut().filter(|e| e.is_open()) {
            return e.cursor();
        }
        self.session.game.ui(|_, u| u.cursor())
    }
    /// Something waits for typed text.
    pub fn wants_text(&mut self) -> bool {
        #[cfg(feature = "tools")]
        if self.session.playtest.as_ref().is_some_and(|p| p.wants_text()) {
            return true;
        }
        #[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
        if scene_edit::is_open(&self.session) {
            return self.session.editor.as_ref().is_some_and(|e| e.wants_text());
        }
        self.session.game.ui(|_, u| u.wants_text())
    }
    pub fn take_copied(&mut self) -> Option<String> {
        #[cfg(feature = "tools")]
        if let Some(t) = self.session.playtest.as_mut().and_then(|p| p.take_copied()) {
            return Some(t);
        }
        #[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
        if let Some(t) = self.session.editor.as_mut().and_then(|e| e.take_copied()) {
            return Some(t);
        }
        self.session.game.ui(|_, u| u.take_copied())
    }
    /// Sound pauses with the window, for hosts that stop calling `frame`.
    pub fn suspend_sound(&mut self, on: bool) {
        self.session.game.audio(|_, a| a.set_suspended(on));
    }
    pub fn is_scripted(&self) -> bool {
        self.scripted.is_some()
    }
    pub fn quit(&self) -> bool {
        self.session.game.world.quit_requested || self.scripted.as_ref().is_some_and(|(s, r)| r.ticks >= s.replay.ticks)
    }

    /// The player wants to leave. False: a recorded test has its questions first, and the game stays.
    pub fn may_leave(&mut self) -> bool {
        #[cfg(feature = "tools")]
        if crate::tools::playtest(&mut self.session, |p, s| p.closing(s)).unwrap_or(false) {
            self.session.game.world.quit_requested = false;
            return false;
        }
        true
    }
    /// Those questions are done with.
    pub fn has_left(&self) -> bool {
        #[cfg(feature = "tools")]
        if self.session.playtest.as_ref().is_some_and(|p| p.left()) {
            return true;
        }
        false
    }

    // ------------------------------------------------------------ time

    /// Run what is due after `seconds` and draw. Without `draw`, as for a minimised window, the
    /// game goes on unseen. An error is one of the graphics device; the game itself is fine.
    pub fn frame(&mut self, seconds: f64, draw: bool) -> Result<(), String> {
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        self.ask_steam();
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Some(g) = &mut self.gauge {
            g.begin(&mut self.session, seconds);
        }
        #[cfg(feature = "tools")]
        self.tools.before(&mut self.session, seconds);
        let due = match &self.scripted {
            Some((s, _)) if s.per_frame > 0 => s.per_frame,
            _ if self.session.held => 0,
            _ => self.pacer.advance(seconds, self.session.speed),
        };
        let clock = self.session.game.options.clock;
        let start = clock();
        let patience = match self.scripted {
            // Recordings have as many ticks in a frame as they say.
            Some(_) => f64::INFINITY,
            None if self.shared() => CATCH_UP_TOGETHER,
            None => CATCH_UP,
        };
        for i in 0..due {
            self.tick();
            if self.session.held || self.quit() {
                break;
            }
            let spent = clock() - start;
            // One more would take about as long as those before.
            if i + 1 < due && spent * (i + 2) as f64 / (i + 1) as f64 > patience {
                self.pacer.give_up();
                break;
            }
        }
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        let ticked = clock();
        #[cfg(feature = "tools")]
        self.tools.after(&mut self.session, seconds);
        #[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
        scene_edit::update(&mut self.session, seconds);
        crash::sync(&self.session.game);
        self.show_log();
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        let (tools, begun) = (clock() - ticked, clock());
        let res = if draw { self.draw() } else { Ok(()) };
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Some(g) = &mut self.gauge {
            g.end(&mut self.session, ticked - start, tools, clock() - begun, draw && !self.covered);
        }
        res
    }

    /// Others play along.
    fn shared(&self) -> bool {
        self.session.game.world.input.link.players.iter().filter(|p| p.here).count() > 1
    }

    fn tick(&mut self) {
        let next = self.session.game.world.tick + 1;
        #[allow(unused_mut)]
        let mut events = match &self.scripted {
            Some((s, _)) => s.replay.inputs.get(&next).cloned().unwrap_or_default(),
            None => std::mem::take(&mut self.queue),
        };
        #[cfg(feature = "tools")]
        if let Some(p) = &mut self.session.playtest {
            events.splice(0..0, p.take_input());
        }
        if let (None, Some(r)) = (&self.scripted, &self.session.renderer) {
            // Rounded, because the size must be the same after it was written down.
            let (s, now) = (r.viewport().size.round(), self.session.game.world.screen_size());
            if s != now {
                events.insert(0, InputEvent::Screen { width: s.x, height: s.y });
            }
        }
        crash::before_tick(next, &events);
        self.session.tick(events);
        #[cfg(feature = "tools")]
        crate::tools::playtest(&mut self.session, |p, s| p.ticked(s));
        self.compare();
    }

    fn draw(&mut self) -> Result<(), String> {
        let alpha = if self.session.held || self.scripted.is_some() { 1.0 } else { self.pacer.alpha() };
        let s = &mut self.session;
        #[allow(unused_mut)]
        let mut view = View { alpha, ..Default::default() };
        #[cfg(all(feature = "tools", not(target_arch = "wasm32")))]
        scene_edit::view(s, &mut view);
        #[cfg(feature = "tools")]
        let text = s.game.text.clone();
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        let (gauge, words) = (&mut self.gauge, s.game.text.clone());
        let Some(r) = &mut s.renderer else { return Ok(()) };
        #[cfg(feature = "tools")]
        let overlay = |r: &Renderer| {
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            if gauge.as_ref().is_some_and(|g| g.wants_clean()) {
                return vec![];
            }
            #[allow(unused_mut)]
            let mut lists = vec![];
            #[cfg(not(target_arch = "wasm32"))]
            lists.extend(s.editor.as_mut().map(|e| e.overlay(r)).unwrap_or_default());
            lists.extend(s.playtest.as_mut().map(|p| p.overlay(r, &text)).unwrap_or_default());
            #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
            if !s.playtest.as_ref().is_some_and(|p| p.wants_clean()) {
                lists.extend(gauge.as_mut().map(|g| g.overlay(r, &words)).unwrap_or_default());
            }
            lists
        };
        #[cfg(all(not(feature = "tools"), feature = "window", not(target_arch = "wasm32")))]
        let overlay = |r: &Renderer| gauge.as_mut().filter(|g| !g.wants_clean()).map(|g| g.overlay(r, &words)).unwrap_or_default();
        #[cfg(not(any(feature = "tools", all(feature = "window", not(target_arch = "wasm32")))))]
        let overlay = |_: &Renderer| vec![];
        let res = s.game.draw(r, &view, overlay);
        if let Some((_, report)) = &mut self.scripted {
            report.frames += 1;
        }
        res
    }

    /// The player leaves.
    pub fn finish(&mut self) {
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        if let Some(g) = &mut self.gauge {
            g.finish();
        }
        #[cfg(feature = "tools")]
        self.tools.finish(&mut self.session);
        self.session.game.close();
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        self.leave_steam();
    }

    // ------------------------------------------------------------ reports

    /// A problem of the device rather than of the game.
    pub fn warn(&mut self, source: &str, message: String) {
        self.session.game.world.log(Level::Warning, source, mote_core::NodeId::NONE, message);
    }

    /// Compare with the recording at the current tick.
    fn compare(&mut self) {
        let Some((s, report)) = &mut self.scripted else { return };
        let w = &self.session.game.world;
        report.ticks = w.tick;
        if let Some(want) = s.replay.hashes.get(&w.tick) {
            let hash = format!("{:016x}", w.state_hash());
            if hash != *want && report.different_at.is_none() {
                report.different_at = Some(w.tick);
                report.state = w.readable_state();
            }
            report.hashes.insert(w.tick, hash);
        }
    }

    /// The result of a scripted run, once it is over. `pixels` is the last picture.
    pub fn scripted_report(&mut self, pixels: &[u8]) -> Option<(Scripted, ScriptedReport)> {
        if !self.quit() {
            return None;
        }
        let (s, mut r) = self.scripted.take()?;
        let g = &self.session.game;
        r.errors = g.world.log.iter().filter(|l| l.level == Level::Error).map(|l| format!("{} {}: {}", l.source, l.node, l.message)).collect();
        r.colors = pixels.chunks_exact(4).collect::<std::collections::HashSet<_>>().len();
        let median = |v: &std::collections::VecDeque<f64>| mote_runtime::Perf::summary(v)["median_ms"].as_f64().unwrap_or(0.0);
        (r.tick_ms, r.draw_ms) = (median(&g.perf.tick), median(&g.perf.draw));
        r.memory_mb = peak_memory_mb();
        Some((s, r))
    }

    /// Development: the log also goes to the terminal.
    fn show_log(&mut self) {
        if !cfg!(feature = "tools") {
            return;
        }
        let log = &self.session.game.world.log;
        if log.back().is_some_and(|l| l.seq < self.shown) {
            self.shown = 0;
        }
        for l in log.iter().filter(|l| l.seq > self.shown) {
            let line = format!("[{}] {:?} {} {}: {}", l.tick, l.level, l.source, l.node, l.message);
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("{line}");
            #[cfg(target_arch = "wasm32")]
            crate::web::console(l.level, &line);
        }
        self.shown = log.back().map_or(self.shown, |l| l.seq);
    }
}

/// Peak resident memory of this process; 0 where it cannot be asked.
pub fn peak_memory_mb() -> f64 {
    #[cfg(target_os = "linux")]
    if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
        let kb = s.lines().find_map(|l| l.strip_prefix("VmHWM:")?.trim().strip_suffix("kB")?.trim().parse::<f64>().ok());
        return (kb.unwrap_or(0.0) / 102.4).round() / 10.0;
    }
    #[cfg(target_arch = "wasm32")]
    return (core::arch::wasm32::memory_size(0) as f64 / 1.6).round() / 10.0;
    #[allow(unreachable_code)]
    0.0
}
