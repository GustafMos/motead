//! Everything that moves by itself: timers, tweens, animation players, sprite frames, path
//! followers, camera smoothing and shake.

use crate::nodes::{self, AnimatedSprite2D as AS, AnimationPlayer as AP, Camera2D as C2, Camera3D as C3, PathFollow2D as PF, Timer as T};
use crate::value::{NodeId, Value};
use crate::world::World;
use glam::{Vec2, Vec3, Vec4};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Tween {
    pub node: NodeId,
    pub prop: Arc<str>,
    /// Read when the delay ends.
    pub from: Option<Value>,
    pub to: Value,
    pub duration: f64,
    pub delay: f64,
    pub elapsed: f64,
    pub easing: Arc<str>,
    pub signal: Arc<str>,
}

/// Easing curve by name. `None` for unknown names.
pub fn ease(name: &str, t: f64) -> Option<f64> {
    if name.is_empty() || name == "linear" {
        return Some(t);
    }
    if name == "step" {
        return Some(if t >= 1.0 { 1.0 } else { 0.0 });
    }
    let (mode, curve) = name.split_once('_')?;
    let f: fn(f64) -> f64 = match curve {
        "sine" => |t| 1.0 - libm_cos(t * std::f64::consts::FRAC_PI_2),
        "quad" => |t| t * t,
        "cubic" => |t| t * t * t,
        "back" => |t| t * t * (2.70158 * t - 1.70158),
        "expo" => |t| if t <= 0.0 { 0.0 } else { libm_exp2(10.0 * t - 10.0) },
        "elastic" => |t| {
            if t <= 0.0 || t >= 1.0 {
                t.clamp(0.0, 1.0)
            } else {
                -libm_exp2(10.0 * t - 10.0) * libm_sin((t * 10.0 - 10.75) * std::f64::consts::TAU / 3.0)
            }
        },
        "bounce" => |t| {
            let t = 1.0 - t;
            let (n, d) = (7.5625, 2.75);
            1.0 - if t < 1.0 / d {
                n * t * t
            } else if t < 2.0 / d {
                n * (t - 1.5 / d) * (t - 1.5 / d) + 0.75
            } else if t < 2.5 / d {
                n * (t - 2.25 / d) * (t - 2.25 / d) + 0.9375
            } else {
                n * (t - 2.625 / d) * (t - 2.625 / d) + 0.984375
            }
        },
        _ => return None,
    };
    Some(match mode {
        "in" => f(t),
        "out" => 1.0 - f(1.0 - t),
        "inout" if t < 0.5 => f(t * 2.0) / 2.0,
        "inout" => 1.0 - f((1.0 - t) * 2.0) / 2.0,
        _ => return None,
    })
}

// The same bits on every platform; the standard library's functions differ between systems.
fn libm_sin(x: f64) -> f64 {
    libm::sin(x)
}
fn libm_cos(x: f64) -> f64 {
    libm::cos(x)
}
fn libm_exp2(x: f64) -> f64 {
    libm::exp2(x)
}

/// Blend two values. Types without a midpoint switch at the end.
pub fn lerp(a: &Value, b: &Value, t: f64) -> Value {
    let f = t as f32;
    match (a, b) {
        (Value::Float(_) | Value::Int(_), Value::Float(_)) | (Value::Float(_), Value::Int(_)) => (a.as_f64() + (b.as_f64() - a.as_f64()) * t).into(),
        (Value::Int(x), Value::Int(y)) => ((*x as f64 + (*y - *x) as f64 * t).round() as i64).into(),
        (Value::Vec2(x), Value::Vec2(y)) => (*x + (*y - *x) * f).into(),
        (Value::Vec3(x), Value::Vec3(y)) => (*x + (*y - *x) * f).into(),
        (Value::Vec4(x), Value::Vec4(y)) => (*x + (*y - *x) * f).into(),
        (Value::Color(x), Value::Color(y)) => Value::Color(*x + (*y - *x) * f),
        (Value::Quat(x), Value::Quat(y)) => x.slerp(*y, f).into(),
        _ => if t >= 1.0 { b.clone() } else { a.clone() },
    }
}

