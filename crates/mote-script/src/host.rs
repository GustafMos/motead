//! `CSharpHost`: the engine's `ScriptHost`, working over any `Bridge`.

use crate::bridge::{dispatch, Access, Bridge};
use crate::ops::{registry_hash, script as op, ABI};
use mote_core::input::InputEvent;
use mote_core::registry::suggest;
use mote_core::value::{put_str, Reader};
use mote_core::world::{Args, CallResult, Callback, ScriptClass, ScriptMember};
use mote_core::{nodes, NodeId, ScriptHost, Value, World};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

struct Class {
    info: ScriptClass,
    /// Every callable method, inherited and private ones included.
    methods: HashSet<String>,
    /// Exported field by its name in lower case without underscores.
    exports: HashMap<String, String>,
    /// Bit per `Callback`, and bit 7 for `_Input`: what the class overrides.
    callbacks: u8,
}

const INPUT_BIT: u8 = 7;

pub struct CSharpHost {
    bridge: Box<dyn Bridge>,
    classes: RefCell<HashMap<String, Class>>,
    buffer: Cell<Vec<u8>>,
}

fn fold(name: &str) -> String {
    name.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect()
}
/// `take_damage` -> `TakeDamage`. Names in Pascal case stay as they are.
pub(crate) fn pascal(name: &str) -> String {
    let mut up = true;
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}
/// `MaxHealth` -> `max_health`, `HP` -> `hp`, `Node2D` -> `node_2d`.
pub(crate) fn snake(name: &str) -> String {
    let c: Vec<char> = name.trim_start_matches('_').chars().collect();
    let mut out = String::new();
    for i in 0..c.len() {
        let starts = c[i].is_uppercase() && i > 0 && c[i - 1] != '_' && (!c[i - 1].is_uppercase() || c.get(i + 1).is_some_and(|n| n.is_lowercase()));
        if starts {
            out.push('_');
        }
        out.extend(c[i].to_lowercase());
    }
    out
}

fn put_values(o: &mut Vec<u8>, v: &[Value]) {
    o.extend((v.len() as u32).to_le_bytes());
    v.iter().for_each(|x| x.encode(o));
}

impl CSharpHost {
    /// Connect to compiled scripts: a `CoreClr`, `NativeLibrary`, `StaticBridge` or `BrowserBridge`.
    pub fn new(bridge: impl Bridge + 'static) -> Result<CSharpHost, String> {
        let h = CSharpHost { bridge: Box::new(bridge), classes: Default::default(), buffer: Default::default() };
        h.init()?;
        Ok(h)
    }

    fn init(&self) -> Result<(), String> {
        let mut m = ABI.to_le_bytes().to_vec();
        m.extend(registry_hash().to_le_bytes());
        self.send(Access::None, op::INIT, &m)?;
        let v = self.value(Access::None, op::CLASSES, &[])?;
        let members = |v: &Value| -> Vec<ScriptMember> {
            let text = |m: &Value, k: &str| m.field(k).as_str().to_string();
            v.as_list().iter().map(|m| ScriptMember { name: text(m, "name"), ty: text(m, "ty"), doc: text(m, "doc"), default: m.field("default").to_json() }).collect()
        };
        let mut classes = HashMap::new();
        for c in v.as_list() {
            let text = |k: &str| c.field(k).as_str().to_string();
            let mut exports = members(c.field("exports"));
            let by_name = exports.iter().map(|e| (fold(&e.name), e.name.clone())).collect();
            exports.iter_mut().for_each(|e| e.name = snake(&e.name));
            let methods = members(c.field("methods"));
            let class = Class {
                methods: methods.iter().map(|m| m.name.clone()).collect(),
                exports: by_name,
                callbacks: c.field("callbacks").as_i64() as u8,
                info: ScriptClass { name: text("name"), base: text("base"), doc: text("doc"), file: text("file"), exports, methods, signals: members(c.field("signals")) },
            };
            classes.insert(class.info.name.clone(), class);
        }
        self.classes.replace(classes);
        Ok(())
    }

