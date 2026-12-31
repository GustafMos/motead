//! Hands of units that lie on somebody or something: `crowd.touch`, `crowd.reach` and the `hands` of a thing that hangs on a
//! bone. The solver is in `mote_model::touch`; here it gets those who touch each other, as they are in this picture.

use crate::crowd3d::{coarse, in_metres, unit, Crowds};
use crate::scene3d::Walk;
use mote_core::draw::{shares_look, Placed, Touch, TouchOn, Watch, HANDS};
use mote_core::glam::{Mat4, Quat, Vec3};
use mote_core::nodes::*;
use mote_core::{NodeId, Value, World};
use mote_model::touch::{Aim, Arm, Around, Body, Gaze, Grasp, Hand, Head, Joints, Patch, Spot};
use mote_model::Model;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// People lower than this in the picture keep the hands where their move has them: nobody sees the difference.
pub(crate) const PIXELS: f32 = 60.0;
/// Seconds in which a hand comes and goes, and how fast an elbow turns, in radians a second.
const COMES: f32 = 0.3;
const ELBOW: f32 = 5.0;
/// Fingers are closed for ways this far apart, and mixed between them.
const WAYS: f32 = 24.0;

/// A hand that touched something in the last picture, for `Renderer::hands`.
#[derive(Clone, Debug)]
pub struct Contact {
    pub unit: i64,
    pub hand: &'static str,
    /// `unit 7 LeftWaist`, `harmonica` or `point`; empty for the other hand of the same person, which is as the move has it.
    pub on: String,
    /// How much of the way to its place the hand is, 0 to 1.
    pub weight: f32,
    /// Metres that the arm is too short.
    pub short: f32,
    /// Metres that the arm is inside a trunk at its worst place.
    pub arm_inside: f32,
    /// For the palm and each finger the distance of the nearest point to the surface, and how deep the deepest is inside, in metres.
    pub parts: Vec<(&'static str, f32, f32)>,
    /// The angles of the arm.
    pub joints: Joints,
}

#[derive(Default)]
pub(crate) struct Hands {
    touches: HashMap<i64, [Option<Touch>; 2]>,
    watches: HashMap<i64, Watch>,
    heads: Vec<(Arc<Model>, Option<Rc<Head>>)>,
    /// Where heads look that turn, and when they were last seen.
    gazes: HashMap<i64, (Gaze, f64)>,
    arms: HashMap<(i64, usize), State>,
    folk: Vec<(Arc<Model>, Option<Rc<Folk>>)>,
    /// The node that draws the body of a unit.
    worn: HashMap<i64, NodeId>,
    /// How many hands were laid anew in this picture.
    laid: u32,
    pub measures: bool,
    pub contacts: Vec<Contact>,
}

/// What stays the same about everybody with one model.
struct Folk {
    body: Body,
    hands: [Option<(Hand, Arm)>; 2],
    /// Places that hands were laid on already.
    spots: RefCell<HashMap<String, Spot>>,
}

impl Folk {
    fn spot(&self, name: &str) -> Result<Spot, String> {
        if let Some(s) = self.spots.borrow().get(name) {
            return Ok(s.clone());
        }
        let s = self.body.spot(name)?;
        self.spots.borrow_mut().insert(name.into(), s.clone());
        Ok(s)
    }
}

/// What a hand lies on, and how.
struct Laid {
    on: TouchOn,
    /// For a thing that is held.
    thing: Option<NodeId>,
    /// Its `hands`, which may be changed while one looks at it.
    how: Value,
    /// How far before the middle of the palm the place is, in metres of the thing.
    ahead: f32,
    /// Where thumb and forefinger press on something that is held between them, in the frame of the spot.
    pinch: Option<([Vec3; 2], bool)>,
    /// The place that is within reach.
    place: String,
    /// The bodies between which this was worked out.
    models: [usize; 2],
    fingers: Vec3,
    spot: Spot,
    patch: Patch,
    size: f32,
    held: Option<Held>,
    /// How far the fingers are turned on the surface from where they were wanted, so that the wrist can do it.
    turned: Option<f32>,
    grasps: HashMap<i32, Grasp>,
}

struct State {
    laid: Laid,
    weight: f32,
    swivel: Option<f32>,
    seen: f64,
}

/// Somebody in the picture whose arms are moved.
pub(crate) struct Reaching<'a> {
    pub unit: &'a Placed,
    /// From the model to the picture.
    pub m: Mat4,
    /// Rows of the joints in the picture, and how many.
    pub first: usize,
    pub joints: usize,
    /// Was not in the last picture.
    pub new: bool,
    /// Drawn with the finer model.
    pub close: bool,
}

