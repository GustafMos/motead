//! Units of the crowd. Rigged ones need no more from the graphics card than a single character:
//! their joints are worked out here, and units that show the same picture of a move share them.

use crate::faces::Faces;
use crate::meshes::{ModelParts, NodePart};
use crate::scene3d::{rows, Draw, Frustum, MeshInst, Walk};
use mote_core::draw::{shares_look, Placed};
use mote_core::glam::{Mat4, Quat, Vec3, Vec4};
use mote_core::nodes::*;
use mote_core::{NodeId, Value, World};
use mote_model::crowd::{Cast, Key, Shown, Unit};
use mote_model::{bone_of, to_linear, Model};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// What is kept from picture to picture.
#[derive(Default)]
pub struct Crowds {
    pub(crate) troupes: HashMap<NodeId, Troupe>,
    /// Where each unit in view has a bone, by the attachment.
    pub(crate) held: HashMap<NodeId, HashMap<i64, Mat4>>,
    pub(crate) units: Rc<Units>,
    pub(crate) hands: crate::hands::Hands,
    faces: Faces,
}

/// The names of the bones, by skin.
pub fn bones(m: &Model) -> Vec<Vec<&str>> {
    m.skins.iter().map(|s| s.joints.iter().map(|j| m.nodes[*j].name.as_str()).collect()).collect()
}

/// Everyone in this picture, by look: many share one, and a node only asks who has a certain look.
#[derive(Default)]
pub(crate) struct Units {
    pub all: Vec<Placed>,
    looks: Vec<(i64, Vec<u32>)>,
}

impl Units {
    fn new(all: Vec<Placed>) -> Units {
        let mut places: HashMap<i64, usize> = HashMap::new();
        let mut looks: Vec<(i64, Vec<u32>)> = vec![];
        for (i, u) in all.iter().enumerate() {
            let at = *places.entry(u.look).or_insert(looks.len());
            if at == looks.len() {
                looks.push((u.look, vec![]));
            }
            looks[at].1.push(i as u32);
        }
        Units { all, looks }
    }
    fn of(&self, look: i64, mask: i64) -> Vec<&Placed> {
        let mut who: Vec<u32> = self.looks.iter().filter(|(l, _)| shares_look(*l, look, mask)).flat_map(|(_, who)| who).copied().collect();
        who.sort_unstable();
        who.iter().map(|i| &self.all[*i as usize]).collect()
    }
}

/// The units that share a model.
pub(crate) struct Troupe {
    moves: Value,
    grips: Value,
    shape: [f32; 2],
    pub cast: Cast,
    pub shown: HashMap<i64, Shown>,
    pictures: u32,
}

/// Shadows of units just outside still fall into the picture.
const SHADOW: f32 = 12.0;

/// Many skeletons are in centimetres; what hangs on them has the size it has elsewhere.
pub(crate) fn in_metres(bone: Mat4, scale: f32) -> Mat4 {
    let axis = |v: Vec4| v.truncate().normalize_or_zero().extend(0.0) * scale;
    Mat4::from_cols(axis(bone.x_axis), axis(bone.y_axis), axis(bone.z_axis), bone.w_axis)
}

/// How the instances of a node are drawn.
struct Style {
    casts: bool,
    pick: u32,
    /// Error of a simplified mesh, in pixels.
    off: f32,
}

impl Crowds {
    /// Before a picture. A game may dress its people in thousands of nodes, so nothing here is done for each of them.
    pub(crate) fn begin(&mut self, w: &World, alpha: f32) {
        self.units = Rc::new(Units::new(if w.of_type(CrowdInstance3D::ID).is_empty() { vec![] } else { w.units(alpha) }));
        self.faces.begin(w);
        self.troupes.retain(|n, _| w.alive(*n));
        self.hands.begin(w, alpha);
        // Only what is in view now is held.
        self.held.retain(|n, at| {
            let used = !at.is_empty() && w.alive(*n);
            at.clear();
            used
        });
    }
}

/// Far away nobody sees whether a move has 120, 60, 30 or 15 pictures a second.
pub(crate) fn coarse(pixels: f32) -> u32 {
    if pixels > 300.0 { 1 } else if pixels > 120.0 { 2 } else if pixels > 50.0 { 4 } else { 8 }
}

