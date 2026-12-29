//! What agents rely on, tried on the 2D starter project of `mote new`.

use mote_agent::{commands, mcp, server::Server, Session};
use mote_runtime::{Game, Options};
use serde_json::{json, Value as Json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

struct Fixture {
    dir: PathBuf,
    s: Session,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (a, b) = (e.path(), to.join(e.file_name()));
        if a.is_dir() { copy(&a, &b) } else { std::fs::write(b, std::fs::read_to_string(a).unwrap().replace("{TITLE}", "Coins").replace("{ID}", "coins")).unwrap() }
    }
}

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mote-agent-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../mote-cli/templates/2d"), &dir);
    dir
}

/// The same moments as in the recording, with their sound, also of a scene that is not the first.
#[test]
fn a_recording_is_filmed() {
    let dir = project("film");
    let replay = mote_agent::film::play(&dir, "wait 30", Some("player.scene".into())).unwrap();
    assert_eq!((replay.scene.as_str(), replay.ticks), ("player.scene", 30));
    let mut again = Game::open(&dir, Options::default()).unwrap();
    again.load_replay(&replay).unwrap();
    assert_eq!(again.world.current_scene, "player.scene");
    let take = mote_agent::film::Take { replay, to: dir.join("film"), fps: 24, width: 161, from: 0.25, until: None, look: None };
    let said = mote_agent::film::film(&dir, &take, |_, _| ()).unwrap();
    has(&said, &["6 pictures of 162x", "24 per second"]);
    assert_eq!(std::fs::read_dir(dir.join("film")).unwrap().count(), 7);
    // A quarter of a second in stereo with 16 bits.
    assert_eq!(std::fs::metadata(dir.join("film/sound.wav")).unwrap().len(), 44 + 12000 * 4);
    let _ = std::fs::remove_dir_all(dir);
}

fn game(name: &str) -> Fixture {
    let dir = project(name);
    let mut s = Session::new(Game::open(&dir, Options::default()).unwrap());
    // Whatever a test looks at, the scripts have to be there.
    s.handle("status", json!({})).unwrap();
    Fixture { dir, s }
}

impl Fixture {
    fn ok(&mut self, cmd: &str, p: Json) -> String {
        self.s.handle(cmd, p).unwrap_or_else(|e| panic!("{cmd}: {e}")).show()
    }
    fn err(&mut self, cmd: &str, p: Json) -> String {
        self.s.handle(cmd, p).map(|r| r.show()).expect_err("must fail")
    }
    fn eval(&mut self, e: &str) -> String {
        self.ok("eval", json!({"exprs": e}))
    }
    fn file(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join(f)).unwrap()
    }
}

#[track_caller]
fn has(text: &str, parts: &[&str]) {
    for p in parts {
        assert!(text.contains(p), "`{p}` is missing in:\n{text}");
    }
}

#[test]
fn an_agent_plays_judges_and_goes_back() {
    let mut f = game("plays");
    has(&f.ok("tree", json!({})), &["Player (CharacterBody2D) script=Player from player.scene", "groups=coins"]);

    let t = f.ok("step", json!({"input": "right 27; right+jump 25; right 10; wait 40"}));
    has(&t, &["tick 0 -> 102", "Player.position:", "start synth:coin"]);
    // A step that nobody gave a length ends when its input does.
    has(&f.ok("step", json!({"input": "left until Player.position.x < 400"})), &["Player.position"]);
    assert_eq!(f.eval("tick < 250 && Player.position.x < 400"), "true");

    let t = f.ok("step", json!({"input": "wait 5", "until": "Player.position.x > 5000", "max": "20"}));
    has(&t, &["NOT met", "Player.position.x"]);
    has(&f.ok("step", json!({"input": "click #nothing"})), &["STOPPED", "#nothing"]);

    let t = f.ok("rewind", json!({"to": "start"}));
    has(&t, &["-> 0"]);
    assert_eq!(f.eval("Player.position"), "[160, 600]");
    let t = f.ok("trace", json!({"exprs": ["Player.position.y"], "input": "wait 20; jump 20; wait 60"}));
    has(&t, &["min ", "max ", "first change"]);
}

