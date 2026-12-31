//! Neck and head that turn towards something, on top of whatever the move does with them.

use super::body::bone;
use super::{matrix, put, Rows};
use crate::human::Human;
use crate::Model;
use glam::{Mat3, Mat4, Quat, Vec3};
use mote_core::glam;
use std::sync::Arc;

/// How far a head turns from the way the chest looks, in radians: to the side, up and down.
const SIDE: f32 = 1.25;
const UP: f32 = 0.6;
const DOWN: f32 = 0.75;
/// What is further round than this is behind them: they do not twist after it.
const BEHIND: f32 = 2.1;

pub struct Head {
    model: Arc<Model>,
    /// Joint and place in the rest pose.
    neck: Option<(usize, Mat4)>,
    head: (usize, Mat4),
    chest: (usize, usize, Mat4),
    /// Joints that go along with the neck, and with the head.
    below: [Vec<usize>; 2],
    /// The nodes of the model that do.
    nodes: [Vec<bool>; 2],
    metre: f32,
}

/// To the left and up from where the chest looks, in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gaze {
    pub side: f32,
    pub up: f32,
}

impl Gaze {
    fn of(v: Vec3) -> Gaze {
        Gaze { side: v.x.atan2(v.z), up: v.y.clamp(-1.0, 1.0).asin() }
    }
    fn turn(&self) -> Quat {
        Quat::from_rotation_y(self.side) * Quat::from_rotation_x(-self.up)
    }
    pub fn distance(&self, b: &Gaze) -> f32 {
        (self.side - b.side).hypot(self.up - b.up)
    }
    /// Quick at first and soft at the end, as heads turn.
    pub fn toward(&self, to: &Gaze, dt: f32) -> Gaze {
        let far = self.distance(to);
        if far < 1e-5 {
            return *to;
        }
        let k = ((1.0 - (-dt * 6.0).exp()).min(3.5 * dt / far)).clamp(0.0, 1.0);
        Gaze { side: self.side + (to.side - self.side) * k, up: self.up + (to.up - self.up) * k }
    }
}

impl Head {
    /// Nothing for a model that has no head of a person.
    pub fn new(model: &Arc<Model>) -> Option<Head> {
        let human = model.human.as_ref().ok()?;
        let find = |name: &str| {
            let b = bone(name);
            let node = human.bones[b]?;
            let mut first = 0;
            for s in &model.skins {
                if let Some(j) = s.joints.iter().position(|j| *j == node) {
                    return Some((b, first + j, node, s.inverse[j].inverse()));
                }
                first += s.joints.len();
            }
            None
        };
        let head = find("Head")?;
        let neck = find("Neck");
        let chest = find("UpperChest").or_else(|| find("Chest")).or_else(|| find("Spine"))?;
        let under = |top: usize| {
            let mut is = vec![false; model.nodes.len()];
            for i in &model.order {
                is[*i] = *i == top || model.nodes[*i].parent.is_some_and(|p| is[p]);
            }
            is
        };
        let nodes = [under(neck.map_or(head.2, |n| n.2)), under(head.2)];
        let joints = |is: &Vec<bool>| model.skins.iter().flat_map(|s| &s.joints).enumerate().filter(|(_, n)| is[**n]).map(|(j, _)| j).collect();
        let below = [joints(&nodes[0]), joints(&nodes[1])];
        Some(Head { model: model.clone(), neck: neck.map(|n| (n.1, n.3)), head: (head.1, head.3), chest: (chest.0, chest.1, chest.3), below, nodes, metre: (human.leg / 0.86).max(1e-6) })
    }

    fn human(&self) -> &Human {
        self.model.human.as_ref().expect("checked by new")
    }

