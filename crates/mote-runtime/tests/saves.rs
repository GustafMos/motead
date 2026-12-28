//! Saved games: the same game and a later version of it.

use mote_core::world::Level;
use mote_core::Value;
use mote_runtime::{Edit, FileStore, Game, Options, Storage};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// A ball on ground made of a mesh file.
const MESH: &str = "  [StaticBody3D] Ground\n    [CollisionShape3D] Shape\n      shape = \"mesh\"\n    [MeshInstance3D] Mesh\n      mesh = \"custom\"\n      custom = \"ground.json\"\n  [RigidBody3D] Ball\n    position = [0, 2, 0]\n    [CollisionShape3D] Shape\n      shape = \"sphere\"\n";

const FILES: &[(&str, &str)] = &[
    ("mote.toml", "name = \"T\"\nversion = \"1.0\"\n[input]\njump = [\"key:Space\"]\n[save]\nautosave = 1\nexclude = [\"menu.scene\"]\n"),
    ("menu.scene", "[Node] Menu\n"),
    ("main.scene", r##"[Node2D] Level
  [StaticBody2D] Floor
    position = [0, 100]
    [CollisionShape2D] Shape
      size = [2000, 20]
  [RigidBody2D] Box
    position = [0, 0]
    [CollisionShape2D] Shape
  [Node2D] Hero
    script = "Hero"
    strength = 3
    position = [5, 5]
  [coin.scene] CoinA
    position = [80, 60]
  [coin.scene] CoinB
    position = [90, 60]
  [UILayer] Hud
    document = "hud.html"
    data = {"score": 0}
"##),
    ("coin.scene", "[Node2D] Coin\n  scale = [1, 1]\n"),
    ("hud.html", "<div id=\"score\">{{score}}</div>"),
    ("Hero.cs", r#"using Mote;
using System.Collections.Generic;
public class Item { public string Name = ""; public int Count; public Item? Next; }
public partial class Hero : Node2D
{
    [Export] public int Strength = 1;
    [Export] public int Luck = 1;
    public int Gold;
    public List<Item> Bag = new();
    public Item? Worn;
    public string From = "";
    public override void _PhysicsProcess(double delta)
    {
        Position += new Vector2(1, 0);
        if (Input.IsActionJustPressed("jump"))
        {
            Gold += 10;
            Bag.Add(new Item { Name = "sword", Count = Gold });
            Worn = Bag[^1];
        }
    }
    public void Save() { Mote.Save.Write("slot1", "At the gate", new() { ["gold"] = Gold, ["at"] = Position }); }
    public bool Fallen;
    public void Fall() => Fallen = true;
    public bool Load() => Mote.Save.Load("slot1");
    public void Option() { UserData.Set("volume", 0.5); Input.Rebind("jump", "key:J"); }
    public string Slots() { var s = ""; foreach (var x in Mote.Save.List()) s += x.AsDictionary()["slot"] + ":" + x.AsDictionary()["title"] + " "; return s; }
    public void _SaveLoaded(string version) => From = version;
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
fn open(dir: &Path) -> Game {
    let store = Storage(Rc::new(FileStore::new(dir.join("saves"))));
    let g = Game::open(dir, Options { store, date: || 1000, ..Default::default() }).unwrap();
    assert_eq!(problems(&g), Vec::<String>::new());
    g
}
fn problems(g: &Game) -> Vec<String> {
    g.world.log.iter().filter(|l| l.level >= Level::Warning).map(|l| format!("{} {}", l.node, l.message)).collect()
}
fn get(g: &Game, path: &str, prop: &str) -> Value {
    let id = g.world.find(g.world.scene_root(), path).unwrap_or_else(|| panic!("no {path}"));
    g.world.get(id, prop).unwrap_or_else(|| g.world.host().unwrap().state(&g.world, id).get(prop).cloned().unwrap_or_else(|| panic!("no {prop}")))
}
fn has(g: &Game, path: &str) -> bool {
    g.world.find(g.world.scene_root(), path).is_some()
}
fn call(g: &mut Game, method: &str) -> serde_json::Value {
    let r = g.edit(Edit::Call { node: "Hero".into(), method: method.into(), args: vec![] }).unwrap();
    g.step(vec![]);
    r
}
fn jump(g: &mut Game) {
    for pressed in [true, false] {
        g.step(vec![mote_core::input::InputEvent::Key { key: "Space".into(), pressed }]);
    }
}
fn change(dir: &Path, f: &str, from: &str, to: &str) {
    let old = std::fs::read_to_string(dir.join(f)).unwrap();
    assert!(old.contains(from), "{f}: {from}");
    std::fs::write(dir.join(f), old.replace(from, to)).unwrap();
}
fn steps(g: &mut Game, n: usize) {
    (0..n).for_each(|_| g.step(vec![]));
}

#[test]
fn a_saved_game_goes_on_in_another_run_and_another_version() {
    let dir = project("saves");
    std::fs::write(dir.join("ground.json"), r#"{"positions": [[-9,0,-9],[-9,0,9],[9,0,9],[9,0,-9]], "indices": [0,1,2,0,2,3]}"#).unwrap();
    change(&dir, "main.scene", "  [Node2D] Hero\n", &format!("{MESH}  [Node2D] Hero\n"));
    let mut g = open(&dir);
    jump(&mut g);
    steps(&mut g, 20);
    g.edit(Edit::Free { node: "CoinA".into() }).unwrap();
    g.edit(Edit::Spawn { what: "coin.scene".into(), parent: ".".into(), name: "Found".into(), props: [("position".to_string(), json!([7, 7]))].into() }).unwrap();
    call(&mut g, "Option");
    call(&mut g, "Save");
    let (tick, state) = (g.world.tick, g.world.readable_state());
    // The saved game is the moment at the end of its tick, and goes on exactly the same.
    steps(&mut g, 30);
    let later = g.world.readable_state();
    // Fields that still had their first value when it was saved go back to it.
    g.edit(Edit::Call { node: "Hero".into(), method: "Fall".into(), args: vec![] }).unwrap();
    assert_eq!(call(&mut g, "Slots"), "slot1:At the gate ");
    assert_eq!(call(&mut g, "Load"), true);
    assert_eq!(g.world.tick, tick);
    let mut same = state.clone();
    same.get_mut("/root/Level/Hero").unwrap().insert("script.From".into(), json!("1.0"));
    let found = g.world.readable_state();
    assert_eq!(mote_core::snapshot::diff(&same, &found), json!({"added": [], "removed": [], "changed": {}}));
    steps(&mut g, 30);
    assert_eq!(get(&g, "Box", "position").to_json(), later["/root/Level/Box"]["position"]);
    assert_eq!(get(&g, "Ball", "position").to_json(), later["/root/Level/Ball"]["position"]);
    assert!(later["/root/Level/Ball"]["position"][1].as_f64().unwrap() > 0.4);
    assert_eq!(get(&g, "Hero", "position").to_json(), later["/root/Level/Hero"]["position"]);

    // A session that began from a saved game can be kept and repeated.
    let r = g.export_replay().unwrap();
    let r = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(open(&dir).verify_replay(&r).unwrap(), Ok(()));
    let old = g.take_abandoned();
    assert_eq!(old.len(), 1);
    assert_eq!(open(&dir).verify_replay(&old[0].replay).unwrap(), Ok(()));

    g.close();
    assert_eq!(problems(&g), Vec::<String>::new());
    drop(g);

    // Version 2: other values, nodes, fields and a moved field order.
    change(&dir, "mote.toml", "version = \"1.0\"", "version = \"2.0\"");
    change(&dir, "coin.scene", "scale = [1, 1]", "scale = [2, 2]\n  [Node2D] Glow");
    change(&dir, "main.scene", "    strength = 3\n    position = [5, 5]", "    strength = 4\n    luck = 9\n    position = [50, 50]\n  [Node2D] Shop\n    position = [1, 2]");
    change(&dir, "main.scene", "  [coin.scene] CoinB\n    position = [90, 60]\n", "");
    change(&dir, "Hero.cs", "    public int Gold;", "    public float Mana = 12;\n    public string Rank = \"none\";\n    public int Gold;");
    change(&dir, "Hero.cs", "public string Name = \"\"; public int Count;", "public int Count; public int Level = 1; public string Name = \"\";");
    let mut g = open(&dir);
    // Options are there without loading anything.
    assert_eq!(g.world.user.data["volume"], Value::Float(0.5));
    assert_eq!(g.world.input.bindings["jump"], ["key:J"]);
    assert!(g.world.user.saves.contains_key("auto"));
    steps(&mut g, 3);
    let report = g.load("slot1").unwrap();
    assert_eq!(g.world.tick, tick);
    assert_eq!(get(&g, "Hero", "position").to_json(), state["/root/Level/Hero"]["position"], "moved by the game, so the new start does not apply");
    assert_eq!(get(&g, "Hero", "strength"), Value::Int(4), "{report:?}");
    assert_eq!(get(&g, "Hero", "luck"), Value::Int(9));
    assert_eq!(get(&g, "Hero", "Gold"), Value::Int(10));
    assert_eq!(get(&g, "Hero", "Mana"), Value::Float(12.0));
    assert_eq!(get(&g, "Hero", "From"), Value::from("1.0"));
    let bag = get(&g, "Hero", "Bag").to_json();
    assert_eq!((&bag[0]["Name"], &bag[0]["Count"], &bag[0]["Level"]), (&json!("sword"), &json!(10), &json!(1)), "{bag}");
    assert!(has(&g, "Shop") && !has(&g, "CoinA") && !has(&g, "CoinB"));
    assert!(has(&g, "Found/Glow"));
    assert_eq!(get(&g, "Found", "scale").to_json(), json!([2, 2]));
    assert_eq!(get(&g, "Found", "position").to_json(), json!([7, 7]));
    steps(&mut g, 30);
    assert_eq!(get(&g, "Hero", "position").as_vec2().x, state["/root/Level/Hero"]["position"][0].as_f64().unwrap() as f32 + 30.0);
    assert_eq!(problems(&g), Vec::<String>::new());
}

#[test]
fn autosave_damage_and_bad_names() {
    let dir = project("saves_auto");
    let mut g = open(&dir);
    steps(&mut g, 59);
    assert!(g.world.user.saves.is_empty());
    steps(&mut g, 1);
    assert_eq!(g.world.user.saves["auto"].seconds, 1.0);
    steps(&mut g, 60);
    g.close();
    let file = dir.join("saves/auto.save");
    let whole = std::fs::read(&file).unwrap();
    println!("a small saved game has {} bytes", whole.len());
    // Every kind of damage is noticed, and the one before is used.
    let mut bad = whole.clone();
    *bad.last_mut().unwrap() ^= 1;
    std::fs::write(&file, &bad).unwrap();
    g.load("auto").unwrap();
    assert!((60..=120).contains(&g.world.tick), "{}", g.world.tick);
    g.step(vec![]);
    assert!(problems(&g).iter().any(|p| p.contains("damaged")), "{:?}", problems(&g));

    std::fs::remove_file(dir.join("saves/auto.save.bak")).unwrap();
    let before = g.world.state_hash();
    assert!(g.load("auto").unwrap_err().contains("damaged"));
    for cut in [0, 7, 12, 40, whole.len() / 2] {
        assert!(g.world.load_save(&whole[..cut]).is_err());
    }
    assert_eq!(g.world.state_hash(), before);
    assert!(g.save_as("../../evil", String::new(), Default::default()).is_err());

    // A menu is not worth saving, and trying things leaves no files.
    g.edit(Edit::Global { func: "tree.change_scene".into(), args: vec!["menu.scene".into()] }).unwrap();
    steps(&mut g, 1);
    g.delete_save("auto").unwrap();
    steps(&mut g, 130);
    assert!(!g.world.user.saves.contains_key("auto"));
    g.apart(|g| g.save_as("try", String::new(), Default::default()).unwrap());
    g.close();
    assert!(!dir.join("saves/try.save").exists() && !file.exists());
}

#[test]
fn the_game_hears_that_it_was_not_saved() {
    let dir = project("saves_problem");
    // A file where the folder should be, as good as a full disk.
    std::fs::write(dir.join("saves"), "").unwrap();
    let store = Storage(Rc::new(FileStore::new(dir.join("saves"))));
    let mut g = Game::open(&dir, Options { store, date: || 1000, ..Default::default() }).unwrap();
    let mut ask = |g: &mut Game, func: &str| g.edit(Edit::Global { func: func.into(), args: vec![] }).unwrap();
    ask(&mut g, "save.write");
    for _ in 0..200 {
        g.step(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
        if !g.world.save_problem.is_empty() {
            break;
        }
    }
    assert!(ask(&mut g, "save.problem").to_string().contains("was not saved"), "{}", g.world.save_problem);
    std::fs::remove_file(dir.join("saves")).unwrap();
    ask(&mut g, "save.write");
    g.close();
    assert_eq!(g.world.save_problem, "");
}

/// `saves/first.save` was written when the format was made. When this fails, players lose their
/// games: raise `FORMAT` or `Module::format`, and keep reading what is there.
#[test]
fn a_file_from_the_first_version_still_loads() {
    let dir = project("saves_old");
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saves/first.save");
    let mut g = open(&dir);
    if std::env::var_os("MOTE_WRITE_FIRST_SAVE").is_some() {
        jump(&mut g);
        steps(&mut g, 18);
        g.save_as("first", "First".into(), Default::default()).unwrap();
        g.close();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::copy(dir.join("saves/first.save"), &file).unwrap();
        g = open(&dir);
    } else {
        std::fs::copy(&file, dir.join("saves/first.save")).unwrap_or_else(|_| {
            std::fs::create_dir_all(dir.join("saves")).unwrap();
            std::fs::copy(&file, dir.join("saves/first.save")).unwrap()
        });
    }
    assert_eq!(g.load("first").unwrap(), Vec::<String>::new());
    assert_eq!((g.world.tick, get(&g, "Hero", "Gold")), (20, Value::Int(10)));
    // Falling: 980 px/s² for 20 ticks.
    let speed = get(&g, "Box", "linear_velocity").as_vec2().y;
    assert!((speed - 326.7).abs() < 1.0, "{speed}");
    steps(&mut g, 60);
    let y = get(&g, "Box", "position").as_vec2().y;
    assert!((70.0..80.0).contains(&y), "lies on the floor: {y}");
    assert_eq!(problems(&g), Vec::<String>::new());
}