pub fn tick(w: &mut World, dt: f64) {
    if w.waiting {
        return cameras(w, dt);
    }
    timers(w, dt);
    tweens(w, dt);
    players(w, dt);
    sprites(w, dt);
    followers(w, dt);
    cameras(w, dt);
    if !w.paused {
        for id in w.of_type(nodes::Parallax2D::ID) {
            let n = w.node(id);
            let step = n.vec2(nodes::Parallax2D::autoscroll) * dt as f32;
            if step != Vec2::ZERO {
                let v = n.vec2(nodes::Parallax2D::scroll_offset) + step;
                w.put(id, nodes::Parallax2D::scroll_offset, v);
            }
        }
    }
    particles(w);
}

fn timers(w: &mut World, dt: f64) {
    for id in w.of_type(T::ID) {
        let n = w.node(id);
        if !n.bool(T::running) || n.bool(T::paused) || !w.can_process(id) {
            continue;
        }
        let mut left = n.f64(T::time_left) - dt;
        let mut fires = 0;
        // Tolerance keeps a 1 s timer at exactly 60 ticks.
        while left <= 1e-9 && fires < 1000 {
            fires += 1;
            if n.bool(T::one_shot) || n.f64(T::wait_time) <= 0.0 {
                left = 0.0;
                break;
            }
            left += n.f64(T::wait_time);
        }
        if fires > 0 && n.bool(T::one_shot) {
            w.put(id, T::running, false);
        }
        w.put(id, T::time_left, left);
        for _ in 0..fires {
            w.defer_emit(id, "timeout", vec![]);
        }
    }
}

fn tweens(w: &mut World, dt: f64) {
    let mut list = std::mem::take(&mut w.tweens);
    list.retain_mut(|t| {
        if !w.alive(t.node) {
            return false;
        }
        if !w.can_process(t.node) {
            return true;
        }
        t.elapsed += dt;
        let time = t.elapsed - t.delay;
        if time < 0.0 {
            return true;
        }
        let from = t.from.get_or_insert_with(|| w.get(t.node, &t.prop).unwrap_or_default()).clone();
        let k = if t.duration <= 0.0 { 1.0 } else { (time / t.duration).min(1.0) };
        let v = if k >= 1.0 - 1e-9 { t.to.clone() } else { lerp(&from, &t.to, ease(&t.easing, k).unwrap_or(k)) };
        if let Err(e) = w.set(t.node, &t.prop, v) {
            w.error("tween", t.node, e);
            return false;
        }
        if k >= 1.0 - 1e-9 {
            if !t.signal.is_empty() {
                w.defer_emit(t.node, &t.signal, vec![]);
            }
            return false;
        }
        true
    });
    // Tweens started by handlers during the loop follow the existing ones.
    list.append(&mut w.tweens);
    w.tweens = list;
}

pub(crate) fn start_tween(w: &mut World, id: NodeId, a: &[Value]) -> Result<Value, String> {
    let prop = a[0].as_str();
    let current = w.get(id, prop).ok_or_else(|| format!("tween: no property `{prop}`"))?;
    let to = a[1].clone().coerce(current.ty()).map_err(|e| format!("tween {prop}: {e}"))?;
    let easing = a[3].as_str();
    if ease(easing, 0.5).is_none() {
        return Err(format!("tween: unknown easing `{easing}`; use linear, step, or in_, out_, inout_ with sine, quad, cubic, back, elastic, bounce, expo"));
    }
    w.tweens.retain(|t| !(t.node == id && &*t.prop == prop && t.delay <= t.elapsed));
    w.tweens.push(Tween {
        node: id, prop: prop.into(), from: None, to, duration: a[2].as_f64(), delay: a[4].as_f64(), elapsed: 0.0,
        easing: easing.into(), signal: a[5].as_str().into(),
    });
    Ok(Value::Nil)
}

// ---------------------------------------------------------------- AnimationPlayer

fn anim_length(a: &Value) -> f64 {
    let l = a.field("length").as_f64();
    if l > 0.0 {
        return l;
    }
    a.field("tracks").as_list().iter().flat_map(|t| t.field("keys").as_list().iter().chain(t.field("calls").as_list())).map(|k| k.as_list().first().map_or(0.0, Value::as_f64)).fold(0.0, f64::max)
}

