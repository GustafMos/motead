mod common;
use common::*;
use mote_core::input::InputEvent;

/// A platformer level. Tiles are 16 px; the hero is 12 x 20.
const LEVEL: &str = r#"
[Node2D] Level
  [TileMapLayer] Map
    tile_set = {"tile_size": [16, 16], "tiles": {"wall": {"solid": true}, "plank": {"one_way": true}, "up": {"slope": "up_right"}, "down": {"slope": "up_left"}, "deco": {}, "glass": {"solid": true, "layer": 2}}, "legend": {"X": "wall", "-": "plank", "/": "up", "\\": "down", "d": "deco", "g": "glass"}}
    rows = [
      "X..............................................X",
      "X..............................................X",
      "X..............................................X",
      "X..............................................X",
      "X......................../\\.......X............X",
      "X......---............../XX\\......X............X",
      "X....................../XXXX\\.....X............X",
      "XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX",
      "XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX"]
  [CharacterBody2D] Hero
    script = "Bot"
    position = [40, 90]
    [CollisionShape2D] S
      size = [12, 20]
"#;

/// Usual platformer control: `right`/`left` at 120 px/s, `jump`.
fn walk(w: &mut World, id: NodeId, dt: f32) {
    let mut v = w.get(id, "velocity").unwrap().as_vec2();
    v.x = 120.0 * (w.input.strength("right") - w.input.strength("left"));
    if w.call(id, "is_on_floor", &[]).unwrap().as_bool() {
        if w.input.just_pressed("jump") {
            v.y = -300.0;
        }
    } else {
        v.y += 980.0 * dt;
    }
    w.set(id, "velocity", v.into()).unwrap();
    w.call(id, "move_and_slide", &[]).unwrap();
}
fn hero(scene: &str) -> Game {
    let mut g = game(scene);
    for a in ["left", "right", "jump"] {
        g.w.input.bindings.insert(a.into(), vec![]);
    }
    g.on_tick(walk);
    g
}
fn hold(g: &mut Game, action: &str, strength: f32) {
    g.w.step(vec![InputEvent::Action { action: action.into(), strength }]);
}

#[test]
fn rests_without_jitter_and_flags_are_exact() {
    let mut g = hero(LEVEL);
    g.steps(60);
    let p = g.v2("Hero", "position");
    near(p.y, 112.0 - 10.0, 0.1);
    let rev = g.node(g.at("Hero")).rev;
    for _ in 0..120 {
        g.steps(1);
        assert_eq!(g.v2("Hero", "position"), p);
        assert!(g.yes("Hero", "on_floor") && !g.yes("Hero", "on_wall") && !g.yes("Hero", "on_ceiling"));
        assert_eq!(g.v2("Hero", "velocity"), Vec2::ZERO);
    }
    assert_eq!(g.node(g.at("Hero")).rev, rev, "a character at rest does not touch its node");
    assert_eq!(g.v2("Hero", "floor_normal"), vec2(0.0, -1.0));
    let map = g.at("Map");
    assert_eq!(g.prop("Hero", "slide_collisions").as_list().len(), 1);
    assert_eq!(g.prop("Hero", "slide_collisions").as_list()[0].field("collider").as_node(), map);
}

#[test]
fn walks_over_seams_at_full_speed_then_up_and_down_slopes() {
    let mut g = hero(LEVEL);
    g.steps(60);
    hold(&mut g, "right", 1.0);
    let mut x = g.v2("Hero", "position").x;
    // Flat tiles up to the slope at x = 368.
    while x < 350.0 {
        g.steps(1);
        let p = g.v2("Hero", "position");
        near(p.x - x, 2.0, 1e-3);
        near(p.y, 101.93, 0.08);
        assert!(g.yes("Hero", "on_floor") && !g.yes("Hero", "on_wall"));
        x = p.x;
    }
    let mut top: f32 = 200.0;
    let mut tilted = false;
    while x < 480.0 {
        g.steps(1);
        let p = g.v2("Hero", "position");
        assert!(p.x > x + 0.5, "stuck at {p}");
        assert!(g.yes("Hero", "on_floor"), "left the floor at {p}");
        tilted |= g.v2("Hero", "floor_normal").x < -0.6;
        top = top.min(p.y);
        x = p.x;
    }
    assert!(tilted);
    near(top, 64.0 - 10.0, 1.0);
    near(g.v2("Hero", "position").y, 101.93, 0.08);
    // The wall at x = 544.
    g.steps(60);
    let p = g.v2("Hero", "position");
    near(p.x, 544.0 - 6.0, 0.1);
    assert!(g.yes("Hero", "on_wall") && g.yes("Hero", "on_floor"));
    assert_eq!(g.v2("Hero", "wall_normal"), vec2(-1.0, 0.0));
    assert_eq!(g.v2("Hero", "velocity").x, 0.0);
    // Jump against the wall: slides up it at full speed.
    hold(&mut g, "jump", 1.0);
    g.steps(10);
    let q = g.v2("Hero", "position");
    assert!(q.y < p.y - 35.0 && g.yes("Hero", "on_wall") && !g.yes("Hero", "on_floor"), "{q}");
    g.no_errors();
}

