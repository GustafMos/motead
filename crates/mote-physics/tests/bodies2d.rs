mod common;
use common::*;

const PILE: &str = "
[Node2D] Level
  [StaticBody2D] Floor
    position = [0, 100]
    [CollisionShape2D] S
      size = [2000, 20]
  [RigidBody2D] A
    position = [0, 0]
    contact_monitor = true
    [CollisionShape2D] S
    [Node2D] Hat
      position = [0, -20]
  [RigidBody2D] B
    position = [2, -60]
    [CollisionShape2D] S
";

#[test]
fn boxes_fall_stack_and_sleep() {
    let mut g = game(PILE);
    g.steps(10);
    near(g.v2("A", "position").y, 980.0 / 36.0 / 2.0, 0.5);
    near(g.v2("A", "linear_velocity").y, 980.0 / 6.0, 0.5);
    g.steps(290);
    near(g.v2("A", "position").y, 74.0, 0.6);
    near(g.v2("B", "position").y, 42.0, 1.2);
    near(g.prop("B", "rotation").as_f32(), 0.0, 0.01);
    near(g.v2("A/Hat", "global_position").y, 54.0, 0.7);
    assert!(g.yes("A", "sleeping") && g.yes("B", "sleeping"));
    assert_eq!(g.signals().iter().filter(|s| s.starts_with("A.body")).cloned().collect::<Vec<_>>(), ["A.body_entered(Floor)", "A.body_entered(B)"]);
    // Sleeping bodies are left alone, and wake when their support goes.
    let rev = g.node(g.at("B")).rev;
    g.steps(5);
    assert_eq!(g.node(g.at("B")).rev, rev);
    let a = g.at("A");
    g.queue_free(a);
    g.steps(60);
    near(g.v2("B", "position").y, 74.0, 0.6);
    g.no_errors();
}

#[test]
fn moving_or_removing_the_floor_wakes_bodies() {
    for how in 0..4 {
        let mut g = game(PILE);
        g.steps(200);
        assert!(g.yes("B", "sleeping"));
        match how {
            0 => g.put("Floor", "position", vec2(0.0, 300.0)),
            1 => g.put("Floor/S", "disabled", true),
            2 => {
                g.put("Floor", "collision_layer", 0i64);
                g.put("Floor", "collision_mask", 0i64);
            }
            _ => g.put("A", "linear_velocity", vec2(0.0, -200.0)),
        }
        g.steps(if how == 3 { 5 } else { 20 });
        assert!((g.v2("A", "position").y - 74.0).abs() > 2.0, "case {how}: {}", g.v2("A", "position"));
    }
}

#[test]
fn bounce_friction_mass_and_damping() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Floor
    position = [0, 110]
    [CollisionShape2D] S
      size = [4000, 20]
  [RigidBody2D] Ball
    bounce = 0.8
    [CollisionShape2D] S
      shape = \"circle\"
      radius = 10
  [RigidBody2D] Slider
    position = [200, 90]
    friction = 0.5
    linear_velocity = [300, 0]
    lock_rotation = true
    [CollisionShape2D] S
      size = [20, 20]
  [RigidBody2D] Damped
    position = [0, -500]
    gravity_scale = 0
    linear_damp = 2
    linear_velocity = [100, 0]
    [CollisionShape2D] S
  [RigidBody2D] Heavy
    position = [500, -500]
    gravity_scale = 0
    mass = 10
    [CollisionShape2D] S
");
    g.run("Heavy", "apply_impulse", &[vec2(1000.0, 0.0).into()]);
    let mut top: f32 = 90.0;
    let mut fell = false;
    for _ in 0..90 {
        g.steps(1);
        let v = g.v2("Ball", "linear_velocity").y;
        fell |= v < -10.0;
        if fell {
            top = top.min(g.v2("Ball", "position").y);
        }
    }
    // Rises to e^2 of the height.
    near(top, 90.0 - 90.0 * 0.64, 6.0);
    // Stops after v^2 / (2 mu g).
    near(g.v2("Slider", "position").x, 200.0 + 300.0 * 300.0 / (2.0 * 0.5 * 980.0), 5.0);
    near(g.v2("Damped", "linear_velocity").x, 100.0 * (-3.0f32).exp(), 1.0);
    near(g.v2("Heavy", "linear_velocity").x, 100.0, 0.01);
    near(g.v2("Heavy", "position").x, 500.0 + 150.0, 0.5);
}