/// A thing on a bone that says where the hands lie on it.
pub(crate) struct Thing {
    node: NodeId,
    bone: NodeId,
    look: i64,
    mask: i64,
    hands: Value,
}

/// Within a map a scene file and an agent have lists, and a script has vectors.
fn vec(v: Option<&Value>) -> Vec3 {
    match v {
        Some(Value::List(l)) => Vec3::from_array([0, 1, 2].map(|i| l.get(i).map_or(0.0, Value::as_f32))),
        v => v.map_or(Vec3::ZERO, Value::as_vec3),
    }
}

impl Thing {
    fn holds(&self, u: &Placed, side: usize) -> bool {
        shares_look(u.look, self.look, self.mask) && self.hand(side).is_some_and(|h| h.get("poses").is_none_or(|p| p.as_list().iter().any(|p| p.as_i64() == u.custom[2] as i64)))
    }
    fn hand(&self, side: usize) -> Option<&std::collections::BTreeMap<String, Value>> {
        self.hands.as_map()?.get(HANDS[side])?.as_map()
    }
}

impl Hands {
    pub fn begin(&mut self, w: &World, alpha: f32) {
        self.touches.clear();
        for t in w.touches(alpha) {
            let side = t.hand as usize & 1;
            let unit = t.unit;
            self.touches.entry(unit).or_default()[side] = Some(t);
        }
        self.watches = w.watches().into_iter().collect();
        self.heads.retain(|(m, h)| Arc::strong_count(m) > 1 + h.is_some() as usize);
        self.contacts.clear();
        self.laid = 0;
        self.folk.retain(|(m, f)| f.as_ref().map_or(Arc::strong_count(m) > 1, |_| Arc::strong_count(m) > 2));
        if self.worn.len() > 4096 {
            self.worn.clear();
            self.gazes.clear();
        }
    }

    /// Whether the arms of this one are moved in this picture.
    pub fn moves(&self, u: &Placed, things: &[Thing]) -> bool {
        self.watches.contains_key(&u.id) || self.gazes.contains_key(&u.id) || self.lays(u, things)
    }

    fn lays(&self, u: &Placed, things: &[Thing]) -> bool {
        self.touches.contains_key(&u.id) || (0..2).any(|s| self.arms.contains_key(&(u.id, s)) || things.iter().any(|t| t.holds(u, s)))
    }

    fn head(&mut self, model: &Arc<Model>) -> Option<Rc<Head>> {
        if let Some(h) = self.heads.iter().find(|h| Arc::ptr_eq(&h.0, model)) {
            return h.1.clone();
        }
        let head = Head::new(model).map(Rc::new);
        self.heads.push((model.clone(), head.clone()));
        head
    }

    fn folk(&mut self, model: &Arc<Model>) -> Option<Rc<Folk>> {
        if let Some(f) = self.folk.iter().find(|f| Arc::ptr_eq(&f.0, model)) {
            return f.1.clone();
        }
        let folk = Body::new(model).map(|body| {
            let hands = [0, 1].map(|s| Some((Hand::new(&body, s)?, Arm::new(&body, s)?)));
            Rc::new(Folk { body, hands, spots: Default::default() })
        });
        self.folk.push((model.clone(), folk.clone()));
        folk
    }
}

fn key(m: &Arc<Model>) -> usize {
    Arc::as_ptr(m) as usize
}

/// Another one's body in this picture.
struct Other {
    model: Arc<Model>,
    folk: Rc<Folk>,
    rows: Vec<[f32; 4]>,
    m: Mat4,
}

impl Laid {
    /// The grasp for fingers that point `along` in the frame of the spot.
    fn grasp(&mut self, hand: &Hand, along: Vec3) -> Grasp {
        if let Some((ends, flat)) = self.pinch {
            return self.grasps.entry(0).or_insert_with(|| hand.pinch(&self.patch, ends, self.size, flat)).clone();
        }
        let at = along.z.atan2(along.x) / std::f32::consts::TAU * WAYS;
        let (a, k) = (at.floor(), at - at.floor());
        let mut one = |i: f32| {
            let i = (i as i32).rem_euclid(WAYS as i32);
            let turn = i as f32 / WAYS * std::f32::consts::TAU;
            self.grasps.entry(i).or_insert_with(|| hand.lay(&self.patch, Vec3::new(turn.cos(), 0.0, turn.sin()), self.size, self.ahead * self.size, self.held.is_some())).clone()
        };
        let (a, b) = (one(a), one(a + 1.0));
        a.mix(&b, k)
    }
}