#[test]
fn jump_height_ceiling_and_one_way() {
    let mut g = hero(LEVEL);
    g.put("Hero", "position", vec2(136.0, 90.0));
    g.steps(60);
    hold(&mut g, "jump", 1.0);
    let mut top: f32 = 200.0;
    for _ in 0..80 {
        g.steps(1);
        assert!(!g.yes("Hero", "on_wall") && !g.yes("Hero", "on_ceiling"));
        top = top.min(g.v2("Hero", "position").y);
    }
    // Through the planks from below, then standing on them.
    near(top, 102.0 - 300.0 * 300.0 / 2.0 / 980.0, 3.0);
    near(g.v2("Hero", "position").y, 70.0, 0.1);
    assert!(g.yes("Hero", "on_floor"));
    // A ceiling that appears at run time.
    for x in 6..11 {
        g.run("Map", "set_cell", &[Value::Int(x), Value::Int(2), "wall".into()]);
    }
    hold(&mut g, "jump", 0.0);
    hold(&mut g, "jump", 1.0);
    let mut hit = false;
    for _ in 0..30 {
        g.steps(1);
        if g.yes("Hero", "on_ceiling") {
            hit = true;
            near(g.v2("Hero", "position").y, 48.0 + 10.0, 0.1);
            assert!(g.v2("Hero", "velocity").y >= 0.0);
        }
    }
    assert!(hit);
    // And a floor that goes.
    for x in 6..11 {
        g.run("Map", "set_cell", &[Value::Int(x), Value::Int(5), "".into()]);
    }
    g.steps(60);
    near(g.v2("Hero", "position").y, 102.0, 0.1);
}

#[test]
fn tile_layers_decoration_and_collision_enabled() {
    let mut g = hero(LEVEL);
    for y in 0..7 {
        g.run("Map", "set_cell", &[Value::Int(5), Value::Int(y), "deco".into()]);
        g.run("Map", "set_cell", &[Value::Int(8), Value::Int(y), "glass".into()]);
    }
    g.steps(60);
    hold(&mut g, "right", 1.0);
    g.steps(80);
    assert!(g.v2("Hero", "position").x > 160.0, "neither stops the hero");
    g.put("Hero", "position", vec2(40.0, 101.0));
    g.put("Hero", "collision_mask", 3i64);
    g.steps(80);
    near(g.v2("Hero", "position").x, 128.0 - 6.0, 0.1);
    g.put("Map", "collision_enabled", false);
    g.steps(30);
    assert!(g.v2("Hero", "position").y > 150.0);
}

#[test]
fn rounded_hero_on_tiles() {
    for shape in ["shape = \"capsule\"", "shape = \"circle\"\n      radius = 8"] {
        let mut g = hero(&LEVEL.replace("size = [12, 20]", &format!("{shape}\n      size = [12, 20]")));
        g.steps(60);
        let y = g.v2("Hero", "position").y;
        hold(&mut g, "right", 1.0);
        for _ in 0..140 {
            let x = g.v2("Hero", "position").x;
            g.steps(1);
            near(g.v2("Hero", "position").x - x, 2.0, 1e-3);
            near(g.v2("Hero", "position").y, y, 1e-2);
        }
        for _ in 0..150 {
            g.steps(1);
            assert!(g.yes("Hero", "on_floor"), "{shape}: left the floor at {}", g.v2("Hero", "position"));
        }
        near(g.v2("Hero", "position").x, 544.0 - if shape.contains("circle") { 8.0 } else { 6.0 }, 0.1);
        near(g.v2("Hero", "position").y, y, 0.1);
    }
}

const BLOCKS: &str = r#"
[Node2D] Level
  [StaticBody2D] Floor
    position = [0, 110]
    [CollisionShape2D] S
      size = [4000, 20]
  [StaticBody2D] Step
    position = [200, 100]
    [CollisionShape2D] S
      size = [100, 16]
  [StaticBody2D] Stairs
    position = [600, 100]
    [CollisionShape2D] A
      position = [0, -4]
      size = [40, 8]
    [CollisionShape2D] B
      position = [20, -8]
      size = [40, 16]
    [CollisionShape2D] C
      position = [40, -12]
      size = [40, 24]
  [CharacterBody2D] Hero
    script = "Bot"
    position = [100, 89]
    step_height = 9
    [CollisionShape2D] S
      size = [12, 20]
