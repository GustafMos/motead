//! Keys of the overlay, holding the game, and moving through its time.

use super::changes::State;
use super::notes::Mark;
use super::store::Job;
use super::{Playtest, Rewind, Saved, Shot};
use crate::Session;
use mote_core::input::InputEvent;
use mote_runtime::{resolve, Edit, Game};

/// F4 goes back this far at once, then in steps while it is held.
const BACK: u64 = 5;
const REPEAT_AFTER: f64 = 0.45;
const REPEAT: f64 = 0.12;
/// The game waits this long after a jump, so that the player finds their fingers.
const READY: f64 = 0.7;
/// F2 again within this time writes a note.
const AGAIN: f64 = 4.0;

#[cfg(not(target_arch = "wasm32"))]
use crate::scene_edit::held_after;
/// Pages have no editor.
#[cfg(target_arch = "wasm32")]
fn held_after(_: &mut Session) -> Option<&mut bool> {
    None
}

impl Playtest {
    /// Which keys the game believes to be down, and which still are.
    pub(super) fn track(&mut self, e: &InputEvent) {
        let (id, on) = match e {
            InputEvent::Key { key, pressed } => (format!("key:{key}"), *pressed),
            InputEvent::MouseButton { button, pressed } => (format!("mouse:{button}"), *pressed),
            InputEvent::PadButton { pad, button, value } => (format!("pad{pad}:{button}"), *value > 0.0),
            InputEvent::PadAxis { pad, axis, value } => (format!("pad{pad}:{axis}"), *value != 0.0),
            _ => return,
        };
        if !on {
            self.down.remove(&id);
        } else if !self.wants_pointer() || matches!(e, InputEvent::PadAxis { .. }) {
            self.down.insert(id, e.clone());
        }
    }

    /// The game's idea of what is pressed is made true again.
    fn refresh_input(&mut self) {
        self.inject = vec![InputEvent::ReleaseAll];
        self.inject.extend(self.down.values().cloned());
    }

    pub(super) fn hotkey(&mut self, s: &mut Session, key: &str, on: bool) {
        self.down.remove(&format!("key:{key}"));
        if !on {
            self.hot.remove(key);
            if let Some(r) = self.rewind.take_if(|_| key == "F4") {
                let tick = s.game.world.tick;
                self.notes.add(self.t, tick, "rewind", format!("Goes back {:.0} s", r.from.saturating_sub(tick) as f64 / s.game.world.settings.tick_rate as f64));
                self.land(s);
            }
            return;
        }
        if !self.hot.insert(key.into()) {
            return;
        }
        match key {
            "F1" => self.toggle(s),
            "F2" if self.noting.is_none() && self.t - self.marked_at < AGAIN => {
                self.noting = self.notes.marks.last().map(|m| m.id);
                self.ui.focus("note");
            }
            "F2" if self.noting.is_none() => self.mark(s),
            "F3" => {
                self.inspecting = !self.inspecting;
                if !self.inspecting && !self.open {
                    self.target = None;
                }
            }
            "F4" => {
                self.rewind = Some(Rewind { since: self.t, next: self.t + REPEAT_AFTER, from: s.game.world.tick });
                self.back(s, BACK * s.game.world.settings.tick_rate as u64);
            }
            "F5" => {
                if let Err(e) = self.retry(s, None) {
                    self.toast("bad", "", e, "", 4.0);
                }
            }
            _ => {}
        }
    }

    pub(super) fn toggle(&mut self, s: &mut Session) {
        if self.open {
            return self.close(s);
        }
        self.open = true;
        self.engaged = true;
        self.noting = None;
        self.help_until = 0.0;
        self.toasts.clear();
        self.moment_shot = self.shoot(s, Shot::Message);
        if self.target.is_none() {
            // What the mouse rests on, in case the message says "this".
            let (x, y) = self.mouse;
            let hit = if s.game.world.input.mouse_captured || self.mouse == (0.0, 0.0) { None } else { super::pick(s, x, y) };
            self.under = hit.map(|n| crate::show::name(&s.game.world, n));
        }
        self.ui.focus("say");
        self.prepare_claude(s);
    }

    pub(super) fn close(&mut self, s: &mut Session) {
        self.open = false;
        self.go_on(s);
        if !self.inspecting {
            self.target = None;
        }
    }

    /// Whatever Claude held is let go. What an open editor holds is not Claude's.
    pub(super) fn go_on(&mut self, s: &mut Session) {
        if let Some(after) = held_after(s) {
            // From here on it is the editor alone that keeps the game still.
            self.held_before |= std::mem::take(after);
        } else if self.held {
            self.held_before = false;
        } else {
            s.held = false;
        }
    }

    /// The game stands still while the overlay needs the player.
    pub(super) fn hold(&mut self, s: &mut Session) {
        let want = self.open || self.form || self.noting.is_some() || self.inspecting || self.rewind.is_some() || self.t < self.resume_at;
        if want && !self.held {
            self.held_before = s.held;
        } else if !want && self.held {
            match held_after(s).filter(|after| **after) {
                // The editor opened meanwhile and keeps the game still.
                Some(after) => *after = self.held_before,
                None => s.held = self.held_before,
            }
            self.refresh_input();
            self.calm_from = self.t + 0.5;
        }
        if want {
            s.held = true;
        }
        self.held = want;
        self.foreign_hold = s.held && !want && held_after(s).is_none();
    }

