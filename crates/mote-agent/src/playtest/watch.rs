//! What the playtest notices by itself: deaths, restarts, times, idle spots, button mashing,
//! stutter, errors. Only reads the game.

use super::changes::cut;
use mote_core::glam::Vec3;
use mote_core::input::InputEvent;
use mote_core::nodes::{CollisionObject2D, CollisionObject3D, Node2D, Node3D};
use mote_core::world::Level;
use mote_core::{NodeId, World};
use mote_runtime::Game;
use std::collections::{BTreeMap, HashMap, VecDeque};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Scene,
    Death,
    Goal,
    /// Something worth a look: idle, mashing, repeated failure.
    Odd,
    Error,
}

pub struct Seen {
    pub what: What,
    pub text: String,
}

#[derive(Default)]
struct Failure {
    scene: String,
    at: Vec3,
    near: String,
    count: u32,
}

#[derive(Default)]
pub struct Watch {
    scene: String,
    entered: u64,
    /// Ticks spent, deaths and visits by scene.
    pub scenes: BTreeMap<String, (u64, u32, u32)>,
    player: (u64, NodeId),
    spawn: Vec3,
    at: Vec3,
    last_death: Option<u64>,
    failures: Vec<Failure>,
    presses: HashMap<String, VecDeque<u64>>,
    last_mash: Option<u64>,
    last_input: Option<u64>,
    events: u64,
    log: u64,
    /// Errors by message, for the notes.
    pub errors: BTreeMap<String, u32>,
    pub deaths: u32,
    pub ticks: u64,
}

const DEATH: &[&str] = &["died", "die", "death", "dead", "killed", "exploded", "defeated"];
const OVER: &[&str] = &["game_over", "gameover", "player_died", "player_dead", "player_killed", "lost", "level_failed", "failed"];
const GOAL: &[&str] = &["won", "win", "victory", "level_complete", "level_completed", "level_finished", "goal_reached", "finished_level", "completed"];

pub fn position(w: &World, id: NodeId) -> Option<Vec3> {
    let n = w.get_node(id)?;
    if n.is(Node2D::ID) {
        return Some(w.xform2(id).translation.extend(0.0));
    }
    n.is(Node3D::ID).then(|| w.xform3(id).w_axis.truncate())
}

/// The node that the person controls, as far as one can tell: group `player`, then a scripted
/// node called so, then the only character.
pub fn player(w: &World) -> Option<NodeId> {
    let all = w.subtree(w.root);
    let placed = |id: &&NodeId| position(w, **id).is_some();
    let named = |id: &&NodeId| {
        let n = w.node(**id);
        let is = |s: &str| ["player", "hero"].iter().any(|k| s.to_ascii_lowercase().starts_with(k));
        is(&n.name) || is(n.str(mote_core::nodes::Node::script))
    };
    let body = |id: &&NodeId| w.node(**id).node_type().name().starts_with("CharacterBody");
    let find = |f: &dyn Fn(&&NodeId) -> bool| all.iter().filter(placed).find(|x| f(x)).copied();
    find(&|id| w.in_group(**id, "player")).or_else(|| find(&|id| named(id) && body(id))).or_else(|| find(&named)).or_else(|| find(&body))
}

/// The closest thing that has a name and a place of its own.
pub fn near(w: &World, at: Vec3, not: NodeId) -> Option<String> {
    let mut best: Option<(f32, NodeId)> = None;
    for id in w.subtree(w.scene_root()) {
        let n = w.node(id);
        if id == not || !(n.is(CollisionObject2D::ID) || n.is(CollisionObject3D::ID)) {
            continue;
        }
        let d = position(w, id)?.distance(at);
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, id));
        }
    }
    best.map(|b| w.node(b.1).name.to_string())
}

