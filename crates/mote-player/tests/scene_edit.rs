//! Somebody edits a scene by hand while its game runs: the real player without its window.
#![cfg(feature = "tools")]

use mote_agent::Session;
use mote_core::glam::Vec3;
use mote_core::input::InputEvent;
use mote_core::Value;
use mote_player::play::Play;
use mote_render::Renderer;
use mote_runtime::{Game, Options};
use std::path::{Path, PathBuf};

const FILES: &[(&str, &str)] = &[
    ("mote.toml", "name = \"Yard\"\n[window]\nwidth = 1280\nheight = 720\n"),
    ("main.scene", r##"# A yard
[Node3D] Yard
  [Camera3D] Eye
    position = [0, 14, 16]
    rotation_degrees = [-42, 0, 0]
    fov = 50
  [DirectionalLight3D] Sun
    rotation_degrees = [-55, 30, 0]
    shadow_enabled = true
  [StaticBody3D] Ground
    position = [0, -0.5, 0]
    [CollisionShape3D] Shape
      size = [60, 1, 60]
    [MeshInstance3D] Look
      size = [60, 1, 60]
      material = {"albedo": "#6f8a5a"}
  [MeshInstance3D] Crate
    position = [0, 0.5, 0]
    material = {"albedo": "#b98a4e"}
  [hut.scene] Hut
    position = [-5, 0, -2]
  [MultiMeshInstance3D] Posts
    mesh = "cylinder"
    size = [0.4, 1.6, 0.4]
    instances = [[4, 0.8, 2, 0, 1], [6, 0.8, 2, 0, 1], [8, 0.8, 2, 0, 1]]
    material = {"albedo": "#8899aa"}
  [placed.scene] Placed
"##),
    ("hut.scene", "[Node3D] Hut\n  [MeshInstance3D] Walls\n    position = [0, 1, 0]\n    size = [3, 2, 3]\n    material = {\"albedo\": \"#d8c8a8\"}\n  [MeshInstance3D] Roof\n    position = [0, 2.5, 0]\n    mesh = \"prism\"\n    size = [3.4, 1, 3.4]\n    material = {\"albedo\": \"#a04a35\"}\n"),
    ("placed.scene", "[Node3D] Placed\n  script = \"Placed\"\n"),
    ("shelf.json", r##"{"into": "Placed", "things": [{"group": "Yard", "name": "barrel", "what": "MeshInstance3D", "props": {"mesh": "cylinder", "size": [0.8, 1.2, 0.8], "position": [0, 0.6, 0], "material": {"albedo": "#3f6f8f"}}}, {"group": "Yard", "files": "hut*.scene"}]}"##),
    ("village.tiles", r#"{"cell": [3, 3, 3], "border": "grass", "tiles": {
        "meadow": {"sides": ["grass", "grass", "grass", "grass"], "weight": 1},
        "street": {"sides": ["road", "grass", "road", "grass"], "scene": "street.scene", "weight": 3},
        "bend": {"sides": ["road", "road", "grass", "grass"], "scene": "bend.scene", "weight": 1},
        "crossing": {"sides": ["road", "road", "road", "road"], "scene": "crossing.scene", "weight": 0.3},
        "house": {"sides": ["road", "grass", "grass", "grass"], "scene": "house.scene", "weight": 2}}}"#),
    ("street.scene", "[Node3D] Street\n  [MeshInstance3D] Way\n    position = [0, 0.03, 0]\n    size = [1.2, 0.06, 3]\n"),
    ("bend.scene", "[Node3D] Bend\n  [MeshInstance3D] A\n    position = [0, 0.03, -0.45]\n    size = [1.2, 0.06, 2.1]\n  [MeshInstance3D] B\n    position = [1.05, 0.03, 0]\n    size = [0.9, 0.06, 1.2]\n"),
    ("crossing.scene", "[Node3D] Crossing\n  [MeshInstance3D] A\n    position = [0, 0.03, 0]\n    size = [1.2, 0.06, 3]\n  [MeshInstance3D] B\n    position = [0, 0.03, 0]\n    size = [3, 0.06, 1.2]\n"),
    ("house.scene", "[Node3D] House\n  [MeshInstance3D] Way\n    position = [0, 0.03, -1.1]\n    size = [1.2, 0.06, 0.8]\n  [MeshInstance3D] Walls\n    position = [0, 0.8, 0.3]\n    size = [2, 1.6, 2]\n    material = {\"albedo\": \"#d8c8a8\"}\n  [MeshInstance3D] Roof\n    position = [0, 2, 0.3]\n    mesh = \"prism\"\n    size = [2.3, 0.8, 2.3]\n    material = {\"albedo\": \"#a04a35\"}\n"),
    // Makes a row of rocks; one that was taken is left out.
    ("Placed.cs", r#"using Mote;
using System.Collections.Generic;
using System.Linq;
public partial class Placed : Node3D
{
    List<int> _gone = new();
    [Export] public List<int> Gone { get => _gone; set { _gone = value; Make(); } }
    public int Ticks;
    public override void _Ready() => Make();
    public override void _Process(double delta) => Ticks++;
    void Make()
    {
        if (!IsInsideTree()) return;
        var rocks = GetNodeOrNull<MultiMeshInstance3D>("Rocks");
        if (rocks == null) AddChild(rocks = new MultiMeshInstance3D { Name = "Rocks", Mesh = MeshInstance3D.MeshEnum.Sphere });
        rocks.Instances = Rocks().Select(i => (Variant)new Variant[] { At(i).X, 0.3f, At(i).Z, 0, 1 }).ToList();
    }
    static Vector3 At(int i) => new(-2 + i * 3, 0, 6);
    IEnumerable<int> Rocks() => Enumerable.Range(0, 3).Where(i => !_gone.Contains(i));
    public Dictionary<string, Variant> EditTake(Node node, int copy, Vector3 at)
    {
        if (copy < 0) return new();
        int rock = Rocks().ElementAt(copy);
        var gone = _gone.Append(rock).Select(i => (Variant)i).ToList();
        return new()
        {
            ["name"] = "Rock", ["what"] = "MeshInstance3D", ["into"] = "Placed",
            ["props"] = new Dictionary<string, Variant> { ["mesh"] = "sphere", ["position"] = At(rock) + new Vector3(0, 0.3f, 0) },
            ["also"] = new List<Variant> { new Dictionary<string, Variant> { ["node"] = "Placed", ["prop"] = "Gone", ["value"] = Variant.FromList(gone) } },
        };
    }
}
"#),
];

struct Desk {
    dir: PathBuf,
    p: Play,
}

impl Desk {
    fn new(name: &str) -> Desk {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (f, t) in FILES {
            std::fs::write(dir.join(f), t).unwrap();
        }
        let mut s = Session::new(Game::open(&dir, Options::default()).unwrap());
        s.renderer = Some(Renderer::new_headless(1280, 720).unwrap());
        s.live = true;
        let mut d = Desk { dir, p: Play::new(s, None) };
        d.frame();
        d
    }
    fn frame(&mut self) {
        self.p.frame(1.0 / 60.0, true).unwrap();
    }
    fn key(&mut self, k: &str) {
        for pressed in [true, false] {
            self.p.input(InputEvent::Key { key: k.into(), pressed });
        }
        self.frame();
    }
    fn chord(&mut self, k: &str) {
        self.p.input(InputEvent::Key { key: "ControlLeft".into(), pressed: true });
        self.key(k);
        self.p.input(InputEvent::Key { key: "ControlLeft".into(), pressed: false });
    }
    fn button(&mut self, pressed: bool) {
        self.p.input(InputEvent::MouseButton { button: "left".into(), pressed });
        self.frame();
    }
    fn to(&mut self, at: Vec3) -> (f64, f64) {
        let p = self.p.session.renderer.as_ref().unwrap().project(at).unwrap();
        self.p.mouse_at(p.x as f64, p.y as f64);
        self.frame();
        (p.x as f64, p.y as f64)
    }
    fn click(&mut self, at: Vec3) {
        self.to(at);
        self.button(true);
        self.button(false);
    }
    fn drag(&mut self, from: Vec3, to: Vec3) {
        self.to(from);
        self.button(true);
        self.to(from.lerp(to, 0.5));
        self.to(to);
        self.button(false);
    }
    /// Click a button of the page by its id.
    fn page(&mut self, id: &str) {
        self.p.session.editor.as_mut().unwrap().press_button(id);
        self.frame();
        self.frame();
    }
    fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join(f)).unwrap()
    }
    fn get(&self, node: &str, prop: &str) -> Value {
        let w = &self.p.session.game.world;
        w.get(w.find(w.scene_root(), node).unwrap_or_else(|| panic!("no {node}")), prop).unwrap()
    }
    fn at(&self, node: &str) -> Vec3 {
        self.get(node, "global_position").as_vec3()
    }
    fn has(&self, node: &str) -> bool {
        let w = &self.p.session.game.world;
        w.find(w.scene_root(), node).is_some()
    }
    fn shot(&mut self, name: &str) {
        let Some(d) = std::env::var_os("MOTE_SHOTS") else { return };
        (0..3).for_each(|_| self.frame());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(Path::new(&d).join(format!("{name}.png")), mote_render::encode_png(&self.p.session.renderer.as_ref().unwrap().capture().unwrap()).unwrap()).unwrap();
    }
    fn no_errors(&self) {
        let l: Vec<_> = self.p.session.game.world.log.iter().filter(|l| l.level >= mote_core::world::Level::Warning).map(|l| format!("{}: {}", l.source, l.message)).collect();
        assert!(l.is_empty(), "{l:#?}");
    }
}

