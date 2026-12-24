use mote_core::input::InputEvent;
use mote_core::world::Level;
use mote_core::Value;
use mote_runtime::{build_pack, Edit, Game, Options};
use serde_json::json;
use std::path::{Path, PathBuf};

const FILES: &[(&str, &str)] = &[
    ("mote.toml", "name = \"T\"\n[input]\nright = [\"key:D\"]\njump = [\"key:Space\"]\n"),
    ("main.scene", r##"[Node2D] Level
  [StaticBody2D] Floor
    position = [0, 100]
    [CollisionShape2D] Shape
      size = [2000, 20]
  [CharacterBody2D] Player
    script = "Player"
    speed = 150
    [CollisionShape2D] Shape
      size = [20, 40]
  [coin.scene] Coin
    position = [80, 60]
    Dot.color = "#ff0"
  [RigidBody2D] Box
    position = [200, 0]
    [CollisionShape2D] Shape
  [UILayer] Hud
    document = "hud.html"
    data = {"score": 0}
"##),
    ("coin.scene", "[Area2D] Coin\n  on body_entered -> /root/Level/Player.Collect\n  on body_entered -> .queue_free\n  [CollisionShape2D] Shape\n    shape = \"circle\"\n  [DrawShape2D] Dot\n    color = \"#fff\"\n    shape = \"circle\"\n"),
    ("hud.html", "<link rel=\"stylesheet\" href=\"hud.css\"><div id=\"score\">{{score}}</div>"),
    ("hud.css", "#score { color: red; font-size: 20px }"),
    ("Player.cs", r#"using Mote;
public partial class Player : CharacterBody2D
{
    [Export] public float Speed = 100;
    public int Score;
    float _jumpPower = 400;
    public override void _PhysicsProcess(double delta)
    {
        var v = Velocity;
        v.X = Input.GetActionStrength("right") * Speed;
        v.Y += 980 * (float)delta;
        if (IsOnFloor() && Input.IsActionJustPressed("jump")) v.Y = -_jumpPower;
        Velocity = v;
        MoveAndSlide();
    }
    public void Collect(Node2D body) { Score += 1; GetNode<UILayer>("../Hud").SetData("score", Score); }
}
"#),
];

fn project(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (f, t) in FILES {
        std::fs::write(dir.join(f), t).unwrap();
    }
    dir
}
fn errors(g: &Game) -> Vec<String> {
    g.world.log.iter().filter(|l| l.level >= Level::Warning).map(|l| format!("{} {}", l.node, l.message)).collect()
}
fn get(g: &Game, path: &str, prop: &str) -> Value {
    let id = g.world.find(g.world.scene_root(), path).unwrap_or_else(|| panic!("no {path}"));
    g.world.get(id, prop).unwrap_or_else(|| g.world.host().unwrap().state(&g.world, id).get(prop).cloned().unwrap_or_else(|| panic!("no {prop}")))
}
fn key(k: &str, pressed: bool) -> InputEvent {
    InputEvent::Key { key: k.into(), pressed }
}
fn run(g: &mut Game, n: u64) {
    for _ in 0..n {
        let t = g.world.tick;
        let e = match t {
            20 => vec![key("D", true)],
            50 => vec![key("Space", true)],
            60 => vec![key("Space", false)],
            _ => vec![],
        };
        g.step(e);
    }
}
fn write(dir: &Path, f: &str, from: &str, to: &str) {
    let old = std::fs::read_to_string(dir.join(f)).unwrap();
    assert!(old.contains(from), "{f}: {from}");
    std::fs::write(dir.join(f), old.replace(from, to)).unwrap();
}

/// Scripts know Steam from their first line on; a recording has that too, and brings it to a computer without Steam.
#[test]
fn steam_is_known_at_the_start_and_in_recordings() {
    if mote_script::project::dotnet_root().is_none() {
        return eprintln!("skipped: .NET is not installed");
    }
    let dir = project("steam");
    write(&dir, "Player.cs", "float _jumpPower", "public string Who = \"\";\n    public override void _Ready() { Who = Steam.UserName(); Steam.Unlock(\"A\"); }\n    float _jumpPower");
    let options = Options::default();
    *options.steam.borrow_mut() = [("name".to_string(), json!("Ada")), ("achievements".to_string(), json!({"A": false}))].into();
    let mut g = Game::open(&dir, options).unwrap();
    assert_eq!(get(&g, "Player", "Who").as_str(), "Ada");
    assert_eq!(g.steam(|s| s.take_orders()).len(), 1, "for Steam");
    g.step(vec![InputEvent::Service { name: "steam".into(), data: json!({"facts": {"name": "Bo"}}) }]);
    run(&mut g, 60);
    let replay = g.export_replay().unwrap();
    let mut other = Game::open(&dir, Options::default()).unwrap();
    assert_eq!(get(&other, "Player", "Who").as_str(), "");
    assert_eq!(other.verify_replay(&replay).unwrap(), Ok(()));
    assert_eq!((get(&other, "Player", "Who").as_str(), other.steam(|s| s.facts()["name"].clone())), ("Ada", json!("Bo")));
    // Going back repeats no order.
    g.seek(10).unwrap();
    g.seek(50).unwrap();
    assert!(g.steam(|s| s.take_orders()).is_empty());
}

#[test]
fn play_record_rewind_replay_and_reload() {
    if mote_script::project::dotnet_root().is_none() {
        return eprintln!("skipped: .NET is not installed");
    }
    let dir = project("full");
    let mut g = Game::open(&dir, Options::default()).unwrap();
    assert_eq!(errors(&g), Vec::<String>::new());

    // Play: run right, jump, collect the coin.
    run(&mut g, 100);
    g.edit(Edit::Set { node: "Player".into(), prop: "speed".into(), value: json!(300) }).unwrap();
    run(&mut g, 100);
    assert_eq!(get(&g, "Player", "Score"), Value::Int(1));
    assert!(g.world.find(g.world.scene_root(), "Coin").is_none());
    let (hash, x) = (g.world.state_hash(), get(&g, "Player", "position"));

    // Rewind and come back, twice; then compare a saved replay in a new game.
    for t in [30, 101, 0] {
        g.seek(t).unwrap();
        assert_eq!(g.world.tick, t);
        g.seek(200).unwrap();
        assert_eq!(g.world.state_hash(), hash, "after visiting tick {t}");
    }
    assert!(g.seek(201).is_err());
    let replay = g.export_replay().unwrap();
    assert_eq!(g.world.state_hash(), hash);
    let replay = serde_json::from_str(&serde_json::to_string(&replay).unwrap()).unwrap();
    let mut other = Game::open(&dir, Options::default()).unwrap();
    assert_eq!(other.verify_replay(&replay).unwrap(), Ok(()));
    assert_eq!(get(&other, "Player", "position"), x);

    // Scene change on disk: only what changed is touched, overrides of the outer scene win.
    g.seek(30).unwrap();
    assert!(g.poll_changes(None).is_empty());
    let at = get(&g, "Player", "position");
    write(&dir, "coin.scene", "\"#fff\"", "\"#0f0\"\n    outline_width = 2");
    write(&dir, "main.scene", "  [RigidBody2D] Box\n    position = [200, 0]\n    [CollisionShape2D] Shape\n", "  [Marker2D] New\n    [Node2D] Inner\n      position = [1, 2]\n");
    write(&dir, "hud.css", "red", "blue");
    let c = g.poll_changes(None);
    assert_eq!(c.iter().map(|c| c.file.as_str()).collect::<Vec<_>>(), ["hud.css", "coin.scene", "main.scene"]);
    assert_eq!(get(&g, "Coin/Dot", "color").to_json(), json!("#ffff00"));
    assert_eq!(get(&g, "Coin/Dot", "outline_width"), Value::Float(2.0));
    assert_eq!(get(&g, "New/Inner", "position").to_json(), json!([1, 2]));
    assert!(g.world.find(g.world.scene_root(), "Box").is_none());
    assert_eq!(get(&g, "Player", "position"), at);

    // Script change: a mistake keeps the old code, a fix takes effect with fields kept.
    let wait = |g: &mut Game| loop {
        let c = g.poll_changes(None);
        if let Some(c) = c.into_iter().find(|c| c.file == "(scripts)") {
            return c;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    };
    write(&dir, "Player.cs", "Score += 1", "Score += oops");
    let c = wait(&mut g);
    assert!(c.effects.iter().any(|e| e.contains("Player.cs:16") && e.contains("oops")), "{:?}", c.effects);
    assert_eq!(g.script_state().state, "failed");
    write(&dir, "Player.cs", "Score += oops", "Score += 10");
    write(&dir, "Player.cs", "_jumpPower = 400", "_jumpPower = 500");
    wait(&mut g);
    assert_eq!(get(&g, "Player", "_jumpPower"), Value::Float(500.0));
    let had = get(&g, "Player", "Score").as_i64();
    g.seek(30).unwrap();
    run(&mut g, 170);
    assert_eq!(get(&g, "Player", "Score"), Value::Int(10), "the new code runs on the old moment (had {had})");

    // Writing a tuned value back into the file.
    let id = g.world.find(g.world.scene_root(), "Player").unwrap();
    assert_eq!(g.save_prop(id, "speed", Some(&json!(275))).unwrap(), "main.scene:8");
    let id = g.world.find(g.world.scene_root(), "Hud").unwrap();
    assert!(g.save_prop(id, "layer", Some(&json!(3))).is_ok());
    assert!(std::fs::read_to_string(dir.join("main.scene")).unwrap().contains("    speed = 275\n"));
    assert!(g.poll_changes(None).is_empty(), "own edits are not applied twice");
    g.restart().unwrap();
    assert_eq!(get(&g, "Player", "speed").as_f64(), 275.0);
    assert_eq!(g.world.tick, 0);
}

#[test]
fn packs_run_without_files_and_refuse_damage() {
    let files: Vec<(&str, &[u8])> = FILES.iter().filter(|f| !f.0.ends_with(".cs")).map(|(n, t)| (*n, t.as_bytes())).collect();
    let pack = build_pack(files);
    let mut g = Game::from_pack(pack.clone().into(), None, Options::default()).unwrap();
    g.step(vec![]);
    assert!(g.world.find(g.world.scene_root(), "Box").is_some());
    for cut in [0, 5, 11, 40, pack.len() - 1] {
        assert!(Game::from_pack(pack[..cut].into(), None, Options::default()).is_err());
    }
}

/// A clock on which every reading takes 20 ms, and so does every snapshot.
fn slow_clock() -> f64 {
    thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) });
    NOW.replace(NOW.get() + 20.0)
}

