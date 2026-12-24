//! The running connection to Steam: carries out orders of scripts and keeps the facts up to date.

use crate::raw::{i32_at, u32_at, u64_at, Bytes, Call, Object, Raw, Text, WIDE};
use crate::{event, Facts, Order, Steam, SERVICE};
use mote_core::input::InputEvent;
use mote_core::Value;
use serde_json::{json, Map, Value as Json};
use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::time::{Duration, Instant};

/// Steam wants changed stats minutes apart rather than seconds.
const STORE_STATS: Duration = Duration::from_secs(60);

/// What the library is called on this system, in the SDK and in releases.
pub fn library_name() -> &'static str {
    if cfg!(windows) { "steam_api64.dll" } else if cfg!(target_os = "macos") { "libsteam_api.dylib" } else { "libsteam_api.so" }
}

pub enum Start {
    On(Box<Client>),
    /// Steam starts the game again; this process should end at once.
    Again,
}

/// What an open request was for.
enum Asked {
    /// The number tells whether the player has left or gone elsewhere since.
    Create { turn: u32 },
    Join { turn: u32 },
    Find { limit: usize },
    /// The leaderboard's number is needed first.
    Board { board: String, then: BoardUse },
    Score { board: String },
    Scores { board: String },
}
#[derive(Clone, Copy)]
enum BoardUse {
    Submit { score: i32, keep_best: bool },
    Load { of: i32, first: i32, last: i32 },
}

/// Interfaces of Steam, as the library hands them out.
pub(crate) struct Objects {
    pub user: Object,
    pub friends: Object,
    pub utils: Object,
    pub apps: Object,
    pub stats: Object,
    pub lobbies: Object,
    pub sockets: Object,
    pub net_utils: Object,
}

/// One per process. All calls go on the thread that made it.
pub struct Client {
    pub(crate) raw: Raw,
    pub(crate) on: Objects,
    pipe: i32,
    facts: Facts,
    /// Names in mote.toml, and whether Steam keeps them as whole numbers.
    stats: Vec<(String, bool)>,
    asked: BTreeMap<Call, Asked>,
    /// Lobby the player is in.
    pub(crate) lobby: Option<u64>,
    turn: u32,
    /// Members or data of the lobby may have changed.
    pub(crate) lobby_changed: bool,
    events: Vec<InputEvent>,
    problems: Vec<String>,
    unsent_stats: bool,
    stored: Instant,
    /// Connections to other players; see `net.rs`.
    pub(crate) net: crate::net::Net,
}

