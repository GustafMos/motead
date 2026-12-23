//! One tick of the solver, and what follows from it: moved nodes, signals, ray nodes.

use super::query::Filter;
use super::space::*;
use super::*;
use mote_core::world::CallResult;
use std::collections::{BTreeMap, BTreeSet};

/// One-way platforms and conveyor belts.
struct Hooks<'a> {
    bodies: &'a BTreeMap<NodeId, Body>,
    dt: f32,
}

impl Hooks<'_> {
    /// Hold only what came from above, and hold that until it leaves.
    fn one_way(&self, ctx: &mut ContactModificationContext, c: &Collider, is_first: bool) {
        let body = |c: ColliderHandle| ctx.colliders[c].parent().and_then(|b| ctx.bodies.get(b));
        let (Some(a), Some(b)) = (body(ctx.collider1), body(ctx.collider2)) else { return };
        let (platform, other) = if is_first { (a, b) } else { (b, a) };
        let up = rotate(platform.rotation(), UP);
        let rise = (other.linvel() - platform.linvel()).dot(up);
        let Some(m) = ctx.rigid_mut() else { return };
        let out = rotate(&c.rotation(), if is_first { m.manifold.local_n1 } else { m.manifold.local_n2 });
        let depth = m.solver_contacts.iter().fold(0.0f32, |d, p| d.max(-p.dist));
        let held = *m.user_data == 1 && !m.solver_contacts.is_empty();
        let from_above = rise <= 1e-3 && depth <= 0.01 - rise * self.dt * 1.5;
        *m.user_data = (out.dot(up) > 0.7 && (held || from_above)) as u32;
        if *m.user_data == 0 {
            m.solver_contacts.clear();
        }
    }
}

impl PhysicsHooks for Hooks<'_> {
    /// What rises passes one-way platforms. Asked for here as well, so that the solver's sweeps
    /// of fast bodies, which know nothing of the rule above, do not stop there.
    fn filter_contact_pair(&self, ctx: &PairFilterContext) -> Option<SolverFlags> {
        let sides = [(ctx.collider1, ctx.rigid_body1, ctx.rigid_body2), (ctx.collider2, ctx.rigid_body2, ctx.rigid_body1)];
        let rises = sides.into_iter().filter(|s| Tag::of(&ctx.colliders[s.0]).one_way).any(|(_, platform, other)| {
            let (Some(p), Some(o)) = (platform.and_then(|b| ctx.bodies.get(b)), other.and_then(|b| ctx.bodies.get(b))) else { return false };
            (o.linvel() - p.linvel()).dot(rotate(p.rotation(), UP)) > 0.02
        });
        (!rises).then_some(SolverFlags::COMPUTE_RIGID_IMPULSES)
    }
    fn modify_solver_contacts(&self, ctx: &mut ContactModificationContext) {
        let (c1, c2) = (&ctx.colliders[ctx.collider1], &ctx.colliders[ctx.collider2]);
        for (c, is_first) in [(c1, true), (c2, false)] {
            let tag = Tag::of(c);
            if tag.one_way {
                self.one_way(ctx, c, is_first);
            }
            let belt = self.bodies.get(&tag.node).map_or(Vek::ZERO, |b| b.belt);
            if belt != Vek::ZERO {
                if let Some(m) = ctx.rigid_mut() {
                    m.solver_contacts.iter_mut().for_each(|p| p.tangent_velocity = if is_first { belt } else { -belt });
                }
            }
        }
    }
}

impl Space {
    pub fn step(&mut self, w: &mut World, dt: f32) {
        self.sync(w);
        self.sync_joints(w);
        if dt > 0.0 && !self.bodies.is_empty() {
            self.start_driven_moves();
            settle(self, dt);
            let pushed = self.apply_area_gravity(w);
            self.sim.gravity = self.gravity / self.k;
            self.sim.integration_parameters.dt = dt;
            self.sim.step_with_events(&Hooks { bodies: &self.bodies, dt }, &());
            for h in pushed {
                let rb = &mut self.sim.bodies[h];
                rb.reset_forces(false);
                rb.reset_torques(false);
            }
            for h in self.sim.quarantine().bodies().to_vec() {
                let id = self.sim.bodies.get(h).map_or(NodeId::NONE, |b| NodeId(b.user_data as u64));
                w.error("physics", id, "the body left the finite world (its position or velocity became infinite) and was switched off");
            }
            self.write_back(w);
            // Objects carried by moved bodies.
            self.sync(w);
            self.contacts(w);
            self.areas(w);
        }
        for id in w.of_type(n::Ray::ID) {
            if w.can_process(id) {
                self.cast_node(w, id);
            }
        }
    }

