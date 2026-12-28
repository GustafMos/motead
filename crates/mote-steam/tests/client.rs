//! The engine's side of Steam against the stand-in of tests/pretend. Each test is a process of its own, because
//! Steam exists once per process; so are the players of a test with several.

use mote_core::input::InputEvent;
use mote_core::world::{Level, World};
use mote_core::{AssetSource, Settings, Value};
use mote_net::{HostOptions, Lane, Wire, WireEvent};
use mote_steam::net::{SteamWire, WithSteam};
use mote_steam::{Client, Start, Steam};
use std::cell::RefCell;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

struct Empty;
impl AssetSource for Empty {
    fn read(&self, _: &str) -> Option<Arc<[u8]>> {
        None
    }
    fn list(&self) -> Vec<String> {
        vec![]
    }
}

/// The stand-in. Cargo is asked where it is, because its folders are not the same in every version.
fn library() -> PathBuf {
    static MADE: OnceLock<PathBuf> = OnceLock::new();
    MADE.get_or_init(|| {
        // A player gets it from the test that started it.
        if let Some(l) = std::env::var_os("PRETEND_STEAM_LIBRARY") {
            return l.into();
        }
        let out = Command::new(env!("CARGO")).current_dir(env!("CARGO_MANIFEST_DIR")).args(["build", "--example", "pretend_steam", "--message-format", "json"]).stderr(Stdio::inherit()).output().unwrap();
        assert!(out.status.success());
        let made = String::from_utf8(out.stdout).unwrap().lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).find_map(|m| {
            (m["target"]["name"] == "pretend_steam").then(|| m["filenames"][0].as_str().map(PathBuf::from)).flatten()
        });
        made.expect("the stand-in")
    })
    .clone()
}

/// Run a player: the ignored test `name` of this file, alone in a new process.
fn player(name: &str, dir: &std::path::Path, user: u64, more: &[(&str, &str)]) -> Child {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args([name, "--exact", "--ignored", "--nocapture"]).env("PRETEND_STEAM", dir).env("PRETEND_STEAM_USER", user.to_string()).env("PRETEND_STEAM_LIBRARY", library());
    c.env_remove("SteamAppId").env_remove("SteamGameId").envs(more.iter().copied()).stdout(Stdio::inherit()).stderr(Stdio::inherit());
    c.spawn().unwrap()
}
fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mote-steam-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn all_well(players: Vec<Child>) {
    let ok: Vec<bool> = players.into_iter().map(|mut p| p.wait().unwrap().success()).collect();
    assert!(ok.iter().all(|x| *x), "{ok:?}");
}