#[test]
fn variants_are_compared_and_leave_the_present_alone() {
    let mut f = game("branch");
    f.ok("step", json!({"input": "wait 20"}));
    let t = f.ok("branch", json!({"variants": {"low": {"changes": {"Player.jump_speed": 300}}, "high": {"changes": {"Player.jump_speed": 900}}}, "input": "jump 30", "exprs": ["Player.position.y"]}));
    let y = |name: &str| t.lines().find(|l| l.starts_with(name)).and_then(|l| l.split_whitespace().nth(2)).and_then(|v| v.parse::<f64>().ok()).unwrap_or_else(|| panic!("{t}"));
    assert!(y("high") < y("low") - 50.0, "{t}");
    assert_eq!(f.eval("tick"), "20");
    assert_eq!(f.eval("Player.jump_speed"), "620");
}

#[test]
fn edits_reach_the_game_and_the_file_only_when_asked() {
    let mut f = game("edits");
    f.ok("set", json!({"Player.speed": 100}));
    assert!(!f.file("main.scene").contains("speed = 100"));
    has(&f.ok("save_node", json!({"node": "Player"})), &["speed"]);
    let t = f.ok("set", json!({"Player.speed": 450, "save": true}));
    has(&t, &["-> 450", "main.scene:"]);
    has(&f.file("main.scene"), &["speed = 450"]);
    has(&f.ok("inspect", json!({"node": "Player.speed"})), &["Player.speed = 450", "written at main.scene:"]);

    has(&f.ok("spawn", json!({"what": "coin.scene", "parent": "Coins", "name": "Extra", "props": {"position": [300, 400]}, "save": true})), &["Coins/Extra"]);
    assert_eq!(f.eval("count(\"coins\")"), "4");
    has(&f.file("main.scene"), &["[coin.scene] Extra"]);
    has(&f.ok("set", json!({"Extra.position": [320, 400], "save": true})), &["saved main.scene:"]);
    f.ok("free", json!({"node": "Coins/Extra", "save": true}));
    assert!(!f.file("main.scene").contains("Extra"));

    has(&f.err("set", json!({"Player.speeed": 1})), &["no property `speeed`", "`speed`"]);
    has(&f.err("call", json!({"node": "Player.fly"})), &["no method `fly`"]);
    has(&f.ok("emit", json!({"node": "Coin1.collected"})), &["Main.OnCollected"]);
}

#[test]
fn changed_files_are_told_and_broken_ones_explained() {
    let mut f = game("files");
    let scene = f.file("main.scene").replace("position = [160, 600]", "position = [200, 600]");
    std::fs::write(f.dir.join("main.scene"), scene).unwrap();
    has(&f.ok("eval", json!({"exprs": "Player.position"})), &["files applied:", "main.scene", "[200, 600]"]);

    let code = f.file("scripts/Coin.cs").replace("Audio.PlayOnce(\"coin\")", "Audio.PlayOnce(\"coyn\")");
    std::fs::write(f.dir.join("scripts/Coin.cs"), code).unwrap();
    std::fs::write(f.dir.join("extra.scene"), "[Node2D] X\n  positoin = [1, 2]\n  on ready -> .Nothing\n  [Sprite2D] S\n    texture = \"no.png\"\n").unwrap();
    let t = f.ok("check", json!({}));
    has(&t, &["scripts/Coin.cs:", "`coyn`", "extra.scene:2", "`position`", "extra.scene:3", "Nothing", "extra.scene:5", "no.png"]);
    has(&f.ok("status", json!({})), &["extra.scene:2"]);

    let code = f.file("scripts/Main.cs").replace("_score++", "_scor++");
    std::fs::write(f.dir.join("scripts/Main.cs"), code).unwrap();
    has(&f.ok("step", json!({"ticks": 2})), &["does not compile", "scripts/Main.cs:"]);
    has(&f.ok("status", json!({})), &["scripts: failed", "scripts/Main.cs:"]);
}

#[test]
fn tests_run_and_say_what_the_values_were() {
    let mut f = game("tests");
    has(&f.ok("test", json!({})), &["3 of 3 tests passed"]);
    std::fs::write(f.dir.join("tests/bad.test"), "test \"flies\"\nplay wait 30\nexpect Player.position.y < 100\n").unwrap();
    let t = f.err("test", json!({"filter": "flies"}));
    has(&t, &["FAILED flies", "tests/bad.test:3", "Player.position.y = 6", ".mote/tests/flies.png"]);
    assert!(f.dir.join(".mote/tests/flies.png").is_file());
    std::fs::write(f.dir.join("tests/bad.test"), "test \"x\"\nfly high\n").unwrap();
    has(&f.ok("check", json!({})), &["tests/bad.test:2"]);
}

