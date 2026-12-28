//! A recorded test: what the player does, what the game is like meanwhile, their voice and pictures at
//! moments that nobody chose, all against one clock, the seconds since the start. Reading it: `digest.rs`.

use super::store::{Job, Store};
use super::Shot;
use crate::Session;
use mote_audio::record::Recorder;
use mote_core::input::InputEvent;
use mote_core::world::Level;
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::time::Instant;

/// Seconds between two looks at the game's values.
const STATE: f64 = 5.0;
/// A long evening must not fill the disk.
const PICTURES: usize = 200;
const LOGGED: usize = 3000;

pub struct Recording {
    started: Instant,
    /// Actions that are held, with when they began.
    held: BTreeMap<String, (f64, u64, String)>,
    /// Turns of the wheel not yet written, and when the first was.
    wheel: (f32, f64),
    state_at: f64,
    state: String,
    picture_at: f64,
    /// Longest time between two pictures.
    every: f64,
    pub pictures: usize,
    random: u64,
    /// The game's log up to here is written.
    logged: u64,
    lines: usize,
    mic: Option<Recorder>,
    /// The files of the voice with when each began.
    voice: Vec<(String, f64)>,
    pub wants_mic: bool,
    pub trouble: Option<String>,
}

fn line(store: &mut Store, t: f64, tick: u64, kind: &str, rest: Json) {
    let mut j = json!({"t": (t * 100.0).round() / 100.0, "tick": tick, "k": kind});
    if let (Some(j), Some(rest)) = (j.as_object_mut(), rest.as_object()) {
        j.extend(rest.clone());
    }
    store.put(Job::Append("actions.jsonl".into(), j.to_string() + "\n"));
}

impl Recording {
    pub fn new(s: &Session, mic: bool, every: f64) -> Recording {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        let mut r = Recording {
            started: Instant::now(),
            held: BTreeMap::new(),
            wheel: (0.0, 0.0),
            state_at: 1.0,
            state: String::new(),
            picture_at: 0.0,
            every: every.max(0.1),
            pictures: 0,
            random: seed | 1,
            logged: s.game.world.log.back().map_or(0, |l| l.seq),
            lines: 0,
            mic: None,
            voice: vec![],
            wants_mic: mic,
            trouble: None,
        };
        // The first one soon, so that a short test has one too.
        r.picture_at = r.every * (0.05 + r.roll() / 3.0);
        r
    }

