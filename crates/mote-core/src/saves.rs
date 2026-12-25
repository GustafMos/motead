//! Saved games: the whole running game in a file that later versions of the game still load.
//!
//! A saved game is a snapshot with names around it. Properties and script fields are found by name,
//! and the scene files as they were are kept beside it: what the new version changed in them is
//! applied afterwards, like a hot reload, except where the game itself had changed the value.

use crate::input::Input;
use crate::registry::registry;
use crate::scene::SceneDoc;
use crate::value::{put_str, NodeId, Reader, Value};
use crate::world::{Level, World};
use std::collections::{BTreeMap, BTreeSet};

/// What a menu shows of a saved game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveInfo {
    pub title: String,
    /// Chosen by the game, for example `{"level": 3}`.
    pub data: BTreeMap<String, Value>,
    pub scene: String,
    /// Version of the game that wrote it.
    pub version: String,
    /// Game time in seconds.
    pub seconds: f64,
    /// Seconds since 1970, set by whoever writes the file.
    pub date: i64,
}

impl SaveInfo {
    pub fn to_value(&self) -> Value {
        BTreeMap::from([
            ("title".to_string(), Value::from(&self.title)),
            ("data".into(), self.data.clone().into()),
            ("scene".into(), (&self.scene).into()),
            ("version".into(), (&self.version).into()),
            ("seconds".into(), self.seconds.into()),
            ("date".into(), self.date.into()),
        ])
        .into()
    }
    pub fn from_value(v: &Value) -> SaveInfo {
        let s = |k| v.field(k).as_str().to_string();
        SaveInfo { title: s("title"), data: v.field("data").as_map().cloned().unwrap_or_default(), scene: s("scene"), version: s("version"), seconds: v.field("seconds").as_f64(), date: v.field("date").as_i64() }
    }
}

/// What stays when the game is closed: options and unlocks in `data`, and the saved games that
/// exist. Part of the state, so replays do not depend on the files of a player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct User {
    pub data: BTreeMap<String, Value>,
    pub saves: BTreeMap<String, SaveInfo>,
}

impl User {
    pub fn to_value(&self) -> Value {
        let saves: BTreeMap<String, Value> = self.saves.iter().map(|(k, s)| (k.clone(), s.to_value())).collect();
        BTreeMap::from([("data".to_string(), Value::from(self.data.clone())), ("saves".into(), saves.into())]).into()
    }
    pub fn from_value(v: &Value) -> User {
        User {
            data: v.field("data").as_map().cloned().unwrap_or_default(),
            saves: v.field("saves").as_map().into_iter().flatten().map(|(k, s)| (k.clone(), SaveInfo::from_value(s))).collect(),
        }
    }
}

/// Asked for by a script; the host does it at the end of the tick, when the state is whole.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveRequest {
    Write { slot: String, title: String, data: BTreeMap<String, Value> },
    Load { slot: String },
    Delete { slot: String },
}

/// Slots become file names.
pub fn check_slot(slot: &str) -> Result<(), String> {
    let ok = !slot.is_empty() && slot.len() <= 64 && slot.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    if ok { Ok(()) } else { Err(format!("`{slot}` is no name for a saved game: use up to 64 letters, digits, `-` and `_`")) }
}

/// Key in the user data for changed input bindings.
const BINDINGS: &str = "input.bindings";

const MAGIC: &[u8; 8] = b"MOTESAVE";
/// Raise when the layout of this file changes, and keep reading the older ones.
const FORMAT: u32 = 1;

/// Names of the properties in a snapshot, by node type, in the order of their numbers.
pub(crate) type Schema = BTreeMap<String, Vec<String>>;

impl World {
    /// The running game as a saved game. `info` gets the scene, version and time.
    pub fn write_save(&self, info: &mut SaveInfo) -> Vec<u8> {
        (info.scene, info.version, info.seconds) = (self.current_scene.clone(), self.settings.version.clone(), (self.time * 1000.0).round() / 1000.0);
        let mut head = vec![];
        info.to_value().encode(&mut head);

        let mut o = vec![];
        let types: BTreeSet<_> = self.slots.iter().flatten().map(|n| n.ty).collect();
        o.extend((types.len() as u32).to_le_bytes());
        for t in types {
            let t = &registry().types[t as usize];
            put_str(&mut o, t.name());
            o.extend((t.props.len() as u32).to_le_bytes());
            t.props.iter().for_each(|p| put_str(&mut o, p.name));
        }
        let formats: Vec<_> = self.modules.iter().flatten().map(|m| (m.name(), m.format())).collect();
        o.extend((formats.len() as u32).to_le_bytes());
        for (name, f) in formats {
            put_str(&mut o, name);
            o.extend(f.to_le_bytes());
        }
        let scenes: BTreeSet<&str> = self.slots.iter().flatten().flat_map(|n| n.origins.iter().map(|x| &*x.scene)).collect();
        let scenes: Vec<_> = scenes.into_iter().filter_map(|s| Some((s, String::from_utf8(self.assets.read(s)?.to_vec()).ok()?))).collect();
        o.extend((scenes.len() as u32).to_le_bytes());
        for (path, text) in scenes {
            put_str(&mut o, path);
            put_str(&mut o, &text);
        }
        o.extend(self.snapshot(true));

        // Fast, because the game waits: about a tenth of the time of the best compression.
        let body = miniz_oxide::deflate::compress_to_vec(&o, 1);
        let mut out = MAGIC.to_vec();
        out.extend(FORMAT.to_le_bytes());
        let mut sum = vec![];
        sum.extend((head.len() as u32).to_le_bytes());
        sum.extend(head);
        sum.extend((o.len() as u64).to_le_bytes());
        sum.extend(body);
        out.extend(crate::snapshot::fingerprint(&sum).to_le_bytes());
        out.extend(sum);
        out
    }

