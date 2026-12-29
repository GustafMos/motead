//! Everyone who exists, however far away. Each person has one record for ever and is in exactly one of
//! three states: at rest (nothing runs), on the way in a group (the group moves as one), or near the
//! people that matter, as a unit of the crowd. Changing between them only changes how somebody is moved.

use crate::ground::{Land, CHUNK};
use crate::noise::{hash, Rng};
use crate::town::front;
use mote_core::glam::{DVec2, Vec2, Vec4};
use mote_crowd::{Agent, Cell, Crowd, Goal};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub type Person = u32;
pub type GroupId = u32;

/// How people of a kind look and walk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kind {
    pub team: u8,
    pub speed: f32,
    pub look: i64,
    /// Each person has one of these besides, such as their clothes.
    pub looks: Vec<i64>,
    pub pose: f32,
    pub colors: Vec<Vec4>,
    /// Lies on the ground and is never given to the crowd's pathfinding.
    pub ghost: bool,
    /// Rests are left now and then, this often in an hour of game time.
    pub wanders: f32,
    /// Between these, against the size of the model.
    pub size: (f32, f32),
    /// How gladly they take roads when they set out by themselves, 0 to 1: each person has one of these.
    /// Empty: all take them.
    pub roads: Vec<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group {
    pub members: Vec<Person>,
    /// Where everyone was when they set out, from the first point.
    from: Vec<Vec2>,
    /// The way, starting where they set out.
    pub way: Vec<DVec2>,
    /// Metres walked along it.
    pub walked: f64,
    /// Metres walked since `from` was taken.
    fresh: f32,
    pub speed: f32,
    pub kind: u8,
    /// Its members are units of the crowd now, on their way to this point.
    pub near: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// Became units of the crowd, and where they were going.
    Woke(Vec<Person>, Option<DVec2>),
    /// Went out of detail.
    Slept(Vec<Person>),
    Arrived(GroupId, Vec<Person>),
    /// A group that nobody watches came upon someone of another team.
    Met(GroupId, Vec<Person>),
}

#[derive(Default)]
pub struct Folk {
    pub kinds: Vec<Kind>,
    /// Millimetres. Of those at rest; the others are where their unit or group is.
    x: Vec<i32>,
    z: Vec<i32>,
    pub kind: Vec<u8>,
    /// Unit of the crowd, or 0.
    unit: Vec<i32>,
    group: Vec<GroupId>,
    pub groups: BTreeMap<GroupId, Group>,
    next: GroupId,
    /// Of the last tick.
    pub events: Vec<Event>,
    /// People around whom everything runs in full detail, by unit.
    pub around: Vec<i64>,
    /// How far around them.
    pub reach: f32,
    clock: u64,
    /// People by the chunk they rest in. Follows from the rest.
    rest: HashMap<(i32, i32), Vec<Person>>,
    by_unit: HashMap<i64, Person>,
    /// Where the watched units were at the last tick, for drawing only.
    spots: Vec<DVec2>,
}

/// How somebody looks, the same near and far.
pub struct Look {
    /// Which nodes draw them.
    pub bits: i64,
    pub color: Vec4,
    pub seed: f32,
    /// Where they look while they rest.
    pub yaw: f32,
    pub scale: f32,
}
/// Turn that looks along a direction.
fn along(d: DVec2) -> f32 {
    libm::atan2(-d.x, -d.y) as f32
}

fn chunk(p: DVec2) -> (i32, i32) {
    ((p.x / CHUNK as f64).floor() as i32, (p.y / CHUNK as f64).floor() as i32)
}
/// Larger groups stay apart, so that one always fits into the ground around somebody.
const MOST: usize = 300;
/// Metres from a point to the nearest edge of a chunk.
pub fn to_chunk(p: DVec2, c: (i32, i32)) -> f64 {
    let half = CHUNK as f64 / 2.0;
    let middle = DVec2::new(c.0 as f64, c.1 as f64) * CHUNK as f64 + half;
    ((p - middle).abs() - half).max(DVec2::ZERO).length()
}
fn nearest(p: DVec2, to: &[DVec2]) -> f64 {
    to.iter().map(|q| q.distance_squared(p)).fold(f64::MAX, f64::min).sqrt()
}
/// Place of the n-th person in a crowd that stands around a point.
fn spiral(i: usize) -> DVec2 {
    let (s, c) = libm::sincos(i as f64 * 2.399_963);
    DVec2::new(c, s) * (i as f64).sqrt() * 0.95
}
/// Place of the n-th person of a column: metres behind the first, and to the side.
fn column(i: usize, all: usize) -> (f64, f64) {
    let wide = if all > 60 { 7 } else if all > 12 { 4 } else { 2 };
    ((i / wide) as f64 * 1.5, ((i % wide) as f64 - (wide - 1) as f64 / 2.0) * 1.2)
}