#[test]
fn tests_close_and_open_the_game_and_print_values() {
    let mut f = game("reopen");
    std::fs::write(f.dir.join("tests/play.test"), "test \"kept\"\nset Player.position = [1060, 600]\nplay right until Player.position.x > 1200 max 60\nshow count(\"coins\")\nreopen\nexpect count(\"coins\") == 3\nglobal tree.reload_scene()\ncall tree.reload_scene()\n").unwrap();
    has(&f.ok("test", json!({})), &["1 of 1 test passed", "kept: count(\"coins\") = 2"]);
    std::fs::write(f.dir.join("tests/play.test"), "test \"x\"\ncall Main.get_tree().reload_current_scene()\n").unwrap();
    has(&f.err("test", json!({})), &["global tree.reload_scene()"]);
    has(&f.err("global", json!({"func": "tree.reload_current_scene"})), &["Did you mean `tree.reload_scene`"]);
    has(&f.ok("api", json!({"name": "reload_current_scene"})), &["Mote calls this `tree.reload_scene`"]);
    let found = f.ok("api", json!({"search": "how to save the game"}));
    assert!(found.starts_with("save."), "{found}");
}

#[test]
fn a_node_says_what_can_be_done_with_it_and_failed_tests_keep_the_moment() {
    let mut f = game("can");
    has(&f.ok("can", json!({"node": "Player"})), &["CALL", "move_and_slide()", "jump_speed = 620", "SIGNALS", "jump (key:Space)"]);
    has(&f.ok("can", json!({"node": "Coins/Coin1"})), &["OnBodyEntered", "-> Coins/Coin1.OnBodyEntered"]);
    has(&f.ok("can", json!({"node": "Player", "filter": "floor"})), &["is_on_floor"]);
    std::fs::write(f.dir.join("tests/play.test"), "test \"misses\"\nplay right 40\nexpect Player.position.x > 900\n").unwrap();
    has(&f.err("test", json!({})), &["mote do replay load .mote/tests/misses.replay"]);
    f.ok("replay", json!({"action": "load", "file": ".mote/tests/misses.replay"}));
    has(&f.eval("tick"), &["40"]);
}

#[test]
fn the_state_of_a_game_reads_in_words() {
    let mut f = game("state");
    f.ok("step", json!({"input": "right 20"}));
    has(&f.ok("state", json!({})), &["tick 20", "Player at [", "moving [", "groups: coins 3", "on screen"]);
    has(&f.ok("state", json!({"node": "Player", "json": true})), &["\"node\":\"Player\"", "\"on_floor\":", "\"tick\":20"]);
}

#[test]
fn recordings_play_again_exactly() {
    let mut f = game("replay");
    f.ok("step", json!({"input": "right 90; right+jump 10; left 30"}));
    let at = f.eval("Player.position");
    f.ok("replay", json!({"action": "save", "file": "walk"}));
    f.ok("restart", json!({}));
    has(&f.ok("replay", json!({"action": "verify", "file": "walk"})), &["exact"]);
    f.ok("replay", json!({"action": "load", "file": "walk"}));
    assert_eq!(f.eval("Player.position"), at);
}

#[test]
fn everything_in_the_table_is_usable_as_documented() {
    let mut names = std::collections::BTreeSet::new();
    for c in commands::commands() {
        assert!(names.insert(c.name), "{} is there twice", c.name);
        assert!(!c.doc.is_empty() || c.tool == c.name, "{} has no description", c.name);
        let example: Json = serde_json::from_str(c.example).unwrap_or_else(|e| panic!("{}: example: {e}", c.name));
        c.args(example.clone()).unwrap_or_else(|e| panic!("the example of {} is refused: {e}", c.name));
        let (hit, _) = mcp::resolve(c.tool, json!({"op": c.name})).unwrap();
        assert_eq!(hit.name, c.name);
        assert!(mcp::tools().iter().any(|t| t["name"] == c.tool), "tool {} is not described", c.tool);
    }
    // Clients cut or refuse long lists; all tools together must stay readable.
    let size = serde_json::to_string(&mcp::tools()).unwrap().len();
    assert!(size < 32_000, "the tool list has {size} bytes");
}