fn near(a: Vec3, b: Vec3, by: f32) {
    assert!(a.distance(b) < by, "{a} is not near {b}");
}

#[test]
fn what_a_scene_file_names_is_moved_copied_removed_and_undone() {
    let mut d = Desk::new("edit-named");
    d.key("F6");
    assert!(d.p.session.held, "the game stands still");
    let first = d.read("main.scene");

    // The ground stays where it is.
    d.drag(Vec3::new(-9.0, 0.0, 5.0), Vec3::new(-7.0, 0.0, 5.0));
    assert_eq!(d.read("main.scene"), first);

    // Select, then drag along the ground.
    d.click(Vec3::new(0.0, 1.0, 0.0));
    d.shot("selected");
    d.drag(Vec3::new(0.3, 1.0, 0.4), Vec3::new(3.3, 1.0, -2.6));
    near(d.at("Crate"), Vec3::new(3.0, 0.5, -3.0), 0.5);
    let moved = d.read("main.scene");
    assert!(moved.starts_with("# A yard") && moved.contains("[MeshInstance3D] Crate\n    position = [") && moved != first, "{moved}");

    d.chord("Z");
    assert_eq!(d.read("main.scene"), first);
    near(d.at("Crate"), Vec3::new(0.0, 0.5, 0.0), 1e-3);
    d.chord("Y");
    assert_eq!(d.read("main.scene"), moved);

    // Part of an instanced scene: the whole hut first, its roof with another click.
    let roof = Vec3::new(-5.8, 2.4, -0.4);
    d.click(roof);
    d.drag(roof, roof + Vec3::X);
    assert!((d.at("Hut").x + 5.0).abs() > 0.5 && d.get("Hut/Roof", "position").as_vec3().x == 0.0);
    assert_eq!(d.read("hut.scene"), FILES[2].1);
    d.key("R");
    assert!(d.read("main.scene").contains("rotation_degrees = [0, 15, 0]"));
    d.chord("D");
    assert!(d.has("Hut2/Roof"));
    d.key("Delete");
    assert!(!d.has("Hut2"));

    // One of many copies in a file.
    d.click(Vec3::new(6.0, 1.0, 2.2));
    d.key("Delete");
    assert!(d.read("main.scene").contains("instances = [[4, 0.8, 2, 0, 1], [8, 0.8, 2, 0, 1]]"), "{}", d.read("main.scene"));
    d.chord("Z");
    assert_eq!(d.get("Posts", "instances").as_list().len(), 3);

    // The game goes on where it was, with everything in force.
    let tick = d.p.session.game.world.tick;
    d.key("Space");
    (0..5).for_each(|_| d.frame());
    assert!(d.p.session.game.world.tick > tick);
    d.key("F6");
    assert!(!d.p.session.held && !mote_agent::scene_edit::is_open(&d.p.session));
    d.no_errors();
}

