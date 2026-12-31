//! A rigged model as the look of many: which move each one shows, and poses that are worked out
//! once and shared by everyone who shows them at that moment.

use crate::moves::Move;
use crate::{Animation, Model};
use glam::{Mat4, Vec3};
use mote_core::{glam, Value};
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{FRAC_PI_2, PI};
use std::rc::Rc;
use std::sync::Arc;

/// Pictures per second that poses are kept for; farther away only some of them are used.
const RATE: f32 = 120.0;
/// Poses to keep. Two hundred bones take 10 KB each, a person of 60 bones 3 KB.
const KEEP: usize = 6000;
/// Slower than this is standing, in metres per second; a little apart, so nobody flickers.
const STANDS: f32 = 0.12;
const WALKS: f32 = 0.25;

pub struct Step {
    pub name: String,
    clip: Arc<Animation>,
    loops: bool,
    /// Metres that one round of the move covers; none when it does not walk.
    pub stride: Option<f32>,
    rate: f32,
    /// All units are at the same moment who have walked as far.
    together: bool,
}

/// Moves by what the feet do. Several of one kind are spread over the units.
#[derive(Default)]
struct Gaits {
    stand: Vec<usize>,
    walk: Vec<usize>,
    /// Between walking and running.
    trot: Vec<usize>,
    run: Vec<usize>,
}

enum Entry {
    /// Whatever the feet do.
    Fixed(Vec<usize>),
    Gaits(Gaits),
}

/// What decides about the pose of a unit.
#[derive(Clone, Copy, Debug)]
pub struct Unit {
    pub id: i64,
    pub pose: i64,
    /// Seconds since the pose was set; infinite for a unit that always had it.
    pub age: f32,
    /// Metres walked, and metres per second.
    pub walked: f32,
    pub speed: f32,
    pub scale: f32,
}

/// What a unit showed in the last picture.
#[derive(Clone, Debug)]
pub struct Shown {
    now: Option<usize>,
    key: Key,
    age: f32,
    seen: f64,
    /// Fades out from this since that time.
    from: Option<(Key, f64)>,
}

/// A move and its 120th of a second; no move is the rest pose.
pub type Key = (u32, u32);
const REST: Key = (u32::MAX, 0);

/// Matrices of a pose.
pub struct Baked {
    /// Three rows for each joint of each skin.
    pub joints: Vec<[f32; 4]>,
    /// Places of the asked nodes in the model.
    pub nodes: Vec<Mat4>,
}

impl Shown {
    /// When it was last drawn.
    pub fn seen(&self) -> f64 {
        self.seen
    }
}

/// How a hand holds something: where its joints are, seen from the joint of the hand.
struct Grip {
    look: i64,
    /// Bits of the look that are read as a number, 0 when one shared bit is enough.
    mask: i64,
    /// Places in [`Baked::joints`], in rows.
    hand: usize,
    joints: Vec<(usize, Mat4)>,
}

impl Grip {
    fn holds(&self, look: i64) -> bool {
        if self.mask == 0 { self.look & look != 0 } else { (self.look ^ look) & self.mask == 0 }
    }
}

fn joint(rows: &[[f32; 4]], at: usize) -> Mat4 {
    Mat4::from_cols_array_2d(&[rows[at], rows[at + 1], rows[at + 2], [0.0, 0.0, 0.0, 1.0]]).transpose()
}

pub struct Cast {
    pub model: Arc<Model>,
    /// First joint of each skin in [`Baked::joints`].
    pub skins: Vec<u32>,
    pub steps: Vec<Step>,
    poses: BTreeMap<i64, Entry>,
    tracked: Vec<usize>,
    grips: Vec<Grip>,
    baked: HashMap<Key, Rc<Baked>>,
    /// Where a model that is not a person walks to.
    front: Option<Vec3>,
    /// Turns the model to look along -z, as units do, and gives it its size.
    pub turn: Mat4,
}

