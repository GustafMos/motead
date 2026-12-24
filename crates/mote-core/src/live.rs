//! Changing a running game when its scene files change: only what differs between the old and
//! the new text is applied, so everything else keeps its state.

use crate::scene::{SceneConnection, SceneDoc, SceneProp};
use crate::value::{NodeId, Value};
use crate::world::{Origin, World};
use std::collections::BTreeMap;

impl World {
    /// Apply the edit from `old` to `new` to every live instance of the scene file `path`.
    /// Returns one line per change. Call after [`World::invalidate_asset`].
    pub fn sync_scene(&mut self, path: &str, old: &SceneDoc, new: &SceneDoc) -> Vec<String> {
        self.sync_scene_with(path, old, new, false)
    }

    /// `keep`: leave values alone that the game changed since the old file set them.
    pub(crate) fn sync_scene_with(&mut self, path: &str, old: &SceneDoc, new: &SceneDoc, keep: bool) -> Vec<String> {
        let mut report = Vec::new();
        let roots: Vec<NodeId> = self.subtree(self.root).into_iter().filter(|n| self.origin_in(*n, path).as_deref() == Some(".")).collect();
        for root in roots {
            if self.alive(root) {
                self.sync_instance(path, old, new, root, keep, &mut report);
            }
        }
        report
    }

    fn origin_in(&self, id: NodeId, scene: &str) -> Option<String> {
        self.get_node(id)?.origins.iter().find(|o| &*o.scene == scene).map(|o| o.path.to_string())
    }

    fn sync_instance(&mut self, path: &str, old: &SceneDoc, new: &SceneDoc, root: NodeId, keep: bool, report: &mut Vec<String>) {
        // Live nodes of this instance by their path in the file. Nested copies of the same scene
        // appear later in tree order and are skipped, because the first match wins.
        let mut live: BTreeMap<String, NodeId> = BTreeMap::new();
        for n in self.subtree(root) {
            if let Some(p) = self.origin_in(n, path) {
                live.entry(p).or_insert(n);
            }
        }
        let same_kind = |p: &str| match (old.find(p), new.find(p)) {
            (Some(a), Some(b)) => old.nodes[a].kind == new.nodes[b].kind,
            _ => false,
        };
        for i in 0..old.nodes.len() {
            let p = old.path(i);
            if p != "." && !same_kind(&p) {
                if let Some(id) = live.remove(&p) {
                    if self.alive(id) {
                        report.push(format!("removed {}", self.path_of(id)));
                        self.free_now(id);
                    }
                }
            }
        }
        if !same_kind(".") {
            report.push(format!("{}: the type of the root changed; restart the scene to see it", self.path_of(root)));
        }
        let mut added: Vec<NodeId> = vec![];
        for (i, n) in new.nodes.iter().enumerate() {
            let p = new.path(i);
            let (props, conns): (&[SceneProp], &[SceneConnection]) = match old.find(&p) {
                Some(o) if same_kind(&p) => (&old.nodes[o].props, &old.nodes[o].connections),
                _ => (&[], &[]),
            };
            let is_new = p != "." && !same_kind(&p);
            let id = if is_new {
                let Some(parent) = n.parent.and_then(|x| live.get(&new.path(x)).copied()).filter(|x| self.alive(*x)) else { continue };
                match self.make_scene_node(&n.kind, &n.name, parent) {
                    Ok(id) => {
                        self.node_mut(id).origins.push(Origin { scene: path.into(), path: p.as_str().into() });
                        live.insert(p.clone(), id);
                        if self.node(parent).ready {
                            added.push(id);
                        }
                        id
                    }
                    Err(e) => {
                        self.error("scene", parent, format!("{path}: line {}: {e}", n.line + 1));
                        continue;
                    }
                }
            } else {
                match live.get(&p) {
                    Some(id) if self.alive(*id) => *id,
                    _ => continue,
                }
            };
            for prop in &n.props {
                if props.iter().any(|o| o.key == prop.key && o.value == prop.value) || self.overridden(root, path, &p, &prop.key) {
                    continue;
                }
                if keep && !is_new && !self.is_as_in(id, &prop.key, props.iter().find(|o| o.key == prop.key).map(|o| &o.value)) {
                    continue;
                }
                self.set_scene_prop(id, &prop.key, Value::from_json(&prop.value), path, prop.line + 1);
                if !is_new {
                    report.push(format!("{} {} = {}", self.path_of(id), prop.key, prop.value));
                }
            }
            for gone in props.iter().filter(|o| !n.props.iter().any(|x| x.key == o.key)) {
                if self.overridden(root, path, &p, &gone.key) || (keep && !self.is_as_in(id, &gone.key, Some(&gone.value))) {
                    continue;
                }
                let (target, name) = match gone.key.rsplit_once('.') {
                    Some((sub, name)) => (self.find(id, sub), name),
                    None => (Some(id), gone.key.as_str()),
                };
                if let Some((t, v)) = target.and_then(|t| Some((t, self.default_of(t, name)?))) {
                    self.node_mut(t).script_props.remove(name);
                    if let Err(e) = self.set(t, name, v) {
                        self.error("scene", t, format!("{path}: {e}"));
                    }
                    report.push(format!("{} {} back to its default", self.path_of(t), name));
                }
            }
            let same = |a: &SceneConnection, b: &SceneConnection| a.signal == b.signal && a.target == b.target && a.method == b.method && a.args == b.args;
            for c in conns.iter().filter(|c| !n.connections.iter().any(|x| same(c, x))) {
                if let Some(t) = self.find(id, &c.target) {
                    self.disconnect(id, &c.signal, t, &c.method);
                    report.push(format!("{} disconnected {}", self.path_of(id), c.signal));
                }
            }
            for c in n.connections.iter().filter(|c| !conns.iter().any(|x| same(c, x))) {
                match self.find(id, &c.target) {
                    Some(t) => {
                        let _ = self.connect(id, &c.signal, t, &c.method, c.args.iter().map(Value::from_json).collect(), false);
                        report.push(format!("{} connected {} -> {}.{}", self.path_of(id), c.signal, c.target, c.method));
                    }
                    None => self.error("scene", id, format!("{path}: line {}: no node `{}`", c.line + 1, c.target)),
                }
            }
        }
        for id in added {
            if self.alive(id) {
                report.push(format!("added {}", self.path_of(id)));
                self.enter(id);
            }
        }
    }