#[test]
fn impulses_with_offset_and_forces() {
    let mut g = game("
[Node2D] Level
  [RigidBody2D] A
    gravity_scale = 0
    [CollisionShape2D] S
      size = [60, 60]
");
    // I = m (w^2 + h^2) / 12 = 600.
    g.run("A", "apply_impulse", &[vec2(0.0, 100.0).into(), vec2(30.0, 0.0).into()]);
    near(g.prop("A", "angular_velocity").as_f32(), 5.0, 0.01);
    near(g.v2("A", "linear_velocity").y, 100.0, 0.01);
    g.run("A", "apply_torque_impulse", &[Value::from(-3000.0)]);
    near(g.prop("A", "angular_velocity").as_f32(), 0.0, 0.01);
    g.on_tick(|_, _, _| {});
    for _ in 0..60 {
        g.run("A", "apply_force", &[vec2(60.0, 0.0).into()]);
        g.steps(1);
    }
    near(g.v2("A", "linear_velocity").x, 60.0, 0.1);
    g.steps(10);
    near(g.v2("A", "linear_velocity").x, 60.0, 0.1);
}

#[test]
fn layers_and_masks() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Floor
    position = [0, 100]
    collision_layer = 2
    collision_mask = 0
    [CollisionShape2D] S
      size = [2000, 20]
  [RigidBody2D] Sees
    collision_layer = 1
    collision_mask = 2
    [CollisionShape2D] S
  [RigidBody2D] Ghost
    position = [100, 0]
    collision_mask = 1
    [CollisionShape2D] S
  [StaticBody2D] Watcher
    position = [200, 100]
    collision_layer = 0
    collision_mask = 4
    [CollisionShape2D] S
      size = [50, 20]
  [RigidBody2D] Seen
    position = [200, 0]
    collision_layer = 4
    collision_mask = 0
    [CollisionShape2D] S
");
    g.steps(120);
    near(g.v2("Sees", "position").y, 74.0, 0.6);
    assert!(g.v2("Ghost", "position").y > 300.0);
    near(g.v2("Seen", "position").y, 74.0, 0.6);
}

#[test]
fn freeze_ccd_teleport_and_reparent() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Wall
    position = [500, 0]
    [CollisionShape2D] S
      size = [4, 1000]
  [RigidBody2D] Bullet
    gravity_scale = 0
    continuous_cd = true
    linear_velocity = [20000, 0]
    [CollisionShape2D] S
      shape = \"circle\"
      radius = 4
  [RigidBody2D] Frozen
    position = [0, 300]
    freeze = true
    [CollisionShape2D] S
  [Node2D] Room
    position = [1000, 0]
");
    g.steps(20);
    assert!(g.v2("Bullet", "position").x < 500.0, "{}", g.v2("Bullet", "position"));
    assert_eq!(g.v2("Frozen", "position"), vec2(0.0, 300.0));
    g.put("Frozen", "freeze", false);
    g.steps(30);
    assert!(g.v2("Frozen", "position").y > 350.0);
    g.put("Frozen", "position", vec2(-300.0, -900.0));
    g.steps(1);
    near(g.v2("Frozen", "position").x, -300.0, 0.01);
    near(g.v2("Frozen", "position").y, -900.0, 12.0);
    let (f, room) = (g.at("Frozen"), g.at("Room"));
    g.reparent(f, room, true).unwrap();
    let before = g.v2("Room/Frozen", "position");
    near(before.x, -1300.0, 0.01);
    g.steps(10);
    assert!(g.v2("Room/Frozen", "position").y > before.y + 50.0);
}

#[test]
fn compound_scaled_and_nested_shapes() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Floor
    position = [0, 100]
    [CollisionShape2D] S
      shape = \"segment\"
      points = [[-500, 0], [500, 0]]
  [RigidBody2D] Table
    scale = [2, 2]
    [Node2D] Legs
      position = [0, 10]
      [CollisionShape2D] L
        position = [-20, 0]
        size = [4, 20]
      [CollisionShape2D] R
        position = [20, 0]
        size = [4, 20]
    [CollisionShape2D] Top
      size = [44, 4]
  [RigidBody2D] Hexagon
    position = [300, 0]
    [CollisionShape2D] S
      shape = \"polygon\"
      points = [[-20, 0], [-10, -17], [10, -17], [20, 0], [10, 17], [-10, 17]]
  [RigidBody2D] Pill
    position = [-300, 0]
    rotation_degrees = 90
    [CollisionShape2D] S
      shape = \"capsule\"
      size = [20, 60]
