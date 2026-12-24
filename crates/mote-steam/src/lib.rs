//! Steam, as an optional part of a game. Two halves:
//!
//! - [`Steam`] is a module of the world: the `steam.*` functions for scripts and what is known about
//!   Steam. It talks to nobody. Everything it knows arrives as input events, so recordings
//!   repeat it on computers without Steam, and tests can play Steam themselves.
//! - `Client` (feature `client`) loads the library of the Steamworks SDK while the game runs, carries out
//!   what scripts ordered and reports what changed. Hosts with a window own one.
//!
//! Nothing of the SDK is in this repository or linked: Valve lets developers pass its library on
//! only with their game. docs/STEAM.md has the guide.

#[cfg(all(feature = "client", not(target_arch = "wasm32")))]
mod client;
#[cfg(all(feature = "client", not(target_arch = "wasm32")))]
pub mod net;
#[cfg(all(feature = "client", not(target_arch = "wasm32")))]
mod raw;
#[cfg(all(feature = "sdk", not(target_arch = "wasm32")))]
pub mod sdk;

#[cfg(all(feature = "client", not(target_arch = "wasm32")))]
pub use client::{library_name, Client, Start};

use mote_core::input::InputEvent;
use mote_core::sig::bind;
use mote_core::world::{Args, CallResult, GlobalDef, Level, Module, Phase};
use mote_core::{NodeId, Value, World};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;

/// Name of the service in [`InputEvent::Service`].
pub const SERVICE: &str = "steam";

/// What is known about Steam, by name. Empty when it is off. Ids are texts, because they do not fit
/// into the whole numbers of scripts.
pub type Facts = BTreeMap<String, Json>;

/// Something a script asked for: name of the function without `steam.`, and its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub what: &'static str,
    pub args: Vec<Value>,
}

static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "steam.is_on", sig: "() -> Bool", doc: "The game is connected to Steam. False in releases without Steam, in tests and in browsers; everything else here then does nothing and answers with nothing." },
    GlobalDef { name: "steam.user_id", sig: "() -> Str", doc: "The player's 64 bit Steam id as text." },
    GlobalDef { name: "steam.user_name", sig: "() -> Str", doc: "The player's name on Steam." },
    GlobalDef { name: "steam.language", sig: "() -> Str", doc: "Language chosen for the game on Steam, in Steam's words, such as \"english\", \"german\" or \"schinese\"." },
    GlobalDef { name: "steam.is_deck", sig: "() -> Bool", doc: "The game runs on a Steam Deck." },
    GlobalDef { name: "steam.overlay_open", sig: "() -> Bool", doc: "Steam's overlay covers the game. A game for one player should pause then." },
    GlobalDef { name: "steam.unlock", sig: "(achievement: Str)", doc: "Give the player an achievement, by its API name on Steam's partner site. Again does nothing." },
    GlobalDef { name: "steam.is_unlocked", sig: "(achievement: Str) -> Bool", doc: "The player has this achievement." },
    GlobalDef { name: "steam.achievements", sig: "() -> Map", doc: "All achievements of the game by API name, true for those the player has." },
    GlobalDef { name: "steam.show_progress", sig: "(achievement: Str, now: Int, goal: Int)", doc: "Show how far the player is with an achievement, as in 20 of 50. Only a message; it does not unlock." },
    GlobalDef { name: "steam.lock", sig: "(achievement: Str)", doc: "Take an achievement away again, for testing." },
    GlobalDef { name: "steam.get_stat", sig: "(name: Str) -> Float", doc: "A number that Steam keeps for the player. It must exist on Steam's partner site and be listed in mote.toml under `[steam] stats`." },
    GlobalDef { name: "steam.set_stat", sig: "(name: Str, value: Float)", doc: "Change a number that Steam keeps for the player. It is sent once a minute, with the next achievement and at the end." },
    GlobalDef { name: "steam.submit_score", sig: "(board: Str, score: Int, keep_best: Bool = true)", doc: "Enter a score into a leaderboard of Steam's partner site. The answer is the event \"score\" with `rank`." },
    GlobalDef { name: "steam.load_scores", sig: "(board: Str, first: Int = 1, last: Int = 10, of: Str = \"all\")", doc: "Ask for lines of a leaderboard. `of` is \"all\", \"friends\" (all of them), or \"near\": then `first` and `last` count from the player, as -5 and 5. The answer is the event \"scores\"." },
    GlobalDef { name: "steam.set_presence", sig: "(key: Str, value: Str)", doc: "What friends see of the game: `steam_display` names a line of the texts for rich presence on the partner site, other keys fill its gaps. An empty value removes a key." },
    GlobalDef { name: "steam.open_overlay", sig: "(page: Str = \"Friends\")", doc: "Open Steam's overlay: Friends, Community, Players, Settings, OfficialGameGroup, Stats, Achievements, or an address that begins with https://." },
    GlobalDef { name: "steam.open_lobby", sig: "(players: Int = 4, kind: Str = \"friends\")", doc: "Open a lobby for this many players and enter it. `kind`: \"private\" (only by invitation), \"friends\" (friends can join) or \"public\" (`find_lobbies` finds it). The answer is the event \"lobby\"." },
    GlobalDef { name: "steam.join_lobby", sig: "(id: Str)", doc: "Enter a lobby, for example that of the event \"join\". The answer is the event \"lobby\"." },
    GlobalDef { name: "steam.leave_lobby", sig: "()", doc: "Leave the lobby." },
    GlobalDef { name: "steam.lobby", sig: "() -> Map", doc: "The lobby the player is in: id, owner, limit, data (texts by key) and members, a list of maps with id and name. Empty without one." },
    GlobalDef { name: "steam.set_lobby_data", sig: "(key: Str, value: Str)", doc: "A text that every member sees in `steam.lobby`. Only the owner can set it." },
    GlobalDef { name: "steam.set_lobby_open", sig: "(open: Bool)", doc: "Let others join the lobby or not, for example once the game has begun. Only the owner can." },
    GlobalDef { name: "steam.invite", sig: "()", doc: "Open Steam's list of friends to invite into the lobby." },
    GlobalDef { name: "steam.find_lobbies", sig: "(data: Map = {}, limit: Int = 50)", doc: "Look for public lobbies of this game whose data has these texts. The answer is the event \"lobbies\"." },
    GlobalDef { name: "steam.events", sig: "() -> List", doc: "What came from Steam in this tick, as maps with `event`: \"join\" (the player accepted an invitation or chose Join Game; `lobby` is its id), \"lobby\" (entered `lobby`, or `error`), \"lobbies\" (`lobbies`: list of maps with id, members, limit, data), \"score\" (board, score, rank, changed), \"scores\" (board, scores: list of maps with rank, id, name, score). What failed has `error`." },
];