#[test]
fn things_come_from_the_shelf_and_from_the_game_itself() {
    if mote_script::project::dotnet_root().is_none() {
        eprintln!("skipped: .NET is not installed");
        return;
    }
    let mut d = Desk::new("edit-shelf");
    d.key("F6");
    d.page("thing-1");
    d.to(Vec3::new(-2.0, 0.0, 3.0));
    d.shot("placing");
    d.click(Vec3::new(-2.0, 0.0, 3.0));
    near(d.at("Placed/Barrel"), Vec3::new(-2.0, 0.6, 3.0), 0.1);
    assert!(d.read("placed.scene").contains("[MeshInstance3D] Barrel\n"));
    // Strewing puts down many in one stroke, which is one step to undo.
    d.page("strew");
    d.drag(Vec3::new(-6.0, 0.0, 4.0), Vec3::new(2.0, 0.0, 4.0));
    let n = d.read("placed.scene").matches("Barrel").count();
    assert!(n >= 4, "{}", d.read("placed.scene"));
    d.chord("Z");
    assert_eq!(d.read("placed.scene").matches("Barrel").count(), 1);
    d.key("Escape");
    assert!(!d.has("EditGhost"));

    // A rock that a script made: nothing changes until it is moved, then it belongs to the scene.
    let rock = Vec3::new(1.0, 0.6, 6.2);
    let before = d.read("placed.scene");
    d.click(rock);
    d.shot("offered");
    assert_eq!(d.read("placed.scene"), before);
    d.drag(rock, rock + Vec3::new(0.0, 0.0, -3.0));
    let after = d.read("placed.scene");
    assert!(after.contains("Gone = [1]") && after.contains("[MeshInstance3D] Rock"), "{after}");
    near(d.at("Placed/Rock"), Vec3::new(1.0, 0.3, 3.0), 0.5);
    assert_eq!(d.get("Placed/Rocks", "instances").as_list().len(), 2);
    d.shot("taken");
    d.chord("Z");
    assert_eq!(d.read("placed.scene"), before);
    assert_eq!(d.get("Placed/Rocks", "instances").as_list().len(), 3);
    d.no_errors();
}