");
    g.steps(200);
    near(g.v2("Table", "position").y, 60.0, 0.6);
    near(g.prop("Table", "rotation").as_f32(), 0.0, 0.01);
    near(g.v2("Hexagon", "position").y, 83.0, 0.6);
    near(g.v2("Pill", "position").y, 90.0, 0.6);
    assert_eq!(g.v2("Table", "scale"), vec2(2.0, 2.0));
    // A leg taken away at run time: the table tips over.
    let l = g.at("Table/Legs/L");
    g.queue_free(l);
    g.steps(60);
    assert!(g.prop("Table", "rotation").as_f32().abs() > 0.1);
}

#[test]
fn one_way_platform_and_conveyor() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Thin
    position = [0, 100]
    one_way = true
    [CollisionShape2D] S
      size = [200, 10]
  [RigidBody2D] Up
    position = [0, 200]
    linear_velocity = [0, -700]
    lock_rotation = true
    [CollisionShape2D] S
  [StaticBody2D] Belt
    position = [600, 100]
    constant_linear_velocity = [80, 0]
    [CollisionShape2D] S
      size = [800, 20]
  [RigidBody2D] Box
    position = [300, 70]
    lock_rotation = true
    [CollisionShape2D] S
");
    let mut top: f32 = 200.0;
    for _ in 0..150 {
        g.steps(1);
        top = top.min(g.v2("Up", "position").y);
    }
    near(top, 200.0 - 700.0 * 700.0 / 2.0 / 980.0, 8.0);
    near(g.v2("Up", "position").y, 79.0, 0.6);
    near(g.v2("Box", "linear_velocity").x, 80.0, 2.0);
}

