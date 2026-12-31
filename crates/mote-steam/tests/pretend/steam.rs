//! A stand-in for Steam's library, to test the engine's side without Steam, an account or the SDK. Written
//! for these tests after the public documentation; it holds nothing of Valve's, and no real game can
//! use it as Steam. Players are processes that share the folder PRETEND_STEAM; PRETEND_STEAM_USER is the
//! id of each.
//!
//! It is strict where Steam is silent: a wrong order of calls ends the process.
#![allow(non_snake_case, unused_variables, clippy::missing_safety_doc, clippy::not_unsafe_ptr_arg_deref)]

use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;

type Object = *mut c_void;
type Text = *const c_char;
/// Windows aligns 64 bit numbers in structures to 8 bytes, other systems of Steam's to 4.
const WIDE: usize = if cfg!(windows) { 8 } else { 4 };
/// What the line carries in one frame, in bytes.
const PER_FRAME: usize = 100_000;

#[derive(Default)]
struct Conn {
    user: u64,
    /// Number of the connection on the other side, once known.
    other: u32,
    state: i32,
    accepted: bool,
    /// By lane.
    out: [VecDeque<Vec<u8>>; 3],
    /// Bytes of the first message of each lane that have gone.
    gone: [usize; 3],
    arrived: VecDeque<(u16, Vec<u8>)>,
    lanes: bool,
}

#[derive(Default)]
struct Steam {
    dir: PathBuf,
    user: u64,
    dispatch: bool,
    told: VecDeque<(i32, Vec<u8>)>,
    current: Option<Vec<u8>>,
    results: BTreeMap<u64, (i32, Vec<u8>)>,
    calls: u64,
    achievements: BTreeMap<String, bool>,
    ints: BTreeMap<String, i32>,
    floats: BTreeMap<String, f32>,
    texts: Vec<CString>,
    filters: Vec<(String, String)>,
    found: Vec<u64>,
    listening: bool,
    conns: BTreeMap<u32, Conn>,
    next: u32,
    sent: u64,
    seen_lobby: String,
    lobby: u64,
}

thread_local! {
    static STEAM: RefCell<Option<Steam>> = const { RefCell::new(None) };
}
fn steam<R>(f: impl FnOnce(&mut Steam) -> R) -> R {
    STEAM.with(|s| f(s.borrow_mut().as_mut().expect("Steam is used before its start, after its end or on another thread")))
}
fn str(t: Text) -> String {
    unsafe { CStr::from_ptr(t) }.to_str().unwrap().into()
}
fn name(user: u64) -> String {
    format!("Player {}", user % 1000)
}

impl Steam {
    fn text(&mut self, t: String) -> Text {
        // Steam's own texts do not live for long either.
        if self.texts.len() > 100 {
            self.texts.remove(0);
        }
        self.texts.push(CString::new(t).unwrap());
        self.texts.last().unwrap().as_ptr()
    }
    fn result(&mut self, kind: i32, data: Vec<u8>) -> u64 {
        self.calls += 1;
        let mut done = self.calls.to_ne_bytes().to_vec();
        done.extend(kind.to_ne_bytes());
        done.extend((data.len() as u32).to_ne_bytes());
        self.results.insert(self.calls, (kind, data));
        self.told.push_back((703, done));
        self.calls
    }
    fn store_file(&self) -> PathBuf {
        self.dir.join(format!("{}.json", self.user))
    }

    // Lobbies are files that all processes change under one lock.
    fn lobby<R>(&self, id: u64, f: impl FnOnce(&mut Json) -> R) -> Option<R> {
        let lock = std::fs::File::create(self.dir.join("lock")).unwrap();
        lock.lock().unwrap();
        let file = self.dir.join(format!("lobby-{id}.json"));
        let old = std::fs::read_to_string(&file).ok()?;
        let mut j: Json = serde_json::from_str(&old).unwrap();
        let r = f(&mut j);
        if j["members"].as_array().unwrap().is_empty() {
            std::fs::remove_file(file).unwrap();
        } else if j.to_string() != old {
            std::fs::write(file, j.to_string()).unwrap();
        }
        Some(r)
    }
    fn watch_lobby(&mut self) {
        let now = self.lobby(self.lobby, |l| l.to_string()).unwrap_or_default();
        if now != self.seen_lobby {
            self.seen_lobby = now;
            let mut d = [self.lobby.to_ne_bytes(), self.lobby.to_ne_bytes(), [0; 8]].concat();
            d.extend([0; 8]);
            self.told.push_back((506, d));
        }
    }

