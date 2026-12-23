//! Node tree to solver. Only nodes in the world's change journal are looked at, and everything
//! here compares before it writes: looking at an unchanged node must do nothing, because after
//! loading a snapshot every node is looked at once and the future must stay the same.

use super::space::*;
use super::*;
use mote_core::nodes::{self, Node as N};
use std::collections::{BTreeMap, BTreeSet};

/// Nearest physics object above a shape.
pub fn owner_of(w: &World, id: NodeId) -> Option<NodeId> {
    let mut p = w.get_node(id)?.parent;
    while let Some(n) = w.get_node(p) {
        if n.is(n::Object::ID) {
            return Some(p);
        }
        p = n.parent;
    }
    None
}

/// Transform of a shape relative to its body's position and turn. Built from local transforms
/// only, so it does not depend on where the body is.
pub fn relative(w: &World, body: NodeId, shape: NodeId, scale: Vek) -> Xf {
    let mut x = Xf::IDENTITY;
    let mut id = shape;
    while id != body {
        let n = w.node(id);
        if n.is(n::Spatial::ID) {
            x = local(w, id) * x;
        }
        id = n.parent;
    }
    Xf::from_scale(scale) * x
}

/// Not in the space: taken out of the tree, or `process_mode = "disabled"` here or inherited.
fn is_out(w: &World, id: NodeId) -> bool {
    let mut p = id;
    while let Some(n) = w.get_node(p) {
        match n.str(N::process_mode) {
            "disabled" => return true,
            "inherit" => p = n.parent,
            _ => break,
        }
    }
    !w.in_tree(id)
}

/// Bodies to look at, true when their shapes may differ too, and joints to look at.
#[derive(Default)]
struct Dirty {
    bodies: BTreeMap<NodeId, bool>,
    joints: BTreeSet<NodeId>,
}
impl Dirty {
    fn body(&mut self, id: NodeId, shapes: bool) {
        *self.bodies.entry(id).or_default() |= shapes;
    }
}

impl Space {
    /// Bring the solver up to date with the tree. Cheap when nothing changed.
    pub fn sync(&mut self, w: &mut World) {
        let cursor = w.change_cursor();
        if self.cursor == Some(cursor) {
            return;
        }
        // A 3D game has nothing for the 2D space, and the other way round.
        let kinds = [n::Object::ID, n::Joint::ID, nodes::TileMapLayer::ID];
        if self.bodies.is_empty() && self.joints.is_empty() && kinds.iter().all(|t| w.of_type(*t).is_empty()) {
            self.cursor = Some(cursor);
            return;
        }
        let mut d = Dirty::default();
        match self.cursor.and_then(|c| w.changes_since(c)) {
            Some(ids) => {
                ids.iter().for_each(|id| self.visit(w, *id, &mut d));
                for id in ids.iter().filter(|id| !w.alive(**id)) {
                    self.owner.remove(id);
                }
            }
            None => {
                let all = w.of_type(N::ID);
                for id in all.into_iter().chain(self.bodies.keys().chain(self.joints.keys()).copied()) {
                    match w.get_node(id) {
                        Some(n) if kind_of(n).is_none() && !n.is(n::Joint::ID) => {}
                        Some(n) if n.is(n::Joint::ID) => drop(d.joints.insert(id)),
                        _ => {
                            d.body(id, true);
                            if self.joints.contains_key(&id) {
                                d.joints.insert(id);
                            }
                        }
                    }
                }
            }
        }
        self.cursor = Some(cursor);
        let mut joints_stale = false;
        let gone = !self.hashes.is_empty() && d.bodies.values().any(|shapes| *shapes);
        for (id, shapes) in d.bodies {
            let known = self.bodies.contains_key(&id);
            if w.get_node(id).is_some_and(|n| kind_of(n).is_some()) && !is_out(w, id) {
                self.sync_body(w, id, shapes);
            } else if known {
                self.remove_body(id);
            }
            joints_stale |= known != self.bodies.contains_key(&id);
        }
        if joints_stale {
            self.joints_due.extend(self.joints.keys());
        }
        self.joints_due.extend(d.joints);
        if gone {
            self.forget_unused();
        }
        // Changes made while syncing are logged errors at most, never properties.
        debug_assert_eq!(cursor, w.change_cursor());
    }

