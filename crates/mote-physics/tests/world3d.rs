mod common;
use common::*;
use mote_core::input::InputEvent;
use mote_core::world::{MeshRef, TriMesh};

const YARD: &str = "
[Node3D] Level
  [StaticBody3D] Ground
    position = [0, -0.5, 0]
    [CollisionShape3D] S
      size = [60, 1, 60]
";
fn yard(rest: &str) -> String {
    format!("{YARD}{rest}")
}

#[test]
fn every_shape_falls_and_rests() {
    let shapes = [
        ("box", "", 0.5),
        ("sphere", "", 0.5),
        ("capsule", "", 1.0),
        ("cylinder", "", 1.0),
        ("cone", "", 1.0),
    ];
    let mut s = String::from(YARD);
    for (i, (name, extra, _)) in shapes.iter().enumerate() {
        s += &format!("  [RigidBody3D] {name}\n    position = [{}, 3, 0]\n    contact_monitor = true\n    lock_rotation = {}\n    [CollisionShape3D] S\n      shape = \"{name}\"\n{extra}", i * 3, *name == "capsule");
    }
    let mut g = game(&s);
    g.steps(300);
    for (name, _, h) in shapes {
        near(g.v3(name, "position").y, h, 0.02);
        assert!(g.yes(name, "sleeping"), "{name} sleeps");
        assert!(g.signals().contains(&format!("{name}.body_entered(Ground)")) || name != "box");
    }
}

fn meshes(w: &World, m: MeshRef) -> Result<TriMesh, String> {
    // A wedge: 4 m long, 2 m high at +x, 2 m wide.
    let wedge = TriMesh {
        positions: vec![vec3(-2.0, 0.0, -1.0), vec3(-2.0, 0.0, 1.0), vec3(2.0, 0.0, -1.0), vec3(2.0, 0.0, 1.0), vec3(2.0, 2.0, -1.0), vec3(2.0, 2.0, 1.0)],
        indices: vec![0, 1, 5, 0, 5, 4, 0, 2, 3, 0, 3, 1, 2, 4, 5, 2, 5, 3, 0, 4, 2, 1, 3, 5],
    };
    match m {
        MeshRef::File("models/wedge.glb") => Ok(wedge),
        MeshRef::File(f) => Err(format!("no file {f}")),
        MeshRef::Node(n) if w.node(n).v(0) != &Value::Nil || w.alive(n) => Ok(wedge),
        MeshRef::Node(_) => unreachable!(),
    }
}
fn game_with_meshes(scene: &str) -> Game {
    // The loader has to be there before the first tick, not before the scene.
    let mut g = game(scene);
    g.w.mesh_loader = Some(meshes);
    g
}

const MESHES: &str = "
  [StaticBody3D] Wedge
    [CollisionShape3D] S
      shape = \"mesh\"
      mesh_file = \"models/wedge.glb\"
  [StaticBody3D] Terrain
    position = [20, 0, 0]
    [CollisionShape3D] S
      shape = \"heightfield\"
      size = [10, 1, 10]
      heights = [[1, 1, 1], [1, 1, 1], [3, 1, 1]]
  [RigidBody3D] Hull
    position = [10, 1, 0]
    [MeshInstance3D] M
    [CollisionShape3D] S
      shape = \"convex\"
  [RigidBody3D] Ball
    position = [1, 4, 0]
    lock_rotation = true
    friction = 0
    [CollisionShape3D] S
      shape = \"sphere\"
  [RigidBody3D] Low
    position = [17, 4, -3]
    [CollisionShape3D] S
      shape = \"sphere\"
  [RigidBody3D] High
    position = [15.3, 6, 4.7]
    lock_rotation = true
    linear_damp = 5
    [CollisionShape3D] S
      shape = \"sphere\"
";

