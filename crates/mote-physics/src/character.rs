//! `CharacterBody`: moving, sliding, slopes, steps, snapping and moving platforms.
//!
//! The rules follow Godot 4 (`character_body_2d.cpp`), on top of the exact sweeps in `sweep.rs`.
//! A character keeps `MARGIN` between itself and every surface. All lengths here are metres.

use super::query::Filter;
use super::space::*;
use super::sweep::{Hit, Mover};
use super::*;
use n::Character as C;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Surface {
    Floor,
    Wall,
    Ceiling,
}

/// Settings of one move.
struct Rules {
    up: Vek,
    floating: bool,
    /// Cosine of the steepest walkable slope.
    walkable: f32,
    snap: f32,
    step: f32,
    mask: u32,
}

impl Rules {
    fn surface(&self, n: Vek) -> Surface {
        let d = n.dot(self.up);
        match () {
            _ if self.floating => Surface::Wall,
            _ if d >= self.walkable => Surface::Floor,
            _ if -d >= self.walkable => Surface::Ceiling,
            _ => Surface::Wall,
        }
    }
}

/// What one move has found out so far.
#[derive(Default)]
struct Result {
    floor: Option<(NodeId, Vek)>,
    wall: Option<Vek>,
    ceiling: Option<Vek>,
    touched: Vec<(NodeId, Vek, Vek)>,
}

impl Result {
    fn note(&mut self, s: Surface, node: NodeId, normal: Vek, point: Vek) {
        match s {
            Surface::Floor => self.floor = Some((node, normal)),
            Surface::Wall => self.wall = Some(normal),
            Surface::Ceiling => self.ceiling = Some(normal),
        }
        if !self.touched.iter().any(|t| t.0 == node && t.1.distance_squared(normal) < 1e-6) {
            self.touched.push((node, normal, point));
        }
    }
}

/// `v` without its part into the surface.
fn clip(v: Vek, n: Vek) -> Vek {
    v - n * v.dot(n).min(0.0)
}
fn across(v: Vek, up: Vek) -> Vek {
    v - up * v.dot(up)
}

impl Space {
    fn mover(&self, id: NodeId) -> Mover {
        let b = &self.bodies[&id];
        let shape = |p: &Part| {
            let c = self.sim.colliders.get(p.collider?)?;
            Some((c.shared_shape().clone(), *c.position_wrt_parent()?))
        };
        Mover { shapes: b.parts.iter().filter_map(shape).collect(), pose: *self.sim.bodies[b.handle].position() }
    }

    /// Put the character where the move ended.
    fn commit(&mut self, w: &mut World, id: NodeId, m: &Mover) {
        let from = self.sim.bodies[self.bodies[&id].handle].position().translation;
        let by = (m.pose.translation - from) * self.k;
        if by == Vek::ZERO {
            return;
        }
        let at = split(&xform(w, id)).0.translation + by;
        place_at(w, id, at);
        let xf = xform(w, id);
        let mut pose = split(&xf).0;
        pose.translation /= self.k;
        let b = self.bodies.get_mut(&id).unwrap();
        let h = b.handle;
        b.xf = xf;
        self.set_pose(h, pose);
    }

    /// Move along with the floor since the last time. Returns how far it went.
    fn follow_floor(&mut self, w: &World, id: NodeId, m: &mut Mover, mask: u32) -> Option<Vek> {
        let floor = self.bodies[&id].floor?;
        let Some(now) = self.pose(floor.body).filter(|_| w.alive(floor.body)) else {
            self.bodies.get_mut(&id)?.floor = None;
            return None;
        };
        let mut by = Vek::ZERO;
        if now != floor.pose {
            let p = m.pose.translation;
            by = now.transform_point(floor.pose.inverse_transform_point(p)) - p;
            self.carry(id, m, by, mask, floor.body);
        }
        let f = self.bodies.get_mut(&id)?.floor.as_mut()?;
        f.pose = now;
        f.carried += by;
        Some(by)
    }
    fn carry(&self, id: NodeId, m: &mut Mover, by: Vek, mask: u32, floor: NodeId) {
        let skip = [id, floor];
        let t = self.sweep(m, by, MARGIN, &Filter::bodies(mask, &skip)).map_or(1.0, |h| h.t);
        m.pose.translation += by * t;
    }

