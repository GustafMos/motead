//! The node tree and everything that runs on it.
//!
//! All state lives in node properties or in the fields saved by `snapshot.rs`; there are no
//! caches with meaning of their own. That is what makes inspection, rewind and replay exact.

use crate::input::{Input, InputEvent};
use crate::nodes;
use crate::registry::{registry, suggest, Hint, NodeType, TypeId};
use crate::resources::{resource_def, strip_comments};
use crate::scene::SceneDoc;
use crate::settings::Settings;
use crate::value::{euler_to_quat, quat_to_euler, trs, NodeId, Ty, Value, Xform2};
use glam::{Affine2, Mat4, Vec2, Vec3};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

pub type Args<'a> = &'a [Value];
pub type CallResult = Result<Value, String>;

/// Read access to project files. Implemented for directories, packs and memory.
pub trait AssetSource {
    fn read(&self, path: &str) -> Option<Arc<[u8]>>;
    /// Every file, sorted, with `/` separators.
    fn list(&self) -> Vec<String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub signal: Arc<str>,
    pub target: NodeId,
    pub method: Arc<str>,
    pub args: Vec<Value>,
    pub one_shot: bool,
}

/// Where a node came from, so live changes can be written back to the scene file.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    pub scene: Arc<str>,
    /// Path inside that scene; `.` is its root.
    pub path: Arc<str>,
}

pub struct Node {
    pub id: NodeId,
    pub name: Arc<str>,
    pub ty: TypeId,
    pub parent: NodeId,
    pub children: Vec<NodeId>,
    /// By property index; see the constants in `nodes`.
    pub props: Vec<Value>,
    /// World revision of the last change to a property, the parent or the name.
    pub rev: u64,
    pub connections: Vec<Connection>,
    /// Exported script fields given by the scene or by `set`, reapplied when code is reloaded.
    pub script_props: BTreeMap<String, Value>,
    /// Outermost scene last: an instanced root belongs to its own file and to the file that uses it.
    pub origins: Vec<Origin>,
    pub ready: bool,
    pub script_attached: bool,
    /// `script` and `script_props` have been handed to the script host, or reported as unusable.
    pub script_checked: bool,
    pub freeing: bool,
}

impl Node {
    pub fn node_type(&self) -> &'static NodeType {
        registry().get(self.ty)
    }
    pub fn is(&self, ancestor: TypeId) -> bool {
        registry().is_a(self.ty, ancestor)
    }
    pub fn v(&self, p: usize) -> &Value {
        &self.props[p]
    }
    pub fn f32(&self, p: usize) -> f32 {
        self.props[p].as_f32()
    }
    pub fn f64(&self, p: usize) -> f64 {
        self.props[p].as_f64()
    }
    pub fn i64(&self, p: usize) -> i64 {
        self.props[p].as_i64()
    }
    pub fn bool(&self, p: usize) -> bool {
        self.props[p].as_bool()
    }
    pub fn str(&self, p: usize) -> &str {
        self.props[p].as_str()
    }
    pub fn vec2(&self, p: usize) -> Vec2 {
        self.props[p].as_vec2()
    }
    pub fn vec3(&self, p: usize) -> Vec3 {
        self.props[p].as_vec3()
    }
}

/// Parts of a tick, in order. Modules see them all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Before scripts: UI input, picking.
    Input,
    /// After `_PhysicsProcess`: the physics step.
    Physics,
    /// After `_Process`, timers, tweens and animation: audio, navigation, UI layout.
    Late,
}

/// Triangles in the local space of the node that owns the mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TriMesh {
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
}
#[derive(Clone, Copy)]
pub enum MeshRef<'a> {
    /// `models/a.glb` or `models/a.glb#Mesh`.
    File(&'a str),
    /// A `MeshInstance3D` or `Model3D`.
    Node(NodeId),
}
pub type MeshLoader = fn(&World, MeshRef) -> Result<TriMesh, String>;

/// A function callable without a node, such as `physics2d.raycast`.
pub struct GlobalDef {
    pub name: &'static str,
    pub sig: &'static str,
    pub doc: &'static str,
}

/// An engine subsystem. While one runs, it is removed from the world, so it must not call its
/// own methods; signals it raises go through [`World::defer_emit`].
pub trait Module {
    fn name(&self) -> &'static str;
    fn tick(&mut self, _w: &mut World, _phase: Phase, _dt: f64) {}
    /// Run a declared node method, or return `None` when it belongs to another module.
    fn method(&mut self, _w: &mut World, _node: NodeId, _method: &str, _args: Args) -> Option<CallResult> {
        None
    }
    fn globals(&self) -> &'static [GlobalDef] {
        &[]
    }
    /// `func` is one of `globals()`; the caller has checked that.
    fn global(&mut self, _w: &mut World, func: &str, _args: Args) -> CallResult {
        Err(format!("{func} is not implemented"))
    }
    /// State that is not in node properties.
    fn save(&self) -> Vec<u8> {
        Vec::new()
    }
    /// The part of [`Module::save`] that is the same on all computers that play together. What only the picture of
    /// one of them needs is left out.
    fn compared(&self) -> Vec<u8> {
        self.save()
    }
    fn load(&mut self, _w: &World, _data: &[u8]) -> Result<(), String> {
        Ok(())
    }
    /// Runs after every module has loaded its state, for what belongs to several of them.
    fn restored(&mut self, _w: &mut World) {}
    /// Everyone that `CrowdInstance3D` nodes draw, between the last two ticks at `alpha` 0..1.
    fn placed(&self, _w: &World, _alpha: f32, _out: &mut Vec<crate::draw::Placed>) {}
    /// Whom or what those look at, by unit.
    fn watches(&self, _out: &mut Vec<(i64, crate::draw::Watch)>) {}
    /// The hands that those lay on something, at the same moment.
    fn touches(&self, _w: &World, _alpha: f32, _out: &mut Vec<crate::draw::Touch>) {}
    /// Meshes of its own that `node` shows to a camera at `eye`. What is drawn never changes the game:
    /// a module may keep what it made for this, but nothing else may depend on it.
    fn made(&self, _w: &World, _node: NodeId, _eye: glam::Vec3, _fine: f32, _out: &mut Vec<crate::draw::Made>) {}
    /// What a `Shroud3D` node lays over the picture.
    fn shrouded(&self, _w: &World, _node: NodeId) -> Option<crate::draw::Shrouded> {
        None
    }
    /// What `save` gives is the same for all players of a shared game.
    fn shared(&self) -> bool {
        false
    }
    /// Raise when `save` writes something else than before. Saved games of another format get
    /// `reset` instead of `load`.
    fn format(&self) -> u32 {
        1
    }
    /// Forget everything; the state follows from the nodes at the next tick.
    fn reset(&mut self, _w: &World) {}
    /// Downcast hook for the host.
    fn as_any(&mut self) -> &mut dyn std::any::Any;
}

#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct ScriptMember {
    pub name: String,
    /// Type name as in `Ty::name`, or a signature for methods and signals.
    pub ty: String,
    pub doc: String,
    /// Default value of an export.
    pub default: serde_json::Value,
}

