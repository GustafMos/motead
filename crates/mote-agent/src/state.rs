//! What differs between two moments of a game, with everything that ticks by itself left out.

use crate::show;
use mote_core::registry::Hint;
use mote_core::{registry, Value, World};
use std::collections::{BTreeMap, BTreeSet};

/// Readable state of the tree by node path.
#[derive(Clone, Default)]
pub struct State {
    nodes: BTreeMap<String, NodeState>,
    tick: u64,
}

#[derive(Clone)]
struct NodeState {
    ty: u16,
    /// Class of the script that runs.
    script: String,
    /// Stored properties that differ from their default, by index.
    props: BTreeMap<usize, Value>,
    fields: BTreeMap<String, Value>,
}

/// State that says nothing by itself, or that another property already tells.
const NOISE: &[&str] = &[
    "time_left", "current_position", "playback_position", "frame_progress", "frame", "animation_time", "previous_time", "previous_animation", "blend", "blend_state",
    "active_animation", "screen_center", "shake_strength", "shake_offset", "initialized", "scroll_offset", "restart_count", "start_time", "floor_normal", "wall_normal",
    "platform_velocity", "slide_collisions", "collision_point", "collision_normal", "path", "path_index", "path_target", "hit_length", "progress", "hovered", "queue_list",
];

impl State {
    pub fn of(w: &World) -> State {
        let mut out = BTreeMap::new();
        let mut stack = vec![(w.root, "/root".to_string())];
        let host = w.host();
        while let Some((id, path)) = stack.pop() {
            let n = w.node(id);
            stack.extend(n.children.iter().map(|c| (*c, format!("{path}/{}", w.node(*c).name))));
            let ty = n.node_type();
            let props = (0..n.props.len()).filter(|i| n.props[*i] != ty.defaults[*i] && !NOISE.contains(&ty.props[*i].name)).map(|i| (i, n.props[i].clone())).collect();
            let fields = if n.script_attached { host.as_ref().map(|h| h.state(w, id)).unwrap_or_default() } else { Default::default() };
            out.insert(path, NodeState { ty: n.ty, script: if n.script_attached { n.str(mote_core::nodes::Node::script).into() } else { String::new() }, props, fields });
        }
        State { nodes: out, tick: w.tick }
    }