    /// After tweens and animations: characters stay on platforms that these moved.
    pub fn carry_characters(&mut self, w: &mut World) {
        self.sync(w);
        let ids: Vec<NodeId> = self.bodies.iter().filter(|(_, b)| b.floor.is_some()).map(|(id, _)| *id).collect();
        for id in ids {
            let floor = self.bodies[&id].floor.unwrap();
            if self.pose(floor.body) != Some(floor.pose) && w.can_process(id) {
                let mut m = self.mover(id);
                let mask = w.node(id).i64(n::Object::collision_mask) as u32;
                if self.follow_floor(w, id, &mut m, mask).is_some() {
                    self.commit(w, id, &m);
                }
            }
        }
    }

    pub fn move_and_collide(&mut self, w: &mut World, id: NodeId, motion: Vek) -> Value {
        let mut m = self.mover(id);
        let mask = w.node(id).i64(n::Object::collision_mask) as u32;
        let skip = [id];
        let f = Filter::bodies(mask, &skip);
        self.push_out(&mut m, MARGIN, None, &f, &mut |_, _, _| {});
        let motion = motion / self.k;
        let hit = self.sweep(&m, motion, MARGIN, &f);
        let t = hit.as_ref().map_or(1.0, |h| h.t);
        m.pose.translation += motion * t;
        self.commit(w, id, &m);
        let Some(h) = hit else { return Value::Nil };
        BTreeMap::from([
            ("collider".to_string(), h.node.into()),
            ("position".to_string(), (h.point * self.k).into()),
            ("normal".to_string(), h.normal.into()),
            ("remainder".to_string(), (motion * (1.0 - t) * self.k).into()),
        ])
        .into()
    }

    pub fn move_and_slide(&mut self, w: &mut World, id: NodeId) -> bool {
        let dt = (w.time_scale / w.settings.tick_rate as f64) as f32;
        let n = w.node(id);
        let up = vek(n.v(C::up_direction)).normalize_or_zero();
        let step = n.f32(C::step_height) / self.k;
        let rules = Rules {
            up,
            floating: n.str(C::motion_mode) == "floating" || up == Vek::ZERO,
            walkable: libm::cosf(n.f32(C::floor_max_angle).to_radians() + 0.01),
            // Steps are taken downwards as well as upwards.
            snap: (n.f32(C::floor_snap_length) / self.k).max(step) + MARGIN,
            step,
            mask: n.i64(n::Object::collision_mask) as u32,
        };
        let was_on_floor = n.bool(C::on_floor) && !rules.floating;
        let mut v = vek(n.v(C::velocity)) / self.k;
        if !v.is_finite() {
            w.error("physics", id, "velocity is not a finite number; it was set to zero");
            v = Vek::ZERO;
        }
        let mut platform = vek(w.node(id).v(C::platform_velocity)) / self.k;
        let mut m = self.mover(id);

        // Ride along first. The floor itself is not in the way of that.
        self.follow_floor(w, id, &mut m, rules.mask);
        match self.bodies[&id].floor {
            Some(f) if f.tick != w.tick => {
                let belt = self.bodies.get(&f.body).map_or(Vek::ZERO, |b| b.belt);
                platform = belt + if dt > 0.0 { f.carried / dt } else { Vek::ZERO };
                self.carry(id, &mut m, belt * dt, rules.mask, f.body);
            }
            // A second move in the same tick keeps the velocity found by the first.
            Some(_) => {}
            None => platform = Vek::ZERO,
        }

        let mut r = Result::default();
        let skip = [id];
        let filter = Filter::bodies(rules.mask, &skip);
        self.push_out(&mut m, MARGIN, None, &filter, &mut |node, normal, point| r.note(rules.surface(normal), node, normal, point));
        let rising = v.dot(up) > 1e-5;
        self.slide(&mut m, v * dt, &rules, was_on_floor, rising, &filter, &mut r);
        if r.floor.is_none() && was_on_floor && !rising {
            self.snap(&mut m, &rules, &filter, &mut r);
        }
        v = self.slowed(v, &rules, was_on_floor, rising, &r);

        let last = self.bodies[&id].floor;
        if last.is_some() && r.floor.is_none() {
            // Leaving a platform keeps its speed.
            v += platform;
        }
        self.commit(w, id, &m);
        let floor = r.floor.and_then(|(body, _)| Some(Floor { body, pose: self.pose(body)?, carried: Vek::ZERO, tick: w.tick }));
        let stayed = matches!((&last, &floor), (Some(a), Some(b)) if a.body == b.body);
        if !stayed {
            platform = floor.as_ref().and_then(|f| self.bodies.get(&f.body)).map_or(Vek::ZERO, |b| b.belt);
        }
        self.bodies.get_mut(&id).unwrap().floor = floor;

        let k = self.k;
        w.put(id, C::velocity, v * k);
        w.put(id, C::on_floor, r.floor.is_some());
        w.put(id, C::on_wall, r.wall.is_some());
        w.put(id, C::on_ceiling, r.ceiling.is_some());
        w.put(id, C::floor_normal, r.floor.map_or(Vek::ZERO, |f| f.1));
        w.put(id, C::wall_normal, r.wall.unwrap_or(Vek::ZERO));
        w.put(id, C::platform_velocity, platform * k);
        let touched: Vec<Value> = r
            .touched
            .iter()
            .map(|(node, normal, point)| {
                BTreeMap::from([("collider".to_string(), (*node).into()), ("normal".to_string(), (*normal).into()), ("position".to_string(), (*point * k).into())]).into()
            })
            .collect();
        let any = !touched.is_empty();
        w.put(id, C::slide_collisions, touched);
        any
    }