    /// Animatable and character bodies are already where the scripts put them. For the solver
    /// they go back and travel there during the step, so that they push and carry.
    fn start_driven_moves(&mut self) {
        for b in self.bodies.values_mut().filter(|b| matches!(b.kind, Kind::Animatable | Kind::Character)) {
            let rb = &mut self.sim.bodies[b.handle];
            let now = *rb.position();
            if now != b.start {
                rb.set_position(b.start, false);
                rb.set_next_kinematic_position(now);
                b.start = now;
            }
        }
    }

    /// Areas change gravity through forces. Returns the bodies with any force on them, from
    /// here or from `apply_force`; forces last one step.
    fn apply_area_gravity(&mut self, w: &World) -> Vec<RigidBodyHandle> {
        let mut gravity: BTreeMap<NodeId, Vek> = BTreeMap::new();
        for mode in ["replace", "combine"] {
            for (id, a) in self.bodies.iter().filter(|(_, b)| b.kind == Kind::Area && !b.inside.is_empty()) {
                let n = w.node(*id);
                if n.str(n::Area::gravity_space_override) == mode {
                    let g = vek(n.v(n::Area::gravity));
                    for id in &a.inside {
                        let at = gravity.entry(*id).or_insert(self.gravity);
                        *at = if mode == "replace" { g } else { *at + g };
                    }
                }
            }
        }
        let mut pushed = vec![];
        for (id, b) in self.bodies.iter().filter(|(_, b)| b.kind == Kind::Rigid) {
            let rb = &mut self.sim.bodies[b.handle];
            if let Some(g) = gravity.get(id).filter(|_| !rb.is_sleeping() && rb.is_dynamic()) {
                let force = (*g - self.gravity) / self.k * rb.mass() * rb.gravity_scale();
                rb.add_force(force, false);
            }
            if rb.user_force() != Vek::ZERO || rb.user_torque() != Ang::default() {
                pushed.push(b.handle);
            }
        }
        pushed
    }

    fn write_back(&mut self, w: &mut World) {
        let mut inner = vec![];
        let ids: Vec<NodeId> = self.bodies.iter().filter(|(_, b)| b.kind == Kind::Rigid).map(|(id, _)| *id).collect();
        for id in ids {
            if !w.alive(id) {
                continue;
            }
            // A rigid body below another one moves on its own, after its parent is placed.
            if sync::owner_of(w, id).is_some() {
                inner.push((mote_core::anim::tree_key(w, id).len(), id));
                continue;
            }
            let rb = &self.sim.bodies[self.bodies[&id].handle];
            if rb.is_dynamic() && !(rb.is_sleeping() && w.node(id).bool(n::Rigid::sleeping)) {
                self.write_body(w, id);
            }
        }
        inner.sort();
        for (_, id) in inner {
            self.write_body(w, id);
        }
    }

    fn write_body(&mut self, w: &mut World, id: NodeId) {
        let b = self.bodies.get_mut(&id).unwrap();
        let rb = &self.sim.bodies[b.handle];
        let mut p = *rb.position();
        p.translation *= self.k;
        place(w, id, &p);
        w.put(id, n::Rigid::sleeping, rb.is_sleeping());
        b.xf = xform(w, id);
        self.write_velocity(w, id);
    }

    fn write_velocity(&mut self, w: &mut World, id: NodeId) {
        let b = self.bodies.get_mut(&id).unwrap();
        let rb = &self.sim.bodies[b.handle];
        if rb.is_dynamic() {
            (b.lin, b.ang) = (rb.linvel() * self.k, rb.angvel());
            w.put(id, n::Rigid::linear_velocity, b.lin);
            w.put(id, n::Rigid::angular_velocity, b.ang);
        }
        b.seen = w.revision();
    }