    /// Lines for changed nodes, most telling first: scripted nodes, then the others, then private
    /// fields. Many nodes of one kind that changed alike share a line. Spawned and freed nodes are
    /// listed by their topmost one. `early` is the state a tick after `self`: it tells fields that
    /// only count time, which are left out, from those that happen to change as much.
    pub fn diff(&self, now: &State, early: Option<&State>, w: &World, under: Option<&str>, max: usize) -> String {
        let inside = |p: &str| under.is_none_or(|u| p == u || p.strip_prefix(u).is_some_and(|r| r.starts_with('/')));
        let r = registry();
        // Rank, kind of node, key, node, difference.
        let mut found: Vec<(u8, String, String, String, String)> = vec![];
        let mut clocks = 0;
        let rate = w.settings.tick_rate as f64;
        let timer = |path: &str, k: &str, a: &Value, b: &Value| {
            let ticks = now.tick as f64 - self.tick as f64;
            let first = early.filter(|e| e.tick == self.tick + 1).and_then(|e| e.nodes.get(path)?.fields.get(k));
            counts(a, b, ticks, rate) && match first {
                Some(f) => counts(a, f, 1.0, rate),
                None => ticks % rate != 0.0 && matches!(b, Value::Float(_)),
            }
        };
        for (path, new) in now.nodes.iter().filter(|(p, _)| inside(p)) {
            let Some(old) = self.nodes.get(path).filter(|o| o.ty == new.ty) else { continue };
            let ty = r.get(new.ty);
            let short = show::short(w, path);
            let kind = if new.script.is_empty() { ty.name().to_string() } else { new.script.clone() };
            let rank = new.script.is_empty() as u8;
            let keys: BTreeSet<usize> = old.props.keys().chain(new.props.keys()).copied().collect();
            for k in keys {
                let at = |s: &NodeState| s.props.get(&k).cloned().unwrap_or(ty.defaults[k].clone());
                let (a, b) = (at(old), at(new));
                if same(&a, &b) {
                    continue;
                }
                let (mut key, mut a, mut b) = (ty.props[k].name, a, b);
                if key == "quaternion" {
                    let deg = |q: &Value| Value::Vec3(mote_core::value::quat_to_euler(q.as_quat()) * (180.0 / std::f32::consts::PI));
                    (key, a, b) = ("rotation_degrees", deg(&a), deg(&b));
                } else if key == "rotation" {
                    (key, a, b) = ("rotation_degrees", a.as_f64().to_degrees().into(), b.as_f64().to_degrees().into());
                }
                let d = match (&a, &b) {
                    (Value::Map(_) | Value::List(_), Value::Map(_) | Value::List(_)) => inner(w, &a, &b),
                    _ => format!("{} -> {}", show::prop(w, hint(ty, k), &a), show::prop(w, hint(ty, k), &b)),
                };
                if d.split_once(" -> ").is_some_and(|(a, b)| a == b) {
                    continue;
                }
                found.push((rank, kind.clone(), key.into(), short.clone(), d));
            }
            for (k, b) in &new.fields {
                let a = old.fields.get(k).cloned().unwrap_or_default();
                if same(&a, b) {
                    continue;
                }
                if timer(path, k, &a, b) {
                    clocks += 1;
                    continue;
                }
                let d = inner(w, &a, b);
                if !d.is_empty() && d.split_once(" -> ").is_none_or(|(a, b)| a != b) {
                    found.push((if k.starts_with('_') { 2 } else { 0 }, kind.clone(), k.clone(), short.clone(), d));
                }
            }
        }
        // The order of nodes stays, and of keys in a node.
        found.sort_by_key(|f| f.0);
        let mut lines: Vec<(u8, String)> = vec![];
        let mut grouped = BTreeSet::new();
        for (rank, kind, key, node, d) in &found {
            let alike = found.iter().filter(|f| (f.0, &f.1, &f.2) == (*rank, kind, key)).count();
            if alike <= ALIKE {
                lines.push((*rank, format!("{node}.{key}: {d}")));
            } else if grouped.insert((kind, key)) {
                lines.push((*rank, format!("{alike} {kind} changed `{key}`, such as {node}: {d}")));
            }
        }
        // Nodes without a script mostly move with the picture, and private fields are details.
        let mut left: Vec<String> = vec![];
        for (rank, most) in [(1, OTHERS), (2, PRIVATE)] {
            let have = lines.iter().filter(|l| l.0 == rank).count();
            if under.is_none() && have > most {
                let mut n = 0;
                lines.retain(|l| {
                    n += (l.0 == rank) as usize;
                    l.0 != rank || n <= most
                });
                left.push(if rank == 1 { format!("{} of nodes without a script", show::plural(have - most, "line")) } else { show::plural(have - most, "private field") });
            }
        }
        let mut out: Vec<String> = lines.into_iter().map(|l| l.1).collect();
        for (what, a, b) in [("new", now, self), ("gone", self, now)] {
            let missing = |p: &str| !b.nodes.get(p).is_some_and(|o| a.nodes[p].ty == o.ty);
            let tops: Vec<&String> = a.nodes.keys().filter(|p| inside(p) && missing(p) && p.rsplit_once('/').is_none_or(|(up, _)| !a.nodes.contains_key(up) || !missing(up))).collect();
            if !tops.is_empty() {
                let list: Vec<String> = tops.iter().take(12).map(|p| format!("{} ({})", show::short(w, p), r.get(a.nodes[*p].ty).name())).collect();
                out.insert(0, format!("{what}: {}{}", list.join(", "), if tops.len() > 12 { format!(", ... +{}", tops.len() - 12) } else { String::new() }));
            }
        }
        if clocks > 0 {
            left.push(format!("{} that only count time", show::plural(clocks, "field")));
        }
        let more = out.len().saturating_sub(max);
        out.truncate(max);
        if more > 0 {
            left.insert(0, show::plural(more, "line"));
        }
        if !left.is_empty() && (!out.is_empty() || under.is_some()) {
            out.push(format!("left out: {}{}", left.join(", "), if under.is_some() { "" } else { "; `node` narrows it" }));
        }
        out.join("\n")
    }
}