impl Group {
    pub fn length(&self) -> f64 {
        self.way.windows(2).map(|w| w[0].distance(w[1])).sum()
    }
    /// Point of the way and its direction, some metres from the start.
    fn point(&self, mut at: f64) -> (DVec2, DVec2) {
        for w in self.way.windows(2) {
            let d = w[0].distance(w[1]);
            if at <= d {
                let dir = (w[1] - w[0]).normalize_or(DVec2::X);
                return (w[0] + dir * at.max(0.0), dir);
            }
            at -= d;
        }
        let n = self.way.len();
        let dir = if n > 1 { (self.way[n - 1] - self.way[n - 2]).normalize_or(DVec2::X) } else { DVec2::X };
        (self.way[n - 1], dir)
    }
    pub fn place(&self) -> DVec2 {
        self.point(self.walked).0
    }
    /// Where a member is while nobody looks: in the column, after falling in during the first metres.
    fn member(&self, i: usize) -> DVec2 {
        let (back, side) = column(i, self.members.len());
        let (p, dir) = self.point(self.walked - back);
        let ordered = p + dir.perp() * side;
        let left = 1.0 - (self.fresh as f64 / 45.0).min(1.0);
        if left <= 0.0 {
            return ordered;
        }
        ordered.lerp(self.point(self.walked).0 + self.from[i].as_dvec2(), left)
    }
    /// Leave out what lies behind, so that long journeys stay small.
    fn trim(&mut self) {
        while self.way.len() > 2 && self.walked > self.way[0].distance(self.way[1]) + 60.0 {
            self.walked -= self.way[0].distance(self.way[1]);
            self.way.remove(0);
            if let Some(n) = &mut self.near {
                *n = n.saturating_sub(1).max(1);
            }
        }
    }
}

impl Folk {
    pub fn len(&self) -> usize {
        self.kind.len()
    }
    pub fn is_empty(&self) -> bool {
        self.kind.is_empty()
    }
    pub fn counts(&self) -> Vec<i64> {
        let mut n = vec![0; self.kinds.len()];
        self.kind.iter().for_each(|k| n[*k as usize] += 1);
        n
    }
    pub fn exists(&self, p: Person) -> bool {
        (p as usize) < self.len()
    }

    pub fn add(&mut self, at: DVec2, kind: u8) -> Person {
        let p = self.len() as Person;
        self.x.push(0);
        self.z.push(0);
        self.kind.push(kind);
        self.unit.push(0);
        self.group.push(0);
        self.lie(p, at);
        p
    }
    /// Put somebody to rest at a place.
    fn lie(&mut self, p: Person, at: DVec2) {
        (self.x[p as usize], self.z[p as usize]) = ((at.x * 1000.0).round() as i32, (at.y * 1000.0).round() as i32);
        self.rest.entry(chunk(self.lies(p))).or_default().push(p);
    }
    fn lies(&self, p: Person) -> DVec2 {
        DVec2::new(self.x[p as usize] as f64, self.z[p as usize] as f64) / 1000.0
    }
    fn rise(&mut self, p: Person) {
        let c = chunk(self.lies(p));
        if let Some(v) = self.rest.get_mut(&c) {
            v.retain(|o| *o != p);
        }
    }
    pub fn unit_of(&self, p: Person) -> i64 {
        self.unit[p as usize] as i64
    }
    pub fn person_of(&self, unit: i64) -> Option<Person> {
        self.by_unit.get(&unit).copied()
    }
    pub fn group_of(&self, p: Person) -> GroupId {
        self.group[p as usize]
    }
    pub fn place(&self, crowd: &Crowd, p: Person) -> DVec2 {
        if let Some(a) = crowd.agents.get(self.unit_of(p)) {
            return a.spot();
        }
        match self.groups.get(&self.group_of(p)) {
            Some(g) => g.member(g.members.iter().position(|m| *m == p).unwrap_or(0)),
            None => self.lies(p),
        }
    }
    /// Units and groups are saved as short lists, because most people have neither.
    pub fn save(&self) -> Vec<u8> {
        let units: Vec<(Person, i32)> = (0..self.len() as Person).filter(|p| self.unit[*p as usize] != 0).map(|p| (p, self.unit[p as usize])).collect();
        bincode::serialize(&(&self.kinds, &self.x, &self.z, &self.kind, units, &self.groups, self.next, &self.events, &self.around, self.reach, self.clock)).expect("plain data")
    }
    pub fn load(data: &[u8]) -> Option<Folk> {
        let mut f = Folk::default();
        let units: Vec<(Person, i32)>;
        (f.kinds, f.x, f.z, f.kind, units, f.groups, f.next, f.events, f.around, f.reach, f.clock) = bincode::deserialize(data).ok()?;
        let n = f.kind.len();
        (f.unit, f.group) = (vec![0; n], vec![0; n]);
        for (p, u) in units {
            *f.unit.get_mut(p as usize)? = u;
        }
        for (id, g) in &f.groups {
            for p in &g.members {
                *f.group.get_mut(*p as usize)? = *id;
            }
        }
        if f.x.len() != n || f.z.len() != n || f.kind.iter().any(|k| *k as usize >= f.kinds.len()) {
            return None;
        }
        f.index();
        Some(f)
    }
    fn index(&mut self) {
        for p in 0..self.len() as Person {
            if self.unit[p as usize] != 0 {
                self.by_unit.insert(self.unit_of(p), p);
            } else if self.group[p as usize] == 0 {
                self.rest.entry(chunk(self.lies(p))).or_default().push(p);
            }
        }
    }

