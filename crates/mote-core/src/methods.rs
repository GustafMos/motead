//! Built-in node methods and the core global functions. Arguments arrive checked and complete
//! (see `sig.rs`), so `a[0]` is always present and typed.

use crate::anim;
use crate::nodes::{self, AnimatedSprite2D as AS, AnimationPlayer as AP, Camera2D as C2, Camera3D as C3, TileMapLayer as TM, Timer as T};
use crate::value::{NodeId, Value};
use crate::world::{Args, CallResult, GlobalDef, World};
use crate::glam;
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use std::collections::BTreeMap;

pub static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "tree.change_scene", sig: "(path: Asset)", doc: "Replace the main scene at the end of this tick." },
    GlobalDef { name: "tree.reload_scene", sig: "()", doc: "Start the main scene again at the end of this tick." },
    GlobalDef { name: "tree.instantiate", sig: "(scene: Asset, parent: Node, props: Map = {}, name: Str = \"\") -> Node", doc: "Create a scene under a node and start it." },
    GlobalDef { name: "tree.create", sig: "(type: Str, parent: Node, props: Map = {}, name: Str = \"\") -> Node", doc: "Create a single node and start it." },
    GlobalDef { name: "tree.reparent", sig: "(node: Node, parent: Node, keep_global: Bool = true)", doc: "Move a node under another parent." },
    GlobalDef { name: "tree.move_child", sig: "(node: Node, index: Int)", doc: "Change the position among siblings." },
    GlobalDef { name: "tree.set_paused", sig: "(paused: Bool)", doc: "Pause or resume the game." },
    GlobalDef { name: "tree.is_paused", sig: "() -> Bool", doc: "Is the game paused?" },
    GlobalDef { name: "tree.set_time_scale", sig: "(scale: Float)", doc: "Slow motion below 1, fast forward above." },
    GlobalDef { name: "tree.set_detail", sig: "(level: Int)", doc: "How much of the 3D picture is drawn: 0 everything, 4 the least; -1 (the default) as the computer allows." },
    GlobalDef { name: "tree.switch_fullscreen", sig: "()", doc: "From a window to the full screen or back, as F11 does. The next start remembers it. Without a window nothing happens." },
    GlobalDef { name: "tree.expect_load", sig: "()", doc: "Say that the player is about to wait, for a new world or a long way: if pictures then stop coming, the loading screen covers it. Changing scenes and loading a saved game say so by themselves." },
    GlobalDef { name: "display.screens", sig: "() -> List", doc: "The screens of this computer from left to right, each with name, width, height, hertz and main. It looks again with every call, so what was plugged in shows a moment later. Empty without a window. Like everything of `display` it differs between computers: only for a settings page, never for the rules of a game." },
    GlobalDef { name: "display.get_screen", sig: "() -> Str", doc: "The name of the chosen screen, also while it is unplugged. Empty: where the system puts the window." },
    GlobalDef { name: "display.set_screen", sig: "(name: Str)", doc: "Move the window to a screen. The next start remembers it, as with everything of `display`. While it is unplugged the window is where the system puts it." },
    GlobalDef { name: "display.is_fullscreen", sig: "() -> Bool", doc: "Does the window fill the screen?" },
    GlobalDef { name: "display.set_fullscreen", sig: "(on: Bool)", doc: "Fill the screen, or go back to a window." },
    GlobalDef { name: "display.get_vsync", sig: "() -> Bool", doc: "Does each picture wait for the screen?" },
    GlobalDef { name: "display.set_vsync", sig: "(on: Bool)", doc: "Wait for the screen with each picture. Off, there may be more pictures than it shows, and torn ones." },
    GlobalDef { name: "display.get_max_fps", sig: "() -> Int", doc: "The most pictures a second, 0 without a limit." },
    GlobalDef { name: "display.set_max_fps", sig: "(limit: Int)", doc: "Draw no more pictures a second than this, 20 or more, which keeps a computer cool and quiet. 0: no limit." },
    GlobalDef { name: "display.on_battery", sig: "() -> Bool", doc: "Does the computer run on its battery now? False where that cannot be told." },
    GlobalDef { name: "display.get_battery_saver", sig: "() -> Bool", doc: "Is less drawn on battery?" },
    GlobalDef { name: "display.set_battery_saver", sig: "(on: Bool)", doc: "While the computer runs on its battery, draw at most 30 pictures a second and at least two levels less of the 3D picture. On by default." },
    GlobalDef { name: "display.set_still", sig: "(on: Bool)", doc: "While the game is paused, keep the 3D picture instead of drawing it anew, for a menu that lies over it: a computer then rests. It is still drawn when the camera moves, and once every 30 pictures." },
    GlobalDef { name: "display.take_picture", sig: "(aspect: Float = 0, height: Int = 2160)", doc: "Keep a picture of the 3D world without the interface, drawn anew with everything and this many pixels high, as a PNG in the player's folder for pictures, under the title of the game. It shows what the window shows; with an `aspect` (width by height) it is cut from the middle. It takes a moment: see `display.pictures_taken`. Only a window on a desktop does this, elsewhere nothing comes." },
    GlobalDef { name: "display.pictures_taken", sig: "() -> Map", doc: "`count` of finished pictures since the start, and of the last one its `file`, or an `error`." },
    GlobalDef { name: "tree.quit", sig: "()", doc: "Close the game." },
    GlobalDef { name: "tree.group", sig: "(name: Str) -> List", doc: "Nodes of a group in tree order." },
    GlobalDef { name: "tree.call_group", sig: "(group: Str, method: Str, args: List = [])", doc: "Call a method on every node of a group." },
    GlobalDef { name: "random.float", sig: "(min: Float = 0, max: Float = 1) -> Float", doc: "Random number. Repeats exactly for the same seed and input." },
    GlobalDef { name: "random.int", sig: "(min: Int, max: Int) -> Int", doc: "Random whole number, both ends included." },
    GlobalDef { name: "random.seed", sig: "(seed: Int)", doc: "Restart the random sequence." },
    GlobalDef { name: "save.write", sig: "(slot: Str = \"quick\", title: Str = \"\", data: Map = {})", doc: "Save the whole running game at the end of this tick. `title` and `data` are for menus, see `save.list`." },
    GlobalDef { name: "save.load", sig: "(slot: Str = \"quick\") -> Bool", doc: "Continue a saved game at the end of this tick. False when there is none of this name." },
    GlobalDef { name: "save.problem", sig: "() -> Str", doc: "Why writing the last saved game failed, for example because the disk is full. Empty when all is well. The file is written in the background, so ask a second after `save.write`; a player's release shows no message of its own." },
    GlobalDef { name: "save.exists", sig: "(slot: Str = \"quick\") -> Bool", doc: "Is there a saved game of this name?" },
    GlobalDef { name: "save.delete", sig: "(slot: Str = \"quick\")", doc: "Delete a saved game." },
    GlobalDef { name: "save.list", sig: "() -> List", doc: "Saved games, newest first, each with slot, title, data, scene, version, seconds (game time) and date (seconds since 1970)." },
    GlobalDef { name: "user_data.get", sig: "(key: Str, fallback: Any = null) -> Any", doc: "Value kept outside of saved games, for options, unlocks and high scores." },
    GlobalDef { name: "user_data.set", sig: "(key: Str, value: Any)", doc: "Keep a value after the game is closed, whichever saved game is loaded. Null removes it." },
    GlobalDef { name: "input.rebind", sig: "(action: Str, sources: List = [])", doc: "Give an action other keys, such as `key:W` or `pad:south`, for an options menu. Kept in the user data; an empty list returns to the project's keys." },
    GlobalDef { name: "input.bindings", sig: "(action: Str) -> List", doc: "Keys and buttons of an action, such as `key:Space`." },
    GlobalDef { name: "input.capture_mouse", sig: "(on: Bool)", doc: "Hide and lock the mouse, for first person cameras." },
];