impl Cast {
    /// `moves` as in `CrowdInstance3D`. Problems leave out what they are about.
    pub fn new(model: Arc<Model>, moves: &Value, turn: f32, size: f32) -> (Cast, Vec<String>) {
        let mut first = 0;
        let skins = model.skins.iter().map(|s| {
            first += s.joints.len() as u32;
            first - s.joints.len() as u32
        }).collect();
        let mut c = Cast { model, skins, steps: vec![], poses: BTreeMap::new(), tracked: vec![], grips: vec![], baked: HashMap::new(), front: None, turn: Mat4::from_scale(Vec3::splat(size)) };
        let mut problems = vec![];
        let empty = BTreeMap::new();
        let given = moves.as_map().unwrap_or(&empty);
        for (key, v) in given {
            let Ok(pose) = key.parse::<i64>() else {
                problems.push(format!("moves: `{key}` is not the number of a pose. Example: {{\"0\": {{\"stand\": \"Idle\", \"walk\": \"Walk\", \"run\": \"Run\"}}, \"1\": \"Aim\"}}"));
                continue;
            };
            let gaits = v.as_map().filter(|m| !m.contains_key("move"));
            let entry = if let Some(m) = gaits {
                let mut g = Gaits::default();
                for (k, v) in m {
                    match k.as_str() {
                        "stand" => g.stand = c.steps_of(v, false, &mut problems),
                        "walk" => g.walk = c.steps_of(v, true, &mut problems),
                        "trot" => g.trot = c.steps_of(v, true, &mut problems),
                        "run" => g.run = c.steps_of(v, true, &mut problems),
                        _ => problems.push(format!("moves: pose {key} has `{k}`; there are only stand, walk, trot and run, or a single `move`")),
                    }
                }
                Entry::Gaits(g)
            } else {
                Entry::Fixed(c.steps_of(v, false, &mut problems))
            };
            c.poses.insert(pose, entry);
        }
        if !c.poses.contains_key(&0) {
            let g = c.usual();
            c.poses.insert(0, Entry::Gaits(g));
        }
        let front = match (&c.model.human, c.front) {
            (Ok(h), _) => Mat4::from_quat(h.facing()),
            // To the nearest quarter turn.
            (_, Some(f)) => Mat4::from_rotation_y((-f.x.atan2(f.z) / FRAC_PI_2).round() * FRAC_PI_2),
            _ => Mat4::IDENTITY,
        };
        c.turn = Mat4::from_rotation_y(PI + turn.to_radians()) * front * Mat4::from_scale(Vec3::splat(size));
        (c, problems)
    }

    /// The usual names, when a game does not say which moves it wants.
    fn usual(&mut self) -> Gaits {
        let mut find = |names: &[&str], walks| {
            let all: Vec<String> = self.model.animations.iter().map(|a| a.name.clone()).chain(self.model.human.is_ok().then(|| self.model.library.names().map(String::from)).into_iter().flatten()).collect();
            let name = names.iter().find_map(|n| all.iter().find(|a| a.eq_ignore_ascii_case(n)))?;
            self.step(name, walks, &BTreeMap::new()).ok()
        };
        let stand = find(&["idle", "idle_loop", "standing"], false).into_iter().collect();
        let walk = find(&["walk", "walk_loop", "walking"], true).into_iter().collect();
        let run = find(&["run", "run_loop", "jog_fwd_loop", "running", "sprint_loop"], true).into_iter().collect();
        Gaits { stand, walk, trot: vec![], run }
    }

    fn steps_of(&mut self, v: &Value, walks: bool, problems: &mut Vec<String>) -> Vec<usize> {
        let one = std::slice::from_ref(v);
        let mut out = vec![];
        for v in if let Value::List(l) = v { l } else { one } {
            let empty = BTreeMap::new();
            let more = v.as_map().unwrap_or(&empty);
            if let Some(k) = more.keys().find(|k| !matches!(k.as_str(), "move" | "speed" | "rate" | "loop" | "stride" | "legs" | "together")) {
                problems.push(format!("moves: a move has `{k}`; there are only move, speed, rate, loop, stride, legs and together"));
            }
            match self.step(more.get("move").unwrap_or(v).as_str(), walks, more) {
                Ok(i) => out.push(i),
                Err(e) => problems.push(format!("moves: {e}")),
            }
        }
        out
    }

