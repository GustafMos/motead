//! Exact save and restore of a running game, and readable differences between two moments.
//! Restoring and feeding the same input gives the same future: rewind, replay and "what if"
//! are all built on this.

use crate::anim::Tween;
use crate::registry::registry;
use crate::value::{put_str, NodeId, Reader, Value};
use crate::world::{Connection, Deferred, Node, Origin, World};
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};

const MAGIC: u32 = 0x4d53_0002;

fn put_list(out: &mut Vec<u8>, v: &[Value]) {
    out.extend((v.len() as u32).to_le_bytes());
    v.iter().for_each(|x| x.encode(out));
}
fn put_blob(out: &mut Vec<u8>, b: &[u8]) {
    out.extend((b.len() as u32).to_le_bytes());
    out.extend(b);
}
fn read_list(r: &mut Reader) -> Option<Vec<Value>> {
    let n = r.u32()?;
    (0..n).map(|_| r.value()).collect()
}
fn read_blob<'a>(r: &mut Reader<'a>) -> Option<&'a [u8]> {
    let n = r.u32()? as usize;
    r.take(n)
}

impl World {
    pub fn save_snapshot(&self) -> Vec<u8> {
        self.snapshot(false)
    }

    /// `lasting` makes the script part readable for later versions of the scripts.
    pub(crate) fn snapshot(&self, lasting: bool) -> Vec<u8> {
        let mut o = Vec::new();
        o.extend(MAGIC.to_le_bytes());
        for x in [self.tick, self.time.to_bits(), self.time_scale.to_bits(), self.rng, self.rev, self.root.0] {
            o.extend(x.to_le_bytes());
        }
        o.push(self.paused as u8);
        put_str(&mut o, &self.current_scene);
        put_str(&mut o, self.pending_scene.as_deref().unwrap_or(""));
        put_str(&mut o, &serde_json::to_string(&self.input).expect("input state"));
        self.user.to_value().encode(&mut o);
        o.extend((self.slots.len() as u32).to_le_bytes());
        for g in &self.generations {
            o.extend(g.to_le_bytes());
        }
        o.extend((self.free.len() as u32).to_le_bytes());
        for f in &self.free {
            o.extend(f.to_le_bytes());
        }
        for n in &self.slots {
            let Some(n) = n else {
                o.push(0);
                continue;
            };
            o.push(1 | (n.ready as u8) << 1 | (n.script_attached as u8) << 2 | (n.freeing as u8) << 3 | (n.script_checked as u8) << 4);
            o.extend(n.id.0.to_le_bytes());
            o.extend(n.parent.0.to_le_bytes());
            o.extend(n.rev.to_le_bytes());
            put_str(&mut o, &n.name);
            put_str(&mut o, n.node_type().name());
            o.extend((n.children.len() as u32).to_le_bytes());
            for c in &n.children {
                o.extend(c.0.to_le_bytes());
            }
            let defaults = &n.node_type().defaults;
            let changed: Vec<usize> = (0..n.props.len()).filter(|i| n.props[*i] != defaults[*i]).collect();
            o.extend((changed.len() as u32).to_le_bytes());
            for i in changed {
                o.extend((i as u32).to_le_bytes());
                n.props[i].encode(&mut o);
            }
            o.extend((n.connections.len() as u32).to_le_bytes());
            for c in &n.connections {
                put_str(&mut o, &c.signal);
                o.extend(c.target.0.to_le_bytes());
                put_str(&mut o, &c.method);
                put_list(&mut o, &c.args);
                o.push(c.one_shot as u8);
            }
            Value::from(n.script_props.clone()).encode(&mut o);
            o.extend((n.origins.len() as u32).to_le_bytes());
            for x in &n.origins {
                put_str(&mut o, &x.scene);
                put_str(&mut o, &x.path);
            }
        }
        o.extend((self.tweens.len() as u32).to_le_bytes());
        for t in &self.tweens {
            o.extend(t.node.0.to_le_bytes());
            put_str(&mut o, &t.prop);
            o.push(t.from.is_some() as u8);
            t.from.clone().unwrap_or_default().encode(&mut o);
            t.to.encode(&mut o);
            for x in [t.duration, t.delay, t.elapsed] {
                o.extend(x.to_le_bytes());
            }
            put_str(&mut o, &t.easing);
            put_str(&mut o, &t.signal);
        }
        o.extend((self.deferred.len() as u32).to_le_bytes());
        for d in &self.deferred {
            let (kind, node, name, args) = match d {
                Deferred::Emit { node, signal, args } => (0, node, signal, args),
                Deferred::Call { node, method, args } => (1, node, method, args),
            };
            o.push(kind);
            o.extend(node.0.to_le_bytes());
            put_str(&mut o, name);
            put_list(&mut o, args);
        }
        o.extend((self.to_free.len() as u32).to_le_bytes());
        for n in &self.to_free {
            o.extend(n.0.to_le_bytes());
        }
        let mods: Vec<_> = self.modules.iter().flatten().collect();
        o.extend((mods.len() as u32).to_le_bytes());
        for m in mods {
            put_str(&mut o, m.name());
            put_blob(&mut o, &m.save());
        }
        let script = self.host.as_ref().map(|h| if lasting { h.save_lasting(self) } else { h.save(self) }).unwrap_or_default();
        put_blob(&mut o, &script);
        o
    }