pub fn point(w: &World, p: Vec3) -> String {
    let flat = player_is_2d(w);
    let n = |x: f32| crate::show::num((x * 10.0).round() as f64 / 10.0);
    if flat { format!("({}, {})", p.x.round(), p.y.round()) } else { format!("({}, {}, {})", n(p.x), n(p.y), n(p.z)) }
}
fn player_is_2d(w: &World) -> bool {
    player(w).and_then(|p| w.get_node(p)).is_none_or(|n| n.is(Node2D::ID))
}

pub fn scene_name(path: &str) -> &str {
    let f = path.rsplit('/').next().unwrap_or(path);
    f.strip_suffix(".scene").unwrap_or(f)
}

/// Name of a source in the words of the project: its action, else the key itself.
fn action(w: &World, source: &str) -> String {
    let hit = w.input.bindings.iter().find(|(a, b)| !a.starts_with("ui_") && b.iter().any(|b| b.trim_end_matches('+') == source));
    hit.map_or_else(|| source.split_once(':').map_or(source, |s| s.1).to_string(), |h| h.0.clone())
}

fn source(e: &InputEvent) -> Option<(String, bool)> {
    Some(match e {
        InputEvent::Key { key, pressed } => (format!("key:{key}"), *pressed),
        InputEvent::MouseButton { button, pressed } => (format!("mouse:{button}"), *pressed),
        InputEvent::PadButton { button, value, .. } => (format!("pad:{button}"), *value > 0.0),
        InputEvent::PadAxis { axis, value, .. } => (format!("axis:{axis}{}", if *value < 0.0 { "-" } else { "" }), value.abs() > 0.3),
        InputEvent::Action { action, strength } => (format!("action:{action}"), *strength > 0.0),
        _ => return None,
    })
}

/// What was pressed during the last ticks: `right 3.2s, jump x4`.
pub fn input_summary(g: &Game, ticks: u64) -> String {
    let w = &g.world;
    let (now, rate) = (w.tick, w.settings.tick_rate as f64);
    let from = now.saturating_sub(ticks);
    let mut held: BTreeMap<String, u64> = BTreeMap::new();
    let mut sum: BTreeMap<String, (u64, u32)> = BTreeMap::new();
    let mut mouse = false;
    // Keys may have gone down before the time that is asked for.
    for (t, list) in g.recorded().0.range(from.saturating_sub(1800)..=now) {
        for e in list {
            mouse |= *t > from && matches!(e, InputEvent::MouseMove { .. });
            if matches!(e, InputEvent::ReleaseAll) {
                for (s, since) in std::mem::take(&mut held) {
                    sum.entry(s).or_default().0 += t.saturating_sub(since.max(from));
                }
            }
            let Some((s, on)) = source(e) else { continue };
            if on {
                if !held.contains_key(&s) {
                    held.insert(s.clone(), *t);
                    if *t > from {
                        sum.entry(s).or_default().1 += 1;
                    }
                }
            } else if let Some(since) = held.remove(&s) {
                sum.entry(s).or_default().0 += t.saturating_sub(since.max(from));
            }
        }
    }
    for (s, since) in held {
        sum.entry(s).or_default().0 += now - since.max(from).min(now);
    }
    let mut by: BTreeMap<String, (u64, u32)> = BTreeMap::new();
    for (s, (t, n)) in sum {
        let e = by.entry(action(w, &s)).or_default();
        (e.0, e.1) = (e.0 + t, e.1 + n);
    }
    let mut out: Vec<String> = by.into_iter().filter(|(_, (t, n))| *t > 0 || *n > 0).map(|(a, (t, n))| {
        let s = t as f64 / rate;
        if n > 1 { format!("{a} x{n} ({s:.1}s)") } else { format!("{a} {s:.1}s") }
    }).collect();
    if mouse {
        out.push("mouse moved".into());
    }
    if out.is_empty() { "nothing".into() } else { out.join(", ") }
}

impl Watch {
    /// The controlled node, looked up again when the tree has changed.
    pub fn who(&mut self, w: &World) -> Option<NodeId> {
        if self.player.0 != w.tree_rev || !w.alive(self.player.1) {
            self.player = (w.tree_rev, player(w).unwrap_or(NodeId::NONE));
        }
        w.alive(self.player.1).then_some(self.player.1)
    }