/// At a low rate of pictures a click begins and ends within one of them.
#[test]
fn quick_clicks_count() {
    if mote_script::project::dotnet_root().is_none() {
        eprintln!("skipped: .NET is not installed");
        return;
    }
    let mut d = Desk::new("edit-quick");
    d.key("F6");
    let found = (90..330).step_by(8).any(|y| {
        d.p.mouse_at(60.0, y as f64);
        for pressed in [true, false] {
            d.p.input(InputEvent::MouseButton { button: "left".into(), pressed });
        }
        // The next press comes before the picture, too, beside the panel.
        d.p.mouse_at(700.0, 20.0);
        d.p.input(InputEvent::MouseButton { button: "left".into(), pressed: true });
        d.p.input(InputEvent::MouseButton { button: "left".into(), pressed: false });
        d.frame();
        d.to(Vec3::new(-2.0, 0.0, 3.0));
        d.frame();
        d.has("EditGhost")
    });
    assert!(found);
}

/// Holding E rises at an even pace and ends where one still sees the ground.
#[test]
fn rising_has_an_end() {
    if mote_script::project::dotnet_root().is_none() {
        eprintln!("skipped: .NET is not installed");
        return;
    }
    let mut d = Desk::new("edit-rise");
    d.key("F6");
    d.p.input(InputEvent::Key { key: "E".into(), pressed: true });
    let mut high = |frames: usize| {
        for _ in 0..frames {
            d.p.frame(0.1, true).unwrap();
        }
        d.p.session.renderer.as_ref().unwrap().ray(400.0, 300.0).unwrap().0.y
    };
    let soon = high(20);
    let later = high(180);
    let end = high(10);
    assert!(soon > 10.0 && soon < 200.0, "{soon} m after 2 s");
    assert!(later > soon && later < 900.0 && end == later, "{later} m after 20 s, then {end}");
    // Nor does the wheel leave upwards.
    d.p.input(InputEvent::Key { key: "E".into(), pressed: false });
    for _ in 0..60 {
        d.p.input(InputEvent::Wheel { dx: 0.0, dy: -1.0 });
        d.p.frame(0.1, true).unwrap();
    }
    let wheel = d.p.session.renderer.as_ref().unwrap().ray(400.0, 300.0).unwrap().0.y;
    assert!(wheel < 900.0, "{wheel} m with the wheel");
}

/// The cells of the painted area: tile and turn, or `!` for those that stay.
fn town(d: &Desk) -> std::collections::BTreeMap<String, String> {
    let v = d.get("Placed/Village", "meta").to_json();
    v["cells"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.to_string())).collect()
}