impl Walk<'_> {
    /// Things on the bones of a crowd that want hands on them.
    pub(crate) fn held_by_hand(&self, id: NodeId) -> Vec<Thing> {
        let mut out = vec![];
        for bone in self.w.node(id).children.iter().filter(|c| self.w.node(**c).is(BoneAttachment3D::ID)) {
            for node in &self.w.node(*bone).children {
                let n = self.w.node(*node);
                if n.is(CrowdInstance3D::ID) && n.v(CrowdInstance3D::hands).as_map().is_some_and(|m| !m.is_empty()) {
                    out.push(Thing { node: *node, bone: *bone, look: n.i64(CrowdInstance3D::look), mask: n.i64(CrowdInstance3D::look_mask), hands: n.v(CrowdInstance3D::hands).clone() });
                }
            }
        }
        out
    }

    /// The model that somebody is drawn with: the finer one near the camera.
    fn drawn(&mut self, id: NodeId, close: bool) -> Option<Arc<Model>> {
        let which = if close { CrowdInstance3D::close_model } else { CrowdInstance3D::model };
        self.meshes.of_model(self.w, self.sh, id, which).map(|m| m.0)
    }

    /// The node that draws the body of a unit.
    fn wears(&mut self, id: i64, crowds: &mut Crowds) -> Option<(NodeId, Placed)> {
        let u = crowds.units.all.iter().find(|u| u.id == id)?.clone();
        let wears = |w: &World, n: NodeId| w.get_node(n).is_some_and(|n| n.is(CrowdInstance3D::ID) && !n.str(CrowdInstance3D::model).is_empty() && shares_look(u.look, n.i64(CrowdInstance3D::look), n.i64(CrowdInstance3D::look_mask)));
        let node = match crowds.hands.worn.get(&id).copied().filter(|n| wears(self.w, *n)) {
            Some(n) => n,
            None => self.w.of_type(CrowdInstance3D::ID).into_iter().find(|n| wears(self.w, *n))?,
        };
        crowds.hands.worn.insert(id, node);
        Some((node, u))
    }

    /// A unit in the pose that its move gives it: the model, its place, the joints, the height in pixels, and whether it was not
    /// in the picture before.
    #[allow(clippy::type_complexity)]
    fn posed(&mut self, node: NodeId, u: &Placed, time: f64, crowds: &mut Crowds) -> Option<(Arc<Model>, Mat4, Vec<[f32; 4]>, f32, bool)> {
        let model = self.drawn(node, false)?;
        self.enlist(node, &model, crowds);
        let n = self.w.node(node);
        let place = Mat4::from_translation(-self.s.cam.origin) * self.sh.interp.global3(self.w, node);
        let t = crowds.troupes.get_mut(&node)?;
        let m = place * Mat4::from_scale_rotation_translation(Vec3::splat(u.scale), mote_core::glam::Quat::from_rotation_y(u.yaw), u.position) * t.cast.turn;
        let height = (model.max - model.min).max_element() * n.f32(CrowdInstance3D::model_scale) * u.scale;
        let pixels = self.s.cam.pixels_per_metre(m.transform_point3((model.min + model.max) / 2.0)) * height;
        // Asked once more in the same picture it answers the same, so it may be drawn before or after this.
        let mut last = t.shown.get(&u.id).cloned();
        let new = last.as_ref().is_none_or(|l| time - l.seen() > 0.5);
        let (pose, more) = t.cast.show(&unit(u), &mut last, time, coarse(pixels), n.f32(CrowdInstance3D::blend_time));
        let rows = match more {
            Some((to, k)) => t.cast.between(pose, to, k).joints,
            None => t.cast.pose(pose).joints.clone(),
        };
        Some((model, m, rows, pixels, new))
    }

    /// Another unit as it is in this picture. With `reaches` its own hands are where they shall be too: they take the arms along
    /// on which others lie.
    fn other(&mut self, id: i64, reaches: bool, time: f64, crowds: &mut Crowds) -> Option<Other> {
        let (node, u) = self.wears(id, crowds)?;
        let (model, m, mut rows, pixels, new) = self.posed(node, &u, time, crowds)?;
        let n = self.w.node(node);
        let fine = !n.str(CrowdInstance3D::close_model).is_empty() && pixels > n.f32(CrowdInstance3D::close_pixels);
        let model = if fine { self.drawn(node, true).unwrap_or(model) } else { model };
        if reaches && pixels > PIXELS && crowds.hands.touches.contains_key(&id) {
            let r = Reaching { unit: &u, m, first: 0, joints: rows.len(), new, close: fine };
            self.lay(node, &r, &mut rows, None, time, crowds);
        }
        Some(Other { folk: crowds.hands.folk(&model)?, model, rows, m })
    }

    /// Brings the hands of one unit to where they shall be.
    pub(crate) fn reach(&mut self, id: NodeId, r: &Reaching, things: &[Thing], time: f64, crowds: &mut Crowds) {
        let mut rows = self.s.joints[r.first..r.first + r.joints].to_vec();
        // First the head: an instrument that is blown goes along with it, and then the hands on it.
        self.look(id, r, &mut rows, time, crowds);
        if crowds.hands.lays(r.unit, things) {
            self.lay(id, r, &mut rows, Some(things), time, crowds);
        }
        self.s.joints[r.first..r.first + r.joints].copy_from_slice(&rows);
    }

    /// Turns the head of one unit to whom it watches.
    fn look(&mut self, id: NodeId, r: &Reaching, rows: &mut [[f32; 4]], time: f64, crowds: &mut Crowds) {
        let watch = crowds.hands.watches.get(&r.unit.id).copied();
        let last = crowds.hands.gazes.remove(&r.unit.id).filter(|g| (0.0..0.5).contains(&(time - g.1)));
        if watch.is_none() && last.is_none() {
            return;
        }
        let Some(model) = self.drawn(id, false) else { return };
        let Some(head) = crowds.hands.head(&model) else { return };
        let back = r.m.inverse();
        let point = match watch {
            Some(Watch::Point(p)) => Some(p - self.s.cam.origin),
            Some(Watch::Unit(o)) => self.eyes(o, time, crowds),
            None => None,
        };
        let own = head.now(rows);
        let to = point.and_then(|p| head.at(rows, back.transform_point3(p)));
        let now = match last {
            Some((g, seen)) => g.toward(&to.unwrap_or(own), (time - seen) as f32),
            None if r.new => to.unwrap_or(own),
            None => own.toward(&to.unwrap_or(own), 1.0 / 60.0),
        };
        if to.is_none() && now.distance(&own) < 0.01 {
            return;
        }
        crowds.hands.gazes.insert(r.unit.id, (now, time));
        let moved = head.turn(rows, &now);
        for c in self.w.node(id).children.iter().filter(|c| self.w.node(**c).is(BoneAttachment3D::ID)) {
            let Some(at) = crowds.held.get_mut(c).and_then(|h| h.get_mut(&r.unit.id)) else { continue };
            let Ok((node, _)) = mote_model::bone_of(self.w, &model, *c) else { continue };
            if let Some(k) = head.carrier(node) {
                *at = in_metres(r.m * moved[k] * back * *at, r.unit.scale);
            }
        }
    }

    /// Where the eyes of a unit are in the picture.
    fn eyes(&mut self, id: i64, time: f64, crowds: &mut Crowds) -> Option<Vec3> {
        let (node, u) = self.wears(id, crowds)?;
        let (model, m, rows, ..) = self.posed(node, &u, time, crowds)?;
        Some(match crowds.hands.head(&model) {
            Some(h) => m.transform_point3(h.eyes(&rows)),
            // An animal, or what is no person.
            None => m.transform_point3((model.min + model.max) / 2.0),
        })
    }

    /// `things`: what the unit holds. Without them this is only a look ahead at somebody for the sake of another one: nothing is
    /// remembered of it.
    fn lay(&mut self, id: NodeId, r: &Reaching, joints: &mut [[f32; 4]], things: Option<&[Thing]>, time: f64, crowds: &mut Crowds) {
        let (keeps, things) = (things.is_some(), things.unwrap_or_default());
        let Some(base) = self.drawn(id, false) else { return };
        let model = if r.close { self.drawn(id, true).unwrap_or(base.clone()) } else { base };
        let Some(folk) = crowds.hands.folk(&model) else {
            self.sh.error(id, "hands: only a person with a skeleton and a skin can touch something".into());
            return;
        };
        let back = r.m.inverse();
        let touches = crowds.hands.touches.get(&r.unit.id).cloned().unwrap_or_default();
        // First what lies on others, then what is held: a tool in one hand goes along with it.
        let mut wants: Vec<(usize, TouchOn, Option<&Thing>, Vec3)> = vec![];
        for (side, t) in touches.into_iter().enumerate() {
            if let Some(t) = t {
                wants.push((side, t.on, None, t.fingers));
            }
        }
        for t in things {
            for side in 0..2 {
                if t.holds(r.unit, side) && !wants.iter().any(|w| w.0 == side) {
                    wants.push((side, TouchOn::Point(Vec3::ZERO, Vec3::Y), Some(t), vec(t.hand(side).and_then(|h| h.get("fingers")))));
                }
            }
        }
        for side in 0..2 {
            let Some((hand, arm)) = &folk.hands[side] else { continue };
            let want = wants.iter().find(|w| w.0 == side);
            let mut state = crowds.hands.arms.remove(&(r.unit.id, side)).filter(|s| (0.0..0.5).contains(&(time - s.seen)));
            let was = state.as_ref().map(|s| (s.weight, s.swivel, s.seen));
            let dt = state.as_ref().map_or(0.0, |s| (time - s.seen) as f32);
            let thing_of = |w: &(usize, TouchOn, Option<&Thing>, Vec3)| w.2.map(|t| t.node);
            let same = |s: &State, w: &(usize, TouchOn, Option<&Thing>, Vec3)| s.laid.thing == thing_of(w) && w.2.is_none_or(|t| t.hands == s.laid.how) && match (&s.laid.on, &w.1) {
                (TouchOn::Unit(a, p), TouchOn::Unit(b, q)) => a == b && p == q,
                (TouchOn::Point(..), TouchOn::Point(..)) => true,
                _ => false,
            };
            // Another place: first off the old one.
            let leaves = state.as_ref().is_some_and(|s| s.weight > 0.02 && want.is_none_or(|w| !same(s, w)));
            let (on, thing, fingers) = match (&state, want) {
                (Some(s), _) if leaves => (s.laid.on.clone(), s.laid.thing, s.laid.fingers),
                (_, Some(w)) => (w.1.clone(), thing_of(w), w.3),
                _ => {
                    if keeps && crowds.hands.measures {
                        crowds.hands.contacts.push(Contact { unit: r.unit.id, hand: HANDS[side], on: String::new(), weight: 0.0, short: 0.0, arm_inside: 0.0, parts: vec![], joints: arm.joints(&folk.body, hand, joints) });
                    }
                    continue;
                }
            };
            let thing = thing.and_then(|n| things.iter().find(|t| t.node == n));

            // Where it is now, in the space of the one who reaches.
            let other = match &on {
                TouchOn::Unit(o, _) => match self.other(*o, keeps, time, crowds) {
                    Some(o) => Some(o),
                    None => continue,
                },
                _ => None,
            };
            let to_other = other.as_ref().map(|o| back * o.m);
            let models = [key(&model), other.as_ref().map_or(0, |o| key(&o.model))];
            let rows = &*joints;
            let own = thing.map(|t| {
                let at = crowds.held.get(&t.bone).and_then(|h| h.get(&r.unit.id)).copied().unwrap_or(r.m);
                back * at * self.sh.interp.under(self.w, t.node, &self.sh.interp.under(self.w, t.bone, &Mat4::IDENTITY))
            });
            let mut keep = state.as_ref().is_some_and(|s| s.laid.models == models && (leaves || want.is_some_and(|w| same(s, w))));
            if let (true, Some(s), Some(o), Some(to)) = (keep, &state, &other, to_other) {
                // Too far by now for the place it had: perhaps another one is nearer.
                keep = Body::nearer(&s.laid.place).is_none() || arm.reaches(&folk.body, rows, to * s.laid.spot.now(&o.rows));
            }
            // To lay a hand takes some milliseconds: of those who are in the picture already one after the other.
            if !keep && !r.new && crowds.hands.laid > 0 && !crowds.hands.measures {
                keep = state.as_ref().is_some_and(|s| leaves || want.is_some_and(|w| same(s, w)));
                if !keep {
                    continue;
                }
            }
            crowds.hands.laid += !keep as u32;
            let mut pinch = None;
            let laid = if keep {
                state.as_mut().map(|s| std::mem::replace(&mut s.laid, Laid::none()))
            } else {
                let made = match (&on, &other, thing) {
                    (TouchOn::Unit(_, place), Some(o), _) => {
                        let to = to_other.expect("with the other");
                        let mut place = place.to_string();
                        loop {
                            match o.folk.spot(&place) {
                                Ok(spot) => {
                                    let now = spot.now(&o.rows);
                                    match Body::nearer(&place).filter(|_| !arm.reaches(&folk.body, rows, to * now)) {
                                        Some(n) => place = n,
                                        None => break Ok((o.folk.body.patch(&o.rows, now), spot, place, to.x_axis.truncate().length())),
                                    }
                                }
                                Err(e) => break Err(e),
                            }
                        }
                    }
                    (_, _, Some(t)) => {
                        let h = t.hand(side);
                        mote_model::node_parts(self.w, t.node).and_then(|parts| {
                            let meshes: Vec<&mote_model::Mesh> = parts.iter().map(|p| &*p.mesh).collect();
                            let size = own.map_or(1.0, |m| m.x_axis.truncate().length());
                            let of = |k: &str| vec(h.and_then(|h| h.get(k)));
                            if h.is_some_and(|h| h.contains_key("pinch")) {
                                let (spot, patch, ends) = Spot::pinched(&meshes, of("at"), of("pinch"), of("from"), fingers).ok_or_else(|| format!("hands: {} has nothing of the mesh between thumb and forefinger. `at` is a point inside of the thing, in the metres of the mesh, and `pinch` the way from the thumb to the forefinger", HANDS[side]))?;
                                pinch = Some((ends, h.and_then(|h| h.get("flat")).is_some_and(|v| matches!(v, Value::Bool(true)))));
                                return Ok((patch, spot, String::new(), size));
                            }
                            let from = match h.and_then(|h| h.get("around")) {
                                // From any side, `Stick` turns it.
                                a @ Some(_) => vec(a).try_normalize().unwrap_or(Vec3::Y).any_orthonormal_vector(),
                                None => of("from"),
                            };
                            let (spot, patch) = Spot::on_mesh(&meshes, vec(h.and_then(|h| h.get("at"))), from).ok_or_else(|| format!("hands: {} meets nothing of the mesh when it comes from {from} to `at`. Both are in the metres of the mesh, and `from` is the side it comes from", HANDS[side]))?;
                            Ok((patch, spot, String::new(), size))
                        })
                    }
                    _ => {
                        let (spot, patch) = Spot::flat(Vec3::ZERO, Vec3::Y);
                        Ok((patch, spot, String::new(), back.x_axis.truncate().length()))
                    }
                };
                match made {
                    Ok((patch, spot, place, size)) => Some(Laid { on: on.clone(), thing: thing.map(|t| t.node), how: thing.map_or(Value::Nil, |t| t.hands.clone()), ahead: thing.and_then(|t| t.hand(side)?.get("ahead")).map_or(0.0, Value::as_f32), pinch, place, models, fingers, spot, patch, size, held: None, turned: None, grasps: HashMap::new() }),
                    Err(e) => {
                        self.sh.error(thing.map_or(id, |t| t.node), e);
                        None
                    }
                }
            };
            let Some(mut laid) = laid else { continue };
            (laid.on, laid.fingers) = (on, fingers);
            let world = Mat4::from_translation(-self.s.cam.origin);
            let round = thing.and_then(|t| t.hand(side)).and_then(|h| h.get("around")).map(|a| vec(Some(a))).filter(|a| a.length_squared() > 1e-9);
            let (now, wish) = match (&laid.on, &other, own) {
                (_, Some(o), _) => (to_other.expect("with the other") * laid.spot.now(&o.rows), to_other.expect("with the other").transform_vector3(o.folk.body.facing(&o.rows, fingers))),
                (_, _, Some(m)) => match (round, vec(thing.and_then(|t| t.hand(side)).and_then(|h| h.get("at")))) {
                    (Some(axis), at) => {
                        let slide = thing.and_then(|t| t.hand(side)).and_then(|h| h.get("slide")).map_or((0.0, 0.0), |s| (s.as_list().first().map_or(0.0, Value::as_f32), s.as_list().get(1).map_or(0.0, Value::as_f32)));
                        let stick = Stick { spot: m * laid.spot.frame, at: m.transform_point3(at), axis: m.transform_vector3(axis.normalize()), slide, from: thing.and_then(|t| t.hand(side)?.get("side")).and_then(|f| vec(Some(f)).reject_from(m.transform_vector3(axis)).try_normalize()) };
                        let best = stick.best(arm.hand_now(&folk.body, hand, rows), laid.held, |wrist| arm.beyond(&folk.body, rows, Mat4::from_translation(wrist)), |hand| arm.strain(&folk.body, rows, hand), folk.body.metre);
                        let held = laid.held.map_or(best, |h| h.toward(&best, dt));
                        laid.held = Some(held);
                        stick.spot(&held)
                    }
                    _ => (m * laid.spot.frame, m.transform_vector3(fingers)),
                },
                (TouchOn::Point(at, out), ..) => (back * world * Spot::flat(*at, *out).0.frame, back.transform_vector3(fingers)),
                _ => continue,
            };
            let mut around = vec![Around::new(&folk.body, rows, Mat4::IDENTITY)];
            if let (Some(o), Some(m)) = (&other, to_other) {
                around.push(Around::new(&o.folk.body, &o.rows, m.inverse()));
            }
            let along = if laid.pinch.is_some() { Vec3::X } else { arm.along(&folk.body, rows, now, (wish.length_squared() > 1e-8).then_some(wish)) };
            let mut grasp = laid.grasp(hand, along);
            let mut to = hand.at(now, along, &grasp, 1.0);
            if laid.pinch.is_none() {
                // Around a handle the fingers may lie a little slanted.
                let most = if round.is_some() { 0.45 } else { 0.9 };
                let turned = *laid.turned.get_or_insert_with(|| arm.eases(&folk.body, hand, rows, now, to, most, &around));
                if turned != 0.0 {
                    let along = Quat::from_rotation_y(turned) * along;
                    grasp = laid.grasp(hand, along);
                    to = hand.at(now, along, &grasp, 1.0);
                }
            }

            // Comes and goes softly, and lets go of what is out of reach.
            let before = state.as_ref().map(|s| s.weight);
            let toward = if leaves || want.is_none() { 0.0 } else { 1.0 };
            let weight = match before {
                Some(b) => b + (toward - b).clamp(-dt / COMES, dt / COMES),
                None if r.new => toward,
                None => 0.0,
            };
            let far = arm.beyond(&folk.body, rows, to);
            let ease = |k: f32| k * k * (3.0 - 2.0 * k);
            let used = ease(weight) * (1.0 - ease(((far - 0.04) / 0.16).clamp(0.0, 1.0)));
            let swivel = state.as_ref().and_then(|s| s.swivel);
            let closed = folk.body.hand_joint(side).is_some_and(|j| crowds.troupes.get(&id).is_some_and(|t| t.cast.is_closed(r.unit.look, j)));
            // Unless what is held goes along with the shoulder.
            let leans = thing.is_none_or(|t| !self.w.node(t.bone).str(BoneAttachment3D::bone_name).contains("Shoulder"));
            if used < 0.02 {
                // Off the handle it may come back in another way.
                laid.held = None;
            }
            let aim = Aim { at: to, grasp: (!closed).then_some(&grasp), weight: used, last: swivel.map(|s| (s, ELBOW * dt)), leans };
            let bent = arm.solve(&folk.body, hand, joints, &aim, &around);

            if !keeps {
                if let Some((weight, swivel, seen)) = was {
                    crowds.hands.arms.insert((r.unit.id, side), State { laid, weight, swivel, seen });
                }
                continue;
            }

            // What hangs on the arm goes along.
            for c in self.w.node(id).children.iter().filter(|c| self.w.node(**c).is(BoneAttachment3D::ID)) {
                let Some(at) = crowds.held.get_mut(c).and_then(|h| h.get_mut(&r.unit.id)) else { continue };
                let Ok((node, _)) = mote_model::bone_of(self.w, &model, *c) else { continue };
                if let Some((_, d)) = folk.body.carrier(node).and_then(|b| bent.moved.iter().find(|m| m.0 == b)) {
                    *at = in_metres(r.m * *d * back * *at, r.unit.scale);
                }
            }
            if crowds.hands.measures && used > 0.0 {
                let patch = match &other {
                    Some(o) => o.folk.body.whole(&o.rows, laid.spot.now(&o.rows)),
                    None => laid.patch.clone(),
                };
                let on = match (&laid.on, thing) {
                    (_, Some(t)) => self.w.node(t.node).name.to_string(),
                    (TouchOn::Unit(o, _), _) => format!("unit {o} {}", laid.place),
                    _ => "point".into(),
                };
                let size = r.m.x_axis.truncate().length();
                let parts = folk.body.measured(joints, side, now.inverse(), &patch).into_iter().map(|(n, a, b)| (n, a * size, b * size)).collect();
                crowds.hands.contacts.push(Contact { unit: r.unit.id, hand: HANDS[side], on, weight: used, short: bent.short * size, arm_inside: bent.inside * size, parts, joints: arm.joints(&folk.body, hand, joints) });
            }
            if weight > 0.0 || want.is_some() {
                crowds.hands.arms.insert((r.unit.id, side), State { laid, weight, swivel: Some(bent.swivel), seen: time });
            }
        }
    }
}