    /// Continue a saved game, also one of an earlier version of this game. Options and the list
    /// of saved games stay as they are. On an error the running game goes on unchanged.
    /// Returns what was adapted to this version.
    pub fn load_save(&mut self, data: &[u8]) -> Result<Vec<String>, String> {
        let (info, body) = open(data)?;
        let r = &mut Reader::new(&body);
        let before = self.save_snapshot();
        let user = self.user.clone();
        let done = self.apply_save(r).unwrap_or_else(|| Err("the saved game is damaged".into()));
        self.user = user;
        self.requests.clear();
        let report = match done {
            Ok(r) => r,
            Err(e) => {
                self.load_snapshot(&before).map_err(|b| format!("{e}; and the game before could not be restored: {b}"))?;
                return Err(e);
            }
        };
        // Keys held when it was saved are not held now.
        let captured = self.input.mouse_captured;
        // The seats stay, so that everybody gets theirs back; nobody is connected any more.
        let (beat, mut link) = (self.input.beat, std::mem::take(&mut self.input.link));
        link.players.iter_mut().for_each(|p| (p.here, p.ping, p.behind) = (false, 0, 0));
        self.input = Input::new(self.bindings(), self.settings.deadzone);
        self.input.mouse_captured = captured;
        self.input.beat = beat;
        self.input.link = crate::net::Link { seat: link.seat, players: link.players, ..Default::default() };
        for id in self.subtree(self.root) {
            if self.alive(id) && self.host.as_ref().is_some_and(|h| h.has_method(self, id, "_SaveLoaded")) {
                if let Err(e) = self.call(id, "_SaveLoaded", &[(&info.version).into()]) {
                    self.error("script", id, e);
                }
            }
        }
        Ok(report)
    }

    fn apply_save(&mut self, r: &mut Reader) -> Option<Result<Vec<String>, String>> {
        let mut schema = Schema::new();
        for _ in 0..r.u32()? {
            let name = r.str()?.to_string();
            let props = (0..r.u32()?).map(|_| r.str().map(str::to_string)).collect::<Option<_>>()?;
            schema.insert(name, props);
        }
        if let Some(t) = schema.keys().find(|t| registry().find(t).is_none()) {
            return Some(Err(format!("the saved game has a {t}, which this version of the engine does not know")));
        }
        let mut formats = BTreeMap::new();
        for _ in 0..r.u32()? {
            formats.insert(r.str()?.to_string(), r.u32()?);
        }
        let mut scenes = vec![];
        for _ in 0..r.u32()? {
            scenes.push((r.str()?.to_string(), r.str()?.to_string()));
        }
        if let Err(e) = self.try_load(r, Some((&schema, &formats)))? {
            return Some(Err(e));
        }
        let mut report = vec![];
        for (path, old) in scenes {
            let Some(new) = self.assets.read(&path) else { continue };
            if *new == *old.as_bytes() {
                continue;
            }
            if let (Ok(old), Ok(new)) = (SceneDoc::parse(&old), self.load_scene(&path)) {
                report.extend(self.sync_scene_with(&path, &old, &new, true));
            }
        }
        Some(Ok(report))
    }

    /// Bindings of the project with the player's own ones, see `input.rebind`.
    pub fn bindings(&self) -> BTreeMap<String, Vec<String>> {
        let mut b = self.settings.bindings();
        for (action, l) in self.user.data.get(BINDINGS).and_then(Value::as_map).into_iter().flatten() {
            if b.contains_key(action) {
                b.insert(action.clone(), l.as_list().iter().map(|s| s.as_str().to_string()).collect());
            }
        }
        b
    }