"#;

#[test]
fn climbs_steps_but_not_walls() {
    for shape in ["rect", "capsule"] {
        let scene = BLOCKS.replace("size = [12, 20]", &format!("shape = \"{shape}\"\n      size = [12, 20]"));
        let mut g = hero(&scene);
        g.steps(20);
        hold(&mut g, "right", 1.0);
        for _ in 0..300 {
            let x = g.v2("Hero", "position").x;
            g.steps(1);
            // The far side of the stairs is a drop.
            assert!(g.yes("Hero", "on_floor") || x > 662.0, "{shape} left the floor at {}", g.v2("Hero", "position"));
            assert!(g.v2("Hero", "position").x - x > 0.9, "{shape} slowed at {x}: {}", g.v2("Hero", "position"));
        }
        assert!(g.v2("Hero", "position").x > 670.0);
        near(g.v2("Hero", "position").y, 90.0, 0.2);
        // Without step_height the step is a wall.
        let mut g = hero(&scene.replace("step_height = 9", "step_height = 7"));
        g.steps(20);
        hold(&mut g, "right", 1.0);
        g.steps(100);
        near(g.v2("Hero", "position").x, 150.0 - 6.0, 0.1);
        assert!(g.yes("Hero", "on_wall") && g.yes("Hero", "on_floor"));
    }
}

#[test]
fn steep_slopes_are_walls_and_shallow_ones_hold() {
    let scene = |deg: f32| format!("
[Node2D] Level
  [StaticBody2D] Ramp
    rotation_degrees = {deg}
    [CollisionShape2D] S
      size = [2000, 20]
  [CharacterBody2D] Hero
    script = \"Bot\"
    position = [0, -40]
    [CollisionShape2D] S
      shape = \"circle\"
      radius = 8
");
    let mut g = hero(&scene(-40.0));
    g.steps(60);
    let p = g.v2("Hero", "position");
    g.steps(60);
    assert_eq!(g.v2("Hero", "position"), p, "does not creep down");
    assert!(g.yes("Hero", "on_floor"));
    let mut g = hero(&scene(-55.0));
    g.steps(60);
    assert!(!g.yes("Hero", "on_floor") && g.yes("Hero", "on_wall"));
    let y = g.v2("Hero", "position").y;
    assert!(y > -5.0, "slides down, {y}");
    hold(&mut g, "right", 1.0);
    let mut last = g.v2("Hero", "position").y;
    for _ in 0..30 {
        g.steps(1);
        assert!(g.v2("Hero", "position").y >= last - 1e-3, "does not walk up");
        last = g.v2("Hero", "position").y;
    }
}

const LIFT: &str = r#"
[Node2D] Level
  [AnimatableBody2D] Lift
    position = [0, 100]
    [CollisionShape2D] S
      size = [100, 20]
  [CharacterBody2D] Hero
    script = "Bot"
    position = [10, 79]
    [CollisionShape2D] S
      size = [12, 20]
"#;

#[test]
fn moving_platforms_carry() {
    // By tween: every direction, exactly.
    for to in [vec2(200.0, 100.0), vec2(0.0, -100.0), vec2(-150.0, 220.0)] {
        let mut g = hero(LIFT);
        g.steps(5);
        let start = g.v2("Hero", "position") - g.v2("Lift", "position");
        g.run("Lift", "tween", &["position".into(), to.into(), 1.0.into()]);
        for t in 0..59 {
            g.steps(1);
            assert!(g.yes("Hero", "on_floor"), "to {to} at {t}");
            near((g.v2("Hero", "position") - g.v2("Lift", "position")).distance(start), 0.0, 0.1);
        }
        near(g.v2("Hero", "platform_velocity").distance(to - vec2(0.0, 100.0)), 0.0, 1.0);
        assert_eq!(g.v2("Hero", "velocity"), Vec2::ZERO);
    }
    // Moved by script before or after the hero, and walking on it.
    let mut g = hero(LIFT);
    g.steps(5);
    for i in 0..20 {
        let p = g.v2("Lift", "position");
        g.put("Lift", "position", p + vec2(2.0, 1.0));
        g.steps(1);
        near(g.v2("Hero", "position").x, 10.0 + 2.0 * (i + 1) as f32, 0.1);
        assert!(g.yes("Hero", "on_floor"));
    }
    // Jumping off keeps the speed of the platform.
    hold(&mut g, "jump", 1.0);
    assert!(g.v2("Hero", "velocity").y < -200.0);
}

#[test]
fn conveyor_and_rotating_platform() {
    let mut g = hero(&LIFT.replace("position = [0, 100]", "position = [0, 100]\n    constant_linear_velocity = [30, 0]"));
    g.steps(61);
    near(g.v2("Hero", "position").x, 40.0, 1.5);
    let mut g = hero(LIFT);
    g.steps(5);
    g.run("Lift", "tween", &["rotation".into(), 0.4.into(), 1.0.into()]);
    for _ in 0..60 {
        g.steps(1);
        assert!(g.yes("Hero", "on_floor"));
    }
}

#[test]
fn floating_mode_slides_on_every_side() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Box
    position = [100, 0]
    [CollisionShape2D] S
      size = [20, 200]
    [CollisionShape2D] T
      position = [-50, 90]
      size = [100, 20]
  [CharacterBody2D] Hero
    script = \"Bot\"
    motion_mode = \"floating\"
    [CollisionShape2D] S
      shape = \"circle\"
      radius = 10
");
    g.on_tick(|w, id, _| {
        w.set(id, "velocity", vec2(100.0, 100.0).into()).unwrap();
        w.call(id, "move_and_slide", &[]).unwrap();
    });
    g.steps(48);
    let p = g.v2("Hero", "position");
    near(p.x, 80.0, 0.1);
    near(p.y, 70.0, 0.5);
    g.steps(12);
    near(g.v2("Hero", "position").y, 70.0, 0.1);
    assert!(g.yes("Hero", "on_wall") && !g.yes("Hero", "on_floor"));
    assert_eq!(g.prop("Hero", "slide_collisions").as_list().len(), 2);
}

