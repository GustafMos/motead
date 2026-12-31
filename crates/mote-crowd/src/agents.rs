//! The units themselves and their tick: where to go, how to get past each other, what stops them.
//!
//! Every unit reads only the state at the start of the tick, so the order of units has no effect.

use std::collections::BTreeMap;
use crate::field::Fields;
use crate::grid::{breakable, on_level, passes, way, Cell, Grid};
use mote_core::glam::{DVec2, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Slot and generation in one number, so a dead unit's id is never taken for a new one.
pub type Id = i64;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Goal {
    Stay,
    Go,
    /// Follow another unit until its edge is this near.
    Chase(Id, f32),
}

/// Bits of `crowd.states`.
pub mod state {
    pub const MOVING: i64 = 1;
    /// The last order has been carried out.
    pub const ARRIVED: i64 = 2;
    /// There is no way to the goal.
    pub const NO_WAY: i64 = 4;
    /// A wall or fence that can be broken is in the way.
    pub const AT_WALL: i64 = 8;
    /// In the air or sliding, after `crowd.throw`.
    pub const THROWN: i64 = 16;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Agent {
    pub id: Id,
    /// 64-bit, so that walking is as exact 30 km from the middle of the world as in it. In the grid, where storeys of
    /// houses lie side by side: [`Agent::spot`] is the place in the world.
    pub at: DVec2,
    pub height: f32,
    pub height_before: f32,
    pub before: DVec2,
    pub yaw: f32,
    pub yaw_before: f32,
    pub velocity: Vec2,
    pub radius: f32,
    pub speed: f32,
    pub team: u8,
    pub breaks: bool,
    /// Gates open for this unit.
    pub opens: bool,
    /// Lies on the ground: nobody walks around it and it never moves.
    pub ghost: bool,
    pub goal: Goal,
    pub target: DVec2,
    /// Cell that the shared path leads to.
    pub anchor: Cell,
    pub way: DVec2,
    pub near: f32,
    pub state: i64,
    pub wall: Cell,
    /// Ticks without getting nearer.
    pub stuck: u16,
    pub nearest: f32,
    /// Walked distance, for the legs.
    pub phase: f32,
    pub look: i64,
    pub color: Vec4,
    pub pose: f32,
    /// Tick when the pose was set; 0 for one the unit came with.
    pub pose_at: u64,
    pub added: u64,
    pub seed: f32,
    pub scale: f32,
}

/// Somebody thrown through the air. They obey nothing until they have come to rest.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flight {
    pub id: Id,
    /// Along the ground.
    pub velocity: Vec2,
    pub rise: f32,
    /// Above the ground, now and a tick ago.
    pub up: f32,
    pub up_before: f32,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Agents {
    pub slots: Vec<Option<Agent>>,
    generations: Vec<u32>,
    free: Vec<u32>,
    pub tick: u64,
    /// Saved apart, so that what was saved without them still loads.
    #[serde(skip)]
    pub flights: Vec<Flight>,
    /// Metres that a unit keeps free around its body while it stands, see `crowd.set_room`. Not saved: a game says it
    /// again as long as it holds.
    #[serde(skip)]
    pub room: BTreeMap<Id, f32>,
    /// What faces show, see `crowd.feel`. Not saved either.
    #[serde(skip)]
    pub feelings: BTreeMap<Id, mote_core::draw::Feeling>,
    /// By unit and hand, 0 the left one. Saved apart like the flights.
    #[serde(skip)]
    pub touches: BTreeMap<(Id, u8), Touch>,
    /// Whom or what units look at. Not saved: a game says it again as it goes on.
    #[serde(skip)]
    pub watches: BTreeMap<Id, mote_core::draw::Watch>,
    /// Who looks somewhere in this tick while they walk, see `crowd.face`. The step empties it.
    #[serde(skip)]
    pub faces: BTreeMap<Id, Vec2>,
}

/// What a hand of a unit lies on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    pub on: On,
    pub fingers: Vec3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum On {
    Unit(Id, String),
    /// A point of the world now and a tick ago, and the way out of the surface.
    Point { at: Vec3, before: Vec3, out: Vec3 },
}

/// Ids fit into 31 bits, because scripts hold them as `int`.
const SLOT_BITS: u32 = 17;
const GENERATIONS: u32 = 1 << 14;

fn slot(id: Id) -> usize {
    (id & ((1 << SLOT_BITS) - 1)) as usize
}

impl Agent {
    pub fn new(at: DVec2, team: u8, speed: f32) -> Agent {
        Agent {
            id: 0, at, height: 0.0, height_before: 0.0, before: at, yaw: 0.0, yaw_before: 0.0, velocity: Vec2::ZERO, radius: 0.3, speed, team,
            breaks: false, opens: false, ghost: false, goal: Goal::Stay, target: at, anchor: Cell::at(at), way: DVec2::NAN, near: 0.25, state: 0, wall: Cell::default(), stuck: 0, nearest: f32::MAX,
            phase: 0.0, look: 1, color: Vec4::ONE, pose: 0.0, pose_at: 0, added: 0, seed: 0.0, scale: 1.0,
        }
    }
    /// Where the unit is in the world, whatever level it is on.
    pub fn spot(&self) -> DVec2 {
        on_level(self.at, 0)
    }
    /// Walk to a place by the path that everyone with this anchor shares.
    pub fn go(&mut self, target: DVec2, anchor: Cell, near: f32) {
        (self.goal, self.target, self.anchor, self.near) = (Goal::Go, target, anchor, near.max(0.05));
        (self.way, self.stuck, self.nearest, self.state) = (DVec2::NAN, 0, f32::MAX, state::MOVING);
    }
    pub fn set_pose(&mut self, pose: f32, again: bool, tick: u64) {
        if pose != self.pose || again {
            // Someone who lies there from the start does not fall first.
            self.pose_at = if tick == self.added { 0 } else { tick };
            self.pose = pose;
        }
    }
    /// Go on on another level, at the same spot of the world.
    fn climb(&mut self, to: i32) {
        if Cell::at(self.at).level() != to {
            (self.at, self.before) = (on_level(self.at, to), on_level(self.before, to));
            (self.way, self.nearest, self.stuck) = (DVec2::NAN, f32::MAX, 0);
        }
    }
    fn way(&self) -> u8 {
        self.breaks as u8 * way::BREAKS | self.opens as u8 * way::OPENS
    }
}

impl Agents {
    pub fn add(&mut self, mut a: Agent) -> Id {
        let s = self.free.pop().unwrap_or_else(|| {
            self.slots.push(None);
            self.generations.push(0);
            self.slots.len() as u32 - 1
        });
        let g = &mut self.generations[s as usize];
        *g = *g % (GENERATIONS - 1) + 1;
        a.added = self.tick;
        a.id = (self.generations[s as usize] as i64) << SLOT_BITS | s as i64;
        let id = a.id;
        self.slots[s as usize] = Some(a);
        id
    }
    pub fn remove(&mut self, id: Id) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        self.slots[slot(id)] = None;
        self.room.remove(&id);
        self.feelings.remove(&id);
        self.watches.retain(|k, t| *k != id && *t != mote_core::draw::Watch::Unit(id));
        self.touches.retain(|k, t| k.0 != id && !matches!(&t.on, On::Unit(o, _) if *o == id));
        self.free.push(slot(id) as u32);
        true
    }
    pub fn get(&self, id: Id) -> Option<&Agent> {
        self.slots.get(slot(id))?.as_ref().filter(|a| a.id == id)
    }
    pub fn get_mut(&mut self, id: Id) -> Option<&mut Agent> {
        self.slots.get_mut(slot(id))?.as_mut().filter(|a| a.id == id)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Agent> {
        self.slots.iter().flatten()
    }
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Units sorted into squares. Two sizes are kept: small for bodies, large for sight.
#[derive(Default)]
pub struct Hash {
    size: f32,
    mask: u32,
    starts: Vec<u32>,
    /// Slot, position, radius (negative for ghosts) and team, together for the cache.
    items: Vec<(u32, DVec2, f32, u8)>,
}

impl Hash {
    fn key(&self, x: i32, z: i32) -> usize {
        ((x as u32).wrapping_mul(0x9e37_79b1) ^ (z as u32).wrapping_mul(0x85eb_ca77)).wrapping_mul(0xc2b2_ae3d).rotate_right(15) as usize & self.mask as usize
    }
    fn square(&self, p: DVec2) -> (i32, i32) {
        ((p.x / self.size as f64).floor() as i32, (p.y / self.size as f64).floor() as i32)
    }
    /// `through`: all levels of a house together, for what goes by the distance in the world.
    pub fn build(&mut self, agents: &Agents, size: f32, through: bool) {
        let place = |a: &Agent| if through { a.spot() } else { a.at };
        self.size = size;
        self.mask = (agents.len().max(16) * 2).next_power_of_two() as u32 - 1;
        self.starts.clear();
        self.starts.resize(self.mask as usize + 2, 0);
        for a in agents.iter() {
            let (x, z) = self.square(place(a));
            let k = self.key(x, z);
            self.starts[k + 1] += 1;
        }
        for i in 1..self.starts.len() {
            self.starts[i] += self.starts[i - 1];
        }
        let mut next = self.starts.clone();
        self.items.clear();
        self.items.resize(agents.len(), Default::default());
        for (s, a) in agents.slots.iter().enumerate() {
            let Some(a) = a else { continue };
            let (x, z) = self.square(place(a));
            let k = self.key(x, z);
            self.items[next[k] as usize] = (s as u32, place(a), if a.ghost { -1.0 } else { a.radius }, a.team);
            next[k] += 1;
        }
    }
    /// Units whose middle is within `r`: slot, offset from `p`, squared distance, radius, team.
    pub fn around(&self, p: DVec2, r: f32, mut f: impl FnMut(u32, Vec2, f32, f32, u8)) {
        if self.items.is_empty() {
            return;
        }
        let (a, b) = (self.square(p - r as f64), self.square(p + r as f64));
        if (b.0 - a.0 + 1) as i64 * (b.1 - a.1 + 1) as i64 > self.items.len() as i64 {
            for (s, at, radius, team) in &self.items {
                let d = (*at - p).as_vec2();
                if d.length_squared() <= r * r {
                    f(*s, d, d.length_squared(), *radius, *team);
                }
            }
            return;
        }
        for z in a.1..=b.1 {
            for x in a.0..=b.0 {
                let k = self.key(x, z);
                for (s, at, radius, team) in &self.items[self.starts[k] as usize..self.starts[k + 1] as usize] {
                    let d = (*at - p).as_vec2();
                    // Different squares can share a key.
                    if d.length_squared() <= r * r && self.square(*at) == (x, z) {
                        f(*s, d, d.length_squared(), *radius, *team);
                    }
                }
            }
        }
    }
}

/// Largest radius a unit may have; decides how far bodies look for each other.
pub const MAX_RADIUS: f32 = 1.0;
const TURN: f32 = 9.0;

struct Moved {
    at: DVec2,
    velocity: Vec2,
}

/// Move those who fly. Walls stop them, and they slide on for a little where they land.
fn fly(agents: &mut Agents, grid: &Grid, dt: f32) {
    const PULL: f32 = 9.8;
    const GRIP: f32 = 11.0;
    let mut flights = std::mem::take(&mut agents.flights);
    flights.retain_mut(|f| {
        let Some(a) = agents.get_mut(f.id) else { return false };
        (a.before, a.height_before, a.yaw_before, f.up_before) = (a.at, a.height, a.yaw, f.up);
        let (at, _, to) = keep_out(grid, a.at, a.at + (f.velocity * dt).as_dvec2(), a.radius, a.opens as u8 * way::OPENS, |_| true);
        a.climb(to);
        let went = (at - a.at).as_vec2() / dt;
        if went.length_squared() < f.velocity.length_squared() * 0.5 {
            f.velocity = went * 0.3;
        }
        a.at = at;
        if let Some(h) = grid.height(at) {
            a.height = h;
        }
        f.rise -= PULL * dt;
        f.up += f.rise * dt;
        if f.up <= 0.0 {
            (f.up, f.rise) = (0.0, 0.0);
            f.velocity = f.velocity.clamp_length_max((f.velocity.length() - GRIP * dt).max(0.0));
        }
        let lies = f.up <= 0.0 && f.up_before <= 0.0 && f.velocity.length() < 0.05;
        a.state = if lies { a.state & !state::THROWN } else { a.state | state::THROWN };
        !lies
    });
    agents.flights = flights;
}

pub fn tick(agents: &mut Agents, grid: &Grid, fields: &mut Fields, near: &mut Hash, dt: f32) {
    agents.tick += 1;
    let now = agents.tick;
    for t in agents.touches.values_mut() {
        if let On::Point { at, before, .. } = &mut t.on {
            *before = *at;
        }
    }
    fly(agents, grid, dt);

    // Orders into a wanted velocity.
    let mut wants = vec![Vec2::ZERO; agents.slots.len()];
    for s in 0..agents.slots.len() {
        let Some(a) = &agents.slots[s] else { continue };
        if a.state & state::THROWN != 0 {
            continue;
        }
        let mut target = a.target;
        let mut stop = a.near;
        if let Goal::Chase(id, reach) = a.goal {
            match agents.get(id) {
                Some(t) => {
                    target = t.at;
                    stop = reach + t.radius + a.radius;
                }
                None => {
                    let a = agents.slots[s].as_mut().unwrap();
                    a.goal = Goal::Stay;
                    a.state = state::ARRIVED;
                    continue;
                }
            }
        }
        let a = agents.slots[s].as_mut().unwrap();
        a.before = a.at;
        a.height_before = a.height;
        a.yaw_before = a.yaw;
        if a.goal == Goal::Stay || a.ghost {
            a.state &= !(state::MOVING | state::AT_WALL);
            continue;
        }
        let to = (target - a.at).as_vec2();
        let dist = to.length();
        let chasing = matches!(a.goal, Goal::Chase(..));
        a.target = target;
        // Look for the way a few times a second, not all units in the same tick.
        let think = (now + s as u64).is_multiple_of(8) || a.way.is_nan() || a.way.distance_squared(a.at) < 0.09;
        if think {
            if chasing {
                // Hunters of one target share a path to its surroundings.
                let c = Cell::at(target);
                a.anchor = grid.open(Cell::new(c.x.div_euclid(3) * 3 + 1, c.z.div_euclid(3) * 3 + 1)).unwrap_or(c);
            }
            a.state &= !state::NO_WAY;
            a.way = if dist < 24.0 && grid.clear(a.at, target, a.radius * 0.9, a.way() & way::OPENS) {
                target
            } else {
                let near_anchor = a.anchor.center().distance(a.at) < 1.5;
                match (!near_anchor).then(|| fields.step(grid, a.at, a.anchor, a.way(), a.radius * 0.9)) {
                    Some(Some(p)) => p,
                    Some(None) => {
                        a.state |= state::NO_WAY;
                        a.at
                    }
                    None => target,
                }
            };
        }
        let arrived = dist <= stop && (!chasing || grid.line(a.at, target, |k| !passes(k, a.opens as u8 * way::OPENS)));
        // In a crowd around the goal, the ones behind stop where they get no nearer.
        if dist < a.nearest - 0.15 || a.state & state::AT_WALL != 0 {
            a.nearest = dist;
            a.stuck = 0;
        } else if dist < 8.0 && a.stuck > 20 && a.velocity.length() > a.speed * 0.3 && !grid.line(a.at, target, |k| !passes(k, a.way() & way::OPENS)) {
            // On the way around a wall, which leads farther off before it gets nearer.
            a.nearest = dist;
            a.stuck = 0;
        } else {
            a.stuck = a.stuck.saturating_add(1);
        }
        let gives_up = !chasing && (dist < 5.0 && a.stuck > 60 || a.state & state::NO_WAY != 0 && a.stuck > 120);
        if arrived || gives_up {
            a.state = a.state & !(state::MOVING | state::AT_WALL) | state::ARRIVED;
            if !chasing {
                a.goal = Goal::Stay;
            }
            if chasing {
                turn(a, to, dt);
            }
            continue;
        }
        a.state = a.state & !state::ARRIVED | state::MOVING;
        let dir = (a.way - a.at).as_vec2().normalize_or_zero();
        // Slow down at the end instead of circling around it.
        let v = if chasing { a.speed } else { a.speed.min((dist - stop).max(0.0) * 4.0 + 0.3) };
        wants[s] = dir * v;
    }

    // Get past each other.
    near.build(agents, 1.5, false);
    let mut moved: Vec<Option<Moved>> = Vec::with_capacity(agents.slots.len());
    for (s, a) in agents.slots.iter().enumerate() {
        let Some(a) = a else {
            moved.push(None);
            continue;
        };
        if a.ghost || a.state & state::THROWN != 0 {
            moved.push(None);
            continue;
        }
        let want = wants[s];
        let resting = want == Vec2::ZERO;
        let mut push = Vec2::ZERO;
        let mut aside = Vec2::ZERO;
        // Standing with room around them, for arms and legs that reach beyond the body.
        let room = if resting && !agents.room.is_empty() { agents.room.get(&a.id).copied().unwrap_or(0.0) } else { 0.0 };
        let mut give = Vec2::ZERO;
        near.around(a.at, a.radius + MAX_RADIUS + 0.4, |o, d, d2, r, team| {
            if o as usize == s || r < 0.0 {
                return;
            }
            let dist = d2.sqrt();
            let gap = dist - a.radius - r;
            // Units on the same spot part by their number.
            let n = if dist > 1e-3 { d / dist } else { let (sin, cos) = libm::sincosf(s as f32 * 2.4); Vec2::new(cos, sin) * if (o as usize) < s { 1.0 } else { -1.0 } };
            if gap < room && team == a.team && wants[o as usize] == Vec2::ZERO {
                give += n * (gap - room);
            }
            if gap < 0.0 {
                // Those who stand give way less than those who walk.
                push += n * gap * if resting && wants[o as usize] != Vec2::ZERO { 0.35 } else { 0.5 };
            }
            if !resting && gap < 0.4 {
                let ahead = n.dot(want);
                if ahead > 0.0 {
                    // Pass on the side the other is not on; exactly in front, keep right.
                    let side = want.perp().normalize_or_zero();
                    let where_ = side.dot(n);
                    aside -= side * if where_ > -0.05 { 1.0 } else { -1.0 } * ahead * (0.4 - gap.max(0.0)) / 0.4 * 0.7;
                }
            }
        });
        if room > 0.0 {
            give += off_walls(grid, a.at, a.radius + room, a.way());
            push += (give * 0.1).clamp_length_max(0.01);
        }
        let mut v = want + aside.clamp_length_max(want.length() * 0.8);
        v = a.velocity + (v - a.velocity) * (10.0 * dt).min(1.0);
        v = v.clamp_length_max(a.speed.max(0.1));
        if resting && v.length_squared() < 0.01 {
            v = Vec2::ZERO;
        }
        moved.push(Some(Moved { at: a.at + (v * dt + push.clamp_length_max(0.12)).as_dvec2(), velocity: v }));
    }

    // Stay out of closed ground.
    for (s, m) in moved.into_iter().enumerate() {
        let (Some(m), Some(a)) = (m, agents.slots[s].as_mut()) else { continue };
        let (at, wall, to) = keep_out(grid, a.at, m.at, a.radius, a.opens as u8 * way::OPENS, |n| wants[s] != Vec2::ZERO && Cell::at(a.way) == n);
        a.climb(to);
        let step = (at - a.at).as_vec2();
        a.state &= !state::AT_WALL;
        if let Some(w) = wall {
            // Only when that is where the unit wants to go.
            if wants[s].dot((w.center() - at).as_vec2()) > 0.0 {
                a.wall = w;
                a.state |= state::AT_WALL;
            }
        }
        a.velocity = m.velocity.lerp(step / dt, 0.3);
        a.phase += (wants[s].normalize_or_zero().dot(step)).max(0.0);
        // Keeps the number small in long games; legs repeat far more often.
        if a.phase > 4096.0 {
            a.phase -= 4096.0;
        }
        a.at = at;
        if let Some(h) = grid.height(at) {
            a.height = h;
        }
        if wants[s] != Vec2::ZERO {
            turn(a, if let Some(to) = agents.faces.get(&a.id) { *to } else if a.velocity.length_squared() > 0.04 { a.velocity } else { wants[s] }, dt);
        }
    }
    agents.faces.clear();
}

/// Turn towards a direction. Yaw 0 looks along -z, as nodes do.
pub fn turn(a: &mut Agent, to: Vec2, dt: f32) {
    use std::f32::consts::{PI, TAU};
    if to.length_squared() < 1e-6 {
        return;
    }
    let want = libm::atan2f(-to.x, -to.y);
    let d = (want - a.yaw + PI).rem_euclid(TAU) - PI;
    a.yaw = (a.yaw + d * (TURN * dt).min(1.0) + PI).rem_euclid(TAU) - PI;
}

/// Which way, and how far, a point would have to go to be `clear` metres from every cell that cannot be walked on.
fn off_walls(grid: &Grid, at: DVec2, clear: f32, way: u8) -> Vec2 {
    let c = Cell::at(at);
    let clear = clear.min(0.99) as f64;
    let (mut low, mut high) = (DVec2::ZERO, DVec2::ZERO);
    let closed = |n: Cell| !passes(grid.get(n), way);
    for z in -1..=1 {
        for x in -1..=1 {
            let n = Cell::new(c.x + x, c.z + z);
            // A cell across the corner counts only where it is a corner: along a straight wall the ones beside it do.
            if x == 0 && z == 0 || !closed(n) || x != 0 && z != 0 && (closed(Cell::new(c.x + x, c.z)) || closed(Cell::new(c.x, c.z + z))) {
                continue;
            }
            let corner = DVec2::new(n.x as f64, n.z as f64);
            let d = at - at.clamp(corner, corner + 1.0);
            let l = d.length();
            if l < clear && l > 1e-4 {
                // Walls on both sides even each other out.
                let v = d / l * (clear - l);
                (low, high) = (low.min(v), high.max(v));
            }
        }
    }
    (low + high).as_vec2()
}

/// Push a circle out of cells that cannot be walked on. Also gives the breakable one it touched, and the level it is on then.
/// `goes`: it means to step onto the cell beside it where another level begins; others stop there.
fn keep_out(grid: &Grid, from: DVec2, to: DVec2, radius: f32, way: u8, goes: impl Fn(Cell) -> bool) -> (DVec2, Option<Cell>, i32) {
    let free = |k| passes(k, way);
    let mut p = to;
    let mut wall = None;
    // From the last cell of one level to the first of the next. Otherwise no tunnelling: a middle may not enter a closed cell
    // from an open one.
    let (start, end) = (Cell::at(from), Cell::at(p));
    if start != end && grid.leads(start, end) && goes(end) {
        p = on_level(p, grid.linked(start).map_or(0, |b| b.level()));
    } else if !free(grid.get(Cell::at(p))) && free(grid.get(Cell::at(from))) {
        let hit = Cell::at(p);
        if breakable(grid.get(hit)) {
            wall = Some(hit);
        }
        let (x, z) = (DVec2::new(p.x, from.y), DVec2::new(from.x, p.y));
        p = if free(grid.get(Cell::at(x))) { x } else if free(grid.get(Cell::at(z))) { z } else { from };
    }
    let c = Cell::at(p);
    let next = grid.linked(c).map(|b| b.on_level(c.level()));
    let r = radius.min(0.49) as f64;
    for z in -1..=1 {
        for x in -1..=1 {
            let n = Cell::new(c.x + x, c.z + z);
            let k = grid.get(n);
            if free(k) || x == 0 && z == 0 || next == Some(n) {
                continue;
            }
            let corner = DVec2::new(n.x as f64, n.z as f64);
            let d = p - p.clamp(corner, corner + 1.0);
            let l = d.length();
            if l < r {
                if breakable(k) {
                    wall = Some(n);
                }
                if l > 1e-4 {
                    // Whoever has just come off the stairs is still close to where they were let through: aside, but not at a leap.
                    let most = if grid.is_mouth(n) { 0.03 } else { 1.0 };
                    p += d / l * (r - l).min(most);
                }
            }
        }
    }
    (p, wall, c.level())
}
