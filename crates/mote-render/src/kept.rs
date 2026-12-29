//! Shadow maps of lamps with `shadow_kept`. They hold what stands still, and are drawn again only when that changes, so
//! that many lamps can stop at walls while a picture pays for two of them at most.

use crate::scene3d::{Draw, Lamp};
use mote_core::glam::{Mat4, Vec3};
use mote_core::NodeId;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Lamps that can have such maps at once; the nearest get them.
pub const MOST: usize = 32;
/// Lamps drawn again in one picture. One that has no map yet is always drawn, or it would shine through walls.
const AGAIN: usize = 2;
/// Seconds for which something stays out of the maps after it moved.
const SETTLES: f32 = 0.3;
/// After such a pause between two pictures nothing old is shown.
const PAUSE: f32 = 0.2;

pub struct Slot {
    pub index: usize,
    id: NodeId,
    /// From where the maps were drawn. A lamp that is carried is a little ahead of them.
    pub pos: Vec3,
    range: f32,
    spot: Option<(Vec3, f32, f32)>,
    /// What stood within reach.
    seen: u64,
    /// The picture in which it was drawn, and the last that used it.
    drawn: u64,
    used: u64,
    pub faces: Vec<Mat4>,
}

#[derive(Default)]
pub struct Kept {
    slots: Vec<Slot>,
    /// Where things with a node of their own were, and when they last moved.
    places: HashMap<(u32, u64, u32), (u64, f32, u64)>,
    picture: u64,
    time: f32,
}

/// The maps to draw in this picture: the lamp, its slot and its casters as places in the list of draws.
pub struct Job {
    pub lamp: usize,
    pub slot: usize,
    pub casters: Vec<u32>,
}

fn hash(x: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}
fn place(d: &Draw) -> u64 {
    hash(bytemuck::bytes_of(&d.inst.m))
}

impl Kept {
    /// The atlas is new, or has no room for them.
    pub fn forget(&mut self) {
        self.slots.clear();
    }

    pub fn slot(&self, index: usize) -> &Slot {
        self.slots.iter().find(|s| s.index == index).expect("a slot in use")
    }

    /// A map turned out incomplete, such as when a pipeline is not made yet: it is drawn again soon.
    pub fn redo(&mut self, index: usize) {
        self.slots.iter_mut().filter(|s| s.index == index).for_each(|s| s.seen = 0);
    }

    /// Give every kept lamp a slot, and say which maps have to be drawn. `lamps` are sorted by distance. `faces` makes
    /// the matrices of a lamp.
    pub fn plan(&mut self, lamps: &[Lamp], draws: &[Draw], time: f32, room: usize, faces: impl Fn(&Lamp) -> Vec<Mat4>) -> (Vec<Option<usize>>, Vec<Job>) {
        self.picture += 1;
        let paused = !(0.0..PAUSE).contains(&(time - self.time));
        self.time = time;
        let wanted: Vec<usize> = lamps.iter().enumerate().filter(|(_, l)| l.kept && l.shadow).map(|(i, _)| i).take(room.min(MOST)).collect();
        let mut has: Vec<Option<usize>> = vec![None; lamps.len()];
        if wanted.is_empty() {
            return (has, vec![]);
        }
        // Lamps change their nodes: whoever burns at the same place is the same lamp. Then those that were carried on.
        for carried in [false, true] {
            for i in &wanted {
                let l = &lamps[*i];
                let same = |s: &Slot| s.used < self.picture && s.range == l.range && if carried { s.id == l.id && s.spot.is_some() == l.spot.is_some() && s.pos.distance(l.pos) < 1.0 } else { s.pos == l.pos && s.spot == l.spot };
                if has[*i].is_some() {
                    continue;
                }
                if let Some(k) = self.slots.iter().position(same) {
                    let s = &mut self.slots[k];
                    (s.used, s.id) = (self.picture, l.id);
                    has[*i] = Some(s.index);
                }
            }
        }
        let still: Vec<bool> = draws.iter().map(|d| {
            if !d.casts || d.skinned || !wanted.iter().any(|i| lamps[*i].pos.distance(d.center) < lamps[*i].range + d.radius) {
                return false;
            }
            if d.fixed || d.many.is_some() {
                return true;
            }
            let (now, at) = (self.picture, place(d));
            let p = self.places.entry((d.inst.ids[0], d.mesh, d.chunk)).or_insert((at, f32::MIN, now));
            if p.0 != at {
                (p.0, p.1) = (at, time);
            }
            p.2 = now;
            time - p.1 > SETTLES || paused
        }).collect();
        if self.picture.is_multiple_of(256) {
            self.places.retain(|_, p| p.2 + 256 > self.picture);
        }

        let mut fresh = vec![];
        let mut old = vec![];
        for i in wanted {
            let l = &lamps[i];
            let casters: Vec<u32> = (0..draws.len() as u32).filter(|k| still[*k as usize] && draws[*k as usize].center.distance(l.pos) < l.range + draws[*k as usize].radius).collect();
            // In any order: what is drawn first changes with the camera. Without materials, whose colors may change all the time.
            let seen = casters.iter().map(|k| {
                let d = &draws[*k as usize];
                let many = d.many.as_ref().map(|f| (f.insts.as_ptr() as usize, f.range.start, f.range.end));
                hash((d.mesh, d.chunk, place(d), many))
            }).fold(1u64, |a, h| a.wrapping_add(h));
            match has[i] {
                Some(index) => {
                    let s = self.slots.iter().find(|s| s.index == index).unwrap();
                    if (s.seen, s.pos, s.spot) != (seen, l.pos, l.spot) {
                        old.push((s.drawn, seen, Job { lamp: i, slot: index, casters }));
                    }
                }
                None => {
                    // The slot that has been idle for longest.
                    let index = if self.slots.len() < room.min(MOST) { (0..).find(|k| self.slots.iter().all(|s| s.index != *k)).unwrap() } else {
                        let k = self.slots.iter().enumerate().min_by_key(|(_, s)| s.used).unwrap().0;
                        self.slots.swap_remove(k).index
                    };
                    self.slots.push(Slot { index, id: l.id, pos: l.pos, range: l.range, spot: l.spot, seen, drawn: 0, used: self.picture, faces: vec![] });
                    has[i] = Some(index);
                    fresh.push((0, seen, Job { lamp: i, slot: index, casters }));
                }
            }
        }
        // Whoever waits for longest comes first.
        old.sort_by_key(|o| o.0);
        old.truncate(if paused { MOST } else { AGAIN });
        fresh.append(&mut old);
        let jobs = fresh.into_iter().map(|(_, seen, job)| {
            let l = &lamps[job.lamp];
            let s = self.slots.iter_mut().find(|s| s.index == job.slot).unwrap();
            (s.pos, s.spot, s.seen, s.drawn, s.faces) = (l.pos, l.spot, seen, self.picture, faces(l));
            job
        }).collect();
        (has, jobs)
    }
}