#[test]
fn move_and_collide_and_several_moves_per_tick() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Wall
    position = [100, 0]
    [CollisionShape2D] S
      size = [20, 200]
  [CharacterBody2D] A
    [CollisionShape2D] S
      size = [20, 20]
  [CharacterBody2D] B
    position = [0, 50]
    [CollisionShape2D] S
      size = [20, 20]
");
    let (wall, a) = (g.at("Wall"), g.at("A"));
    assert_eq!(g.run("A", "move_and_collide", &[vec2(30.0, 0.0).into()]), Value::Nil);
    near(g.v2("A", "position").x, 30.0, 1e-4);
    let hit = g.run("A", "move_and_collide", &[vec2(100.0, 0.0).into()]);
    assert_eq!(hit.field("collider").as_node(), wall);
    assert_eq!(hit.field("normal").as_vec2(), vec2(-1.0, 0.0));
    near(g.v2("A", "position").x, 80.0, 0.1);
    near(hit.field("remainder").as_vec2().x, 50.0, 0.1);
    near(hit.field("position").as_vec2().x, 90.0, 0.1);
    // B sees where A is now, without a step in between.
    g.run("B", "move_and_collide", &[vec2(80.0, 0.0).into()]);
    let hit = g.run("B", "move_and_collide", &[vec2(0.0, -100.0).into()]);
    assert_eq!(hit.field("collider").as_node(), a);
    near(g.v2("B", "position").y, 20.0, 0.1);
}

#[test]
fn pushes_rigid_bodies_and_gets_out_of_walls() {
    let mut g = hero(&(BLOCKS.to_string() + "
  [RigidBody2D] Crate
    position = [130, 89]
    [CollisionShape2D] S
      size = [16, 16]
"));
    g.steps(30);
    hold(&mut g, "right", 1.0);
    g.steps(20);
    // As in Godot a crate is a wall for a character, unless the script pushes it.
    near(g.v2("Hero", "position").x, 122.0 - 6.0, 0.1);
    let hit = g.prop("Hero", "slide_collisions").as_list().iter().find(|h| h.field("normal").as_vec2().x < -0.9).cloned().unwrap();
    let crate_ = hit.field("collider").as_node();
    g.call(crate_, "apply_impulse", &[(hit.field("normal").as_vec2() * -200.0).into()]).unwrap();
    g.steps(10);
    assert!(g.v2("Crate", "position").x > 140.0 && g.v2("Hero", "position").x > 120.0);
    // Teleported into the floor, it comes out again.
    g.put("Hero", "position", vec2(-200.0, 95.0));
    g.steps(3);
    near(g.v2("Hero", "position").y, 90.0, 0.2);
}

#[test]
fn platformer_rewind() {
    let mut g = hero(&LEVEL.replace("  [CharacterBody2D] Hero", "  [AnimatableBody2D] Lift\n    position = [200, 60]\n    [CollisionShape2D] S\n      size = [40, 8]\n  [CharacterBody2D] Hero"));
    g.run("Lift", "tween", &["position".into(), vec2(300.0, 20.0).into(), 2.0.into()]);
    g.put("Hero", "position", vec2(200.0, 40.0));
    g.steps(20);
    g.same_future(60);
    hold(&mut g, "right", 1.0);
    g.run("Map", "set_cell", &[Value::Int(20), Value::Int(6), "wall".into()]);
    g.steps(30);
    g.same_future(120);
}