pub(crate) fn unit(u: &Placed) -> Unit {
    Unit { id: u.id, pose: u.custom[2] as i64, age: u.pose_age, walked: u.custom[0], speed: u.custom[1], scale: u.scale }
}

/// The same moves, without looking into them when they are the same map.
fn same_map(a: &Value, b: &Value) -> bool {
    matches!((a, b), (Value::Map(x), Value::Map(y)) if Arc::ptr_eq(x, y)) || a == b
}

impl Walk<'_> {
    pub(crate) fn crowd(&mut self, id: NodeId, x: Mat4, time: f64) {
        let n = self.w.node(id);
        let bias = n.f32(GeometryInstance3D::lod_bias);
        let style = Style {
            casts: n.bool(GeometryInstance3D::cast_shadow),
            pick: self.sh.pick_id(id),
            off: if bias > 0.0 { self.w.settings.render.model_error * self.s.env.coarse / bias } else { 0.0 },
        };
        let on_bone = self.w.get_node(n.parent).filter(|p| p.is(BoneAttachment3D::ID)).filter(|p| self.w.get_node(p.parent).is_some_and(|g| g.is(CrowdInstance3D::ID)));
        // What nobody in view wears costs nothing: neither its file nor its place on the graphics card is needed.
        if on_bone.is_some_and(|b| self.sh.crowds.held.get(&b.id).is_none_or(|at| at.is_empty())) {
            return;
        }
        let all = self.sh.crowds.units.clone();
        let units = all.of(n.i64(CrowdInstance3D::look), n.i64(CrowdInstance3D::look_mask));
        if units.is_empty() {
            return;
        }
        let mut crowds = std::mem::take(&mut self.sh.crowds);
        if let Some(bone) = on_bone {
            let own = self.sh.interp.under(self.w, id, &self.sh.interp.under(self.w, bone.id, &Mat4::IDENTITY));
            let at = crowds.held.get(&bone.id);
            let placed = units.iter().filter_map(|u| Some((*u, *at?.get(&u.id)? * own))).collect();
            self.still(id, &style, placed);
        } else {
            let view = Frustum::new(self.s.cam.view_proj);
            let placed = units.iter().filter(|u| view.sees(x.transform_point3(u.position), SHADOW)).map(|u| (*u, x * Mat4::from_scale_rotation_translation(Vec3::splat(u.scale), Quat::from_rotation_y(u.yaw), u.position))).collect::<Vec<_>>();
            match (placed.is_empty(), n.str(CrowdInstance3D::model).is_empty()) {
                (true, _) => {}
                (false, true) => self.still(id, &style, placed),
                (false, false) => self.troupe(id, &style, placed, time, &mut crowds),
            }
        }
        self.sh.crowds = crowds;
    }

    /// A mesh for each unit.
    fn still(&mut self, id: NodeId, style: &Style, units: Vec<(&Placed, Mat4)>) {
        let parts = self.meshes.of_node(self.w, self.sh, id);
        for (u, m) in units {
            let tint = to_linear(u.color);
            parts.iter().for_each(|p| self.part(p, u, m, tint, style, None));
        }
    }

    /// A rigged model for each unit.
    fn troupe(&mut self, id: NodeId, style: &Style, units: Vec<(&Placed, Mat4)>, time: f64, crowds: &mut Crowds) {
        let Some((model, parts)) = self.meshes.of_model(self.w, self.sh, id, CrowdInstance3D::model) else { return };
        let n = self.w.node(id);
        let simple = if n.str(CrowdInstance3D::far_model).is_empty() { None } else { self.version(id, &model, CrowdInstance3D::far_model) };
        let far_pixels = n.f32(CrowdInstance3D::far_pixels);
        // Loaded only once somebody is that large.
        let close_pixels = if n.str(CrowdInstance3D::close_model).is_empty() { f32::MAX } else { n.f32(CrowdInstance3D::close_pixels) };
        let view = Frustum::new(self.s.cam.view_proj);
        let mut fine: Option<Option<ModelParts>> = None;
        let portrait_pixels = if n.str(CrowdInstance3D::portrait_model).is_empty() { f32::MAX } else { n.f32(CrowdInstance3D::portrait_pixels) };
        self.enlist(id, &model, crowds);
        let things = self.held_by_hand(id);
        let t = crowds.troupes.get_mut(&id).expect("just added");
        t.pictures += 1;
        if t.pictures.is_multiple_of(256) {
            t.shown.retain(|_, s| time - s.seen() < 1.0);
        }

        // Rigid parts need the place of their node, attachments that of their bone.
        let rigid: Vec<usize> = model.order.iter().copied().filter(|i| model.nodes[*i].mesh.is_some()).collect();
        let mut tracked = rigid.clone();
        let mut bones = vec![];
        for c in n.children.iter().filter(|c| self.w.node(**c).is(BoneAttachment3D::ID)) {
            match bone_of(self.w, &model, *c) {
                Ok((b, on)) => {
                    bones.push((*c, tracked.len(), on));
                    tracked.push(b);
                }
                Err(e) => self.sh.error(*c, e),
            }
        }
        t.cast.track(tracked);

        let tint = n.str(CrowdInstance3D::tint);
        let takes = |name: &str| tint.is_empty() || tint.split(',').any(|t| t.trim() == name);
        let fade = n.f32(CrowdInstance3D::blend_time);
        let size = n.f32(CrowdInstance3D::model_scale);
        let height = (model.max - model.min).max_element() * size;
        // Limbs swing out of the resting shape.
        let (center, radius) = ((model.min + model.max) / 2.0, model.min.distance(model.max) / 2.0 * 1.6 * size);
        let mut first_joint: HashMap<(Key, u64), u32> = HashMap::new();
        let mut reaching = vec![];
        for (u, m) in units {
            let m = m * t.cast.turn;
            let middle = m.transform_point3(center);
            let pixels = self.s.cam.pixels_per_metre(middle) * height * u.scale;
            let mut last = t.shown.remove(&u.id);
            let new = last.as_ref().is_none_or(|l| time - l.seen() > 0.5);
            let (key, more) = t.cast.show(&unit(u), &mut last, time, coarse(pixels), fade);
            t.shown.extend(last.map(|l| (u.id, l)));
            let hands = pixels > crate::hands::PIXELS && crowds.hands.moves(u, &things);
            let (first, baked);
            if let Some((to, k)) = more {
                baked = std::rc::Rc::new(t.cast.between(key, to, k));
                first = self.s.joints.len() as u32;
                self.s.joints.extend(&baked.joints);
                t.cast.close(u.look, &mut self.s.joints[first as usize..]);
            } else {
                baked = t.cast.pose(key);
                // Others in the same pose have their hands elsewhere.
                first = if hands { None } else { first_joint.get(&(key, t.cast.holds(u.look))).copied() }.unwrap_or_else(|| {
                    let at = self.s.joints.len() as u32;
                    self.s.joints.extend(&baked.joints);
                    t.cast.close(u.look, &mut self.s.joints[at as usize..]);
                    at
                });
                if !hands {
                    first_joint.insert((key, t.cast.holds(u.look)), first);
                }
            }
            for (c, i, on) in &bones {
                crowds.held.entry(*c).or_default().insert(u.id, in_metres(m * baked.nodes[*i] * *on, u.scale));
            }
            if hands {
                reaching.push(crate::hands::Reaching { unit: u, m, first: first as usize, joints: baked.joints.len(), new, close: pixels > close_pixels });
            }
            let color = to_linear(u.color);
            if pixels > portrait_pixels && view.sees(middle, radius * u.scale) && crowds.faces.takes(u.id) {
                if let Some((head, parts)) = self.face(&mut crowds.faces, id, (u.id, u.feeling), &model, time) {
                    for node in head.order.iter().map(|i| &head.nodes[*i]) {
                        let (Some(mesh), Some(s)) = (node.mesh, node.skin) else { continue };
                        for (p, part) in parts[mesh].iter().zip(&head.meshes[mesh].parts) {
                            let tint = if takes(&part.material.name) { color } else { Vec4::ONE };
                            self.part(p, u, m, tint, &Style { casts: style.casts && node.casts, ..*style }, Some((first + t.cast.skins[s] * 3, middle, radius * u.scale)));
                        }
                    }
                    continue;
                }
            }
            let parts = if pixels > close_pixels {
                fine.get_or_insert_with(|| self.version(id, &model, CrowdInstance3D::close_model)).as_ref()
            } else {
                simple.as_ref().filter(|_| pixels < far_pixels)
            }.unwrap_or(&parts);
            for (i, node) in rigid.iter().enumerate() {
                let node = &model.nodes[*node];
                let mesh = node.mesh.expect("filtered");
                for (p, part) in parts[mesh].iter().zip(&model.meshes[mesh].parts) {
                    let tint = if takes(&part.material.name) { color } else { Vec4::ONE };
                    let skin = node.skin.filter(|_| p.skinned).map(|s| (first + t.cast.skins[s] * 3, middle, radius * u.scale));
                    // A skin already places its vertices in the model.
                    let m = if node.skin.is_some() { m } else { m * baked.nodes[i] };
                    self.part(p, u, m, tint, style, skin);
                }
            }
        }
        for r in reaching {
            self.reach(id, &r, &things, time, crowds);
        }
    }

    /// Has the moves of a node ready.
    pub(crate) fn enlist(&mut self, id: NodeId, model: &Arc<Model>, crowds: &mut Crowds) {
        let n = self.w.node(id);
        let (moves, grips, shape) = (n.v(CrowdInstance3D::moves), n.v(CrowdInstance3D::grips), [n.f32(CrowdInstance3D::model_turn), n.f32(CrowdInstance3D::model_scale)]);
        let same = crowds.troupes.get(&id).is_some_and(|t| Arc::ptr_eq(&t.cast.model, model) && t.shape == shape && same_map(&t.moves, moves) && same_map(&t.grips, grips));
        if !same {
            let (mut cast, mut problems) = Cast::new(model.clone(), moves, shape[0], shape[1]);
            problems.extend(cast.hold(grips));
            problems.into_iter().for_each(|p| self.sh.error(id, p));
            crowds.troupes.insert(id, Troupe { moves: moves.clone(), grips: grips.clone(), shape, cast, shown: HashMap::new(), pictures: 0 });
        }
    }

    /// The parts of the version for far away or close by. It is moved by the joints of the full one, so it has to be built alike.
    fn version(&mut self, id: NodeId, full: &Model, which: usize) -> Option<ModelParts> {
        let (far, parts) = self.meshes.of_model(self.w, self.sh, id, which)?;
        let shapes = |m: &Model| m.meshes.iter().map(|m| m.parts.len()).collect::<Vec<_>>();
        if bones(&far) == bones(full) && shapes(&far) == shapes(full) {
            return Some(parts);
        }
        self.sh.error(id, format!("{} needs the bones, meshes and materials of model", if which == CrowdInstance3D::far_model { "far_model" } else { "close_model" }));
        None
    }

    /// `skin`: first texel of the joints, and a ball around the whole unit.
    fn part(&mut self, p: &NodePart, u: &Placed, m: Mat4, tint: Vec4, style: &Style, skin: Option<(u32, Vec3, f32)>) {
        let scale = m.x_axis.length().max(m.y_axis.length()).max(m.z_axis.length());
        for (i, c) in p.chunks.iter().enumerate() {
            let own = (m.transform_point3(c.center), c.radius * scale * 1.3);
            let (center, radius) = skin.map_or(own, |s| (s.1, s.2));
            let metres = self.s.cam.allows(center, c.radius * scale, style.off);
            self.s.draws.push(Draw {
                inst: MeshInst {
                    m: rows(m), albedo: (p.albedo * tint).into(), emission: p.emission.extend(p.metallic).into(),
                    more: [p.roughness, u.custom[0], u.custom[1], u.custom[2]], ids: [style.pick, skin.map_or(0, |s| s.0), u.custom[3].to_bits(), 0],
                },
                many: None,
                mesh: p.mesh,
                material: p.material,
                center,
                radius,
                skinned: skin.is_some(),
                mirrored: false,
                casts: style.casts,
                unseen: false,
                fixed: false,
                depth: (center - self.s.cam.pos).dot(self.s.cam.forward),
                part: c.simplest(metres / scale), chunk: i as u32, scale, off: metres,
            });
        }
    }
}
