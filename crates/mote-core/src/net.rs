//! Playing together: what the world itself has to do with it. Every computer runs the whole game. Whatever a
//! player does to the shared game is an *order*, which arrives on all computers as an input event in the same
//! beat, so the same game follows everywhere. Who sends what to whom is in `mote-net`.
//!
//! A *beat* is a tick in which the shared game went on. While a computer waits for the others it still ticks,
//! so that its camera and interface stay smooth, but only what belongs to that computer may change.

use crate::input::InputEvent;
use crate::nodes::{AudioStreamPlayer, AudioStreamPlayer2D, AudioStreamPlayer3D, Camera2D, Camera3D, UILayer};
use crate::snapshot::fingerprint;
use crate::value::{NodeId, Reader, Value};
use crate::world::{GlobalDef, World};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Group of nodes that belong to one computer, with everything below them: they may differ between players.
pub const LOCAL: &str = "local";
/// Group of nodes that are shared themselves, while everything below them is local: a game whose rules live in one
/// script and whose nodes only show them.
pub const LOCAL_CHILDREN: &str = "local_children";
/// More players than this cannot take part.
pub const SEATS: u8 = 16;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    pub seat: u8,
    pub name: String,
    /// Playing now. Others keep their seat for when they come back.
    pub here: bool,
    /// Whose seat it is: fingerprint of the key of their computer. Empty on the seat of the host.
    pub key: String,
    /// Milliseconds there and back.
    pub ping: u32,
    /// Milliseconds that their game is behind that of the host.
    pub behind: u32,
}

/// A game somebody nearby has opened.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    pub name: String,
    pub host: String,
    pub code: String,
    pub players: u8,
    /// Has the same version of the game, so one can join.
    pub fits: bool,
}

/// What a computer knows about the connection. Never part of the shared game, except the seats, which are kept
/// with saved games so that everybody gets their place back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    /// `alone`, `opening`, `hosting`, `joining`, `loading`, `playing`, `waiting` (nothing comes from the host).
    pub state: String,
    /// Why it ended or what is wrong, for the player.
    pub text: String,
    /// What others need to join.
    pub code: String,
    /// Seat of this computer; 0 while alone and for the host.
    pub seat: u8,
    pub players: Vec<Player>,
    pub found: Vec<Found>,
}

impl Link {
    pub fn on(&self) -> bool {
        matches!(self.state.as_str(), "hosting" | "playing" | "waiting")
    }
}

/// What a computer knows about the voice chat. Never part of the shared game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    /// This player has turned it on.
    pub on: bool,
    /// Others can hear this player right now.
    pub talking: bool,
    /// How loud the microphone is, 0..10. 0 while it is not listened to.
    pub level: u8,
    /// Seats of those who are heard now.
    pub speaking: Vec<u8>,
    /// Seats of the others who have voice chat on. Nobody else hears this player.
    pub with: Vec<u8>,
    /// What is wrong with the microphone, for the player.
    pub text: String,
}

impl Voice {
    pub fn to_value(&self) -> Value {
        let seats = |l: &[u8]| Value::from(l.iter().map(|s| Value::from(*s as i64)).collect::<Vec<_>>());
        BTreeMap::from([
            ("on".to_string(), self.on.into()), ("talking".into(), self.talking.into()), ("level".into(), (self.level as i64).into()),
            ("speaking".into(), seats(&self.speaking)), ("with".into(), seats(&self.with)), ("text".into(), self.text.as_str().into()),
        ]).into()
    }
}

/// Something a player wants to happen in the shared game: a method with the attribute `[Order]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Order {
    #[serde(default)]
    pub seat: u8,
    /// Path of the node; empty for every script that has the method.
    #[serde(default)]
    pub node: String,
    pub method: String,
    /// The arguments as [`pack`] writes them, because text would round numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packed: Vec<u8>,
    /// The arguments as readable values, for tests and agents. Used when `packed` is empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<serde_json::Value>,
}

pub fn pack(args: &[Value]) -> Vec<u8> {
    let mut b = vec![];
    Value::List(args.to_vec().into()).encode(&mut b);
    b
}

impl Order {
    pub fn values(&self) -> Result<Vec<Value>, String> {
        if self.packed.is_empty() {
            return Ok(self.args.iter().map(Value::from_json).collect());
        }
        Reader::new(&self.packed).value().map(|v| v.as_list().to_vec()).ok_or_else(|| "damaged order".into())
    }
}

/// Asked for by a script; the host of the world does it after the tick.
#[derive(Clone, Debug, PartialEq)]
pub enum NetRequest {
    Host { name: String, internet: bool, most: u8 },
    Join { code: String, name: String },
    Leave,
    Search { on: bool },
    Kick { seat: u8 },
    Order(Order),
}