    fn step(&mut self, name: &str, walks: bool, more: &BTreeMap<String, Value>) -> Result<usize, String> {
        let model = self.model.clone();
        let size = self.turn.y_axis.length();
        let mut clip = model.animation(name).ok_or_else(|| model.no_animation(name))?;
        let mut stride = None;
        let mut loops = true;
        let part = more.get("stride").map(|v| v.as_f32().clamp(0.1, 1.0));
        if part.is_some() && !(walks && model.human.is_ok()) {
            return Err(format!("`stride` of `{name}` shortens the steps of a person who walks or runs, and this is something else"));
        }
        let legs = more.get("legs").map(Value::as_f32).filter(|l| *l > 0.0);
        if let Ok(human) = &model.human {
            let own = model.animations.iter().any(|a| a.name == name);
            let read = own.then(|| Move::record(name, clip.length, &model.nodes, &model.order, human, |t| model.sample(name, t)));
            if let Some(m) = read.as_ref().or(model.library.find(name).map(|m| &**m)) {
                loops = m.loops;
                stride = Some(m.pace * human.leg * m.seconds * size).filter(|s| *s > 0.0);
                if own && walks && m.travel.length() > 0.1 {
                    // The crowd moves the unit, so the move must stay in place.
                    clip = Arc::new(human.bake(&model, m));
                }
                if let Some(part) = part {
                    clip = model.shorter(name, human, m, part);
                    stride = stride.map(|s| s * part);
                }
                if let Some(legs) = legs {
                    clip = model.as_on_legs(name, human, m, legs / (human.leg * size));
                    stride = Some(m.pace * legs * m.seconds).filter(|s| *s > 0.0);
                }
            }
        }
        if model.human.is_err() && walks {
            if let Some(v) = tread(&model, &clip) {
                stride = Some(v.length() * clip.length * size);
                self.front.get_or_insert(-v);
            }
        }
        if let Some(v) = more.get("speed") {
            stride = Some(v.as_f32() * clip.length).filter(|s| *s > 0.0);
        }
        let together = more.get("together").is_some_and(Value::as_bool);
        if let Some(v) = more.get("loop") {
            loops = v.as_bool();
        }
        if walks && stride.is_none() {
            return Err(format!("no foot of `{name}` stays on the ground, so give the speed in metres per second that fits it: {{\"move\": \"{name}\", \"speed\": 1.4}}"));
        }
        self.steps.push(Step { name: name.into(), clip, loops: loops || walks, stride, rate: more.get("rate").map_or(1.0, Value::as_f32), together });
        Ok(self.steps.len() - 1)
    }

    /// `grips` as in `CrowdInstance3D`.
    pub fn hold(&mut self, grips: &Value) -> Vec<String> {
        let mut problems = vec![];
        self.grips.clear();
        for (bone, v) in grips.as_map().into_iter().flatten() {
            for v in if let Value::List(l) = v { l.as_slice() } else { std::slice::from_ref(v) } {
                if let Err(e) = v.as_map().ok_or("needs a move and a look".to_string()).and_then(|m| self.grip(bone, m)) {
                    problems.push(format!("grips: {bone}: {e}. Example: {{\"RightHand\": {{\"move\": \"Sword_Idle\", \"look\": 4}}}}"));
                }
            }
        }
        problems
    }

    fn grip(&mut self, bone: &str, given: &BTreeMap<String, Value>) -> Result<(), String> {
        let (Some(name), Some(look)) = (given.get("move"), given.get("look")) else { return Err("needs a move and a look".into()) };
        let mask = given.get("look_mask").map_or(0, Value::as_i64);
        let model = self.model.clone();
        let hand = model.nodes.iter().position(|n| n.name == bone).ok_or("the model has no such bone")?;
        let clip = model.animation(name.as_str()).ok_or_else(|| model.no_animation(name.as_str()))?;
        let mut pose = model.rest_pose();
        clip.apply(0.0, &mut pose);
        let globals = model.globals(&pose);
        let below = |mut n: usize| loop {
            match model.nodes[n].parent {
                Some(p) if p == hand => return true,
                Some(p) => n = p,
                None => return false,
            }
        };
        for (s, skin) in model.skins.iter().enumerate() {
            let Some(h) = skin.joints.iter().position(|j| *j == hand) else { continue };
            let all = model.joint_matrices(s, &globals);
            let back = all[h].inverse();
            let first = self.skins[s] as usize;
            let joints = skin.joints.iter().enumerate().filter(|(_, j)| below(**j)).map(|(i, _)| ((first + i) * 3, back * all[i])).collect();
            self.grips.push(Grip { look: look.as_i64(), mask, hand: (first + h) * 3, joints });
        }
        Ok(())
    }