/// Value of a property track at a time. `current` decides the type.
fn sample(keys: &[Value], t: f64, step: bool, current: &Value) -> Result<Value, String> {
    let key = |k: &Value| (k.as_list().first().map_or(0.0, Value::as_f64), k.as_list().get(1).cloned().unwrap_or_default());
    let typed = |v: Value| if current.ty() == crate::value::Ty::Nil { Ok(v) } else { v.coerce(current.ty()) };
    let next = keys.iter().position(|k| key(k).0 > t).unwrap_or(keys.len());
    if next == 0 {
        return typed(key(keys.first().ok_or("track without keys")?).1);
    }
    let (t0, v0) = key(&keys[next - 1]);
    if next == keys.len() || step {
        return typed(v0);
    }
    let (t1, v1) = key(&keys[next]);
    let k = (t - t0) / (t1 - t0);
    let easing = keys[next].as_list().get(2).map_or("", Value::as_str);
    Ok(lerp(&typed(v0)?, &typed(v1)?, ease(easing, k).ok_or_else(|| format!("unknown easing `{easing}`"))?))
}

fn current_animation(w: &World, id: NodeId) -> Result<Option<Value>, String> {
    let name = w.node(id).str(AP::current_animation).to_string();
    if name.is_empty() {
        return Ok(None);
    }
    let lib = w.resource(id, AP::animations)?;
    Ok(lib.as_map().and_then(|m| m.get(&name)).cloned())
}

/// Write the pose at the current position.
pub(crate) fn apply_pose(w: &mut World, id: NodeId, call_window: Option<(f64, f64)>) {
    let anim = match current_animation(w, id) {
        Ok(Some(a)) => a,
        Ok(None) => return,
        Err(e) => return w.error("animation", id, e),
    };
    let n = w.node(id);
    let (pos, root) = (n.f64(AP::current_position), n.str(AP::root_node).to_string());
    let blend = n.v(AP::blend_state).clone();
    let blend_k = if blend.field("duration").as_f64() > 0.0 { (blend.field("elapsed").as_f64() / blend.field("duration").as_f64()).min(1.0) } else { 1.0 };
    let Some(root) = w.find(id, &root) else { return w.error("animation", id, format!("root_node `{root}` not found")) };
    for track in anim.field("tracks").as_list() {
        let path = track.field("path").as_str();
        let (node_path, prop) = path.rsplit_once(':').unwrap_or((path, ""));
        let Some(target) = w.find(root, node_path) else {
            w.error("animation", id, format!("track `{path}`: node not found"));
            continue;
        };
        if let Some((a, b)) = call_window {
            for c in track.field("calls").as_list() {
                let c = c.as_list();
                let at = c.first().map_or(0.0, Value::as_f64);
                if at >= a && at < b {
                    let args = c.get(2).map(|a| a.as_list().to_vec()).unwrap_or_default();
                    w.defer_call(target, c.get(1).map_or("", Value::as_str), args);
                }
            }
        }
        let keys = track.field("keys").as_list();
        if prop.is_empty() || keys.is_empty() {
            continue;
        }
        let current = w.get(target, prop).unwrap_or_default();
        let r = sample(keys, pos, track.field("step").as_bool(), &current).map(|v| match blend.field("from").field(path) {
            Value::Nil => v,
            from if blend_k < 1.0 => lerp(from, &v, blend_k),
            _ => v,
        });
        if let Err(e) = r.and_then(|v| w.set(target, prop, v)) {
            w.error("animation", id, format!("track `{path}`: {e}"));
        }
    }
}

pub(crate) fn play(w: &mut World, id: NodeId, a: &[Value]) -> Result<Value, String> {
    let name = a[0].as_str();
    let lib = w.resource(id, AP::animations)?;
    let Some(anim) = lib.as_map().and_then(|m| m.get(name)).cloned() else {
        let names: Vec<_> = lib.as_map().map(|m| m.keys().cloned().collect()).unwrap_or_default();
        return Err(format!("no animation `{name}`. Animations: {}", names.join(", ")));
    };
    let n = w.node(id);
    if n.str(AP::current_animation) == name && n.bool(AP::playing) {
        return Ok(Value::Nil);
    }
    let blend = if a[1].as_f64() >= 0.0 { a[1].as_f64() } else { n.f64(AP::blend_time) };
    let mut state = BTreeMap::new();
    if blend > 0.0 {
        let root = w.find(id, n.str(AP::root_node)).unwrap_or(id);
        let mut from = BTreeMap::new();
        for t in anim.field("tracks").as_list() {
            let path = t.field("path").as_str();
            if let Some((np, prop)) = path.rsplit_once(':') {
                if let Some(v) = w.find(root, np).and_then(|x| w.get(x, prop)) {
                    from.insert(path.to_string(), v);
                }
            }
        }
        state.insert("from".to_string(), from.into());
        state.insert("duration".to_string(), blend.into());
        state.insert("elapsed".to_string(), 0.0.into());
    }
    let start = if a[3].as_bool() { anim_length(&anim) } else { 0.0 };
    w.put(id, AP::speed_scale, a[2].as_f64() * if a[3].as_bool() { -1.0 } else { 1.0 });
    w.put(id, AP::blend_state, state);
    w.put(id, AP::current_animation, name);
    w.put(id, AP::current_position, start);
    w.put(id, AP::playing, true);
    w.defer_emit(id, "animation_started", vec![name.into()]);
    apply_pose(w, id, None);
    Ok(Value::Nil)
}

