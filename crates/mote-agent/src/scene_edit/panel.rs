//! What the page of the editor shows: the shelf, the outline of the scene, and the values of what is selected.

use super::*;
use mote_core::{Hint, Ty};

/// One value of the selected node.
pub struct Row {
    pub prop: String,
    /// `text`, `check`, `range`, `choice`.
    pub kind: &'static str,
    pub ty: Ty,
    pub value: Json,
    pub shown: String,
    hint: Hint,
    pub moved: bool,
}

/// One node of the outline.
pub struct Leaf {
    pub path: String,
    name: String,
    kind: String,
    depth: usize,
}

fn words(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Number(n) => n.as_f64().map_or(n.to_string(), show::num),
        Json::Array(a) if !a.is_empty() && a.iter().all(Json::is_number) => a.iter().map(words).collect::<Vec<_>>().join(", "),
        Json::Null => String::new(),
        v => mote_core::scene::compact(v),
    }
}

impl Row {
    fn new(prop: &str, ty: Ty, hint: Hint, v: &Value) -> Option<Row> {
        let kind = match (ty, hint) {
            (Ty::Bool, _) => "check",
            (_, Hint::Enum(_)) => "choice",
            (Ty::Float, Hint::Range(a, b)) if b - a <= 100.0 => "range",
            _ => "text",
        };
        let value = v.to_json();
        let shown = words(&value);
        // Long lists and meshes are not for typing.
        (shown.len() <= 160).then(|| Row { prop: prop.into(), kind, ty, value, shown, hint, moved: false })
    }

    /// What somebody typed.
    pub fn read(&self, text: &str) -> Result<Json, String> {
        let text = text.trim();
        let number = |t: &str| t.trim().replace(',', ".").parse::<f64>().map_err(|_| format!("`{}` is not a number.", t.trim()));
        Ok(match self.ty {
            Ty::Int => json!(number(text)?.round() as i64),
            Ty::Float => json!(number(text)?),
            Ty::Vec2 | Ty::Vec3 | Ty::Vec4 | Ty::Quat => {
                let parts: Vec<Json> = text.trim_matches(['[', ']', '(', ')']).split([',', ' ', ';']).filter(|t| !t.is_empty()).map(|t| number(t).map(Json::from)).collect::<Result<_, _>>()?;
                let want = match self.ty { Ty::Vec2 => 2, Ty::Vec3 => 3, _ => 4 };
                // One number for a size means all sides.
                match parts.len() {
                    1 if self.prop == "scale" || self.prop == "size" => vec![parts[0].clone(); want].into(),
                    n if n == want => parts.into(),
                    _ => return Err(format!("Write {want} numbers, such as {}.", ["1, 2", "1, 2, 3", "1, 2, 3, 4"][want - 2])),
                }
            }
            Ty::List | Ty::Map | Ty::Any => serde_json::from_str(text).unwrap_or_else(|_| text.into()),
            _ => text.into(),
        })
    }
}

const FIRST: &[&str] = &["position", "rotation_degrees", "rotation", "scale", "visible"];

impl Editor {
    /// Read the scene for the page. Not every frame.
    pub(super) fn look(&mut self, s: &Session) {
        let w = &s.game.world;
        // While somebody types, the rows must stay where they are.
        if self.typed.is_none() && !self.panel.focused().starts_with("p-") {
            self.rows = self.picked.as_ref().filter(|p| w.alive(p.node) && p.offer.is_none() && p.copy.is_none()).map(|p| rows(w, p.node, self.every)).unwrap_or_default();
        } else if let Some(p) = self.picked.as_ref().filter(|p| w.alive(p.node)) {
            for r in &mut self.rows {
                if let Some(v) = w.get(p.node, &r.prop) {
                    (r.value, r.shown) = (v.to_json(), words(&v.to_json()));
                }
            }
        }
        self.outline.clear();
        if !self.tree {
            return;
        }
        let mut stack = vec![(w.scene_root(), 0)];
        while let Some((id, depth)) = stack.pop() {
            let Some(n) = w.get_node(id).filter(|n| &*n.name != "EditGhost") else { continue };
            let kind = n.node_type().name();
            let fits = self.find.is_empty() || n.name.to_lowercase().contains(&self.find) || kind.to_lowercase().contains(&self.find);
            // Searching goes everywhere; browsing shows what files name, and opens the way to what is selected.
            let way = self.picked.as_ref().is_some_and(|p| p.path.starts_with(&w.path_of(id)));
            if fits {
                self.outline.push(Leaf { path: w.path_of(id), name: n.name.to_string(), kind: kind.into(), depth });
            }
            if self.outline.len() >= 250 {
                break;
            }
            if !self.find.is_empty() || depth < 1 || way || n.origins.len() < 2 && depth < 3 {
                stack.extend(n.children.iter().rev().filter(|c| !self.find.is_empty() || !w.node(**c).origins.is_empty()).map(|c| (*c, depth + 1)));
            }
        }
    }

