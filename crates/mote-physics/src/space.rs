//! One physics space: the solver world, and what is known about each node in it.
//!
//! The node tree is the truth. `sync.rs` copies changed nodes into the solver, `step.rs`
//! advances it and copies moving bodies back. Lengths inside the solver are metres; `k` is the
//! number of node units per metre (1 in 3D). Solver colliders carry a `Tag`, so queries can
//! filter and name what they hit without touching the tree.

use super::*;
use mote_core::world::Node;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Static,
    Tiles,
    Animatable,
    Rigid,
    Character,
    Area,
}

/// A collider, or a shape that could not be built (reported once, until it changes).
#[derive(Clone, Serialize, Deserialize)]
pub struct Part {
    pub node: NodeId,
    /// Hash of all that shapes it.
    pub key: u64,
    pub collider: Option<ColliderHandle>,
}

/// The surface a character stands on.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Floor {
    pub body: NodeId,
    /// Where it was when the character last followed it.
    pub pose: Pose,
    /// Movement passed on since the last `move_and_slide`.
    pub carried: Vek,
    pub tick: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Body {
    pub handle: RigidBodyHandle,
    pub kind: Kind,
    /// World revision up to which the node's own properties are known here.
    pub seen: u64,
    /// Node transform that the solver agrees with.
    pub xf: Xf,
    pub scale: Vek,
    /// Pose at the end of the last step; the solver moves driven bodies from here to `xf`.
    pub start: Pose,
    pub parts: Vec<Part>,
    /// Velocity as last read from or written to the node.
    pub lin: Vek,
    pub ang: Ang,
    pub mass: f32,
    /// Surface speed of conveyor belts, metres per second.
    pub belt: Vek,
    /// Bodies inside an area or touching a contact monitor.
    pub inside: BTreeSet<NodeId>,
    /// Areas inside an area.
    pub areas: BTreeSet<NodeId>,
    pub floor: Option<Floor>,
}

#[derive(Serialize, Deserialize)]
pub struct JointRec {
    pub handle: Option<ImpulseJointHandle>,
    pub seen: u64,
    /// Hash of the properties that place it; the frames are kept while this stays the same.
    pub place: u64,
    pub bodies: [NodeId; 2],
    pub frames: [Pose; 2],
}

#[derive(Serialize, Deserialize)]
pub struct Space {
    pub k: f32,
    /// In node units.
    pub gravity: Vek,
    pub sim: PhysicsWorld,
    pub bodies: BTreeMap<NodeId, Body>,
    pub joints: BTreeMap<NodeId, JointRec>,
    /// Joints to look at before the next step, and jointed bodies to remove then.
    pub joints_due: BTreeSet<NodeId>,
    pub doomed: Vec<RigidBodyHandle>,
    pub agents: BTreeMap<NodeId, agent::Agent>,
    /// Fixed body that joints without a second body hang from.
    pub ground: Option<RigidBodyHandle>,
    /// Pickable objects under the mouse.
    pub hover: BTreeSet<NodeId>,
    /// Counts changes to what blocks navigation.
    pub obstacles_rev: u64,
    /// False until the first body; an unused space needs no bytes in snapshots.
    pub used: bool,

    // Derived; rebuilt after loading.
    #[serde(skip)]
    pub cursor: Option<u64>,
    /// Physics object that each shape node belongs to.
    #[serde(skip)]
    pub owner: BTreeMap<NodeId, NodeId>,
    #[serde(skip)]
    pub grids: Vec<nav::Grid>,
    /// Serialized large shapes by hash, which snapshots refer to instead of repeating them.
    #[serde(skip)]
    pub large: BTreeMap<u64, Arc<[u8]>>,
    /// The hash of each large shape in use, by its address.
    #[serde(skip)]
    pub hashes: BTreeMap<usize, (SharedShape, u64)>,
    /// Meshes by the hash of their triangles: copies of one mesh share one shape.
    #[serde(skip)]
    pub built: Built,
}