    pub(super) fn mark(&mut self, s: &mut Session) {
        self.live_edits(s);
        let id = self.notes.marks.len() + 1;
        let w = &s.game.world;
        let (tick, scene) = (w.tick, w.current_scene.clone());
        self.notes.marks.push(Mark { id, t: self.t, tick, scene, note: String::new(), shot: None });
        self.notes.add(self.t, tick, "mark", format!("Mark {id}"));
        s.work.marks.insert(format!("mark-{id}"), crate::session::Mark { tick, state: crate::state::State::of(w) });
        self.saved.push(Saved { id, course: s.game.course() });
        self.shoot(s, Shot::Mark(id));
        self.store.put(Job::Replay("replay.json".into(), Box::new(s.game.recording())));
        self.marked_at = self.t;
        self.toast("", "", format!("Marked as {id}"), "F2 again adds a note, F5 returns here", 3.0);
    }

    pub(super) fn end_note(&mut self, text: &str) {
        let Some(id) = self.noting.take() else { return };
        self.marked_at = f64::NEG_INFINITY;
        let text = text.trim();
        let Some(m) = self.notes.marks.iter_mut().find(|m| m.id == id && !text.is_empty()) else { return };
        m.note = text.into();
        let tick = m.tick;
        self.notes.add(self.t, tick, "mark", format!("Mark {id}: {text}"));
        self.news.push(format!("mark {id} (tick {tick}) got the note: {text}"));
        self.toast("", "", format!("Noted with mark {id}"), "", 2.5);
    }

    /// Back to a mark, the last one if not told which, or to the start of the scene.
    pub(super) fn retry(&mut self, s: &mut Session, id: Option<usize>) -> Result<String, String> {
        let from = s.game.world.tick;
        let i = match id {
            Some(id) => Some(self.saved.iter().position(|m| m.id == id).ok_or_else(|| format!("there is no mark {id}; there are {}", self.saved.len()))?),
            None => self.saved.len().checked_sub(1),
        };
        let place = match i {
            Some(i) => {
                let course = self.saved[i].course.clone();
                self.travel(s, |g| g.resume(&course))?;
                format!("mark {}", self.saved[i].id)
            }
            None => {
                let to = self.watch.entered().max(s.game.range().0);
                self.travel(s, |g| g.seek(to))?;
                "the start of the scene".into()
            }
        };
        self.notes.add(self.t, s.game.world.tick, "rewind", format!("Tries again from {place}"));
        self.banner(format!("Again from {place}"), 1.6);
        self.land(s);
        Ok(format!("tick {from} -> {}: the player goes on from {place}, with all present changes", s.game.world.tick))
    }

    fn back(&mut self, s: &mut Session, ticks: u64) {
        let every = s.game.options.snapshot_every.max(1);
        let now = s.game.world.tick;
        // Snapshots are quick to reach.
        let to = (now.saturating_sub(ticks) / every * every).max(s.game.range().0);
        if to < now {
            if let Err(e) = self.travel(s, |g| g.seek(to)) {
                self.toast("bad", "", e, "", 4.0);
                return;
            }
        }
        let from = self.rewind.as_ref().map_or(now, |r| r.from);
        let secs = from.saturating_sub(s.game.world.tick) as f64 / s.game.world.settings.tick_rate as f64;
        self.banner(if to == s.game.range().0 { "Back at the start".into() } else { format!("Back {secs:.0} s") }, 1.6);
    }

    /// While F4 is held.
    pub(super) fn move_time(&mut self, s: &mut Session) {
        let t = self.t;
        let Some(r) = self.rewind.as_mut().filter(|r| t >= r.next) else { return };
        // The longer, the faster.
        let steps = 1 + ((t - r.since) / 3.0) as u64;
        r.next = t + REPEAT;
        self.back(s, steps * s.game.options.snapshot_every.max(1));
    }

    /// Change the present moment; what was logged on the way did not happen again.
    fn travel(&mut self, s: &mut Session, f: impl FnOnce(&mut Game) -> Result<(), String>) -> Result<(), String> {
        self.live_edits(s);
        s.work.job = None;
        let r = s.elsewhere(|s| f(&mut s.game));
        let w = &mut s.game.world;
        let tick = w.tick;
        w.events.retain(|e| e.tick <= tick);
        w.log.retain(|l| l.tick <= tick || l.source == "build");
        self.watch.moved(&s.game.world);
        self.target = None;
        self.resume_at = self.t + READY;
        r
    }

    /// Arrived for good: live changes that this moment does not know yet come along.
    fn land(&mut self, s: &mut Session) {
        self.resume_at = self.t + READY;
        let tick = s.game.world.tick;
        let known: Vec<Edit> = s.game.recorded().1.range(..=tick).flat_map(|e| e.1.clone()).collect();
        for c in &self.changes {
            let was = c.edits.iter().any(|a| known.contains(&a.edit));
            let list: Vec<Edit> = match c.state {
                State::Undone if was => c.undoing.clone(),
                State::Undone => vec![],
                _ => c.edits.iter().map(|a| a.edit.clone()).collect(),
            };
            for e in list.into_iter().filter(|e| !known.contains(e)) {
                let w = &s.game.world;
                let due = match &e {
                    Edit::Set { node, prop, value } => resolve(w, node).ok().and_then(|id| w.get(id, prop)).is_some_and(|v| v.to_json() != *value),
                    Edit::Spawn { .. } => true,
                    Edit::Free { node } | Edit::Reparent { node, .. } => resolve(w, node).is_ok(),
                    _ => false,
                };
                if due {
                    let _ = s.game.edit(e);
                }
            }
        }
        // These are no new changes.
        s.game.take_applied();
    }

    /// Keep attempts that were left by going back, when they were really played.
    pub(super) fn keep_takes(&mut self, s: &mut Session) {
        for a in s.game.take_abandoned() {
            if a.replay.ticks >= a.from + 30 {
                self.takes += 1;
                self.store.put(Job::Replay(format!("takes/{}.json", self.takes), Box::new(a.replay)));
            }
        }
    }
}