#[test]
fn meshes_hulls_and_heightfields() {
    let mut g = game_with_meshes(&yard(MESHES));
    g.steps(50);
    // The ball slides down the wedge towards -x.
    assert!(g.v3("Ball", "linear_velocity").x < -0.5, "{}", g.v3("Ball", "linear_velocity"));
    near(g.v3("Low", "position").y, 1.5, 0.02);
    assert!(g.v3("High", "position").y > 2.4, "{}", g.v3("High", "position"));
    g.steps(200);
    near(g.v3("Hull", "position").y, 0.0, 0.03);
    g.no_errors();
    g.same_future(30);
    // Into another process, which has not built the meshes yet.
    let save = g.save_snapshot();
    let mut other = game_with_meshes(&yard(MESHES));
    other.load_snapshot(&save).unwrap();
    for _ in 0..20 {
        g.steps(1);
        other.steps(1);
        assert_eq!(g.state_hash(), other.state_hash());
    }
    g.put("Wedge/S", "mesh_file", "models/nope.glb");
    g.steps(1);
    assert!(g.errors().join("").contains("no file models/nope.glb"), "{:?}", g.errors());
}

#[test]
fn copies_of_a_mesh_share_one_shape() {
    let copy = |i: i32| format!("  [StaticBody3D] W{i}\n    position = [{}, 0, 0]\n    [CollisionShape3D] S\n      shape = \"mesh\"\n    [MeshInstance3D] M\n", i * 5);
    let mut g = game_with_meshes(&yard(&format!("{}{}  [RigidBody3D] Ball\n    position = [1, 4, 0]\n    [CollisionShape3D] S\n      shape = \"sphere\"\n", copy(0), copy(1))));
    g.steps(1);
    let shapes = |g: &mut Game| {
        g.w.with_module::<mote_physics::Physics, _>(|_, p| {
            let of = |s: &mote_physics::d3::rapier::prelude::SharedShape| s.as_trimesh().map(|t| t as *const _ as usize);
            let all: Vec<usize> = p.three.sim.colliders.iter().filter_map(|(_, c)| of(c.shared_shape())).collect();
            (all, p.three.built.len(), p.three.hashes.len())
        }).unwrap()
    };
    let (at, built, _) = shapes(&mut g);
    assert!(at.len() == 2 && at[0] == at[1] && built == 1, "{at:?} {built}");
    // Another size is another shape, and shapes that nothing uses are dropped.
    g.put("W1", "scale", vec3(2.0, 1.0, 1.0));
    g.steps(1);
    let (at, built, _) = shapes(&mut g);
    assert!(at[0] != at[1] && built == 2, "{at:?} {built}");
    g.same_future(30);
    for name in ["W0", "W1"] {
        let id = g.at(name);
        g.w.free_now(id);
        g.steps(1);
    }
    assert_eq!(shapes(&mut g), (vec![], 0, 0));
    g.same_future(10);
}

#[test]
fn a_mesh_shape_follows_its_model() {
    let mut g = game_with_meshes(&yard("  [StaticBody3D] W\n    [CollisionShape3D] S\n      shape = \"mesh\"\n    [MeshInstance3D] M\n"));
    g.steps(2);
    let hit = |g: &mut Game| {
        let id = g.at("W");
        g.w.with_module::<mote_physics::Physics, _>(|_, p| p.three.body(id).unwrap().parts[0].collider.is_some()).unwrap()
    };
    assert!(hit(&mut g));
    let id = g.at("W/M");
    g.w.free_now(id);
    g.steps(1);
    // A game loaded at this moment would have no shape either.
    assert!(!hit(&mut g));
    assert!(g.errors()[0].contains("next to this shape"), "{:?}", g.errors());
    g.same_future(10);
}