// -------------------------------------------------------------------- server

fn http(url: &str, head: &str, body: &str) -> (u16, String) {
    let mut c = std::net::TcpStream::connect(url.strip_prefix("http://").unwrap()).unwrap();
    let length = if head.contains("Content-Length") { String::new() } else { format!("\r\nContent-Length: {}", body.len()) };
    write!(c, "{head}{length}\r\nConnection: close\r\n\r\n{body}").unwrap();
    let mut t = String::new();
    let _ = c.read_to_string(&mut t);
    let status = t.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    (status, t.split_once("\r\n\r\n").map(|p| p.1.to_string()).unwrap_or_default())
}

/// Ask from another thread while this one runs the game.
fn ask(server: &mut Server, s: &mut Session, head: String, body: String, each: impl Fn(&mut Session)) -> (u16, String) {
    let url = server.live.url.clone();
    let t = std::thread::spawn(move || http(&url, &head, &body));
    let start = std::time::Instant::now();
    while !t.is_finished() {
        assert!(start.elapsed().as_secs() < 60, "no answer");
        server.poll(s);
        each(s);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    t.join().unwrap()
}

#[test]
fn only_local_programs_with_the_token_get_in_and_long_steps_do_not_block() {
    let mut f = game("server");
    let mut server = Server::start(&f.dir).unwrap();
    let live: Json = serde_json::from_str(&f.file(".mote/live.json")).unwrap();
    let (url, token) = (live["url"].as_str().unwrap().to_string(), live["token"].as_str().unwrap().to_string());
    let host = url.strip_prefix("http://").unwrap().to_string();
    let head = |path: &str, host: &str, token: &str, more: &str| format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}{more}");
    let call = json!({"cmd": "eval", "params": {"exprs": "tick"}}).to_string();
    let nothing = |_: &mut Session| {};

    let (st, t) = ask(&mut server, &mut f.s, head("/call", &host, &token, ""), call.clone(), nothing);
    assert_eq!(st, 200);
    assert_eq!(serde_json::from_str::<Json>(&t).unwrap()["text"], "0");
    assert_eq!(ask(&mut server, &mut f.s, head("/call", &host, "guess", ""), call.clone(), nothing).0, 401);
    assert_eq!(ask(&mut server, &mut f.s, head("/call", "evil.example", &token, ""), call.clone(), nothing).0, 403);
    assert_eq!(ask(&mut server, &mut f.s, head("/call", &host, &token, "\r\nOrigin: https://evil.example"), call, nothing).0, 403);
    let url2 = url.clone();
    assert_eq!(http(&url2, &format!("{}\r\nContent-Length: 99999999", head("/call", &host, &token, "")), "").0, 413);

    // A window runs the game; the answer comes when its ticks have passed.
    f.s.live = true;
    let ticks = std::cell::Cell::new(0);
    let body = json!({"cmd": "step", "params": {"ticks": 30}}).to_string();
    let (_, t) = ask(&mut server, &mut f.s, head("/call", &host, &token, ""), body, |s| {
        ticks.set(ticks.get() + 1);
        s.tick(vec![]);
    });
    has(&t, &["+30"]);
    assert!(ticks.get() >= 30);

    // MCP: the present protocol without a handshake, and the older ones with it.
    let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}});
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "query", "arguments": {"op": "eval", "exprs": ["count(\"coins\")"]}, "_meta": meta}}).to_string();
    let modern = "\r\nMCP-Protocol-Version: 2026-07-28\r\nMcp-Method: tools/call\r\nMcp-Name: query";
    let (st, t) = ask(&mut server, &mut f.s, head("/mcp", &host, &token, modern), msg.clone(), nothing);
    assert_eq!(st, 200, "{t}");
    assert_eq!(serde_json::from_str::<Json>(&t).unwrap()["result"]["content"][0]["text"], "3");
    let (st, t) = ask(&mut server, &mut f.s, head("/mcp", &host, &token, &modern.replace("query", "step")), msg, nothing);
    assert_eq!((st, serde_json::from_str::<Json>(&t).unwrap()["error"]["code"].clone()), (400, json!(-32020)));
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}).to_string();
    let (_, t) = ask(&mut server, &mut f.s, head("/mcp", &host, &token, ""), msg, nothing);
    assert_eq!(serde_json::from_str::<Json>(&t).unwrap()["result"]["protocolVersion"], "2025-06-18");
}