#[test]
fn animatable_pushes_and_carries() {
    let mut g = game("
[Node2D] Level
  [AnimatableBody2D] Lift
    position = [0, 100]
    [CollisionShape2D] S
      size = [100, 20]
  [RigidBody2D] Box
    position = [0, 74]
    [CollisionShape2D] S
");
    g.steps(5);
    let lift = g.at("Lift");
    g.call(lift, "tween", &["position".into(), vec2(100.0, 0.0).into(), 1.0.into()]).unwrap();
    g.steps(100);
    near(g.v2("Lift", "position").y, 0.0, 0.01);
    near(g.v2("Box", "position").y, -26.0, 1.0);
    near(g.v2("Box", "position").x, 110.0, 12.0);
}

#[test]
fn joints() {
    let mut g = game("
[Node2D] Level
  [RigidBody2D] Bob
    position = [100, 0]
    [CollisionShape2D] S
      shape = \"circle\"
  [Joint2D] Pin
    node_a = \"../Bob\"
  [StaticBody2D] Post
    position = [500, 0]
  [RigidBody2D] Hung
    position = [500, 80]
    [CollisionShape2D] S
  [Joint2D] Spring
    position = [500, 0]
    kind = \"spring\"
    node_a = \"../Post\"
    node_b = \"../Hung\"
    length = 50
    stiffness = 20
    damping = 3
  [RigidBody2D] Bead
    position = [800, 0]
    linear_velocity = [100, 0]
    [CollisionShape2D] S
  [Joint2D] Groove
    position = [800, 0]
    kind = \"groove\"
    node_a = \"../Bead\"
    length = 40
  [RigidBody2D] L
    position = [1000, 0]
    [CollisionShape2D] S
  [RigidBody2D] R
    position = [1040, 0]
    [CollisionShape2D] S
  [Joint2D] Weld
    position = [1020, 0]
    kind = \"fixed\"
    node_a = \"../L\"
    node_b = \"../R\"
");
    let mut lowest: f32 = 0.0;
    for _ in 0..60 {
        g.steps(1);
        let p = g.v2("Bob", "position");
        near(p.length(), 100.0, 1.0);
        lowest = lowest.max(p.y);
    }
    near(lowest, 100.0, 1.5);
    g.steps(400);
    // Rest length plus m g / k.
    near(g.v2("Hung", "position").y, 50.0 + 980.0 / 20.0, 1.0);
    let bead = g.v2("Bead", "position");
    near(bead.x, 800.0, 0.5);
    near(bead.y, 40.0, 1.0);
    near(g.v2("L", "position").distance(g.v2("R", "position")), 40.0, 0.2);
    // Without the joint the bob falls.
    let pin = g.at("Pin");
    g.queue_free(pin);
    g.steps(60);
    assert!(g.v2("Bob", "position").length() > 200.0);
    g.no_errors();
}

#[test]
fn areas_signals_and_gravity() {
    let mut g = game("
[Node2D] Level
  [Area2D] Zone
    position = [0, 100]
    [CollisionShape2D] S
      size = [50, 50]
  [Area2D] Other
    position = [0, 120]
    [CollisionShape2D] S
      shape = \"circle\"
  [RigidBody2D] Ball
    [CollisionShape2D] S
      shape = \"circle\"
      radius = 5
  [Area2D] Water
    position = [500, 0]
    gravity_space_override = \"replace\"
    gravity = [0, -100]
    [CollisionShape2D] S
      size = [300, 3000]
  [RigidBody2D] Fish
    position = [500, 0]
    [CollisionShape2D] S
  [Area2D] Deaf
    position = [0, 100]
    monitoring = false
    monitorable = false
    [CollisionShape2D] S
");
    g.steps(1);
    let mut s = g.signals();
    s.sort();
    assert_eq!(s, ["Other.area_entered(Zone)", "Water.body_entered(Fish)", "Zone.area_entered(Other)"]);
    g.steps(29);
    assert!(g.signals().contains(&"Zone.body_entered(Ball)".to_string()));
    let ball = g.at("Ball");
    assert_eq!(g.run("Zone", "get_overlapping_bodies", &[]).as_list(), [Value::Node(ball)]);
    assert!(g.run("Zone", "overlaps", &[ball.into()]).as_bool());
    g.steps(30);
    assert!(g.signals().contains(&"Zone.body_exited(Ball)".to_string()));
    // Areas work from the tick after the one in which they are entered.
    near(g.v2("Fish", "linear_velocity").y, -100.0 + 1080.0 / 60.0, 1.0);
    // Freed and disabled things leave.
    let fish = g.at("Fish");
    g.queue_free(fish);
    g.put("Other/S", "disabled", true);
    g.steps(2);
    let s = g.signals();
    assert!(s.iter().any(|s| s.starts_with("Water.body_exited")) && s.contains(&"Zone.area_exited(Other)".to_string()), "{s:?}");
}

#[test]
fn rays_and_global_queries() {
    let mut g = game("
[Node2D] Level
  [StaticBody2D] Wall
    position = [200, 0]
    collision_layer = 2
    [CollisionShape2D] S
      size = [20, 100]
  [CharacterBody2D] Eye
    [CollisionShape2D] S
    [RayCast2D] Ray
      target_position = [300, 0]
      collision_mask = 3
");
    g.steps(1);
    assert!(g.yes("Eye/Ray", "colliding"));
    let wall = g.at("Wall");
    assert_eq!(g.prop("Eye/Ray", "collider").as_node(), wall);
    near(g.v2("Eye/Ray", "collision_point").x, 190.0, 0.01);
    assert_eq!(g.v2("Eye/Ray", "collision_normal"), vec2(-1.0, 0.0));
    g.put("Eye", "position", vec2(0.0, 200.0));
    assert!(!g.run("Eye/Ray", "force_update", &[]).as_bool());
    let hit = g.ask("physics2d.raycast", &[vec2(0.0, 0.0).into(), vec2(400.0, 0.0).into()]);
    assert_eq!(hit.field("collider").as_node(), wall);
    near(hit.field("distance").as_f32(), 190.0, 0.01);
    assert_eq!(g.ask("physics2d.raycast", &[vec2(0.0, 0.0).into(), vec2(400.0, 0.0).into(), 1i64.into()]), Value::Nil);
    assert_eq!(g.ask("physics2d.raycast", &[vec2(0.0, 0.0).into(), vec2(400.0, 0.0).into(), 2i64.into(), vec![Value::Node(wall)].into()]), Value::Nil);
    assert_eq!(g.ask("physics2d.point", &[vec2(205.0, 40.0).into()]).as_list(), [Value::Node(wall)]);
    assert_eq!(g.ask("physics2d.shape_overlap", &["circle".into(), vec2(180.0, 0.0).into(), vec2(24.0, 0.0).into()]).as_list().len(), 1);
    assert_eq!(g.ask("physics2d.shape_overlap", &["rect".into(), vec2(180.0, 0.0).into(), vec2(18.0, 18.0).into()]).as_list().len(), 0);
    let e = g.call_global("physics2d.shape_overlap", &["blob".into(), vec2(0.0, 0.0).into(), vec2(1.0, 1.0).into()]).unwrap_err();
    assert!(e.contains("rect or circle"), "{e}");
}

#[test]
fn spawning_and_freeing_inside_signals() {
    let mut g = game("
[Node2D] Level
  script = \"Bot\"
  [StaticBody2D] Floor
    position = [0, 100]
    [CollisionShape2D] S
      size = [2000, 20]
  [Area2D] Coin
    position = [0, 60]
    on body_entered -> ...OnCoin
    [CollisionShape2D] S
  [RigidBody2D] Ball
    contact_monitor = true
    on body_entered -> ...OnLand
    [CollisionShape2D] S
      shape = \"circle\"
      radius = 8
");
    g.on_hit(|w, me, method, args| {
        assert!(w.alive(args[0].as_node()));
        if method == "OnCoin" {
            let coin = w.find(me, "Coin").unwrap();
            w.free_now(coin);
            let b = w.create("RigidBody2D", "New", me).unwrap();
            w.set(b, "position", vec2(200.0, 0.0).into()).unwrap();
            w.create("CollisionShape2D", "S", b).unwrap();
        } else {
            let ball = w.find(me, "Ball").unwrap();
            w.queue_free(ball);
        }
    });
    g.steps(100);
    g.no_errors();
    assert!(g.w.find(g.scene_root(), "Coin").is_none() && g.w.find(g.scene_root(), "Ball").is_none());
    near(g.v2("New", "position").y, 74.0, 0.6);
}

#[test]
fn disabled_and_paused_nodes_stop() {
    let mut g = game(PILE);
    g.steps(5);
    let a = g.v2("A", "position");
    g.put("A", "process_mode", "disabled");
    g.steps(20);
    assert_eq!(g.v2("A", "position"), a);
    g.put("A", "process_mode", "inherit");
    g.steps(20);
    assert!(g.v2("A", "position").y > a.y + 20.0);
}

#[test]
fn nodes_outside_the_tree_do_not_collide() {
    let mut g = game(PILE);
    let (level, floor) = (g.scene_root(), g.at("Floor"));
    g.steps(60);
    g.w.remove_child(level, floor).unwrap();
    g.steps(30);
    assert!(g.v2("A", "position").y > 90.0, "{} {}", g.v2("A", "position"), g.yes("A", "sleeping"));
    let orphan = g.w.create_orphan("RigidBody2D", "Orphan").unwrap();
    let shape = g.w.create_orphan("CollisionShape2D", "S").unwrap();
    g.w.add_child(orphan, shape).unwrap();
    g.steps(5);
    assert_eq!(g.get(orphan, "position").unwrap().as_vec2(), Vec2::ZERO);
    g.w.add_child(level, orphan).unwrap();
    g.w.add_child(level, floor).unwrap();
    g.steps(120);
    near(g.v2("Orphan", "position").y, 74.0, 1.0);
}

#[test]
fn rewind_is_exact() {
    let mut boxes = String::from(PILE);
    for i in 0..40i64 {
        boxes += &format!("  [RigidBody2D] N{i}\n    position = [{}, {}]\n    contact_monitor = true\n    [CollisionShape2D] S\n      shape = \"{}\"\n", i % 5 * 20, -100 - i * 25, ["rect", "circle"][i as usize % 2]);
    }
    boxes += "  [Area2D] Zone\n    [CollisionShape2D] S\n      size = [100, 100]\n  [Joint2D] J\n    node_a = \"../N1\"\n    node_b = \"../N2\"\n";
    let mut g = game(&boxes);
    g.same_future(30);
    g.steps(60);
    g.same_future(120);
    g.steps(400);
    g.same_future(60);
    // Into a new world, too.
    let save = g.save_snapshot();
    let mut other = game(&boxes);
    other.load_snapshot(&save).unwrap();
    for _ in 0..60 {
        g.steps(1);
        other.steps(1);
        assert_eq!(g.state_hash(), other.state_hash());
    }
}