    // ------------------------------------------------------------ changes of detail

    pub fn look(&self, p: Person) -> Look {
        let k = &self.kinds[self.kind[p as usize] as usize];
        let colors = &k.colors;
        let h = hash(77, p as i64, 0);
        let tone = 0.8 + (h >> 8 & 255) as f32 / 640.0;
        let color = colors.get((h % colors.len().max(1) as u64) as usize).copied().unwrap_or(Vec4::ONE);
        let own = k.looks.get(((h >> 12) % k.looks.len().max(1) as u64) as usize).copied().unwrap_or(0);
        Look { bits: k.look | own, color: (color.truncate() * tone).extend(color.w), seed: (h >> 20 & 0xffff) as f32 / 65536.0, yaw: (h >> 40 & 0xffff) as f32 / 65536.0 * std::f32::consts::TAU - std::f32::consts::PI, scale: k.size.0 + (k.size.1 - k.size.0) * (h >> 56) as f32 / 255.0 }
    }

    /// Those near the watched units who are not in full detail: who, where, their turn, their speed
    /// and the metres walked. They are drawn as they will look when they come nearer.
    pub fn far(&self, range: f64, mut show: impl FnMut(Person, DVec2, f32, f32, f32)) {
        let near = |p: DVec2, r: f64| self.spots.iter().any(|s| s.distance_squared(p) < r * r);
        let mut chunks: Vec<(i32, i32)> = vec![];
        for s in &self.spots {
            let (lo, hi) = (chunk(*s - range), chunk(*s + range));
            chunks.extend((lo.1..=hi.1).flat_map(|z| (lo.0..=hi.0).map(move |x| (x, z))));
        }
        chunks.sort_unstable();
        chunks.dedup();
        for c in chunks {
            for p in self.rest.get(&c).into_iter().flatten() {
                show(*p, self.lies(*p), self.look(*p).yaw, 0.0, 0.0);
            }
        }
        for g in self.groups.values().filter(|g| g.near.is_none() && near(g.place(), range)) {
            let yaw = along(g.point(g.walked).1);
            g.members.iter().enumerate().for_each(|(i, p)| show(*p, g.member(i), yaw, g.speed, g.walked as f32 + self.look(*p).seed * 5.0));
        }
    }

    fn wake(&mut self, crowd: &mut Crowd, p: Person, at: DVec2, walks: Option<(f32, f32)>) {
        let look = self.look(p);
        let k = &self.kinds[self.kind[p as usize] as usize];
        let free = crowd.grid.open(Cell::at(at)).filter(|c| *c != Cell::at(at)).map_or(at, |c| c.center());
        let mut a = Agent::new(free, k.team, k.speed);
        a.height = crowd.grid.height(free).unwrap_or(0.0);
        (a.look, a.pose, a.ghost, a.scale) = (look.bits, k.pose, k.ghost, look.scale);
        (a.height_before, a.seed, a.color, a.yaw) = (a.height, look.seed, look.color, look.yaw);
        if let Some((yaw, walked)) = walks {
            (a.yaw, a.phase) = (yaw, walked + look.seed * 5.0);
        }
        a.yaw_before = a.yaw;
        let id = crowd.agents.add(a);
        self.unit[p as usize] = id as i32;
        self.by_unit.insert(id, p);
    }
    /// Wake people who are asked for by name. They leave their groups.
    pub fn rouse(&mut self, crowd: &mut Crowd, people: &[Person]) {
        for p in people.iter().filter(|p| self.unit[**p as usize] == 0).copied().collect::<Vec<_>>() {
            self.quit(p);
            self.rise(p);
            self.wake(crowd, p, self.lies(p), None);
        }
    }
    /// Takes the unit away and gives the place where it stood.
    fn leave(&mut self, crowd: &mut Crowd, p: Person) -> Option<DVec2> {
        let id = self.unit_of(p);
        self.unit[p as usize] = 0;
        self.by_unit.remove(&id);
        let at = crowd.agents.get(id)?.spot();
        crowd.agents.remove(id);
        Some(at)
    }

