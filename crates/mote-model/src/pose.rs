//! Skeletal poses: sampling animations, blending two of them, and joint matrices.

use crate::Model;
use glam::{Mat4, Quat, Vec3, Vec4};
use mote_core::glam;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trs {
    pub t: Vec3,
    pub r: Quat,
    pub s: Vec3,
}

impl Trs {
    pub fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.s, self.r, self.t)
    }
    pub fn lerp(self, b: Trs, k: f32) -> Trs {
        Trs { t: self.t.lerp(b.t, k), r: self.r.slerp(b.r, k), s: self.s.lerp(b.s, k) }
    }
}

pub struct Animation {
    pub name: String,
    pub length: f32,
    pub channels: Vec<Channel>,
}

pub struct Channel {
    pub node: usize,
    pub times: Vec<f32>,
    pub curve: Curve,
    pub step: bool,
    /// Values come as in-tangent, value, out-tangent.
    pub cubic: bool,
}

pub enum Curve {
    Translation(Vec<Vec4>),
    Rotation(Vec<Vec4>),
    Scale(Vec<Vec4>),
    /// All morph weights of the first key, then of the second, and so on.
    Weights(Vec<f32>),
}

/// Local transforms and morph weights by model node.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub locals: Vec<Trs>,
    pub weights: Vec<Vec<f32>>,
}

/// What a `Model3D` plays; copied from its state properties.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimState {
    pub animation: String,
    pub time: f32,
    pub previous: String,
    pub previous_time: f32,
    pub blend: f32,
}

impl Channel {
    /// Key before `t`, key after it, and how far between them.
    fn span(&self, t: f32) -> (usize, usize, f32) {
        let next = self.times.partition_point(|x| *x <= t);
        if next == 0 {
            return (0, 0, 0.0);
        }
        if next == self.times.len() {
            return (next - 1, next - 1, 0.0);
        }
        let (a, b) = (self.times[next - 1], self.times[next]);
        (next - 1, next, if self.step { 0.0 } else { (t - a) / (b - a).max(1e-9) })
    }

    fn value(&self, v: &[Vec4], t: f32, rotation: bool) -> Vec4 {
        let (a, b, k) = self.span(t);
        if self.cubic {
            let (p0, m0, p1, m1) = (v[a * 3 + 1], v[a * 3 + 2], v[b * 3 + 1], v[b * 3]);
            return hermite(p0, m0, p1, m1, k, self.times[b] - self.times[a]);
        }
        if rotation {
            return Quat::from_vec4(v[a]).normalize().slerp(Quat::from_vec4(v[b]).normalize(), k).into();
        }
        v[a].lerp(v[b], k)
    }

    fn apply(&self, t: f32, pose: &mut Pose) {
        let n = &mut pose.locals[self.node];
        match &self.curve {
            Curve::Translation(v) => n.t = self.value(v, t, false).truncate(),
            Curve::Scale(v) => n.s = self.value(v, t, false).truncate(),
            Curve::Rotation(v) => n.r = Quat::from_vec4(self.value(v, t, true)).normalize(),
            Curve::Weights(v) => {
                let out = &mut pose.weights[self.node];
                let (a, b, k) = self.span(t);
                let n = v.len() / self.times.len() / if self.cubic { 3 } else { 1 };
                out.resize(n, 0.0);
                for (i, o) in out.iter_mut().enumerate() {
                    *o = if self.cubic {
                        let at = |key: usize, part: usize| Vec4::splat(v[(key * 3 + part) * n + i]);
                        hermite(at(a, 1), at(a, 2), at(b, 1), at(b, 0), k, self.times[b] - self.times[a]).x
                    } else {
                        v[a * n + i] + (v[b * n + i] - v[a * n + i]) * k
                    };
                }
            }
        }
    }
}

fn hermite(p0: Vec4, m0: Vec4, p1: Vec4, m1: Vec4, k: f32, dt: f32) -> Vec4 {
    let (k2, k3) = (k * k, k * k * k);
    p0 * (2.0 * k3 - 3.0 * k2 + 1.0) + m0 * dt * (k3 - 2.0 * k2 + k) + p1 * (3.0 * k2 - 2.0 * k3) + m1 * dt * (k3 - k2)
}

impl Animation {
    /// Put what the animation moves where it is at `time`.
    pub fn apply(&self, time: f32, pose: &mut Pose) {
        self.channels.iter().for_each(|c| c.apply(time, pose));
    }
}

impl Model {
    pub fn rest_pose(&self) -> Pose {
        Pose { locals: self.nodes.iter().map(|n| n.rest).collect(), weights: self.nodes.iter().map(|n| n.mesh.map(|m| self.meshes[m].weights.clone()).unwrap_or_default()).collect() }
    }

    /// Pose of one animation; unknown or empty names give the rest pose.
    pub fn sample(&self, animation: &str, time: f32) -> Pose {
        let mut p = self.rest_pose();
        if let Some(a) = self.animation(animation) {
            a.apply(time, &mut p);
        }
        p
    }

    /// Pose of a `Model3D`, including the cross-fade.
    pub fn pose(&self, s: &AnimState) -> Pose {
        let mut p = self.sample(&s.animation, s.time);
        if s.blend < 1.0 {
            // Ease, so the fade starts and ends without a visible jerk.
            let k = s.blend * s.blend * (3.0 - 2.0 * s.blend);
            let from = self.sample(&s.previous, s.previous_time);
            for (a, b) in p.locals.iter_mut().zip(from.locals) {
                *a = b.lerp(*a, k);
            }
            for (a, b) in p.weights.iter_mut().zip(from.weights) {
                for (i, x) in a.iter_mut().enumerate() {
                    let y = b.get(i).copied().unwrap_or(0.0);
                    *x = y + (*x - y) * k;
                }
            }
        }
        p
    }

    /// Transforms relative to the model, by node. Nodes outside the default scene stay identity.
    pub fn globals(&self, p: &Pose) -> Vec<Mat4> {
        let mut out = vec![Mat4::IDENTITY; self.nodes.len()];
        for i in &self.order {
            let local = p.locals[*i].matrix();
            out[*i] = self.nodes[*i].parent.map_or(local, |q| out[q] * local);
        }
        out
    }

    /// Matrices that take skinned vertices from bind pose to model space.
    pub fn joint_matrices(&self, skin: usize, globals: &[Mat4]) -> Vec<Mat4> {
        let s = &self.skins[skin];
        s.joints.iter().zip(&s.inverse).map(|(j, inv)| globals[*j] * *inv).collect()
    }
}
