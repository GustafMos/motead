//! Random edits of random scenes: nothing may panic, report nonsense or break a rewind.
mod common;
use common::*;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (self.0 >> 33) % n
    }
    fn at(&mut self, d3: bool) -> Value {
        let mut r = || self.roll(200) as f32 - 100.0;
        if d3 { (vec3(r(), r(), r()) * 0.05).into() } else { vec2(r(), r()).into() }
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> Option<T> {
        (!v.is_empty()).then(|| v[self.roll(v.len() as u64) as usize])
    }
}

fn chaos(d3: bool, seed: u64) {
    let d = if d3 { "3D" } else { "2D" };
    let mut g = game(&format!("[Node{d}] Level\n  [StaticBody{d}] Floor\n    position = {}\n    [CollisionShape{d}] S\n      size = {}\n", if d3 { "[0, -6, 0]" } else { "[0, 120]" }, if d3 { "[40, 1, 40]" } else { "[2000, 20]" }));
    let root = g.scene_root();
    let mut dice = Dice(seed);
    let kinds = ["StaticBody", "AnimatableBody", "RigidBody", "RigidBody", "RigidBody", "CharacterBody", "Area", "Node", "Joint", "RayCast", "NavigationAgent", "SpringArm"];
    let shapes: &[&str] = if d3 { &["box", "sphere", "capsule", "cylinder", "cone"] } else { &["rect", "circle", "capsule"] };
    let nodes = |w: &World| w.subtree(root).into_iter().skip(3).collect::<Vec<_>>();
    for turn in 0..500 {
        let w = &mut g.w;
        let all = nodes(w);
        let one = dice.pick(&all);
        match dice.roll(14) {
            0..=3 if all.len() < 80 => {
                let parent = if dice.roll(4) == 0 { one.unwrap_or(root) } else { root };
                let kind = kinds[dice.roll(if d3 { 12 } else { 11 }) as usize];
                let n = w.create(&format!("{kind}{d}"), "", parent).unwrap();
                w.set(n, "position", dice.at(d3)).unwrap();
                if kind == "Joint" {
                    let bodies: Vec<NodeId> = all.iter().copied().filter(|n| w.node(*n).node_type().name().contains("Body")).collect();
                    for p in ["node_a", "node_b"] {
                        if let Some(b) = dice.pick(&bodies) {
                            let path = w.path_of(b);
                            w.set(n, p, path.into()).unwrap();
                        }
                    }
                } else if kind.contains("Body") || kind == "Area" {
                    let s = w.create(&format!("CollisionShape{d}"), "", n).unwrap();
                    w.set(s, "shape", dice.pick(shapes).unwrap().into()).unwrap();
                    if kind == "RigidBody" {
                        w.set(n, "contact_monitor", true.into()).unwrap();
                    }
                }
                w.enter(n);
            }
            4 => {
                if let Some(n) = one {
                    if dice.roll(2) == 0 { w.free_now(n) } else { w.queue_free(n) }
                }
            }
            5 | 6 => {
                if let Some(n) = one {
                    let _ = w.set(n, "position", dice.at(d3));
                }
            }
            7 => {
                if let (Some(n), Some(p)) = (one, dice.pick(&all)) {
                    let _ = w.reparent(n, p, dice.roll(2) == 0);
                }
            }
            8 => {
                if let Some(n) = one {
                    let on = ["disabled", "inherit"][dice.roll(2) as usize];
                    w.set(n, "process_mode", on.into()).unwrap();
                }
            }
            9 => {
                if let Some(n) = one {
                    let _ = w.set(n, "scale", if d3 { Vec3::splat(0.5 + dice.roll(3) as f32 * 0.5).into() } else { Vec2::splat(0.5 + dice.roll(3) as f32 * 0.5).into() });
                }
            }
            10 => {
                if let Some(n) = one {
                    let _ = w.set(n, "freeze", (dice.roll(2) == 0).into());
                    let _ = w.set(n, "one_way", (dice.roll(2) == 0).into());
                    let _ = w.set(n, "collision_layer", (dice.roll(4) as i64).into());
                    let _ = w.set(n, "target_position", dice.at(d3));
                }
            }
            _ => {}
        }
        for n in nodes(&g.w) {
            let ty = g.w.node(n).node_type().name();
            if ty.starts_with("Character") {
                g.w.set(n, "velocity", dice.at(d3)).unwrap();
                g.w.call(n, "move_and_slide", &[]).unwrap();
            } else if ty.starts_with("Navigation") && turn % 5 == 0 {
                g.w.call(n, "get_next_position", &[]).unwrap();
            }
        }
        g.steps(1);
        if turn % 50 == 49 {
            g.same_future(8);
        }
    }
    for n in g.w.subtree(root) {
        if let Some(x) = g.w.get(n, "position") {
            assert!(if d3 { x.as_vec3().is_finite() } else { x.as_vec2().is_finite() }, "{} seed {seed}", g.w.path_of(n));
        }
    }
    // Joints without bodies are the only thing to complain about.
    let odd: Vec<String> = g.errors().into_iter().filter(|e| !e.contains("node_a") && !e.contains("node_b")).collect();
    assert_eq!(odd, Vec::<String>::new(), "seed {seed}");
}

#[test]
fn chaos_2d() {
    (0..10).for_each(|s| chaos(false, s));
}
#[test]
fn chaos_3d() {
    (0..10).for_each(|s| chaos(true, s));
}