    /// Restore a snapshot of the same project. The log and event history are kept.
    pub fn load_snapshot(&mut self, data: &[u8]) -> Result<(), String> {
        self.try_load(&mut Reader::new(data), None).ok_or("damaged snapshot, or one from another engine version")?
    }

    /// `names` come with a saved game, which may be from another version.
    pub(crate) fn try_load(&mut self, r: &mut Reader, names: Option<(&crate::saves::Schema, &BTreeMap<String, u32>)>) -> Option<Result<(), String>> {
        if r.u32()? != MAGIC {
            return None;
        }
        // Read everything before changing anything, so a bad file leaves the game as it was.
        let head: Vec<u64> = (0..6).map(|_| r.u64()).collect::<Option<_>>()?;
        let paused = r.u8()? != 0;
        let scene = r.str()?.to_string();
        let pending = r.str()?.to_string();
        let input = serde_json::from_str(r.str()?).ok()?;
        let user = crate::saves::User::from_value(&r.value()?);
        let count = r.u32()? as usize;
        let generations = (0..count).map(|_| r.u32()).collect::<Option<Vec<_>>>()?;
        let free = (0..r.u32()?).map(|_| r.u32()).collect::<Option<Vec<_>>>()?;
        let mut slots: Vec<Option<Box<Node>>> = Vec::new();
        let reg = registry();
        for _ in 0..count {
            let flags = r.u8()?;
            if flags == 0 {
                slots.push(None);
                continue;
            }
            let (id, parent, rev) = (NodeId(r.u64()?), NodeId(r.u64()?), r.u64()?);
            let name = r.str()?.into();
            let ty = reg.find(r.str()?)?;
            let children = (0..r.u32()?).map(|_| r.u64().map(NodeId)).collect::<Option<Vec<_>>>()?;
            let mut props = ty.defaults.clone();
            for _ in 0..r.u32()? {
                let (i, v) = (r.u32()? as usize, r.value()?);
                match names {
                    None => *props.get_mut(i)? = v,
                    Some((schema, _)) => {
                        if let Some(p) = ty.prop(schema.get(ty.name())?.get(i)?) {
                            if let Ok(v) = World::check_prop(ty, p, v) {
                                props[p] = v;
                            }
                        }
                    }
                }
            }
            let mut connections = vec![];
            for _ in 0..r.u32()? {
                connections.push(Connection { signal: r.str()?.into(), target: NodeId(r.u64()?), method: r.str()?.into(), args: read_list(r)?, one_shot: r.u8()? != 0 });
            }
            let script_props = r.value()?.as_map()?.clone();
            let mut origins = vec![];
            for _ in 0..r.u32()? {
                origins.push(Origin { scene: r.str()?.into(), path: r.str()?.into() });
            }
            slots.push(Some(Box::new(Node {
                id, name, ty: ty.id, parent, children, props, rev, connections, script_props, origins,
                ready: flags & 2 != 0, script_attached: flags & 4 != 0, freeing: flags & 8 != 0, script_checked: flags & 16 != 0,
            })));
        }
        let mut tweens = vec![];
        for _ in 0..r.u32()? {
            let (node, prop, has) = (NodeId(r.u64()?), r.str()?.into(), r.u8()? != 0);
            let (from, to) = (r.value()?, r.value()?);
            let mut f = || r.u64().map(f64::from_bits);
            let (duration, delay, elapsed) = (f()?, f()?, f()?);
            tweens.push(Tween { node, prop, from: has.then_some(from), to, duration, delay, elapsed, easing: r.str()?.into(), signal: r.str()?.into() });
        }
        let mut deferred = VecDeque::new();
        for _ in 0..r.u32()? {
            let (kind, node, name, args) = (r.u8()?, NodeId(r.u64()?), r.str()?.into(), read_list(r)?);
            deferred.push_back(if kind == 0 { Deferred::Emit { node, signal: name, args } } else { Deferred::Call { node, method: name, args } });
        }
        let to_free = (0..r.u32()?).map(|_| r.u64().map(NodeId)).collect::<Option<Vec<_>>>()?;
        let mut mods = BTreeMap::new();
        for _ in 0..r.u32()? {
            mods.insert(r.str()?.to_string(), read_blob(r)?);
        }
        let script = read_blob(r)?;

        self.tick = head[0];
        self.time = f64::from_bits(head[1]);
        self.time_scale = f64::from_bits(head[2]);
        self.rng = head[3];
        self.rev = head[4];
        self.root = NodeId(head[5]);
        self.paused = paused;
        self.current_scene = scene;
        self.pending_scene = (!pending.is_empty()).then_some(pending);
        self.input = input;
        self.user = user;
        self.generations = generations;
        self.free = free;
        self.by_type.clear();
        self.slots = slots;
        for id in self.subtree(self.root) {
            self.by_type.entry(self.node(id).ty).or_default().insert(id);
        }
        self.tweens = tweens;
        self.deferred = deferred;
        self.to_free = to_free;
        (self.quit_requested, self.fullscreen_requested) = (false, false);
        self.tree_rev += 1;
        self.restores += 1;
        self.changes.forget();
        self.invalidate_caches();
        for i in 0..self.modules.len() {
            if let Some(mut m) = self.modules[i].take() {
                let same = names.is_none_or(|(_, f)| f.get(m.name()) == Some(&m.format()));
                let mut res = mods.get(m.name()).filter(|_| same).map_or(Ok(()), |d| m.load(self, d));
                if !same || (names.is_some() && res.is_err()) {
                    m.reset(self);
                    res = Ok(());
                }
                self.modules[i] = Some(m);
                if let Err(e) = res {
                    return Some(Err(e));
                }
            }
        }
        for i in 0..self.modules.len() {
            if let Some(mut m) = self.modules[i].take() {
                m.restored(self);
                self.modules[i] = Some(m);
            }
        }
        if let Some(h) = self.host.clone() {
            if let Err(e) = if names.is_some() { h.load_lasting(self, script) } else if self.foreign { h.load_shared(self, script) } else { h.load(self, script) } {
                return Some(Err(e));
            }
        }
        Some(Ok(()))
    }