    /// Does a property still have the value a scene file gave it, or its default without one?
    fn is_as_in(&self, id: NodeId, key: &str, file: Option<&serde_json::Value>) -> bool {
        let (target, name) = match key.rsplit_once('.') {
            Some((sub, name)) => (self.find(id, sub), name),
            None => (Some(id), key),
        };
        let Some(t) = target else { return false };
        let Some(now) = self.get(t, name) else { return true };
        let Some(was) = file.map(Value::from_json).or_else(|| self.default_of(t, name)) else { return false };
        if let (Value::Node(n), Value::Str(p)) = (&now, &was) {
            return self.find(t, p) == Some(*n);
        }
        was.coerce(now.ty()).is_ok_and(|v| v == now)
    }

    /// A scene that instances this one sets the same property itself.
    fn overridden(&self, root: NodeId, scene: &str, node_path: &str, key: &str) -> bool {
        let full = if node_path == "." { key.to_string() } else if key.contains('.') { format!("{node_path}/{key}") } else { format!("{node_path}.{key}") };
        self.node(root).origins.iter().filter(|o| &*o.scene != scene).any(|o| {
            self.load_scene(&o.scene).ok().and_then(|d| Some(d.nodes[d.find(&o.path)?].props.iter().any(|p| p.key == full))).unwrap_or(false)
        })
    }

    /// Value a property has when no scene sets it.
    pub fn default_of(&self, id: NodeId, name: &str) -> Option<Value> {
        let n = self.get_node(id)?;
        let ty = n.node_type();
        if let Some(p) = ty.prop(name) {
            return Some(ty.defaults[p].clone());
        }
        let class = n.str(crate::nodes::Node::script);
        // `Gone` and `gone` are the same export, as when a scene sets it.
        let plain = |n: &str| n.replace('_', "").to_lowercase();
        self.host()?.classes().into_iter().find(|c| c.name == class)?.exports.into_iter().find(|e| plain(&e.name) == plain(name)).map(|e| Value::from_json(&e.default))
    }

    /// Mark nodes that use a resource file as changed, so modules read it again.
    pub fn touch_users(&mut self, path: &str) -> usize {
        let users: Vec<NodeId> = self.subtree(self.root).into_iter().filter(|n| self.node(*n).props.iter().any(|v| v.as_str().split('#').next() == Some(path))).collect();
        for id in &users {
            self.touch(*id);
        }
        users.len()
    }
}
