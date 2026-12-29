//! What happened so far: every input event, every live edit and regular snapshots. Together
//! they rebuild any earlier tick exactly.

use mote_core::input::InputEvent;
use mote_core::{NodeId, Value, World};
use crate::store::Begin;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

/// A change made to the running game from outside, recorded so replays contain it.
/// Nodes are named by path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Edit {
    Set { node: String, prop: String, value: Json },
    Call { node: String, method: String, #[serde(default)] args: Vec<Json> },
    Global { func: String, #[serde(default)] args: Vec<Json> },
    Emit { node: String, signal: String, #[serde(default)] args: Vec<Json> },
    /// `what` is a node type or a `.scene` file.
    Spawn { what: String, parent: String, #[serde(default)] name: String, #[serde(default)] props: BTreeMap<String, Json> },
    Free { node: String },
    Reparent { node: String, parent: String },
    /// A project file changed on disk; `None` where it did not exist. Recorded by the game, not
    /// for callers. `quiet`: the running nodes already had what the file now says.
    File { file: String, before: Option<String>, after: Option<String>, #[serde(default)] quiet: bool },
    /// A saved game was written, or deleted without `info`. Recorded by the game, not for callers.
    Saved { slot: String, #[serde(default)] info: Option<String> },
    /// Newly built scripts took over; the changed `.cs` files come before this as `File`.
    Scripts { version: usize },
}

/// Find a node by path, or by a unique name anywhere in the tree.
pub fn resolve(w: &World, path: &str) -> Result<NodeId, String> {
    let scene = w.scene_root();
    if path.is_empty() || path == "." {
        return Ok(scene);
    }
    let by_name = || {
        let hits: Vec<NodeId> = w.subtree(w.root).into_iter().filter(|n| &*w.node(*n).name == path).collect();
        (hits.len() == 1).then(|| hits[0])
    };
    w.find(scene, path).or_else(|| w.find(w.root, path)).or_else(by_name).ok_or_else(|| {
        let names: Vec<String> = w.subtree(w.root).into_iter().map(|n| w.path_of(n)).collect();
        let last = path.rsplit('/').next().unwrap_or(path);
        let same: Vec<&str> = names.iter().filter(|n| n.rsplit('/').next() == Some(last)).map(String::as_str).take(5).collect();
        if !same.is_empty() {
            return format!("no node `{path}`. Nodes called {last}: {}", same.join(", "));
        }
        match mote_core::registry::suggest(last, names.iter().filter_map(|n| n.rsplit('/').next())) {
            Some(s) => format!("no node `{path}`. Did you mean `{}`?", names.iter().find(|n| n.ends_with(&format!("/{s}"))).unwrap()),
            None => format!("no node `{path}`"),
        }
    })
}

/// JSON to a value; `{"node": "/root/..."}` becomes a node handle.
fn arg(w: &World, j: &Json) -> Result<Value, String> {
    match j.as_object().filter(|o| o.len() == 1).and_then(|o| o.get("node")).and_then(Json::as_str) {
        Some(p) => resolve(w, p).map(Value::Node),
        None => Ok(Value::from_json(j)),
    }
}

impl Edit {
    /// Run the edit. The result is the value returned by the call, or the path of a new node.
    pub fn apply(&self, w: &mut World) -> Result<Json, String> {
        let args = |w: &World, a: &[Json]| a.iter().map(|j| arg(w, j)).collect::<Result<Vec<_>, _>>();
        let show = |w: &World, v: Value| match v {
            Value::Node(n) if w.alive(n) => Json::from(w.path_of(n)),
            v => v.to_json(),
        };
        Ok(match self {
            Edit::Set { node, prop, value } => {
                let id = resolve(w, node)?;
                let v = arg(w, value)?;
                // Tools may also change fields that the script does not export.
                let host = w.host().filter(|_| w.node(id).script_attached && w.node(id).node_type().prop(prop).is_none() && w.get(id, prop).is_none());
                match host.and_then(|h| h.set_field(w, id, prop, v.clone())) {
                    Some(r) => r.map_err(|e| format!("{prop}: {e}"))?,
                    None => w.set(id, prop, v)?,
                }
                w.get(id, prop).map(|v| show(w, v)).unwrap_or(Json::Null)
            }
            Edit::Call { node, method, args: a } => {
                let id = resolve(w, node)?;
                let a = args(w, a)?;
                let r = w.call(id, method, &a)?;
                show(w, r)
            }
            Edit::Global { func, args: a } => {
                let a = args(w, a)?;
                let r = w.call_global(func, &a)?;
                show(w, r)
            }
            Edit::Emit { node, signal, args: a } => {
                let id = resolve(w, node)?;
                let a = args(w, a)?;
                w.emit(id, signal, &a);
                Json::Null
            }
            Edit::Spawn { what, parent, name, props } => {
                let parent = resolve(w, parent)?;
                let p: BTreeMap<String, Value> = props.iter().map(|(k, v)| (k.clone(), Value::from_json(v))).collect();
                let func = if what.ends_with(".scene") { "tree.instantiate" } else { "tree.create" };
                let id = w.call_global(func, &[what.into(), parent.into(), p.into(), name.into()])?;
                show(w, id)
            }
            Edit::Free { node } => {
                let id = resolve(w, node)?;
                if id == w.root {
                    return Err("the root cannot be freed".into());
                }
                w.free_now(id);
                Json::Null
            }
            Edit::Reparent { node, parent } => {
                let (id, p) = (resolve(w, node)?, resolve(w, parent)?);
                w.reparent(id, p, true)?;
                w.path_of(id).into()
            }
            Edit::Saved { slot, info } => {
                match info {
                    Some(i) => {
                        let v = crate::store::unpack(i).ok_or("damaged description of a saved game")?;
                        w.user.saves.insert(slot.clone(), mote_core::saves::SaveInfo::from_value(&v));
                    }
                    None => {
                        w.user.saves.remove(slot);
                    }
                }
                Json::Null
            }
            Edit::File { file, .. } => return Err(format!("change {file} on disk; the running game follows")),
            Edit::Scripts { .. } => return Err("change the .cs files on disk; the running game follows".into()),
        })
    }
}

#[derive(Clone)]
pub(crate) struct Snap {
    pub data: Arc<[u8]>,
    /// Restoring gives exactly the same future; false while a script waits in an `await`.
    pub exact: bool,
}

#[derive(Default, Clone)]
pub(crate) struct Timeline {
    pub inputs: BTreeMap<u64, Vec<InputEvent>>,
    /// Applied after the step of that tick, in order.
    pub edits: BTreeMap<u64, Vec<Edit>>,
    pub snaps: BTreeMap<u64, Snap>,
    /// Fingerprints taken while playing, at ticks without edits.
    pub hashes: BTreeMap<u64, u64>,
    pub end: u64,
    pub first: u64,
    pub begin: Begin,
    /// Counts the saved games that were loaded.
    pub begun: u64,
    /// Text files and script version at the start.
    pub base: Rc<BTreeMap<String, String>>,
    pub base_scripts: usize,
    pub abandoned: Vec<Left>,
    /// The course behind this tick is in `abandoned` already.
    pub kept: Option<u64>,
    /// Changes whenever recorded ticks are replaced.
    pub forks: u64,
}

/// A course of the game that was left by going back and playing on differently.
#[derive(Clone, Debug)]
pub struct Abandoned {
    /// Last tick it shares with the course that replaced it.
    pub from: u64,
    pub replay: Replay,
}

/// How an [`Abandoned`] course is kept. The files at its start are the same for nearly all of them, a copy of
/// every text file of the project, so they are shared and copied only when the course is asked for.
#[derive(Clone)]
pub(crate) struct Left {
    pub from: u64,
    replay: Replay,
    files: Rc<BTreeMap<String, String>>,
}

impl Left {
    pub fn into_abandoned(self) -> Abandoned {
        Abandoned { from: self.from, replay: Replay { files: (*self.files).clone(), ..self.replay } }
    }

    /// Roughly the memory a course holds beside the shared files.
    fn bytes(&self) -> usize {
        let r = &self.replay;
        // An event or an edit with its place in the map is about a hundred bytes.
        (r.inputs.len() + r.edits.len()) * 100 + r.hashes.len() * 48 + r.begin.save.len() + r.begin.user.len() + r.begin.moment.len()
    }
}

/// Most courses kept until somebody takes them, and most memory for all of them together. A window in which
/// saved games are loaded again and again would otherwise grow without end.
const LEFT: usize = 100;
const LEFT_BYTES: usize = 128 << 20;

/// A moment together with everything that led there, see [`crate::Game::course`].
#[derive(Clone)]
pub struct Course {
    pub(crate) time: Timeline,
    pub tick: u64,
}

impl Timeline {
    /// Forget everything after `tick`: the game takes a new course.
    pub fn fork(&mut self, tick: u64) {
        self.keep(tick);
        self.kept = None;
        self.forks += 1;
        self.inputs.split_off(&(tick + 1));
        self.edits.split_off(&(tick + 1));
        self.snaps.split_off(&(tick + 1));
        self.hashes.split_off(&(tick + 1));
        self.end = tick;
    }

    /// Forget everything: a saved game was loaded.
    pub fn begin_again(&mut self, tick: u64, begin: Begin) {
        if self.end > self.first {
            self.keep(self.first);
        }
        let abandoned = std::mem::take(&mut self.abandoned);
        *self = Timeline { first: tick, end: tick, begin, begun: self.begun + 1, forks: self.forks + 1, abandoned, ..Default::default() };
    }

    /// Forget everything: the state of another player's computer replaced this one's. The course before is
    /// not kept, because that game goes on and does not take another turn.
    #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
    pub fn taken_over(&mut self, tick: u64, begin: Begin) {
        let abandoned = std::mem::take(&mut self.abandoned);
        *self = Timeline { first: tick, end: tick, begin, begun: self.begun + 1, forks: self.forks + 1, abandoned, ..Default::default() };
    }

    /// Remember the present course before something after `tick` changes.
    pub fn keep(&mut self, tick: u64) {
        if self.end > tick && self.kept != Some(tick) {
            let replay = self.replay_without_files(self.end);
            self.abandoned.push(Left { from: tick, replay, files: self.base.clone() });
            let mut bytes: usize = self.abandoned.iter().map(Left::bytes).sum();
            while self.abandoned.len() > 1 && (self.abandoned.len() > LEFT || bytes > LEFT_BYTES) {
                bytes -= self.abandoned.remove(0).bytes();
            }
        }
        self.kept = Some(tick);
    }

    /// Up to a tick, without the names, which the game knows.
    pub fn replay(&self, ticks: u64) -> Replay {
        Replay { files: (*self.base).clone(), ..self.replay_without_files(ticks) }
    }

    fn replay_without_files(&self, ticks: u64) -> Replay {
        Replay {
            game: String::new(),
            version: String::new(),
            seed: 0,
            scene: String::new(),
            ticks,
            inputs: self.inputs.range(..=ticks).map(|(k, v)| (*k, v.clone())).collect(),
            edits: self.edits.range(..=ticks).map(|(k, v)| (*k, v.clone())).collect(),
            hashes: self.hashes.range(..=ticks).map(|(k, v)| (*k, format!("{v:016x}"))).collect(),
            files: BTreeMap::new(),
            begin: self.begin.clone(),
        }
    }

    pub fn record(&mut self, tick: u64, e: Edit) {
        let list = self.edits.entry(tick).or_default();
        // Something dragged by hand while the game stands still takes many values at one tick; only the last counts.
        if let (Some(Edit::Set { node, prop, value }), Edit::Set { node: n, prop: p, value: v }) = (list.last_mut(), &e) {
            if node == n && prop == p {
                value.clone_from(v);
                self.hashes.remove(&tick);
                self.kept = None;
                return;
            }
        }
        list.push(e);
        self.hashes.remove(&tick);
        self.kept = None;
    }

    /// The part up to `tick` with few snapshots: the start, and the two nearest to the end.
    pub fn short(&self, tick: u64) -> Timeline {
        let cut = |m: &BTreeMap<u64, Snap>| {
            let near: Vec<u64> = m.range(..=tick).rev().take(2).map(|s| *s.0).collect();
            m.iter().filter(|(t, _)| **t == self.first || near.contains(t)).map(|(t, s)| (*t, s.clone())).collect()
        };
        Timeline {
            inputs: self.inputs.range(..=tick).map(|(k, v)| (*k, v.clone())).collect(),
            edits: self.edits.range(..=tick).map(|(k, v)| (*k, v.clone())).collect(),
            hashes: self.hashes.range(..=tick).map(|(k, v)| (*k, *v)).collect(),
            snaps: cut(&self.snaps),
            end: tick,
            first: self.first,
            base: self.base.clone(),
            begin: self.begin.clone(),
            begun: self.begun,
            base_scripts: self.base_scripts,
            ..Default::default()
        }
    }

    /// Last tick up to which both courses are the same.
    pub fn shared_with(&self, o: &Timeline) -> u64 {
        fn first<T: PartialEq>(a: &BTreeMap<u64, T>, b: &BTreeMap<u64, T>) -> u64 {
            let one = |a: &BTreeMap<u64, T>, b: &BTreeMap<u64, T>| a.iter().find(|(k, v)| b.get(k) != Some(v)).map_or(u64::MAX, |x| *x.0);
            one(a, b).min(one(b, a))
        }
        if self.begin != o.begin || self.first != o.first || self.base != o.base || self.base_scripts != o.base_scripts {
            return 0;
        }
        first(&self.inputs, &o.inputs).min(first(&self.edits, &o.edits)).saturating_sub(1).min(self.end).min(o.end)
    }

    /// Text files that differ from the start, and the script version, before the edits of `tick`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn files_at(&self, tick: u64) -> (BTreeMap<String, Option<String>>, usize) {
        let (mut files, mut scripts) = (BTreeMap::new(), self.base_scripts);
        for e in self.edits.range(..tick).flat_map(|e| e.1) {
            match e {
                Edit::File { file, after, .. } => {
                    files.insert(file.clone(), after.clone());
                }
                Edit::Scripts { version } => scripts = *version,
                _ => {}
            }
        }
        files.retain(|f, t| self.base.get(f) != t.as_ref());
        (files, scripts)
    }

    /// Thin out old snapshots until they fit `limit` bytes. The first one always stays, so a
    /// full replay remains possible.
    pub fn trim(&mut self, limit: usize) {
        while self.snaps.len() > 3 && self.snaps.values().map(|s| s.data.len()).sum::<usize>() > limit {
            let keys: Vec<u64> = self.snaps.keys().copied().collect();
            // Drop the one whose neighbours are closest relative to its age.
            let score = |i: usize| (keys[i + 1] - keys[i - 1]) as f64 / (self.end + 60 - keys[i]) as f64;
            let worst = (1..keys.len() - 1).min_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap();
            self.snaps.remove(&keys[worst]);
        }
    }

    /// Best snapshot to rebuild `tick` from.
    pub fn before(&self, tick: u64) -> Option<(u64, &Snap)> {
        let at = |exact: bool| self.snaps.range(..=tick).rev().find(|(_, s)| s.exact || !exact).map(|(t, s)| (*t, s));
        at(true).or_else(|| at(false))
    }
}

/// A recorded session, saved as JSON.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replay {
    pub game: String,
    pub version: String,
    pub seed: u64,
    pub scene: String,
    pub ticks: u64,
    pub inputs: BTreeMap<u64, Vec<InputEvent>>,
    pub edits: BTreeMap<u64, Vec<Edit>>,
    /// State fingerprints, to notice when the game no longer behaves as recorded.
    pub hashes: BTreeMap<u64, String>,
    /// All text files of the project at the start. Then the replay plays with these and the
    /// `File` edits instead of the files on disk, so it stays exact when development goes on.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
    /// User data and the saved game that it starts from.
    #[serde(default, skip_serializing_if = "Begin::is_plain")]
    pub begin: Begin,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReplayError {
    /// Last tick with the recorded state.
    pub same_until: u64,
    pub different_at: u64,
}

#[cfg(test)]
mod memory {
    use super::*;

    /// Every saved game loaded in a window leaves a course behind. What is kept of them must not grow without
    /// end, and must not hold a copy of the project's files each.
    #[test]
    fn courses_left_behind_stay_small() {
        let base = Rc::new(BTreeMap::from([("main.scene".to_string(), "x".repeat(1 << 20))]));
        let mut t = Timeline { base: base.clone(), ..Default::default() };
        for round in 0..LEFT as u64 * 3 {
            t.inputs.insert(t.end + 1, Vec::new());
            t.end += 20_000;
            for tick in t.end - 20_000..t.end {
                t.inputs.insert(tick, Vec::new());
            }
            t.begin_again(round, Begin::default());
            t.base = base.clone();
            t.end = t.first + 1;
        }
        assert!(t.abandoned.len() <= LEFT, "{} courses", t.abandoned.len());
        assert!(t.abandoned.iter().map(Left::bytes).sum::<usize>() <= LEFT_BYTES);
        assert!(t.abandoned.iter().all(|a| Rc::ptr_eq(&a.files, &base)), "a course copied the files");
        assert_eq!(t.abandoned.pop().unwrap().into_abandoned().replay.files, *base);
    }
}