/// Implementation of declared methods in the core. `None` means a module has it.
pub(crate) fn call(w: &mut World, id: NodeId, method: &str, args: Args) -> Option<CallResult> {
    let ty = w.node(id).node_type();
    let def = ty.methods.iter().rev().find(|m| m.name == method)?;
    let a = match crate::sig::bind(method, def.sig, args) {
        Ok(a) => a,
        Err(e) => return Some(Err(e)),
    };
    let nil = Some(Ok(Value::Nil));
    match method {
        "queue_free" => {
            w.queue_free(id);
            return nil;
        }
        "add_child" => return Some(w.add_child(id, a[0].as_node()).map(|_| Value::Nil)),
        "remove_child" => return Some(w.remove_child(id, a[0].as_node()).map(|_| Value::Nil)),
        "set" => return Some(w.set(id, a[0].as_str(), a[1].clone()).map(|_| Value::Nil)),
        "add_to_group" => {
            if !w.in_group(id, a[0].as_str()) {
                let mut g = w.node(id).v(nodes::Node::groups).as_list().to_vec();
                g.push(a[0].clone());
                w.put(id, nodes::Node::groups, g);
            }
            return nil;
        }
        "remove_from_group" => {
            let g: Vec<Value> = w.node(id).v(nodes::Node::groups).as_list().iter().filter(|x| **x != a[0]).cloned().collect();
            w.put(id, nodes::Node::groups, g);
            return nil;
        }
        "tween" => return Some(anim::start_tween(w, id, &a)),
        "stop_tweens" => {
            let p = a[0].as_str();
            w.tweens.retain(|t| t.node != id || !(p.is_empty() || &*t.prop == p));
            return nil;
        }
        "show" | "hide" => {
            let p = ty.prop("visible")?;
            w.put(id, p, method == "show");
            return nil;
        }
        _ => {}
    }
    let is = |t| w.node(id).is(t);
    if is(T::ID) {
        match method {
            "start" => {
                if a[0].as_f64() > 0.0 {
                    w.put(id, T::wait_time, a[0].clone());
                }
                let t = w.node(id).f64(T::wait_time);
                w.put(id, T::time_left, t);
                w.put(id, T::running, true);
            }
            "stop" => {
                w.put(id, T::running, false);
                w.put(id, T::time_left, 0.0);
            }
            _ => return None,
        }
        return nil;
    }
    if is(AP::ID) {
        match method {
            "play" => return Some(anim::play(w, id, &a)),
            "queue" => {
                if !w.node(id).bool(AP::playing) {
                    return Some(anim::play(w, id, &[a[0].clone(), (-1.0).into(), 1.0.into(), false.into()]));
                }
                let mut q = w.node(id).v(AP::queue_list).as_list().to_vec();
                q.push(a[0].clone());
                w.put(id, AP::queue_list, q);
            }
            "stop" => {
                w.put(id, AP::playing, false);
                w.put(id, AP::queue_list, Vec::<Value>::new());
            }
            "seek" => {
                w.put(id, AP::current_position, a[0].clone());
                anim::apply_pose(w, id, None);
            }
            _ => return None,
        }
        return nil;
    }
    if is(AS::ID) {
        match method {
            "play" => {
                let name = a[0].as_str();
                if !name.is_empty() {
                    let lib = match w.resource(id, AS::sprite_frames) {
                        Ok(l) => l,
                        Err(e) => return Some(Err(e)),
                    };
                    if *lib.field(name) == Value::Nil {
                        let names: Vec<_> = lib.as_map().map(|m| m.keys().cloned().collect()).unwrap_or_default();
                        return Some(Err(format!("no animation `{name}`. Animations: {}", names.join(", "))));
                    }
                    if w.node(id).str(AS::animation) != name {
                        w.put(id, AS::animation, name);
                        w.put(id, AS::frame, 0i64);
                        w.put(id, AS::frame_progress, 0.0);
                    }
                }
                let n = w.node(id);
                let ended = !n.bool(AS::playing) && {
                    let lib = w.resource(id, AS::sprite_frames).unwrap_or_default();
                    n.i64(AS::frame) + 1 >= anim::sprite_frame_count(lib.field(n.str(AS::animation)))
                };
                if ended {
                    w.put(id, AS::frame, 0i64);
                }
                w.put(id, AS::speed_scale, a[1].clone());
                w.put(id, AS::playing, true);
            }
            "stop" => {
                w.put(id, AS::playing, false);
                w.put(id, AS::frame, 0i64);
                w.put(id, AS::frame_progress, 0.0);
            }
            "pause" => w.put(id, AS::playing, false),
            _ => return None,
        }
        return nil;
    }
    if is(nodes::Node2D::ID) {
        return node2d(w, id, method, &a);
    }
    if is(nodes::Node3D::ID) {
        return node3d(w, id, method, &a);
    }
    None
}