#[test]
fn an_area_is_painted_with_tiles_that_fit() {
    let mut d = Desk::new("edit-town");
    // Nothing in the way of the brush.
    let t = d.read("main.scene");
    std::fs::write(d.dir.join("main.scene"), format!("{}  [placed.scene] Placed\n", &t[..t.find("  [MeshInstance3D] Crate").unwrap()])).unwrap();
    std::fs::write(d.dir.join("placed.scene"), "[Node3D] Placed\n").unwrap();
    d.frame();
    d.p.session.poll_files();
    d.key("F6");
    let empty = d.read("placed.scene");
    d.page("thing-0");
    d.drag(Vec3::new(-6.0, 0.0, 0.0), Vec3::new(6.0, 0.0, 0.0));
    let first = town(&d);
    // The first cell is where the stroke began, so the middle of the yard is 2 0 0.
    assert_eq!(first.len(), 7 * 3, "{first:?}");
    let text = d.read("placed.scene");
    assert!(text.contains("] Village\n") && text.contains("[house.scene] House_"), "{text}");
    d.shot("town");
    // More beside it: one step, and what stands further away stays.
    d.drag(Vec3::new(-6.0, 0.0, 6.0), Vec3::new(6.0, 0.0, 6.0));
    let more = town(&d);
    assert!(more.len() >= 7 * 5, "{more:?}");
    assert!((0..=4).all(|x| more[&format!("{x} 0 -1")] == first[&format!("{x} 0 -1")]));
    d.shot("town-more");
    d.key("R");
    let again = town(&d);
    assert!(again != more && again.len() == more.len());
    d.chord("Z");
    assert_eq!(town(&d), more);
    // Choose one by hand; it stays when the area is thrown again.
    d.click(Vec3::ZERO);
    d.shot("town-choose");
    d.page("tile-1");
    let chosen = town(&d);
    assert_eq!(chosen["2 0 0"], r#"["crossing",0,true]"#);
    d.key("Escape");
    d.key("R");
    d.drag(Vec3::new(-6.0, 0.0, 0.0), Vec3::new(6.0, 0.0, 0.0));
    assert_eq!(town(&d)["2 0 0"], chosen["2 0 0"]);
    assert!(d.has("Placed/Village/Crossing_2_0"));
    // Every node belongs to a cell.
    let (nodes, cells) = (d.read("placed.scene").matches(".scene] ").count(), town(&d).values().filter(|v| !v.contains("meadow")).count());
    assert_eq!(nodes, cells);
    d.shot("town-crossing");
    d.key("X");
    d.drag(Vec3::new(-3.0, 0.0, 3.0), Vec3::new(3.0, 0.0, 3.0));
    assert!(!d.has("Placed/Village/Crossing_2_0") || !town(&d).contains_key("2 0 1"));
    d.key("Escape");
    for _ in 0..9 {
        d.chord("Z");
    }
    assert_eq!(d.read("placed.scene"), empty);
    d.no_errors();
}

#[test]
fn a_flat_scene_is_edited_too() {
    let mut d = Desk::new("edit-flat");
    std::fs::write(d.dir.join("flat.scene"), "[Node2D] Field\n  [DrawShape2D] Box\n    position = [600, 300]\n    size = [80, 80]\n").unwrap();
    std::fs::remove_file(d.dir.join("shelf.json")).unwrap();
    let mut s = Session::new(Game::open(&d.dir, Options { scene: Some("flat.scene".into()), ..Options::default() }).unwrap());
    s.renderer = Some(Renderer::new_headless(1280, 720).unwrap());
    s.live = true;
    d.p = Play::new(s, None);
    d.frame();
    d.key("F6");
    let first = d.read("flat.scene");
    let mouse = |d: &mut Desk, x: f64, y: f64| {
        d.p.mouse_at(x, y);
        d.frame();
    };
    mouse(&mut d, 610.0, 310.0);
    d.button(true);
    mouse(&mut d, 650.0, 340.0);
    mouse(&mut d, 710.0, 410.0);
    d.button(false);
    assert!(d.read("flat.scene").contains("position = [700, 400]"), "{}", d.read("flat.scene"));
    d.key("R");
    assert!(d.read("flat.scene").contains("rotation_degrees = 15"), "{}", d.read("flat.scene"));
    d.shot("flat");
    d.key("BracketRight");
    assert!(d.read("flat.scene").contains("scale = [1.1, 1.1]"), "{}", d.read("flat.scene"));
    for _ in 0..3 {
        d.chord("Z");
    }
    assert_eq!(d.read("flat.scene"), first);
    // Something from the shelf, after a look around.
    d.p.input(InputEvent::Wheel { dx: 0.0, dy: 2.0 });
    d.frame();
    d.page("thing-0");
    mouse(&mut d, 400.0, 500.0);
    d.button(true);
    d.button(false);
    assert!(d.read("flat.scene").contains("[PointLight2D] Light"), "{}", d.read("flat.scene"));
    assert_eq!(d.read("flat.scene").matches("\n  [").count(), 2, "{}", d.read("flat.scene"));
    d.no_errors();
}