    /// Tick at which the present scene began.
    pub fn entered(&self) -> u64 {
        self.entered
    }

    /// Going back in time, or a restart: what follows starts from here.
    pub fn moved(&mut self, w: &World) {
        self.last_input = Some(w.tick);
        self.presses.clear();
        self.last_death = Some(w.tick);
        if let Some(p) = self.who(w).and_then(|p| position(w, p)) {
            self.at = p;
        }
        if self.scene != w.current_scene {
            self.scene = w.current_scene.clone();
            self.entered = w.tick;
            self.spawn = self.at;
        }
        self.entered = self.entered.min(w.tick);
        self.events = w.events.back().map_or(self.events, |e| e.seq);
    }

    pub fn tick(&mut self, g: &Game) -> Vec<Seen> {
        let w = &g.world;
        let (now, rate) = (w.tick, w.settings.tick_rate as u64);
        let secs = |t: u64| t as f64 / rate as f64;
        let mut out = vec![];
        self.ticks += 1;
        let old = self.player.1;
        let who = self.who(w);
        let old_name = |p: &str| w.get_node(old).is_none() && !old.is_none() && p.rsplit('/').next().is_some_and(|n| n.to_ascii_lowercase().starts_with("player"));

        // Events since the last tick.
        let mut died: Option<String> = None;
        let mut entered = None;
        let mine = who.map(|p| w.path_of(p)).unwrap_or_default();
        for e in w.events.iter().rev().take_while(|e| e.seq > self.events).collect::<Vec<_>>().into_iter().rev() {
            match e.kind {
                "scene" => entered = Some(e.detail.clone()),
                "free" if old_name(&e.node) => died = Some("the player node was removed".into()),
                "signal" => {
                    let s = e.detail.to_ascii_lowercase();
                    let own = !mine.is_empty() && e.node.starts_with(&mine);
                    if OVER.contains(&s.as_str()) || own && DEATH.contains(&s.as_str()) {
                        died = Some(format!("signal {}", e.detail));
                    } else if GOAL.contains(&s.as_str()) {
                        out.push(Seen { what: What::Goal, text: format!("signal {} after {:.0} s in {}", e.detail, secs(now - self.entered.min(now)), scene_name(&w.current_scene)) });
                    }
                }
                _ => {}
            }
        }
        self.events = w.events.back().map_or(self.events, |e| e.seq);

        let was = self.at;
        if let Some(p) = who.and_then(|p| position(w, p)) {
            // Thrown back to the start of the level without a signal.
            let far = if player_is_2d(w) { w.settings.window.width as f32 * 0.12 } else { 4.0 };
            if entered.is_none() && !self.scene.is_empty() && p.distance(was) > far && p.distance(self.spawn) < far * 0.1 {
                died.get_or_insert("back at the start".into());
            }
            self.at = p;
        }
        let scene_before = self.scene.clone();
        if let Some(path) = entered.or_else(|| self.scene.is_empty().then(|| w.current_scene.clone())) {
            let again = path == self.scene;
            let s = self.scenes.entry(path.clone()).or_default();
            s.2 += 1;
            let text = if self.scene.is_empty() {
                format!("Starts in {}", scene_name(&path))
            } else if again {
                format!("{} starts again after {:.0} s", scene_name(&path), secs(now - self.entered.min(now)))
            } else {
                format!("{} → {} after {:.0} s", scene_name(&self.scene), scene_name(&path), secs(now - self.entered.min(now)))
            };
            if again && died.is_none() {
                died = Some("level restarted".into());
            } else {
                out.push(Seen { what: What::Scene, text });
            }
            (self.scene, self.entered, self.spawn) = (path, now, self.at);
        }
        self.scenes.entry(self.scene.clone()).or_default().0 += 1;
        if let Some(why) = died.filter(|_| self.last_death.is_none_or(|t| now.saturating_sub(t) > rate)) {
            self.last_death = Some(now);
            self.deaths += 1;
            self.scenes.entry(scene_before.clone()).or_default().1 += 1;
            let place = near(w, was, who.unwrap_or(NodeId::NONE)).map(|n| format!(", near {n}")).unwrap_or_default();
            out.push(Seen { what: What::Death, text: format!("Lost a life at {}{place} ({why})", point(w, was)) });
            out.extend(self.failed(w, &scene_before, was, place));
        }

        out.extend(self.hands(g, now, rate));
        for l in w.log.iter().rev().take_while(|l| l.seq > self.log).collect::<Vec<_>>().into_iter().rev().filter(|l| l.level == Level::Error) {
            let n = self.errors.entry(format!("{}: {}", l.source, cut(&l.message, 300))).or_default();
            *n += 1;
            // A failed build is told with its change.
            if *n == 1 && l.source != "build" {
                out.push(Seen { what: What::Error, text: format!("{}{}: {}", l.source, if l.node.is_empty() { String::new() } else { format!(" {}", l.node) }, cut(&l.message, 300)) });
            }
        }
        self.log = w.log.back().map_or(self.log, |l| l.seq.max(self.log));
        out
    }