fn players(w: &mut World, dt: f64) {
    for id in w.of_type(AP::ID) {
        if !w.node(id).bool(AP::playing) || !w.can_process(id) {
            continue;
        }
        let anim = match current_animation(w, id) {
            Ok(Some(a)) => a,
            _ => {
                w.put(id, AP::playing, false);
                continue;
            }
        };
        let n = w.node(id);
        let (len, speed, old) = (anim_length(&anim), n.f64(AP::speed_scale), n.f64(AP::current_position));
        let mut blend = n.v(AP::blend_state).as_map().cloned().unwrap_or_default();
        if let Some(e) = blend.get("elapsed").map(|e| e.as_f64() + dt) {
            blend.insert("elapsed".into(), e.into());
            w.put(id, AP::blend_state, blend);
        }
        let mode = anim.field("loop").clone();
        let mut pos = old + dt * speed;
        let mut done = false;
        let mut window = Some(if speed >= 0.0 { (old, pos) } else { (pos, old) });
        if pos >= len - 1e-9 && speed >= 0.0 || pos <= 1e-9 && speed < 0.0 {
            if mode.as_str() == "pingpong" && len > 0.0 {
                pos = pos.clamp(0.0, len);
                w.put(id, AP::speed_scale, -speed);
            } else if mode == Value::Bool(true) && len > 0.0 {
                window = Some((old, len));
                pos = pos.rem_euclid(len);
            } else {
                window = Some((old, f64::INFINITY));
                pos = pos.clamp(0.0, len);
                done = true;
            }
        }
        w.put(id, AP::current_position, pos);
        apply_pose(w, id, window);
        if done {
            let name = w.node(id).str(AP::current_animation).to_string();
            w.put(id, AP::playing, false);
            w.defer_emit(id, "animation_finished", vec![name.into()]);
            let mut q = w.node(id).v(AP::queue_list).as_list().to_vec();
            if !q.is_empty() {
                let next = q.remove(0);
                w.put(id, AP::queue_list, q);
                if let Err(e) = play(w, id, &[next, (-1.0).into(), 1.0.into(), false.into()]) {
                    w.error("animation", id, e);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- sprites, paths, cameras

/// Number of frames in a sprite animation.
pub fn sprite_frame_count(a: &Value) -> i64 {
    match (a.field("frames").as_list().len(), a.field("images").as_list().len()) {
        (0, 0) => a.field("hframes").as_i64().max(1) * a.field("vframes").as_i64().max(1),
        (0, n) | (n, _) => n as i64,
    }
}

fn sprites(w: &mut World, dt: f64) {
    for id in w.of_type(AS::ID) {
        let n = w.node(id);
        if !n.bool(AS::playing) || !w.can_process(id) {
            continue;
        }
        let name = n.str(AS::animation).to_string();
        let anim = match w.resource(id, AS::sprite_frames) {
            Ok(lib) => lib.field(&name).clone(),
            Err(e) => {
                w.error("animation", id, e);
                continue;
            }
        };
        if anim == Value::Nil {
            continue;
        }
        let fps = if *anim.field("fps") == Value::Nil { 10.0 } else { anim.field("fps").as_f64() };
        let looping = *anim.field("loop") == Value::Nil || anim.field("loop").as_bool();
        let count = sprite_frame_count(&anim);
        let old = n.i64(AS::frame);
        let mut frame = old;
        let mut progress = n.f64(AS::frame_progress) + dt * fps * n.f64(AS::speed_scale);
        let mut ended = false;
        while progress >= 1.0 - 1e-9 {
            progress = (progress - 1.0).max(0.0);
            if frame + 1 < count {
                frame += 1;
            } else if looping {
                frame = 0;
            } else {
                ended = true;
                progress = 0.0;
                break;
            }
        }
        w.put(id, AS::frame_progress, progress);
        if frame != old {
            w.put(id, AS::frame, frame);
            w.defer_emit(id, "frame_changed", vec![]);
        }
        if ended {
            w.put(id, AS::playing, false);
            w.defer_emit(id, "animation_finished", vec![]);
        }
    }
}

/// Points of a `Path2D`, smoothed and closed as configured.
pub fn path_points(w: &World, id: NodeId) -> Vec<Vec2> {
    use nodes::Path2D as P;
    let Some(n) = w.get_node(id).filter(|n| n.is(P::ID)) else { return vec![] };
    let mut p: Vec<Vec2> = points2(n.v(P::points));
    let closed = n.bool(P::closed) && p.len() > 2;
    if n.bool(P::smooth) && p.len() > 2 {
        let k = p.len() as i64;
        let at = |i: i64| if closed { p[i.rem_euclid(k) as usize] } else { p[i.clamp(0, k - 1) as usize] };
        let mut out = Vec::new();
        for i in 0..if closed { k } else { k - 1 } {
            let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            for s in 0..12 {
                let t = s as f32 / 12.0;
                out.push(0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t));
            }
        }
        out.push(if closed { p[0] } else { p[p.len() - 1] });
        return out;
    }
    if closed {
        p.push(p[0]);
    }
    p
}

/// `[[x, y], ...]` as vectors.
pub fn points2(v: &Value) -> Vec<Vec2> {
    v.as_list().iter().map(|p| match p {
        Value::Vec2(v) => *v,
        p => Vec2::new(p.as_list().first().map_or(0.0, Value::as_f32), p.as_list().get(1).map_or(0.0, Value::as_f32)),
    }).collect()
}
/// `[[x, y, z], ...]` as vectors.
pub fn points3(v: &Value) -> Vec<Vec3> {
    v.as_list().iter().map(|p| match p {
        Value::Vec3(v) => *v,
        p => {
            let g = |i: usize| p.as_list().get(i).map_or(0.0, Value::as_f32);
            Vec3::new(g(0), g(1), g(2))
        }
    }).collect()
}

pub fn path_length(w: &World, id: NodeId) -> f32 {
    path_points(w, id).windows(2).map(|p| p[0].distance(p[1])).sum()
}

/// Position and direction at a distance along the path.
pub fn path_sample(w: &World, id: NodeId, distance: f32) -> (Vec2, Vec2) {
    let p = path_points(w, id);
    let mut left = distance.max(0.0);
    for s in p.windows(2) {
        let d = s[0].distance(s[1]);
        if left <= d && d > 0.0 {
            return (s[0].lerp(s[1], left / d), (s[1] - s[0]) / d);
        }
        left -= d;
    }
    let dir = p.windows(2).last().map(|s| (s[1] - s[0]).normalize_or_zero()).unwrap_or(Vec2::X);
    (p.last().copied().unwrap_or(Vec2::ZERO), dir)
}

fn followers(w: &mut World, dt: f64) {
    for id in w.of_type(PF::ID) {
        let n = w.node(id);
        let parent = n.parent;
        let len = path_length(w, parent);
        if len <= 0.0 {
            continue;
        }
        let mut p = n.f32(PF::progress);
        if w.can_process(id) {
            p += n.f32(PF::speed) * dt as f32;
        }
        p = if n.bool(PF::looping) && (p < 0.0 || p > len) { p.rem_euclid(len) } else { p.clamp(0.0, len) };
        let rotates = n.bool(PF::rotates);
        let (pos, dir) = path_sample(w, parent, p);
        w.put(id, PF::progress, p);
        w.put(id, PF::position, pos);
        if rotates {
            w.put(id, PF::rotation, libm::atan2f(dir.y, dir.x));
        }
    }
}

/// The active 2D camera: the last enabled one in tree order.
pub fn active_camera2(w: &World) -> Option<NodeId> {
    w.of_type(C2::ID).into_iter().filter(|c| w.node(*c).bool(C2::enabled) && w.node(*c).ready).max_by_key(|c| tree_key(w, *c))
}
pub fn active_camera3(w: &World) -> Option<NodeId> {
    w.of_type(C3::ID).into_iter().filter(|c| w.node(*c).bool(C3::current) && w.node(*c).ready).max_by_key(|c| tree_key(w, *c))
}

/// Child indices from the root: compares like tree order.
pub fn tree_key(w: &World, mut id: NodeId) -> Vec<usize> {
    let mut key = vec![];
    while let Some(n) = w.get_node(id) {
        if let Some(p) = w.get_node(n.parent) {
            key.push(p.children.iter().position(|c| *c == id).unwrap_or(0));
        }
        id = n.parent;
    }
    key.reverse();
    key
}

/// Where a shaking camera is pushed, each side up to a half. A camera belongs to one player, so while others
/// take part it must not use up random numbers that all share.
fn shaking(w: &mut World) -> Vec2 {
    if w.input.link.on() {
        let t = w.tick as f64;
        return Vec2::new(libm::sin(t * 2.39) as f32, libm::sin(t * 3.71) as f32) / 2.0;
    }
    Vec2::new(w.randf() as f32 - 0.5, w.randf() as f32 - 0.5)
}

fn cameras(w: &mut World, dt: f64) {
    for id in w.of_type(C2::ID) {
        if w.can_process(id) || !w.node(id).bool(C2::initialized) {
            update_camera2(w, id, dt);
        }
    }
    for id in w.of_type(C3::ID) {
        let n = w.node(id);
        let s = n.f32(C3::shake_strength);
        if s > 0.0 {
            let decay = n.f64(C3::shake_decay);
            let o = shaking(w).extend(0.0) * 2.0 * s;
            let next = s * libm::exp(-decay * dt) as f32;
            w.put(id, C3::shake_strength, if next < 0.001 { 0.0 } else { next });
            w.put(id, C3::shake_offset, if next < 0.001 { Vec3::ZERO } else { o });
        }
    }
}

pub(crate) fn update_camera2(w: &mut World, id: NodeId, dt: f64) {
    let target = w.xform2(id).translation;
    let n = w.node(id);
    let mut c = n.vec2(C2::screen_center);
    let margin = n.vec2(C2::drag_margin);
    let mut goal = target;
    if n.bool(C2::initialized) {
        if margin != Vec2::ZERO {
            goal = c + (target - c - (target - c).clamp(-margin.abs(), margin.abs()));
        }
        if n.bool(C2::position_smoothing_enabled) {
            c += (goal - c) * (1.0 - libm::exp(-n.f64(C2::position_smoothing_speed) * dt)) as f32;
        } else {
            c = goal;
        }
    } else {
        c = goal;
    }
    let lim = n.v(C2::limits).as_vec4();
    if lim != Vec4::ZERO {
        let half = w.screen_size() / n.vec2(C2::zoom).max(Vec2::splat(0.001)) / 2.0;
        let axis = |v: f32, lo: f32, hi: f32, h: f32| if hi - lo < h * 2.0 { (lo + hi) / 2.0 } else { v.clamp(lo + h, hi - h) };
        c = Vec2::new(axis(c.x, lim.x, lim.z, half.x), axis(c.y, lim.y, lim.w, half.y));
    }
    let s = n.f32(C2::shake_strength);
    let decay = n.f64(C2::shake_decay);
    w.put(id, C2::screen_center, c);
    w.put(id, C2::initialized, true);
    if s > 0.0 {
        let o = shaking(w) * 2.0 * s;
        let next = s * libm::exp(-decay * dt) as f32;
        w.put(id, C2::shake_strength, if next < 0.1 { 0.0 } else { next });
        w.put(id, C2::shake_offset, if next < 0.1 { Vec2::ZERO } else { o });
    }
}

fn particles(w: &mut World) {
    use nodes::{Particles2D as P2, Particles3D as P3};
    for (ty, emitting, one_shot, start, life, explosiveness) in [
        (P2::ID, P2::emitting, P2::one_shot, P2::start_time, P2::lifetime, P2::explosiveness),
        (P3::ID, P3::emitting, P3::one_shot, P3::start_time, P3::lifetime, P3::explosiveness),
    ] {
        for id in w.of_type(ty) {
            let n = w.node(id);
            if !n.bool(emitting) || !n.bool(one_shot) {
                continue;
            }
            let secs = n.f64(life) * (2.0 - n.f64(explosiveness));
            if w.time >= n.f64(start) + secs {
                w.put(id, emitting, false);
                w.defer_emit(id, "finished", vec![]);
            }
        }
    }
}
