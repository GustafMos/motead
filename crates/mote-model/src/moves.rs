//! Moves for any human skeleton, in files `packs/<pack>.moves` that `mote packs` makes from
//! bought or downloaded animation packs.

use crate::human::{root_bone, root_motion, Human, BONES, FINGERS};
use crate::{Animation, Model, ModelNode, Pose};
use glam::{Mat4, Quat, Vec3};
use mote_core::{glam, AssetSource};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// For every message about a pack that is not there.
pub const GET: &str = "Animation packs are an optional extra that is not part of Mote; everyone gets them from their makers. Universal Animation Library by Quaternius: https://quaternius.itch.io/universal-animation-library and https://quaternius.itch.io/universal-animation-library-2 (each has a free edition). `mote packs` tells where to put them";

const MAGIC: &[u8; 8] = b"MOTEMV01";
/// Keys per second. Packs are made with 24 or 30.
pub const RATE: f32 = 30.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub name: String,
    pub seconds: f32,
    /// Ends as it begins.
    pub loops: bool,
    /// How far the character went, in leg lengths: x left, z forward. The move itself stays in place.
    pub travel: Vec3,
    /// Leg lengths per second over the ground that fit the feet; 0 when they do not walk.
    pub pace: f32,
    keys: usize,
    /// By bone; one key when it does not change, none when the pack does not move it.
    turns: Vec<Vec<Quat>>,
    hips: Vec<Vec3>,
}

impl Move {
    pub fn keys(&self) -> usize {
        self.keys
    }
    pub fn time(&self, key: usize) -> f32 {
        self.seconds * key as f32 / (self.keys - 1).max(1) as f32
    }
    pub(crate) fn turn(&self, bone: usize, key: usize) -> Option<Quat> {
        let t = &self.turns[bone];
        t.get(key.min(t.len().wrapping_sub(1))).copied()
    }
    pub(crate) fn hips(&self, key: usize) -> Vec3 {
        self.hips[key]
    }

    /// Read a move off a skeleton. `pose` gives the local transforms at a time.
    pub fn record(name: &str, seconds: f32, nodes: &[ModelNode], order: &[usize], human: &Human, pose: impl Fn(f32) -> Pose) -> Move {
        let globals = |p: &Pose| {
            let mut out = vec![Mat4::IDENTITY; nodes.len()];
            for i in order {
                let l = p.locals[*i].matrix();
                out[*i] = nodes[*i].parent.map_or(l, |q| out[q] * l);
            }
            out
        };
        let rest = globals(&Pose { locals: nodes.iter().map(|n| n.rest).collect(), weights: vec![] });
        let root = root_bone(nodes, human);
        let keys = ((seconds * RATE).ceil() as usize + 1).max(1);
        let step = seconds / (keys - 1).max(1) as f32;
        let mut turns: Vec<Vec<Quat>> = vec![vec![]; BONES.len()];
        let (mut hips, mut feet) = (vec![], vec![]);
        let mut gone = [Vec3::ZERO; 2];
        for k in 0..keys {
            let g = globals(&pose(k as f32 * step));
            let moved = root.map_or(Mat4::IDENTITY, |r| root_motion(&rest[r], &g[r]));
            let (t, h) = human.read(&g, moved);
            for (out, q) in turns.iter_mut().zip(t) {
                // The same turn has two signs; neighbours must agree.
                out.extend(q.map(|q| if out.last().is_some_and(|l: &Quat| l.dot(q) < 0.0) { -q } else { q }));
            }
            hips.push(h);
            feet.push([16, 20].map(|f| human.place(&g, moved, f)));
            let place = human.place(&rest, moved.inverse(), 0).unwrap_or_default();
            if k == 0 {
                gone[0] = place;
            }
            gone[1] = place;
        }
        // Some loops leave out the last picture, which is the first again. So the way back may be as
        // long as the longest step.
        // Fingers may jump; nobody sees it.
        let angle = |a: Quat, b: Quat| 1.0 - a.dot(b).abs();
        let back = |t: &Vec<Quat>| t.is_empty() || angle(t[0], t[keys - 1]) < t.windows(2).map(|w| angle(w[0], w[1])).fold(0.005, f32::max) * 1.5;
        let sink = hips.windows(2).map(|w: &[Vec3]| w[0].distance(w[1])).fold(0.05, f32::max);
        let loops = seconds > 0.2 && turns[..FINGERS].iter().all(back) && hips[0].distance(hips[keys - 1]) <= sink * 1.5;
        for t in &mut turns {
            if t.iter().all(|q| q.dot(t[0]).abs() > 0.999_999_5) {
                t.truncate(1);
            }
        }
        let travel = (gone[1] - gone[0]).with_y(0.0);
        let pace = if travel.length() > 0.1 { travel.length() / seconds } else if loops { pace(&feet, step) } else { 0.0 };
        Move { name: name.into(), seconds, loops, travel, pace, keys, turns, hips }
    }