    /// After a list of watched units or a saved moment came in, so that pictures before the next tick show everyone.
    pub fn look_around(&mut self, crowd: &Crowd) {
        self.spots = self.around.iter().filter_map(|u| crowd.agents.get(*u)).map(|a| a.spot()).collect();
    }

    pub fn tick(&mut self, land: &Land, crowd: &mut Crowd, dt: f64) {
        self.clock += 1;
        self.events.clear();
        self.look_around(crowd);
        let around = self.spots.clone();
        // Those who come near change before anyone could see them, and change back a little farther
        // out, so nobody flickers at the edge.
        let (near, far) = (self.reach as f64 - 90.0, self.reach as f64 - 20.0);
        self.travel(crowd, &around, near, far, dt);
        if self.clock % 8 == 1 {
            let mut woke = vec![];
            let ready = |crowd: &Crowd, p: DVec2| crowd.grid.has(Cell::at(p).tile());
            for a in &around {
                let (lo, hi) = (chunk(*a - near), chunk(*a + near));
                for c in (lo.1..=hi.1).flat_map(|z| (lo.0..=hi.0).map(move |x| (x, z))) {
                    let Some(v) = self.rest.get(&c) else { continue };
                    let mut close: Vec<Person> = v.iter().copied().filter(|p| { let q = self.lies(*p); q.distance(*a) < near && ready(crowd, q) }).collect();
                    close.sort_unstable();
                    for p in close {
                        self.rise(p);
                        self.wake(crowd, p, self.lies(p), None);
                        woke.push(p);
                    }
                }
            }
            if !woke.is_empty() {
                self.events.push(Event::Woke(woke, None));
            }
        }
        if self.clock % 32 == 5 {
            let mut slept = vec![];
            for p in (0..self.len() as Person).filter(|p| self.unit[*p as usize] != 0 && self.group[*p as usize] == 0).collect::<Vec<_>>() {
                let id = self.unit_of(p);
                match crowd.agents.get(id) {
                    Some(a) if self.around.contains(&id) || nearest(a.spot(), &around) < far => {}
                    Some(_) => {
                        let at = self.leave(crowd, p).expect("just seen");
                        self.lie(p, at);
                        slept.push(p);
                    }
                    // Somebody else removed the unit: the person stays where the record says.
                    None => {
                        self.leave(crowd, p);
                        self.lie(p, self.lies(p));
                    }
                }
            }
            if !slept.is_empty() {
                self.events.push(Event::Slept(slept));
            }
        }
        if self.clock % 60 == 30 {
            self.meet();
        }
        self.wander(land, crowd, dt);
    }

