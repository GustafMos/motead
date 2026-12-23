//! `NavigationAgent`: keeps a path to its target and says where to go next.

use super::nav::Walker;
use super::space::*;
use super::*;
use n::Agent as A;
use serde::{Deserialize, Serialize};

/// Ticks between checks whether the world still agrees with the path.
const CHECK: u64 = 15;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Agent {
    /// Obstacles when the path was made.
    rev: u64,
    checked: u64,
    reachable: bool,
    arrived: bool,
}

impl Space {
    fn walker(&self, w: &World, id: NodeId) -> Walker {
        let n = w.node(id);
        let (height, climb) = agent_size(n);
        Walker {
            radius: (n.f32(A::radius) / self.k).max(MARGIN * 4.0),
            height,
            climb,
            cell: n.f32(A::cell_size) / self.k,
            mask: n.i64(A::collision_mask) as u32,
            max_search: n.i64(A::max_search).max(0) as usize,
        }
    }
    fn spot(&self, w: &World, id: NodeId) -> Vek {
        split(&xform(w, id)).0.translation / self.k
    }

    fn plan(&mut self, w: &mut World, id: NodeId) {
        let who = self.walker(w, id);
        let target = vek(w.node(id).v(A::target_position));
        let path = self.find_path(&who, self.spot(w, id), target / self.k);
        self.agents.insert(id, Agent { rev: self.obstacles_rev, checked: w.tick, reachable: path.is_some(), arrived: false });
        let points: Vec<Value> = path.unwrap_or_default().into_iter().map(|p| (p * self.k).into()).collect();
        w.put(id, A::path, points);
        w.put(id, A::path_index, 0i64);
        w.put(id, A::path_target, target);
    }

    /// Make a path if there is none, the target moved, or the way was built up or left.
    fn update_agent(&mut self, w: &mut World, id: NodeId) {
        let n = w.node(id);
        let target = vek(n.v(A::target_position));
        let moved = target.distance(vek(n.v(A::path_target)));
        let half = n.f32(A::cell_size) / 2.0;
        let mut again = match self.agents.get(&id) {
            None => true,
            Some(_) if moved > half => true,
            Some(a) if a.arrived => false,
            Some(a) if w.tick >= a.checked + CHECK => a.rev != self.obstacles_rev || (a.reachable && self.is_blocked(w, id)),
            Some(_) => false,
        };
        // On the last stretch small changes matter too.
        let n = w.node(id);
        again |= moved > 0.0 && n.i64(A::path_index) + 1 >= n.v(A::path).as_list().len() as i64 && self.agents.get(&id).is_some_and(|a| !a.arrived);
        if again {
            self.plan(w, id);
        } else if let Some(a) = self.agents.get_mut(&id).filter(|a| w.tick >= a.checked + CHECK) {
            a.checked = w.tick;
        }
    }

    fn is_blocked(&self, w: &World, id: NodeId) -> bool {
        let n = w.node(id);
        let Some(next) = n.v(A::path).as_list().get(n.i64(A::path_index) as usize) else { return false };
        let who = self.walker(w, id);
        let at = self.spot(w, id);
        let feet = ground(self, &who, at, who.climb, who.height * 1.5).unwrap_or(to_plane(at).1);
        !clear(self, &who, from_plane(to_plane(at).0, feet), vek(next) / self.k)
    }

    /// In the late phase: pass points that were reached, and tell when the last one was.
    pub fn tick_agents(&mut self, w: &mut World) {
        self.agents.retain(|id, _| w.alive(*id));
        let ids: Vec<NodeId> = self.agents.keys().copied().collect();
        if !ids.is_empty() {
            self.sync(w);
        }
        for id in ids {
            if !w.can_process(id) {
                continue;
            }
            self.update_agent(w, id);
            let n = w.node(id);
            let at = self.spot(w, id) * self.k;
            let height = agent_size(n).0;
            let far = |p: Vek| {
                let (a, b) = (to_plane(at), to_plane(p));
                a.0.distance(b.0) + ((a.1 - b.1).abs() - height * 1.5).max(0.0)
            };
            let path: Vec<Vek> = n.v(A::path).as_list().iter().map(vek).collect();
            let mut i = n.i64(A::path_index) as usize;
            let cell = n.f32(A::cell_size);
            let target = vek(n.v(A::target_position));
            let arrive = n.f32(A::target_desired_distance).max(1e-3);
            while i + 1 < path.len() {
                // Reached, or already past it on the way to the next.
                let past = to_plane(at - path[i]).0.dot(to_plane(path[i + 1] - path[i]).0) > 0.0;
                if far(path[i]) > if past { cell } else { cell * 0.2 } {
                    break;
                }
                i += 1;
            }
            w.put(id, A::path_index, i);
            let a = self.agents.get_mut(&id).unwrap();
            // The end of the path counts as well: the target itself may be inside an obstacle.
            let end = path.last().is_some_and(|p| i + 1 == path.len() && far(*p) <= arrive);
            if a.reachable && !a.arrived && (end || far(target) <= arrive) {
                a.arrived = true;
                w.defer_emit(id, "target_reached", vec![]);
            }
        }
    }

    pub fn agent_method(&mut self, w: &mut World, id: NodeId, method: &str) -> Value {
        self.update_agent(w, id);
        let a = self.agents[&id];
        // Exactly where the agent is, so that a direction made from it is zero.
        let here: Value = split(&xform(w, id)).0.translation.into();
        let n = w.node(id);
        match method {
            "is_target_reachable" => a.reachable.into(),
            "is_navigation_finished" => (a.arrived || !a.reachable).into(),
            _ if a.arrived || !a.reachable => here,
            _ => n.v(A::path).as_list().get(n.i64(A::path_index) as usize).cloned().unwrap_or(here),
        }
    }
}