    /// The same move as on legs `part` times as long: the hips as high over the ground and the feet as far below them.
    /// For what has one height for everybody, such as a saddle. Knees bend or stretch as they must.
    pub fn as_on_legs(&self, part: f32) -> Move {
        let mut m = self.clone();
        m.travel *= part;
        m.pace *= part;
        m.hips.iter_mut().for_each(|h| *h = Vec3::new(h.x * part, (1.0 + h.y) * part - 1.0, h.z * part));
        for l in &LEGS {
            let half = |bone: usize, k: usize| self.turn(bone, k).map(|q| q * Vec3::NEG_Y * 0.5);
            let new: Option<Vec<[Quat; 2]>> = (0..self.keys).map(|k| {
                let (thigh, shin) = (half(l[0], k)?, half(l[1], k)?);
                let was = thigh + shin;
                let to = (was * part).clamp_length(0.3, 0.999);
                let (way, along) = (to.normalize(), to.length() / 2.0);
                let knee = (thigh - way * thigh.dot(way)).try_normalize().unwrap_or(Vec3::Z);
                let new = way * along + knee * (0.25 - along * along).max(0.0).sqrt();
                let a = Quat::from_rotation_arc((thigh * 2.0).normalize(), new.normalize());
                let b = Quat::from_rotation_arc((shin * 2.0).normalize(), (to - new).normalize());
                Some([a * self.turn(l[0], k)?, b * self.turn(l[1], k)?])
            }).collect();
            let Some(new) = new else { continue };
            for i in 0..2 {
                let t = &mut m.turns[l[i]];
                t.clear();
                for q in new.iter().map(|q| q[i]) {
                    t.push(if t.last().is_some_and(|p: &Quat| p.dot(q) < 0.0) { -q } else { q });
                }
            }
        }
        m
    }