    /// Make, change and remove joints. Only right before a step: the solver holds news about
    /// joints in a list that is missing from snapshots until the next step has read it.
    pub fn sync_joints(&mut self, w: &mut World) {
        for h in std::mem::take(&mut self.doomed) {
            self.sim.remove_body(h);
        }
        // The bodies of unfinished joints may have appeared, been renamed or moved.
        self.joints_due.extend(self.joints.iter().filter(|(_, j)| j.handle.is_none()).map(|j| j.0));
        for id in std::mem::take(&mut self.joints_due) {
            self.sync_joint(w, id);
        }
    }

    fn visit(&self, w: &World, id: NodeId, d: &mut Dirty) {
        let Some(n) = w.get_node(id) else {
            if self.bodies.contains_key(&id) {
                d.body(id, false);
            }
            if let Some(o) = self.owner.get(&id) {
                d.body(*o, true);
            }
            if self.joints.contains_key(&id) {
                d.joints.insert(id);
            }
            return;
        };
        if let Some(kind) = kind_of(n) {
            // Shapes are nodes with changes of their own; tiles are properties of the body.
            if self.bodies.get(&id).is_none_or(|b| n.rev > b.seen) {
                d.body(id, kind == Kind::Tiles);
            }
            // Own shapes move along; other objects further down do not.
            return n.children.iter().for_each(|c| self.visit_moved(w, *c, false, d));
        }
        if n.is(n::Shape::ID) || n.is(nodes::MeshInstance3D::ID) || n.is(nodes::Model3D::ID) {
            for o in owner_of(w, id).iter().chain(self.owner.get(&id)) {
                d.body(*o, true);
            }
        }
        if n.is(n::Joint::ID) {
            d.joints.insert(id);
        }
        n.children.iter().for_each(|c| self.visit_moved(w, *c, true, d));
    }

    /// A node above this one changed. `shapes`: so did the place of shapes in their body.
    fn visit_moved(&self, w: &World, id: NodeId, shapes: bool, d: &mut Dirty) {
        let Some(n) = w.get_node(id) else { return };
        let is_body = kind_of(n).is_some();
        if n.is(n::Joint::ID) {
            d.joints.insert(id);
        }
        if is_body {
            d.body(id, false);
        } else if shapes && n.is(n::Shape::ID) {
            for o in owner_of(w, id).iter().chain(self.owner.get(&id)) {
                d.body(*o, true);
            }
        }
        n.children.iter().for_each(|c| self.visit_moved(w, *c, shapes && !is_body, d));
    }

    fn remove_body(&mut self, id: NodeId) {
        let Some(b) = self.bodies.remove(&id) else { return };
        self.wake_neighbours(&b);
        if self.is_obstacle(&b) {
            self.obstacles_rev += 1;
        }
        for p in &b.parts {
            self.disown(p.node, id);
        }
        if self.sim.impulse_joints.attached_joints(b.handle).next().is_none() {
            self.sim.remove_body(b.handle);
            return;
        }
        b.parts.iter().filter_map(|p| p.collider).for_each(|c| drop(self.sim.remove_collider(c)));
        self.doomed.push(b.handle);
    }

    /// A shape that moved to another body may already belong to that one.
    fn disown(&mut self, shape: NodeId, body: NodeId) {
        if self.owner.get(&shape) == Some(&body) {
            self.owner.remove(&shape);
        }
    }

    fn is_obstacle(&self, b: &Body) -> bool {
        match b.kind {
            Kind::Static | Kind::Tiles | Kind::Animatable => true,
            Kind::Rigid => self.sim.bodies.get(b.handle).is_some_and(|r| r.is_fixed()),
            _ => false,
        }
    }

