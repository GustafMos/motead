//! Values and names as short text that an agent reads and can paste back.

use mote_core::registry::Hint;
use mote_core::{NodeId, Value, World};

/// Longest text shown for one value.
const TEXT: usize = 90;
const ITEMS: usize = 8;
/// Characters for the items of a list or map; half of it one level deeper.
const ROOM: usize = 320;

/// Three decimals for small numbers, fewer for large ones, none that are zero.
pub fn num(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return if x.is_finite() { "0".into() } else { x.to_string() };
    }
    let a = x.abs();
    let digits = if a >= 10_000.0 { 0 } else if a >= 100.0 { 1 } else if a >= 10.0 { 2 } else if a >= 0.01 { 3 } else { 6 };
    let s = format!("{x:.digits$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if matches!(s, "-0" | "") { "0".into() } else { s.into() }
}

pub fn nums(v: &[f32]) -> String {
    // Rounding errors beside real numbers, as from angles, are noise.
    let small = v.iter().fold(0.0f32, |m, x| m.max(x.abs())) * 1e-6;
    format!("[{}]", v.iter().map(|x| num(if x.abs() < small { 0.0 } else { *x as f64 })).collect::<Vec<_>>().join(", "))
}

/// Short: lists and maps show a few items, and only the number of what lies deeper.
pub fn value(w: &World, v: &Value) -> String {
    limited(w, v, 0)
}

/// A value inside a list or map that is itself shown short.
pub fn inner(w: &World, v: &Value) -> String {
    limited(w, v, 2)
}

fn limited(w: &World, v: &Value, depth: usize) -> String {
    // Later items get less room, so one value never fills the page.
    let list = |items: &mut dyn Iterator<Item = String>, total: usize, open: char, close: char| {
        let (mut out, mut n) = (String::new(), 0);
        for t in items.take(ITEMS) {
            if n > 0 && out.chars().count() + t.chars().count() > ROOM >> depth {
                break;
            }
            out += &format!("{}{t}", if n > 0 { ", " } else { "" });
            n += 1;
        }
        if n < total {
            out += &format!(", ... +{}", total - n);
        }
        format!("{open}{out}{close}")
    };
    match v {
        Value::Nil => "null".into(),
        Value::Float(x) => num(*x),
        Value::Str(s) => quoted(s),
        Value::Vec2(v) => nums(&v.to_array()),
        Value::Vec3(v) => nums(&v.to_array()),
        Value::Vec4(v) => nums(&v.to_array()),
        Value::Quat(v) => nums(&v.to_array()),
        Value::Node(n) if n.is_none() => "null".into(),
        Value::Node(n) if w.alive(*n) => format!("<{}>", name(w, *n)),
        Value::Node(_) => "<freed node>".into(),
        Value::List(l) if depth > 1 && l.len() > 3 => format!("[{}]", plural(l.len(), "item")),
        Value::Map(m) if depth > 1 && !m.is_empty() => format!("{{{}}}", plural(m.len(), "key")),
        Value::List(l) => list(&mut l.iter().map(|x| limited(w, x, depth + 1)), l.len(), '[', ']'),
        Value::Map(m) => list(&mut m.iter().map(|(k, x)| format!("{k}: {}", limited(w, x, depth + 1))), m.len(), '{', '}'),
        v => v.to_json().to_string(),
    }
}

/// Characters that end in "..." when there are more.
pub fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { s.chars().take(max.saturating_sub(3)).collect::<String>() + "..." }
}

pub fn quoted(s: &str) -> String {
    let cut: String = s.chars().take(TEXT).collect();
    let rest = s.chars().count().saturating_sub(TEXT);
    let q = serde_json::Value::from(cut).to_string();
    if rest > 0 { format!("{q}... +{rest} characters") } else { q }
}

/// A property value; layer masks with the names of their layers.
pub fn prop(w: &World, hint: Hint, v: &Value) -> String {
    if hint == Hint::Layers {
        let m = v.as_i64() as u32;
        if m == u32::MAX {
            return "all layers".into();
        }
        let names = &w.settings.physics.layers;
        let list: Vec<String> = (0..32).filter(|i| m >> i & 1 == 1).map(|i| names.get(i).cloned().unwrap_or((i + 1).to_string())).collect();
        return format!("layers {}", if list.is_empty() { "none".into() } else { list.join("+") });
    }
    value(w, v)
}

/// Shortest path that commands accept: below the scene root, or absolute.
pub fn name(w: &World, id: NodeId) -> String {
    short(w, &w.path_of(id))
}

pub fn short(w: &World, path: &str) -> String {
    let root = w.scene_root();
    if root == w.root {
        return path.into();
    }
    let scene = w.path_of(root);
    if path == scene {
        return w.node(root).name.to_string();
    }
    path.strip_prefix(&scene).and_then(|p| p.strip_prefix('/')).unwrap_or(path).into()
}

/// `text`, or its first `max` lines and how to see the rest.
pub fn lines(list: Vec<String>, max: usize, how: &str) -> String {
    let n = list.len();
    let mut s = list.into_iter().take(max).collect::<Vec<_>>().join("\n");
    if n > max {
        s += &format!("\n... {} more; {how}", n - max);
    }
    s
}

/// Columns padded to equal width, two spaces apart.
pub fn table(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let wide: Vec<usize> = (0..cols).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0)).collect();
    let line = |r: &Vec<String>| r.iter().enumerate().map(|(i, s)| format!("{s:<w$}", w = wide[i])).collect::<Vec<_>>().join("  ").trim_end().to_string();
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// `1 node`, `3 nodes`.
pub fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_are_short_and_keep_what_matters() {
        for (x, s) in [(0.0, "0"), (-0.0004, "-0.0004"), (1.0 / 3.0, "0.333"), (99.999, "100"), (1234.56, "1234.6"), (-20000.4, "-20000"), (1e-9, "0"), (100.0, "100"), (0.5, "0.5")] {
            assert_eq!(super::num(x), s);
        }
    }
}