/// More nodes of one kind that changed alike share a line.
const ALIKE: usize = 3;
/// Private fields shown when nobody asked for a certain node.
const PRIVATE: usize = 6;
/// The same for nodes without a script.
const OTHERS: usize = 8;

/// Two values differ by just the time between them, in seconds or ticks.
fn counts(a: &Value, b: &Value, ticks: f64, rate: f64) -> bool {
    let d = (b.as_f64() - a.as_f64()).abs();
    match (a, b) {
        (Value::Float(_), Value::Float(_)) => (d - ticks / rate).abs() <= (0.02 * ticks / rate).min(0.6 / rate) + 1e-4,
        (Value::Int(_), Value::Int(_)) => d == ticks,
        _ => false,
    }
}

/// The difference of two values in one line: whole for simple ones; for lists and maps what
/// changed in them, alike changes counted.
fn inner(w: &World, a: &Value, b: &Value) -> String {
    /// Changes shown for one list or map.
    const SHOWN: usize = 4;
    let size = |v: &Value| match v { Value::List(l) => show::plural(l.len(), "item"), Value::Map(m) => show::plural(m.len(), "key"), _ => String::new() };
    match (a, b) {
        (Value::List(x), Value::List(y)) if x.is_empty() || y.is_empty() => return format!("{} -> {}", show::cut(&show::value(w, a), 120), show::cut(&show::value(w, b), 120)),
        (Value::List(_), Value::List(_)) | (Value::Map(_), Value::Map(_)) => {}
        _ => return format!("{} -> {}", show::cut(&show::value(w, a), 120), show::cut(&show::value(w, b), 120)),
    }
    let mut all: Vec<(String, String, usize, usize)> = vec![];
    leaves(w, a, b, "", 0, &mut all);
    if all.is_empty() {
        return String::new();
    }
    // The nearest to the top tell most.
    all.sort_by_key(|l| l.3);
    let shown: Vec<String> = all.iter().take(SHOWN).map(|(p, d, n, _)| format!("{} {d}{}", p.trim_start_matches('.'), if *n > 1 { format!(" (x{n})") } else { String::new() })).collect();
    let more = if all.len() > SHOWN { format!(", ... +{} kinds of changes", all.len() - SHOWN) } else { String::new() };
    let grew = if size(a) == size(b) { String::new() } else { format!("{} -> {}: ", size(a), size(b)) };
    format!("{{{grew}{}{more}}}", shown.join(", "))
}