    /// `body_entered` and `body_exited` of rigid bodies with `contact_monitor`.
    fn contacts(&mut self, w: &mut World) {
        for (id, b) in self.bodies.iter_mut().filter(|(_, b)| b.kind == Kind::Rigid) {
            if !w.node(*id).bool(n::Rigid::contact_monitor) {
                b.inside.clear();
                continue;
            }
            let mut now = BTreeSet::new();
            for c in b.parts.iter().filter_map(|p| p.collider) {
                for pair in self.sim.narrow_phase.contact_pairs_with(c) {
                    let (a, b) = (&self.sim.colliders[pair.collider1], &self.sim.colliders[pair.collider2]);
                    // The solver looks ahead and keeps distances from earlier steps, so measure.
                    let touching = pair.manifolds().iter().filter(|m| !m.data.solver_contacts.is_empty()).any(|m| {
                        let pa = *a.position() * m.subshape_pos1().copied().unwrap_or(Pose::IDENTITY);
                        let pb = *b.position() * m.subshape_pos2().copied().unwrap_or(Pose::IDENTITY);
                        m.points.iter().any(|p| p.data.impulse > 0.0 || (pb.transform_point(p.local_p2) - pa.transform_point(p.local_p1)).dot(m.data.normal) < 0.002)
                    });
                    if touching {
                        let other = if pair.collider1 == c { pair.collider2 } else { pair.collider1 };
                        now.insert(Tag::of(&self.sim.colliders[other]).node);
                    }
                }
            }
            emit_changes(w, *id, &b.inside, &now, "body");
            b.inside = now;
        }
    }

    /// Overlaps of areas. Asked for here instead of taken from the solver, because the solver
    /// finds them before it moves things, which would be a tick late.
    fn areas(&mut self, w: &mut World) {
        let ids: Vec<NodeId> = self.bodies.iter().filter(|(_, b)| b.kind == Kind::Area).map(|(id, _)| *id).collect();
        for id in ids {
            let node = w.node(id);
            let (mut bodies, mut areas) = (BTreeSet::new(), BTreeSet::new());
            if node.bool(n::Area::monitoring) {
                let skip = [id];
                let f = Filter { mask: node.i64(n::Object::collision_mask) as u32, bodies: true, areas: true, obstacles: false, skip: &skip };
                let mut found = BTreeSet::new();
                for c in self.bodies[&id].parts.iter().filter_map(|p| p.collider) {
                    let c = &self.sim.colliders[c];
                    self.overlaps_into(c.shape(), c.position(), &f, &mut found);
                }
                for other in found {
                    match self.bodies[&other].kind {
                        Kind::Area if w.node(other).bool(n::Area::monitorable) => drop(areas.insert(other)),
                        Kind::Area => {}
                        _ => drop(bodies.insert(other)),
                    }
                }
            }
            let b = self.bodies.get_mut(&id).unwrap();
            emit_changes(w, id, &b.inside, &bodies, "body");
            emit_changes(w, id, &b.areas, &areas, "area");
            (b.inside, b.areas) = (bodies, areas);
        }
    }

    fn cast_node(&mut self, w: &mut World, id: NodeId) -> bool {
        use n::Ray as R;
        let n = w.node(id);
        let hit = n.bool(R::enabled).then(|| {
            let x = xform(w, id);
            let (from, to) = (split(&x).0.translation / self.k, apply(&x, vek(n.v(R::target_position))) / self.k);
            let skip = if n.bool(R::exclude_parent) { sync::owner_of(w, id) } else { None };
            let f = Filter {
                mask: n.i64(R::collision_mask) as u32,
                bodies: n.bool(R::collide_with_bodies),
                areas: n.bool(R::collide_with_areas),
                obstacles: false,
                skip: skip.as_slice(),
            };
            self.ray(from, to, &f)
        });
        let hit = hit.flatten();
        w.put(id, R::colliding, hit.is_some());
        w.put(id, R::collider, hit.as_ref().map_or(NodeId::NONE, |h| h.node));
        w.put(id, R::collision_point, hit.as_ref().map_or(Vek::ZERO, |h| h.point * self.k));
        w.put(id, R::collision_normal, hit.as_ref().map_or(Vek::ZERO, |h| h.normal));
        hit.is_some()
    }