    fn travel(&mut self, crowd: &mut Crowd, around: &[DVec2], near: f64, far: f64, dt: f64) {
        let ids: Vec<GroupId> = self.groups.keys().copied().collect();
        for id in ids {
            let Some(mut g) = self.groups.remove(&id) else { continue };
            let mut done = false;
            if let Some(next) = g.near {
                let units: Vec<(usize, DVec2, i64)> = g.members.iter().enumerate().filter_map(|(i, p)| crowd.agents.get(self.unit_of(*p)).map(|a| (i, a.spot(), a.id))).collect();
                if units.len() < g.members.len() {
                    // Somebody else removed units; those people stay about here.
                    let lost: Vec<Person> = g.members.iter().copied().filter(|p| crowd.agents.get(self.unit_of(*p)).is_none()).collect();
                    let at = units.first().map_or(g.way[next], |u| u.1);
                    for p in &lost {
                        self.leave(crowd, *p);
                        self.group[*p as usize] = 0;
                        self.lie(*p, at);
                    }
                    g.members.retain(|p| !lost.contains(p));
                    if !g.members.is_empty() {
                        self.groups.insert(id, g);
                    }
                    continue;
                }
                let middle = units.iter().map(|u| u.1).sum::<DVec2>() / units.len() as f64;
                let last = next + 1 == g.way.len();
                // The first ones decide, so that a long column does not wait for its end.
                let there = units.iter().filter(|u| u.1.distance(g.way[next]) < if last { 4.0 + (units.len() as f64).sqrt() * 1.5 } else { 14.0 }).count();
                let ready = crowd.grid.has(Cell::at(g.way[(next + 1).min(g.way.len() - 1)]).tile());
                if there * 3 > units.len() && !last && ready {
                    g.near = Some(next + 1);
                    self.order(crowd, &g);
                } else if last && there * 10 > units.len() * 8 {
                    done = true;
                    for (_, _, u) in &units {
                        crowd.agents.get_mut(*u).unwrap().goal = Goal::Stay;
                    }
                    g.members.iter().for_each(|p| self.group[*p as usize] = 0);
                    self.events.push(Event::Arrived(id, g.members.clone()));
                } else if self.clock.wrapping_add(id as u64) % 90 == 0 {
                    // Whoever lost the way, or was stopped by a script, goes on.
                    self.order(crowd, &g);
                }
                let watched = units.iter().any(|u| self.around.contains(&u.2) || nearest(u.1, around) < far);
                if !done && !watched {
                    // How far they have come: along the piece they are on.
                    let before: f64 = g.way[..next].windows(2).map(|w| w[0].distance(w[1])).sum();
                    let (a, b) = (g.way[next - 1], g.way[next]);
                    g.walked = before + ((middle - a).dot((b - a).normalize_or_zero())).clamp(0.0, a.distance(b));
                    g.fresh = 0.0;
                    let base = g.place();
                    g.from = g.members.iter().map(|p| self.leave(crowd, *p).map_or(Vec2::ZERO, |at| (at - base).as_vec2())).collect();
                    g.near = None;
                    self.events.push(Event::Slept(g.members.clone()));
                }
            } else {
                g.walked += g.speed as f64 * dt;
                g.fresh += g.speed * dt as f32;
                g.trim();
                let end = g.length();
                if g.walked >= end {
                    done = true;
                    for (i, p) in g.members.iter().enumerate() {
                        self.group[*p as usize] = 0;
                        self.lie(*p, g.way[g.way.len() - 1] + spiral(i));
                    }
                    self.events.push(Event::Arrived(id, g.members.clone()));
                } else if self.clock.wrapping_add(id as u64) % 8 == 0 && nearest(g.place(), around) < near + 200.0 {
                    let places: Vec<DVec2> = (0..g.members.len()).map(|i| g.member(i)).collect();
                    let ready = |p: &DVec2| crowd.grid.has(Cell::at(*p).tile());
                    if places.iter().any(|p| nearest(*p, around) < near) && places.iter().all(ready) {
                        for (p, at) in g.members.iter().zip(&places) {
                            self.wake(crowd, *p, *at, Some((along(g.point(g.walked).1), g.walked as f32)));
                        }
                        let mut before = 0.0;
                        let next = g.way.windows(2).position(|w| { before += w[0].distance(w[1]); before > g.walked }).map_or(g.way.len() - 1, |i| i + 1);
                        g.near = Some(next.max(1).min(g.way.len() - 1));
                        self.order(crowd, &g);
                        self.events.push(Event::Woke(g.members.clone(), g.way.last().copied()));
                    }
                }
            }
            if !done {
                self.groups.insert(id, g);
            }
        }
    }

    /// Send the units of a group to its next point.
    fn order(&self, crowd: &mut Crowd, g: &Group) {
        let next = g.near.expect("only near groups have units");
        let to = g.way[next];
        let dir = (to - g.way[next - 1]).normalize_or(DVec2::X);
        let last = next + 1 == g.way.len();
        let anchor = crowd.grid.open(Cell::at(to)).unwrap_or(Cell::at(to));
        for (i, p) in g.members.iter().enumerate() {
            let (back, side) = column(i, g.members.len());
            let target = if last { to + spiral(i) } else { to + dir.perp() * side - dir * back.min(4.0) };
            if let Some(a) = crowd.agents.get_mut(self.unit_of(*p)) {
                if a.goal == Goal::Go && a.target == target || matches!(a.goal, Goal::Chase(..)) {
                    continue;
                }
                a.go(target, anchor, 0.8);
            }
        }
    }