fn node2d(w: &mut World, id: NodeId, method: &str, a: &[Value]) -> Option<CallResult> {
    let ty = w.node(id).ty;
    match method {
        "look_at" => {
            let d = a[0].as_vec2() - w.xform2(id).translation;
            let parent = w.parent_xform2(id).to_scale_angle_translation().1;
            w.put(id, nodes::Node2D::rotation, libm::atan2f(d.y, d.x) - parent);
        }
        "to_local" => return Some(Ok(w.xform2(id).inverse().transform_point2(a[0].as_vec2()).into())),
        "to_global" => return Some(Ok(w.xform2(id).transform_point2(a[0].as_vec2()).into())),
        "add_point" if ty == nodes::Line2D::ID => {
            let mut p = w.node(id).v(nodes::Line2D::points).as_list().to_vec();
            p.push(a[0].clone());
            w.put(id, nodes::Line2D::points, p);
        }
        "clear_points" if ty == nodes::Line2D::ID => w.put(id, nodes::Line2D::points, Vec::<Value>::new()),
        "sample" if ty == nodes::Path2D::ID => return Some(Ok(anim::path_sample(w, id, a[0].as_f32()).0.into())),
        "get_length" if ty == nodes::Path2D::ID => return Some(Ok(anim::path_length(w, id).into())),
        "shake" if ty == C2::ID => {
            w.put(id, C2::shake_strength, a[0].clone());
            w.put(id, C2::shake_decay, a[1].clone());
        }
        "reset_smoothing" if ty == C2::ID => {
            w.put(id, C2::initialized, false);
            anim::update_camera2(w, id, 0.0);
        }
        "restart" if ty == nodes::Particles2D::ID => {
            use nodes::Particles2D as P;
            restart(w, id, P::emitting, P::restart_count, P::start_time);
        }
        _ if ty == TM::ID => return tilemap(w, id, method, a),
        _ => return None,
    }
    Some(Ok(Value::Nil))
}