    /// Methods of the node types in this space. `None` for all others.
    pub fn method(&mut self, w: &mut World, id: NodeId, method: &str, args: &[Value]) -> Option<CallResult> {
        let ty = w.node(id).node_type();
        let def = ty.methods.iter().rev().find(|m| m.name == method)?;
        let is = |t| w.node(id).is(t);
        let (ray, rigid, area, character, agent) = (is(n::Ray::ID), is(n::Rigid::ID), is(n::Area::ID), is(n::Character::ID), is(n::Agent::ID));
        if !(ray || rigid || area || character || agent) {
            return None;
        }
        let a = match mote_core::sig::bind(method, def.sig, args) {
            Ok(a) => a,
            Err(e) => return Some(Err(e)),
        };
        // Answered from the node or the last step, without looking for changes.
        let list = |s: &BTreeSet<NodeId>| s.iter().filter(|i| w.alive(**i)).map(|i| Value::Node(*i)).collect::<Vec<_>>().into();
        match method {
            "is_on_floor" => return Some(Ok(w.node(id).v(n::Character::on_floor).clone())),
            "is_on_wall" => return Some(Ok(w.node(id).v(n::Character::on_wall).clone())),
            "is_on_ceiling" => return Some(Ok(w.node(id).v(n::Character::on_ceiling).clone())),
            "get_overlapping_bodies" => return Some(Ok(self.body(id).map_or_else(|| Vec::new().into(), |b| list(&b.inside)))),
            "get_overlapping_areas" => return Some(Ok(self.body(id).map_or_else(|| Vec::new().into(), |b| list(&b.areas)))),
            "overlaps" => {
                let other = a[0].as_node();
                return Some(Ok(self.body(id).is_some_and(|b| b.inside.contains(&other) || b.areas.contains(&other)).into()));
            }
            _ => {}
        }
        self.sync(w);
        if ray {
            return Some(Ok(self.cast_node(w, id).into()));
        }
        if agent {
            return Some(Ok(self.agent_method(w, id, method)));
        }
        if !self.bodies.contains_key(&id) {
            // Disabled, so not in the space.
            return Some(Ok(if method == "move_and_slide" { false.into() } else { Value::Nil }));
        }
        let k = self.k;
        match method {
            "move_and_slide" => return Some(Ok(self.move_and_slide(w, id).into())),
            "move_and_collide" => return Some(Ok(self.move_and_collide(w, id, vek(&a[0])))),
            _ => {}
        }
        let rb = &mut self.sim.bodies[self.bodies[&id].handle];
        if !rb.is_dynamic() {
            return Some(Ok(Value::Nil));
        }
        // Kilograms and node units; torque has units squared.
        match method {
            "apply_impulse" => {
                let at = rb.center_of_mass() + vek(&a[1]) / k;
                rb.apply_impulse_at_point(vek(&a[0]) / k, at, true);
            }
            "apply_force" => {
                let at = rb.center_of_mass() + vek(&a[1]) / k;
                rb.add_force_at_point(vek(&a[0]) / k, at, true);
            }
            "apply_torque_impulse" => rb.apply_torque_impulse(ang(&a[0]) / (k * k), true),
            _ => return None,
        }
        self.write_velocity(w, id);
        Some(Ok(Value::Nil))
    }
}

fn emit_changes(w: &mut World, id: NodeId, old: &BTreeSet<NodeId>, new: &BTreeSet<NodeId>, what: &str) {
    for x in old.difference(new) {
        w.defer_emit(id, &format!("{what}_exited"), vec![(*x).into()]);
    }
    for x in new.difference(old) {
        w.defer_emit(id, &format!("{what}_entered"), vec![(*x).into()]);
    }
}