    /// Send people somewhere as one group, and make them leave the group they are in. `roads`: see `Network::route_keeping`.
    pub fn send(&mut self, land: &Land, crowd: &mut Crowd, people: &[Person], to: DVec2, roads: f32) -> Option<GroupId> {
        self.send_along(crowd, people, |from| land.network.route_keeping(&land.relief, from, to, roads))
    }
    /// How gladly this person takes roads when setting out alone.
    fn roads_of(&self, p: Person) -> f32 {
        let roads = &self.kinds[self.kind[p as usize] as usize].roads;
        roads.get((hash(78, p as i64, 0) % roads.len().max(1) as u64) as usize).copied().unwrap_or(1.0)
    }
    fn send_along(&mut self, crowd: &mut Crowd, people: &[Person], route: impl Fn(DVec2) -> Option<Vec<DVec2>>) -> Option<GroupId> {
        let mut people: Vec<Person> = people.iter().copied().filter(|p| self.exists(*p)).collect();
        people.sort_unstable();
        people.dedup();
        let places: Vec<DVec2> = people.iter().map(|p| self.place(crowd, *p)).collect();
        let n = people.len();
        if n == 0 {
            return None;
        }
        let middle = places.iter().sum::<DVec2>() / n as f64;
        let start = places.iter().copied().min_by(|a, b| a.distance_squared(middle).total_cmp(&b.distance_squared(middle)))?;
        let mut way = vec![start];
        way.extend(route(start)?);
        for p in &people {
            self.quit(*p);
        }
        let full = people.iter().any(|p| self.unit[*p as usize] != 0);
        for (p, at) in people.iter().zip(&places) {
            if self.unit[*p as usize] == 0 {
                self.rise(*p);
                if full {
                    // One group is never in two states.
                    self.wake(crowd, *p, *at, None);
                }
            }
        }
        self.next += 1;
        let id = self.next;
        for p in &people {
            self.group[*p as usize] = id;
        }
        let speed = people.iter().map(|p| self.kinds[self.kind[*p as usize] as usize].speed).fold(f32::MAX, f32::min);
        let g = Group { from: places.iter().map(|p| (*p - start).as_vec2()).collect(), way, walked: 0.0, fresh: 0.0, speed, kind: self.kind[people[0] as usize], near: full.then_some(1), members: people };
        if full {
            self.order(crowd, &g);
        }
        self.groups.insert(id, g);
        Some(id)
    }
    /// Put many people of a kind where people lived: `towns` of them at houses, the others on roads and
    /// in the open. They stand alone or in small bunches.
    pub fn scatter(&mut self, land: &Land, kind: u8, count: usize, seed: u64, towns: f32, inside: f32) {
        let mut rng = Rng::new(land.seed ^ 501, kind as i64, seed as i64);
        let s = &land.network.sites;
        let mut homes: Vec<Vec<usize>> = vec![vec![]; s.len()];
        land.houses.iter().enumerate().for_each(|(i, h)| homes[h.site].push(i));
        let roads: Vec<&crate::network::Way> = land.network.roads.iter().filter(|r| r.points.len() > 1).collect();
        let mut left = count;
        while left > 0 {
            let where_ = rng.f();
            let at = if where_ < towns && homes.iter().any(|h| !h.is_empty()) {
                let site = rng.weighted(s.iter().zip(&homes).map(|(s, h)| if h.is_empty() { 0.0 } else { s.people as f32 }));
                let h = &land.houses[homes[site][rng.below(homes[site].len())]];
                if inside > 0.0 && rng.f() < inside {
                    // Each somewhere between its walls.
                    let many = ((rng.f().powi(2) * 9.0) as usize + 1).min(left);
                    left -= many;
                    for _ in 0..many {
                        let q = DVec2::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * (h.half - 1.5).max(DVec2::ZERO);
                        self.add(h.at + q, kind);
                    }
                    continue;
                }
                h.door() + front(h.quarter) * rng.range(1.0, 7.0) as f64
            } else if where_ < towns + (1.0 - towns) * 0.4 && !roads.is_empty() {
                let r = roads[rng.weighted(roads.iter().map(|r| r.length))];
                let i = rng.below(r.points.len() - 1);
                r.points[i].at.lerp(r.points[i + 1].at, rng.f() as f64)
            } else {
                let p = DVec2::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * (land.half() - 100.0);
                let i = land.relief.index(p);
                // Few climb to the peaks, and nobody stands in the water.
                if land.relief.height[i] < 1.5 || land.relief.border_at(i) != 0 || land.relief.is_wall(p) || !land.relief.water[i].is_nan() || rng.f() * 1500.0 < land.relief.height[i] {
                    continue;
                }
                p
            };
            let many = ((rng.f().powi(3) * 9.0) as usize + 1).min(left);
            left -= many;
            for i in 0..many {
                self.add(at + spiral(i) * 1.6, kind);
            }
        }
    }
    /// Leave a group and rest or stand where one is.
    pub fn quit(&mut self, p: Person) {
        let id = std::mem::take(&mut self.group[p as usize]);
        let Some(g) = self.groups.get_mut(&id) else { return };
        let i = g.members.iter().position(|m| *m == p).expect("members know their group");
        let at = g.member(i);
        g.members.remove(i);
        g.from.remove(i);
        if g.members.is_empty() {
            self.groups.remove(&id);
        }
        if self.unit[p as usize] == 0 {
            self.lie(p, at);
        }
    }

