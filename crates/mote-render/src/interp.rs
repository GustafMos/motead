//! Transforms between ticks. The simulation moves in fixed steps; this keeps the last two values
//! of everything that moves, so any display rate looks smooth. Also remembers where particle
//! emitters were, because particles stay behind when their node moves.

use mote_core::glam::{Affine2, Mat4, Quat, Vec2, Vec3, Vec4};
use mote_core::nodes::{Camera2D, Camera3D, Model3D, Node2D, Node3D, Parallax2D, Particles2D, Particles3D};
use mote_core::{NodeId, World};
use std::collections::{HashMap, VecDeque};

/// Farther moves within one tick are teleports and are not smoothed.
const JUMP_2D: f32 = 200.0;
const JUMP_3D: f32 = 8.0;

/// Movement of a node that is still to come before its new place is reached; added last, so that
/// far from the world's middle nothing is lost to rounding.
struct Now {
    at: Local,
    ahead: Vec3,
}

/// A local transform. In 2D the rotation is the angle in `r.z`.
#[derive(Clone, Copy, PartialEq)]
struct Local {
    t: Vec3,
    r: Quat,
    s: Vec3,
    /// Other smoothed values: camera center, parallax offset, animation times.
    aux: Vec4,
}

#[derive(Clone, Copy)]
struct Entry {
    id: NodeId,
    rev: u64,
    /// Tick at which `cur` was reached.
    tick: u64,
    prev: Local,
    cur: Local,
}

pub struct Emitted {
    pub time: f64,
    pub xform: Mat4,
    pub emitting: bool,
}

#[derive(Default)]
pub struct Interp {
    tick: u64,
    restores: u64,
    entries: Vec<Option<Entry>>,
    pub emitters: HashMap<NodeId, VecDeque<Emitted>>,
    pub alpha: f32,
}

fn local(w: &World, id: NodeId) -> Option<Local> {
    let n = w.node(id);
    if n.is(Node3D::ID) {
        let aux = if n.is(Model3D::ID) {
            Vec4::new(n.f32(Model3D::animation_time), n.f32(Model3D::previous_time), n.f32(Model3D::blend), 0.0)
        } else if n.is(Camera3D::ID) {
            n.vec3(Camera3D::shake_offset).extend(0.0)
        } else {
            Vec4::ZERO
        };
        return Some(Local { t: n.vec3(Node3D::position), r: n.v(Node3D::quaternion).as_quat(), s: n.vec3(Node3D::scale), aux });
    }
    if n.is(Node2D::ID) {
        let aux = if n.is(Camera2D::ID) {
            n.vec2(Camera2D::screen_center).extend(0.0).extend(0.0) + Vec4::new(0.0, 0.0, n.vec2(Camera2D::shake_offset).x, n.vec2(Camera2D::shake_offset).y)
        } else if n.is(Parallax2D::ID) {
            n.vec2(Parallax2D::scroll_offset).extend(0.0).extend(0.0)
        } else {
            Vec4::ZERO
        };
        return Some(Local { t: n.vec2(Node2D::position).extend(0.0), r: Quat::from_xyzw(0.0, 0.0, n.f32(Node2D::rotation), 0.0), s: n.vec2(Node2D::scale).extend(1.0), aux });
    }
    None
}

impl Interp {
    /// Call after every `World::step`. `render` does it too, which is enough when each frame
    /// shows at most one new tick.
    pub fn after_tick(&mut self, w: &World) {
        if w.tick == self.tick && w.restores == self.restores && !self.entries.is_empty() {
            return;
        }
        // After a rewind or a skipped stretch there is nothing sensible to blend from.
        let follows = w.tick == self.tick + 1 && w.restores == self.restores;
        self.tick = w.tick;
        self.restores = w.restores;
        self.emitters.retain(|id, h| {
            while h.back().is_some_and(|e| e.time >= w.time) {
                h.pop_back();
            }
            w.alive(*id)
        });
        let mut stack = vec![w.root];
        while let Some(id) = stack.pop() {
            let n = w.node(id);
            stack.extend(&n.children);
            self.update(w, id, follows);
            let life = if n.is(Particles2D::ID) {
                (n.f64(Particles2D::lifetime), n.bool(Particles2D::emitting))
            } else if n.is(Particles3D::ID) {
                (n.f64(Particles3D::lifetime), n.bool(Particles3D::emitting))
            } else {
                continue;
            };
            let xform = if n.is(Node3D::ID) { w.xform3(id) } else { affine_to_mat(w.xform2(id)) };
            let h = self.emitters.entry(id).or_default();
            h.push_back(Emitted { time: w.time, xform, emitting: life.1 });
            while h.front().is_some_and(|e| e.time < w.time - life.0 - 0.1) {
                h.pop_front();
            }
        }
    }