/// Functions that only order something.
const ORDERS: &[&str] = &["unlock", "show_progress", "lock", "set_stat", "submit_score", "load_scores", "set_presence", "open_overlay", "open_lobby", "join_lobby", "leave_lobby", "set_lobby_data", "set_lobby_open", "invite", "find_lobbies"];

#[derive(Default)]
pub struct Steam {
    facts: Facts,
    events: Vec<Value>,
    orders: Vec<Order>,
}

impl Steam {
    pub fn new() -> Steam {
        Steam::default()
    }
    /// A game that starts with this knowledge.
    pub fn knowing(facts: Facts) -> Steam {
        Steam { facts, ..Steam::default() }
    }
    pub fn facts(&self) -> &Facts {
        &self.facts
    }
    /// What scripts asked for since the last call.
    pub fn take_orders(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.orders)
    }
    /// The event that brings the game from what it knows to `now`; none when it is up to date. After
    /// loading a saved game or going back in time, too.
    pub fn update(&self, now: &Facts) -> Option<InputEvent> {
        let mut changed: serde_json::Map<String, Json> = now.iter().filter(|(k, v)| self.facts.get(*k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        changed.extend(self.facts.keys().filter(|k| !now.contains_key(*k)).map(|k| (k.clone(), Json::Null)));
        (!changed.is_empty()).then(|| InputEvent::Service { name: SERVICE.into(), data: json!({"facts": changed}) })
    }

    fn on(&self) -> bool {
        !self.facts.is_empty()
    }
    fn fact(&self, name: &str) -> &Json {
        self.facts.get(name).unwrap_or(&Json::Null)
    }
    fn text(&self, name: &str) -> Value {
        self.fact(name).as_str().unwrap_or("").into()
    }
    /// The entry of a map among the facts, to change it before Steam confirms.
    fn known(&mut self, map: &str, name: &str) -> Option<&mut Json> {
        self.facts.get_mut(map)?.get_mut(name)
    }
}

/// One event for [`Steam`]; `data` has `event` and what belongs to it.
pub fn event(data: Json) -> InputEvent {
    InputEvent::Service { name: SERVICE.into(), data: json!({"event": data}) }
}

impl Module for Steam {
    fn name(&self) -> &'static str {
        SERVICE
    }

    fn tick(&mut self, w: &mut World, phase: Phase, _: f64) {
        if phase != Phase::Input {
            return;
        }
        self.events.clear();
        for e in &w.input.events {
            let InputEvent::Service { name, data } = e else { continue };
            if name != SERVICE {
                continue;
            }
            for (k, v) in data["facts"].as_object().into_iter().flatten() {
                if v.is_null() { self.facts.remove(k) } else { self.facts.insert(k.clone(), v.clone()) };
            }
            if data["event"].is_object() {
                self.events.push(Value::from_json(&data["event"]));
            }
        }
    }

    fn globals(&self) -> &'static [GlobalDef] {
        GLOBALS
    }

    fn global(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        let sig = GLOBALS.iter().find(|g| g.name == func).ok_or_else(|| format!("{func} is not implemented"))?.sig;
        let args = &bind(func, sig, args)?[..];
        let what = func.strip_prefix("steam.").unwrap_or(func);
        let name = args.first().map_or("", Value::as_str).to_string();
        if let Some(what) = ORDERS.iter().find(|o| **o == what) {
            check(what, args)?;
            if !self.on() {
                w.log(Level::Debug, SERVICE, NodeId::NONE, format!("Steam is off, so {func} did nothing"));
                return Ok(Value::Nil);
            }
            // A script that asks again at once gets the new state.
            let (map, new) = match *what {
                "unlock" | "lock" => ("achievements", json!(*what == "unlock")),
                "set_stat" => ("stats", json!(args[1].as_f64())),
                _ => ("", Json::Null),
            };
            if !map.is_empty() {
                match self.known(map, &name) {
                    Some(old) if *old == new => return Ok(Value::Nil),
                    Some(old) => *old = new,
                    None => {
                        w.log(Level::Warning, SERVICE, NodeId::NONE, self.missing(map, &name));
                        return Ok(Value::Nil);
                    }
                }
            }
            self.orders.push(Order { what, args: args.to_vec() });
            return Ok(Value::Nil);
        }
        Ok(match what {
            "is_on" => self.on().into(),
            "user_id" => self.text("id"),
            "user_name" => self.text("name"),
            "language" => self.text("language"),
            "is_deck" => self.fact("deck").as_bool().unwrap_or(false).into(),
            "overlay_open" => self.fact("overlay").as_bool().unwrap_or(false).into(),
            "achievements" | "lobby" => match self.fact(what) {
                Json::Null => Value::from(BTreeMap::new()),
                f => Value::from_json(f),
            },
            "is_unlocked" => self.fact("achievements")[&name].as_bool().unwrap_or(false).into(),
            "get_stat" => {
                if self.on() && self.fact("stats").get(&name).is_none() {
                    w.log(Level::Warning, SERVICE, NodeId::NONE, self.missing("stats", &name));
                }
                self.fact("stats")[&name].as_f64().unwrap_or(0.0).into()
            }
            "events" => self.events.clone().into(),
            _ => return Err(format!("{func} is not implemented")),
        })
    }

    /// Every player has a Steam of their own.
    fn compared(&self) -> Vec<u8> {
        vec![]
    }
    fn save(&self) -> Vec<u8> {
        if self.on() { serde_json::to_vec(&self.facts).unwrap_or_default() } else { vec![] }
    }
    /// Orders stay: what was given before a saved game is loaded has happened.
    fn load(&mut self, w: &World, data: &[u8]) -> Result<(), String> {
        self.reset(w);
        if !data.is_empty() {
            self.facts = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn reset(&mut self, _: &World) {
        self.facts.clear();
        self.events.clear();
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Steam {
    fn missing(&self, map: &str, name: &str) -> String {
        let all: Vec<&str> = self.fact(map).as_object().into_iter().flatten().map(|x| x.0.as_str()).collect();
        let near = mote_core::registry::suggest(name, all.iter().copied()).map(|n| format!(". Did you mean `{n}`?")).unwrap_or_default();
        match map {
            "stats" => format!("Steam has no stat `{name}`{near} It must exist on the partner site and be listed in mote.toml under [steam] stats"),
            _ => format!("Steam has no achievement `{name}`{near} Achievements are made on the partner site and must be published there"),
        }
    }
}

/// Mistakes that can be seen without Steam, so that they show in every test.
fn check(what: &str, args: Args) -> Result<(), String> {
    let one_of = |i: usize, all: &[&str]| {
        let a = args[i].as_str();
        if all.contains(&a) { Ok(()) } else { Err(format!("steam.{what}: `{a}` is none of {}", all.join(", "))) }
    };
    match what {
        "open_lobby" => {
            one_of(1, &["private", "friends", "public"])?;
            if !(1..=250).contains(&args[0].as_i64()) {
                return Err("steam.open_lobby: a lobby holds 1 to 250 players".into());
            }
        }
        "load_scores" => one_of(3, &["all", "friends", "near"])?,
        "submit_score" if i32::try_from(args[1].as_i64()).is_err() => return Err("steam.submit_score: a score must lie between -2147483648 and 2147483647".into()),
        "join_lobby" if args[0].as_str().parse::<u64>().is_err() => return Err(format!("steam.join_lobby: `{}` is no id of a lobby", args[0].as_str())),
        "open_overlay" if !args[0].as_str().starts_with("https://") => one_of(0, &["Friends", "Community", "Players", "Settings", "OfficialGameGroup", "Stats", "Achievements"])?,
        "set_presence" if args[0].as_str().len() > 63 || args[1].as_str().len() > 255 => return Err("steam.set_presence: a key has at most 63 bytes, a value 255".into()),
        _ => {}
    }
    Ok(())
}