    /// The same walk or run with shorter steps: `part` of the way in the same time. Feet stay on the
    /// ground, knees lift less, the body bobs and leans and the arms swing less.
    pub fn shorter(&self, part: f32) -> Move {
        let mut m = self.clone();
        m.pace *= part;
        m.travel *= part;
        let calm = part.sqrt();
        for t in &mut m.turns[..FINGERS.min(LEGS[0][0])] {
            ease(t, calm);
        }
        for t in &mut m.turns[LEGS[1][3] + 1..] {
            ease(t, calm);
        }
        // Who runs slower leans forward less.
        for t in &mut m.turns[..6] {
            let Some(middle) = middle(t) else { continue };
            let upright = near(Quat::IDENTITY, middle, part) * middle.conjugate();
            t.iter_mut().for_each(|q| *q = upright * *q);
        }
        let mean = self.hips.iter().sum::<Vec3>() / self.keys as f32;
        m.hips.iter_mut().for_each(|h| *h = mean + (*h - mean) * calm);
        // Both parts of a leg are about half of it.
        let part_of = |bone: usize, k: usize| self.turn(bone, k).map(|q| q * Vec3::NEG_Y * 0.5);
        let feet: Option<Vec<[[Vec3; 2]; 2]>> = (0..self.keys).map(|k| {
            let leg = |l: &[usize; 4]| Some([part_of(l[0], k)?, part_of(l[1], k)?]);
            Some([leg(&LEGS[0])?, leg(&LEGS[1])?])
        }).collect();
        let Some(old) = feet else { return m };
        let ground = (0..self.keys).flat_map(|k| old[k].map(|[a, b]| self.hips[k].y + a.y + b.y)).fold(f32::MAX, f32::min);
        let high = (0..self.keys).flat_map(|k| old[k].map(|[a, b]| self.hips[k].y + a.y + b.y)).fold(f32::MIN, f32::max);
        let lift = |k: usize, s: usize| self.hips[k].y + old[k][s][0].y + old[k][s][1].y - ground;
        let place = |k: usize, s: usize| {
            let f = old[k][s][0] + old[k][s][1];
            Vec3::new(f.x, ground + lift(k, s) * calm - m.hips[k].y, f.z * part)
        };
        // Legs that reach less far would bend more, so the hips come up until they are as long as before.
        let reach = old.iter().flatten().map(|[a, b]| (*a + *b).length()).fold(0.0, f32::max);
        let up = (0..self.keys).flat_map(|k| [place(k, 0), place(k, 1)]).map(|p| (reach * reach - p.x * p.x - p.z * p.z).max(0.0).sqrt() + p.y).fold(f32::MAX, f32::min).max(0.0);
        let mut turns = m.turns.clone();
        for (s, l) in LEGS.iter().enumerate() {
            let turn = |b: usize, k: usize| self.turn(b, k).unwrap_or_default();
            // How the foot stands when it is flat on the ground.
            let flat = (0..self.keys).min_by(|a, b| lift(*a, s).total_cmp(&lift(*b, s))).map_or(Quat::IDENTITY, |k| turn(l[2], k));
            for b in l {
                turns[*b].clear();
            }
            for k in 0..self.keys {
                let [thigh, shin] = old[k][s];
                let to = place(k, s) - Vec3::Y * up;
                let to = to.clamp_length(0.3, 0.999);
                let way = to.normalize();
                // The knee stays on its side of the way from hip to foot.
                let was = (thigh + shin).normalize();
                let side = (thigh - was * thigh.dot(was)).try_normalize().filter(|_| thigh.dot(shin) < 0.2499).unwrap_or(Vec3::Z);
                let side = Quat::from_rotation_arc(was, way) * side;
                let knee = (side - way * side.dot(way)).normalize();
                let along = to.length() / 2.0;
                let new = way * along + knee * (0.25 - along * along).max(0.0).sqrt();
                let a = Quat::from_rotation_arc((thigh * 2.0).normalize(), new.normalize());
                let b = Quat::from_rotation_arc((shin * 2.0).normalize(), (to - new).normalize());
                let foot = turn(l[2], k);
                let air = (lift(k, s) / (high - ground).max(1e-3) * 4.0).clamp(0.0, 1.0);
                let stands = near(flat, foot, calm);
                let new_foot = near(stands, b * foot, air);
                let bend = new_foot * foot.conjugate();
                for (i, q) in [a * turn(l[0], k), b * turn(l[1], k), new_foot, bend * turn(l[3], k)].into_iter().enumerate() {
                    if self.turns[l[i]].is_empty() {
                        continue;
                    }
                    let t = &mut turns[l[i]];
                    t.push(if t.last().is_some_and(|p: &Quat| p.dot(q) < 0.0) { -q } else { q });
                }
            }
        }
        m.turns = turns;
        m.hips.iter_mut().for_each(|h| h.y += up);
        m
    }
}

/// Upper leg, lower leg, foot and toes of both sides in [`BONES`].
const LEGS: [[usize; 4]; 2] = [[14, 15, 16, 17], [18, 19, 20, 21]];

fn near(a: Quat, b: Quat, k: f32) -> Quat {
    a.slerp(if a.dot(b) < 0.0 { -b } else { b }, k)
}

fn middle(turns: &[Quat]) -> Option<Quat> {
    let first = *turns.first()?;
    let sum = turns.iter().fold(glam::Vec4::ZERO, |a, q| a + glam::Vec4::from(if q.dot(first) < 0.0 { -*q } else { *q }));
    Some(Quat::from_vec4(sum).normalize())
}

/// Less of a swing around the middle of it.
fn ease(turns: &mut [Quat], part: f32) {
    let Some(middle) = middle(turns) else { return };
    turns.iter_mut().for_each(|q| *q = near(middle, *q, part));
}

/// Speed over the ground that fits the feet: that of a foot while it is down.
fn pace(feet: &[[Option<Vec3>; 2]], step: f32) -> f32 {
    let mut speeds = vec![];
    for side in 0..2 {
        let Some(way) = feet.iter().map(|f| f[side]).collect::<Option<Vec<Vec3>>>() else { return 0.0 };
        let (low, high) = way.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
        let down = |p: Vec3| p.y < low + (high - low) * 0.15;
        speeds.extend(way.windows(2).filter(|w| down(w[0]) && down(w[1])).map(|w| (w[1] - w[0]).with_y(0.0).length() / step));
    }
    speeds.sort_by(f32::total_cmp);
    speeds.get(speeds.len() * 3 / 4).copied().filter(|s| *s > 0.15).unwrap_or(0.0)
}