/// Changed parts: pattern of the path with `[*]` for places in lists, first difference, number, depth.
fn leaves(w: &World, a: &Value, b: &Value, path: &str, depth: usize, out: &mut Vec<(String, String, usize, usize)>) {
    let mut add = |path: String, d: String, depth: usize| match out.iter_mut().find(|o| o.0 == path) {
        Some(o) => o.2 += 1,
        None => out.push((path, d, 1, depth)),
    };
    let brief = |v: &Value| show::cut(&if depth == 0 { show::value(w, v) } else { show::inner(w, v) }, 60);
    match (a, b) {
        _ if same(a, b) => {}
        (Value::List(x), Value::List(y)) if depth < 6 => {
            for (x, y) in x.iter().zip(y.iter()) {
                leaves(w, x, y, &format!("{path}[*]"), depth + 1, out);
            }
            for (sign, l) in [("+", y.get(x.len()..)), ("-", x.get(y.len()..))] {
                for v in l.into_iter().flatten().take(200) {
                    let d = brief(v);
                    match out.iter_mut().find(|o| o.0 == format!("{path}[{sign}]")) {
                        Some(o) => o.2 += 1,
                        None => out.push((format!("{path}[{sign}]"), d, 1, depth)),
                    }
                }
            }
        }
        (Value::Map(x), Value::Map(y)) if depth < 6 => {
            // Keys that are numbers are places too, as of people by their id.
            let place = |k: &str| if k.parse::<i64>().is_ok() { "[*]".to_string() } else { format!(".{k}") };
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                let p = format!("{path}{}", place(k));
                match (x.get(k), y.get(k)) {
                    (Some(x), Some(y)) => leaves(w, x, y, &p, depth + 1, out),
                    (None, Some(v)) => leaves(w, &Value::Nil, v, &p, depth + 1, out),
                    (v, _) => leaves(w, v.unwrap_or(&Value::Nil), &Value::Nil, &p, depth + 1, out),
                }
            }
        }
        _ => {
            let (from, to) = (brief(a), brief(b));
            if from != to {
                add(path.into(), format!("{from} -> {to}"), depth);
            }
        }
    }
}

fn hint(ty: &mote_core::NodeType, p: usize) -> Hint {
    ty.props[p].hint
}

/// Equal, or different by less than anyone could see.
fn same(a: &Value, b: &Value) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() <= 1e-3 * a.abs().max(b.abs()).clamp(0.1, 10.0);
    match (a, b) {
        (Value::Float(a), Value::Float(b)) => near(*a as f32, *b as f32),
        (Value::Vec2(a), Value::Vec2(b)) => near(a.x, b.x) && near(a.y, b.y),
        (Value::Vec3(a), Value::Vec3(b)) => near(a.x, b.x) && near(a.y, b.y) && near(a.z, b.z),
        (Value::Quat(a), Value::Quat(b)) => a.dot(*b).abs() > 0.99999,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn long_values_become_short_differences() {
        let w = World::new(Default::default(), std::rc::Rc::new(mote_core::MemoryAssets::default()));
        let d = |a: serde_json::Value, b: serde_json::Value| inner(&w, &Value::from_json(&a), &Value::from_json(&b));
        assert_eq!(d(json!(3), json!(4)), "3 -> 4");
        assert_eq!(d(json!([]), json!(["a"])), "[] -> [\"a\"]");
        let row = |v: i32| json!({"id": 1, "v": v});
        assert_eq!(d(json!([row(1), row(2), row(3)]), json!([row(5), row(2), row(9)])), "{[*].v 1 -> 5 (x2)}");
        assert_eq!(d(json!(["a"]), json!(["a", "b", "c"])), "{1 item -> 3 items: [+] \"b\" (x2)}");
        assert_eq!(d(json!({"coin": 1, "people": {"7": {"food": 3}, "8": {"food": 4}}}), json!({"coin": 2, "people": {"7": {"food": 2}, "8": {"food": 3}}})), "{coin 1 -> 2, people[*].food 3 -> 2 (x2)}");
        let big = |n: usize| json!((0..n).map(|i| json!({"a": i, "b": [i, i, i, i, i], "c": "some text"})).collect::<Vec<_>>());
        assert!(d(big(40), big(90)).len() < 200);
        assert!(show::value(&w, &Value::from_json(&big(90))).len() < 450);
    }

    #[test]
    fn clocks_are_told_from_other_numbers() {
        let f = |x: f64| Value::Float(x);
        assert!(counts(&f(1.0), &f(2.5), 90.0, 60.0) && counts(&f(0.0), &f(-1.5), 90.0, 60.0));
        assert!(!counts(&f(1.0), &f(2.4), 90.0, 60.0));
        assert!(counts(&Value::Int(3), &Value::Int(93), 90.0, 60.0) && !counts(&Value::Int(3), &Value::Int(4), 90.0, 60.0));
    }
}