    /// Between the eyes.
    pub fn eyes(&self, rows: &Rows) -> Vec3 {
        let now = matrix(rows, self.head.0) * self.head.1;
        now.w_axis.truncate() + self.way(rows, Vec3::new(0.0, 0.1, 0.09)) * self.metre
    }
    /// A way of the head in the T-pose, as it is now.
    fn way(&self, rows: &Rows, v: Vec3) -> Vec3 {
        let long = v.length();
        self.human().from_tee(bone("Head"), &(matrix(rows, self.head.0) * self.head.1), v).normalize_or_zero() * long
    }
    /// From the space of the chest, which looks along z, to that of the model.
    fn chest(&self, rows: &Rows) -> Quat {
        let (b, j, m) = self.chest;
        let now = matrix(rows, j) * m;
        let z = self.human().from_tee(b, &now, Vec3::Z).normalize_or(Vec3::Z);
        // Whoever stoops still holds the head by where is up.
        let up = (self.human().from_tee(b, &now, Vec3::Y).normalize_or(Vec3::Y) + Vec3::Y).normalize_or(Vec3::Y);
        let x = up.cross(z).normalize_or(Vec3::X);
        Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))
    }

    /// Where the move has them look.
    pub fn now(&self, rows: &Rows) -> Gaze {
        Gaze::of(self.chest(rows).conjugate() * self.way(rows, Vec3::Z))
    }
    /// How they look at a point as far as a neck can; nothing for what is behind them.
    pub fn at(&self, rows: &Rows, point: Vec3) -> Option<Gaze> {
        let g = Gaze::of((self.chest(rows).conjugate() * (point - self.eyes(rows)).try_normalize()?).normalize());
        (g.side.abs() < BEHIND).then(|| Gaze { side: g.side.clamp(-SIDE, SIDE), up: g.up.clamp(-DOWN, UP) })
    }

    /// Turns neck and head in `rows`, and gives what the nodes below each moved by.
    pub fn turn(&self, rows: &mut Rows, to: &Gaze) -> [Mat4; 2] {
        let chest = self.chest(rows);
        let all = chest * to.turn() * self.now(rows).turn().conjugate() * chest.conjugate();
        let around = |p: Vec3, q: Quat| Mat4::from_translation(p) * Mat4::from_quat(q) * Mat4::from_translation(-p);
        let half = if self.neck.is_some() { Quat::IDENTITY.slerp(all, 0.4) } else { Quat::IDENTITY };
        let first = self.neck.map_or(Mat4::IDENTITY, |(j, m)| around((matrix(rows, j) * m).w_axis.truncate(), half));
        let middle = first.transform_point3((matrix(rows, self.head.0) * self.head.1).w_axis.truncate());
        let second = around(middle, all * half.conjugate()) * first;
        for j in &self.below[0] {
            let m = if self.below[1].contains(j) { second } else { first };
            put(rows, *j, m * matrix(rows, *j));
        }
        [first, second]
    }

    /// What of [`Head::turn`] a node of the model goes along with.
    pub fn carrier(&self, node: usize) -> Option<usize> {
        if self.nodes[1][node] { Some(1) } else if self.nodes[0][node] { Some(0) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mote_core::{AssetSource, MemoryAssets};

    #[test]
    fn heads_turn_to_what_they_look_at() {
        let none: std::rc::Rc<dyn AssetSource> = std::rc::Rc::new(MemoryAssets::new(&[]));
        let m = crate::load(&none, &crate::made::make(r#"{"kind": "person", "triangles": 6000}"#)).expect("made");
        let h = Head::new(&m).unwrap();
        let g = m.globals(&m.rest_pose());
        let rest: Vec<[f32; 4]> = (0..m.skins.len()).flat_map(|s| m.joint_matrices(s, &g)).flat_map(|m| [m.row(0).into(), m.row(1).into(), m.row(2).into()]).collect();
        for point in [Vec3::new(2.0, 1.6, 2.0), Vec3::new(-2.0, 0.9, 3.0), Vec3::new(0.3, 2.6, 2.0)] {
            let mut rows = rest.clone();
            let to = h.at(&rows, point).unwrap();
            h.turn(&mut rows, &to);
            let off = h.way(&rows, Vec3::Z).angle_between(point - h.eyes(&rows));
            assert!(off < 0.12, "{point}: {} degrees beside it", off.to_degrees());
            // Shoulders stay.
            assert_eq!(rows[h.chest.1 * 3], rest[h.chest.1 * 3]);
        }
        assert!(h.at(&rest, Vec3::new(0.2, 1.5, -3.0)).is_none(), "nobody looks through their own back");
        let mut g = Gaze { side: 0.0, up: 0.0 };
        for _ in 0..60 {
            g = g.toward(&Gaze { side: 1.0, up: 0.0 }, 1.0 / 60.0);
        }
        assert!(g.side > 0.95 && g.side <= 1.0, "{g:?}");
    }
}