    fn send(&self, w: Access, op: i32, input: &[u8]) -> Result<Vec<u8>, String> {
        dispatch(&*self.bridge, w, op, input)
    }
    fn value(&self, w: Access, op: i32, input: &[u8]) -> CallResult {
        let out = self.send(w, op, input)?;
        Reader::new(&out).value().ok_or_else(|| "malformed answer from C#".into())
    }
    fn class_of<'a>(&self, w: &'a World, node: NodeId) -> &'a str {
        w.get_node(node).map_or("", |n| n.str(nodes::Node::script))
    }
    fn export(&self, w: &World, node: NodeId, name: &str) -> Option<String> {
        self.classes.borrow().get(self.class_of(w, node))?.exports.get(&fold(name)).cloned()
    }
    fn method(&self, w: &World, node: NodeId, name: &str) -> Option<String> {
        // Handlers without a name of their own: lambdas and pending `await`s.
        if name.starts_with('@') {
            return Some(name.into());
        }
        let classes = self.classes.borrow();
        let c = classes.get(self.class_of(w, node))?;
        if c.methods.contains(name) {
            return Some(name.into());
        }
        let p = pascal(name);
        (c.methods.contains(&p) && !w.node(node).node_type().has_method(name)).then_some(p)
    }

    /// Run a callback over the nodes whose class overrides it.
    fn batch(&self, w: &mut World, op: i32, mut m: Vec<u8>, nodes: &[NodeId], bit: u8) {
        let at = m.len();
        m.extend([0; 4]);
        let mut n = 0u32;
        {
            let classes = self.classes.borrow();
            let mut last: (&str, bool) = ("", false);
            for id in nodes {
                let Some(node) = w.get_node(*id) else { continue };
                let class = node.str(nodes::Node::script);
                if class != last.0 {
                    last = (class, classes.get(class).is_some_and(|c| c.callbacks >> bit & 1 == 1));
                }
                if last.1 {
                    m.extend(id.0.to_le_bytes());
                    n += 1;
                }
            }
        }
        // C# also resumes `await`s in the process callback, so that one always runs.
        if n > 0 || (op == op::CALLBACK && bit == Callback::Process as u8) {
            m[at..at + 4].copy_from_slice(&n.to_le_bytes());
            if let Err(e) = self.send(Access::Write(w), op, &m) {
                w.error("script", NodeId::NONE, e);
            }
        }
        self.buffer.set(m);
    }

    /// Methods that are waiting in an `await`. Such waits are lost when a snapshot is loaded in
    /// another process or after they have continued, so an exact rewind starts from a moment
    /// where this is empty and replays the input from there.
    pub fn waiting(&self, w: &World) -> Vec<String> {
        let v = self.value(Access::Read(w), op::WAITING, &[]).unwrap_or_default();
        v.as_list().iter().map(|s| s.as_str().to_string()).collect()
    }

    /// Replace the scripts by a newly built assembly and keep the game running: fields keep
    /// their values by name, except those that still have their old default. On an error the old
    /// code stays active. Only `CoreClr` can do this.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn reload(&self, w: &mut World, assembly: &std::path::Path) -> Result<(), String> {
        let state = self.send(Access::Read(w), op::SAVE, &[1])?;
        let old: BTreeMap<String, HashSet<String>> = self.classes.borrow().iter().map(|(k, c)| (k.clone(), c.exports.keys().cloned().collect())).collect();
        self.bridge.swap(assembly)?;
        self.init()?;
        let scripted: Vec<NodeId> = w.tree_order().iter().copied().filter(|n| !self.class_of(w, *n).is_empty()).collect();
        let mut fresh = Vec::new();
        for id in scripted {
            let class = self.class_of(w, id).to_string();
            if !w.node(id).script_attached {
                fresh.push(id);
            } else if !self.has_class(&class) {
                w.node_mut(id).script_attached = false;
                w.error("script", id, format!("class {class} no longer exists; the node has no script until it returns"));
            }
        }
        let mut m = vec![1];
        m.extend(state);
        self.send(Access::Write(w), op::LOAD, &m)?;
        // Values that the scene gives to exports which the old code did not have.
        for id in w.tree_order().iter().copied() {
            let n = w.node(id);
            if !n.script_attached {
                continue;
            }
            let class = self.class_of(w, id).to_string();
            let known = old.get(&class);
            for (k, v) in n.script_props.clone() {
                if known.is_none_or(|k2| !k2.contains(&fold(&k))) {
                    if let Some(Err(e)) = self.set(w, id, &k, v) {
                        w.error("script", id, format!("{k}: {e}"));
                    }
                }
            }
        }
        // Nodes that had no working script until now start like new ones.
        for id in &fresh {
            w.attach_script(*id);
        }
        fresh.retain(|n| w.get_node(*n).is_some_and(|n| n.script_attached && n.ready));
        self.callback(w, &fresh, Callback::EnterTree, 0.0);
        self.callback(w, &fresh, Callback::Ready, 0.0);
        Ok(())
    }
}