fn restart(w: &mut World, id: NodeId, emitting: usize, count: usize, start: usize) {
    let c = w.node(id).i64(count) + 1;
    let now = w.time;
    w.put(id, emitting, true);
    w.put(id, count, c);
    w.put(id, start, now);
}

/// Cell size of a tile map in pixels.
pub fn tile_size(w: &World, id: NodeId) -> Vec2 {
    let set = w.resource(id, TM::tile_set).unwrap_or_default();
    match set.field("tile_size") {
        Value::Vec2(v) if v.min_element() > 0.0 => *v,
        _ => Vec2::splat(16.0),
    }
}

/// Tile name at a cell; run-time changes win over `rows`.
pub fn tile_at(w: &World, id: NodeId, x: i64, y: i64) -> String {
    let n = w.node(id);
    if let Some(v) = n.v(TM::cells).as_map().and_then(|m| m.get(&format!("{x},{y}"))) {
        return v.as_str().into();
    }
    let o = n.vec2(TM::origin);
    let (cx, cy) = (x - o.x as i64, y - o.y as i64);
    if cx < 0 || cy < 0 {
        return String::new();
    }
    let c = n.v(TM::rows).as_list().get(cy as usize).and_then(|r| r.as_str().chars().nth(cx as usize));
    match c {
        Some(c) if c != ' ' && c != '.' => {
            let set = w.resource(id, TM::tile_set).unwrap_or_default();
            set.field("legend").field(c.encode_utf8(&mut [0; 4])).as_str().into()
        }
        _ => String::new(),
    }
}