    /// Whether units with this look hold something, as a number for equal ones.
    pub fn holds(&self, look: i64) -> u64 {
        self.grips.iter().enumerate().filter(|(_, g)| g.holds(look)).fold(0, |all, (i, _)| all | 1 << (i % 64))
    }

    /// Whether the hand with this joint is closed around something, for a unit with this look.
    pub fn is_closed(&self, look: i64, joint: usize) -> bool {
        self.grips.iter().any(|g| g.hand == joint * 3 && g.holds(look))
    }

    /// Closes the hands of a unit with this look.
    pub fn close(&self, look: i64, joints: &mut [[f32; 4]]) {
        for g in self.grips.iter().filter(|g| g.holds(look)) {
            let hand = joint(joints, g.hand);
            for (at, own) in &g.joints {
                let m = hand * *own;
                joints[*at..at + 3].copy_from_slice(&[m.row(0).into(), m.row(1).into(), m.row(2).into()]);
            }
        }
    }

    /// Which nodes of the model [`Baked::nodes`] has.
    pub fn track(&mut self, nodes: Vec<usize>) {
        if self.tracked != nodes {
            self.tracked = nodes;
            self.baked.clear();
        }
    }

    fn choose(&self, u: &Unit, before: Option<usize>) -> (Option<usize>, bool) {
        let pick = |l: &[usize]| if l.is_empty() { None } else { Some(l[(mix(u.id) >> 32) as usize % l.len()]) };
        let g = match self.poses.get(&u.pose).or_else(|| self.poses.get(&0)) {
            Some(Entry::Fixed(l)) => return (pick(l), true),
            Some(Entry::Gaits(g)) => g,
            None => return (None, false),
        };
        let was = |l: &[usize]| before.is_some_and(|b| l.contains(&b));
        let moving = was(&g.walk) || was(&g.trot) || was(&g.run);
        let speed = u.speed / u.scale.max(0.01);
        if speed < if moving { STANDS } else { WALKS } {
            return (pick(&g.stand), false);
        }
        let pace = |i: usize, or: f32| { let s = &self.steps[i]; s.stride.map_or(or, |l| l / s.clip.length * s.rate) };
        let mut best: Option<(usize, f32)> = None;
        for (gait, or) in [(&g.walk, 1.4), (&g.trot, 2.5), (&g.run, 4.0)] {
            let Some(i) = pick(gait) else { continue };
            let own = pace(i, or);
            // Between the two speeds, nearer to the one it already shows.
            if best.is_none_or(|(_, slower)| speed > (slower * own).sqrt() * if was(gait) { 0.93 } else { 1.07 }) {
                best = Some((i, own));
            } else {
                break;
            }
        }
        let best = best.map(|b| b.0);
        (best.or(pick(&g.stand)), false)
    }

    /// The pose of a unit now: one, or two and how much of the second. `coarse` is 1 near, more far
    /// away; `fade` is in seconds.
    pub fn show(&self, u: &Unit, last: &mut Option<Shown>, clock: f64, coarse: u32, fade: f32) -> (Key, Option<(Key, f32)>) {
        // After a rewind or some time out of sight there is nothing to fade from.
        let before = last.take().filter(|l| (0.0..0.5).contains(&(clock - l.seen)));
        let (step, fixed) = self.choose(u, before.as_ref().and_then(|b| b.now));
        let key = step.map_or(REST, |i| (i as u32, self.time(i, u, fixed, clock, coarse)));
        let from = before.as_ref().and_then(|b| {
            let again = fixed && u.age < b.age && u.age.is_finite();
            if b.now != step || again { Some((b.key, clock)) } else { b.from }
        }).filter(|f| clock - f.1 < fade as f64);
        *last = Some(Shown { now: step, key, age: u.age, seen: clock, from });
        match from {
            Some((old, since)) => {
                let k = (clock - since) as f32 / fade;
                (old, Some((key, k * k * (3.0 - 2.0 * k))))
            }
            None => (key, None),
        }
    }