    /// The player's own keys for an action; none goes back to those of the project.
    pub(crate) fn rebind(&mut self, action: &str, to: &[Value]) -> Result<(), String> {
        if !self.input.bindings.contains_key(action) {
            let hint = crate::registry::suggest(action, self.input.bindings.keys().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            return Err(format!("no input action `{action}`.{hint}"));
        }
        to.iter().try_for_each(|b| crate::input::check_binding(b.as_str()))?;
        let mut own = self.user.data.get(BINDINGS).and_then(Value::as_map).cloned().unwrap_or_default();
        if to.is_empty() { own.remove(action) } else { own.insert(action.into(), to.to_vec().into()) };
        self.set_user(BINDINGS, if own.is_empty() { Value::Nil } else { own.into() });
        self.input.bindings = self.bindings();
        Ok(())
    }

    /// Set a value that stays after the game is closed. Nil removes it.
    pub fn set_user(&mut self, key: &str, v: Value) {
        let same = if v == Value::Nil { self.user.data.remove(key).is_none() } else { self.user.data.insert(key.into(), v.clone()) == Some(v) };
        self.user_rev += !same as u64;
    }
}

/// Read only the description of a saved game. Checks the whole file.
pub fn read_info(data: &[u8]) -> Result<SaveInfo, String> {
    check(data).map(|x| x.0)
}

fn check(data: &[u8]) -> Result<(SaveInfo, &[u8]), String> {
    let rest = data.strip_prefix(MAGIC).ok_or("this is not a saved game")?;
    let r = &mut Reader::new(rest);
    match r.u32() {
        Some(FORMAT) => {}
        Some(f) if f > FORMAT => return Err("this saved game was made by a newer version".into()),
        _ => return Err("the saved game is damaged".into()),
    }
    let damaged = || "the saved game is damaged".to_string();
    let sum = r.u64().ok_or_else(damaged)?;
    let rest = &rest[12..];
    if crate::snapshot::fingerprint(rest) != sum {
        return Err(damaged());
    }
    let r = &mut Reader::new(rest);
    let n = r.u32().ok_or_else(damaged)? as usize;
    let head = r.take(n).ok_or_else(damaged)?;
    let info = SaveInfo::from_value(&Reader::new(head).value().ok_or_else(damaged)?);
    Ok((info, &rest[4 + n..]))
}

fn open(data: &[u8]) -> Result<(SaveInfo, Vec<u8>), String> {
    let (info, rest) = check(data)?;
    let damaged = || "the saved game is damaged".to_string();
    let (len, body) = rest.split_at_checked(8).ok_or_else(damaged)?;
    let len = u64::from_le_bytes(len.try_into().unwrap()) as usize;
    // A file from somewhere else must not fill the memory.
    let body = miniz_oxide::inflate::decompress_to_vec_with_limit(body, len.min(1 << 30)).map_err(|_| damaged())?;
    Ok((info, body))
}

/// Arguments of the `save.*` and `user_data.*` functions are checked before this.
pub(crate) fn call_global(w: &mut World, func: &str, a: &[Value]) -> Result<Value, String> {
    let slot = || a[0].as_str().to_string();
    if func.starts_with("save.") && !matches!(func, "save.list" | "save.problem") {
        check_slot(a[0].as_str())?;
    }
    Ok(match func {
        "save.write" => {
            fn has_node(v: &Value) -> bool {
                match v {
                    Value::Node(_) => true,
                    Value::List(l) => l.iter().any(has_node),
                    Value::Map(m) => m.values().any(has_node),
                    _ => false,
                }
            }
            if has_node(&a[2]) {
                return Err("save.write: `data` is for menus and cannot hold nodes; everything in the game is saved anyway".into());
            }
            w.save_problem.clear();
            w.requests.push(SaveRequest::Write { slot: slot(), title: a[1].as_str().into(), data: a[2].as_map().cloned().unwrap_or_default() });
            Value::Nil
        }
        "save.load" => {
            if !w.user.saves.contains_key(a[0].as_str()) {
                w.log(Level::Warning, "save", NodeId::NONE, format!("there is no saved game `{}`", a[0].as_str()));
                return Ok(false.into());
            }
            w.requests.push(SaveRequest::Load { slot: slot() });
            true.into()
        }
        "save.delete" => {
            w.requests.push(SaveRequest::Delete { slot: slot() });
            Value::Nil
        }
        "save.problem" => w.save_problem.as_str().into(),
        "save.exists" => w.user.saves.contains_key(a[0].as_str()).into(),
        "save.list" => {
            let mut l: Vec<_> = w.user.saves.iter().collect();
            l.sort_by_key(|(slot, s)| (std::cmp::Reverse(s.date), *slot));
            l.into_iter().map(|(slot, s)| {
                let mut m = s.to_value().as_map().cloned().unwrap_or_default();
                m.insert("slot".into(), slot.into());
                Value::from(m)
            }).collect::<Vec<_>>().into()
        }
        "user_data.get" => w.user.data.get(a[0].as_str()).unwrap_or(&a[1]).clone(),
        "user_data.set" => {
            w.set_user(a[0].as_str(), a[1].clone());
            Value::Nil
        }
        _ => unreachable!("declared in GLOBALS"),
    })
}