/// What a collider belongs to, packed into its user data.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tag {
    pub node: NodeId,
    pub layer: u32,
    pub area: bool,
    pub one_way: bool,
    pub monitorable: bool,
    /// Blocks navigation.
    pub obstacle: bool,
}

impl Tag {
    pub fn pack(self) -> u128 {
        let flags = self.area as u128 | (self.one_way as u128) << 1 | (self.monitorable as u128) << 2 | (self.obstacle as u128) << 3;
        self.node.0 as u128 | (self.layer as u128) << 64 | flags << 96
    }
    pub fn of(c: &Collider) -> Tag {
        let d = c.user_data;
        let flag = |i: u32| d >> (96 + i) & 1 == 1;
        Tag { node: NodeId(d as u64), layer: (d >> 64) as u32, area: flag(0), one_way: flag(1), monitorable: flag(2), obstacle: flag(3) }
    }
}

pub fn kind_of(n: &Node) -> Option<Kind> {
    if !n.is(n::Object::ID) {
        return is_tiles(n).then_some(Kind::Tiles);
    }
    Some(match () {
        _ if n.is(n::Animatable::ID) => Kind::Animatable,
        _ if n.is(n::Rigid::ID) => Kind::Rigid,
        _ if n.is(n::Character::ID) => Kind::Character,
        _ if n.is(n::Area::ID) => Kind::Area,
        _ => Kind::Static,
    })
}
fn is_tiles(n: &Node) -> bool {
    DIM == 2 && n.is(mote_core::nodes::TileMapLayer::ID)
}

/// FNV-1a.
pub fn hash<B: std::borrow::Borrow<u8>>(bytes: impl IntoIterator<Item = B>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ *b.borrow() as u64).wrapping_mul(0x0100_0000_01b3))
}

impl Space {
    pub fn new(k: f32, gravity: Vek) -> Space {
        Space {
            k,
            gravity,
            sim: PhysicsWorld::new(),
            bodies: BTreeMap::new(),
            joints: BTreeMap::new(),
            joints_due: BTreeSet::new(),
            doomed: vec![],
            agents: BTreeMap::new(),
            ground: None,
            hover: BTreeSet::new(),
            obstacles_rev: 0,
            used: false,
            cursor: None,
            owner: BTreeMap::new(),
            grids: vec![],
            large: BTreeMap::new(),
            hashes: BTreeMap::new(),
            built: BTreeMap::new(),
        }
    }

    pub fn body(&self, id: NodeId) -> Option<&Body> {
        self.bodies.get(&id)
    }
    /// Current pose in metres.
    pub fn pose(&self, id: NodeId) -> Option<Pose> {
        Some(*self.sim.bodies.get(self.bodies.get(&id)?.handle)?.position())
    }

    /// Large meshes never change and would be most of a snapshot, so each is cut out of the
    /// bytes and replaced by its hash: count, (offset, hash) pairs, then the rest.
    pub fn save(&self) -> Vec<u8> {
        if !self.used && self.agents.is_empty() {
            return bincode::serialize(&self.gravity).expect("gravity");
        }
        // Written without measuring first, which would double the time.
        let mut all = Vec::with_capacity(4096 + self.bodies.len() * 1024);
        bincode::serialize_into(&mut all, self).expect("physics state");
        let mut cuts: Vec<(u64, u64)> = vec![];
        let mut rest: Vec<u8> = vec![];
        let mut from = 0;
        for (_, c) in self.sim.colliders.iter() {
            let Some((_, key)) = self.hashes.get(&address(c.shared_shape())) else { continue };
            let Some(blob) = self.large.get(key) else { continue };
            if let Some(at) = find(&all[from..], blob) {
                rest.extend(&all[from..from + at]);
                cuts.push((rest.len() as u64, *key));
                from += at + blob.len();
            }
        }
        let mut out = bincode::serialize(&cuts).expect("cuts");
        out.reserve(rest.len() + all.len() - from);
        out.extend(rest);
        out.extend(&all[from..]);
        out
    }