    /// Bodies resting on something that moves or goes must not sleep in the air.
    fn wake_neighbours(&mut self, b: &Body) {
        b.parts.iter().filter_map(|p| p.collider).for_each(|c| self.wake_neighbours_of(c));
    }
    fn wake_neighbours_of(&mut self, c: ColliderHandle) {
        let near: Vec<_> = self.sim.narrow_phase.contact_pairs_with(c).flat_map(|p| [p.collider1, p.collider2]).collect();
        for h in near {
            let Some(body) = self.sim.colliders.get(h).and_then(|c| c.parent()) else { continue };
            if self.sim.bodies.get(body).is_some_and(|r| r.is_dynamic()) {
                self.sim.wake_up(body, true);
            }
        }
    }

    /// Put a body somewhere at once, visible to queries.
    pub fn set_pose(&mut self, h: RigidBodyHandle, pose: Pose) {
        let Some(rb) = self.sim.bodies.get_mut(h) else { return };
        rb.set_position(pose, true);
        for c in rb.colliders().to_vec() {
            let co = &mut self.sim.colliders[c];
            let at = pose * co.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY);
            co.set_position(at);
            let aabb = co.compute_aabb();
            self.sim.broad_phase.set_aabb(&self.sim.integration_parameters, c, aabb);
        }
    }

    fn sync_body(&mut self, w: &mut World, id: NodeId, mut shapes: bool) {
        let xf = xform(w, id);
        let (mut pose, scale) = split(&xf);
        pose.translation /= self.k;
        if !pose.is_finite() || !scale.is_finite() {
            return w.error("physics", id, "the position, rotation or scale is not a finite number, so it is ignored");
        }
        let node = w.node(id);
        let rev = node.rev;
        let kind = kind_of(node).expect("checked by sync");
        let fresh = !self.bodies.contains_key(&id);
        let mut b = self.bodies.remove(&id).unwrap_or_else(|| {
            let rb = match kind {
                Kind::Rigid => RigidBodyBuilder::dynamic(),
                Kind::Character | Kind::Animatable => RigidBodyBuilder::kinematic_position_based(),
                _ => RigidBodyBuilder::fixed(),
            };
            Body {
                handle: self.sim.insert_body(rb.pose(pose).user_data(id.0 as u128)),
                kind,
                seen: 0,
                xf,
                scale,
                start: pose,
                parts: vec![],
                lin: Vek::ZERO,
                ang: Default::default(),
                mass: 0.0,
                belt: Vek::ZERO,
                inside: Default::default(),
                areas: Default::default(),
                floor: None,
            }
        });
        // Rounding in the transform chain is not a change of scale.
        if (scale - b.scale).abs().max_element() > 1e-4 * b.scale.abs().max_element() {
            b.scale = scale;
            shapes = true;
        }
        let was_obstacle = !fresh && self.is_obstacle(&b);
        let mut changed = fresh;
        if b.xf != xf {
            b.xf = xf;
            if kind != Kind::Rigid && kind != Kind::Character {
                self.wake_neighbours(&b);
            }
            self.set_pose(b.handle, pose);
            changed = true;
        }
        let props = fresh || rev > b.seen;
        b.seen = b.seen.max(rev);
        if props {
            self.sync_props(w, id, &mut b, fresh);
        }
        let tag = self.tag(w, id, &b);
        if shapes || fresh {
            changed |= if kind == Kind::Tiles { self.sync_tiles(w, id, &mut b, tag) } else { self.sync_shapes(w, id, &mut b, tag) };
        }
        if props {
            changed |= self.sync_colliders(w, id, &b, tag);
        }
        if kind == Kind::Rigid && (changed || props) {
            self.sync_mass(w, id, &mut b, changed);
        }
        if (changed && (was_obstacle || self.is_obstacle(&b))) || was_obstacle != self.is_obstacle(&b) {
            self.obstacles_rev += 1;
        }
        self.bodies.insert(id, b);
        self.used = true;
    }

    fn sync_props(&mut self, w: &World, id: NodeId, b: &mut Body, fresh: bool) {
        use n::{Rigid as R, Static as S};
        let n = w.node(id);
        match b.kind {
            Kind::Static | Kind::Animatable => {
                let belt = vek(n.v(S::constant_linear_velocity)) / self.k;
                if belt != b.belt {
                    b.belt = belt;
                    self.wake_neighbours(b);
                }
            }
            Kind::Rigid => {
                let rb = &mut self.sim.bodies[b.handle];
                let want = if n.bool(R::freeze) { RigidBodyType::Fixed } else { RigidBodyType::Dynamic };
                let thaw = rb.body_type() != want;
                if thaw {
                    rb.set_body_type(want, true);
                }
                let (lin, ang) = (vek(n.v(R::linear_velocity)), ang(n.v(R::angular_velocity)));
                if want == RigidBodyType::Dynamic {
                    if (fresh || thaw || lin != b.lin) && lin.is_finite() {
                        rb.set_linvel(lin / self.k, true);
                    }
                    if (fresh || thaw || ang != b.ang) && ang.is_finite() {
                        rb.set_angvel(ang, true);
                    }
                }
                (b.lin, b.ang) = (lin, ang);
                if rb.gravity_scale() != n.f32(R::gravity_scale) {
                    rb.set_gravity_scale(n.f32(R::gravity_scale), true);
                }
                if rb.linear_damping() != n.f32(R::linear_damp) {
                    rb.set_linear_damping(n.f32(R::linear_damp));
                }
                if rb.angular_damping() != n.f32(R::angular_damp) {
                    rb.set_angular_damping(n.f32(R::angular_damp));
                }
                let axes = if n.bool(R::lock_rotation) { LockedAxes::ROTATION_LOCKED } else { LockedAxes::empty() };
                if rb.locked_axes() != axes {
                    rb.set_locked_axes(axes, true);
                }
                if rb.is_ccd_enabled() != n.bool(R::continuous_cd) {
                    rb.enable_ccd(n.bool(R::continuous_cd));
                }
                let idle = if n.bool(R::can_sleep) { RigidBodyActivation::default_normalized_linear_threshold() } else { -1.0 };
                if rb.activation().normalized_linear_threshold != idle {
                    rb.activation_mut().normalized_linear_threshold = idle;
                    rb.wake_up(true);
                }
            }
            _ => {}
        }
    }

    fn tag(&self, w: &World, id: NodeId, b: &Body) -> Tag {
        let n = w.node(id);
        let object = b.kind != Kind::Tiles;
        Tag {
            node: id,
            layer: if object { n.i64(n::Object::collision_layer) as u32 } else { 1 },
            area: b.kind == Kind::Area,
            one_way: matches!(b.kind, Kind::Static | Kind::Animatable) && one_way(n),
            monitorable: b.kind == Kind::Area && n.bool(n::Area::monitorable),
            obstacle: self.is_obstacle(b),
        }
    }

    fn groups(w: &World, id: NodeId, tag: &Tag, kind: Kind) -> InteractionGroups {
        let mask = match kind {
            // Areas are found by queries after the step, see `step.rs`.
            Kind::Area => return InteractionGroups::none(),
            Kind::Tiles => 0,
            _ => w.node(id).i64(n::Object::collision_mask) as u32,
        };
        InteractionGroups::new(Group::from_bits_retain(tag.layer), Group::from_bits_retain(mask), InteractionTestMode::Or)
    }

    /// Friction, bounce, layers and flags of every collider.
    fn sync_colliders(&mut self, w: &World, id: NodeId, b: &Body, tag: Tag) -> bool {
        let n = w.node(id);
        let (friction, bounce) = match b.kind {
            Kind::Static | Kind::Animatable => (n.f32(n::Static::friction), n.f32(n::Static::bounce)),
            Kind::Rigid => (n.f32(n::Rigid::friction), n.f32(n::Rigid::bounce)),
            _ => (1.0, 0.0),
        };
        let mut changed = false;
        let mut wake = vec![];
        for h in b.parts.iter().filter_map(|p| p.collider) {
            let c = &mut self.sim.colliders[h];
            let tag = if b.kind == Kind::Tiles { Tag::of(c) } else { tag };
            if c.user_data != tag.pack() {
                c.user_data = tag.pack();
                changed = true;
            }
            let groups = Self::groups(w, id, &tag, b.kind);
            if c.collision_groups() != groups {
                c.set_collision_groups(groups);
                wake.push(h);
            }
            if c.friction() != friction {
                c.set_friction(friction);
            }
            if c.restitution() != bounce {
                c.set_restitution(bounce);
            }
            let hooks = match () {
                _ if tag.one_way => ActiveHooks::MODIFY_SOLVER_CONTACTS | ActiveHooks::FILTER_CONTACT_PAIRS,
                _ if b.belt != Vek::ZERO => ActiveHooks::MODIFY_SOLVER_CONTACTS,
                _ => ActiveHooks::empty(),
            };
            if c.active_hooks() != hooks {
                c.set_active_hooks(hooks);
            }
        }
        wake.into_iter().for_each(|h| self.wake_neighbours_of(h));
        changed
    }

    /// Replace the colliders whose key is not in `want`, keeping the others as they are.
    fn sync_parts(&mut self, w: &mut World, id: NodeId, b: &mut Body, want: Vec<(NodeId, u64, Pose)>, tag: impl Fn(usize) -> Tag, mut build: impl FnMut(&mut Self, &mut World, usize) -> Option<SharedShape>) -> bool {
        let mut old = std::mem::take(&mut b.parts);
        let mut changed = false;
        for (i, (node, key, at)) in want.into_iter().enumerate() {
            if let Some(j) = old.iter().position(|p| p.key == key && p.node == node) {
                let p = old.remove(j);
                if let Some(c) = p.collider {
                    if self.sim.colliders[c].position_wrt_parent() != Some(&at) {
                        let body = *self.sim.bodies[b.handle].position();
                        let co = &mut self.sim.colliders[c];
                        co.set_position_wrt_parent(at);
                        co.set_position(body * at);
                        let aabb = co.compute_aabb();
                        self.sim.broad_phase.set_aabb(&self.sim.integration_parameters, c, aabb);
                        changed = true;
                    }
                }
                b.parts.push(p);
                continue;
            }
            changed = true;
            let shape = build(self, w, i);
            let collider = shape.map(|s| {
                self.remember_large(&s);
                let tag = tag(i);
                let c = ColliderBuilder::new(s)
                    .position(at)
                    .sensor(tag.area)
                    .friction_combine_rule(CoefficientCombineRule::Min)
                    .restitution_combine_rule(CoefficientCombineRule::ClampedSum)
                    .collision_groups(Self::groups(w, id, &tag, b.kind))
                    .user_data(tag.pack());
                let h = self.sim.insert_collider(c, Some(b.handle));
                let aabb = self.sim.colliders[h].compute_aabb();
                self.sim.broad_phase.set_aabb(&self.sim.integration_parameters, h, aabb);
                h
            });
            self.owner.insert(node, id);
            self.owner.extend(mesh_source(w, node).map(|m| (m, id)));
            b.parts.push(Part { node, key, collider });
        }
        if !old.is_empty() {
            changed = true;
            for p in old {
                if !b.parts.iter().any(|q| q.node == p.node) {
                    self.disown(p.node, id);
                }
                if let Some(c) = p.collider {
                    self.wake_neighbours_of(c);
                    self.sim.remove_collider(c);
                }
            }
        }
        if changed {
            self.sync_colliders(w, id, b, tag(0));
        }
        changed
    }
    fn sync_shapes(&mut self, w: &mut World, id: NodeId, b: &mut Body, tag: Tag) -> bool {
        let mut nodes = vec![];
        let mut stack: Vec<NodeId> = w.node(id).children.iter().rev().copied().collect();
        while let Some(c) = stack.pop() {
            let Some(n) = w.get_node(c) else { continue };
            if n.is(n::Object::ID) {
                continue;
            }
            if n.is(n::Shape::ID) && !n.bool(n::Shape::disabled) {
                nodes.push(c);
            }
            stack.extend(n.children.iter().rev());
        }
        let solid = !matches!(b.kind, Kind::Static | Kind::Animatable | Kind::Area);
        let mut scales = vec![];
        let want = nodes
            .iter()
            .map(|s| {
                let (mut at, scale) = split(&relative(w, id, *s, b.scale));
                at.translation /= self.k;
                scales.push(scale);
                (*s, shape_key(w, *s, scale), at)
            })
            .collect();
        let k = self.k;
        self.sync_parts(w, id, b, want, |_| tag, |space, w, i| {
            if !scales[i].is_finite() || scales[i].abs().min_element() < 1e-6 {
                w.error("physics", nodes[i], "a scale of 0 leaves no shape");
                return None;
            }
            match build_shape(w, nodes[i], scales[i], k, solid, &mut space.built) {
                Ok(s) => Some(s),
                Err(e) => {
                    w.error("physics", nodes[i], e);
                    None
                }
            }
        })
    }

    fn sync_tiles(&mut self, w: &mut World, id: NodeId, b: &mut Body, tag: Tag) -> bool {
        let tiles = tile_shapes(w, id, b.scale, self.k);
        let mut shapes = vec![];
        let want = tiles
            .iter()
            .map(|t| {
                let mut bytes = vec![t.one_way as u8];
                bytes.extend(t.layer.to_le_bytes());
                t.pts.iter().for_each(|p| p.to_array().iter().for_each(|x| bytes.extend(x.to_le_bytes())));
                let built = t.build();
                let at = Pose::from_translation(built.as_ref().map_or(Vek::ZERO, |s| s.1));
                shapes.push(built.map(|s| s.0));
                (id, hash(&bytes), at)
            })
            .collect();
        self.sync_parts(w, id, b, want, |i| tiles.get(i).map_or(tag, |t| Tag { layer: t.layer, one_way: t.one_way, ..tag }), |_, _, i| shapes[i].take())
    }

    /// Share the mass over the shapes by volume.
    fn sync_mass(&mut self, w: &World, id: NodeId, b: &mut Body, changed: bool) {
        let mass = w.node(id).f32(n::Rigid::mass);
        if mass == b.mass && !changed {
            return;
        }
        b.mass = mass;
        let parts: Vec<_> = b.parts.iter().filter_map(|p| p.collider).collect();
        let volumes: Vec<f32> = parts.iter().map(|c| self.sim.colliders[*c].volume()).collect();
        let total: f32 = volumes.iter().sum();
        for (c, v) in parts.iter().zip(&volumes) {
            let share = if total > 0.0 { mass * v / total } else { 0.0 };
            if self.sim.colliders[*c].mass() != share {
                self.sim.colliders[*c].set_mass(share);
            }
        }
        let rb = &mut self.sim.bodies[b.handle];
        // Lines and bodies without shapes have no volume; give them the inertia of a small ball.
        let extra = if total > 0.0 { MassProperties::default() } else { small_ball(mass) };
        rb.set_additional_mass_properties(extra, false);
        rb.recompute_mass_properties_from_colliders(&self.sim.colliders);
    }

    fn sync_joint(&mut self, w: &mut World, id: NodeId) {
        use n::Joint as J;
        let old = self.joints.remove(&id);
        if let Some(h) = old.as_ref().and_then(|j| j.handle) {
            // Nothing to do when neither the joint nor its bodies changed.
            let same = |j: &JointRec| w.get_node(id).is_some_and(|n| n.rev <= j.seen) && j.bodies.iter().all(|b| b.is_none() || self.bodies.contains_key(b)) && !is_out(w, id);
            if self.sim.impulse_joints.contains(h) && old.as_ref().is_some_and(same) {
                self.joints.insert(id, old.unwrap());
                return;
            }
            self.sim.remove_impulse_joint(h);
        }
        let Some(n) = w.get_node(id).filter(|_| w.in_tree(id)) else { return };
        let rev = n.rev;
        let own_change = old.as_ref().is_none_or(|j| rev > j.seen);
        let mut rec = JointRec { handle: None, seen: rev, place: 0, bodies: [NodeId::NONE; 2], frames: [Pose::IDENTITY; 2] };
        let mut problem = None;
        for (i, p) in [(0, J::node_a), (1, J::node_b)] {
            let path = n.str(p);
            if path.is_empty() && i == 1 {
                continue;
            }
            match w.find(id, path).filter(|b| !path.is_empty() && self.bodies.get(b).is_some_and(|b| b.kind != Kind::Area)) {
                Some(b) => rec.bodies[i] = b,
                None => problem = Some(format!("{} needs the path of a body, got \"{path}\"", if i == 0 { "node_a" } else { "node_b" })),
            }
        }
        if problem.is_none() && rec.bodies[0] == rec.bodies[1] {
            problem = Some("node_a and node_b are the same body".into());
        }
        if problem.is_some() || is_out(w, id) {
            // A joint that breaks because its body was freed is normal.
            if let (Some(p), true) = (problem, own_change) {
                w.error("physics", id, p);
            }
            self.joints.insert(id, rec);
            return;
        }
        let mut bytes = vec![];
        local(w, id).to_cols_array().iter().for_each(|x| bytes.extend(x.to_le_bytes()));
        n.str(J::kind).bytes().for_each(|c| bytes.push(c));
        rec.place = hash(&bytes);
        // Without a second body, the first one hangs from the world.
        let [a, b] = rec.bodies;
        let ground = *self.ground.get_or_insert_with(|| self.sim.bodies.insert(RigidBodyBuilder::fixed()));
        self.used = true;
        let handle = |id: NodeId| if id.is_none() { ground } else { self.bodies[&id].handle };
        let (first, second) = if b.is_none() { (ground, handle(a)) } else { (handle(a), handle(b)) };
        let (mut at, _) = split(&xform(w, id));
        at.translation /= self.k;
        let (p1, p2) = (*self.sim.bodies[first].position(), *self.sim.bodies[second].position());
        let (mut data, attach) = build_joint(w, id, self.k, at.inverse().transform_point(p2.translation));
        rec.frames = match old {
            Some(o) if o.place == rec.place && o.bodies == rec.bodies => o.frames,
            _ => {
                let axes = Pose::from_rotation(joint_axes(n.str(J::kind)));
                let two = Pose { translation: at.transform_point(attach), ..at };
                [p1.inverse() * at * axes, p2.inverse() * two * axes]
            }
        };
        data.set_local_frame1(rec.frames[0]);
        data.set_local_frame2(rec.frames[1]);
        data.set_contacts_enabled(n.bool(J::collide_connected));
        rec.handle = Some(self.sim.insert_impulse_joint(first, second, data));
        self.joints.insert(id, rec);
    }
}

fn shape_key(w: &World, id: NodeId, scale: Vek) -> u64 {
    let mut bytes = vec![];
    let n = w.node(id);
    SHAPE_PROPS.iter().for_each(|p| n.v(*p).encode(&mut bytes));
    scale.to_array().iter().for_each(|x| bytes.extend(x.to_le_bytes()));
    if let Some(src) = mesh_source(w, id) {
        // Everything but the material counts: which mesh, its size, its place.
        use nodes::{MeshInstance3D as M, Model3D, Node3D};
        let s = w.node(src);
        let own: &[usize] = if s.is(nodes::MultiMeshInstance3D::ID) {
            &[M::mesh, M::size, M::segments, M::mesh_file, M::custom, nodes::MultiMeshInstance3D::instances]
        } else if s.is(M::ID) { &[M::mesh, M::size, M::segments, M::mesh_file, M::custom] } else { &[Model3D::model] };
        for p in own.iter().chain(&[Node3D::position, Node3D::quaternion, Node3D::scale]) {
            s.v(*p).encode(&mut bytes);
        }
        local(w, id).to_cols_array().iter().for_each(|x| bytes.extend(x.to_le_bytes()));
    }
    hash(&bytes)
}