#[test]
fn conveyor_in_either_order() {
    let belt = "  [StaticBody3D] Belt\n    position = [0, 1, 0]\n    constant_linear_velocity = [1, 0, 0]\n    [CollisionShape3D] S\n      size = [40, 1, 4]\n";
    let load = "  [RigidBody3D] Load\n    position = [0, 2.1, 0]\n    [CollisionShape3D] S\n";
    for s in [format!("{belt}{load}"), format!("{load}{belt}")] {
        let mut g = game(&yard(&s));
        g.steps(120);
        near(g.v3("Load", "linear_velocity").x, 1.0, 0.05);
        assert!(g.v3("Load", "position").x > 1.0);
    }
}

#[test]
fn joints() {
    let mut g = game("
[Node3D] Level
  [RigidBody3D] Bob
    position = [2, 0, 0]
    [CollisionShape3D] S
      shape = \"sphere\"
  [Joint3D] Ball
    node_a = \"../Bob\"
  [RigidBody3D] Door
    position = [11, 0, 0]
    gravity_scale = 0
    [CollisionShape3D] S
      size = [2, 2, 0.2]
  [Joint3D] Hinge
    position = [10, 0, 0]
    rotation_degrees = [-90, 0, 0]
    kind = \"hinge\"
    node_a = \"../Door\"
    limits = [-30, 60]
    motor_speed = 2
    motor_force = 50
  [RigidBody3D] Cart
    position = [20, 0, 0]
    linear_velocity = [3, 0, 0]
    [CollisionShape3D] S
  [Joint3D] Rail
    position = [20, 0, 0]
    kind = \"slider\"
    node_a = \"../Cart\"
    limits = [-1, 2]
  [StaticBody3D] Hook
    position = [30, 0, 0]
  [RigidBody3D] Weight
    position = [30, -1.5, 0]
    [CollisionShape3D] S
  [Joint3D] Spring
    position = [30, 0, 0]
    kind = \"spring\"
    node_a = \"../Hook\"
    node_b = \"../Weight\"
  [RigidBody3D] L
    position = [40, 0, 0]
    [CollisionShape3D] S
  [RigidBody3D] R
    position = [41.5, 0, 0]
    [CollisionShape3D] S
  [Joint3D] Weld
    position = [40, 0, 0]
    kind = \"fixed\"
    node_a = \"../L\"
    node_b = \"../R\"
");
    for _ in 0..120 {
        g.steps(1);
        near(g.v3("Bob", "position").length(), 2.0, 0.03);
        near(g.v3("Cart", "position").y, 0.0, 0.03);
    }
    g.steps(500);
    near(g.v3("Cart", "position").x, 22.0, 0.05);
    near(g.v3("Door", "rotation_degrees").y.abs(), 60.0, 2.0);
    near(g.v3("Weight", "position").y, -1.0 - 9.8 / 50.0, 0.03);
    near(g.v3("L", "position").distance(g.v3("R", "position")), 1.5, 0.02);
    g.no_errors();
}

#[test]
fn areas_layers_rays_and_queries() {
    let mut g = game(&yard("
  [Area3D] Zone
    position = [0, 3, 0]
    gravity_space_override = \"combine\"
    gravity = [0, 9.8, 0]
    [CollisionShape3D] S
      size = [2, 2, 2]
  [RigidBody3D] Ball
    position = [0, 6, 0]
    contact_monitor = true
    [CollisionShape3D] S
      shape = \"sphere\"
      radius = 0.2
  [StaticBody3D] Wall
    position = [5, 1, 0]
    collision_layer = 2
    [CollisionShape3D] S
      size = [1, 2, 4]
    [RayCast3D] Down
      target_position = [0, -5, 0]
"));
    let (wall, ground) = (g.at("Wall"), g.at("Ground"));
    g.steps(120);
    let s = g.signals();
    let place = |x: &str| s.iter().position(|s| s == x).unwrap_or_else(|| panic!("{x} in {s:?}"));
    assert!(place("Zone.body_entered(Ball)") < place("Zone.body_exited(Ball)") && place("Zone.body_exited(Ball)") < place("Ball.body_entered(Ground)"));
    assert_eq!(g.prop("Wall/Down", "collider").as_node(), ground);
    near(g.v3("Wall/Down", "collision_point").y, 0.0, 1e-3);
    let hit = g.ask("physics3d.raycast", &[vec3(0.0, 1.0, 0.0).into(), vec3(10.0, 1.0, 0.0).into()]);
    assert_eq!((hit.field("collider").as_node(), hit.field("normal").as_vec3()), (wall, vec3(-1.0, 0.0, 0.0)));
    near(hit.field("distance").as_f32(), 4.5, 1e-3);
    let hit = g.ask("physics3d.shape_cast", &[vec3(0.0, 1.0, 0.0).into(), vec3(10.0, 1.0, 0.0).into(), 0.5.into()]);
    near(hit.field("distance").as_f32(), 4.0, 1e-3);
    assert_eq!(g.ask("physics3d.sphere_overlap", &[vec3(4.0, 1.0, 0.0).into(), 0.6.into()]).as_list(), [Value::Node(wall)]);
    assert_eq!(g.ask("physics3d.box_overlap", &[vec3(4.0, 1.0, 0.0).into(), vec3(1.2, 1.0, 1.0).into()]).as_list(), [Value::Node(wall)]);
    assert!(g.ask("physics3d.box_overlap", &[vec3(4.0, 1.0, 0.0).into(), vec3(0.8, 1.0, 1.0).into(), Value::from(Quat::IDENTITY), 1i64.into()]).as_list().is_empty());
}

fn walk(w: &mut World, id: NodeId, dt: f32) {
    let mut v = w.get(id, "velocity").unwrap().as_vec3();
    v.x = 5.0 * w.input.strength("go");
    if w.call(id, "is_on_floor", &[]).unwrap().as_bool() {
        if w.input.just_pressed("jump") {
            v.y = 5.0;
        }
    } else {
        v.y -= 9.8 * dt;
    }
    w.set(id, "velocity", v.into()).unwrap();
    w.call(id, "move_and_slide", &[]).unwrap();
}
fn hero(scene: &str) -> Game {
    let mut g = game_with_meshes(scene);
    for a in ["go", "jump"] {
        g.w.input.bindings.insert(a.into(), vec![]);
    }
    g.on_tick(walk);
    g
}
fn hold(g: &mut Game, action: &str) {
    g.w.step(vec![InputEvent::Action { action: action.into(), strength: 1.0 }]);
}

const HERO: &str = "
  [CharacterBody3D] Hero
    script = \"Bot\"
    position = [-5, 1.05, 0]
    step_height = 0.35
    [CollisionShape3D] S
      shape = \"capsule\"
      radius = 0.4
";

#[test]
fn character_on_stairs_ramps_and_walls() {
    let stairs: String = (0..5).map(|i| format!("    [CollisionShape3D] S{i}\n      position = [{}, {}, 0]\n      size = [4, 0.3, 3]\n", i as f32 * 0.5, 0.15 + i as f32 * 0.3)).collect();
    for shape in ["capsule", "cylinder", "box\"\n      size = [0.8, 2, 0.8]\n      disabled = false # \""] {
        let shape = shape.split('#').next().unwrap();
        let shape = if shape.starts_with("box") { "shape = \"box\"\n      size = [0.8, 2, 0.8]".to_string() } else { format!("shape = \"{shape}\"") };
        let mut g = hero(&yard(&format!("  [StaticBody3D] Stairs\n    position = [0, 0, 0]\n{stairs}  [StaticBody3D] Wall\n    position = [6, 5, 0]\n    [CollisionShape3D] S\n      size = [1, 10, 10]\n{}", HERO.replace("shape = \"capsule\"", &shape))));
        g.steps(30);
        let p = g.v3("Hero", "position");
        near(p.y, 1.001, 0.002);
        g.steps(60);
        assert_eq!(g.v3("Hero", "position"), p, "rests");
        hold(&mut g, "go");
        for _ in 0..70 {
            let x = g.v3("Hero", "position").x;
            g.steps(1);
            let q = g.v3("Hero", "position");
            assert!(g.yes("Hero", "on_floor"), "{shape}: left the floor at {q}");
            assert!(q.x - x > 0.03, "{shape}: slowed at {q}");
            near(q.z, 0.0, 1e-3);
        }
        assert!(g.v3("Hero", "position").y > 2.0, "{shape}: {}", g.v3("Hero", "position"));
        g.steps(120);
        near(g.v3("Hero", "position").x, 5.1, 0.01);
        assert!(g.yes("Hero", "on_wall") && g.yes("Hero", "on_floor"));
        near(g.v3("Hero", "wall_normal").x, -1.0, 1e-3);
    }
}

#[test]
fn character_on_a_mesh_ramp() {
    let mut g = hero(&yard(&format!("  [StaticBody3D] Wedge\n    [CollisionShape3D] S\n      shape = \"mesh\"\n      mesh_file = \"models/wedge.glb\"\n{HERO}")));
    g.steps(20);
    hold(&mut g, "go");
    let mut top: f32 = 0.0;
    for _ in 0..100 {
        g.steps(1);
        let p = g.v3("Hero", "position");
        near(p.z, 0.0, 0.01);
        if p.x < 2.0 {
            assert!(g.yes("Hero", "on_floor"), "at {p}");
        }
        top = top.max(p.y);
    }
    near(top, 3.0, 0.1);
}

#[test]
fn character_on_a_lift_and_spring_arm() {
    let mut g = hero(&yard(&format!("  [AnimatableBody3D] Lift\n    position = [-5, 0.1, 0]\n    [CollisionShape3D] S\n      size = [2, 0.2, 2]\n  [StaticBody3D] Back\n    position = [-5, 5, 4]\n    [CollisionShape3D] S\n      size = [20, 20, 1]\n{}    [SpringArm3D] Arm\n      spring_length = 5\n      [Camera3D] Cam\n", HERO.replace("1.05", "1.25"))));
    g.steps(20);
    let before = g.v3("Hero", "position");
    g.run("Lift", "tween", &["position".into(), vec3(-2.0, 3.0, 0.5).into(), 1.0.into()]);
    for _ in 0..60 {
        g.steps(1);
        assert!(g.yes("Hero", "on_floor"));
    }
    near((g.v3("Hero", "position") - before).distance(vec3(3.0, 2.9, 0.5)), 0.0, 0.01);
    // Shortened by the wall behind.
    let len = g.prop("Hero/Arm", "hit_length").as_f32();
    let margin = g.prop("Hero/Arm", "margin").as_f32();
    near(len, 3.5 - 0.5 - margin, 0.02);
    near(g.v3("Hero/Arm/Cam", "position").z, len, 1e-4);
    g.same_future(60);
}

#[test]
fn navigation_over_ground_with_steps() {
    let mut g = game(&yard("
  [StaticBody3D] Wall
    position = [0, 1, 2]
    [CollisionShape3D] S
      size = [1, 2, 16]
  [StaticBody3D] Curb
    position = [6, 0.1, 0]
    [CollisionShape3D] S
      size = [4, 0.2, 4]
  [StaticBody3D] Table
    position = [12, 1, 0]
    [CollisionShape3D] S
      size = [4, 2, 4]
  [CharacterBody3D] Bug
    script = \"Bot\"
    position = [-5, 1.01, 0]
    step_height = 0.4
    [CollisionShape3D] S
      shape = \"capsule\"
      radius = 0.4
    [NavigationAgent3D] Nav
"));
    g.on_tick(|w, id, dt| {
        let nav = w.find(id, "Nav").unwrap();
        let to = w.call(nav, "get_next_position", &[]).unwrap().as_vec3();
        let d = (to - w.get(id, "global_position").unwrap().as_vec3()) * vec3(1.0, 0.0, 1.0);
        let fall = w.get(id, "velocity").unwrap().as_vec3().y - 9.8 * dt;
        w.set(id, "velocity", (d.normalize_or_zero() * 5.0 + Vec3::Y * fall).into()).unwrap();
        w.call(id, "move_and_slide", &[]).unwrap();
    });
    g.put("Bug/Nav", "target_position", vec3(6.0, 0.2, 0.0));
    g.steps(2);
    let path: Vec<Vec3> = g.prop("Bug/Nav", "path").as_list().iter().map(|v| v.as_vec3()).collect();
    assert!(path.len() >= 2 && path.len() < 9, "{path:?}");
    near(path.last().unwrap().y, 0.2, 0.01);
    assert!(path.iter().any(|p| p.z < -6.4), "around the short end: {path:?}");
    let mut arrived = false;
    for _ in 0..400 {
        g.steps(1);
        arrived |= g.signals().contains(&"Nav.target_reached()".into());
    }
    assert!(arrived, "{} {path:?}", g.v3("Bug", "position"));
    // The table is too high to climb.
    g.put("Bug/Nav", "target_position", vec3(12.0, 2.0, 0.0));
    assert!(!g.run("Bug/Nav", "is_target_reachable", &[]).as_bool());
    let p = g.ask("physics3d.find_path", &[vec3(-5.0, 0.0, 0.0).into(), vec3(5.0, 0.0, -9.0).into()]);
    assert_eq!(p.as_list().len(), 2, "{:?}", p.to_json());
    g.no_errors();
}

#[test]
fn mouse_picking() {
    let mut g = game("
[Node3D] Level
  [Camera3D] Cam
    position = [0, 0, 10]
  [Area3D] Front
    position = [0, 0, 2]
    input_pickable = true
    [CollisionShape3D] S
  [Area3D] Behind
    input_pickable = true
    [CollisionShape3D] S
      size = [3, 3, 1]
  [StaticBody3D] Glass
    position = [0, 0, 5]
    [CollisionShape3D] S
      size = [9, 9, 0.1]
");
    let win = g.settings.window.clone();
    let mid = vec2(win.width as f32, win.height as f32) / 2.0;
    g.steps(1);
    g.signals();
    let mouse = |g: &mut Game, x: f32, y: f32| {
        g.w.step(vec![InputEvent::MouseMove { x, y, dx: 0.0, dy: 0.0 }]);
        g.signals()
    };
    assert_eq!(mouse(&mut g, mid.x, mid.y), ["Front.mouse_entered()"]);
    // One metre at ten metres distance, up and right.
    let px = mid.y / (37.5f32.to_radians().tan() * 9.5);
    assert_eq!(mouse(&mut g, mid.x + px, mid.y - px), ["Front.mouse_exited()", "Behind.mouse_entered()"]);
    g.w.step(vec![InputEvent::MouseButton { button: "right".into(), pressed: true }]);
    let e = g.events.iter().find(|e| e.detail == "input_clicked").unwrap().args.clone();
    let p = Value::from_json(&e[1]).coerce(Ty::Vec3).unwrap().as_vec3();
    assert!(e[0] == "right" && p.distance(vec3(1.0, 1.0, 0.5)) < 0.01, "{p}");
}

#[test]
fn rewind_is_exact() {
    let mut s = String::from(YARD);
    for i in 0..30 {
        s += &format!("  [RigidBody3D] N{i}\n    position = [{}, {}, {}]\n    contact_monitor = true\n    [CollisionShape3D] S\n      shape = \"{}\"\n      height = 1\n", i % 3, 1 + i, i % 2, ["box", "sphere", "capsule", "cylinder", "cone"][i % 5]);
    }
    let mut g = game(&(s + HERO));
    g.on_tick(walk);
    g.same_future(30);
    g.steps(100);
    g.same_future(120);
}