    #[allow(clippy::too_many_arguments)]
    fn slide(&self, m: &mut Mover, wanted: Vek, rules: &Rules, was_on_floor: bool, rising: bool, filter: &Filter, r: &mut Result) {
        let up = rules.up;
        let mut motion = wanted;
        // Surfaces met during this move; none may be entered again.
        let mut planes: Vec<Vek> = vec![];
        for _ in 0..6 {
            if motion.length_squared() < 1e-14 {
                return;
            }
            let Some(h) = self.sweep(m, motion, MARGIN, filter) else {
                m.pose.translation += motion;
                return;
            };
            m.pose.translation += motion * h.t;
            let rest = motion * (1.0 - h.t);
            let mut surface = rules.surface(h.normal);
            let grounded = (was_on_floor || r.floor.is_some()) && !rising;
            if surface == Surface::Wall && grounded && rules.step > 0.0 {
                if let Some(left) = self.climb(m, rest, &h, rules, filter) {
                    motion = left;
                    planes.clear();
                    continue;
                }
                if self.is_step_edge(m, &h, rules, filter) {
                    surface = Surface::Floor;
                }
            }
            r.note(surface, h.node, h.normal, h.point);
            if let (Surface::Floor, Some(f), true) = (surface, &mut r.floor, h.normal.dot(up) < rules.walkable) {
                f.1 = up;
            }
            let mut plane = h.normal;
            let mut next = match surface {
                // Landing straight down on a slope stays put.
                Surface::Floor if across(rest, up).length_squared() < 1e-14 => return,
                Surface::Wall if !rules.floating && h.normal.dot(up) > -1e-4 => {
                    // Steep slopes count as upright, so that nothing walks or jumps up on them.
                    plane = across(h.normal, up).normalize_or(h.normal);
                    clip(rest, plane)
                }
                _ => clip(rest, h.normal),
            };
            if next.dot(h.normal) < -1e-5 * next.length() {
                // Falling onto a steep slope: slide down on it.
                plane = h.normal;
                next = clip(next, plane);
                if !rules.floating && next.dot(up) > 0.0 && rest.dot(up) <= 0.0 {
                    next = across(next, up);
                }
            }
            if let Some(p) = planes.iter().find(|p| next.dot(**p) < -1e-5 * next.length()) {
                let along = crease(*p, plane);
                next = along * next.dot(along);
                if planes.iter().any(|p| next.dot(*p) < -1e-4 * next.length()) {
                    return;
                }
            }
            planes.push(plane);
            motion = if next.dot(wanted) > 0.0 { next } else { Vek::ZERO };
        }
    }