/// A handle, in the space of the one who holds it.
struct Stick {
    spot: Mat4,
    at: Vec3,
    /// As long as a metre of the thing.
    axis: Vec3,
    slide: (f32, f32),
    /// The side of it from which the hand comes, if that is not left to the move, in the space of the one who holds it.
    from: Option<Vec3>,
}

/// How a hand is on a handle: where along it, how far around it, and to which side the fingers go.
#[derive(Clone, Copy)]
struct Held {
    along: f32,
    turn: f32,
    side: f32,
}

impl Held {
    /// A hand slides and turns along the handle; it does not jump.
    fn toward(&self, to: &Held, dt: f32) -> Held {
        let turn = (to.turn - self.turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        Held { along: self.along + (to.along - self.along).clamp(-0.8 * dt, 0.8 * dt), turn: self.turn + turn.clamp(-6.0 * dt, 6.0 * dt), side: self.side }
    }
}

impl Stick {
    /// The surface where the hand is, and the way of the fingers.
    fn spot(&self, h: &Held) -> (Mat4, Vec3) {
        let axis = self.axis.normalize();
        let now = Mat4::from_translation(self.axis * h.along) * Mat4::from_translation(self.at) * Mat4::from_quat(Quat::from_axis_angle(axis, h.turn)) * Mat4::from_translation(-self.at) * self.spot;
        (now, axis.cross(now.y_axis.truncate().normalize_or(Vec3::Y)) * h.side)
    }