    /// Seconds since the start: the clock of everything that is recorded.
    pub fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// 0 to 1. Not the game's random numbers, which a test must not disturb.
    fn roll(&mut self) -> f64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random % 10_000) as f64 / 10_000.0
    }

    /// Loudness, while the microphone records.
    pub fn level(&self) -> Option<f32> {
        self.mic.as_ref().map(Recorder::level)
    }

    /// Open or close the microphone as `wants_mic` says. Every opening is a file of its own.
    pub fn microphone(&mut self, store: &mut Store, t: f64, tick: u64) {
        if self.wants_mic && self.mic.is_none() {
            let file = format!("voice-{}.wav", self.voice.len() + 1);
            match Recorder::start(store.dir.join(&file)) {
                Ok(r) => {
                    self.mic = Some(r);
                    let t = self.now();
                    self.voice.push((file.clone(), t));
                    let list: Vec<Json> = self.voice.iter().map(|(f, t)| json!({"file": f, "start": t})).collect();
                    store.put(Job::Write("voice.json".into(), json!(list).to_string().into_bytes()));
                    line(store, t, tick, "mic", json!({"v": "on", "file": file}));
                }
                Err(e) => {
                    self.wants_mic = false;
                    line(store, t, tick, "mic", json!({"v": format!("not recording: {e}")}));
                    self.trouble = Some(e);
                }
            }
        } else if !self.wants_mic && self.mic.take().is_some() {
            line(store, t, tick, "mic", json!({"v": "off"}));
        }
    }

    /// Input that goes on to the game.
    pub fn input(&mut self, s: &mut Session, store: &mut Store, e: &InputEvent, mouse: (f32, f32)) {
        let (id, on) = match e {
            InputEvent::Key { key, pressed } if key != "Trackpad" => (format!("key:{key}"), *pressed),
            InputEvent::MouseButton { button, pressed } => (format!("mouse:{button}"), *pressed),
            InputEvent::PadButton { button, value, .. } => (format!("pad:{button}"), *value > 0.5),
            InputEvent::Touch { id, phase, .. } => (format!("touch:{id}"), *phase != mote_core::input::TouchPhase::End),
            InputEvent::Wheel { dy, .. } => {
                if self.wheel.0 == 0.0 {
                    self.wheel.1 = self.now();
                }
                self.wheel.0 += dy;
                return;
            }
            InputEvent::ReleaseAll => {
                self.release(s.game.world.tick, store);
                return;
            }
            _ => return,
        };
        let t = self.now();
        if !on {
            if let Some((from, tick, what)) = self.held.remove(&id) {
                self.done(store, from, tick, &what, t - from);
            }
            return;
        }
        if self.held.contains_key(&id) {
            return;
        }
        let actions: Vec<String> = s.game.world.settings.input.iter().filter(|(_, b)| b.contains(&id)).map(|(a, _)| a.clone()).collect();
        let mut what = if actions.is_empty() { id.clone() } else { format!("{} ({id})", actions.join(", ")) };
        if id.starts_with("mouse:") || id.starts_with("touch:") {
            let (x, y) = match e {
                InputEvent::Touch { x, y, .. } => (*x, *y),
                _ => mouse,
            };
            let on = s.game.ui(|w, u| u.element_at(w, x, y));
            what += &match on["click"].as_str() {
                Some(c) => {
                    let words: String = on["text"].as_str().unwrap_or("").chars().take(40).collect();
                    format!(" on {c}{}", if words.is_empty() { String::new() } else { format!(" \"{words}\"") })
                }
                None => format!(" at {x:.0},{y:.0}"),
            };
        }
        self.held.insert(id, (t, s.game.world.tick, what));
    }

    fn done(&mut self, store: &mut Store, t: f64, tick: u64, what: &str, held: f64) {
        line(store, t, tick, "do", if held < 0.4 { json!({"v": what}) } else { json!({"v": what, "held": (held * 10.0).round() / 10.0}) });
    }

    /// Everything that is held, is let go.
    fn release(&mut self, _tick: u64, store: &mut Store) {
        let now = self.now();
        for (_, (from, tick, what)) in std::mem::take(&mut self.held) {
            self.done(store, from, tick, &what, now - from);
        }
    }

    /// Once per frame. True: a picture is due.
    pub fn update(&mut self, s: &mut Session, store: &mut Store, t: f64) -> bool {
        let tick = s.game.world.tick;
        if self.wheel.0 != 0.0 && t - self.wheel.1 > 0.5 {
            line(store, self.wheel.1, tick, "do", json!({"v": format!("wheel {:+.0}", self.wheel.0)}));
            self.wheel.0 = 0.0;
        }
        // What the game prints itself: the way for a game to say what happened in its own words.
        let new: Vec<(u64, String)> = s.game.world.log.iter().filter(|l| l.seq > self.logged && l.level == Level::Info && l.source == "script").map(|l| (l.tick, l.message.chars().take(200).collect())).collect();
        self.logged = s.game.world.log.back().map_or(self.logged, |l| l.seq);
        for (tick, text) in new {
            if self.lines < LOGGED {
                self.lines += 1;
                line(store, t, tick, "log", json!({"v": text}));
            }
        }
        if t >= self.state_at {
            self.state_at = t + STATE;
            let state = super::talk::values(s);
            if state != self.state {
                line(store, t, tick, "state", json!({"v": state}));
                self.state = state;
            }
        }
        // A game that stands still behind the chat or a form shows nothing new.
        if t >= self.picture_at && !s.held && self.pictures < PICTURES {
            self.picture_at = t + self.every * (1.0 + 2.0 * self.roll()) / 3.0;
            return true;
        }
        false
    }

    /// The line that belongs to a picture: its name and the game at that moment.
    pub fn pictured(&mut self, s: &mut Session, store: &mut Store, t: f64) -> Shot {
        self.pictures += 1;
        let file = format!("shots/at-{:03}-{}s.png", self.pictures, t as u64);
        let state = super::talk::values(s);
        line(store, t, s.game.world.tick, "picture", json!({"file": file, "v": state}));
        Shot::Random(file)
    }

    pub fn stop(&mut self, store: &mut Store, tick: u64) {
        self.release(tick, store);
        self.mic = None;
    }
}