/// A world with a player at Steam.
struct Game {
    world: World,
    client: Rc<RefCell<Client>>,
    /// Everything `steam.events` had since `clear`.
    events: Vec<Value>,
}
impl Game {
    fn new() -> Game {
        let Start::On(c) = Client::start(&library(), 480, &["kills".into(), "metres".into(), "nothing".into()], false).unwrap() else { panic!("again") };
        Game { world: world(), client: Rc::new(RefCell::new(*c)), events: vec![] }
    }
    fn frame(&mut self) {
        let c = &self.client;
        let events = self.world.with_module(|_, s: &mut Steam| c.borrow_mut().frame(s)).unwrap();
        self.world.step(events);
        let new = self.call("events", &[]);
        self.events.extend(new.as_list().to_vec());
    }
    fn call(&mut self, f: &str, a: &[Value]) -> Value {
        call(&mut self.world, f, a)
    }
    /// Play until an event of this name is there.
    fn until(&mut self, name: &str) -> Value {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(i) = self.events.iter().position(|e| e.field("event").as_str() == name) {
                return self.events.remove(i);
            }
            assert!(Instant::now() < end, "no event {name}");
            self.frame();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn when(&mut self, what: &str, mut f: impl FnMut(&mut Game) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn problems(&self) -> Vec<String> {
        self.client.borrow_mut().take_problems()
    }
}
fn world() -> World {
    let mut w = World::new(Settings::default(), Rc::new(Empty));
    w.add_module(Box::new(Steam::new()));
    w
}
fn call(w: &mut World, f: &str, a: &[Value]) -> Value {
    w.call_global(&format!("steam.{f}"), a).unwrap()
}
fn dir() -> PathBuf {
    std::env::var_os("PRETEND_STEAM").unwrap().into()
}
fn file(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).unwrap_or_default()
}

#[test]
fn without_steam_nothing_happens() {
    let mut w = world();
    w.step(vec![]);
    assert!(!call(&mut w, "is_on", &[]).as_bool());
    call(&mut w, "unlock", &["ACH_FIRST".into()]);
    assert!(!call(&mut w, "is_unlocked", &["ACH_FIRST".into()]).as_bool());
    assert_eq!(call(&mut w, "user_name", &[]).as_str(), "");
    assert_eq!(call(&mut w, "get_stat", &["kills".into()]).as_f64(), 0.0);
    assert!(call(&mut w, "lobby", &[]).as_map().unwrap().is_empty());
    assert!(w.with_module(|_, s: &mut Steam| s.take_orders()).unwrap().is_empty());
    assert!(w.log.iter().all(|l| l.level == Level::Debug), "{:?}", w.log);
    // Mistakes show all the same.
    for (f, a) in [("open_lobby", vec![Value::from(4i64), "secret".into()]), ("join_lobby", vec!["here".into()]), ("load_scores", vec!["Points".into(), 1i64.into(), 5i64.into(), "me".into()]), ("open_overlay", vec!["http://example.com".into()])] {
        let e = w.call_global(&format!("steam.{f}"), &a).unwrap_err();
        assert!(e.contains(f), "{e}");
    }
}

/// Tests of games can play Steam themselves, and a recording repeats it.
#[test]
fn steam_can_be_played_by_a_test() {
    let news = |json: serde_json::Value| InputEvent::Service { name: "steam".into(), data: json };
    let play = || {
        let mut w = world();
        w.step(vec![news(serde_json::json!({"facts": {"name": "Ada", "achievements": {"ACH_FIRST": false}}}))]);
        assert!(call(&mut w, "is_on", &[]).as_bool());
        call(&mut w, "unlock", &["ACH_FIRST".into()]);
        call(&mut w, "unlock", &["ACH_FRIST".into()]);
        assert!(call(&mut w, "is_unlocked", &["ACH_FIRST".into()]).as_bool());
        assert!(w.log.back().unwrap().message.contains("Did you mean `ACH_FIRST`?"), "{:?}", w.log.back());
        w.step(vec![news(serde_json::json!({"event": {"event": "join", "lobby": "7"}}))]);
        assert_eq!(call(&mut w, "events", &[]).as_list()[0].field("lobby").as_str(), "7");
        w.step(vec![]);
        assert!(call(&mut w, "events", &[]).as_list().is_empty());
        w
    };
    let (a, mut b) = (play(), play());
    assert_eq!(a.state_hash(), b.state_hash());
    // The state holds what was known, and going back restores it.
    let then = b.save_snapshot();
    b.step(vec![news(serde_json::json!({"facts": {"name": "Bo", "achievements": null}}))]);
    assert_eq!(call(&mut b, "user_name", &[]).as_str(), "Bo");
    b.load_snapshot(&then).unwrap();
    assert_eq!(b.state_hash(), a.state_hash());
}

#[test]
fn achievements_stats_and_scores() {
    let d = folder("alone");
    all_well(vec![player("alone", &d, 76561197960265001, &[])]);
    all_well(vec![player("alone_again", &d, 76561197960265001, &[])]);
}
#[test]
#[ignore = "started by another test"]
fn alone() {
    let mut g = Game::new();
    g.frame();
    assert!(g.call("is_on", &[]).as_bool() && !g.call("is_deck", &[]).as_bool());
    assert_eq!(g.call("user_id", &[]).as_str(), "76561197960265001");
    assert_eq!((g.call("user_name", &[]).as_str(), g.call("language", &[]).as_str()), ("Player 1", "german"));
    assert_eq!(g.call("achievements", &[]).as_map().unwrap().len(), 2);

    g.call("unlock", &["ACH_FIRST".into()]);
    assert!(g.call("is_unlocked", &["ACH_FIRST".into()]).as_bool());
    g.call("show_progress", &["ACH_SECOND".into(), 20i64.into(), 50i64.into()]);
    g.frame();
    assert!(file("76561197960265001.json").contains(r#""ACH_FIRST":true"#), "stored at once");
    assert_eq!(file("progress"), "ACH_SECOND 20/50");

    // Whole numbers and others; both wait a while before they are sent.
    g.call("set_stat", &["kills".into(), 7.0.into()]);
    g.call("set_stat", &["metres".into(), 2.5.into()]);
    g.frame();
    assert_eq!((g.call("get_stat", &["kills".into()]).as_f64(), g.call("get_stat", &["metres".into()]).as_f64()), (7.0, 2.5));
    assert!(!file("76561197960265001.json").contains("2.5"));
    assert_eq!(g.problems(), Vec::<String>::new());
    // Steam's limits win over what the game believes.
    g.call("set_stat", &["kills".into(), (-1.0).into()]);
    assert_eq!(g.call("get_stat", &["kills".into()]).as_f64(), -1.0);
    g.frame();
    assert_eq!(g.call("get_stat", &["kills".into()]).as_f64(), 7.0);
    assert!(g.problems()[0].contains("kills"));

    g.call("submit_score", &["Points".into(), 500i64.into()]);
    let e = g.until("score");
    assert_eq!((e.field("rank").as_i64(), e.field("score").as_i64(), e.field("changed").as_bool()), (3, 500, true));
    g.call("load_scores", &["Points".into(), (-5i64).into(), 5i64.into(), "near".into()]);
    let e = g.until("scores");
    let l = e.field("scores").as_list();
    assert_eq!((l.len(), l[1].field("rank").as_i64(), l[1].field("score").as_i64(), l[1].field("name").as_str()), (2, 4, 499, "Player 2"));
    g.call("submit_score", &["Pionts".into(), 1i64.into()]);
    assert!(g.until("score").field("error").as_str().contains("no leaderboard"));

    g.call("set_presence", &["steam_display".into(), "#Camp".into()]);
    g.call("open_overlay", &[]);
    g.frame();
    assert_eq!((file("presence-steam_display").as_str(), file("page").as_str()), ("#Camp", "Friends"));
    std::fs::write(dir().join("overlay-76561197960265001"), "open 1").unwrap();
    g.when("the overlay opens", |g| g.call("overlay_open", &[]).as_bool());
    std::fs::write(dir().join("overlay-76561197960265001"), "open 0").unwrap();
    g.when("the overlay closes", |g| !g.call("overlay_open", &[]).as_bool());

    // An old state, as after loading a saved game, is brought up to date by the next frame.
    let old = { let mut w = world(); w.step(vec![]); w.save_snapshot() };
    g.world.load_snapshot(&old).unwrap();
    assert!(!g.call("is_on", &[]).as_bool());
    g.frame();
    assert!(g.call("is_unlocked", &["ACH_FIRST".into()]).as_bool());

    // Given in the last tick.
    g.call("unlock", &["ACH_SECOND".into()]);
    let c = &g.client;
    g.world.with_module(|_, s: &mut Steam| c.borrow_mut().finish(s));
}
#[test]
#[ignore = "started by another test"]
fn alone_again() {
    let mut g = Game::new();
    g.frame();
    assert!(g.call("is_unlocked", &["ACH_FIRST".into()]).as_bool() && g.call("is_unlocked", &["ACH_SECOND".into()]).as_bool());
    assert_eq!((g.call("get_stat", &["kills".into()]).as_f64(), g.call("get_stat", &["metres".into()]).as_f64()), (7.0, 2.5));
    g.call("lock", &["ACH_FIRST".into()]);
    g.frame();
    assert!(!g.call("is_unlocked", &["ACH_FIRST".into()]).as_bool());
}

#[test]
fn starts_that_fail_say_why() {
    let d = folder("starts");
    all_well(vec![player("no_client", &d, 1, &[("PRETEND_STEAM_OFF", "1")]), player("wrong_app", &d, 1, &[]), player("through_steam", &d, 1, &[("PRETEND_STEAM_AGAIN", "480")])]);
    let e = Client::start(&d.join("libsteam_api.so"), 480, &[], false).err().unwrap();
    assert!(e.contains("libsteam_api.so"), "{e}");
}
#[test]
#[ignore = "started by another test"]
fn no_client() {
    let e = Client::start(&library(), 480, &[], false).err().unwrap();
    assert!(e.contains("not running"), "{e}");
}
#[test]
#[ignore = "started by another test"]
fn wrong_app() {
    let e = Client::start(&library(), 481, &[], true).err().unwrap();
    assert!(e.contains("No appID found") && e.contains("app 481"), "{e}");
}
#[test]
#[ignore = "started by another test"]
fn through_steam() {
    assert!(matches!(Client::start(&library(), 480, &[], true), Ok(Start::Again)));
}

#[test]
fn friends_meet_in_a_lobby() {
    let d = folder("lobby");
    all_well(vec![player("lobby_host", &d, 101, &[]), player("lobby_guest", &d, 102, &[])]);
}
#[test]
#[ignore = "started by another test"]
fn lobby_host() {
    let mut g = Game::new();
    g.frame();
    g.call("invite", &[]);
    g.frame();
    assert!(g.problems()[0].contains("no lobby"));
    // Left again before Steam has answered.
    g.call("open_lobby", &[2i64.into(), "public".into()]);
    g.call("leave_lobby", &[]);
    g.call("open_lobby", &[2i64.into(), "public".into()]);
    let id = g.until("lobby").field("lobby").as_str().to_string();
    assert_eq!(std::fs::read_dir(dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("lobby-")).count(), 1);
    g.call("set_lobby_data", &["map".into(), "Dünen".into()]);
    g.call("invite", &[]);
    g.frame();
    assert_eq!(file("page"), format!("invite {id}"));
    // The friend accepts.
    std::fs::write(dir().join("overlay-102"), format!("accept {id}")).unwrap();
    g.when("two are here", |g| g.call("lobby", &[]).field("members").as_list().len() == 2);
    let l = g.call("lobby", &[]);
    assert_eq!((l.field("owner").as_str(), l.field("limit").as_i64(), l.field("members").as_list()[1].field("name").as_str()), ("101", 2, "Player 102"));
    g.call("set_lobby_open", &[false.into()]);
    g.call("leave_lobby", &[]);
    g.when("out", |g| g.call("lobby", &[]).as_map().unwrap().is_empty());
}
#[test]
#[ignore = "started by another test"]
fn lobby_guest() {
    let mut g = Game::new();
    let e = g.until("join");
    let id = e.field("lobby").as_str().to_string();
    assert_eq!(e.field("code").as_str(), format!("steam:{id}"));
    g.call("find_lobbies", &[Value::from_json(&serde_json::json!({"map": "Dünen"}))]);
    let found = g.until("lobbies");
    let one = &found.field("lobbies").as_list()[0];
    assert_eq!((one.field("id").as_str(), one.field("members").as_i64(), one.field("data").field("map").as_str()), (id.as_str(), 1, "Dünen"));
    g.call("find_lobbies", &[Value::from_json(&serde_json::json!({"map": "Alm"}))]);
    assert!(g.until("lobbies").field("lobbies").as_list().is_empty());
    g.call("join_lobby", &[id.into()]);
    g.until("lobby");
    g.when("the host has left", |g| g.call("lobby", &[]).field("owner").as_str() == "102");
    // Closed and gone lobbies.
    g.call("leave_lobby", &[]);
    g.call("join_lobby", &["5".into()]);
    assert!(g.until("lobby").field("error").as_str().contains("not exist"));
}

#[test]
fn games_connect_over_steam() {
    let d = folder("wire");
    all_well(vec![player("wire_host", &d, 201, &[]), player("wire_guest", &d, 202, &[]), player("wire_stranger", &d, 203, &[])]);
}
fn wire_until(g: &mut Game, w: &mut SteamWire, seen: &mut Vec<WireEvent>, what: &str, f: impl Fn(&WireEvent) -> bool) -> WireEvent {
    let end = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(i) = seen.iter().position(&f) {
            return seen.remove(i);
        }
        assert!(Instant::now() < end, "never: {what}; seen {} events", seen.len());
        g.frame();
        seen.extend(w.poll());
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn wait_for(name: &str) -> String {
    let end = Instant::now() + Duration::from_secs(20);
    while file(name).is_empty() {
        assert!(Instant::now() < end, "no file {name}");
        std::thread::sleep(Duration::from_millis(5));
    }
    file(name)
}
fn tell(name: &str, text: &str) {
    std::fs::write(dir().join("part"), text).unwrap();
    std::fs::rename(dir().join("part"), dir().join(name)).unwrap();
}
fn long() -> Vec<u8> {
    (0..5_000_000u32).map(|i| (i * 7 + i / 1000) as u8).collect()
}
#[test]
#[ignore = "started by another test"]
fn wire_host() {
    let (mut g, mut seen) = (Game::new(), vec![]);
    let mut w = SteamWire(g.client.clone());
    w.host(&HostOptions::default()).unwrap();
    assert_eq!(w.key(), "steam:201", "as the guest sees it");
    let WireEvent::Open { code } = wire_until(&mut g, &mut w, &mut seen, "open", |e| matches!(e, WireEvent::Open { .. })) else { unreachable!() };
    tell("code", &code);
    let e = wire_until(&mut g, &mut w, &mut seen, "joined", |e| matches!(e, WireEvent::Joined { .. }));
    assert_eq!(e, WireEvent::Joined { peer: 202, key: "steam:202".into() });
    assert_eq!(w.ping(202), Some(20));
    // A whole game and, while it is under way, small orders that must not wait for it.
    w.send(202, Lane::Bulk, long());
    w.send(202, Lane::Bulk, vec![]);
    for i in 0..20u8 {
        w.send(202, Lane::Now, vec![i; 100]);
    }
    // A voice waits for the large thing as little.
    w.send(202, Lane::Loose, vec![8; 90]);
    let e = wire_until(&mut g, &mut w, &mut seen, "answer", |e| matches!(e, WireEvent::Message { .. }));
    assert_eq!(e, WireEvent::Message { peer: 202, lane: Lane::Now, data: b"got all".to_vec() });
    let e = wire_until(&mut g, &mut w, &mut seen, "left", |e| matches!(e, WireEvent::Left { .. }));
    assert_eq!(e, WireEvent::Left { peer: 202, why: "the other side left".into() });
    assert!(seen.is_empty(), "the stranger got in: {seen:?}");
    tell("over", "yes");
}
#[test]
#[ignore = "started by another test"]
fn wire_guest() {
    let (mut g, mut seen) = (Game::new(), vec![]);
    let mut w = SteamWire(g.client.clone());
    assert!(w.join("192.168.0.4:7000").is_err());
    w.join(&wait_for("code")).unwrap();
    wire_until(&mut g, &mut w, &mut seen, "joined", |e| *e == WireEvent::Joined { peer: 201, key: "steam:201".into() });
    let mut order = vec![];
    while order.len() < 23 {
        let WireEvent::Message { lane, data, .. } = wire_until(&mut g, &mut w, &mut seen, "message", |e| matches!(e, WireEvent::Message { .. })) else { unreachable!() };
        order.push((lane, data));
    }
    // Everything of the quick lane came before the end of the long message, in order.
    for i in 0..20 {
        assert!(order[i] == (Lane::Now, vec![i as u8; 100]), "message {i} is of {:?} with {} bytes", order[i].0, order[i].1.len());
    }
    assert!(order[20] == (Lane::Loose, vec![8; 90]) && order[21] == (Lane::Bulk, long()) && order[22] == (Lane::Bulk, vec![]));
    w.send(201, Lane::Now, b"got all".to_vec());
    // Closing lets that go out first.
    w.close(201);
    wire_until(&mut g, &mut w, &mut seen, "left", |e| matches!(e, WireEvent::Left { peer: 201, .. }));
    wait_for("over");
}
/// Knows the host but is not in the lobby.
#[test]
#[ignore = "started by another test"]
fn wire_stranger() {
    let (mut g, mut seen) = (Game::new(), vec![]);
    let mut w = SteamWire(g.client.clone());
    w.join("steam:12345").unwrap();
    let e = wire_until(&mut g, &mut w, &mut seen, "failed", |e| matches!(e, WireEvent::Failed { .. }));
    assert_eq!(e, WireEvent::Failed { why: "the lobby does not exist any more".into() });
}

#[test]
fn friends_play_one_game_over_steam() {
    let d = folder("together");
    std::fs::create_dir(d.join("game")).unwrap();
    std::fs::write(d.join("game/mote.toml"), "name = \"Yard\"\n").unwrap();
    std::fs::write(d.join("game/main.scene"), "[Node2D] Main\n  [Timer] Bell\n    autostart = true\n").unwrap();
    all_well(vec![player("shared_host", &d, 301, &[]), player("shared_guest", &d, 302, &[])]);
}
/// A game as in the player, whose other way to join is one that nobody uses here.
fn shared(start: impl Fn(&mut mote_runtime::Game), mut until: impl FnMut(&mote_runtime::Game) -> bool, then: &str) {
    let Start::On(c) = Client::start(&library(), 480, &[], false).unwrap() else { panic!("again") };
    let c = Rc::new(RefCell::new(*c));
    let mut g = mote_runtime::Game::open(dir().join("game"), Default::default()).unwrap();
    let (nobody, client) = (mote_net::local::LocalNet::default(), c.clone());
    g.set_wires(Rc::new(move |code| {
        Ok(match code {
            Some(_) => Box::new(SteamWire(client.clone())) as Box<dyn Wire>,
            None => Box::new(WithSteam::new(Box::new(nobody.wire("here")), client.clone())),
        })
    }));
    start(&mut g);
    let end = Instant::now() + Duration::from_secs(40);
    let frame = |g: &mut mote_runtime::Game| {
        let news = g.steam(|s| c.borrow_mut().frame(s));
        g.step(news);
        std::thread::sleep(Duration::from_millis(4));
        assert!(Instant::now() < end, "never: {:?}", g.world.input.link);
    };
    while !until(&g) {
        frame(&mut g);
    }
    tell(then, "yes");
    while file("host_done").is_empty() || file("guest_done").is_empty() {
        frame(&mut g);
    }
    // Everybody knows only of their own Steam, and nothing was found to differ.
    assert_eq!(g.steam(|s| s.facts()["id"].clone()), std::env::var("PRETEND_STEAM_USER").unwrap());
    assert_eq!(g.session().unwrap().stats.parted, 0);
}
fn here(g: &mote_runtime::Game) -> usize {
    g.world.input.link.players.iter().filter(|p| p.here).count()
}
#[test]
#[ignore = "started by another test"]
fn shared_host() {
    shared(|g| _ = g.world.call_global("net.host", &["Ada".into(), true.into(), 8i64.into()]).unwrap(), |g| here(g) == 2 && g.world.beat() > 600, "host_done");
}
#[test]
#[ignore = "started by another test"]
fn shared_guest() {
    let lobby = || std::fs::read_dir(dir()).unwrap().flatten().find_map(|e| Some(e.file_name().to_str()?.strip_prefix("lobby-")?.strip_suffix(".json")?.to_string()));
    let end = Instant::now() + Duration::from_secs(20);
    let code = loop {
        if let Some(l) = lobby() {
            break format!("steam:{l}");
        }
        assert!(Instant::now() < end, "no lobby");
        std::thread::sleep(Duration::from_millis(20));
    };
    // Until the host lets people in, too.
    std::thread::sleep(Duration::from_millis(500));
    shared(move |g| _ = g.world.call_global("net.join", &[code.as_str().into(), "Ben".into()]).unwrap(), |g| here(g) == 2 && g.world.beat() > 600 && g.world.input.link.state == "playing", "guest_done");
}