    fn update(&mut self, w: &World, id: NodeId, follows: bool) {
        let slot = id.slot();
        if self.entries.len() <= slot {
            self.entries.resize(slot + 1, None);
        }
        let rev = w.node(id).rev;
        match &mut self.entries[slot] {
            Some(e) if e.id == id && e.rev == rev && follows => {}
            e => {
                let Some(cur) = local(w, id) else { return };
                let prev = match e {
                    Some(e) if e.id == id && follows => e.cur,
                    _ => cur,
                };
                *e = Some(Entry { id, rev, tick: w.tick, prev, cur });
            }
        }
    }

    /// Values at the current blend position. Nodes changed since the last tick, by an agent for
    /// example, show their new values at once.
    fn now(&self, w: &World, id: NodeId) -> Local {
        let Now { at, ahead } = self.split_now(w, id);
        Local { t: at.t + ahead, ..at }
    }
    fn split_now(&self, w: &World, id: NodeId) -> Now {
        let e = self.entries.get(id.slot()).and_then(|e| e.as_ref()).filter(|e| e.id == id && e.rev == w.node(id).rev);
        let still = |at| Now { at, ahead: Vec3::ZERO };
        let Some(e) = e else { return still(local(w, id).expect("2D or 3D node")) };
        if e.tick != self.tick || self.alpha >= 1.0 {
            return still(e.cur);
        }
        let (a, b, k) = (&e.prev, &e.cur, self.alpha);
        let flat = b.r.w == 0.0 && b.r.x == 0.0 && b.r.y == 0.0 && w.node(id).is(Node2D::ID);
        let jump = if flat { JUMP_2D } else { JUMP_3D };
        let mut out = *b;
        let mut ahead = Vec3::ZERO;
        if a.t.distance(b.t) < jump {
            (out.t, ahead) = (a.t, (b.t - a.t) * k);
        }
        if flat {
            let turn = (b.r.z - a.r.z + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            out.r.z = b.r.z - turn * (1.0 - k);
        } else {
            out.r = a.r.slerp(b.r, k);
        }
        // A flip by negative scale must not pass through zero width.
        if (a.s * b.s).min_element() > 0.0 {
            out.s = a.s.lerp(b.s, k);
        }
        let n = w.node(id);
        let continuous = if n.is(Model3D::ID) { b.aux.x > a.aux.x && b.aux.z >= a.aux.z } else { a.aux.distance(b.aux) < jump };
        if continuous {
            out.aux = a.aux.lerp(b.aux, k);
        }
        Now { at: out, ahead }
    }

    pub fn local2(&self, w: &World, id: NodeId) -> Affine2 {
        let l = self.now(w, id);
        Affine2::from_scale_angle_translation(l.s.truncate(), l.r.z, l.t.truncate())
    }
    /// Transform of a node whose parent stands at `parent`.
    pub fn under(&self, w: &World, id: NodeId, parent: &Mat4) -> Mat4 {
        let Now { at, ahead } = self.split_now(w, id);
        let mut x = *parent * Mat4::from_scale_rotation_translation(at.s, at.r, at.t);
        x.w_axis += parent.transform_vector3(ahead).extend(0.0);
        x
    }
    pub fn aux(&self, w: &World, id: NodeId) -> Vec4 {
        self.now(w, id).aux
    }
    pub fn global3(&self, w: &World, id: NodeId) -> Mat4 {
        self.global3_from(w, id, Vec3::ZERO)
    }
    /// The same relative to a point, and more exact near it.
    pub fn global3_from(&self, w: &World, id: NodeId, origin: Vec3) -> Mat4 {
        let parent = match w.get_node(w.node(id).parent) {
            Some(p) if p.is(Node3D::ID) => self.global3_from(w, p.id, origin),
            _ => Mat4::from_translation(-origin),
        };
        self.under(w, id, &parent)
    }
    pub fn global2(&self, w: &World, id: NodeId) -> Affine2 {
        let local = self.local2(w, id);
        match w.get_node(w.node(id).parent) {
            Some(p) if p.is(Node2D::ID) => self.global2(w, p.id) * local,
            _ => local,
        }
    }

    /// Game time of the picture in seconds.
    pub fn time(&self, w: &World) -> f64 {
        if w.paused {
            return w.time;
        }
        (w.time - (1.0 - self.alpha as f64) * w.time_scale / w.settings.tick_rate as f64).max(0.0)
    }
}

pub fn affine_to_mat(a: Affine2) -> Mat4 {
    let z = |v: Vec2| v.extend(0.0).extend(0.0);
    Mat4::from_cols(z(a.matrix2.x_axis), z(a.matrix2.y_axis), Vec4::Z, a.translation.extend(0.0).extend(1.0))
}