pub static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "net.host", sig: "(name: Str, internet: Bool = false, most: Int = 8)", doc: "Let others join the running game. `name` is this player's. Without `internet` only computers in the same network find it." },
    GlobalDef { name: "net.join", sig: "(code: Str, name: Str)", doc: "Join the game that somebody hosts. Its state replaces the one here." },
    GlobalDef { name: "net.leave", sig: "()", doc: "End playing together. The game goes on alone from where it is." },
    GlobalDef { name: "net.search", sig: "(on: Bool = true)", doc: "Look for games in the same network; see `found` in `net.link`." },
    GlobalDef { name: "net.kick", sig: "(seat: Int)", doc: "The host sends a player away. They can join again only with the host's consent." },
    GlobalDef { name: "net.send", sig: "(node: Node, method: Str, args: List = [])", doc: "Give an order: call a method marked [Order] on every computer in the same beat. Alone it runs at once." },
    GlobalDef { name: "net.link", sig: "() -> Map", doc: "State of the connection: state, text, code, seat, players, found. It differs between computers." },
    GlobalDef { name: "net.beat", sig: "() -> Int", doc: "Ticks in which the shared game went on: the same on every computer." },
    GlobalDef { name: "net.waiting", sig: "() -> Bool", doc: "In this tick the shared game stands still, because orders of the others are still on their way." },
    GlobalDef { name: "net.on", sig: "() -> Bool", doc: "Others can take part now: this computer hosts or has joined." },
    GlobalDef { name: "net.seat", sig: "() -> Int", doc: "Seat of this computer: 0 for the host and for whoever plays alone." },
];

pub(crate) fn call_global(w: &mut World, func: &str, a: &[Value]) -> Result<Value, String> {
    let name = |v: &Value| v.as_str().chars().filter(|c| !c.is_control()).take(32).collect::<String>().trim().to_string();
    Ok(match func {
        "net.host" => {
            let most = a[2].as_i64().clamp(2, SEATS as i64) as u8;
            w.net_requests.push(NetRequest::Host { name: name(&a[0]), internet: a[1].as_bool(), most });
            Value::Nil
        }
        "net.join" => {
            w.net_requests.push(NetRequest::Join { code: a[0].as_str().trim().into(), name: name(&a[1]) });
            Value::Nil
        }
        "net.leave" => {
            w.net_requests.push(NetRequest::Leave);
            Value::Nil
        }
        "net.search" => {
            w.net_requests.push(NetRequest::Search { on: a[0].as_bool() });
            Value::Nil
        }
        "net.kick" => {
            w.net_requests.push(NetRequest::Kick { seat: a[0].as_i64().clamp(0, 255) as u8 });
            Value::Nil
        }
        "net.send" => {
            fn has_node(v: &Value) -> bool {
                match v {
                    Value::Node(_) => true,
                    Value::List(l) => l.iter().any(has_node),
                    Value::Map(m) => m.values().any(has_node),
                    _ => false,
                }
            }
            if has_node(&a[2]) {
                return Err("net.send: a node has another number on each computer; send a number or name by which the game finds it".into());
            }
            let id = a[0].as_node();
            if !w.in_tree(id) {
                return Err("net.send: the node is not in the tree".into());
            }
            let o = Order { seat: w.input.link.seat, node: w.path_of(id), method: a[1].as_str().into(), packed: pack(a[2].as_list()), args: vec![] };
            if w.input.link.on() {
                w.net_requests.push(NetRequest::Order(o));
            } else {
                w.carry_out(&o);
            }
            Value::Nil
        }
        "net.link" => {
            let l = &w.input.link;
            let players: Vec<Value> = l.players.iter().map(|p| BTreeMap::from([
                ("seat".to_string(), Value::from(p.seat as i64)), ("name".into(), p.name.as_str().into()), ("here".into(), p.here.into()), ("ping".into(), (p.ping as i64).into()), ("behind".into(), (p.behind as i64).into()),
            ]).into()).collect();
            let found: Vec<Value> = l.found.iter().map(|f| BTreeMap::from([
                ("name".to_string(), Value::from(f.name.as_str())), ("host".into(), f.host.as_str().into()), ("code".into(), f.code.as_str().into()), ("players".into(), (f.players as i64).into()), ("fits".into(), f.fits.into()),
            ]).into()).collect();
            BTreeMap::from([
                ("state".to_string(), Value::from(if l.state.is_empty() { "alone" } else { &l.state })), ("text".into(), l.text.as_str().into()), ("code".into(), l.code.as_str().into()),
                ("seat".into(), (l.seat as i64).into()), ("players".into(), players.into()), ("found".into(), found.into()),
            ]).into()
        }
        "net.beat" => (w.beat() as i64).into(),
        "net.waiting" => w.waiting.into(),
        "net.on" => w.input.link.on().into(),
        "net.seat" => (w.input.link.seat as i64).into(),
        _ => unreachable!("declared in GLOBALS"),
    })
}