    /// Fingerprint of the whole state. Two runs agree exactly when their hashes do.
    pub fn state_hash(&self) -> u64 {
        fingerprint(&self.save_snapshot())
    }

    /// Readable state for comparing: `{"/root/Level/Player": {"type": ..., "position": ...}}`,
    /// with only the properties that differ from their defaults, and script fields under `script.`.
    pub fn readable_state(&self) -> BTreeMap<String, BTreeMap<String, serde_json::Value>> {
        let mut out = BTreeMap::new();
        for n in self.slots.iter().flatten() {
            let ty = n.node_type();
            let mut m = BTreeMap::from([("type".to_string(), json!(ty.name()))]);
            for (i, p) in ty.props.iter().enumerate() {
                if n.props[i] != ty.defaults[i] {
                    m.insert(p.name.into(), n.props[i].to_json());
                }
            }
            if n.script_attached {
                for (k, v) in self.host.as_ref().map(|h| h.state(self, n.id)).unwrap_or_default() {
                    m.insert(format!("script.{k}"), v.to_json());
                }
            }
            out.insert(self.path_of(n.id), m);
        }
        out
    }
}

/// [`World::state_hash`] of a saved snapshot: FNV-1a over 8-byte blocks.
pub fn fingerprint(snapshot: &[u8]) -> u64 {
    snapshot.chunks(8).fold(0xcbf2_9ce4_8422_2325, |h, c| {
        let mut b = [0; 8];
        b[..c.len()].copy_from_slice(c);
        (h ^ u64::from_le_bytes(b)).wrapping_mul(0x0100_0000_01b3).rotate_left(23)
    })
}

/// Differences between two readable states: added, removed and changed `[before, after]`.
pub fn diff(a: &BTreeMap<String, BTreeMap<String, serde_json::Value>>, b: &BTreeMap<String, BTreeMap<String, serde_json::Value>>) -> serde_json::Value {
    let mut changed = serde_json::Map::new();
    for (path, pa) in a {
        let Some(pb) = b.get(path) else { continue };
        let mut m = serde_json::Map::new();
        let mut keys: Vec<_> = pa.keys().chain(pb.keys()).collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            if pa.get(k) != pb.get(k) {
                m.insert(k.clone(), json!([pa.get(k), pb.get(k)]));
            }
        }
        if !m.is_empty() {
            changed.insert(path.clone(), m.into());
        }
    }
    json!({
        "added": b.keys().filter(|k| !a.contains_key(*k)).collect::<Vec<_>>(),
        "removed": a.keys().filter(|k| !b.contains_key(*k)).collect::<Vec<_>>(),
        "changed": changed,
    })
}