    pub(super) fn page(&self, s: &Session) -> Json {
        let w = &s.game.world;
        let mut groups: Vec<(String, Vec<Json>)> = vec![];
        if !self.tree {
            for (i, t) in self.shelf.things.iter().enumerate() {
                if !self.find.is_empty() && !t.name.to_lowercase().contains(&self.find) && !t.group.to_lowercase().contains(&self.find) {
                    continue;
                }
                let on = self.placing.as_ref().is_some_and(|p| p.thing == *t) || self.town.as_ref().is_some_and(|x| x.file == t.what);
                let item = json!({"i": i, "name": t.name, "on": on});
                match groups.iter_mut().find(|g| g.0 == t.group) {
                    Some(g) => g.1.push(item),
                    None => groups.push((t.group.clone(), vec![item])),
                }
            }
        }
        let picked = self.picked.as_ref().map(|p| {
            let (mut kind, mut note) = (String::new(), String::new());
            if let Some(o) = &p.offer {
                kind = "made by the game".into();
                note = format!("Move, turn, copy or remove it: then it belongs to {}.", if o.into.is_empty() { "the scene" } else { &o.into });
            } else if let Some(n) = w.get_node(p.node) {
                kind = n.node_type().name().into();
                note = match origin(s, p.node) {
                    Some(o) if *o.scene == *w.current_scene => format!("in {}", o.scene),
                    Some(o) => format!("in {}, wherever that is used", o.scene),
                    None => "Made by a script while the game runs. Changes last until it is made again.".into(),
                };
            }
            let name = match (&p.offer, p.copy) {
                (None, Some(i)) => format!("{}, number {}", p.path.rsplit('/').next().unwrap_or(""), i + 1),
                _ => p.path.rsplit('/').next().unwrap_or("").to_string(),
            };
            let rows: Vec<Json> = self.rows.iter().enumerate().map(|(i, r)| {
                let (lo, hi) = if let Hint::Range(a, b) = r.hint { (a, b) } else { (0.0, 1.0) };
                let options: &[&str] = if let Hint::Enum(o) = r.hint { o } else { &[] };
                json!({"i": i, "name": crate::playtest::changes::human(&r.prop), "kind": r.kind, "value": if r.kind == "text" { json!(r.shown) } else { r.value.clone() }, "shown": r.shown, "min": lo, "max": hi, "options": options})
            }).collect();
            json!({"name": name, "kind": kind, "note": note, "rows": rows, "free": p.offer.is_none()})
        });
        let (undo, redo) = self.history.can();
        json!({
            "scene": w.current_scene, "running": !s.held, "tree": self.tree, "undo": undo, "redo": redo, "away": self.eye.is_some(),
            "groups": groups.into_iter().map(|(name, things)| json!({"name": name, "things": things})).collect::<Vec<_>>(),
            "leaves": self.outline.iter().enumerate().map(|(i, l)| json!({"i": i, "name": l.name, "kind": l.kind, "pad": l.depth * 14 + 10, "on": self.picked.as_ref().is_some_and(|p| p.path == l.path)})).collect::<Vec<_>>(),
            "picked": picked, "every": self.every, "together": s.game.before_a_change(),
            "placing": self.placing.as_ref().map(|p| json!({"name": p.thing.name, "turn": p.turn.round(), "size": (p.size * 100.0).round()})), "strew": self.strew,
            "town": self.town_page(s),
            "told": self.told, "bad": self.bad,
        })
    }
}

fn rows(w: &World, id: NodeId, every: bool) -> Vec<Row> {
    let n = w.node(id);
    let ty = n.node_type();
    let mut out: Vec<Row> = FIRST.iter().filter(|p| !(n.is(nodes::Node3D::ID) && **p == "rotation")).filter_map(|p| {
        let i = ty.prop(p)?;
        Row::new(p, ty.props[i].ty, ty.props[i].hint, &w.get(id, p)?)
    }).collect();
    if let Some(h) = w.host().filter(|_| n.script_attached) {
        let class = n.str(nodes::Node::script);
        for e in h.classes().into_iter().filter(|c| c.name == class).flat_map(|c| c.exports) {
            let Some(v) = w.get(id, &e.name) else { continue };
            out.extend(Row::new(&e.name, v.ty(), Hint::None, &v));
        }
    }
    let base = mote_core::registry::registry().find("Node").map_or(0, |t| t.props.len());
    for (i, p) in ty.props.iter().enumerate() {
        let hidden = matches!(p.hint, Hint::State | Hint::Virtual) || FIRST.contains(&p.name) || p.name == "quaternion" || i < base && !every;
        // What the scene sets, and what people turn most often.
        let told = n.props[i] != ty.defaults[i] || p.name.contains("color") || p.name.contains("energy") || p.name.ends_with("range");
        if !hidden && (every || told) {
            out.extend(w.get(id, p.name).and_then(|v| Row::new(p.name, p.ty, p.hint, &v)));
        }
    }
    out.truncate(60);
    out
}