    /// A round shape meets the edge of a step with a slanted normal, though the top is flat.
    fn is_step_edge(&self, m: &Mover, h: &Hit, rules: &Rules, filter: &Filter) -> bool {
        if h.normal.dot(rules.up) < 0.02 || h.point.dot(rules.up) - m.bottom(rules.up) > rules.step + MARGIN {
            return false;
        }
        let above = h.point - across(h.normal, rules.up).normalize_or_zero() * MARGIN * 2.0 + rules.up * MARGIN * 4.0;
        self.ray(above, above - rules.up * MARGIN * 8.0, filter).is_some_and(|r| rules.surface(r.normal) == Surface::Floor)
    }

    /// Go up, forward and down again. Returns the movement left, or `None` if there is no step.
    fn climb(&self, m: &mut Mover, rest: Vek, h: &Hit, rules: &Rules, filter: &Filter) -> Option<Vek> {
        let up = rules.up;
        let ahead = across(rest, up);
        let len = ahead.length();
        if len < 1e-7 || ahead.dot(h.normal) >= 0.0 {
            return None;
        }
        let dir = ahead / len;
        let mut t = Mover { shapes: m.shapes.clone(), pose: m.pose };
        let rise = rules.step * self.sweep(&t, up * rules.step, MARGIN, filter).map_or(1.0, |h| h.t);
        t.pose.translation += up * rise;
        // Far enough to stand on the step at any speed.
        let reach = len.max(MARGIN * 3.0);
        let go = reach * self.sweep(&t, dir * reach, MARGIN, filter).map_or(1.0, |h| h.t);
        if rise < MARGIN || go < MARGIN * 1.5 {
            return None;
        }
        t.pose.translation += dir * go;
        let down = self.sweep(&t, -up * (rise + MARGIN), MARGIN, filter)?;
        t.pose.translation -= up * (rise + MARGIN) * down.t;
        let gained = (t.pose.translation - m.pose.translation).dot(up);
        let too_high = down.point.dot(up) - m.bottom(up) > rules.step + MARGIN * 2.0;
        if gained < MARGIN * 0.5 || too_high || (rules.surface(down.normal) != Surface::Floor && !self.is_step_edge(&t, &down, rules, filter)) {
            return None;
        }
        m.pose = t.pose;
        Some(dir * (len - go).max(0.0))
    }

    /// Stay on the floor when it falls away less than the snap length.
    fn snap(&self, m: &mut Mover, rules: &Rules, filter: &Filter, r: &mut Result) {
        let Some(h) = self.sweep(m, -rules.up * rules.snap, MARGIN, filter) else { return };
        let mut normal = h.normal;
        if rules.surface(normal) != Surface::Floor {
            let mut at = Mover { shapes: m.shapes.clone(), pose: m.pose };
            at.pose.translation -= rules.up * rules.snap * h.t;
            if rules.step == 0.0 || !self.is_step_edge(&at, &h, rules, filter) {
                return;
            }
            normal = rules.up;
        }
        m.pose.translation -= rules.up * rules.snap * h.t;
        r.note(Surface::Floor, h.node, normal, h.point);
    }

    /// Velocity after the surfaces of this move took their part.
    fn slowed(&self, mut v: Vek, rules: &Rules, was_on_floor: bool, rising: bool, r: &Result) -> Vek {
        let up = rules.up;
        for (_, normal, _) in &r.touched {
            match rules.surface(*normal) {
                Surface::Wall if rules.floating => v = clip(v, *normal),
                Surface::Wall => {
                    if r.wall.is_none() {
                        continue;
                    }
                    v = clip(v, across(*normal, up).normalize_or_zero());
                    if r.floor.is_none() && !was_on_floor && !rising {
                        let along = clip(v, *normal);
                        v = if along.dot(up) > 0.0 { across(along, up) } else { along };
                    }
                }
                Surface::Ceiling if rising => v = clip(v, *normal),
                _ => {}
            }
        }
        if r.floor.is_some() && !rising {
            v = across(v, up);
        }
        v
    }
}
