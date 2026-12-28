//! A person at a game with the overlay, played by a script: the loop of the player program
//! without its window, the real agent server, and a stand-in for the `claude` program.
#![cfg(unix)]

use mote_agent::playtest::{Playtest, PlaytestOptions};
use mote_agent::server::{Client, Server};
use mote_agent::Session;
use mote_core::input::InputEvent;
use mote_core::Value;
use mote_render::{Renderer, View};
use mote_runtime::{Game, Options, Replay};
use serde_json::{json, Value as Json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FRAME: f64 = 1.0 / 60.0;

const FILES: &[(&str, &str)] = &[
    ("mote.toml", "name = \"Gap\"\n[window]\nwidth = 1280\nheight = 720\n[render]\nclear_color = \"#bfe3f7\"\n[input]\nright = [\"key:D\"]\nleft = [\"key:A\"]\njump = [\"key:Space\"]\n"),
    ("main.scene", r##"[Node2D] Level
  [DrawShape2D] Hills
    position = [760, 600]
    size = [900, 420]
    shape = "circle"
    color = "#8fcf8a"
  [StaticBody2D] Ground
    position = [300, 620]
    [CollisionShape2D] Shape
      size = [600, 80]
    [DrawShape2D] Look
      size = [600, 80]
      color = "#5b8c3e"
  [StaticBody2D] HighPlatform
    position = [980, 520]
    [CollisionShape2D] Shape
      size = [420, 40]
    [DrawShape2D] Look
      size = [420, 40]
      color = "#8a5a35"
  [CharacterBody2D] Player
    position = [120, 540]
    script = "Player"
    [CollisionShape2D] Shape
      size = [40, 60]
    [DrawShape2D] Look
      size = [40, 60]
      color = "#e4572e"
  [UILayer] Hud
    document = "hud.html"
"##),
    ("hud.html", "<link rel=\"stylesheet\" href=\"hud.css\"><div id=\"title\">Mind the gap</div>"),
    ("hud.css", "#title { position: absolute; left: 24px; top: 18px; color: #20405a; font-size: 28px }"),
    ("Player.cs", r#"using Mote;
public partial class Player : CharacterBody2D
{
    [Export] public float Speed = 220;
    public int Falls;
    Vector2 _start;
    float _jumpPower = 420;
    [Signal] public delegate void DiedEventHandler();
    public override void _Ready() { _start = Position; }
    public override void _PhysicsProcess(double delta)
    {
        var v = Velocity;
        v.X = (Input.GetActionStrength("right") - Input.GetActionStrength("left")) * Speed;
        v.Y += 980 * (float)delta;
        if (IsOnFloor() && Input.IsActionJustPressed("jump")) v.Y = -_jumpPower;
        Velocity = v;
        MoveAndSlide();
        if (Position.Y > 900) { Falls++; EmitSignal("died"); Position = _start; Velocity = Vector2.Zero; }
    }
}
"#),
];

struct Desk {
    dir: PathBuf,
    s: Session,
    server: Server,
    since_look: f64,
    frames: u32,
}

fn key(key: &str, pressed: bool) -> InputEvent {
    InputEvent::Key { key: key.into(), pressed }
}

impl Desk {
    fn new(name: &str, size: (u32, u32), change: impl Fn(&Path), o: PlaytestOptions) -> Desk {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mote/fake")).unwrap();
        for (f, t) in FILES {
            std::fs::write(dir.join(f), t).unwrap();
        }
        let fake = dir.join(".mote/fake/claude");
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_claude.py"), &fake).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        change(&dir);
        let mut s = Session::new(Game::open(&dir, Options::default()).unwrap());
        s.renderer = Some(Renderer::new_headless(size.0, size.1).unwrap());
        s.live = true;
        let server = Server::start(&dir).unwrap();
        let o = PlaytestOptions { program: o.program.or(Some(fake)), name: if o.name.is_empty() { "now".into() } else { o.name }, ..o };
        s.playtest = Some(Box::new(Playtest::new(&mut s, o).unwrap()));
        Desk { dir, s, server, since_look: 0.0, frames: 0 }
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Playtest, &mut Session) -> R) -> R {
        let mut p = self.s.playtest.take().unwrap();
        let r = f(&mut p, &mut self.s);
        self.s.playtest = Some(p);
        r
    }
    /// One frame of the player program.
    fn frame(&mut self, events: &[InputEvent]) {
        self.server.poll(&mut self.s);
        self.since_look += FRAME;
        if self.since_look >= 0.25 {
            self.since_look = 0.0;
            self.s.poll_files();
        }
        let mut game: Vec<InputEvent> = vec![];
        for e in events {
            if !self.with(|p, s| p.event(s, e)) {
                game.push(e.clone());
            }
        }
        if !self.s.held {
            let mut all = self.with(|p, _| p.take_input());
            all.extend(game);
            self.s.tick(all);
            self.with(|p, s| p.ticked(s));
        }
        self.with(|p, s| p.update(s, FRAME));
        let text = self.s.game.text.clone();
        let mut r = self.s.renderer.take().unwrap();
        let mut p = self.s.playtest.take().unwrap();
        // Drawing in software is slow; only frames that somebody looks at are drawn.
        if self.frames % 12 == 0 || !events.is_empty() || self.s.held {
            self.s.game.draw(&mut r, &View::default(), |r| p.overlay(r, &text)).unwrap();
        }
        (self.s.renderer, self.s.playtest) = (Some(r), Some(p));
        self.frames += 1;
    }
    fn frames(&mut self, n: u32) {
        (0..n).for_each(|_| self.frame(&[]));
    }
    fn press(&mut self, k: &str) {
        self.frame(&[key(k, true)]);
        self.frame(&[key(k, false)]);
    }
    fn click(&mut self, x: f32, y: f32) {
        self.frame(&[InputEvent::MouseMove { x, y, dx: 0.0, dy: 0.0 }]);
        self.frame(&[InputEvent::MouseButton { button: "left".into(), pressed: true }]);
        self.frame(&[InputEvent::MouseButton { button: "left".into(), pressed: false }]);
    }
    /// Open the chat, type like an input method or dictation does, and send.
    fn tell(&mut self, text: &str) {
        self.press("F1");
        self.frames(2);
        for part in text.split_inclusive(' ') {
            self.frame(&[InputEvent::Text { text: part.into() }]);
        }
        self.press("Enter");
    }
    /// Let frames pass, in real time, until something is so.
    fn until(&mut self, what: &str, mut f: impl FnMut(&Json) -> bool) -> Json {
        let start = Instant::now();
        loop {
            self.frame(&[]);
            std::thread::sleep(Duration::from_millis(4));
            let j = self.status();
            if f(&j) {
                return j;
            }
            assert!(start.elapsed().as_secs() < 60, "waited in vain: {what}\n{j:#}");
        }
    }
    fn call(&mut self, cmd: &str, a: Json) -> Result<String, String> {
        self.s.handle(cmd, a).map(|r| r.show())
    }
    fn status(&mut self) -> Json {
        self.s.handle("playtest_status", json!({})).unwrap().body
    }
    fn timeline(&mut self) -> String {
        self.status()["timeline"].as_array().unwrap().iter().filter_map(Json::as_str).collect::<Vec<_>>().join("\n")
    }
    fn player(&self, p: &str) -> Value {
        let w = &self.s.game.world;
        let id = w.find(w.scene_root(), "Player").unwrap();
        w.get(id, p).or_else(|| w.host().unwrap().state(w, id).get(p).cloned()).unwrap()
    }
    fn x(&self) -> f32 {
        self.player("position").as_vec2().x
    }
    /// The window's picture, for people to look at.
    fn shot(&mut self, name: &str) {
        if std::env::var_os("MOTE_SHOTS").is_some() {
            // Let it fade in.
            for _ in 0..25 {
                self.with(|p, s| p.update(s, FRAME));
            }
        }
        self.frame(&[]);
        let text = self.s.game.text.clone();
        let mut p = self.s.playtest.take().unwrap();
        let mut r = self.s.renderer.take().unwrap();
        self.s.game.draw(&mut r, &View::default(), |r| p.overlay(r, &text)).unwrap();
        let png = mote_render::encode_png(&r.capture().unwrap()).unwrap();
        (self.s.renderer, self.s.playtest) = (Some(r), Some(p));
        if let Some(d) = std::env::var_os("MOTE_SHOTS") {
            std::fs::create_dir_all(&d).unwrap();
            let of = std::thread::current().name().unwrap_or("").chars().take(4).collect::<String>();
            std::fs::write(Path::new(&d).join(format!("{of}-{name}.png")), png).unwrap();
        }
    }
    fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"))
    }
    fn heard(&self) -> Vec<Json> {
        self.read(".mote/fake/heard.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    fn finish(mut self) -> PathBuf {
        self.with(|p, s| p.finish(s));
        self.dir.clone()
    }
}

fn dotnet() -> bool {
    let ok = mote_script::project::dotnet_root().is_some();
    if !ok {
        eprintln!("skipped: .NET is not installed");
    }
    ok
}

/// F6 during a talk: the editor keeps the game still, nothing of the talk lies over it, and closing it lets the game go on.
#[test]
fn the_editor_opens_during_a_talk() {
    use mote_agent::scene_edit::{is_open, toggle};
    if !dotnet() {
        return;
    }
    let mut d = Desk::new("talk-and-edit", (1280, 720), |_| {}, PlaytestOptions::default());
    // Claude holds the game while it works.
    d.frames(400);
    d.s.held = true;
    d.frames(400);
    let seen = |d: &mut Desk| {
        let mut r = d.s.renderer.take().unwrap();
        let text = d.s.game.text.clone();
        let n = d.with(|p, _| p.overlay(&mut r, &text)).len();
        d.s.renderer = Some(r);
        n
    };
    assert!(seen(&mut d) > 0, "who holds the game is told");
    toggle(&mut d.s);
    d.frames(2);
    assert_eq!(seen(&mut d), 0, "the editor's own bar tells that the game stands still");
    // The chat opens and closes over the editor, which ends what Claude held.
    d.press("F1");
    d.frames(2);
    d.press("F1");
    d.frames(60);
    assert!(is_open(&d.s) && d.s.held);
    toggle(&mut d.s);
    d.frames(2);
    assert!(!d.s.held, "nobody holds the game any more");

    // The other way round: the editor opens while the chat does, and stays.
    d.press("F1");
    d.frames(2);
    toggle(&mut d.s);
    d.press("F1");
    d.frames(60);
    assert!(is_open(&d.s) && d.s.held);
    toggle(&mut d.s);
    d.frames(2);
    assert!(!d.s.held);
    d.finish();
}

/// The whole story: fall into the gap, mark it, ask for a higher jump, try again, make it.
#[test]
fn a_session_from_the_first_fall_to_the_notes() {
    if !dotnet() {
        return;
    }
    let mut d = Desk::new("story", (1280, 720), |d| std::fs::write(d.join("talk.md"), "One jump decides everything.\nshow: Player.Falls\nshow: Player.Wings\n").unwrap(), PlaytestOptions::default());
    d.shot("help");
    d.frames(20);

    // Run and mark the edge; then fall three times.
    d.frame(&[key("D", true)]);
    while d.x() < 520.0 {
        d.frame(&[]);
    }
    let tick = d.s.game.world.tick;
    d.press("F2");
    d.frames(6);
    d.shot("marked");
    d.press("F2");
    d.frame(&[InputEvent::Text { text: "the gap is too wide".into() }]);
    d.shot("note");
    let now = d.s.game.world.tick;
    d.frames(10);
    assert_eq!(d.s.game.world.tick, now, "writing a note holds the game");
    d.press("Enter");
    let mut jumping = false;
    for n in 1..=3 {
        while d.player("Falls") != Value::Int(n) {
            let near_edge = d.x() > 570.0 && d.x() < 600.0;
            let e = [key("Space", near_edge)];
            d.frame(if std::mem::replace(&mut jumping, near_edge) != near_edge { &e } else { &[] });
        }
    }
    let t = d.timeline();
    assert!(t.contains("Mark 1: the gap is too wide"), "{t}");
    assert!(t.contains("Lost a life at") && t.contains("signal died"), "{t}");
    assert!(t.contains("Failed 3 times at the same place"), "{t}");

    // Going back while keys are down: the game's keys stay true.
    let before = d.s.game.world.tick;
    d.press("F4");
    let after = d.s.game.world.tick;
    assert!((before - after) >= 300 && (before - after) < 360, "{before} {after}");
    d.frames(50);
    assert!(d.s.game.world.input.strength("right") > 0.0, "still held");
    d.frame(&[key("D", false)]);

    // Ask for a change by voice or keyboard.
    d.press("F1");
    d.frames(3);
    d.shot("open");
    d.press("F1");
    d.tell("jump higher please");
    let s = d.until("the change", |j| j["changes"].as_array().unwrap().len() == 1 && j["busy"].is_null());
    assert_eq!(s["changes"][0]["what"], json!(["Jump power 420 → 520"]));
    assert_eq!(s["open_points"].as_array().unwrap().len(), 1);
    d.shot("reply");
    let heard = d.heard();
    let text = heard[0]["text"].as_str().unwrap();
    for part in ["<player>\njump higher please\n</player>", "scene main.scene", "player: Player at", "input, last 10 s", "jump", "last mark: mark-1", "the gap is too wide", "values: Player.Falls = ", "Player.Wings = ? ("] {
        assert!(text.contains(part), "{part} is missing in\n{text}");
    }
    assert_eq!(heard[0]["pictures"], 1);
    let role = d.read(".mote/claude-prompt.md");
    assert!(role.contains("One jump decides everything.") && !role.contains("show:"), "{role}");

    // Try from the mark with the new jump, once the scripts are replaced.
    while d.s.game.is_building() {
        d.frame(&[]);
        std::thread::sleep(Duration::from_millis(10));
    }
    d.frames(20);
    d.press("F5");
    assert_eq!(d.s.game.world.tick, tick);
    d.frames(60);
    d.frame(&[key("D", true)]);
    while d.x() < 575.0 {
        d.frame(&[]);
    }
    d.frame(&[key("Space", true)]);
    d.frames(70);
    assert_eq!(d.player("Falls"), Value::Int(0));
    assert!(d.x() > 780.0 && d.player("position").as_vec2().y < 520.0, "on the platform: {:?}", d.player("position"));
    d.frame(&[key("D", false), key("Space", false)]);

    // A live value; then it is taken back, and a mistake is reported and repaired.
    d.tell("run faster");
    d.until("faster", |j| j["changes"].as_array().unwrap().len() == 2 && j["busy"].is_null());
    assert_eq!(d.player("Speed"), Value::Float(330.0));
    assert_eq!(d.status()["changes"][1]["what"], json!(["Player speed 220 → 330"]));
    // It survives going back to before it was made, and is written when it is kept.
    d.press("F5");
    d.frames(60);
    assert_eq!(d.player("Speed"), Value::Float(330.0));
    d.press("F1");
    d.shot("changes");
    d.with(|p, s| p.press(s, "keep-2"));
    assert!(d.read("main.scene").contains("speed = 330"));
    d.press("F1");
    let r = d.call("playtest_undo", json!({"id": 2})).unwrap();
    assert!(r.contains("undone"), "{r}");
    assert!(!d.read("main.scene").contains("speed"));
    assert_eq!(d.player("Speed"), Value::Float(220.0));

    d.tell("break it");
    d.until("repair", |j| j["busy"].is_null() && d_has(j, "fixed"));
    assert!(d.heard().iter().any(|h| h["text"].as_str().unwrap().starts_with("<game>\nAfter the last change")));
    let t = d.timeline();
    assert!(t.contains("That had a typing mistake"), "{t}");

    // It falls over and comes back with its conversation.
    d.tell("crash now");
    d.until("comes back", |j| d_has(j, "I am back"));
    let starts: Vec<Json> = d.read(".mote/fake/starts.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(starts.len(), 2);
    let args = starts[1]["args"].as_array().unwrap();
    assert!(args.windows(2).any(|w| w == [json!("--resume"), json!("session-1")]), "{args:?}");
    assert!(starts[0]["args"].as_array().unwrap().contains(&json!("claude-opus-5-6")));

    d.tell("think long");
    d.until("thinks", |j| j["busy"] == "thinking");
    d.frames(20);
    d.press("F1");
    d.shot("busy");
    d.with(|p, s| p.press(s, "stop"));
    d.until("stopped", |j| j["busy"].is_null());
    d.press("F1");

    // Everything is in the notes, and the recording repeats the session with its file changes.
    let pid = starts[1]["pid"].as_u64().unwrap();
    let cost = d.status()["overlay_ms"].clone();
    eprintln!("overlay {cost}");
    let dir = d.finish();
    std::thread::sleep(Duration::from_millis(50));
    assert!(!Path::new(&format!("/proc/{pid}")).exists(), "claude ends with the game");
    let notes = std::fs::read_to_string(dir.join("playtests/now/notes.md")).unwrap();
    for part in ["# Playtest of Gap", "The jump was too low for the gap.", "## Wishes", "Jumps should reach the high platform", "- [ ]", "asked: “jump higher please”", "+ float _jumpPower = 520;", "(undone)", "![Mark 1](shots/mark-1.png)", "**You:** jump higher please", "**Claude:** Your jump is a good deal higher", "Failed 3× at"] {
        assert!(notes.contains(part), "{part} is missing in\n{notes}");
    }
    assert!(dir.join("playtests/now/shots/mark-1.png").metadata().unwrap().len() > 1000);
    assert!(dir.join("playtests/now/takes/1.json").is_file());
    let replay: Replay = serde_json::from_slice(&std::fs::read(dir.join("playtests/now/replay.json")).unwrap()).unwrap();
    let mut g = Game::open(&dir, Options::default()).unwrap();
    assert_eq!(g.verify_replay(&replay).unwrap(), Ok(()));
}

fn d_has(j: &Json, text: &str) -> bool {
    j["timeline"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains(text))
}

/// The overlay is no part of the game: the same input gives the same state with and without it.
#[test]
fn the_game_does_not_notice() {
    let change = |dir: &Path| {
        std::fs::remove_file(dir.join("Player.cs")).unwrap();
        let t = std::fs::read_to_string(dir.join("main.scene")).unwrap().replace("    script = \"Player\"\n", "");
        std::fs::write(dir.join("main.scene"), t).unwrap();
    };
    let mut d = Desk::new("clean", (640, 360), change, PlaytestOptions { claude: false, ..Default::default() });
    let mut plain = Game::open(&d.dir, Options::default()).unwrap();
    d.frames(30);
    d.press("F1");
    d.frame(&[InputEvent::Text { text: "a".into() }, key("A", true), key("A", false)]);
    d.press("F3");
    d.click(300.0, 610.0);
    d.press("F3");
    d.press("F1");
    d.press("F2");
    d.frames(90);
    let inputs = d.s.game.recorded().0.clone();
    for t in 1..=d.s.game.world.tick {
        plain.step(inputs.get(&t).cloned().unwrap_or_default());
    }
    assert_eq!(d.s.game.world.state_hash(), plain.world.state_hash());
    let t: Vec<_> = inputs.values().flatten().collect();
    assert!(!t.iter().any(|e| matches!(e, InputEvent::Text { .. } | InputEvent::Key { .. } | InputEvent::MouseButton { .. })), "{t:?}");
    d.finish();
}

/// The chat of plain play: no Claude before the first message, and no notes about nothing.
#[test]
fn a_quiet_chat_starts_with_the_first_message() {
    let change = |dir: &Path| {
        std::fs::remove_file(dir.join("Player.cs")).unwrap();
        let t = std::fs::read_to_string(dir.join("main.scene")).unwrap().replace("    script = \"Player\"\n", "");
        std::fs::write(dir.join("main.scene"), t).unwrap();
    };
    let quiet = || PlaytestOptions { quiet: true, ..Default::default() };
    let mut d = Desk::new("quiet", (640, 360), change, quiet());
    d.press("F1");
    d.frames(20);
    d.press("F1");
    d.frames(5);
    let dir = d.finish();
    assert!(!dir.join("playtests/now").exists());
    assert!(!dir.join(".mote/claude-mcp.json").exists(), "claude was started without a message");

    let mut d = Desk::new("quiet", (640, 360), change, quiet());
    d.tell("hello");
    d.until("claude starts", |_| Path::new(env!("CARGO_TARGET_TMPDIR")).join("quiet/.mote/claude-mcp.json").exists());
    assert!(d.finish().join("playtests/now/notes.md").exists());

    // It waits in the session until F1, or until an agent uses it.
    let mut d = Desk::new("quiet", (640, 360), change, quiet());
    d.with(|p, s| p.finish(s));
    (d.s.playtest, d.s.chat) = (None, Some(quiet()));
    mote_agent::playtest::begin(&mut d.s).unwrap();
    assert!(d.s.playtest.is_some() && d.s.chat.is_none());
    d.finish();
}

/// A login that ran out: the chat says so in plain words, a button signs in, and the message goes out again.
#[test]
fn signing_in_again_sends_the_message() {
    if !dotnet() {
        return;
    }
    let out = |dir: &Path| std::fs::write(dir.join(".mote/fake/logged_out"), "Failed to authenticate: this login reached its time limit and cannot be renewed. Run `claude auth login` to sign in again").unwrap();
    let mut d = Desk::new("signin", (1280, 720), out, PlaytestOptions::default());
    d.tell("the shadows jump");
    let s = d.until("login trouble", |j| !j["trouble"].is_null());
    let words = s["trouble"].as_str().unwrap();
    assert!(words.contains("Press Sign in") && !words.contains("TOKEN"), "{words}");
    assert_eq!(s["waiting_messages"], json!(["the shadows jump"]));
    d.press("F1");
    d.shot("signed out");
    // Given up in the browser, then done.
    d.with(|p, s| p.press(s, "sign-in"));
    d.until("given up", |j| j["trouble"].as_str().is_some_and(|t| t.contains("did not finish")));
    std::fs::write(d.dir.join(".mote/fake/may_sign_in"), "").unwrap();
    d.with(|p, s| p.press(s, "sign-in"));
    let s = d.until("an answer", |j| d_has(j, "I see."));
    assert!(s["trouble"].is_null());
    assert_eq!(s["waiting_messages"], json!([]));
    assert!(d.read(".mote/fake/heard.jsonl").contains("the shadows jump"));
    d.finish();
}

/// Without a program there is guidance, and any other agent can take part.
#[test]
fn guidance_and_another_agent() {
    if !dotnet() {
        return;
    }
    let out = |dir: &Path| std::fs::write(dir.join(".mote/fake/logged_out"), "").unwrap();
    let mut d = Desk::new("guest", (1280, 720), out, PlaytestOptions::default());
    d.tell("hello there");
    let s = d.until("login trouble", |j| !j["trouble"].is_null());
    assert!(s["trouble"].as_str().unwrap().contains("not signed in"));
    assert_eq!(s["waiting_messages"], json!(["hello there"]));
    d.press("F1");
    d.shot("trouble");

    // Another agent asks over the network and gets what waits.
    let dir = d.dir.clone();
    let agent = std::thread::spawn(move || {
        let mut c = Client::connect(&dir).unwrap();
        let mut say = |cmd: &str, a: Json| c.call(cmd, &a).unwrap();
        let first = say("playtest_wait", json!({"timeout": 20}));
        say("playtest_say", json!({"text": "Hi! What would you like?"}));
        let second = say("playtest_wait", json!({"timeout": 20}));
        say("playtest_note", json!({"kind": "feeling", "text": "The start is calm."}));
        say("set", json!({"changes": {"Hud.visible": false}}));
        say("playtest_say", json!({"text": "The title is gone."}));
        (first, second)
    });
    d.until("answer", |j| d_has(j, "What would you like"));
    d.press("F1");
    d.tell("hide the title");
    d.until("done", |j| d_has(j, "The title is gone") && j["changes"].as_array().unwrap().len() == 1);
    let (first, second) = agent.join().unwrap();
    assert!(first.show().contains("hello there") && !first.images.is_empty());
    assert!(second.show().contains("hide the title"));

    // Point at something, then go on.
    d.press("F3");
    d.click(300.0, 615.0);
    d.shot("inspect");
    d.press("F1");
    d.shot("attached");
    d.frame(&[InputEvent::Text { text: "make this longer".into() }]);
    d.press("Enter");
    d.frames(60);
    let r = d.call("playtest_wait", json!({})).unwrap();
    assert!(r.contains("the player points at: Ground/Look (DrawShape2D)"), "{r}");
    d.call("playtest_say", json!({"text": "It is longer."})).unwrap();

    // With the box ticked the chat stays open and the game waits.
    d.press("F1");
    d.frames(2);
    d.click(879.0, 700.0);
    d.frame(&[InputEvent::Text { text: "one more".into() }]);
    assert_eq!(d.read(".mote/playtest.json"), r#"{"stay_paused":true}"#);
    d.click(700.0, 200.0);
    d.press("F1");
    d.tell("and this");
    d.frames(60);
    assert_eq!(d.status()["paused_by_player"], true);
    d.press("Escape");
    assert_eq!(d.status()["paused_by_player"], false);
    let e = d.call("playtest_note", json!({"kind": "idea", "text": "x"})).unwrap_err();
    assert!(e.contains("feeling"), "{e}");
    assert!(d.call("playtest_undo", json!({"id": 9})).unwrap_err().contains("There are: 1"));
    let r = d.call("playtest_report", json!({"session": "last"})).unwrap();
    assert!(r.contains("The start is calm."), "{r}");
    assert!(d.call("playtest_report", json!({})).unwrap().contains("\"now\""));
    d.finish();
}

/// Pictures of every part of the overlay over a dark game, for people to look at:
/// `MOTE_SHOTS=folder cargo test -p mote-agent --test playtest pictures -- --ignored`
#[test]
#[ignore]
fn pictures() {
    let dark = |dir: &Path| {
        std::fs::remove_file(dir.join("Player.cs")).unwrap();
        for (f, from, to) in [("main.scene", "    script = \"Player\"\n", ""), ("main.scene", "#8fcf8a", "#1c2430"), ("main.scene", "#5b8c3e", "#252b3d"), ("mote.toml", "#bfe3f7", "#07090f"), ("hud.css", "#20405a", "#7f8dc0")] {
            let t = std::fs::read_to_string(dir.join(f)).unwrap();
            std::fs::write(dir.join(f), t.replace(from, to)).unwrap();
        }
    };
    for (n, size) in [("720", (1280, 720)), ("1080", (1920, 1080)), ("small", (640, 400)), ("wide", (2560, 1080))] {
        let mut d = Desk::new(&format!("pictures-{n}"), size, dark, PlaytestOptions { claude: false, ..Default::default() });
        d.frames(3);
        d.shot(&format!("{n}-help"));
        d.press("F2");
        d.press("F2");
        d.shot(&format!("{n}-note"));
        d.press("Escape");
        d.tell("The jump feels a bit weak, and the hill in the back is hard to see. Can you make both better?");
        d.frames(60);
        let _ = d.call("playtest_wait", json!({}));
        d.call("set", json!({"changes": {"HighPlatform.position": [980, 560], "Hills.color": "#33415a"}})).unwrap();
        d.call("playtest_say", json!({"text": "The platform sits lower, and the hill is lighter now. Try the gap again.", "working": true})).unwrap();
        d.shot(&format!("{n}-toasts"));
        d.call("playtest_say", json!({"text": "Tell me if it is still too dark."})).unwrap();
        d.call("playtest_note", json!({"kind": "feeling", "text": "The jump feels weak."})).unwrap();
        d.call("playtest_wait", json!({})).unwrap();
        d.press("F3");
        d.click(300.0, 615.0);
        d.press("F1");
        for _ in 0..3 {
            d.frame(&[InputEvent::Text { text: "And this ground could be a little longer, so that ".into() }]);
        }
        d.shot(&format!("{n}-chat"));
        d.finish();
    }
}

/// A recorded test: what the player does, the game's values, the voice and pictures at moments that nobody
/// chose, on one clock; questions at the end; and a short page that an agent reads first.
#[test]
fn a_recorded_test_is_written_down_and_summed_up() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(dir).unwrap();
    // Two seconds of a tone stand in for the microphone.
    let samples: Vec<u8> = (0..32_000i32).flat_map(|i| (((i % 80) - 40) as i16 * 200).to_le_bytes()).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + samples.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data");
    wav.extend((samples.len() as u32).to_le_bytes());
    wav.extend(samples);
    std::fs::write(dir.join("said.wav"), wav).unwrap();
    std::env::set_var("MOTE_MICROPHONE", dir.join("said.wav"));

    let change = |dir: &Path| {
        std::fs::remove_file(dir.join("Player.cs")).unwrap();
        let t = std::fs::read_to_string(dir.join("main.scene")).unwrap().replace("    script = \"Player\"\n", "");
        std::fs::write(dir.join("main.scene"), t).unwrap();
        std::fs::write(dir.join("talk.md"), "A game about a gap.\nshow: Player.position\nask: Was the jump fair?\n").unwrap();
    };
    let mut d = Desk::new("recorded", (640, 360), change, PlaytestOptions { claude: false, quiet: true, record: true, pictures: 0.6, ..Default::default() });
    let start = Instant::now();
    let run = |d: &mut Desk, seconds: f64| {
        let until = start.elapsed().as_secs_f64() + seconds;
        while start.elapsed().as_secs_f64() < until {
            d.frame(&[]);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    d.frame(&[key("D", true)]);
    run(&mut d, 1.0);
    d.frame(&[key("D", false)]);
    d.press("Space");
    // The game has these keys until the player opens the chat.
    assert!(!d.with(|p, s| p.event(s, &key("F5", true))));
    d.click(30.0, 30.0);
    run(&mut d, 1.0);
    d.shot("recording");

    assert!(d.with(|p, s| p.closing(s)), "questions first");
    d.frames(3);
    assert!(d.s.held && !d.with(|p, _| p.left()));
    d.shot("questions");
    for part in ["Yes, ", "but late."] {
        d.frame(&[InputEvent::Text { text: part.into() }]);
    }
    d.press("Enter");
    d.press("Escape");
    assert!(d.with(|p, _| p.left()));
    std::env::remove_var("MOTE_MICROPHONE");
    let dir = d.finish().join("playtests/now");

    let actions = std::fs::read_to_string(dir.join("actions.jsonl")).unwrap();
    assert!(actions.contains("right (key:D)") && actions.contains("jump (key:Space)"), "{actions}");
    assert!(actions.contains("\"k\":\"state\"") && actions.contains("Player.position = "), "{actions}");
    assert!(actions.contains("\"k\":\"picture\"") && actions.contains("\"k\":\"mic\""), "{actions}");
    let pictures: Vec<_> = std::fs::read_dir(dir.join("shots")).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("at-")).collect();
    assert!(!pictures.is_empty());
    assert!(std::fs::metadata(dir.join("voice-1.wav")).unwrap().len() > 30_000);
    assert!(dir.join("replay.json").is_file());

    // What whisper would have written.
    std::fs::write(dir.join("voice-1.json"), r#"{"transcription":[{"offsets":{"from":500,"to":900},"text":" This gap is too wide."},{"offsets":{"from":900,"to":1000},"text":" [Music]"}]}"#).unwrap();
    let page = mote_agent::playtest::digest::write(&dir);
    for want in ["# Test of Gap", "Was the jump fair? Yes, but late.", "This gap is too wide.", "× right (key:D)", "Pictures at random moments", "Change nothing"] {
        assert!(page.contains(want), "{want}\n{page}");
    }
    assert!(!page.contains("[Music]"));
    assert!(page.len() < 6000, "{} is no short page", page.len());
    let window = mote_agent::playtest::digest::window(&dir, 0.0, 60.0);
    assert!(window.contains("said This gap is too wide.") && window.contains("do right (key:D) for "), "{window}");
    assert!(mote_agent::playtest::digest::at(&dir, 1.0).contains("rewind to="));
    println!("{page}\n---\n{window}");
}