/// The moves of a pack as a file.
pub fn write(moves: &[Move], about: Json) -> Vec<u8> {
    let list: Vec<Json> = moves
        .iter()
        .map(|m| {
            let bones: Vec<usize> = m.turns.iter().map(|t| if t.is_empty() { 0 } else { t.len().min(2) }).collect();
            json!({"name": m.name, "seconds": m.seconds, "loops": m.loops, "travel": m.travel.to_array(), "pace": m.pace, "keys": m.keys, "bones": bones})
        })
        .collect();
    let head = serde_json::to_vec(&json!({"about": about, "bones": BONES, "moves": list})).expect("plain values");
    let mut o = (head.len() as u32).to_le_bytes().to_vec();
    o.extend(head);
    for m in moves {
        for t in m.turns.iter().filter(|t| !t.is_empty()) {
            // Steps from key to key are small and pack well.
            for c in 0..4 {
                let mut last = 0i16;
                for q in t {
                    let v = (q.to_array()[c] * 32767.0).round() as i16;
                    o.extend(v.wrapping_sub(last).to_le_bytes());
                    last = v;
                }
            }
        }
        for c in 0..3 {
            m.hips.iter().for_each(|h| o.extend(h.to_array()[c].to_le_bytes()));
        }
    }
    [&MAGIC[..], &(o.len() as u64).to_le_bytes(), &miniz_oxide::deflate::compress_to_vec(&o, 9)].concat()
}

/// What `write` made: the moves, and what is known about the pack.
pub fn read(data: &[u8]) -> Result<(Vec<Move>, Json), String> {
    let bad = || "damaged moves file; run `mote packs` to make it again".to_string();
    let body = data.strip_prefix(MAGIC).ok_or_else(bad)?;
    let (len, body) = body.split_at_checked(8).ok_or_else(bad)?;
    let len = u64::from_le_bytes(len.try_into().expect("8 bytes")) as usize;
    let o = miniz_oxide::inflate::decompress_to_vec_with_limit(body, len.min(1 << 30)).map_err(|_| bad())?;
    parse(&o).ok_or_else(bad)
}

fn parse(o: &[u8]) -> Option<(Vec<Move>, Json)> {
    let (n, rest) = o.split_at_checked(4)?;
    let (head, mut rest) = rest.split_at_checked(u32::from_le_bytes(n.try_into().ok()?) as usize)?;
    let head: Json = serde_json::from_slice(head).ok()?;
    // Names, so the list of bones can grow.
    let bones: Vec<Option<usize>> = head["bones"].as_array()?.iter().map(|b| BONES.iter().position(|x| Some(*x) == b.as_str())).collect();
    let mut take = |n: usize| {
        let (a, b) = rest.split_at_checked(n)?;
        rest = b;
        Some(a)
    };
    let mut out = vec![];
    for m in head["moves"].as_array()? {
        let keys = m["keys"].as_u64()? as usize;
        if keys == 0 || keys > 1 << 20 {
            return None;
        }
        let f = |v: &Json| v.as_f64().map(|x| x as f32);
        let mut turns = vec![vec![]; BONES.len()];
        for (b, kind) in bones.iter().zip(m["bones"].as_array()?) {
            let n = match kind.as_u64()? {
                0 => continue,
                1 => 1,
                _ => keys,
            };
            let raw = take(n * 8)?;
            let mut parts = [const { vec![] }; 4];
            for (c, part) in parts.iter_mut().enumerate() {
                let mut last = 0i16;
                *part = raw[c * n * 2..][..n * 2].chunks(2).map(|x| { last = last.wrapping_add(i16::from_le_bytes([x[0], x[1]])); last as f32 }).collect::<Vec<f32>>();
            }
            let q = |k: usize| Quat::from_xyzw(parts[0][k], parts[1][k], parts[2][k], parts[3][k]);
            let list: Vec<Quat> = (0..n).map(|k| if q(k).length_squared() > 0.0 { q(k).normalize() } else { Quat::IDENTITY }).collect();
            if let Some(b) = b {
                turns[*b] = list;
            }
        }
        let raw = take(keys * 12)?;
        let at = |k: usize| f32::from_le_bytes(raw[k * 4..][..4].try_into().expect("4 bytes"));
        let hips = (0..keys).map(|k| Vec3::new(at(k), at(keys + k), at(2 * keys + k))).collect();
        let t = m["travel"].as_array()?;
        out.push(Move { name: m["name"].as_str()?.into(), seconds: f(&m["seconds"])?, loops: m["loops"].as_bool()?, travel: Vec3::new(f(t.first()?)?, f(t.get(1)?)?, f(t.get(2)?)?), pace: f(&m["pace"])?, keys, turns, hips });
    }
    Some((out, head["about"].clone()))
}