    fn failed(&mut self, w: &World, scene: &str, at: Vec3, near: String) -> Option<Seen> {
        let r = if player_is_2d(w) { w.settings.window.width as f32 * 0.1 } else { 3.0 };
        let i = self.failures.iter().position(|f| f.scene == scene && f.at.distance(at) < r).unwrap_or_else(|| {
            self.failures.push(Failure { scene: scene.into(), at, near, count: 0 });
            self.failures.len() - 1
        });
        let f = &mut self.failures[i];
        f.count += 1;
        matches!(f.count, 3 | 5 | 8 | 12 | 20).then(|| Seen { what: What::Odd, text: format!("Failed {} times at the same place, {}{} in {}", f.count, point(w, f.at), f.near, scene_name(scene)) })
    }

    /// Idle time and hammering on a button.
    fn hands(&mut self, g: &Game, now: u64, rate: u64) -> Option<Seen> {
        let w = &g.world;
        let list = g.recorded().0.get(&now)?;
        let idle = self.last_input.map_or(0, |t| now.saturating_sub(t));
        self.last_input = Some(now);
        let mut out = (idle > 20 * rate && !w.paused).then(|| Seen { what: What::Odd, text: format!("No input for {:.0} s at {} in {}", idle as f64 / rate as f64, point(w, self.at), scene_name(&w.current_scene)) });
        for (s, on) in list.iter().filter_map(source) {
            if !on || s.starts_with("axis:") {
                continue;
            }
            let p = self.presses.entry(s.clone()).or_default();
            p.push_back(now);
            while p.front().is_some_and(|t| now - t > rate * 3 / 2) {
                p.pop_front();
            }
            if p.len() >= 8 && self.last_mash.is_none_or(|t| now.saturating_sub(t) > rate * 15) {
                self.last_mash = Some(now);
                out = Some(Seen { what: What::Odd, text: format!("Hammered on {} ({} times in 1.5 s) at {} in {}", action(w, &s), p.len(), point(w, self.at), scene_name(&w.current_scene)) });
            }
        }
        out
    }

    /// Times and failures by scene, for the summary.
    pub fn table(&self, rate: u32) -> Vec<(String, f64, u32, u32)> {
        self.scenes.iter().filter(|s| s.1 .0 > 0).map(|(n, (t, d, v))| (scene_name(n).to_string(), *t as f64 / rate as f64, *d, *v)).collect()
    }
    pub fn hard_places(&self) -> Vec<String> {
        let mut v: Vec<&Failure> = self.failures.iter().filter(|f| f.count >= 2).collect();
        v.sort_by_key(|f| std::cmp::Reverse(f.count));
        v.iter().take(5).map(|f| format!("{}× at ({}, {}){} in {}", f.count, f.at.x.round(), f.at.y.round(), f.near, scene_name(&f.scene))).collect()
    }
}