/// Files of a bigger game that `check` once complained about without a reason.
#[test]
fn check_knows_what_is_used_and_what_is_a_name() {
    let mut f = game("check");
    let write = |file: &str, t: &str| {
        std::fs::create_dir_all(f.dir.join(file).parent().unwrap()).unwrap();
        std::fs::write(f.dir.join(file), t).unwrap();
    };
    write("scripts/Extra.cs", r#"using Mote;
public partial class Extra : Node2D
{
    public string Code = "en";
    public override void _Ready()
    {
        if (Save.Exists("slot-1")) Save.Load("slot-1");
        Save.Write("slot-1");
        var words = GD.LoadJson("ui/lang/" + Code + ".json");
        var gone = GD.LoadText("ui/lang/missing.json");
    }
}
"#);
    write("ui/lang/en.json", "{\"a\": 1}");
    write("ui/lang/unread.txt", "x");
    write("art/red.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"><rect width=\"8\" height=\"8\" fill=\"red\"/></svg>");
    write("ui/shared.css", ".both { color: #fff }\n.only-b { color: #f00 }\n.nobody { color: #0f0 }\n");
    write("ui/row.html", "<div class=\"both\">{{title}}</div>");
    write("ui/a.html", "<link rel=\"stylesheet\" href=\"shared.css\"><div class=\"both\">a</div>");
    write("ui/b.html", "<link rel=\"stylesheet\" href=\"shared.css\"><div class=\"only-b\"><component src=\"ui/row.html\" title=\"x\"></component><img src=\"art/{{color}}.svg\"></div>");
    write("extra.scene", "[Extra] Extra\n  [UILayer] A\n    document = \"ui/a.html\"\n  [UILayer] B\n    document = \"ui/b.html\"\n    data = {\"color\": \"red\"}\n");
    let scene = f.file("main.scene") + "  [extra.scene] Extra\n";
    write("main.scene", &scene.replace("[Extra] Extra", ""));
    write("extra.scene", &f.file("extra.scene").replace("[Extra] Extra", "[Node2D] Extra\n  script = \"Extra\""));
    let toml = f.file("mote.toml") + "\n[packs]\nonly = [\"some-pack\"]\n";
    write("mote.toml", &toml);
    write("chest.loot", "{\n  \"legendry\": [\"crown\"],\n  \"rare\": { \"loot/arms.loot\": 1, \"ring\": -1 },\n  \"common\": [\"bread\"]\n}");
    let t = f.ok("check", json!({}));
    has(&t, &["chest.loot:2: error: no tier \"legendry\". Did you mean `legendary`?", "chest.loot:3: error: \"ring\" takes a weight above 0", "loot/arms.loot"]);
    has(&t, &["ui/lang/missing.json", ".nobody", "`some-pack` is not there. Animation packs are an optional extra", "itch.io/universal-animation-library-2"]);
    let problems = t.split_once(" error").unwrap().1;
    for no in ["slot-1", "only-b", "row.html", "en.json:", "red.svg", "CS0"] {
        assert!(!problems.contains(no), "`{no}` should not be in:\n{t}");
    }
}

#[test]
fn clicks_say_what_is_in_the_way() {
    let mut f = game("clicks");
    std::fs::write(f.dir.join("ui/front.html"), "<div id=\"cover\" style=\"position: absolute; left: 0; top: 0; width: 400px; height: 300px; background: #222\"></div><button id=\"ok\" style=\"position: absolute; left: 600px; top: 300px\">front</button>").unwrap();
    std::fs::write(f.dir.join("ui/back.html"), "<button id=\"under\" style=\"position: absolute; left: 100px; top: 100px\">u</button><button id=\"ok\" style=\"position: absolute; left: 600px; top: 500px\">back</button>").unwrap();
    std::fs::write(f.dir.join("main.scene"), "[Node2D] Main\n  [UILayer] Back\n    document = \"ui/back.html\"\n    layer = 1\n  [UILayer] Front\n    document = \"ui/front.html\"\n    layer = 5\n").unwrap();
    f.s = Session::new(Game::open(&f.dir, Options::default()).unwrap());
    has(&f.ok("step", json!({"input": "wait 2; click #under"})), &["STOPPED", "#cover"]);
    // The id exists twice: a layer decides.
    has(&f.ok("step", json!({"input": "click Back #ok"})), &["Back.clicked(\"ok\")"]);
    has(&f.ok("step", json!({"input": "click Front #ok"})), &["Front.clicked(\"ok\")"]);
    // Right after a file changed, nothing is laid out yet.
    let html = f.file("ui/back.html").replace("top: 500px", "top: 600px");
    std::fs::write(f.dir.join("ui/back.html"), html).unwrap();
    has(&f.ok("step", json!({"input": "click Back #ok"})), &["Back.clicked(\"ok\")"]);
    assert_eq!(f.eval("ui(\"Back #ok\").focused == null"), "false");
}

/// `expand` shows more of the game, so the size of the window is not the size of the game.
#[test]
fn another_screen_shows_all_of_the_game() {
    let mut f = game("screen");
    let toml = f.file("mote.toml");
    let at = toml.find("[window]").unwrap() + "[window]\n".len();
    let rest: String = toml[at..].lines().filter(|l| !l.starts_with("stretch")).map(|l| format!("{l}\n")).collect();
    std::fs::write(f.dir.join("mote.toml"), format!("{}stretch = \"expand\"\n{rest}", &toml[..at])).unwrap();
    f.s = Session::new(Game::open(&f.dir, Options::default()).unwrap());
    f.ok("step", json!({"input": "screen 1024x768; wait 2"}));
    // 1280x720 fits at a scale of 0.8.
    assert_eq!(f.s.game.world.screen_size().to_array(), [1280.0, 960.0]);
}

#[test]
fn fields_that_are_not_exported_can_be_set_for_a_try() {
    let mut f = game("private");
    f.ok("step", json!({"ticks": "2"}));
    has(&f.ok("set", json!({"Main._score": 2})), &["-> 2"]);
    assert_eq!(f.eval("Main._score"), "2");
    has(&f.err("set", json!({"Main._score": 1, "save": true})), &["_score"]);
}

#[test]
fn times_can_be_measured_from_a_moment_on() {
    let mut f = game("perf");
    f.ok("step", json!({"ticks": "30"}));
    f.ok("perf", json!({"reset": true}));
    f.ok("step", json!({"ticks": "3"}));
    has(&f.ok("perf", json!({})), &["of the last 3", "gpu=true"]);
    has(&f.ok("eval", json!({"exprs": "Hud.data", "json": true})), &["{\"score\":0,\"total\":3,\"won\":false}"]);
}

#[test]
fn a_script_says_what_matters_and_the_map_and_search_help_to_find_it() {
    let dir = project("says");
    let code = std::fs::read_to_string(dir.join("scripts/Player.cs")).unwrap();
    let brace = code.find('{').unwrap() + 1;
    std::fs::write(dir.join("scripts/Player.cs"), format!("{}\n    public string GetStateForAgents() => \"three coins to go\";\n{}", &code[..brace], &code[brace..])).unwrap();
    std::fs::write(dir.join("scripts/Purse.cs"), "/// <summary>What the player carries. Nothing else.</summary>\npublic class Purse\n{\n}\n").unwrap();
    let mut s = Session::new(Game::open(&dir, Options::default()).unwrap());
    s.handle("status", json!({})).unwrap();
    let mut f = Fixture { dir, s };
    has(&f.ok("state", json!({})), &["Player at [", "\n    three coins to go"]);
    has(&f.ok("map", json!({})), &["scripts/Purse.cs  4 lines  What the player carries."]);
    has(&f.ok("map", json!({"files": "carries"})), &["scripts/Purse.cs"]);
    has(&f.err("map", json!({"files": "dragon"})), &["search dragon"]);
    has(&f.ok("search", json!({"words": "carries dragon"})), &["lines with 1 of them", "WITH carries", "scripts/Purse.cs"]);
    // A second word after the first lands in `file` on the command line.
    has(&f.ok("search", json!({"words": "player", "file": "carries"})), &["scripts/Purse.cs"]);
}