    fn post(&mut self, to: u64, kind: u8, conn: u32, more: u32, data: &[u8]) {
        let dir = self.dir.join(format!("for-{to}"));
        std::fs::create_dir_all(&dir).unwrap();
        self.sent += 1;
        let name = format!("{:012}-{}", self.sent, self.user);
        let mut d = vec![kind];
        d.extend(self.user.to_ne_bytes());
        d.extend(conn.to_ne_bytes());
        d.extend(more.to_ne_bytes());
        d.extend(data);
        std::fs::write(dir.join(format!("{name}.part")), d).unwrap();
        std::fs::rename(dir.join(format!("{name}.part")), dir.join(name)).unwrap();
    }
    fn changed(&mut self, conn: u32, incoming: bool) {
        let c = &self.conns[&conn];
        let mut info = vec![0u8; 696];
        info[..4].copy_from_slice(&16i32.to_ne_bytes());
        info[4..8].copy_from_slice(&8i32.to_ne_bytes());
        info[8..16].copy_from_slice(&c.user.to_ne_bytes());
        info[144..148].copy_from_slice(&(if incoming { 77u32 } else { 0 }).to_ne_bytes());
        info[176..180].copy_from_slice(&c.state.to_ne_bytes());
        let mut d = conn.to_ne_bytes().to_vec();
        d.resize(WIDE, 0);
        d.extend(info);
        d.extend([0; 8]);
        self.told.push_back((1221, d));
    }
    fn network(&mut self) {
        let mut names: Vec<_> = std::fs::read_dir(self.dir.join(format!("for-{}", self.user))).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_none()).collect();
        names.sort();
        for p in names {
            let d = std::fs::read(&p).unwrap();
            std::fs::remove_file(p).unwrap();
            let user = u64::from_ne_bytes(d[1..9].try_into().unwrap());
            let conn = u32::from_ne_bytes(d[9..13].try_into().unwrap());
            let more = u32::from_ne_bytes(d[13..17].try_into().unwrap());
            match d[0] {
                b'c' if self.listening => {
                    self.next += 1;
                    let n = self.next;
                    self.conns.insert(n, Conn { user, other: more, state: 1, ..Default::default() });
                    self.changed(n, true);
                }
                b'c' => self.post(user, b'e', more, 0, &[]),
                b'a' => {
                    let Some(c) = self.conns.get_mut(&conn) else { continue };
                    (c.other, c.state, c.accepted) = (more, 3, true);
                    self.changed(conn, false);
                }
                b'e' => {
                    let Some(c) = self.conns.get_mut(&conn) else { continue };
                    c.state = 4;
                    self.changed(conn, false);
                }
                b'm' => {
                    if let Some(c) = self.conns.get_mut(&conn) {
                        c.arrived.push_back((more as u16, d[17..].to_vec()));
                    }
                }
                k => panic!("{k}"),
            }
        }
        // The line is slow, and lane 0 goes first.
        for n in self.conns.keys().copied().collect::<Vec<_>>() {
            let mut room = PER_FRAME;
            while let Some((lane, m, c)) = self.conns.get_mut(&n).filter(|c| c.state == 3).and_then(|c| {
                let lane = [0, 2, 1].into_iter().find(|l: &usize| !c.out[*l].is_empty())?;
                let left = c.out[lane][0].len() - c.gone[lane];
                if left > room {
                    c.gone[lane] += room;
                    return None;
                }
                room -= left;
                c.gone[lane] = 0;
                Some((lane, c.out[lane].pop_front().unwrap(), (c.user, c.other)))
            }) {
                self.post(c.0, b'm', c.1, lane as u32, &m);
            }
        }
    }
}

// ---------------------------------------------------------------- start, end, news