    /// Somebody is somewhere else from now on.
    pub fn put(&mut self, crowd: &mut Crowd, p: Person, at: DVec2) {
        self.quit(p);
        if let Some(a) = crowd.agents.get_mut(self.unit_of(p)) {
            let height = crowd.grid.height(at).unwrap_or(a.height);
            (a.at, a.before, a.height, a.height_before, a.goal) = (at, at, height, height, Goal::Stay);
            (a.velocity, a.way) = (Vec2::ZERO, DVec2::NAN);
        } else {
            self.rise(p);
            self.lie(p, at);
        }
    }
    pub fn set_kind(&mut self, crowd: &mut Crowd, p: Person, kind: u8) {
        self.kind[p as usize] = kind;
        self.quit(p);
        if let Some(a) = crowd.agents.get_mut(self.unit_of(p)) {
            let k = &self.kinds[kind as usize];
            let look = self.look(p).bits;
            (a.team, a.look, a.pose, a.speed, a.ghost) = (k.team, look, k.pose, k.speed, k.ghost);
            a.goal = Goal::Stay;
        }
    }

    // ------------------------------------------------------------ what happens where nobody is

    /// People of some kinds near a point, wherever they are and in whatever state: nearest first.
    pub fn near(&self, crowd: &Crowd, at: DVec2, radius: f64, kinds: u32, limit: usize) -> Vec<Person> {
        let mut found: Vec<(f64, Person)> = vec![];
        let mut look = |p: Person, q: DVec2| {
            let d = q.distance(at);
            if d <= radius && kinds >> self.kind[p as usize] & 1 == 1 {
                found.push((d, p));
            }
        };
        let (lo, hi) = (chunk(at - radius), chunk(at + radius));
        for c in (lo.1..=hi.1).flat_map(|z| (lo.0..=hi.0).map(move |x| (x, z))) {
            self.rest.get(&c).into_iter().flatten().for_each(|p| look(*p, self.lies(*p)));
        }
        for g in self.groups.values().filter(|g| g.near.is_none() && g.place().distance(at) < radius + 150.0) {
            g.members.iter().enumerate().for_each(|(i, p)| look(*p, g.member(i)));
        }
        for (u, p) in &self.by_unit {
            if let Some(a) = crowd.agents.get(*u) {
                look(*p, a.spot());
            }
        }
        found.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.truncate(limit);
        found.into_iter().map(|f| f.1).collect()
    }

    /// The same among those at rest.
    fn resting(&self, at: DVec2, radius: f64, kinds: u32, limit: usize) -> Vec<Person> {
        let (lo, hi) = (chunk(at - radius), chunk(at + radius));
        let people = (lo.1..=hi.1).flat_map(|z| (lo.0..=hi.0).map(move |x| (x, z))).filter_map(|c| self.rest.get(&c)).flatten().copied();
        let mut found: Vec<(f64, Person)> = people.filter(|p| kinds >> self.kind[*p as usize] & 1 == 1).map(|p| (self.lies(p).distance(at), p)).filter(|f| f.0 <= radius).collect();
        found.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.truncate(limit);
        found.into_iter().map(|f| f.1).collect()
    }

    /// A sound: those of some kinds who are not in full detail come to look. Returns how many.
    pub fn noise(&mut self, land: &Land, crowd: &mut Crowd, at: DVec2, radius: f64, kinds: u32) -> usize {
        let mut bubbles: BTreeMap<(i32, i32), Vec<Person>> = BTreeMap::new();
        for p in self.near(crowd, at, radius, kinds, usize::MAX) {
            if self.unit[p as usize] != 0 {
                continue;
            }
            let q = self.place(crowd, p);
            let near = 1.0 - q.distance(at) / radius;
            // The farther away, the fewer notice.
            if (hash(self.clock, p as i64, 5) & 0xffff) as f64 / 65536.0 < 0.25 + near {
                bubbles.entry(((q.x / 64.0).floor() as i32, (q.y / 64.0).floor() as i32)).or_default().push(p);
            }
        }
        let mut heard = 0;
        for (cell, people) in bubbles {
            let mut rng = Rng::new(self.clock, cell.0 as i64, cell.1 as i64);
            let miss = DVec2::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * radius * 0.04;
            if self.send(land, crowd, &people, at + miss, 1.0).is_some() {
                heard += people.len();
            }
        }
        heard
    }