#[test]
fn costly_snapshots_are_made_less_often() {
    let files: Vec<(&str, &[u8])> = FILES.iter().filter(|f| !f.0.ends_with(".cs")).map(|(n, t)| (*n, t.as_bytes())).collect();
    let pack = build_pack(files);
    let play = |snapshot_share| {
        let mut g = Game::from_pack(pack.clone().into(), None, Options { snapshot_share, clock: slow_clock, ..Default::default() }).unwrap();
        (0..1200).for_each(|_| g.step(vec![]));
        let made = g.perf.snapshot.len();
        g.seek(700).unwrap();
        assert_eq!(g.world.tick, 700);
        made
    };
    assert_eq!(play(0.0), 20);
    // 20 ms may come once in 4 seconds, or 240 ticks; the start does not count.
    assert_eq!(play(0.005), 5);
}

/// Files that change during a session belong to its recording: going back restores the old
/// rules, a retry uses the new ones, and the recording replays exactly after both.
#[test]
fn recordings_contain_file_changes() {
    if mote_script::project::dotnet_root().is_none() {
        return eprintln!("skipped: .NET is not installed");
    }
    let dir = project("files");
    let mut g = Game::open(&dir, Options::default()).unwrap();
    run(&mut g, 70);
    let mark = g.course();
    let at_mark = g.world.state_hash();
    run(&mut g, 30);
    // A tuned scene, saved and applied by a tool, then a changed scene, style and script.
    let id = g.world.find(g.world.scene_root(), "Player").unwrap();
    g.save_prop(id, "speed", Some(&json!(200))).unwrap();
    run(&mut g, 7);
    write(&dir, "main.scene", "position = [200, 0]", "position = [240, 0]");
    write(&dir, "hud.css", "red", "blue");
    assert_eq!(g.poll_changes(None).len(), 2);
    run(&mut g, 5);
    write(&dir, "Player.cs", "_jumpPower = 400", "_jumpPower = 460");
    g.poll_changes(None);
    while g.is_building() {
        run(&mut g, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        g.poll_changes(None);
    }
    assert_eq!(get(&g, "Player", "_jumpPower"), Value::Float(460.0));
    run(&mut g, 70);
    let first = g.recording();

    // Back at the mark the past is exact, and from there on the new files count.
    g.resume(&mark).unwrap();
    assert_eq!(g.world.tick, 70);
    assert_eq!(get(&g, "Player", "_jumpPower"), Value::Float(460.0), "the fix is there");
    assert_eq!(get(&g, "Box", "position").to_json()[0], json!(240));
    run(&mut g, 80);
    let second = g.recording();
    let left = g.take_abandoned();
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].from, left[0].replay.ticks), (70, first.ticks));
    assert_eq!(left[0].replay.edits, first.edits);

    // After a restart the old moment can still be reached.
    g.restart().unwrap();
    run(&mut g, 10);
    g.resume(&mark).unwrap();
    assert_eq!(get(&g, "Player", "_jumpPower"), Value::Float(460.0));
    run(&mut g, 80);
    let third = g.recording();
    assert_eq!(third.hashes.get(&150), None);
    assert_eq!(third.hashes[&120], second.hashes[&120]);

    // Later the project has moved on; all recordings still play as they were.
    std::fs::write(dir.join("Player.cs"), FILES.iter().find(|f| f.0 == "Player.cs").unwrap().1.replace("980", "100")).unwrap();
    std::fs::remove_file(dir.join("coin.scene")).unwrap();
    for (i, r) in [first, second, third].into_iter().enumerate() {
        let r = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        let mut h = Game::open(&dir, Options::default()).unwrap();
        assert_eq!(h.verify_replay(&r).unwrap(), Ok(()), "recording {i}");
        assert!(h.replaying() && h.poll_changes(None).is_empty());
        h.seek(70).unwrap();
        if i == 0 {
            assert_eq!(h.world.state_hash(), at_mark);
        }
        h.restart().unwrap();
        assert!(!h.replaying());
    }
}

/// Letters are drawn for the new size at once, not one picture later.
#[cfg(feature = "view")]
#[test]
fn the_first_picture_of_a_new_size_is_sharp() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sizes");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (f, t) in [("mote.toml", ""), ("main.scene", "[UILayer] Hud\n  document = \"hud.html\"\n"), ("hud.html", "<h1>Some text</h1>")] {
        std::fs::write(dir.join(f), t).unwrap();
    }
    let mut g = Game::open(&dir, Options::default()).unwrap();
    let mut r = mote_render::Renderer::new_headless(720, 405).unwrap();
    let mut picture = |w, h| {
        r.resize(w, h);
        g.draw(&mut r, &Default::default(), |_| vec![]).unwrap();
        r.capture().unwrap()
    };
    let small = picture(720, 405);
    let first = picture(1280, 720);
    assert!(first == picture(1280, 720));
    assert!(small == picture(720, 405));
}