#[no_mangle]
pub extern "C" fn SteamAPI_RestartAppIfNecessary(app: u32) -> bool {
    assert!(STEAM.with(|s| s.borrow().is_none()));
    std::env::var("PRETEND_STEAM_AGAIN").is_ok_and(|a| a == app.to_string())
}
#[no_mangle]
pub extern "C" fn SteamAPI_InitFlat(why: *mut [c_char; 1024]) -> c_int {
    if std::env::var_os("PRETEND_STEAM_OFF").is_some() {
        return 2;
    }
    if std::env::var("SteamAppId").as_deref() != Ok("480") {
        for (i, b) in b"No appID found\0".iter().enumerate() {
            unsafe { (*why)[i] = *b as c_char };
        }
        return 1;
    }
    let dir = PathBuf::from(std::env::var_os("PRETEND_STEAM").expect("PRETEND_STEAM"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Steam { dir, user: std::env::var("PRETEND_STEAM_USER").unwrap().parse().unwrap(), ..Default::default() };
    s.achievements = ["ACH_FIRST", "ACH_SECOND"].map(|a| (a.to_string(), false)).into();
    s.ints = [("kills".to_string(), 0)].into();
    s.floats = [("metres".to_string(), 0.0)].into();
    if let Ok(t) = std::fs::read_to_string(s.store_file()) {
        let j: Json = serde_json::from_str(&t).unwrap();
        s.achievements.iter_mut().for_each(|(k, v)| *v = j["achievements"][k].as_bool().unwrap());
        s.ints.iter_mut().for_each(|(k, v)| *v = j["ints"][k].as_i64().unwrap() as i32);
        s.floats.iter_mut().for_each(|(k, v)| *v = j["floats"][k].as_f64().unwrap() as f32);
    }
    STEAM.with(|x| assert!(x.borrow_mut().replace(s).is_none(), "started twice"));
    0
}
#[no_mangle]
pub extern "C" fn SteamAPI_Shutdown() {
    steam(|s| s.network());
    STEAM.with(|s| s.borrow_mut().take());
}
#[no_mangle]
pub extern "C" fn SteamAPI_GetHSteamPipe() -> i32 {
    steam(|_| 5)
}
#[no_mangle]
pub extern "C" fn SteamAPI_ManualDispatch_Init() {
    steam(|s| s.dispatch = true);
}
#[no_mangle]
pub extern "C" fn SteamAPI_ManualDispatch_RunFrame(pipe: i32) {
    assert_eq!(pipe, 5);
    steam(|s| {
        assert!(s.dispatch);
        s.watch_lobby();
        s.network();
        // What a person does at the overlay. Another process writes it: between making the file and filling it, it is empty.
        let person = s.dir.join(format!("overlay-{}", s.user));
        if let Some(t) = std::fs::read_to_string(&person).ok().filter(|t| !t.is_empty()) {
            std::fs::remove_file(person).unwrap();
            match t.split_once(' ') {
                Some(("open", on)) => s.told.push_back((331, vec![(on == "1") as u8, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])),
                Some(("accept", lobby)) => s.told.push_back((333, [lobby.parse::<u64>().unwrap().to_ne_bytes(), 9u64.to_ne_bytes()].concat())),
                _ => panic!("{t}"),
            }
        }
    });
}
#[no_mangle]
pub extern "C" fn SteamAPI_ManualDispatch_GetNextCallback(_: i32, m: *mut u8) -> bool {
    steam(|s| {
        assert!(s.current.is_none(), "the last message was not freed");
        let Some((kind, data)) = s.told.pop_front() else { return false };
        let data = s.current.insert(data);
        unsafe {
            (m as *mut i32).write(1);
            (m.add(4) as *mut i32).write(kind);
            (m.add(8) as *mut *const u8).write(data.as_ptr());
            (m.add(16) as *mut i32).write(data.len() as i32);
        }
        true
    })
}
#[no_mangle]
pub extern "C" fn SteamAPI_ManualDispatch_FreeLastCallback(_: i32) {
    steam(|s| s.current.take().expect("freed twice"));
}
#[no_mangle]
pub extern "C" fn SteamAPI_ManualDispatch_GetAPICallResult(_: i32, call: u64, to: *mut u8, len: c_int, kind: c_int, failed: *mut bool) -> bool {
    steam(|s| {
        let (k, data) = s.results.remove(&call).expect("no such call");
        assert_eq!((k, data.len()), (kind, len as usize));
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            failed.write(false);
        }
        true
    })
}

macro_rules! objects {
    ($($name:ident $n:literal)*) => { $(#[no_mangle] pub extern "C" fn $name() -> Object { steam(|_| $n as Object) })* };
}
objects! {
    SteamAPI_SteamUser_v023 0x10
    SteamAPI_SteamFriends_v018 0x20
    SteamAPI_SteamUtils_v010 0x30
    SteamAPI_SteamApps_v009 0x40
    SteamAPI_SteamUserStats_v013 0x50
    SteamAPI_SteamMatchmaking_v009 0x60
    SteamAPI_SteamNetworkingSockets_SteamAPI_v012 0x70
    SteamAPI_SteamNetworkingUtils_SteamAPI_v004 0x80
}
/// The object must be the one that the function belongs to.
macro_rules! api {
    ($($o:literal $name:ident($s:ident $(, $a:ident: $t:ty)*) $(-> $r:ty)? $body:block)*) => {
        $(#[no_mangle] pub extern "C" fn $name(this: Object $(, $a: $t)*) $(-> $r)? {
            assert_eq!(this as usize, $o, stringify!($name));
            steam(|$s| $body)
        })*
    };
}
api! {
    0x10 SteamAPI_ISteamUser_GetSteamID(s) -> u64 { s.user }
    0x20 SteamAPI_ISteamFriends_GetPersonaName(s) -> Text { s.text(name(s.user)) }
    0x20 SteamAPI_ISteamFriends_GetFriendPersonaName(s, u: u64) -> Text { s.text(name(u)) }
    0x20 SteamAPI_ISteamFriends_SetRichPresence(s, k: Text, v: Text) -> bool {
        std::fs::write(s.dir.join(format!("presence-{}", str(k))), if v.is_null() { "gone".into() } else { str(v) }).unwrap();
        true
    }
    0x20 SteamAPI_ISteamFriends_ActivateGameOverlay(s, page: Text) { std::fs::write(s.dir.join("page"), str(page)).unwrap() }
    0x20 SteamAPI_ISteamFriends_ActivateGameOverlayToWebPage(s, url: Text, mode: c_int) { std::fs::write(s.dir.join("page"), str(url)).unwrap() }
    0x20 SteamAPI_ISteamFriends_ActivateGameOverlayInviteDialog(s, lobby: u64) { std::fs::write(s.dir.join("page"), format!("invite {lobby}")).unwrap() }
    0x30 SteamAPI_ISteamUtils_IsSteamRunningOnSteamDeck(s) -> bool { false }
    0x30 SteamAPI_ISteamUtils_GetAppID(s) -> u32 { 480 }
    0x40 SteamAPI_ISteamApps_GetCurrentGameLanguage(s) -> Text { s.text("german".into()) }

    0x50 SteamAPI_ISteamUserStats_GetNumAchievements(s) -> u32 { s.achievements.len() as u32 }
    0x50 SteamAPI_ISteamUserStats_GetAchievementName(s, i: u32) -> Text { let n = s.achievements.keys().nth(i as usize).unwrap().clone(); s.text(n) }
    0x50 SteamAPI_ISteamUserStats_GetAchievement(s, n: Text, has: *mut bool) -> bool { s.achievements.get(&str(n)).map(|a| unsafe { has.write(*a) }).is_some() }
    0x50 SteamAPI_ISteamUserStats_SetAchievement(s, n: Text) -> bool { s.achievements.get_mut(&str(n)).map(|a| *a = true).is_some() }
    0x50 SteamAPI_ISteamUserStats_ClearAchievement(s, n: Text) -> bool { s.achievements.get_mut(&str(n)).map(|a| *a = false).is_some() }
    0x50 SteamAPI_ISteamUserStats_IndicateAchievementProgress(s, n: Text, now: u32, goal: u32) -> bool { std::fs::write(s.dir.join("progress"), format!("{} {now}/{goal}", str(n))).unwrap(); true }
    0x50 SteamAPI_ISteamUserStats_GetStatInt32(s, n: Text, to: *mut i32) -> bool { s.ints.get(&str(n)).map(|a| unsafe { to.write(*a) }).is_some() }
    0x50 SteamAPI_ISteamUserStats_GetStatFloat(s, n: Text, to: *mut f32) -> bool { s.floats.get(&str(n)).map(|a| unsafe { to.write(*a) }).is_some() }
    0x50 SteamAPI_ISteamUserStats_SetStatInt32(s, n: Text, x: i32) -> bool { s.ints.get_mut(&str(n)).filter(|_| x >= 0).map(|a| *a = x).is_some() }
    0x50 SteamAPI_ISteamUserStats_SetStatFloat(s, n: Text, x: f32) -> bool { s.floats.get_mut(&str(n)).map(|a| *a = x).is_some() }
    0x50 SteamAPI_ISteamUserStats_StoreStats(s) -> bool {
        std::fs::write(s.store_file(), json!({"achievements": s.achievements, "ints": s.ints, "floats": s.floats}).to_string()).unwrap();
        true
    }
    0x50 SteamAPI_ISteamUserStats_FindLeaderboard(s, n: Text) -> u64 {
        let mut d = 42u64.to_ne_bytes().to_vec();
        d.push((str(n) == "Points") as u8);
        d.resize(8 + WIDE, 0);
        s.result(1104, d)
    }
    0x50 SteamAPI_ISteamUserStats_UploadLeaderboardScore(s, board: u64, how: c_int, score: i32, details: *const i32, n: c_int) -> u64 {
        assert_eq!((board, how, n), (42, 1, 0));
        let mut d = vec![1];
        d.resize(WIDE, 0);
        d.extend(board.to_ne_bytes());
        for x in [score, 1, 3, 7] {
            d.extend(x.to_ne_bytes());
        }
        s.result(1106, d)
    }
    0x50 SteamAPI_ISteamUserStats_DownloadLeaderboardEntries(s, board: u64, of: c_int, first: c_int, last: c_int) -> u64 {
        assert_eq!((board, of, first, last), (42, 1, -5, 5));
        let mut d = [42u64.to_ne_bytes(), 43u64.to_ne_bytes()].concat();
        d.extend(2i32.to_ne_bytes());
        d.resize(16 + WIDE, 0);
        s.result(1105, d)
    }
    0x50 SteamAPI_ISteamUserStats_GetDownloadedLeaderboardEntry(s, list: u64, i: c_int, to: *mut u8, details: *mut i32, n: c_int) -> bool {
        assert_eq!(list, 43);
        unsafe {
            (to as *mut u64).write(1001 + i as u64);
            (to.add(8) as *mut i32).write(3 + i);
            (to.add(12) as *mut i32).write(500 - i);
        }
        true
    }

    0x60 SteamAPI_ISteamMatchmaking_CreateLobby(s, kind: c_int, limit: c_int) -> u64 {
        let id = 109775240000000000 + s.user * 10 + s.calls;
        let j = json!({"owner": s.user, "limit": limit, "kind": kind, "open": true, "members": [s.user], "data": {}});
        std::fs::write(s.dir.join(format!("lobby-{id}.json")), j.to_string()).unwrap();
        s.lobby = id;
        let mut d = 1i32.to_ne_bytes().to_vec();
        d.resize(WIDE, 0);
        d.extend(id.to_ne_bytes());
        s.result(513, d)
    }
    0x60 SteamAPI_ISteamMatchmaking_JoinLobby(s, id: u64) -> u64 {
        let user = s.user;
        let answer = s.lobby(id, |l| {
            let m = l["members"].as_array_mut().unwrap().len() as i64;
            if l["open"] == false { return 3 }
            if m >= l["limit"].as_i64().unwrap() { return 4 }
            l["members"].as_array_mut().unwrap().push(json!(user));
            1u32
        }).unwrap_or(2);
        if answer == 1 { s.lobby = id }
        let mut d = id.to_ne_bytes().to_vec();
        d.extend([0; 8]);
        d.extend(answer.to_ne_bytes());
        d.resize(16 + WIDE, 0);
        s.result(504, d)
    }
    0x60 SteamAPI_ISteamMatchmaking_LeaveLobby(s, id: u64) {
        let user = s.user;
        s.lobby(id, |l| {
            l["members"].as_array_mut().unwrap().retain(|m| *m != user);
            if l["owner"] == user { l["owner"] = l["members"][0].clone() }
        });
        if s.lobby == id { s.lobby = 0 }
    }
    0x60 SteamAPI_ISteamMatchmaking_AddRequestLobbyListStringFilter(s, k: Text, v: Text, how: c_int) { assert_eq!(how, 0); s.filters.push((str(k), str(v))) }
    0x60 SteamAPI_ISteamMatchmaking_AddRequestLobbyListResultCountFilter(s, n: c_int) { assert!(n > 0) }
    0x60 SteamAPI_ISteamMatchmaking_AddRequestLobbyListDistanceFilter(s, d: c_int) { assert_eq!(d, 3) }
    0x60 SteamAPI_ISteamMatchmaking_RequestLobbyList(s) -> u64 {
        let filters = std::mem::take(&mut s.filters);
        let ids: Vec<u64> = std::fs::read_dir(&s.dir).unwrap().flatten().filter_map(|e| e.file_name().to_str()?.strip_prefix("lobby-")?.strip_suffix(".json")?.parse().ok()).collect();
        s.found = ids.into_iter().filter(|id| s.lobby(*id, |l| l["kind"] == 2 && filters.iter().all(|(k, v)| l["data"][k] == **v)) == Some(true)).collect();
        s.result(510, (s.found.len() as u32).to_ne_bytes().to_vec())
    }
    0x60 SteamAPI_ISteamMatchmaking_GetLobbyByIndex(s, i: c_int) -> u64 { s.found[i as usize] }
    0x60 SteamAPI_ISteamMatchmaking_GetNumLobbyMembers(s, id: u64) -> c_int { s.lobby(id, |l| l["members"].as_array().unwrap().len() as i32).unwrap_or(0) }
    0x60 SteamAPI_ISteamMatchmaking_GetLobbyMemberByIndex(s, id: u64, i: c_int) -> u64 { s.lobby(id, |l| l["members"][i as usize].as_u64().unwrap_or(0)).unwrap_or(0) }
    0x60 SteamAPI_ISteamMatchmaking_GetLobbyOwner(s, id: u64) -> u64 { s.lobby(id, |l| l["owner"].as_u64().unwrap_or(0)).unwrap_or(0) }
    0x60 SteamAPI_ISteamMatchmaking_GetLobbyMemberLimit(s, id: u64) -> c_int { s.lobby(id, |l| l["limit"].as_i64().unwrap() as i32).unwrap_or(0) }
    0x60 SteamAPI_ISteamMatchmaking_GetLobbyDataCount(s, id: u64) -> c_int { s.lobby(id, |l| l["data"].as_object().unwrap().len() as i32).unwrap_or(0) }
    0x60 SteamAPI_ISteamMatchmaking_GetLobbyDataByIndex(s, id: u64, i: c_int, k: *mut c_char, kn: c_int, v: *mut c_char, vn: c_int) -> bool {
        let Some((key, value)) = s.lobby(id, |l| l["data"].as_object().unwrap().iter().nth(i as usize).map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))).flatten() else { return false };
        for (text, to, n) in [(key, k, kn), (value, v, vn)] {
            assert!(text.len() < n as usize);
            unsafe {
                std::ptr::copy_nonoverlapping(text.as_ptr() as *const c_char, to, text.len());
                to.add(text.len()).write(0);
            }
        }
        true
    }
    0x60 SteamAPI_ISteamMatchmaking_SetLobbyData(s, id: u64, k: Text, v: Text) -> bool {
        let user = s.user;
        s.lobby(id, |l| { let ok = l["owner"] == user; if ok { l["data"][str(k)] = json!(str(v)) } ok }).unwrap_or(false)
    }
    0x60 SteamAPI_ISteamMatchmaking_SetLobbyJoinable(s, id: u64, open: bool) -> bool {
        let user = s.user;
        s.lobby(id, |l| { let ok = l["owner"] == user; if ok { l["open"] = json!(open) } ok }).unwrap_or(false)
    }

    0x80 SteamAPI_ISteamNetworkingUtils_InitRelayNetworkAccess(s) {}
    0x80 SteamAPI_ISteamNetworkingUtils_SetGlobalConfigValueInt32(s, what: c_int, n: i32) -> bool { assert_eq!(what, 9); true }
    0x80 SteamAPI_ISteamNetworkingUtils_AllocateMessage(s, n: c_int) -> *mut u8 { message(&vec![0; n as usize]) }
    0x70 SteamAPI_ISteamNetworkingSockets_CreateListenSocketP2P(s, port: c_int, n: c_int, o: *const c_void) -> u32 { s.listening = true; 77 }
    0x70 SteamAPI_ISteamNetworkingSockets_CloseListenSocket(s, l: u32) -> bool { assert_eq!(l, 77); std::mem::replace(&mut s.listening, false) }
    0x70 SteamAPI_ISteamNetworkingSockets_ConnectP2P(s, to: *const u8, port: c_int, n: c_int, o: *const c_void) -> u32 {
        let (kind, len, user) = unsafe { ((to as *const i32).read(), (to.add(4) as *const i32).read(), (to.add(8) as *const u64).read()) };
        assert_eq!((kind, len), (16, 8));
        s.next += 1;
        let n = s.next;
        s.conns.insert(n, Conn { user, state: 1, ..Default::default() });
        s.post(user, b'c', 0, n, &[]);
        n
    }
    0x70 SteamAPI_ISteamNetworkingSockets_AcceptConnection(s, n: u32) -> c_int {
        let c = s.conns.get_mut(&n).unwrap();
        assert!(c.state == 1 && !c.accepted);
        (c.state, c.accepted) = (3, true);
        let (user, other) = (c.user, c.other);
        s.post(user, b'a', other, n, &[]);
        s.changed(n, true);
        1
    }
    0x70 SteamAPI_ISteamNetworkingSockets_CloseConnection(s, n: u32, why: c_int, text: Text, linger: bool) -> bool {
        assert!((1000..2000).contains(&why));
        let Some(c) = s.conns.remove(&n) else { return false };
        if linger {
            c.out.iter().enumerate().for_each(|(lane, l)| l.iter().for_each(|m| s.post(c.user, b'm', c.other, lane as u32, m)));
        }
        if c.state != 4 { s.post(c.user, b'e', c.other, 0, &[]) }
        true
    }
    0x70 SteamAPI_ISteamNetworkingSockets_ConfigureConnectionLanes(s, n: u32, lanes: c_int, first: *const c_int, share: *const u16) -> c_int {
        assert_eq!(lanes, 3);
        unsafe { assert!(*first < *first.add(1) && *first.add(2) < *first.add(1) && *share > 0) };
        s.conns.get_mut(&n).unwrap().lanes = true;
        1
    }
    0x70 SteamAPI_ISteamNetworkingSockets_GetConnectionRealTimeStatus(s, n: u32, to: *mut u8, lanes: c_int, l: *mut c_void) -> c_int {
        let Some(c) = s.conns.get(&n) else { return 3 };
        let waiting: usize = c.out.iter().flatten().map(Vec::len).sum::<usize>() - c.gone.iter().sum::<usize>();
        unsafe {
            (to.add(4) as *mut i32).write(20);
            (to.add(40) as *mut i32).write(waiting as i32);
        }
        1
    }
    0x70 SteamAPI_ISteamNetworkingSockets_SendMessages(s, n: c_int, list: *const *mut u8, result: *mut i64) {
        assert_eq!(n, 1);
        let m = unsafe { *list };
        let (data, conn, flags, lane) = unsafe { (read(m), (m.add(12) as *const u32).read(), (m.add(196) as *const i32).read(), (m.add(208) as *const u16).read()) };
        SteamAPI_SteamNetworkingMessage_t_Release(m);
        assert!((flags & 8 != 0) != (lane == 2) && data.len() <= 524288);
        let c = s.conns.get_mut(&conn).unwrap();
        assert!(c.lanes, "lanes are used before they are made");
        c.out[lane as usize].push_back(data);
        unsafe { result.write(1) };
    }
    0x70 SteamAPI_ISteamNetworkingSockets_ReceiveMessagesOnConnection(s, n: u32, to: *mut *mut u8, most: c_int) -> c_int {
        let Some(c) = s.conns.get_mut(&n) else { return -1 };
        let count = c.arrived.len().min(most as usize);
        for (i, (lane, data)) in c.arrived.drain(..count).enumerate() {
            let m = message(&data);
            unsafe {
                (m.add(208) as *mut u16).write(lane);
                to.add(i).write(m);
            }
        }
        count as i32
    }
}

/// 216 bytes, of which the first name the data.
fn message(data: &[u8]) -> *mut u8 {
    let m = Box::leak(vec![0u64; 27].into_boxed_slice()).as_mut_ptr() as *mut u8;
    let d = Box::leak(data.to_vec().into_boxed_slice());
    unsafe {
        (m as *mut *mut u8).write(d.as_mut_ptr());
        (m.add(8) as *mut i32).write(d.len() as i32);
    }
    m
}
unsafe fn read(m: *mut u8) -> Vec<u8> {
    std::slice::from_raw_parts((m as *const *const u8).read(), (m.add(8) as *const i32).read() as usize).to_vec()
}
#[no_mangle]
pub extern "C" fn SteamAPI_SteamNetworkingMessage_t_Release(m: *mut u8) {
    unsafe {
        let (d, n) = ((m as *const *mut u8).read(), (m.add(8) as *const i32).read() as usize);
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(d, n)));
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(m as *mut u64, 27)));
    }
}