    /// Groups that cross become one, and those of other teams are reported.
    fn meet(&mut self) {
        let mut cells: BTreeMap<(i32, i32, u8), GroupId> = BTreeMap::new();
        let ids: Vec<(GroupId, DVec2)> = self.groups.iter().filter(|(_, g)| g.near.is_none()).map(|(i, g)| (*i, g.place())).collect();
        // Groups by squares as wide as a long column, so that each looks only at those around it.
        const WIDE: f64 = 185.0;
        let square = |p: DVec2| ((p.x / WIDE).floor() as i32, (p.y / WIDE).floor() as i32);
        let mut around: BTreeMap<(i32, i32), Vec<GroupId>> = BTreeMap::new();
        ids.iter().for_each(|(id, p)| around.entry(square(*p)).or_default().push(*id));
        for (id, p) in ids {
            let g = &self.groups[&id];
            let c = ((p.x / 40.0).floor() as i32, (p.y / 40.0).floor() as i32, g.kind);
            if let Some(first) = cells.get(&c).copied().filter(|f| self.groups[f].members.len() + g.members.len() <= MOST) {
                // The smaller one joins.
                let (big, small) = if self.groups[&first].members.len() >= g.members.len() { (first, id) } else { (id, first) };
                let s = self.groups.remove(&small).expect("listed");
                let base = self.groups[&big].place();
                let places: Vec<Vec2> = (0..s.members.len()).map(|i| (s.member(i) - base).as_vec2()).collect();
                let b = self.groups.get_mut(&big).expect("listed");
                let old: Vec<Vec2> = (0..b.members.len()).map(|i| (b.member(i) - base).as_vec2()).collect();
                (b.from, b.fresh) = ([old, places].concat(), 0.0);
                b.speed = b.speed.min(s.speed);
                s.members.iter().for_each(|p| self.group[*p as usize] = big);
                b.members.extend(s.members);
                cells.insert(c, big);
                continue;
            }
            cells.insert(c, id);
            let team = self.kinds[g.kind as usize].team;
            let others = self.kinds.iter().enumerate().filter(|(_, k)| k.team != team && !k.ghost).fold(0, |m, (i, _)| m | 1 << i);
            let mut met = self.resting(p, 35.0, others, 400);
            let (x, z) = square(p);
            for o in (z - 1..=z + 1).flat_map(|z| (x - 1..=x + 1).map(move |x| (x, z))).filter_map(|c| around.get(&c)).flatten().filter(|o| **o != id) {
                let Some(g) = self.groups.get(o).filter(|g| others >> g.kind & 1 == 1) else { continue };
                met.extend(g.members.iter().enumerate().filter(|(i, _)| g.member(*i).distance(p) <= 35.0).map(|(_, p)| *p));
            }
            if !met.is_empty() {
                self.events.push(Event::Met(id, met));
            }
        }
    }

    /// Those at rest go somewhere now and then, more often towards places where many people lived.
    fn wander(&mut self, land: &Land, crowd: &mut Crowd, dt: f64) {
        const TURN: u64 = 1800;
        let hours = dt * TURN as f64 / 3600.0;
        for p in ((self.clock % TURN) as Person..self.len() as Person).step_by(TURN as usize) {
            let i = p as usize;
            let often = self.kinds[self.kind[i] as usize].wanders as f64 * hours;
            if often <= 0.0 || self.unit[i] != 0 || self.group[i] != 0 {
                continue;
            }
            let mut rng = Rng::new(self.clock, p as i64, 9);
            if rng.f() as f64 > often {
                continue;
            }
            let at = self.lies(p);
            let s = &land.network.sites;
            let town = s.iter().filter(|s| s.people > 50 && s.at.distance(at) > s.radius as f64).min_by(|a, b| a.at.distance_squared(at).total_cmp(&b.at.distance_squared(at)));
            let to = match town {
                Some(t) if rng.f() < 0.5 && t.at.distance(at) < 5000.0 => t.at + DVec2::new(rng.range(-0.5, 0.5) as f64, rng.range(-0.5, 0.5) as f64) * t.radius as f64,
                _ => at + DVec2::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * 700.0,
            };
            // Who stands beside them comes along.
            let with = self.resting(at, 12.0, 1 << self.kind[i], 40);
            let to = to.clamp(DVec2::splat(-land.half() + 50.0), DVec2::splat(land.half() - 50.0));
            // Nobody wanders far around for that.
            let roads = self.roads_of(p);
            let most = crate::network::Network::effort(at, to);
            self.send_along(crowd, &with, |from| land.network.route_within(&land.relief, from, to, if roads < 1.0 { most * 4 } else { most }, roads));
        }
    }
}