    /// `fresh` is an empty space with the project's settings.
    pub fn load(&mut self, w: &World, data: &[u8], fresh: Space) -> Result<(), String> {
        let (large, built) = (std::mem::take(&mut self.large), std::mem::take(&mut self.built));
        let bad = |e: bincode::Error| format!("the physics part of the snapshot does not fit this engine version: {e}");
        if data.len() == size_of::<Vek>() {
            *self = Space { large, built, gravity: bincode::deserialize(data).map_err(bad)?, ..fresh };
            return Ok(());
        }
        let mut rest = data;
        let cuts: Vec<(u64, u64)> = bincode::deserialize_from(&mut rest).map_err(bad)?;
        (self.large, self.built) = (large, built);
        if cuts.iter().any(|c| !self.large.contains_key(&c.1)) {
            self.remember_all_large(w);
        }
        let mut all = Vec::with_capacity(data.len());
        let mut from = 0;
        for &(at, key) in &cuts {
            let blob = self.large.get(&key).ok_or("a collision mesh used by the snapshot no longer exists in the project")?;
            all.extend(rest.get(from..at as usize).ok_or("damaged physics snapshot")?);
            all.extend(&blob[..]);
            from = at as usize;
        }
        all.extend(&rest[from..]);
        let new: Space = bincode::deserialize(&all).map_err(bad)?;
        *self = Space { large: std::mem::take(&mut self.large), built: std::mem::take(&mut self.built), ..new };
        let large = self.sim.colliders.iter().map(|(_, c)| c.shared_shape()).filter(|s| is_large(&*s.0));
        self.hashes = large.zip(&cuts).map(|(s, (_, key))| (address(s), (s.clone(), *key))).collect();
        self.owner = self.bodies.iter().flat_map(|(id, b)| b.parts.iter().map(|p| (p.node, *id))).collect();
        let sources: Vec<_> = self.owner.iter().filter(|(s, _)| w.alive(**s)).filter_map(|(s, id)| Some((mesh_source(w, *s)?, *id))).collect();
        self.owner.extend(sources);
        Ok(())
    }

    pub fn remember_large(&mut self, s: &SharedShape) {
        if is_large(&*s.0) && !self.hashes.contains_key(&address(s)) {
            let blob = bincode::serialize(s).expect("shape");
            let key = hash(&blob);
            self.large.entry(key).or_insert_with(|| blob.into());
            self.hashes.insert(address(s), (s.clone(), key));
        }
    }
    /// Drop large shapes that no collider uses any more. Their bytes stay for older snapshots.
    pub fn forget_unused(&mut self) {
        let built: BTreeSet<usize> = self.built.values().map(address).collect();
        // One reference is held by `hashes`, and one by `built`.
        self.hashes.retain(|at, (s, _)| Arc::strong_count(&s.0) > 1 + built.contains(at) as usize);
        let hashes = &self.hashes;
        self.built.retain(|_, s| hashes.contains_key(&address(s)));
    }
    /// A snapshot from another process: build the meshes that the restored nodes name.
    fn remember_all_large(&mut self, w: &World) {
        for id in w.of_type(n::Shape::ID) {
            if let Some(o) = sync::owner_of(w, id) {
                let scale = split(&xform(w, o)).1;
                let (_, s) = split(&sync::relative(w, o, id, scale));
                if let Ok(s) = build_shape(w, id, s, self.k, false, &mut self.built) {
                    self.remember_large(&s);
                }
            }
        }
    }
}

/// Where a shape lies in memory, which names it as long as it is held.
fn address(s: &SharedShape) -> usize {
    Arc::as_ptr(&s.0) as *const () as usize
}
pub fn is_large(s: &dyn Shape) -> bool {
    matches!(s.shape_type(), ShapeType::TriMesh | ShapeType::HeightField)
}
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let head = needle.get(..16)?;
    hay.windows(16).enumerate().find(|(i, x)| *x == head && hay[*i..].starts_with(needle)).map(|x| x.0)
}