impl ScriptHost for CSharpHost {
    fn classes(&self) -> Vec<ScriptClass> {
        let mut v: Vec<_> = self.classes.borrow().values().map(|c| c.info.clone()).collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }
    fn has_class(&self, name: &str) -> bool {
        self.classes.borrow().contains_key(name)
    }

    fn attach(&self, w: &mut World, node: NodeId, class: &str) -> Result<(), String> {
        if !self.has_class(class) {
            let classes = self.classes.borrow();
            let names: Vec<&str> = classes.keys().map(String::as_str).collect();
            let hint = suggest(class, names.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            return Err(format!("no script class `{class}`.{hint} A script class derives from a node type, as in `public partial class {} : Node2D`.", pascal(class)));
        }
        let mut m = node.0.to_le_bytes().to_vec();
        m.extend(w.node(node).ty.to_le_bytes());
        put_str(&mut m, class);
        self.send(Access::Write(w), op::ATTACH, &m).map(|_| ())
    }

    fn detach(&self, w: &mut World, node: NodeId) {
        let _ = self.send(Access::Write(w), op::DETACH, &node.0.to_le_bytes());
    }

    fn callback(&self, w: &mut World, nodes: &[NodeId], cb: Callback, dt: f64) {
        let mut m = self.buffer.take();
        m.clear();
        m.push(cb as u8);
        m.extend(dt.to_le_bytes());
        self.batch(w, op::CALLBACK, m, nodes, cb as u8);
    }

    fn input(&self, w: &mut World, nodes: &[NodeId], e: &InputEvent) {
        let mut m = self.buffer.take();
        m.clear();
        Value::from_json(&serde_json::to_value(e).unwrap_or_default()).encode(&mut m);
        self.batch(w, op::INPUT, m, nodes, INPUT_BIT);
    }

    fn has_method(&self, w: &World, node: NodeId, method: &str) -> bool {
        self.method(w, node, method).is_some()
    }

    fn call(&self, w: &mut World, node: NodeId, method: &str, args: Args) -> CallResult {
        let name = self.method(w, node, method).ok_or_else(|| format!("{} has no method `{method}`", self.class_of(w, node)))?;
        let mut m = node.0.to_le_bytes().to_vec();
        put_str(&mut m, &name);
        put_values(&mut m, args);
        self.value(Access::Write(w), op::CALL, &m)
    }

    fn get(&self, w: &World, node: NodeId, name: &str) -> Option<Value> {
        let field = self.export(w, node, name)?;
        let mut m = node.0.to_le_bytes().to_vec();
        put_str(&mut m, &field);
        self.value(Access::Read(w), op::GET, &m).ok()
    }

    fn set(&self, w: &mut World, node: NodeId, name: &str, v: Value) -> Option<Result<(), String>> {
        let field = self.export(w, node, name)?;
        let mut m = node.0.to_le_bytes().to_vec();
        put_str(&mut m, &field);
        v.encode(&mut m);
        Some(self.send(Access::Write(w), op::SET, &m).map(|_| ()))
    }

    fn set_field(&self, w: &mut World, node: NodeId, name: &str, v: Value) -> Option<Result<(), String>> {
        let state = self.state(w, node);
        let field = state.contains_key(name).then_some(name).or_else(|| state.keys().map(String::as_str).find(|k| fold(k) == fold(name)))?;
        let mut m = node.0.to_le_bytes().to_vec();
        put_str(&mut m, field);
        v.encode(&mut m);
        Some(self.send(Access::Write(w), op::SET, &m).map(|_| ()))
    }

    fn state(&self, w: &World, node: NodeId) -> BTreeMap<String, Value> {
        let v = self.value(Access::Read(w), op::STATE, &node.0.to_le_bytes()).unwrap_or_default();
        v.as_map().cloned().unwrap_or_default()
    }

    fn field(&self, w: &World, node: NodeId, name: &str) -> Option<Value> {
        let mut m = node.0.to_le_bytes().to_vec();
        put_str(&mut m, name);
        self.value(Access::Read(w), op::FIELD, &m).ok()?.as_list().first().cloned()
    }

    fn save(&self, w: &World) -> Vec<u8> {
        match self.send(Access::Read(w), op::SAVE, &[0]) {
            Ok(b) => b,
            // `load` refuses this with the reason; `save` has no way to fail.
            Err(e) => [b"!".as_slice(), e.as_bytes()].concat(),
        }
    }

    fn load(&self, w: &mut World, data: &[u8]) -> Result<(), String> {
        if let Some(e) = data.strip_prefix(b"!") {
            return Err(format!("the snapshot has no script state: {}", String::from_utf8_lossy(e)));
        }
        let mut m = vec![0];
        m.extend(data);
        self.send(Access::Write(w), op::LOAD, &m).map(|_| ())
    }

    fn load_shared(&self, w: &mut World, data: &[u8]) -> Result<(), String> {
        if let Some(e) = data.strip_prefix(b"!") {
            return Err(format!("the host could not send its scripts: {}", String::from_utf8_lossy(e)));
        }
        self.send(Access::Write(w), op::LOAD_SHARED, &[[0].as_slice(), data].concat()).map(|_| ())
    }

    fn shared_parts(&self, w: &World) -> BTreeMap<String, u64> {
        let nodes: Vec<NodeId> = w.shared_nodes().into_iter().filter(|n| w.node(*n).script_attached).collect();
        let mut m = (nodes.len() as u32).to_le_bytes().to_vec();
        nodes.iter().for_each(|n| m.extend(n.0.to_le_bytes()));
        let mut out = BTreeMap::new();
        match self.send(Access::Read(w), op::SHARED, &m) {
            Ok(b) => {
                let mut r = Reader::new(&b);
                for _ in 0..r.u32().unwrap_or(0) {
                    let (Some(k), Some(v)) = (r.str(), r.u64()) else { break };
                    out.insert(k.to_string(), v);
                }
            }
            Err(e) => {
                out.insert(format!("scripts: {e}"), 0);
            }
        }
        out
    }

    fn order(&self, w: &mut World, node: NodeId, seat: u8, method: &str, args: Args) -> CallResult {
        let mut m = node.0.to_le_bytes().to_vec();
        m.push(seat);
        put_str(&mut m, method);
        put_values(&mut m, args);
        self.send(Access::Write(w), op::ORDER, &m).map(|_| Value::Nil)
    }

    fn save_lasting(&self, w: &World) -> Vec<u8> {
        self.send(Access::Read(w), op::SAVE, &[1]).unwrap_or_else(|e| [b"!".as_slice(), e.as_bytes()].concat())
    }

    fn load_lasting(&self, w: &mut World, data: &[u8]) -> Result<(), String> {
        if let Some(e) = data.strip_prefix(b"!") {
            return Err(format!("the saved game has no script state: {}", String::from_utf8_lossy(e)));
        }
        for id in w.tree_order().iter().copied().collect::<Vec<_>>() {
            let class = self.class_of(w, id).to_string();
            if w.node(id).script_attached && !self.has_class(&class) {
                w.node_mut(id).script_attached = false;
                w.log(mote_core::world::Level::Warning, "save", id, format!("class {class} no longer exists; the node has no script"));
            }
        }
        self.send(Access::Write(w), op::LOAD, &[[1].as_slice(), data].concat()).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_convert_both_ways() {
        for (p, s) in [("MaxHealth", "max_health"), ("HP", "hp"), ("OnHTTPReply", "on_http_reply"), ("X", "x")] {
            assert_eq!(snake(p), s);
        }
        assert_eq!(pascal("take_damage"), "TakeDamage");
        assert_eq!(pascal("OnHit"), "OnHit");
        assert_eq!(fold("_maxHealth"), fold("max_health"));
    }
}
