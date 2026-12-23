mod common;
use common::*;
use mote_core::input::InputEvent;

fn mouse(g: &mut Game, x: f32, y: f32) {
    g.w.step(vec![InputEvent::MouseMove { x, y, dx: 0.0, dy: 0.0 }]);
}
fn click(g: &mut Game) {
    let b = |pressed| InputEvent::MouseButton { button: "left".into(), pressed };
    g.w.step(vec![b(true)]);
    g.w.step(vec![b(false)]);
}

#[test]
fn mouse_picking() {
    let mut g = game("
[Node2D] Level
  [Area2D] Button
    monitoring = false
    position = [500, 300]
    input_pickable = true
    [CollisionShape2D] S
      size = [40, 40]
  [StaticBody2D] Behind
    position = [510, 300]
    input_pickable = true
    [CollisionShape2D] S
      size = [40, 40]
  [StaticBody2D] Not
    position = [500, 300]
    [CollisionShape2D] S
  [CanvasLayer] Hud
    offset = [100, 0]
    [Area2D] Icon
      monitoring = false
      input_pickable = true
      [CollisionShape2D] S
        size = [40, 40]
");
    // No camera: the window is the world.
    mouse(&mut g, 485.0, 300.0);
    assert_eq!(g.signals(), ["Button.mouse_entered()"]);
    mouse(&mut g, 505.0, 300.0);
    assert_eq!(g.signals(), ["Behind.mouse_entered()"]);
    click(&mut g);
    assert_eq!(g.signals(), ["Button.input_clicked(left,[505,300])", "Behind.input_clicked(left,[505,300])"]);
    mouse(&mut g, 0.0, 0.0);
    assert_eq!(g.signals().len(), 2);
    mouse(&mut g, 110.0, 5.0);
    assert_eq!(g.signals(), ["Icon.mouse_entered()"]);
    // The object moves away from a still mouse.
    let cam = g.w.create("Camera2D", "Cam", g.w.scene_root()).unwrap();
    g.w.set(cam, "position", vec2(500.0, 300.0).into()).unwrap();
    g.w.set(cam, "zoom", vec2(2.0, 2.0).into()).unwrap();
    g.w.enter(cam);
    g.steps(2);
    let size = g.settings.window.clone();
    let middle = vec2(size.width as f32, size.height as f32) / 2.0;
    mouse(&mut g, middle.x - 30.0, middle.y);
    let s = g.signals();
    assert!(s.contains(&"Button.mouse_entered()".into()) && !s.iter().any(|s| s.contains("Behind")), "{s:?}");
    g.put("Button", "position", vec2(0.0, 0.0));
    g.steps(1);
    assert_eq!(g.signals(), ["Button.mouse_exited()"]);
    g.same_future(5);
    g.no_errors();
}

const MAZE: &str = r#"
[Node2D] Level
  [TileMapLayer] Map
    tile_set = {"tile_size": [32, 32], "tiles": {"wall": {"solid": true}}, "legend": {"X": "wall"}}
    rows = [
      "XXXXXXXXXXXX",
      "X..........X",
      "X.XXXXXXXX.X",
      "X.X......X.X",
      "X.X.XXXX.X.X",
      "X...X..X...X",
      "XXXXXXXXXXXX"]
  [CharacterBody2D] Bug
    script = "Bot"
    position = [48, 48]
    motion_mode = "floating"
    [CollisionShape2D] S
      shape = "circle"
      radius = 10
    [NavigationAgent2D] Nav
"#;

fn follow(w: &mut World, id: NodeId, _: f32) {
    let nav = w.find(id, "Nav").unwrap();
    let to = w.call(nav, "get_next_position", &[]).unwrap().as_vec2();
    let at = w.get(id, "global_position").unwrap().as_vec2();
    w.set(id, "velocity", ((to - at).normalize_or_zero() * 150.0).into()).unwrap();
    w.call(id, "move_and_slide", &[]).unwrap();
}

#[test]
fn finds_the_way_through_a_maze_and_replans() {
    let mut g = game(MAZE);
    g.on_tick(follow);
    g.put("Bug/Nav", "target_position", vec2(208.0, 112.0));
    g.steps(1);
    assert!(g.run("Bug/Nav", "is_target_reachable", &[]).as_bool());
    assert!(!g.run("Bug/Nav", "is_navigation_finished", &[]).as_bool());
    // Every leg keeps clear of the walls.
    let path: Vec<Vec2> = g.prop("Bug/Nav", "path").as_list().iter().map(|v| v.as_vec2()).collect();
    assert!(path.len() >= 3 && path.len() < 12, "{path:?}");
    let mut from = vec2(48.0, 48.0);
    for p in &path {
        let hit = g.ask("physics2d.raycast", &[from.into(), (*p).into(), 1i64.into(), vec![Value::Node(g.at("Bug"))].into()]);
        assert_eq!(hit, Value::Nil, "{from} to {p}");
        from = *p;
    }
    g.same_future(30);
    g.steps(60);
    // Built up while underway: it goes back and takes the other side.
    let block = |g: &mut Game, tile: &str| g.run("Map", "set_cell", &[Value::Int(1), Value::Int(4), tile.into()]);
    block(&mut g, "wall");
    g.signals();
    let mut arrived = false;
    for _ in 0..900 {
        g.steps(1);
        arrived |= g.signals().contains(&"Nav.target_reached()".into());
    }
    assert!(arrived, "at {} path {:?}", g.v2("Bug", "position"), g.prop("Bug/Nav", "path").to_json());
    let p = g.v2("Bug", "position");
    assert!(p.distance(vec2(208.0, 112.0)) < 9.0, "{p} {:?}", g.prop("Bug/Nav", "path").to_json());
    assert!(g.run("Bug/Nav", "is_navigation_finished", &[]).as_bool());
    assert!(g.signals().is_empty(), "reached only once");
    // Walled in.
    g.run("Map", "set_cell", &[Value::Int(8), Value::Int(4), "wall".into()]);
    g.run("Map", "set_cell", &[Value::Int(3), Value::Int(4), "wall".into()]);
    g.put("Bug/Nav", "target_position", vec2(48.0, 48.0));
    assert!(!g.run("Bug/Nav", "is_target_reachable", &[]).as_bool());
    assert!(g.run("Bug/Nav", "is_navigation_finished", &[]).as_bool());
    // And out again.
    block(&mut g, "");
    g.run("Map", "set_cell", &[Value::Int(3), Value::Int(4), "".into()]);
    g.steps(20);
    assert!(g.run("Bug/Nav", "is_target_reachable", &[]).as_bool());
    g.no_errors();
}

#[test]
fn find_path_global_and_gravity() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Wall
    [CollisionShape2D] S
      size = [20, 200]
  [RigidBody2D] Ball
    position = [300, 0]
    [CollisionShape2D] S
");
    let path = g.ask("physics2d.find_path", &[vec2(-100.0, 0.0).into(), vec2(100.0, 0.0).into(), 10.0.into()]);
    let path = path.as_list();
    assert!(path.len() >= 2);
    assert_eq!(path.last().unwrap().as_vec2(), vec2(100.0, 0.0));
    let len = path.iter().fold((0.0, vec2(-100.0, 0.0)), |(l, a), b| (l + a.distance(b.as_vec2()), b.as_vec2())).0;
    assert!(len < 330.0 && len > 280.0, "{len}");
    // Straight when nothing is between.
    assert_eq!(g.ask("physics2d.find_path", &[vec2(-100.0, 0.0).into(), vec2(-100.0, 90.0).into()]).as_list().len(), 1);
    g.ask("physics2d.set_gravity", &[vec2(100.0, 0.0).into()]);
    assert_eq!(g.ask("physics2d.get_gravity", &[]).as_vec2(), vec2(100.0, 0.0));
    let save = g.save_snapshot();
    g.steps(60);
    near(g.v2("Ball", "linear_velocity").x, 100.0, 0.1);
    near(g.v2("Ball", "linear_velocity").y, 0.0, 0.1);
    g.ask("physics2d.set_gravity", &[vec2(0.0, 0.0).into()]);
    g.load_snapshot(&save).unwrap();
    assert_eq!(g.ask("physics2d.get_gravity", &[]).as_vec2(), vec2(100.0, 0.0));
    assert!(g.call_global("physics2d.find_path", &[vec2(0.0, 0.0).into(), vec2(0.0, 0.0).into(), 1.0.into(), 1i64.into(), Value::from(-1.0)]).is_err());
}

#[test]
fn bad_data_is_reported_and_harmless() {
    let mut g = game("[Node2D] Level\n  [RigidBody2D] A\n    [CollisionShape2D] S\n");
    g.put("A/S", "shape", "polygon");
    g.put("A/S", "points", vec![Value::from(vec2(0.0, 0.0)), Value::from(vec2(1.0, 0.0))]);
    g.steps(2);
    let e = g.errors().join("\n");
    assert!(e.contains("points"), "{e}");
    let n = g.errors().len();
    g.steps(5);
    assert_eq!(g.errors().len(), n, "said once");
    g.put("A", "scale", vec2(0.0, 0.0));
    g.steps(2);
    g.put("A", "position", vec2(f32::NAN, 0.0));
    g.put("A", "linear_velocity", vec2(f32::INFINITY, 0.0));
    g.steps(5);
}