impl World {
    /// Ticks in which the shared game went on.
    pub fn beat(&self) -> u64 {
        self.input.beat
    }
    /// The shared game stands still: it is paused, or this computer waits for the others.
    pub fn still(&self) -> bool {
        self.paused || self.waiting
    }

    /// Run the method that an order names. Mistakes are logged, and are the same on every computer.
    pub(crate) fn carry_out(&mut self, o: &Order) {
        let Some(h) = self.host.clone() else { return };
        let to: Vec<NodeId> = if o.node.is_empty() {
            self.tree_order().iter().copied().filter(|n| self.get_node(*n).is_some_and(|x| x.script_attached && x.ready && !x.freeing)).collect()
        } else {
            self.find(self.root, &o.node).into_iter().collect()
        };
        match o.values() {
            Ok(args) => {
                for id in to {
                    if !self.alive(id) || o.node.is_empty() && !h.has_method(self, id, &o.method) {
                        continue;
                    }
                    if let Err(e) = h.order(self, id, o.seat, &o.method, &args) {
                        self.error("net", id, format!("order {} of player {}: {e}", o.method, o.seat));
                    }
                }
            }
            Err(e) => self.error("net", NodeId::NONE, e),
        }
    }

    pub(crate) fn carry_out_orders(&mut self) {
        for e in self.input.events.clone() {
            if let InputEvent::Order(o) = e {
                self.carry_out(&o);
            }
        }
    }

    /// Nodes that belong to one computer: the interface, cameras, sound, and what is in the group `local`.
    fn is_local(&self, id: NodeId) -> bool {
        const TYPES: [u16; 6] = [UILayer::ID, Camera2D::ID, Camera3D::ID, AudioStreamPlayer::ID, AudioStreamPlayer2D::ID, AudioStreamPlayer3D::ID];
        TYPES.iter().any(|t| self.node(id).is(*t)) || self.in_group(id, LOCAL)
    }

    /// Every node that players share, parents first.
    pub fn shared_nodes(&self) -> Vec<NodeId> {
        let (mut out, mut todo) = (vec![], vec![self.root]);
        while let Some(id) = todo.pop() {
            if !self.is_local(id) {
                out.push(id);
                if !self.in_group(id, LOCAL_CHILDREN) {
                    todo.extend(self.node(id).children.iter().rev().copied());
                }
            }
        }
        out
    }

    /// Fingerprints of the parts of the shared game. Computers that play together have the same ones after the
    /// same beat; a name that differs tells where they parted.
    pub fn shared_parts(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        out.insert("random numbers".to_string(), self.rng);
        out.insert("time".to_string(), self.time.to_bits() ^ self.time_scale.to_bits().rotate_left(17) ^ self.paused as u64);
        for m in self.modules.iter().flatten().filter(|m| m.shared()) {
            out.insert(m.name().to_string(), fingerprint(&m.compared()));
        }
        let mut b = vec![];
        for id in self.shared_nodes() {
            let n = self.node(id);
            b.clear();
            for (i, p) in n.node_type().props.iter().enumerate() {
                if n.props[i] != n.node_type().defaults[i] && p.ty != crate::Ty::Node {
                    b.extend((i as u32).to_le_bytes());
                    n.props[i].encode(&mut b);
                }
            }
            out.insert(self.path_of(id), fingerprint(&b));
        }
        if let Some(h) = &self.host {
            out.extend(h.shared_parts(self));
        }
        out
    }

    /// Go on with the state of the host. What belongs to this computer stays: its devices, options and saved
    /// games, and the script fields marked `[Local]`.
    pub fn load_shared(&mut self, data: &[u8]) -> Result<(), String> {
        let (input, user, detail) = (self.input.clone(), self.user.clone(), self.detail);
        self.foreign = true;
        let done = self.load_snapshot(data);
        self.foreign = false;
        let beat = std::mem::replace(&mut self.input, input).beat;
        self.input.beat = beat;
        (self.user, self.detail) = (user, detail);
        done?;
        self.call_loaded();
        Ok(())
    }

    /// Tell scripts that the shared game was replaced, so that they look up again what their local fields mean.
    fn call_loaded(&mut self) {
        const NAME: &str = "_SharedLoaded";
        let Some(h) = self.host.clone() else { return };
        for id in self.tree_order().iter().copied().collect::<Vec<_>>() {
            if self.get_node(id).is_some_and(|n| n.script_attached && n.ready) && h.has_method(self, id, NAME) {
                if let Err(e) = h.call(self, id, NAME, &[]) {
                    self.error("script", id, e);
                }
            }
        }
        self.flush_deferred();
    }
}