/// Public surface of a script class.
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct ScriptClass {
    pub name: String,
    pub base: String,
    pub doc: String,
    pub file: String,
    pub exports: Vec<ScriptMember>,
    pub methods: Vec<ScriptMember>,
    pub signals: Vec<ScriptMember>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Callback {
    EnterTree = 0,
    Ready = 1,
    PhysicsProcess = 2,
    Process = 3,
    ExitTree = 4,
}

/// `_maxHealth`, `MaxHealth` and `max_health` are one name.
fn same_name(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect::<String>();
    plain(a) == plain(b)
}

/// Runs user code. Methods take `&self` because scripts re-enter the host through the world.
pub trait ScriptHost {
    fn classes(&self) -> Vec<ScriptClass>;
    fn has_class(&self, name: &str) -> bool;
    fn attach(&self, w: &mut World, node: NodeId, class: &str) -> Result<(), String>;
    fn detach(&self, w: &mut World, node: NodeId);
    /// Run one callback on many nodes, in order. Freed nodes must be skipped.
    fn callback(&self, w: &mut World, nodes: &[NodeId], cb: Callback, dt: f64);
    fn input(&self, _w: &mut World, _nodes: &[NodeId], _e: &InputEvent) {}
    fn has_method(&self, w: &World, node: NodeId, method: &str) -> bool;
    fn call(&self, w: &mut World, node: NodeId, method: &str, args: Args) -> CallResult;
    /// Exported field; `None` when the class has no such field.
    fn get(&self, w: &World, node: NodeId, name: &str) -> Option<Value>;
    fn set(&self, w: &mut World, node: NodeId, name: &str, v: Value) -> Option<Result<(), String>>;
    /// Any field that `state` shows, also one that is not exported; for tools and tests.
    fn set_field(&self, _: &mut World, _node: NodeId, _name: &str, _: Value) -> Option<Result<(), String>> {
        None
    }
    /// All fields, including private ones, for inspection.
    fn state(&self, w: &World, node: NodeId) -> BTreeMap<String, Value>;
    /// One of them, by a name in any spelling. Much cheaper where a script keeps a whole world in its fields.
    fn field(&self, w: &World, node: NodeId, name: &str) -> Option<Value> {
        let mut all = self.state(w, node);
        let key = if all.contains_key(name) { name.to_string() } else { all.keys().find(|k| same_name(k, name))?.clone() };
        all.remove(&key)
    }
    fn save(&self, w: &World) -> Vec<u8>;
    fn load(&self, w: &mut World, data: &[u8]) -> Result<(), String>;
    /// Like `load`, for the state of another player's computer: local fields keep their values.
    fn load_shared(&self, w: &mut World, data: &[u8]) -> Result<(), String> {
        self.load(w, data)
    }
    /// Fingerprints of the fields that all players share, by name.
    fn shared_parts(&self, _w: &World) -> BTreeMap<String, u64> {
        BTreeMap::new()
    }
    /// Call a method that players may order. Anything else is refused, because orders come from outside.
    fn order(&self, _w: &mut World, _node: NodeId, _seat: u8, method: &str, _args: Args) -> CallResult {
        Err(format!("{method} is not marked [Order]"))
    }
    /// Like `save`, for later versions of the scripts: fields go by name, and those that still
    /// have their initial value take the new one.
    fn save_lasting(&self, w: &World) -> Vec<u8> {
        self.save(w)
    }
    fn load_lasting(&self, w: &mut World, data: &[u8]) -> Result<(), String> {
        self.load(w, data)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct LogEntry {
    pub seq: u64,
    pub tick: u64,
    pub level: Level,
    /// `script`, `scene`, `physics`, ...
    pub source: String,
    pub message: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub node: String,
    /// Identical messages folded into this one.
    pub count: u32,
}

/// Where the time of ticks goes, for tools. The clock comes from the host, and the simulation never sees it.
#[derive(Clone, Debug)]
pub struct Meter {
    /// Milliseconds from any fixed point.
    clock: fn() -> f64,
    /// Milliseconds since somebody last took them: one entry for each module by its name, and `scripts` for callbacks. What a
    /// script asks of a module counts for the script.
    pub parts: BTreeMap<&'static str, f64>,
}

impl Meter {
    pub fn new(clock: fn() -> f64) -> Meter {
        Meter { clock, parts: BTreeMap::new() }
    }
}

/// Something that happened, kept in a ring for agents: signals, spawns, frees, scene changes.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Event {
    pub seq: u64,
    pub tick: u64,
    pub kind: &'static str,
    pub node: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deferred {
    Emit { node: NodeId, signal: Arc<str>, args: Vec<Value> },
    Call { node: NodeId, method: Arc<str>, args: Vec<Value> },
}

pub struct World {
    pub settings: Rc<Settings>,
    pub assets: Rc<dyn AssetSource>,
    pub tick: u64,
    /// Seconds of game time that passed while not paused, scaled.
    pub time: f64,
    pub time_scale: f64,
    /// How much of the 3D picture is drawn, 0 for everything to 4. None: as the computer allows.
    pub detail: Option<u8>,
    pub paused: bool,
    /// In this tick only what belongs to this computer goes on, see `net.rs`.
    pub waiting: bool,
    /// The snapshot that is being loaded comes from another player's computer.
    pub(crate) foreign: bool,
    pub net_requests: Vec<crate::net::NetRequest>,
    pub quit_requested: bool,
    pub display: crate::display::Display,
    pub root: NodeId,
    pub input: Input,
    pub user: crate::saves::User,
    /// Why the last writing to the disk failed, until something is saved again.
    pub save_problem: String,
    /// Bumped when a script changes `user.data`.
    pub user_rev: u64,
    /// For the host, which has the files.
    pub requests: Vec<crate::saves::SaveRequest>,
    pub current_scene: String,
    pub(crate) pending_scene: Option<String>,
    pub(crate) rng: u64,
    pub(crate) slots: Vec<Option<Box<Node>>>,
    pub(crate) generations: Vec<u32>,
    pub(crate) free: Vec<u32>,
    pub(crate) by_type: BTreeMap<TypeId, BTreeSet<NodeId>>,
    pub(crate) rev: u64,
    /// Bumped when nodes are added, removed or moved.
    pub tree_rev: u64,
    /// Bumped when a snapshot is loaded.
    pub restores: u64,
    pub(crate) changes: Changes,
    pub(crate) tweens: Vec<crate::anim::Tween>,
    pub(crate) deferred: VecDeque<Deferred>,
    pub(crate) to_free: Vec<NodeId>,
    /// Nobody looks or listens: what belongs to interface and sound does nothing.
    pub unseen: bool,
    pub(crate) modules: Vec<Option<Box<dyn Module>>>,
    pub(crate) host: Option<Rc<dyn ScriptHost>>,
    pub log: VecDeque<LogEntry>,
    pub events: VecDeque<Event>,
    seq: u64,
    /// Record signals and spawns in `events`.
    pub record_events: bool,
    /// Measures while there is one.
    pub meter: Option<Meter>,
    /// Installed by `mote-model`; gives physics the triangles of models and primitives.
    pub mesh_loader: Option<MeshLoader>,
    order_cache: (u64, u64, Rc<Vec<NodeId>>),
    order_rev: u64,
    scene_cache: RefCell<HashMap<String, Rc<SceneDoc>>>,
    resource_cache: RefCell<HashMap<String, Result<Value, String>>>,
    emit_depth: u32,
}

/// Result of a method that does nothing.
fn nothing(sig: &str) -> Value {
    match crate::sig::parse_sig(sig).map(|s| s.ret) {
        Ok(Ty::Bool) => false.into(),
        Ok(Ty::Int) => 0.into(),
        Ok(Ty::Float) => 0.0.into(),
        Ok(t) => Value::Nil.coerce(t).unwrap_or_default(),
        Err(_) => Value::Nil,
    }
}

const RING: usize = 4096;

/// Journal of touched nodes, so modules find what changed without walking the tree.
#[derive(Default)]
pub(crate) struct Changes {
    /// Number of entries dropped from the front since the world was made.
    start: u64,
    ids: Vec<NodeId>,
    /// Length when the current tick began; older entries go when the next one begins.
    mark: usize,
}

impl Changes {
    fn add(&mut self, id: NodeId) {
        self.ids.push(id);
    }
    fn begin_tick(&mut self) {
        self.ids.drain(..self.mark);
        self.start += self.mark as u64;
        self.mark = self.ids.len();
    }
    /// Make every cursor out of date.
    pub(crate) fn forget(&mut self) {
        self.start += self.ids.len() as u64 + 1;
        self.ids.clear();
        self.mark = 0;
    }
}

impl World {
    pub fn new(settings: Settings, assets: Rc<dyn AssetSource>) -> World {
        let mut w = World {
            input: Input::new(settings.bindings(), settings.deadzone),
            unseen: false,
            user: Default::default(),
            user_rev: 0,
            save_problem: String::new(),
            requests: vec![],
            rng: settings.seed ^ 0x9e37_79b9_7f4a_7c15,
            settings: Rc::new(settings),
            assets,
            tick: 0,
            time: 0.0,
            time_scale: 1.0,
            detail: None,
            paused: false,
            waiting: false,
            foreign: false,
            net_requests: Vec::new(),
            quit_requested: false,
            display: Default::default(),
            root: NodeId::NONE,
            current_scene: String::new(),
            pending_scene: None,
            // Slot 0 stays empty, so NodeId 0 can mean "none".
            slots: vec![None],
            generations: vec![0],
            free: vec![],
            by_type: BTreeMap::new(),
            rev: 0,
            tree_rev: 0,
            restores: 0,
            changes: Default::default(),
            tweens: vec![],
            deferred: VecDeque::new(),
            to_free: vec![],
            modules: vec![],
            host: None,
            log: VecDeque::new(),
            events: VecDeque::new(),
            seq: 0,
            record_events: true,
            meter: None,
            mesh_loader: None,
            order_cache: (u64::MAX, u64::MAX, Rc::new(vec![])),
            order_rev: 0,
            scene_cache: Default::default(),
            resource_cache: Default::default(),
            emit_depth: 0,
        };
        w.root = w.alloc(nodes::Node::ID, "root");
        w.node_mut(w.root).ready = true;
        w
    }

    pub fn add_module(&mut self, m: Box<dyn Module>) {
        self.modules.push(Some(m));
    }
    pub fn set_host(&mut self, host: Option<Rc<dyn ScriptHost>>) {
        self.host = host;
    }
    pub fn host(&self) -> Option<Rc<dyn ScriptHost>> {
        self.host.clone()
    }
    /// All units that modules want drawn; see [`Module::placed`]. Ask once for a picture, not for each node.
    pub fn units(&self, alpha: f32) -> Vec<crate::draw::Placed> {
        let mut out = vec![];
        for m in self.modules.iter().flatten() {
            m.placed(self, alpha, &mut out);
        }
        out
    }
    /// Who looks at something; see [`Module::watches`].
    pub fn watches(&self) -> Vec<(i64, crate::draw::Watch)> {
        let mut out = vec![];
        for m in self.modules.iter().flatten() {
            m.watches(&mut out);
        }
        out
    }
    /// The hands of units that touch something; see [`Module::touches`].
    pub fn touches(&self, alpha: f32) -> Vec<crate::draw::Touch> {
        let mut out = vec![];
        for m in self.modules.iter().flatten() {
            m.touches(self, alpha, &mut out);
        }
        out
    }
    /// Those of them that one node draws.
    pub fn placed(&self, node: NodeId, alpha: f32) -> Vec<crate::draw::Placed> {
        let Some(n) = self.get_node(node).filter(|n| n.is(nodes::CrowdInstance3D::ID)) else { return vec![] };
        let (look, mask) = (n.i64(nodes::CrowdInstance3D::look), n.i64(nodes::CrowdInstance3D::look_mask));
        let mut all = self.units(alpha);
        all.retain(|u| crate::draw::shares_look(u.look, look, mask));
        all
    }
    /// Meshes that modules made for a node; see [`Module::made`].
    pub fn made(&self, node: NodeId, eye: glam::Vec3, fine: f32) -> Vec<crate::draw::Made> {
        let mut out = vec![];
        for m in self.modules.iter().flatten() {
            m.made(self, node, eye, fine, &mut out);
        }
        out
    }
    /// What a node hides of the land; see [`Module::shrouded`].
    pub fn shrouded(&self, node: NodeId) -> Option<crate::draw::Shrouded> {
        self.modules.iter().flatten().find_map(|m| m.shrouded(self, node))
    }
    /// Run `f` on a module, with the module taken out of the world meanwhile.
    pub fn with_module<M: 'static, R>(&mut self, f: impl FnOnce(&mut World, &mut M) -> R) -> Option<R> {
        for i in 0..self.modules.len() {
            let Some(mut m) = self.modules[i].take() else { continue };
            if let Some(t) = m.as_any().downcast_mut::<M>() {
                let r = f(self, t);
                self.modules[i] = Some(m);
                return Some(r);
            }
            self.modules[i] = Some(m);
        }
        None
    }

    // ------------------------------------------------------------ nodes

    fn alloc(&mut self, ty: TypeId, name: &str) -> NodeId {
        let slot = self.free.pop().unwrap_or_else(|| {
            self.slots.push(None);
            self.generations.push(0);
            self.slots.len() as u32 - 1
        });
        self.generations[slot as usize] += 1;
        let id = NodeId::new(slot, self.generations[slot as usize]);
        self.rev += 1;
        self.slots[slot as usize] = Some(Box::new(Node {
            id,
            name: name.into(),
            ty,
            parent: NodeId::NONE,
            children: vec![],
            props: registry().get(ty).defaults.clone(),
            rev: self.rev,
            connections: vec![],
            script_props: BTreeMap::new(),
            origins: vec![],
            ready: false,
            script_attached: false,
            script_checked: false,
            freeing: false,
        }));
        self.by_type.entry(ty).or_default().insert(id);
        self.tree_rev += 1;
        self.changes.add(id);
        id
    }

    pub fn get_node(&self, id: NodeId) -> Option<&Node> {
        self.slots.get(id.slot())?.as_deref().filter(|n| n.id == id)
    }
    fn get_node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.slots.get_mut(id.slot())?.as_deref_mut().filter(|n| n.id == id)
    }
    pub fn alive(&self, id: NodeId) -> bool {
        self.get_node(id).is_some()
    }
    /// Panics on a dead handle; use after `alive` or on ids just obtained.
    pub fn node(&self, id: NodeId) -> &Node {
        self.get_node(id).expect("dead node handle")
    }
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.get_node_mut(id).expect("dead node handle")
    }
    pub fn node_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }
    /// The node hangs below the root. Nodes made by `create_orphan` or taken out by
    /// `remove_child` do not: they keep their state but nothing runs, draws or collides.
    pub fn in_tree(&self, mut id: NodeId) -> bool {
        while let Some(n) = self.get_node(id) {
            if id == self.root {
                return true;
            }
            id = n.parent;
        }
        false
    }
    /// Keep `by_type` limited to nodes in the tree.
    fn index_subtree(&mut self, id: NodeId, on: bool) {
        for n in self.subtree(id) {
            let set = self.by_type.entry(self.node(n).ty).or_default();
            if on { set.insert(n) } else { set.remove(&n) };
        }
    }
    /// Live nodes in the tree of a type or its descendants, in id order.
    pub fn of_type(&self, ty: TypeId) -> Vec<NodeId> {
        let r = registry();
        let mut v: Vec<NodeId> = self.by_type.iter().filter(|(t, _)| r.is_a(**t, ty)).flat_map(|(_, s)| s.iter().copied()).collect();
        v.sort();
        v
    }

    /// Create a node without a scene file. Call [`World::enter`] after setting properties.
    pub fn create(&mut self, type_name: &str, name: &str, parent: NodeId) -> Result<NodeId, String> {
        let r = registry();
        let ty = r.find(type_name).ok_or_else(|| {
            let hint = suggest(type_name, r.types.iter().map(|t| t.name())).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            format!("unknown node type `{type_name}`.{hint}")
        })?;
        if !self.alive(parent) {
            return Err("the parent node does not exist".into());
        }
        let name = self.unique_name(parent, if name.is_empty() { type_name } else { name });
        let id = self.alloc(ty.id, &name);
        self.node_mut(id).parent = parent;
        self.node_mut(parent).children.push(id);
        if !self.in_tree(parent) {
            self.index_subtree(id, false);
        }
        Ok(id)
    }

    /// A node outside the tree, with its script object made but no callbacks run. Used for
    /// Godot's `new Sprite2D()`; [`World::add_child`] starts it.
    pub fn create_orphan(&mut self, type_name: &str, name: &str) -> Result<NodeId, String> {
        let id = self.create(type_name, name, self.root)?;
        self.orphan(id, if name.is_empty() { type_name } else { name });
        Ok(id)
    }
    /// A scene outside the tree: Godot's `PackedScene.Instantiate()`.
    pub fn instantiate_orphan(&mut self, path: &str) -> Result<NodeId, String> {
        let id = self.build(path, self.root, "", 0)?;
        let name = self.load_scene(path)?.nodes[0].name.clone();
        self.orphan(id, &name);
        self.attach_scripts(id);
        Ok(id)
    }
    fn orphan(&mut self, id: NodeId, name: &str) {
        self.unlink(id);
        self.node_mut(id).name = name.into();
    }
    fn unlink(&mut self, id: NodeId) {
        self.index_subtree(id, false);
        let parent = self.node(id).parent;
        self.node_mut(parent).children.retain(|c| *c != id);
        self.rev += 1;
        let rev = self.rev;
        let n = self.node_mut(id);
        n.parent = NodeId::NONE;
        n.rev = rev;
        self.tree_rev += 1;
        self.changes.add(id);
    }
    /// Put a node that has no parent under `parent`, and start it when `parent` is in the tree.
    pub fn add_child(&mut self, parent: NodeId, id: NodeId) -> Result<(), String> {
        if !self.alive(parent) || !self.alive(id) {
            return Err("add_child: the node or its new parent no longer exists".into());
        }
        if id == self.root || self.subtree(id).contains(&parent) {
            return Err("add_child: a node cannot move under itself".into());
        }
        if !self.node(id).parent.is_none() {
            return Err(format!("add_child: {} already has a parent; use `reparent`", self.path_of(id)));
        }
        let name = self.unique_name(parent, &self.node(id).name);
        self.rev += 1;
        let rev = self.rev;
        let n = self.node_mut(id);
        n.parent = parent;
        n.name = name.as_str().into();
        n.rev = rev;
        self.node_mut(parent).children.push(id);
        self.tree_rev += 1;
        self.changes.add(id);
        if self.in_tree(parent) {
            self.index_subtree(id, true);
            self.enter(id);
        }
        Ok(())
    }
    /// Take a node out of its parent without freeing it.
    pub fn remove_child(&mut self, parent: NodeId, id: NodeId) -> Result<(), String> {
        if self.get_node(id).is_none_or(|n| n.parent != parent || id == self.root) {
            return Err("remove_child: the node is not a child of this node".into());
        }
        self.leave(id);
        if self.get_node(id).is_some_and(|n| n.parent == parent) {
            self.unlink(id);
        }
        Ok(())
    }
    /// Announce that a subtree leaves the tree, children first.
    fn leave(&mut self, id: NodeId) {
        if !self.in_tree(id) {
            return;
        }
        for n in self.subtree(id).into_iter().rev() {
            if self.alive(n) {
                self.emit(n, "tree_exiting", &[]);
                self.callback_one(n, Callback::ExitTree);
                self.record("free", n, || (String::new(), vec![]));
            }
        }
    }

    fn unique_name(&self, parent: NodeId, name: &str) -> String {
        let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
        let siblings = &self.node(parent).children;
        let taken = |n: &str| siblings.iter().any(|c| &*self.node(*c).name == n);
        if !taken(&clean) {
            return clean;
        }
        let base = clean.trim_end_matches(|c: char| c.is_ascii_digit());
        let base = if base.is_empty() { "Node" } else { base };
        // Start near the sibling count so spawning many bullets stays cheap.
        let mut i = siblings.len().max(2);
        while taken(&format!("{base}{i}")) {
            i += 1;
        }
        format!("{base}{i}")
    }

    pub fn rename(&mut self, id: NodeId, name: &str) -> Result<(), String> {
        if !crate::scene::valid_name(name) {
            return Err(format!("`{name}` is not a node name: use letters, digits, _ and -"));
        }
        let parent = self.node(id).parent;
        if &*self.node(id).name != name && id != self.root {
            let name = if parent.is_none() { name.to_string() } else { self.unique_name(parent, name) };
            self.rev += 1;
            let rev = self.rev;
            let n = self.node_mut(id);
            n.name = name.as_str().into();
            n.rev = rev;
        }
        Ok(())
    }

    /// Attach scripts and run `_EnterTree` and `_Ready` for a new subtree. `_Ready` waits for
    /// the parent when that is still starting.
    pub fn enter(&mut self, id: NodeId) {
        self.attach_scripts(id);
        for n in self.subtree(id) {
            self.callback_one(n, Callback::EnterTree);
        }
        if self.get_node(id).and_then(|n| self.get_node(n.parent)).is_some_and(|p| p.ready) {
            self.enter_ready(id);
        }
    }

    /// Attach every script again, after the first script host arrived in a running game.
    pub fn start_scripts(&mut self) {
        for n in self.subtree(self.root) {
            self.attach_script(n);
        }
        for cb in [Callback::EnterTree, Callback::Ready] {
            for n in self.subtree(self.root) {
                self.callback_one(n, cb);
            }
        }
    }

    fn attach_scripts(&mut self, id: NodeId) {
        for n in self.subtree(id) {
            if self.get_node(n).is_some_and(|n| !n.script_checked) {
                self.attach_script(n);
            }
        }
    }

    fn enter_ready(&mut self, id: NodeId) {
        // Children may add siblings in their `_Ready`, so look again until nothing changes.
        let mut done = BTreeSet::new();
        loop {
            let Some(n) = self.get_node(id) else { return };
            let todo: Vec<NodeId> = n.children.iter().copied().filter(|c| !done.contains(c)).collect();
            if todo.is_empty() {
                break;
            }
            for c in todo {
                done.insert(c);
                self.enter_ready(c);
            }
        }
        if self.get_node(id).is_none_or(|n| n.ready) {
            return;
        }
        self.node_mut(id).ready = true;
        self.start_builtin(id);
        self.callback_one(id, Callback::Ready);
        self.record("spawn", id, || (String::new(), vec![]));
        self.emit(id, "ready", &[]);
    }

    /// (Re)create the script object of a node and apply its exported values.
    pub fn attach_script(&mut self, id: NodeId) {
        let Some(n) = self.get_node_mut(id) else { return };
        n.script_checked = true;
        let class = n.str(nodes::Node::script).to_string();
        if n.script_attached {
            if let Some(h) = self.host.clone() {
                h.detach(self, id);
            }
            self.node_mut(id).script_attached = false;
        }
        if class.is_empty() {
            for k in self.node(id).script_props.clone().into_keys() {
                let hint = self.prop_hint(id, &k);
                let ty = self.node(id).node_type().name();
                self.error("scene", id, format!("{ty} has no property `{k}` and the node has no script.{hint}"));
            }
            return;
        }
        let Some(host) = self.host.clone() else { return };
        if let Err(e) = host.attach(self, id, &class) {
            self.error("script", id, e);
            return;
        }
        self.node_mut(id).script_attached = true;
        for (k, v) in self.node(id).script_props.clone() {
            match host.set(self, id, &k, v) {
                Some(Ok(())) => {}
                Some(Err(e)) => self.error("script", id, format!("{k}: {e}")),
                None => {
                    let hint = self.prop_hint(id, &k);
                    self.error("script", id, format!("{class} has no exported field or property `{k}`.{hint}"));
                }
            }
        }
    }

    fn callback_one(&mut self, id: NodeId, cb: Callback) {
        if self.get_node(id).is_some_and(|n| n.script_attached) {
            if let Some(h) = self.host.clone() {
                h.callback(self, &[id], cb, 0.0);
            }
        }
    }

    /// Free at the end of the tick.
    pub fn queue_free(&mut self, id: NodeId) {
        if id == self.root {
            return;
        }
        if let Some(n) = self.get_node_mut(id) {
            if !n.freeing {
                n.freeing = true;
                self.to_free.push(id);
            }
        }
    }

    /// Free now. Prefer `queue_free` from game code.
    pub fn free_now(&mut self, id: NodeId) {
        if id == self.root || !self.alive(id) {
            return;
        }
        self.leave(id);
        let Some(node) = self.get_node(id) else { return };
        let parent = node.parent;
        for n in self.subtree(id).into_iter().rev() {
            if self.node(n).script_attached {
                if let Some(h) = self.host.clone() {
                    h.detach(self, n);
                }
            }
            let ty = self.node(n).ty;
            self.by_type.entry(ty).or_default().remove(&n);
            self.slots[n.slot()] = None;
            self.free.push(n.slot() as u32);
            self.changes.add(n);
        }
        if let Some(p) = self.get_node_mut(parent) {
            p.children.retain(|c| *c != id);
        }
        self.tree_rev += 1;
    }

    /// Move a node under a new parent, optionally keeping its place in the world.
    pub fn reparent(&mut self, id: NodeId, parent: NodeId, keep_global: bool) -> Result<(), String> {
        if !self.alive(id) || !self.alive(parent) || id == self.root {
            return Err("node or parent does not exist".into());
        }
        if self.subtree(id).contains(&parent) {
            return Err("a node cannot move under itself".into());
        }
        if !self.in_tree(id) || !self.in_tree(parent) {
            return Err("reparent moves nodes inside the tree; use add_child for a node outside it".into());
        }
        let g2 = self.node(id).is(nodes::Node2D::ID).then(|| self.xform2(id));
        let g3 = self.node(id).is(nodes::Node3D::ID).then(|| self.xform3(id));
        let old = self.node(id).parent;
        let name = self.node(id).name.to_string();
        self.node_mut(old).children.retain(|c| *c != id);
        let name = self.unique_name(parent, &name);
        self.node_mut(parent).children.push(id);
        self.rev += 1;
        let rev = self.rev;
        let n = self.node_mut(id);
        n.parent = parent;
        n.name = name.as_str().into();
        n.rev = rev;
        self.tree_rev += 1;
        self.changes.add(id);
        if keep_global {
            if let Some(g) = g2 {
                self.set_xform2(id, g);
            }
            if let Some(g) = g3 {
                self.set_xform3(id, g);
            }
        }
        Ok(())
    }

    /// The node and all descendants, parents first.
    pub fn subtree(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            if let Some(node) = self.get_node(n) {
                out.push(n);
                stack.extend(node.children.iter().rev());
            }
        }
        out
    }

    pub fn path_of(&self, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = self.get_node(id);
        if cur.is_none() {
            return format!("<freed #{}:{}>", id.slot(), id.0 >> 32);
        }
        while let Some(n) = cur {
            parts.push(&*n.name);
            cur = self.get_node(n.parent);
        }
        parts.reverse();
        format!("/{}", parts.join("/"))
    }

    /// Resolve `Child/Name`, `..`, `.`, `/root/...`, `%AnyDepthName` or `#slot:gen`.
    pub fn find(&self, from: NodeId, path: &str) -> Option<NodeId> {
        if let Some(id) = crate::value::parse_node_ref(path) {
            return self.alive(id).then_some(id);
        }
        let (mut cur, rest) = match path.strip_prefix('/') {
            Some(r) => {
                let (first, rest) = r.split_once('/').unwrap_or((r, ""));
                if first != "root" {
                    return None;
                }
                (self.root, rest)
            }
            None => (from, path),
        };
        for part in rest.split('/').filter(|p| !p.is_empty() && *p != ".") {
            cur = match part.strip_prefix('%') {
                Some(name) => {
                    let start = if self.alive(from) { self.scene_root_of(from) } else { self.root };
                    self.subtree(start).into_iter().chain(self.subtree(self.root)).find(|n| &*self.node(*n).name == name)?
                }
                None if part == ".." => self.get_node(cur)?.parent,
                None => self.get_node(cur)?.children.iter().copied().find(|c| &*self.node(*c).name == part)?,
            };
        }
        self.alive(cur).then_some(cur)
    }

    /// Child of the root that contains the node.
    pub fn scene_root_of(&self, mut id: NodeId) -> NodeId {
        while let Some(n) = self.get_node(id) {
            if n.parent == self.root || n.parent.is_none() {
                return id;
            }
            id = n.parent;
        }
        self.root
    }

    /// The main scene's root node.
    pub fn scene_root(&self) -> NodeId {
        self.node(self.root).children.iter().copied().find(|c| !self.node(*c).freeing && !self.stays(*c)).unwrap_or(self.root)
    }
    /// Children of the root that outlive a scene change: autoloads and the group `persistent`.
    fn stays(&self, id: NodeId) -> bool {
        self.settings.autoload.contains_key(&*self.node(id).name) || self.in_group(id, "persistent")
    }

    pub fn in_group(&self, id: NodeId, group: &str) -> bool {
        self.get_node(id).is_some_and(|n| n.v(nodes::Node::groups).as_list().iter().any(|g| g.as_str() == group))
    }
    /// Nodes of a group in tree order.
    pub fn group(&mut self, group: &str) -> Vec<NodeId> {
        self.tree_order().iter().copied().filter(|n| self.in_group(*n, group)).collect()
    }

    /// Every node, parents first, cached until the tree changes.
    pub fn tree_order(&mut self) -> Rc<Vec<NodeId>> {
        if self.order_cache.0 != self.tree_rev {
            self.order_cache = (self.tree_rev, 0, Rc::new(self.subtree(self.root)));
        }
        self.order_cache.2.clone()
    }

    pub(crate) fn invalidate_caches(&mut self) {
        self.order_cache.0 = u64::MAX;
        self.order_rev += 1;
    }

    pub fn can_process(&self, id: NodeId) -> bool {
        let mut cur = self.get_node(id);
        while let Some(n) = cur {
            match n.str(nodes::Node::process_mode) {
                "always" => return true,
                "disabled" => return false,
                "when_paused" | "pausable" if self.waiting => return false,
                "when_paused" => return self.paused,
                "pausable" => return !self.paused,
                _ => cur = self.get_node(n.parent),
            }
        }
        !self.still()
    }

    // ------------------------------------------------------------ properties

    /// Write a stored property without checks or conversion.
    pub fn put(&mut self, id: NodeId, p: usize, v: impl Into<Value>) {
        let v = v.into();
        self.rev += 1;
        let rev = self.rev;
        if let Some(n) = self.get_node_mut(id) {
            if n.props[p] != v {
                n.props[p] = v;
                n.rev = rev;
                self.changes.add(id);
            }
        }
    }

    /// Mark a node as changed without changing it.
    pub(crate) fn touch(&mut self, id: NodeId) {
        self.rev += 1;
        let rev = self.rev;
        if let Some(n) = self.get_node_mut(id) {
            n.rev = rev;
            self.changes.add(id);
        }
    }

    pub fn check_prop(ty: &NodeType, p: usize, v: Value) -> Result<Value, String> {
        let def = ty.props[p];
        if let (Hint::Resource(_), Value::Str(_)) = (def.hint, &v) {
            return Ok(v);
        }
        let v = v.coerce(def.ty).map_err(|e| format!("{}.{}: {e}", ty.name(), def.name))?;
        match def.hint {
            Hint::Range(lo, hi) if !(lo..=hi).contains(&v.as_f64()) => {
                Err(format!("{}.{} must be between {lo} and {hi}, got {}", ty.name(), def.name, v.as_f64()))
            }
            Hint::Enum(options) if !options.contains(&v.as_str()) => {
                Err(format!("{}.{} must be one of {}, got {}", ty.name(), def.name, options.join(", "), v.to_json()))
            }
            Hint::File(ext) if !v.as_str().is_empty() && !ext.iter().any(|e| {
                let file = v.as_str().split('#').next().unwrap_or("").to_ascii_lowercase();
                file.ends_with(&format!(".{e}"))
            }) => Err(format!("{}.{} needs a file ending in {}, got {}", ty.name(), def.name, ext.join(", "), v.to_json())),
            Hint::Resource(r) => resource_def(r).expect("declared resource").check(v).map_err(|e| format!("{}.{}: {e}", ty.name(), def.name)),
            _ => Ok(v),
        }
    }

    /// Layer masks may be written as names or lists of names from `physics.layers`.
    fn layer_mask(&self, v: Value) -> Result<Value, String> {
        let names: Vec<&str> = match &v {
            Value::Str(s) => vec![s],
            Value::List(l) => l.iter().map(Value::as_str).collect(),
            _ => return Ok(v),
        };
        let mut mask = 0i64;
        for n in names {
            let i = self.settings.physics.layers.iter().position(|l| l == n).ok_or_else(|| {
                format!("no physics layer `{n}`. Layers in mote.toml: {}", self.settings.physics.layers.join(", "))
            })?;
            mask |= 1 << i;
        }
        Ok(mask.into())
    }

    /// Check and write a property, a virtual property or an exported script field.
    pub fn set(&mut self, id: NodeId, name: &str, v: Value) -> Result<(), String> {
        let Some(n) = self.get_node(id) else { return Err("the node no longer exists".into()) };
        let ty = n.node_type();
        let Some(p) = ty.prop(name) else {
            if n.script_attached {
                let host = self.host.clone().unwrap();
                match host.set(self, id, name, v.clone()) {
                    Some(r) => {
                        r.map_err(|e| format!("{name}: {e}"))?;
                        self.node_mut(id).script_props.insert(name.into(), v);
                        return Ok(());
                    }
                    None => return Err(format!("{} has no property `{name}`.{}", ty.name(), self.prop_hint(id, name))),
                }
            }
            return Err(format!("{} has no property `{name}`.{}", ty.name(), self.prop_hint(id, name)));
        };
        let v = if ty.props[p].hint == Hint::Layers { self.layer_mask(v)? } else { v };
        let v = Self::check_prop(ty, p, v)?;
        if ty.props[p].hint == Hint::Virtual {
            self.set_virtual(id, name, v);
            return Ok(());
        }
        let was_script = p == nodes::Node::script && self.node(id).props[p] != v;
        self.put(id, p, v);
        if was_script && self.node(id).ready {
            self.attach_script(id);
            self.callback_one(id, Callback::EnterTree);
            self.callback_one(id, Callback::Ready);
        }
        Ok(())
    }

    fn prop_hint(&self, id: NodeId, name: &str) -> String {
        let n = self.node(id);
        let mut names: Vec<String> = n.node_type().props.iter().map(|p| p.name.to_string()).collect();
        if let Some(h) = &self.host {
            let class = n.str(nodes::Node::script);
            names.extend(h.classes().into_iter().filter(|c| c.name == class).flat_map(|c| c.exports).map(|e| e.name));
        }
        suggest(name, names.iter().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default()
    }

    /// Read a property, a virtual property or an exported script field.
    pub fn get(&self, id: NodeId, name: &str) -> Option<Value> {
        let n = self.get_node(id)?;
        let ty = n.node_type();
        match ty.prop(name) {
            Some(p) if ty.props[p].hint == Hint::Virtual => Some(self.get_virtual(id, name)),
            Some(p) => Some(n.props[p].clone()),
            None if n.script_attached => self.host.as_ref()?.get(self, id, name),
            None => n.script_props.get(name).cloned(),
        }
    }

    fn get_virtual(&self, id: NodeId, name: &str) -> Value {
        let n = self.node(id);
        if n.is(nodes::Node3D::ID) {
            let euler = || quat_to_euler(n.v(nodes::Node3D::quaternion).as_quat());
            return match name {
                "rotation" => euler().into(),
                "rotation_degrees" => (euler() * (180.0 / std::f32::consts::PI)).into(),
                "global_position" => self.xform3(id).w_axis.truncate().into(),
                _ => Value::Nil,
            };
        }
        match name {
            "rotation_degrees" => (n.f64(nodes::Node2D::rotation).to_degrees()).into(),
            "global_position" => self.xform2(id).translation.into(),
            "global_rotation" => self.xform2(id).to_scale_angle_translation().1.into(),
            "progress_ratio" => {
                let len = crate::anim::path_length(self, n.parent);
                (if len > 0.0 { n.f32(nodes::PathFollow2D::progress) / len } else { 0.0 }).into()
            }
            _ => Value::Nil,
        }
    }

    fn set_virtual(&mut self, id: NodeId, name: &str, v: Value) {
        if self.node(id).is(nodes::Node3D::ID) {
            match name {
                "rotation" => self.put(id, nodes::Node3D::quaternion, euler_to_quat(v.as_vec3())),
                "rotation_degrees" => self.put(id, nodes::Node3D::quaternion, euler_to_quat(v.as_vec3() * (std::f32::consts::PI / 180.0))),
                "global_position" => {
                    let p = self.parent_xform3(id).inverse().transform_point3(v.as_vec3());
                    self.put(id, nodes::Node3D::position, p);
                }
                _ => {}
            }
            return;
        }
        match name {
            "rotation_degrees" => self.put(id, nodes::Node2D::rotation, v.as_f64().to_radians()),
            "global_position" => {
                let p = self.parent_xform2(id).inverse().transform_point2(v.as_vec2());
                self.put(id, nodes::Node2D::position, p);
            }
            "global_rotation" => {
                let parent = self.parent_xform2(id).to_scale_angle_translation().1;
                self.put(id, nodes::Node2D::rotation, v.as_f32() - parent);
            }
            "progress_ratio" => {
                let len = crate::anim::path_length(self, self.node(id).parent);
                self.put(id, nodes::PathFollow2D::progress, v.as_f32() * len);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ transforms

    pub fn local2(&self, id: NodeId) -> Affine2 {
        let n = self.node(id);
        Xform2 { position: n.vec2(nodes::Node2D::position), rotation: n.f32(nodes::Node2D::rotation), scale: n.vec2(nodes::Node2D::scale) }.affine()
    }
    pub fn local3(&self, id: NodeId) -> Mat4 {
        let n = self.node(id);
        trs(n.vec3(nodes::Node3D::position), n.v(nodes::Node3D::quaternion).as_quat(), n.vec3(nodes::Node3D::scale))
    }
    /// Transform of the nearest 2D ancestors. Other node types in between break the chain.
    pub fn parent_xform2(&self, id: NodeId) -> Affine2 {
        match self.get_node(id).map(|n| n.parent) {
            Some(p) if self.get_node(p).is_some_and(|n| n.is(nodes::Node2D::ID)) => self.xform2(p),
            _ => Affine2::IDENTITY,
        }
    }
    pub fn parent_xform3(&self, id: NodeId) -> Mat4 {
        match self.get_node(id).map(|n| n.parent) {
            Some(p) if self.get_node(p).is_some_and(|n| n.is(nodes::Node3D::ID)) => self.xform3(p),
            _ => Mat4::IDENTITY,
        }
    }
    pub fn xform2(&self, id: NodeId) -> Affine2 {
        self.parent_xform2(id) * self.local2(id)
    }
    pub fn xform3(&self, id: NodeId) -> Mat4 {
        self.parent_xform3(id) * self.local3(id)
    }
    /// Set the world transform by changing the local one.
    pub fn set_xform2(&mut self, id: NodeId, g: Affine2) {
        let (scale, angle, pos) = (self.parent_xform2(id).inverse() * g).to_scale_angle_translation();
        self.put(id, nodes::Node2D::position, pos);
        self.put(id, nodes::Node2D::rotation, angle);
        self.put(id, nodes::Node2D::scale, scale);
    }
    pub fn set_xform3(&mut self, id: NodeId, g: Mat4) {
        let (scale, rot, pos) = (self.parent_xform3(id).inverse() * g).to_scale_rotation_translation();
        self.put(id, nodes::Node3D::position, pos);
        self.put(id, nodes::Node3D::quaternion, rot.normalize());
        self.put(id, nodes::Node3D::scale, scale);
    }
    /// The node and every 2D, 3D or layer ancestor is visible.
    pub fn visible_in_tree(&self, id: NodeId) -> bool {
        let mut cur = self.get_node(id);
        while let Some(n) = cur {
            if n.node_type().prop("visible").is_some_and(|p| !n.bool(p)) {
                return false;
            }
            cur = self.get_node(n.parent);
        }
        true
    }

    // ------------------------------------------------------------ calls and signals

    /// Call a script method or a built-in method. A script method of the same name wins.
    pub fn call(&mut self, id: NodeId, method: &str, args: Args) -> CallResult {
        let Some(n) = self.get_node(id) else { return Err(format!("{method}: the node no longer exists")) };
        let ty = n.node_type();
        if n.script_attached {
            let host = self.host.clone().unwrap();
            if host.has_method(self, id, method) {
                return host.call(self, id, method, args);
            }
        }
        if ty.has_method(method) {
            return self.call_builtin(id, method, args);
        }
        let hint = suggest(method, ty.methods.iter().map(|m| m.name)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        Err(format!("{} has no method `{method}`.{hint} `can {}` lists what it has", self.path_of(id), n.name))
    }

    /// Call the engine's own implementation, bypassing scripts.
    pub fn call_builtin(&mut self, id: NodeId, method: &str, args: Args) -> CallResult {
        if let Some(r) = crate::methods::call(self, id, method, args) {
            return r;
        }
        for i in 0..self.modules.len() {
            if let Some(mut m) = self.modules[i].take() {
                let r = m.method(self, id, method, args);
                self.modules[i] = Some(m);
                if let Some(r) = r {
                    return r;
                }
            }
        }
        let ty = self.node(id).node_type();
        if let Some(def) = ty.methods.iter().rev().find(|m| self.unseen && m.name == method) {
            crate::sig::bind(method, def.sig, args)?;
            return Ok(nothing(def.sig));
        }
        Err(format!("{}: `{method}` needs an engine module that is not loaded", self.path_of(id)))
    }

    pub fn global_defs(&self) -> Vec<&'static GlobalDef> {
        crate::methods::GLOBALS.iter().chain(crate::net::GLOBALS).chain(self.modules.iter().flatten().flat_map(|m| m.globals())).collect()
    }

    /// Call a global such as `physics2d.raycast` or `tree.change_scene`.
    pub fn call_global(&mut self, func: &str, args: Args) -> CallResult {
        if crate::methods::GLOBALS.iter().chain(crate::net::GLOBALS).any(|g| g.name == func) {
            return crate::methods::call_global(self, func, args);
        }
        for i in 0..self.modules.len() {
            if self.modules[i].as_ref().is_some_and(|m| m.globals().iter().any(|g| g.name == func)) {
                let mut m = self.modules[i].take().unwrap();
                let r = m.global(self, func, args);
                self.modules[i] = Some(m);
                return r;
            }
        }
        if self.unseen && func == "voice_chat.state" {
            return Ok(crate::net::Voice::default().to_value());
        }
        if self.unseen && (func.starts_with("audio.") || func.starts_with("voice_chat.")) {
            return Ok(Value::Nil);
        }
        let names: Vec<_> = self.global_defs().iter().map(|g| g.name).collect();
        let hint = crate::methods::godot_name(func).or_else(|| suggest(func, names)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        Err(format!("no global function `{func}`.{hint}"))
    }

    pub fn connect(&mut self, from: NodeId, signal: &str, target: NodeId, method: &str, args: Vec<Value>, one_shot: bool) -> Result<(), String> {
        let Some(n) = self.get_node_mut(from) else { return Err("the node no longer exists".into()) };
        let c = Connection { signal: signal.into(), target, method: method.into(), args, one_shot };
        if !n.connections.contains(&c) {
            n.connections.push(c);
        }
        Ok(())
    }
    pub fn disconnect(&mut self, from: NodeId, signal: &str, target: NodeId, method: &str) {
        if let Some(n) = self.get_node_mut(from) {
            n.connections.retain(|c| !(&*c.signal == signal && c.target == target && &*c.method == method));
        }
    }

    /// Call every connected method now, in connection order.
    pub fn emit(&mut self, id: NodeId, signal: &str, args: Args) {
        let Some(n) = self.get_node(id) else { return };
        let conns: Vec<Connection> = n.connections.iter().filter(|c| &*c.signal == signal).cloned().collect();
        if signal != "ready" && signal != "tree_exiting" {
            // A node by its path: when the event is read, it may be gone.
            let args = args.iter().map(|a| match a {
                Value::Node(n) if self.alive(*n) => serde_json::json!({"node": self.path_of(*n)}),
                a => a.to_json(),
            }).collect();
            self.record("signal", id, || (signal.to_string(), args));
        }
        if conns.is_empty() {
            return;
        }
        if self.emit_depth > 64 {
            self.error("signal", id, format!("`{signal}` stopped: signals call each other in a loop"));
            return;
        }
        self.emit_depth += 1;
        for c in conns {
            if c.one_shot {
                if let Some(n) = self.get_node_mut(id) {
                    n.connections.retain(|x| x != &c);
                }
            }
            if !self.alive(c.target) {
                continue;
            }
            // Built-in methods take only their own parameters, so `body_entered -> .queue_free` works.
            let mut a = args.to_vec();
            a.extend(c.args.iter().cloned());
            if self.node(c.target).node_type().has_method(&c.method) && !self.script_has(c.target, &c.method) {
                a = c.args.clone();
            }
            if let Err(e) = self.call(c.target, &c.method, &a) {
                self.error("signal", c.target, format!("handler {} of `{signal}`: {e}", c.method));
            }
        }
        self.emit_depth -= 1;
    }

    fn script_has(&self, id: NodeId, method: &str) -> bool {
        self.node(id).script_attached && self.host.as_ref().is_some_and(|h| h.has_method(self, id, method))
    }

    /// Emit after the current phase. The only way modules raise signals.
    pub fn defer_emit(&mut self, node: NodeId, signal: &str, args: Vec<Value>) {
        self.deferred.push_back(Deferred::Emit { node, signal: signal.into(), args });
    }
    pub fn defer_call(&mut self, node: NodeId, method: &str, args: Vec<Value>) {
        self.deferred.push_back(Deferred::Call { node, method: method.into(), args });
    }

    pub(crate) fn flush_deferred(&mut self) {
        // Bounded, so two nodes deferring calls to each other continue next tick instead of hanging.
        for _ in 0..100_000 {
            match self.deferred.pop_front() {
                None => return,
                Some(Deferred::Emit { node, signal, args }) => self.emit(node, &signal, &args),
                Some(Deferred::Call { node, method, args }) => {
                    if self.alive(node) {
                        if let Err(e) = self.call(node, &method, &args) {
                            self.error("script", node, e);
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ log, events, random

    pub fn log(&mut self, level: Level, source: &str, node: NodeId, message: impl Into<String>) {
        let message = message.into();
        let node = if node.is_none() { String::new() } else { self.path_of(node) };
        self.seq += 1;
        // The same error every tick would push everything else out of the ring.
        if let Some(e) = self.log.iter_mut().rev().take(16).find(|e| e.level == level && e.source == source && e.message == message && e.node == node) {
            e.count += 1;
            e.tick = self.tick;
            return;
        }
        if self.log.len() == RING {
            self.log.pop_front();
        }
        self.log.push_back(LogEntry { seq: self.seq, tick: self.tick, level, source: source.into(), message, node, count: 1 });
    }
    pub fn error(&mut self, source: &str, node: NodeId, message: impl Into<String>) {
        self.log(Level::Error, source, node, message);
    }

    pub(crate) fn record(&mut self, kind: &'static str, id: NodeId, f: impl FnOnce() -> (String, Vec<serde_json::Value>)) {
        if !self.record_events {
            return;
        }
        let (detail, args) = f();
        self.seq += 1;
        if self.events.len() == RING {
            self.events.pop_front();
        }
        let e = Event { seq: self.seq, tick: self.tick, kind, node: self.path_of(id), detail, args };
        self.events.push_back(e);
    }

    /// SplitMix64: the only randomness in the engine, saved in snapshots.
    pub fn rand_u64(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// 0 up to but not including 1.
    pub fn randf(&mut self) -> f64 {
        (self.rand_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn seed(&mut self, seed: u64) {
        self.rng = seed ^ 0x9e37_79b9_7f4a_7c15;
    }

    // ------------------------------------------------------------ assets

    /// Forget parsed files, after they changed on disk. Empty clears everything.
    pub fn invalidate_asset(&mut self, path: &str) {
        if path.is_empty() {
            self.scene_cache.borrow_mut().clear();
            self.resource_cache.borrow_mut().clear();
        } else {
            self.scene_cache.borrow_mut().remove(path);
            self.resource_cache.borrow_mut().retain(|k, _| !k.starts_with(path));
        }
        self.rev += 1;
    }

    pub fn load_scene(&self, path: &str) -> Result<Rc<SceneDoc>, String> {
        if let Some(d) = self.scene_cache.borrow().get(path) {
            return Ok(d.clone());
        }
        let bytes = self.assets.read(path).ok_or_else(|| {
            let files = self.assets.list();
            let hint = suggest(path, files.iter().map(String::as_str).filter(|f| f.ends_with(".scene"))).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            format!("scene file `{path}` not found.{hint}")
        })?;
        let text = std::str::from_utf8(&bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
        let doc = Rc::new(SceneDoc::parse(text).map_err(|e| format!("{path}: {e}"))?);
        self.scene_cache.borrow_mut().insert(path.into(), doc.clone());
        Ok(doc)
    }

    /// Value of a resource property: the inline map, or the parsed file it names.
    pub fn resource(&self, id: NodeId, p: usize) -> Result<Value, String> {
        let n = self.node(id);
        let Value::Str(path) = &n.props[p] else { return Ok(n.props[p].clone()) };
        if path.is_empty() {
            return Ok(BTreeMap::new().into());
        }
        let Hint::Resource(schema) = n.node_type().props[p].hint else { return Ok(Value::Nil) };
        self.load_resource(path, schema)
    }

    pub fn load_resource(&self, path: &str, schema: &str) -> Result<Value, String> {
        let key = format!("{path}\0{schema}");
        if let Some(r) = self.resource_cache.borrow().get(&key) {
            return r.clone();
        }
        let r = self.read_resource(path, schema);
        self.resource_cache.borrow_mut().insert(key, r.clone());
        r
    }

    /// The same without keeping it, for whoever keeps something smaller made from it: a large mesh takes
    /// twenty times the room as values.
    pub fn read_resource(&self, path: &str, schema: &str) -> Result<Value, String> {
        let bytes = self.assets.read(path).ok_or_else(|| format!("resource file `{path}` not found"))?;
        World::parse_resource(path, &bytes, schema)
    }
    /// The same with bytes that were read already, also on another thread.
    pub fn parse_resource(path: &str, bytes: &[u8], schema: &str) -> Result<Value, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
        let json = serde_json::from_str(&strip_comments(text)).map_err(|e| format!("{path}: {e}"))?;
        resource_def(schema).ok_or("unknown resource schema")?.check(Value::from_json(&json)).map_err(|e| format!("{path}: {e}"))
    }

    // ------------------------------------------------------------ scenes

    /// Load a scene file under `parent` and start it. Problems with single properties are
    /// logged and skipped, so one typo does not hide the rest of the scene.
    pub fn instantiate(&mut self, path: &str, parent: NodeId, name: &str, props: &[(String, Value)]) -> Result<NodeId, String> {
        let root = self.build(path, parent, name, 0)?;
        for (k, v) in props {
            self.set_scene_prop(root, k, v.clone(), path, 0);
        }
        if self.in_tree(parent) {
            self.enter(root);
        } else {
            self.attach_scripts(root);
        }
        Ok(root)
    }

    fn build(&mut self, path: &str, parent: NodeId, name: &str, depth: u32) -> Result<NodeId, String> {
        if depth > 32 {
            return Err(format!("{path}: scenes contain each other in a loop"));
        }
        let doc = self.load_scene(path)?;
        let scene: Arc<str> = path.into();
        let mut ids: Vec<NodeId> = Vec::with_capacity(doc.nodes.len());
        for (i, n) in doc.nodes.iter().enumerate() {
            let under = n.parent.map(|p| ids[p]).unwrap_or(parent);
            let nm = if i == 0 && !name.is_empty() { name } else { &n.name };
            let made = if under.is_none() {
                Err("its parent could not be created".into())
            } else if n.is_instance() {
                self.build(&n.kind, under, nm, depth + 1)
            } else {
                self.create(&n.kind, nm, under)
            };
            let id = match made {
                Ok(id) => id,
                Err(e) if i == 0 => return Err(format!("{path}: line {}: {e}", n.line + 1)),
                Err(e) => {
                    self.error("scene", NodeId::NONE, format!("{path}: line {}: {e}", n.line + 1));
                    ids.push(NodeId::NONE);
                    continue;
                }
            };
            let origin = Origin { scene: scene.clone(), path: doc.path(i).as_str().into() };
            self.node_mut(id).origins.push(origin);
            ids.push(id);
            for p in &n.props {
                self.set_scene_prop(id, &p.key, Value::from_json(&p.value), path, p.line + 1);
            }
        }
        for (i, n) in doc.nodes.iter().enumerate() {
            for c in &n.connections {
                if ids[i].is_none() {
                    continue;
                }
                match self.find(ids[i], &c.target) {
                    Some(t) => {
                        let args = c.args.iter().map(Value::from_json).collect();
                        let _ = self.connect(ids[i], &c.signal, t, &c.method, args, false);
                    }
                    None => self.error("scene", ids[i], format!("{path}: line {}: no node `{}`", c.line + 1, c.target)),
                }
            }
        }
        Ok(ids[0])
    }

    pub(crate) fn make_scene_node(&mut self, kind: &str, name: &str, parent: NodeId) -> Result<NodeId, String> {
        if kind.ends_with(".scene") { self.build(kind, parent, name, 1) } else { self.create(kind, name, parent) }
    }

    /// Apply one scene property. Unknown names are kept for the script, which checks them later.
    pub(crate) fn set_scene_prop(&mut self, id: NodeId, key: &str, v: Value, file: &str, line: usize) {
        let at = if line > 0 { format!("{file}: line {line}: ") } else { String::new() };
        let (target, name) = match key.rsplit_once('.') {
            Some((path, name)) => match self.find(id, path) {
                Some(t) => (t, name),
                None => return self.error("scene", id, format!("{at}no node `{path}` to override")),
            },
            None => (id, key),
        };
        let n = self.node(target);
        if n.node_type().prop(name).is_none() {
            // Decided when the script is attached, because the script line may still follow.
            if !n.ready {
                self.node_mut(target).script_props.insert(name.into(), v);
                return;
            }
        }
        if let Err(e) = self.set(target, name, v) {
            self.error("scene", target, format!("{at}{e}"));
        }
    }

    /// Replace the main scene at the end of this tick.
    pub fn change_scene(&mut self, path: &str) -> Result<(), String> {
        crate::busy::expect_load();
        self.load_scene(path)?;
        self.pending_scene = Some(path.into());
        Ok(())
    }

    /// Load autoloads and the main scene.
    pub fn start(&mut self) -> Result<(), String> {
        let settings = self.settings.clone();
        for (name, path) in &settings.autoload {
            self.instantiate(path, self.root, name, &[])?;
        }
        self.switch_scene(&settings.main_scene.clone())
    }

    pub(crate) fn switch_scene(&mut self, path: &str) -> Result<(), String> {
        for c in self.node(self.root).children.clone() {
            if self.alive(c) && !self.stays(c) {
                self.free_now(c);
            }
        }
        self.current_scene = path.into();
        let id = self.instantiate(path, self.root, "", &[])?;
        self.record("scene", id, || (path.to_string(), vec![]));
        Ok(())
    }

    // ------------------------------------------------------------ tick

    /// Visible area in UI pixels.
    pub fn screen_size(&self) -> glam::Vec2 {
        let s = &self.settings.window;
        self.input.screen.map_or(glam::Vec2::new(s.width as f32, s.height as f32), Into::into)
    }

    /// Advance the game by one fixed step.
    pub fn step(&mut self, events: Vec<InputEvent>) {
        self.tick += 1;
        self.changes.begin_tick();
        let base = 1.0 / self.settings.tick_rate as f64;
        let dt = base * self.time_scale;
        self.waiting = events.iter().any(|e| matches!(e, InputEvent::Waiting));
        self.input.begin_tick(events);
        if !self.waiting {
            self.input.beat += 1;
            self.carry_out_orders();
            self.flush_deferred();
        }
        self.run_modules(Phase::Input, dt);
        self.flush_deferred();

        let scripted = self.scripted_nodes();
        if let Some(h) = self.host.clone() {
            for e in self.input.events.clone().into_iter().filter(|e| !matches!(e, InputEvent::Screen { .. } | InputEvent::Service { .. } | InputEvent::Order(_) | InputEvent::Waiting | InputEvent::Link(_) | InputEvent::Voice(_))) {
                self.metered("scripts", |w| h.input(w, &scripted, &e));
            }
            self.metered("scripts", |w| h.callback(w, &scripted, Callback::PhysicsProcess, dt));
        }
        self.flush_deferred();
        if !self.still() {
            self.run_modules(Phase::Physics, dt);
            self.flush_deferred();
        }
        if let Some(h) = self.host.clone() {
            let scripted = self.scripted_nodes();
            self.metered("scripts", |w| h.callback(w, &scripted, Callback::Process, dt));
        }
        self.flush_deferred();
        crate::anim::tick(self, dt);
        self.flush_deferred();
        self.run_modules(Phase::Late, dt);
        self.flush_deferred();

        for id in std::mem::take(&mut self.to_free) {
            self.free_now(id);
        }
        if let Some(p) = self.pending_scene.take() {
            if let Err(e) = self.switch_scene(&p) {
                self.error("scene", NodeId::NONE, e);
            }
        }
        if !self.still() {
            self.time += dt;
        }
        self.waiting = false;
    }

    fn metered(&mut self, part: &'static str, f: impl FnOnce(&mut World)) {
        let begun = self.meter.as_ref().map(|m| (m.clock)());
        f(self);
        if let (Some(t), Some(m)) = (begun, &mut self.meter) {
            *m.parts.entry(part).or_default() += (m.clock)() - t;
        }
    }

    fn run_modules(&mut self, phase: Phase, dt: f64) {
        for i in 0..self.modules.len() {
            if let Some(mut m) = self.modules[i].take() {
                let name = m.name();
                self.metered(name, |w| m.tick(w, phase, dt));
                self.modules[i] = Some(m);
            }
        }
    }

    /// Nodes with running scripts, by priority, then tree order.
    pub fn scripted_nodes(&mut self) -> Vec<NodeId> {
        let order = self.tree_order();
        let mut v: Vec<NodeId> = order.iter().copied().filter(|n| self.get_node(*n).is_some_and(|x| x.script_attached && x.ready && !x.freeing) && self.can_process(*n)).collect();
        v.sort_by_key(|n| self.node(*n).i64(nodes::Node::process_priority));
        v
    }

    pub fn revision(&self) -> u64 {
        self.rev
    }

    /// Nodes created, freed, moved or changed since `cursor` was taken, with repeats. `None`
    /// means the cursor is older than the previous tick or than a snapshot: look at every node.
    pub fn changes_since(&self, cursor: u64) -> Option<&[NodeId]> {
        self.changes.ids.get(cursor.checked_sub(self.changes.start)? as usize..)
    }
    pub fn change_cursor(&self) -> u64 {
        self.changes.start + self.changes.ids.len() as u64
    }

    /// True for values that a scene file would hold for this property.
    pub fn is_saved_prop(ty: &NodeType, p: usize) -> bool {
        !matches!(ty.props[p].hint, Hint::State | Hint::Virtual) && ty.props[p].ty != Ty::Node
    }
}