/// All moves that a game can use.
#[derive(Default)]
pub struct Library {
    /// Pack, its moves in the order of the pack, and what is known about it.
    pub packs: BTreeMap<String, (Vec<Arc<Move>>, Json)>,
    pub problems: Vec<String>,
}

/// `packs/a.moves` → `a`.
fn pack_of(path: &str) -> Option<&str> {
    path.strip_prefix("packs/")?.strip_suffix(".moves").filter(|n| !n.contains('/'))
}

impl Library {
    pub fn open(assets: &dyn AssetSource) -> Library {
        let mut l = Library::default();
        for f in assets.list() {
            let Some(name) = pack_of(&f) else { continue };
            match assets.read(&f).ok_or("cannot be read".to_string()).and_then(|d| read(&d)) {
                Ok((moves, about)) => {
                    l.packs.insert(name.into(), (moves.into_iter().map(Arc::new).collect(), about));
                }
                Err(e) => l.problems.push(format!("{f}: {e}")),
            }
        }
        l
    }

    /// A move by name, or by `pack/name` when two packs have the same.
    pub fn find(&self, name: &str) -> Option<&Arc<Move>> {
        let own = |(moves, _): &'_ (Vec<Arc<Move>>, Json), n: &str| moves.iter().position(|m| m.name == n);
        if let Some((pack, n)) = name.split_once('/') {
            if let Some(p) = self.packs.get(pack) {
                return own(p, n).map(|i| &p.0[i]);
            }
        }
        self.packs.values().find_map(|p| own(p, name).map(|i| &p.0[i]))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.packs.values().flat_map(|p| p.0.iter().map(|m| &*m.name))
    }
}

impl Model {
    /// An animation of the file, or a move from a pack when the model is a person.
    pub fn animation(&self, name: &str) -> Option<Arc<Animation>> {
        if name.is_empty() {
            return None;
        }
        if let Some(a) = self.animations.iter().find(|a| a.name == name) {
            return Some(a.clone());
        }
        let (Ok(human), Some(m)) = (&self.human, self.library.find(name)) else { return None };
        let mut baked = self.baked.lock().unwrap_or_else(|e| e.into_inner());
        Some(baked.entry(name.into()).or_insert_with(|| Arc::new(human.bake(self, m))).clone())
    }

    /// A move of a person with shorter steps, see [`Move::shorter`].
    pub(crate) fn shorter(&self, name: &str, human: &Human, m: &Move, part: f32) -> Arc<Animation> {
        let mut baked = self.baked.lock().unwrap_or_else(|e| e.into_inner());
        baked.entry(format!("{name} x{part}")).or_insert_with(|| Arc::new(human.bake(self, &m.shorter(part)))).clone()
    }

    /// A move of a person as on other legs, see [`Move::as_on_legs`].
    pub(crate) fn as_on_legs(&self, name: &str, human: &Human, m: &Move, part: f32) -> Arc<Animation> {
        let mut baked = self.baked.lock().unwrap_or_else(|e| e.into_inner());
        baked.entry(format!("{name} legs{part}")).or_insert_with(|| Arc::new(human.bake(self, &m.as_on_legs(part)))).clone()
    }

    /// Error text for an animation that does not exist.
    pub fn no_animation(&self, name: &str) -> String {
        let own: Vec<&str> = self.animations.iter().map(|a| &*a.name).collect();
        let mut out = format!("{} has no animation `{name}`.", self.path);
        let packs: Vec<&str> = if self.human.is_ok() { self.library.names().collect() } else { vec![] };
        let near = mote_core::registry::suggest(name, own.iter().chain(&packs).copied());
        if let Some(s) = near {
            out += &format!(" Did you mean `{s}`?");
        }
        let pack = name.split_once('/').map(|n| n.0).filter(|p| !self.library.packs.contains_key(*p));
        out += &format!(" Animations: {}", if own.is_empty() { "none of its own".into() } else { own.join(", ") });
        match &self.human {
            Ok(_) if packs.is_empty() => out += &format!(". It is a person, so it can use the moves of an animation pack. {GET}"),
            Ok(_) => {
                out += &format!(", and {} moves from packs, see `packs`", packs.len());
                if let Some(p) = pack {
                    out += &format!(". The pack `{p}` is not there. {GET}");
                } else if near.is_none() {
                    out += &format!(". Perhaps it is in a pack that is not there. {GET}");
                }
            }
            Err(missing) if self.library.find(name).is_some() => out += &format!(". A pack has this move, but the model is not recognised as a person; bones not found: {missing}"),
            Err(_) => {}
        }
        out
    }
}