pub(crate) fn c(s: &str) -> CString {
    // A zero byte would end the text in Steam anyway.
    CString::new(s.split('\0').next().unwrap_or("")).unwrap_or_default()
}
/// SAFETY: Steam's texts are valid until its next call, so this copies.
unsafe fn text(p: Text) -> String {
    if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
}
pub(crate) fn from_buffer(b: &[c_char]) -> String {
    let bytes: Vec<u8> = b.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

impl Client {
    /// Connect with Steam. Do this before the window opens, or its overlay will not appear.
    /// `relaunch`: when Steam did not start the game, let it do so.
    pub fn start(library: &Path, app_id: u32, stats: &[String], relaunch: bool) -> Result<Start, String> {
        let raw = Raw::load(library)?;
        // SAFETY: called as Valve documents them, in this order, on one thread.
        unsafe {
            if relaunch && (raw.restart)(app_id) {
                return Ok(Start::Again);
            }
            // For games that Steam did not start; it sets both itself otherwise.
            for v in ["SteamAppId", "SteamGameId"] {
                if std::env::var_os(v).is_none() {
                    std::env::set_var(v, app_id.to_string());
                }
            }
            let mut why = [0 as c_char; 1024];
            match (raw.init)(&mut why) {
                0 => {}
                2 => return Err("Steam is not running on this computer; start it and sign in".into()),
                3 => return Err("Steam on this computer is older than the library of the game; let it update".into()),
                _ => return Err(format!("Steam refused: {}. Is app {app_id} in the library of the account that is signed in?", from_buffer(&why).trim_end_matches('.'))),
            }
            (raw.dispatch_init)();
            let on = Objects { user: (raw.user)(), friends: (raw.friends)(), utils: (raw.utils)(), apps: (raw.apps)(), stats: (raw.user_stats)(), lobbies: (raw.matchmaking)(), sockets: (raw.sockets)(), net_utils: (raw.net_utils)() };
            if [on.user, on.friends, on.utils, on.apps, on.stats, on.lobbies, on.sockets, on.net_utils].iter().any(|o| o.is_null()) {
                (raw.shutdown)();
                return Err("Steam on this computer does not know the interfaces of the game's library; let it update".into());
            }
            if let Some(ask) = raw.request_current_stats {
                ask(on.stats);
            }
            let pipe = (raw.pipe)();
            let mut client = Client {
                facts: Facts::from([
                    ("app".into(), json!((raw.app_id)(on.utils))),
                    ("id".into(), json!((raw.user_id)(on.user).to_string())),
                    ("name".into(), json!(text((raw.persona_name)(on.friends)))),
                    ("language".into(), json!(text((raw.game_language)(on.apps)))),
                    ("deck".into(), json!((raw.is_deck)(on.utils))),
                ]),
                raw,
                on,
                pipe,
                stats: stats.iter().map(|s| (s.clone(), true)).collect(),
                asked: BTreeMap::new(),
                lobby: None,
                turn: 0,
                lobby_changed: false,
                events: vec![],
                problems: vec![],
                unsent_stats: false,
                stored: Instant::now(),
                net: Default::default(),
            };
            client.read_achievements();
            client.read_stats();
            // Accepting an invitation starts the game with these words.
            let words: Vec<String> = std::env::args().collect();
            if let Some(id) = words.iter().position(|w| w == "+connect_lobby").and_then(|i| words.get(i + 1)?.parse().ok()) {
                client.asked_to_join(id);
            }
            Ok(Start::On(Box::new(client)))
        }
    }

    /// Once per frame: do what scripts ordered, hear what Steam has to say, and tell the game.
    pub fn frame(&mut self, game: &mut Steam) -> Vec<InputEvent> {
        game.take_orders().iter().for_each(|o| self.carry_out(o));
        self.listen();
        if self.unsent_stats && self.stored.elapsed() >= STORE_STATS {
            self.store();
        }
        if std::mem::take(&mut self.lobby_changed) {
            self.read_lobby();
        }
        let mut out = std::mem::take(&mut self.events);
        out.extend(game.update(&self.facts));
        out
    }

    /// What is known now.
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// What went wrong since the last call, for the log.
    pub fn take_problems(&mut self) -> Vec<String> {
        std::mem::take(&mut self.problems)
    }

    /// The player leaves. Orders of the last ticks still count.
    pub fn finish(&mut self, game: &mut Steam) {
        game.take_orders().iter().for_each(|o| self.carry_out(o));
        if self.unsent_stats {
            self.store();
        }
        self.listen();
        self.leave();
    }

    pub(crate) fn problem(&mut self, p: String) {
        self.problems.push(p);
    }
    /// The answer to something that failed.
    fn failed(&mut self, what: &str, with: Json, why: &str) {
        let mut e = with;
        (e["event"], e["error"]) = (json!(what), json!(why));
        self.events.push(event(e));
    }

    pub fn user_id(&self) -> u64 {
        self.facts["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0)
    }

    // ------------------------------------------------------------ orders

    fn carry_out(&mut self, o: &Order) {
        let word = |i: usize| c(o.args[i].as_str());
        let name = o.args.first().map_or("", Value::as_str);
        let (raw, on) = (&self.raw, &self.on);
        // SAFETY: objects live until `shutdown`, texts until the end of the call.
        unsafe {
            match o.what {
                "unlock" | "lock" => {
                    let f = if o.what == "unlock" { raw.set_achievement } else { raw.clear_achievement };
                    if f(on.stats, word(0).as_ptr()) {
                        self.store();
                    } else {
                        self.problem(format!("Steam did not accept steam.{}(\"{name}\")", o.what));
                    }
                    self.read_achievements();
                }
                "show_progress" => {
                    let n = |i: usize| o.args[i].as_i64().clamp(0, u32::MAX as i64) as u32;
                    // Steam refuses it for an achievement that the player has, which is no mistake.
                    (raw.show_progress)(on.stats, word(0).as_ptr(), n(1), n(2));
                }
                "set_stat" => {
                    let x = o.args[1].as_f64();
                    let whole = self.stats.iter().any(|(n, whole)| n == name && *whole);
                    let ok = if whole { (raw.set_stat_int)(on.stats, word(0).as_ptr(), x.round() as i32) } else { (raw.set_stat_float)(on.stats, word(0).as_ptr(), x as f32) };
                    if ok {
                        self.unsent_stats = true;
                    } else {
                        self.problem(format!("Steam did not accept {x} for the stat `{name}`; the partner site may limit it"));
                    }
                    self.read_stats();
                }
                "submit_score" => self.board(name, BoardUse::Submit { score: o.args[1].as_i64() as i32, keep_best: o.args[2].as_bool() }),
                "load_scores" => {
                    let of = match o.args[3].as_str() { "friends" => 2, "near" => 1, _ => 0 };
                    let n = |i: usize| o.args[i].as_i64().clamp(-10_000_000, 10_000_000) as i32;
                    self.board(name, BoardUse::Load { of, first: n(1), last: n(2) });
                }
                "set_presence" => {
                    let value = word(1);
                    if !(raw.set_rich_presence)(on.friends, word(0).as_ptr(), if value.is_empty() { std::ptr::null() } else { value.as_ptr() }) {
                        self.problem(format!("Steam did not accept the presence `{name}`; at most 30 keys fit"));
                    }
                }
                "open_overlay" if name.starts_with("https://") => (raw.overlay_web)(on.friends, word(0).as_ptr(), 0),
                "open_overlay" => (raw.overlay)(on.friends, word(0).as_ptr()),
                "open_lobby" => {
                    let kind = match o.args[1].as_str() { "private" => 0, "public" => 2, _ => 1 };
                    self.open_lobby(kind, o.args[0].as_i64() as i32);
                }
                "join_lobby" => self.join_lobby(name.parse().unwrap_or(0)),
                "leave_lobby" => self.leave(),
                "invite" => match self.lobby {
                    Some(l) => (raw.overlay_invite)(on.friends, l),
                    None => self.problem("steam.invite: there is no lobby to invite into; call steam.open_lobby first".into()),
                },
                "set_lobby_data" | "set_lobby_open" => {
                    let ok = self.lobby.is_some_and(|l| if o.what == "set_lobby_data" { (raw.set_lobby_data)(on.lobbies, l, word(0).as_ptr(), word(1).as_ptr()) } else { (raw.set_lobby_open)(on.lobbies, l, o.args[0].as_bool()) });
                    if !ok {
                        self.problem(format!("steam.{} works only for the owner of a lobby", o.what));
                    }
                    self.lobby_changed = true;
                }
                "find_lobbies" => {
                    for (k, v) in o.args[0].as_map().into_iter().flatten() {
                        (raw.lobby_filter)(on.lobbies, c(k).as_ptr(), c(v.as_str()).as_ptr(), 0);
                    }
                    let limit = o.args[1].as_i64().clamp(1, 50) as usize;
                    // The whole world; Steam puts near ones first.
                    (raw.lobby_distance_filter)(on.lobbies, 3);
                    (raw.lobby_limit_filter)(on.lobbies, limit as i32);
                    let call = (raw.find_lobbies)(on.lobbies);
                    self.ask(call, Asked::Find { limit });
                }
                what => debug_assert!(false, "steam.{what} is ordered but not carried out"),
            }
        }
    }

    /// Steam answers 0 when it did not even take the request.
    fn ask(&mut self, call: Call, what: Asked) {
        if call == 0 { self.answer(what, None) } else { self.asked.insert(call, what); }
    }

    fn board(&mut self, name: &str, then: BoardUse) {
        // SAFETY: as in `carry_out`.
        let call = unsafe { (self.raw.find_board)(self.on.stats, c(name).as_ptr()) };
        self.ask(call, Asked::Board { board: name.into(), then });
    }

    fn store(&mut self) {
        // SAFETY: as in `carry_out`.
        if unsafe { (self.raw.store_stats)(self.on.stats) } {
            self.unsent_stats = false;
        }
        self.stored = Instant::now();
    }

    pub(crate) fn open_lobby(&mut self, kind: i32, players: i32) {
        self.leave();
        // SAFETY: as in `carry_out`.
        let call = unsafe { (self.raw.create_lobby)(self.on.lobbies, kind, players) };
        self.ask(call, Asked::Create { turn: self.turn });
    }
    pub(crate) fn join_lobby(&mut self, id: u64) {
        if self.lobby == Some(id) {
            return self.entered(id);
        }
        self.leave();
        // SAFETY: as in `carry_out`.
        let call = unsafe { (self.raw.join_lobby)(self.on.lobbies, id) };
        self.ask(call, Asked::Join { turn: self.turn });
    }
    /// Leave the lobby, and drop requests for one that are still open.
    pub(crate) fn leave(&mut self) {
        self.turn += 1;
        if let Some(l) = self.lobby.take() {
            // SAFETY: as in `carry_out`.
            unsafe { (self.raw.leave_lobby)(self.on.lobbies, l) };
            self.lobby_changed = true;
        }
    }
    /// The answer to a request that nobody waits for any more.
    fn too_late(&mut self, turn: u32, lobby: u64) -> bool {
        if turn != self.turn && lobby != 0 && self.lobby != Some(lobby) {
            // SAFETY: as in `carry_out`.
            unsafe { (self.raw.leave_lobby)(self.on.lobbies, lobby) };
        }
        turn != self.turn
    }
    fn entered(&mut self, id: u64) {
        self.lobby = Some(id);
        self.lobby_changed = true;
        self.events.push(event(json!({"event": "lobby", "lobby": id.to_string()})));
        self.net_entered();
    }
    fn asked_to_join(&mut self, id: u64) {
        self.events.push(event(json!({"event": "join", "lobby": id.to_string(), "code": crate::net::code(id)})));
    }

    // ------------------------------------------------------------ what Steam says

    fn listen(&mut self) {
        // SAFETY: the structure of a message is valid until it is freed, and copied before that.
        unsafe {
            (self.raw.run_frame)(self.pipe);
            let mut m = Bytes::<24>::ZERO;
            while (self.raw.next_callback)(self.pipe, &mut m) {
                let (kind, at, len) = (u32_at(&m.0, 4), u64_at(&m.0, 8) as usize as *const u8, i32_at(&m.0, 16));
                let data = if at.is_null() || len <= 0 { vec![] } else { std::slice::from_raw_parts(at, len as usize).to_vec() };
                if kind == 703 {
                    self.answered(&data);
                } else {
                    self.heard(kind, &data);
                }
                (self.raw.free_callback)(self.pipe);
            }
        }
    }

    fn heard(&mut self, kind: u32, data: &[u8]) {
        match kind {
            // PersonaStateChange_t: names of members arrive late.
            304 => self.lobby_changed |= self.lobby.is_some(),
            // GameOverlayActivated_t
            331 => {
                self.facts.insert("overlay".into(), json!(data.first() == Some(&1)));
            }
            // GameLobbyJoinRequested_t
            333 => self.asked_to_join(u64_at(data, 0)),
            // LobbyDataUpdate_t, LobbyChatUpdate_t
            505 | 506 => self.lobby_changed |= self.lobby == Some(u64_at(data, 0)),
            // UserStatsReceived_t of older SDKs, UserAchievementStored_t
            1101 | 1103 => {
                self.read_achievements();
                self.read_stats();
            }
            // UserStatsStored_t: with 8 (a value was out of its limits) Steam goes back to the old one.
            1102 if u32_at(data, 8) != 1 => {
                self.problem(format!("Steam did not store the stats (result {})", u32_at(data, 8)));
                self.read_achievements();
                self.read_stats();
            }
            // SteamNetConnectionStatusChangedCallback_t
            1221 => self.net_changed(data),
            _ => {}
        }
    }

    /// SteamAPICallCompleted_t: fetch the answer to one of our requests.
    fn answered(&mut self, data: &[u8]) {
        let (call, kind, len) = (u64_at(data, 0), i32_at(data, 8), u32_at(data, 12) as usize);
        let Some(what) = self.asked.remove(&call) else { return };
        // In whole words, because Steam writes numbers into it.
        let mut buffer = vec![0u64; len.div_ceil(8).max(1)];
        let mut bad = false;
        // SAFETY: the buffer has the size that Steam named.
        let ok = unsafe { (self.raw.call_result)(self.pipe, call, buffer.as_mut_ptr() as *mut c_void, len as i32, kind, &mut bad) };
        let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_ne_bytes()).take(len).collect();
        self.answer(what, (ok && !bad).then_some(&bytes));
    }

    /// `None`: Steam could not be reached.
    fn answer(&mut self, what: Asked, data: Option<&[u8]>) {
        const AWAY: &str = "Steam could not be reached";
        match what {
            // LobbyCreated_t
            Asked::Create { turn } if self.too_late(turn, data.map_or(0, |d| u64_at(d, WIDE))) => {}
            Asked::Join { turn } if self.too_late(turn, data.map_or(0, |d| u64_at(d, 0))) => {}
            Asked::Create { .. } => match data.map(|d| (u32_at(d, 0), u64_at(d, WIDE))) {
                Some((1, id)) => self.entered(id),
                Some((e, _)) => self.lobby_failed(&format!("Steam opened no lobby (result {e})")),
                None => self.lobby_failed(AWAY),
            },
            // LobbyEnter_t
            Asked::Join { .. } => match data.map(|d| (u64_at(d, 0), u32_at(d, 16))) {
                Some((id, 1)) => self.entered(id),
                Some((_, 2)) => self.lobby_failed("the lobby does not exist any more"),
                Some((_, 3)) => self.lobby_failed("the lobby is closed for others"),
                Some((_, 4)) => self.lobby_failed("the lobby is full"),
                Some((_, e)) => self.lobby_failed(&format!("Steam did not let the player in (answer {e})")),
                None => self.lobby_failed(AWAY),
            },
            // LobbyMatchList_t
            Asked::Find { limit } => match data {
                Some(d) => {
                    let found: Vec<Json> = (0..(u32_at(d, 0) as usize).min(limit)).map(|i| self.describe_found(i as i32)).collect();
                    self.events.push(event(json!({"event": "lobbies", "lobbies": found})));
                }
                None => self.failed("lobbies", json!({"lobbies": []}), AWAY),
            },
            // LeaderboardFindResult_t
            Asked::Board { board, then } => {
                let name = if matches!(then, BoardUse::Submit { .. }) { "score" } else { "scores" };
                match data.map(|d| (u64_at(d, 0), d.get(8) == Some(&1))) {
                    Some((id, true)) => {
                        // SAFETY: as in `carry_out`.
                        let (call, what) = unsafe {
                            match then {
                                BoardUse::Submit { score, keep_best } => ((self.raw.upload_score)(self.on.stats, id, if keep_best { 1 } else { 2 }, score, std::ptr::null(), 0), Asked::Score { board }),
                                BoardUse::Load { of, first, last } => ((self.raw.download_scores)(self.on.stats, id, of, first, last), Asked::Scores { board }),
                            }
                        };
                        self.ask(call, what);
                    }
                    Some(_) => self.failed(name, json!({"board": board}), "Steam has no leaderboard of this name; it is made on the partner site"),
                    None => self.failed(name, json!({"board": board}), AWAY),
                }
            }
            // LeaderboardScoreUploaded_t
            Asked::Score { board } => match data {
                Some(d) if d.first() == Some(&1) => {
                    let at = WIDE + 8;
                    let e = json!({"event": "score", "board": board, "score": i32_at(d, at), "changed": d.get(at + 4) == Some(&1), "rank": i32_at(d, at + 8)});
                    self.events.push(event(e));
                }
                Some(_) => self.failed("score", json!({"board": board}), "Steam did not take the score; the partner site may allow only trusted servers to write"),
                None => self.failed("score", json!({"board": board}), AWAY),
            },
            // LeaderboardScoresDownloaded_t
            Asked::Scores { board } => match data {
                Some(d) => {
                    let (list, count) = (u64_at(d, 8), i32_at(d, 16));
                    let scores: Vec<Json> = (0..count).filter_map(|i| {
                        let mut e = Bytes::<32>::ZERO;
                        // SAFETY: LeaderboardEntry_t has at most 32 bytes; no details are asked for.
                        let ok = unsafe { (self.raw.downloaded_score)(self.on.stats, list, i, &mut e, std::ptr::null_mut(), 0) };
                        let id = u64_at(&e.0, 0);
                        ok.then(|| json!({"rank": i32_at(&e.0, 8), "id": id.to_string(), "name": self.name_of(id), "score": i32_at(&e.0, 12)}))
                    }).collect();
                    self.events.push(event(json!({"event": "scores", "board": board, "scores": scores})));
                }
                None => self.failed("scores", json!({"board": board}), AWAY),
            },
        }
    }

    fn lobby_failed(&mut self, why: &str) {
        self.failed("lobby", json!({}), why);
        self.net_failed(why);
    }

    // ------------------------------------------------------------ facts

    pub(crate) fn name_of(&self, user: u64) -> String {
        // SAFETY: as in `carry_out`.
        unsafe { text((self.raw.friend_name)(self.on.friends, user)) }
    }

    fn read_achievements(&mut self) {
        let mut all = Map::new();
        // SAFETY: as in `carry_out`.
        unsafe {
            for i in 0..(self.raw.achievement_count)(self.on.stats) {
                let name = text((self.raw.achievement_name)(self.on.stats, i));
                let mut has = false;
                if !name.is_empty() && (self.raw.achievement)(self.on.stats, c(&name).as_ptr(), &mut has) {
                    all.insert(name, json!(has));
                }
            }
        }
        self.facts.insert("achievements".into(), all.into());
    }

    fn read_stats(&mut self) {
        let mut all = Map::new();
        for (name, whole) in &mut self.stats {
            let (mut i, mut f) = (0i32, 0f32);
            let n = c(name);
            // SAFETY: as in `carry_out`. Each of the two refuses a stat of the other kind.
            unsafe {
                if (self.raw.stat_int)(self.on.stats, n.as_ptr(), &mut i) {
                    *whole = true;
                    all.insert(name.clone(), json!(i as f64));
                } else if (self.raw.stat_float)(self.on.stats, n.as_ptr(), &mut f) {
                    *whole = false;
                    all.insert(name.clone(), json!(f as f64));
                }
            }
        }
        self.facts.insert("stats".into(), all.into());
    }

    pub(crate) fn members(&self, lobby: u64) -> Vec<u64> {
        // SAFETY: as in `carry_out`.
        unsafe { (0..(self.raw.lobby_members)(self.on.lobbies, lobby)).map(|i| (self.raw.lobby_member)(self.on.lobbies, lobby, i)).collect() }
    }
    pub(crate) fn owner(&self, lobby: u64) -> u64 {
        // SAFETY: as in `carry_out`.
        unsafe { (self.raw.lobby_owner)(self.on.lobbies, lobby) }
    }
    fn data_of(&self, lobby: u64) -> Map<String, Json> {
        // Sizes that Steam allows for a key and a value.
        let (mut k, mut v) = (vec![0 as c_char; 256], vec![0 as c_char; 8193]);
        let mut all = Map::new();
        // SAFETY: the buffers have the sizes that are passed.
        unsafe {
            for i in 0..(self.raw.lobby_data_count)(self.on.lobbies, lobby) {
                if (self.raw.lobby_data_at)(self.on.lobbies, lobby, i, k.as_mut_ptr(), k.len() as i32, v.as_mut_ptr(), v.len() as i32) {
                    all.insert(from_buffer(&k), json!(from_buffer(&v)));
                }
            }
        }
        all
    }
    fn limit_of(&self, lobby: u64) -> i32 {
        // SAFETY: as in `carry_out`.
        unsafe { (self.raw.lobby_limit)(self.on.lobbies, lobby) }
    }

    fn read_lobby(&mut self) {
        let Some(l) = self.lobby else {
            self.facts.remove("lobby");
            return;
        };
        let members = self.members(l);
        let named: Vec<Json> = members.iter().map(|m| json!({"id": m.to_string(), "name": self.name_of(*m)})).collect();
        self.facts.insert("lobby".into(), json!({"id": l.to_string(), "owner": self.owner(l).to_string(), "limit": self.limit_of(l), "data": self.data_of(l), "members": named}));
        self.net_members(&members);
    }

    /// Steam tells members of a lobby only to those inside.
    fn describe_found(&self, index: i32) -> Json {
        // SAFETY: as in `carry_out`.
        let (id, members) = unsafe {
            let id = (self.raw.found_lobby)(self.on.lobbies, index);
            (id, (self.raw.lobby_members)(self.on.lobbies, id))
        };
        json!({"id": id.to_string(), "members": members, "limit": self.limit_of(id), "data": self.data_of(id)})
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.net_end();
        // SAFETY: nothing uses the objects afterwards.
        unsafe { (self.raw.shutdown)() };
    }
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{SERVICE} {:?}", self.facts)
    }
}