/// All filled cells as (x, y, tile name), sorted by row, then column.
pub fn tiles(w: &World, id: NodeId) -> Vec<(i64, i64, String)> {
    let n = w.node(id);
    let set = w.resource(id, TM::tile_set).unwrap_or_default();
    let legend = set.field("legend");
    let o = n.vec2(TM::origin);
    let mut m: BTreeMap<(i64, i64), String> = BTreeMap::new();
    for (y, row) in n.v(TM::rows).as_list().iter().enumerate() {
        for (x, c) in row.as_str().chars().enumerate() {
            if c != ' ' && c != '.' {
                let name = legend.field(c.encode_utf8(&mut [0; 4])).as_str();
                if !name.is_empty() {
                    m.insert((y as i64 + o.y as i64, x as i64 + o.x as i64), name.into());
                }
            }
        }
    }
    for (k, v) in n.v(TM::cells).as_map().into_iter().flatten() {
        if let Some((x, y)) = k.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) {
            if v.as_str().is_empty() {
                m.remove(&(y, x));
            } else {
                m.insert((y, x), v.as_str().into());
            }
        }
    }
    m.into_iter().map(|((y, x), n)| (x, y, n)).collect()
}

fn tilemap(w: &mut World, id: NodeId, method: &str, a: &[Value]) -> Option<CallResult> {
    Some(Ok(match method {
        "get_cell" => tile_at(w, id, a[0].as_i64(), a[1].as_i64()).into(),
        "set_cell" => {
            let set = match w.resource(id, TM::tile_set) {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            let tile = a[2].as_str();
            if !tile.is_empty() && *set.field("tiles").field(tile) == Value::Nil {
                return Some(Err(format!("set_cell: the tile set has no tile `{tile}`")));
            }
            let mut m = w.node(id).v(TM::cells).as_map().cloned().unwrap_or_default();
            m.insert(format!("{},{}", a[0].as_i64(), a[1].as_i64()), a[2].clone());
            w.put(id, TM::cells, m);
            Value::Nil
        }
        "world_to_cell" => (w.xform2(id).inverse().transform_point2(a[0].as_vec2()) / tile_size(w, id)).floor().into(),
        "cell_to_world" => w.xform2(id).transform_point2((a[0].as_vec2() + 0.5) * tile_size(w, id)).into(),
        "get_used_cells" => {
            let want = a[0].as_str();
            tiles(w, id).into_iter().filter(|t| want.is_empty() || t.2 == want).map(|t| Vec2::new(t.0 as f32, t.1 as f32).into()).collect::<Vec<Value>>().into()
        }
        _ => return None,
    }))
}

/// View and projection of a 3D camera for a given aspect ratio (wgpu depth range 0..1).
pub fn camera3_matrices(w: &World, id: NodeId, aspect: f32) -> (Mat4, Mat4) {
    let n = w.node(id);
    let (_, rot, pos) = w.xform3(id).to_scale_rotation_translation();
    let view = Mat4::from_rotation_translation(rot, pos + rot * n.vec3(C3::shake_offset)).inverse();
    let (near, far) = (n.f32(C3::near), n.f32(C3::far));
    // The field of view belongs to the design height; a taller window shows more, as the renderer does.
    let taller = w.screen_size().y / w.settings.window.height as f32;
    let proj = if n.str(C3::projection) == "orthogonal" {
        let h = n.f32(C3::size) / 2.0 * taller;
        glam::camera::rh::proj::directx::orthographic(-h * aspect, h * aspect, -h, h, near, far)
    } else {
        glam::camera::rh::proj::directx::perspective(((n.f32(C3::fov).to_radians() / 2.0).tan() * taller).atan() * 2.0, aspect, near, far)
    };
    (view, proj)
}

fn node3d(w: &mut World, id: NodeId, method: &str, a: &[Value]) -> Option<CallResult> {
    let ty = w.node(id).ty;
    match method {
        "look_at" => {
            let g = w.xform3(id);
            let (_, _, pos) = g.to_scale_rotation_translation();
            let dir = a[0].as_vec3() - pos;
            if dir.length_squared() < 1e-12 {
                return Some(Err("look_at: the target is at the node's own position".into()));
            }
            let mut up = a[1].as_vec3().normalize_or(Vec3::Y);
            if dir.normalize().cross(up).length_squared() < 1e-6 {
                up = if up.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
            }
            let world = Quat::from_mat4(&glam::camera::rh::view::look_to_mat4(Vec3::ZERO, dir, up)).inverse();
            let parent = w.parent_xform3(id).to_scale_rotation_translation().1;
            w.put(id, nodes::Node3D::quaternion, (parent.inverse() * world).normalize());
        }
        "rotate_object_local" | "rotate_y" => {
            let q = w.node(id).v(nodes::Node3D::quaternion).as_quat();
            let r = if method == "rotate_y" { Quat::from_rotation_y(a[0].as_f32()) * q } else { q * Quat::from_axis_angle(a[0].as_vec3().normalize_or(Vec3::Y), a[1].as_f32()) };
            w.put(id, nodes::Node3D::quaternion, r.normalize());
        }
        "to_local" => return Some(Ok(w.xform3(id).inverse().transform_point3(a[0].as_vec3()).into())),
        "to_global" => return Some(Ok(w.xform3(id).transform_point3(a[0].as_vec3()).into())),
        "get_forward" => return Some(Ok((-w.xform3(id).z_axis.truncate()).normalize_or_zero().into())),
        "get_right" => return Some(Ok(w.xform3(id).x_axis.truncate().normalize_or_zero().into())),
        "restart" if ty == nodes::Particles3D::ID => {
            use nodes::Particles3D as P;
            restart(w, id, P::emitting, P::restart_count, P::start_time);
        }
        "restart" if ty == nodes::Debris3D::ID => {
            use nodes::Debris3D as D;
            let c = w.node(id).i64(D::restart_count) + 1;
            let now = w.time;
            w.put(id, D::restart_count, c);
            w.put(id, D::start_time, now);
        }
        "shake" if ty == C3::ID => {
            w.put(id, C3::shake_strength, a[0].clone());
            w.put(id, C3::shake_decay, a[1].clone());
        }
        "unproject_position" | "project_ray_origin" | "project_ray_normal" if ty == C3::ID => {
            let size = w.screen_size();
            let (view, proj) = camera3_matrices(w, id, size.x / size.y);
            if method == "unproject_position" {
                let v = view * a[0].as_vec3().extend(1.0);
                let c = proj * v;
                let p = Vec2::new(c.x, -c.y) / c.w.abs().max(1e-6);
                return Some(Ok(((p + 1.0) / 2.0 * size).extend(-v.z).into()));
            }
            let inv = (proj * view).inverse();
            let ndc = a[0].as_vec2() / size * 2.0 - 1.0;
            let at = |z: f32| {
                let p = inv * Vec4::new(ndc.x, -ndc.y, z, 1.0);
                p.truncate() / p.w
            };
            let near = at(0.0);
            return Some(Ok(if method == "project_ray_origin" { near } else { (at(1.0) - near).normalize_or_zero() }.into()));
        }
        _ => return None,
    }
    Some(Ok(Value::Nil))
}

pub(crate) fn call_global(w: &mut World, func: &str, args: Args) -> CallResult {
    let def = GLOBALS.iter().chain(crate::net::GLOBALS).find(|g| g.name == func).ok_or("unknown global")?;
    let a = crate::sig::bind(func, def.sig, args)?;
    Ok(match func {
        f if f.starts_with("save.") || f.starts_with("user_data.") => crate::saves::call_global(w, f, &a)?,
        "input.rebind" => {
            w.rebind(a[0].as_str(), a[1].as_list())?;
            Value::Nil
        }
        "input.bindings" => w.input.bindings.get(a[0].as_str()).into_iter().flatten().map(Value::from).collect::<Vec<_>>().into(),
        f if f.starts_with("net.") => crate::net::call_global(w, f, &a)?,
        "tree.change_scene" => {
            w.change_scene(a[0].as_str())?;
            Value::Nil
        }
        "tree.reload_scene" => {
            let s = w.current_scene.clone();
            w.change_scene(&s)?;
            Value::Nil
        }
        "tree.instantiate" | "tree.create" => {
            let props: Vec<(String, Value)> = a[2].as_map().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let parent = a[1].as_node();
            if !w.alive(parent) {
                return Err(format!("{func}: the parent node no longer exists"));
            }
            if func == "tree.instantiate" {
                w.instantiate(a[0].as_str(), parent, a[3].as_str(), &props)?.into()
            } else {
                let id = w.create(a[0].as_str(), a[3].as_str(), parent)?;
                let script = props.iter().find(|p| p.0 == "script").map(|p| p.1.clone());
                if let Some(s) = script {
                    w.set(id, "script", s)?;
                }
                for (k, v) in props {
                    if k != "script" && w.node(id).node_type().prop(&k).is_none() {
                        w.node_mut(id).script_props.insert(k, v);
                    } else if let Err(e) = w.set(id, &k, v) {
                        w.free_now(id);
                        return Err(e);
                    }
                }
                w.enter(id);
                id.into()
            }
        }
        "tree.reparent" => {
            w.reparent(a[0].as_node(), a[1].as_node(), a[2].as_bool())?;
            Value::Nil
        }
        "tree.move_child" => {
            let id = a[0].as_node();
            let parent = w.get_node(id).ok_or("the node no longer exists")?.parent;
            let p = w.node_mut(parent);
            p.children.retain(|c| *c != id);
            let i = (a[1].as_i64().max(0) as usize).min(p.children.len());
            p.children.insert(i, id);
            w.tree_rev += 1;
            Value::Nil
        }
        "tree.set_paused" => {
            w.paused = a[0].as_bool();
            Value::Nil
        }
        "tree.is_paused" => w.paused.into(),
        "tree.set_time_scale" => {
            if !(0.0..=100.0).contains(&a[0].as_f64()) {
                return Err("tree.set_time_scale: use 0..100".into());
            }
            w.time_scale = a[0].as_f64();
            Value::Nil
        }
        "tree.set_detail" => {
            w.detail = match a[0].as_i64() {
                -1 => None,
                n @ 0..=4 => Some(n as u8),
                _ => return Err("tree.set_detail: use 0 (everything) to 4 (the least), or -1".into()),
            };
            Value::Nil
        }
        "tree.switch_fullscreen" => {
            (w.display.fullscreen, w.display.asked) = (!w.display.fullscreen, true);
            Value::Nil
        }
        "display.screens" => {
            w.display.look = true;
            w.display.list()
        }
        "display.get_screen" => w.display.screen.as_str().into(),
        "display.is_fullscreen" => w.display.fullscreen.into(),
        "display.get_vsync" => w.display.vsync.into(),
        "display.get_max_fps" => (w.display.max_fps as i64).into(),
        "display.on_battery" => w.display.battery.into(),
        "display.set_still" => {
            w.display.still = a[0].as_bool();
            Value::Nil
        }
        "display.take_picture" => {
            let (aspect, height) = (a[0].as_f32(), a[1].as_i64());
            if !(aspect == 0.0 || (0.1..=10.0).contains(&aspect)) || !(16..=8192).contains(&height) {
                return Err("display.take_picture: use an aspect of 0.1 to 10, or 0 for the whole window, and a height of 16 to 8192".into());
            }
            w.display.picture = Some(crate::display::Wanted { aspect, height: height as u32 });
            Value::Nil
        }
        "display.pictures_taken" => {
            let t = &w.display.taken;
            Value::from_json(&serde_json::json!({"count": t.count, "file": t.file, "error": t.error}))
        }
        "display.get_battery_saver" => w.display.saver.into(),
        "display.set_screen" | "display.set_fullscreen" | "display.set_vsync" | "display.set_max_fps" | "display.set_battery_saver" => {
            let d = &mut w.display;
            match func {
                "display.set_screen" => d.screen = a[0].as_str().lines().next().unwrap_or("").into(),
                "display.set_fullscreen" => d.fullscreen = a[0].as_bool(),
                "display.set_vsync" => d.vsync = a[0].as_bool(),
                "display.set_battery_saver" => d.saver = a[0].as_bool(),
                _ => d.max_fps = crate::display::limit(a[0].as_i64().clamp(0, 1000) as u32),
            }
            d.asked = true;
            Value::Nil
        }
        "tree.expect_load" => {
            crate::busy::expect_load();
            Value::Nil
        }
        "tree.quit" => {
            w.quit_requested = true;
            Value::Nil
        }
        "tree.group" => w.group(a[0].as_str()).into_iter().map(Value::Node).collect::<Vec<_>>().into(),
        "tree.call_group" => {
            for id in w.group(a[0].as_str()) {
                if w.alive(id) {
                    w.call(id, a[1].as_str(), a[2].as_list())?;
                }
            }
            Value::Nil
        }
        "random.float" => (a[0].as_f64() + (a[1].as_f64() - a[0].as_f64()) * w.randf()).into(),
        "random.int" => {
            let (lo, hi) = (a[0].as_i64(), a[1].as_i64());
            if hi < lo {
                return Err("random.int: max is below min".into());
            }
            let span = (hi as i128 - lo as i128 + 1) as u128;
            ((lo as i128 + (w.rand_u64() as u128 % span) as i128) as i64).into()
        }
        "random.seed" => {
            w.seed(a[0].as_i64() as u64);
            Value::Nil
        }
        "input.capture_mouse" => {
            w.input.mouse_captured = a[0].as_bool();
            Value::Nil
        }
        _ => unreachable!("declared in GLOBALS"),
    })
}

impl World {
    /// `autostart` and `autoplay` of core nodes, run just before `_Ready`.
    pub(crate) fn start_builtin(&mut self, id: NodeId) {
        let n = self.node(id);
        if n.is(T::ID) && n.bool(T::autostart) {
            let _ = call(self, id, "start", &[]);
        } else if n.is(AP::ID) && !n.str(AP::autoplay).is_empty() {
            let name = n.v(AP::autoplay).clone();
            if let Err(e) = anim::play(self, id, &[name, (-1.0).into(), 1.0.into(), false.into()]) {
                self.error("animation", id, e);
            }
        } else if n.is(AS::ID) && !n.str(AS::autoplay).is_empty() {
            let name = n.v(AS::autoplay).clone();
            if let Some(Err(e)) = call(self, id, "play", &[name]) {
                self.error("animation", id, e);
            }
        } else if [nodes::AudioStreamPlayer::ID, nodes::AudioStreamPlayer2D::ID, nodes::AudioStreamPlayer3D::ID].iter().any(|t| n.is(*t)) {
            if n.node_type().prop("autoplay").is_some_and(|p| n.bool(p)) {
                self.defer_call(id, "play", vec![]);
            }
        } else if n.is(C2::ID) {
            anim::update_camera2(self, id, 0.0);
        } else if n.is(nodes::Particles2D::ID) {
            let t = self.time;
            self.put(id, nodes::Particles2D::start_time, t);
        } else if n.is(nodes::Particles3D::ID) {
            let t = self.time;
            self.put(id, nodes::Particles3D::start_time, t);
        } else if n.is(nodes::Debris3D::ID) {
            let t = self.time;
            self.put(id, nodes::Debris3D::start_time, t);
        }
    }
}

/// Godot's name, or the C# one, for what the engine calls differently. Agents know those names best.
pub fn godot_name(name: &str) -> Option<&'static str> {
    let plain = name.rsplit('.').next().unwrap_or(name).replace('_', "").to_lowercase();
    Some(match plain.as_str() {
        "reloadcurrentscene" => "tree.reload_scene",
        "changescenetofile" | "changescenetopacked" => "tree.change_scene",
        "configfile" | "fileaccess" => "user_data.set",
        "resourcesaver" | "savegame" => "save.write",
        "randirange" => "random.int",
        "randfrange" => "random.float",
        _ => return None,
    })
}