    fn time(&self, i: usize, u: &Unit, fixed: bool, clock: f64, coarse: u32) -> u32 {
        let s = &self.steps[i];
        let len = s.clip.length;
        // Units stand and walk each in their own rhythm.
        let own = if s.together { 0.0 } else { (mix(u.id) & 0xffff) as f32 / 65536.0 };
        let round = |t: f64| (t / len.max(1e-3) as f64 + own as f64).rem_euclid(1.0) as f32 * len;
        let t = if fixed && u.age.is_finite() {
            let t = u.age * s.rate;
            if s.loops { t.rem_euclid(len.max(1e-3)) } else { t.min(len) }
        } else if fixed && !s.loops {
            len
        } else if let Some(stride) = s.stride.filter(|_| !fixed && u.speed > 0.0) {
            round((u.walked / (stride * u.scale.max(0.01))) as f64 * len as f64)
        } else {
            round(clock * s.rate as f64)
        };
        let coarse = coarse.max(1);
        ((t * RATE / coarse as f32).round() as u32 * coarse).min((len * RATE).ceil() as u32)
    }

    pub fn pose(&mut self, key: Key) -> Rc<Baked> {
        if let Some(b) = self.baked.get(&key) {
            return b.clone();
        }
        let m = &self.model;
        let mut pose = m.rest_pose();
        if let Some(s) = self.steps.get(key.0 as usize) {
            s.clip.apply((key.1 as f32 / RATE).min(s.clip.length), &mut pose);
        }
        let globals = m.globals(&pose);
        let joints = (0..m.skins.len()).flat_map(|s| m.joint_matrices(s, &globals)).flat_map(|m| [m.row(0).into(), m.row(1).into(), m.row(2).into()]).collect();
        let b = Rc::new(Baked { joints, nodes: self.tracked.iter().map(|n| globals[*n]).collect() });
        if self.baked.len() >= KEEP {
            self.baked.clear();
        }
        self.baked.insert(key, b.clone());
        b
    }

    pub fn between(&mut self, a: Key, b: Key, k: f32) -> Baked {
        let (a, b) = (self.pose(a), self.pose(b));
        Baked {
            joints: a.joints.iter().zip(&b.joints).map(|(a, b)| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)).collect(),
            nodes: a.nodes.iter().zip(&b.nodes).map(|(a, b)| *a * (1.0 - k) + *b * k).collect(),
        }
    }
}

/// How the ground passes under any creature: the velocity of its feet while they are down.
fn tread(model: &Model, clip: &Animation) -> Option<Vec3> {
    let keys = ((clip.length * 30.0).ceil() as usize).max(4);
    let step = clip.length / keys as f32;
    let paths: Vec<Vec<Mat4>> = (0..=keys).map(|k| {
        let mut p = model.rest_pose();
        clip.apply(k as f32 * step, &mut p);
        model.globals(&p)
    }).collect();
    let mut joints: Vec<usize> = model.skins.iter().flat_map(|s| s.joints.iter().copied()).collect();
    joints.sort_unstable();
    joints.dedup();
    let height = |k: usize, j: usize| paths[k][j].w_axis.y;
    let low = |j: usize| (0..=keys).map(|k| height(k, j)).fold(f32::MAX, f32::min);
    let ground = joints.iter().map(|j| low(*j)).fold(f32::MAX, f32::min);
    let near = (model.max.y - model.min.y) * 0.06;
    let mut moves = vec![];
    for j in joints {
        let (low, high) = (low(j), (0..=keys).map(|k| height(k, j)).fold(f32::MIN, f32::max));
        // A root bone lies on the ground too, but is never lifted.
        if low > ground + near || high - low < near * 0.3 {
            continue;
        }
        let down = |k: usize| height(k, j) < low + (high - low) * 0.2;
        moves.extend((0..keys).filter(|k| down(*k) && down(k + 1)).map(|k| (paths[k + 1][j].w_axis - paths[k][j].w_axis).truncate().with_y(0.0) / step));
    }
    // Some lift their feet so little that they are near the ground on the way back too.
    let way = moves.iter().sum::<Vec3>().normalize_or_zero();
    let mut speeds: Vec<f32> = moves.iter().map(|v| v.dot(way)).filter(|s| *s > 0.0).collect();
    speeds.sort_by(f32::total_cmp);
    // Toes, and the moments of touching and leaving the ground, are slower.
    let speed = *speeds.get(speeds.len() * 3 / 4)?;
    (speed > near).then_some(way * speed)
}

/// Spreads ids that follow each other.
fn mix(id: i64) -> u64 {
    let x = (id as u64 ^ (id as u64) >> 29).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (x ^ x >> 32).wrapping_mul(0x94d0_49bb_1331_11eb)
}