    /// The place that the arm gets to with the hand most as the move has it. `short` says how far a wrist is out of reach.
    fn best(&self, has: Mat4, last: Option<Held>, short: impl Fn(Vec3) -> f32, strain: impl Fn(Mat4) -> f32, metre: f32) -> Held {
        let mut all = vec![];
        for side in [1.0, -1.0].into_iter().filter(|s| last.is_none_or(|l| l.side == *s)) {
            for turn in 0..16 {
                let turn = turn as f32 / 16.0 * std::f32::consts::TAU;
                for i in 0..=8 {
                    let h = Held { along: self.slide.0 + (self.slide.1 - self.slide.0) * i as f32 / 8.0, turn, side };
                    let (spot, fingers) = self.spot(&h);
                    let back = spot.y_axis.truncate().normalize_or(Vec3::Y);
                    let wrist = spot.w_axis.truncate() + (back * 0.02 - fingers * 0.07) * metre;
                    // A wrist that is turned by a quarter is as bad as a hand 12 cm from where it was.
                    let bent = self.from.map_or(0.0, |f| 6.0 * (1.0 - back.dot(f))) + 2.0 - back.dot(has.y_axis.truncate().normalize_or(Vec3::Y)) - fingers.dot(has.x_axis.truncate().normalize_or(Vec3::X));
                    let cost = 25.0 * short(wrist) + 0.3 * wrist.distance(has.w_axis.truncate()) + 0.06 * metre * bent;
                    let z = fingers.cross(back);
                    all.push((cost, h, Mat4::from_cols(fingers.extend(0.0), back.extend(0.0), z.extend(0.0), wrist.extend(1.0))));
                }
            }
        }
        // What an arm cannot do counts most. Only few have to be asked: the others are further off already.
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best = (f32::MAX, Held { along: 0.0, turn: 0.0, side: 1.0 });
        for (cost, h, hand) in all {
            if cost >= best.0 {
                break;
            }
            let cost = cost + 0.15 * metre * strain(hand).min(4.0);
            if cost < best.0 {
                best = (cost, h);
            }
        }
        best.1
    }
}

impl Laid {
    fn none() -> Laid {
        let (spot, patch) = Spot::flat(Vec3::ZERO, Vec3::Y);
        Laid { on: TouchOn::Point(Vec3::ZERO, Vec3::Y), thing: None, how: Value::Nil, ahead: 0.0, pinch: None, place: String::new(), models: [0; 2], fingers: Vec3::ZERO, spot, patch, size: 1.0, held: None, turned: None, grasps: HashMap::new() }
    }
}
