//! How animals move: footfalls, reach and bend, all computed. No recordings.
//!
//! A [`Pose`] is a row of numbers, so that two of them can be mixed. Feet have places on the ground, and the legs
//! reach for them; angles are radians, lengths in the measure of the shape (about 1 at the withers).

use super::form::Part;
use super::Age;
use super::shape::{Shape, Species};
use crate::glb::Motion;
use crate::maths::*;

// Where a pose keeps what.
const AT: usize = 0; // x, y, z of the pelvis
const HIPS: usize = 3; // lift, yaw, roll: all turns are these three
const SPINE: usize = 6;
const CHEST: usize = 9;
const NECK: usize = 12;
const NECK2: usize = 15;
const HEAD: usize = 18;
const JAW: usize = 21;
const EARS: usize = 22;
const TAIL: usize = 24; // four times lift, yaw
const LEGS: usize = 32; // four times: x, y, z of the toe, how much it goes with the body, cannon, toe
const TIED: usize = 56; // how much the hocks bend together with the knees, instead of as the cannon says
const STIFF: usize = 57; // how straight the front knees stay on a foot that stands
const ALL: usize = 58;
const PER: usize = 6;

/// Left front, right front, left back, right back.
#[derive(Clone, Copy)]
struct Pose([f32; ALL]);

impl Pose {
    fn rest() -> Pose { Pose([0.0; ALL]).set(TIED, &[1.0, 1.0]) }
    /// The cannons lie as the pose says, for legs that are folded away.
    fn loose(self) -> Pose { self.set(TIED, &[0.0, 0.0]) }
    fn set(mut self, at: usize, v: &[f32]) -> Pose { self.0[at..at + v.len()].copy_from_slice(v); self }
    fn add(mut self, at: usize, v: &[f32]) -> Pose { v.iter().enumerate().for_each(|(i, v)| self.0[at + i] += v); self }
    fn leg(self, i: usize, v: [f32; PER]) -> Pose { self.set(LEGS + i * PER, &v) }
    /// The same for both sides; x is outwards.
    fn legs(self, front: bool, v: [f32; PER]) -> Pose {
        let i = if front { 0 } else { 2 };
        self.leg(i, v).leg(i + 1, [-v[0], v[1], v[2], v[3], v[4], v[5]])
    }
    fn mix(&self, o: &Pose, t: f32) -> Pose { Pose(std::array::from_fn(|i| self.0[i] + (o.0[i] - self.0[i]) * t)) }
}

/// Up, then to the left, then rolling over the left side.
fn turn(v: &[f32]) -> Quat { spin(Vec3::Y, v[1]) * spin(Vec3::X, -v[0]) * spin(Vec3::Z, v[2]) }

/// Turns of all bones against their parents, and where the pelvis is.
fn stand(s: &Shape, p: &Pose) -> (Vec<Quat>, Vec3) {
    let v = &p.0;
    let n = s.bones.len();
    let id = |name: &str| s.bone(name) as usize;
    let (mut world, mut place) = (vec![Quat::IDENTITY; n], vec![Vec3::ZERO; n]);
    let mut own = vec![None; n];
    for (name, at) in [("Pelvis", HIPS), ("Spine", SPINE), ("Chest", CHEST), ("Neck", NECK), ("Neck2", NECK2), ("Head", HEAD)] { own[id(name)] = Some(turn(&v[at..at + 3])) }
    own[id("Jaw")] = Some(spin(Vec3::X, v[JAW] - s.open));
    for (i, side) in ["Left", "Right"].iter().enumerate() {
        own[id(&format!("{side}Ear"))] = Some(turn(&[v[EARS + i], 0.0, 0.0]));
    }
    for i in 0..4 { own[id(&format!("Tail{}", i + 1))] = Some(turn(&[v[TAIL + i * 2] + s.hang * [0.65, 0.35, 0.2, 0.05][i], v[TAIL + i * 2 + 1], 0.0])) }
    let pelvis = id("Pelvis");
    // Everything but the legs.
    for i in 0..n {
        let b = &s.bones[i];
        let (r, at) = b.parent.map_or((Quat::IDENTITY, b.at + vec3(v[AT], v[AT + 1], v[AT + 2])), |q| (world[q], place[q] + world[q] * (b.at - s.bones[q].at)));
        (world[i], place[i]) = (r * own[i].unwrap_or(Quat::IDENTITY), at);
    }
    for leg in 0..4 {
        let front = leg < 2;
        let side = if leg % 2 == 0 { "Left" } else { "Right" };
        let b = |name: &str| id(&format!("{side}{name}"));
        let [upper, lower, cannon, toes] = if front { ["UpperArm", "Forearm", "FrontCannon", "FrontToes"].map(b) } else { ["Thigh", "Shin", "HindCannon", "HindToes"].map(b) };
        let f = &v[LEGS + leg * PER..];
        let rest = |i: usize| s.bones[i].at;
        let chain = s.chains.iter().find(|c| c.part == if front { super::form::Part::Fore } else { super::form::Part::Hind }).expect("legs");
        let tip = *chain.points.last().expect("a toe") * vec3(if leg % 2 == 0 { 1.0 } else { -1.0 }, 1.0, 1.0);
        let body = if front { id("Chest") } else { pelvis };
        let shift = vec3(f[0], f[1], f[2]);
        let with_body = place[body] + world[body] * (tip + shift - rest(body));
        let goal = (tip + shift).lerp(with_body, f[3]);
        let carried = Quat::IDENTITY.slerp(world[body], f[3]);
        let foot = carried * spin(Vec3::X, f[5]);
        let mut knuckle = goal + foot * (rest(toes) - tip);
        // Never into the ground, also while the body falls.
        knuckle.y = knuckle.y.max(0.02);
        // The shoulder blade swings with the leg.
        let from = if front {
            let blade = b("Shoulder");
            let swing = ((goal.z - (place[blade].z + (tip.z - rest(blade).z))) * 0.42 * (1.0 - f[3])).clamp(-0.35, 0.35);
            let raise = ((goal.y - tip.y).max(0.0) * 0.5).min(0.2);
            world[blade] = world[body] * spin(Vec3::X, -swing - raise);
            place[blade] = place[body] + world[body] * (rest(blade) - rest(body));
            place[blade] + world[blade] * (rest(upper) - rest(blade))
        } else { place[body] + world[body] * (rest(upper) - rest(body)) };
        let (a, c) = (rest(lower) - rest(upper), rest(cannon) - rest(lower));
        let (la, lc) = (a.length(), c.length());
        let cannon_up = rest(cannon) - rest(toes);
        let lies = |turned: f32| knuckle + carried * spin(Vec3::X, turned) * cannon_up;
        let hock = lies(if front {
            let stiff = v[STIFF] * (1.0 - f[3]) * step(0.03, 0.0, f[1]);
            if stiff < 0.001 { f[4] } else {
                // The knee stays as it stands, and only the elbow and the shoulder give in.
                let below = rest(toes) - rest(lower);
                let way = knuckle - from;
                let (l, long) = (below.length(), way.length().max(0.01));
                let way = way / long;
                let x = ((la * la - l * l + long * long) / (2.0 * long)).clamp(-la, la);
                let behind = world[body] * Vec3::NEG_Z;
                let elbow = from + way * x + (behind - way * behind.dot(way)).normalize_or(Vec3::NEG_Z) * (la * la - x * x).max(0.0).sqrt();
                let now = carried.inverse() * (knuckle - elbow);
                f[4] + (libm::atan2f(now.y, now.z) - libm::atan2f(below.y, below.z)) * -stiff - f[4] * stiff
            }
        } else if v[TIED] < 0.001 { f[4] } else {
            // Tendons tie the hock to the knee: both fold and both open by the same angle.
            let apart = |a: Vec3, b: Vec3| libm::acosf(a.normalize_or(Vec3::Y).dot(b.normalize_or(Vec3::Y)).clamp(-1.0, 1.0));
            let (knee, ankle) = (apart(-a, c), apart(-c, -cannon_up));
            let ahead = carried * Vec3::Z;
            let differs = |turned: f32| {
                let hock = lies(turned);
                let way = hock - from;
                let long = way.length().clamp((la - lc).abs() * 1.05 + 0.01, (la + lc) * 0.998);
                let way = way.normalize_or(Vec3::NEG_Y);
                let x = (la * la - lc * lc + long * long) / (2.0 * long);
                let bent = from + way * x + (ahead - way * ahead.dot(way)).normalize_or(Vec3::Z) * (la * la - x * x).max(0.0).sqrt();
                (apart(bent - hock, knuckle - hock) - ankle) - (apart(from - bent, hock - bent) - knee)
            };
            let (mut low, mut high) = (-1.5f32, 1.2f32);
            for _ in 0..18 { let m = (low + high) * 0.5; if differs(m) < 0.0 { low = m } else { high = m } }
            f[4] + (low - f[4]) * v[TIED]
        });
        let way = hock - from;
        let long = way.length().clamp((la - lc).abs() * 1.05 + 0.01, (la + lc) * 0.998);
        let way = way.normalize_or(Vec3::NEG_Y);
        // Elbows point back, knees forward.
        // A hind leg that is folded turns its knee out, beside the belly.
        let out = if front { 0.0 } else { 0.30 * step(0.75, 0.50, long / (la + lc)) * if leg % 2 == 0 { 1.0 } else { -1.0 } };
        let pole = world[body] * if front { Vec3::NEG_Z } else { Vec3::Z + Vec3::X * out };
        let pole = (pole - way * pole.dot(way)).normalize_or(Vec3::Z);
        let x = (la * la - lc * lc + long * long) / (2.0 * long);
        let knee = from + way * x + pole * (la * la - x * x).max(0.0).sqrt();
        let hock = from + way * long;
        let trunk = world[body];
        let aim = |rest: Vec3, now: Vec3| Quat::from_rotation_arc((trunk * rest).normalize(), now.normalize()) * trunk;
        world[upper] = aim(a, knee - from);
        world[lower] = aim(c, hock - knee);
        let rest_shin = rest(toes) - rest(cannon);
        let mut last = (knuckle - hock).normalize();
        // Too near to the ground for a folded leg: the last bone lies flatter.
        let most = ((hock.y - 0.02) / rest_shin.length()).clamp(-1.0, 1.0);
        if -last.y > most {
            let flat = vec3(last.x, 0.0, last.z).normalize_or(Vec3::Z);
            last = flat * (1.0 - most * most).sqrt() - Vec3::Y * most;
        }
        world[cannon] = Quat::from_rotation_arc((carried * rest_shin).normalize(), last) * carried;
        world[toes] = foot;
    }
    let turns = (0..n).map(|i| s.bones[i].parent.map_or(world[i], |p| world[p].inverse() * world[i]).normalize()).collect();
    (turns, place[pelvis])
}

/// How a gait goes.
#[derive(Clone, Copy)]
struct Gait {
    /// When each foot comes down, part of a stride.
    falls: [f32; 4],
    /// Part of the stride that a foot stays down.
    down: f32,
    /// Ground covered by a stride.
    long: f32,
    lift: f32,
    seconds: f32,
}

/// A foot's place, and how its last two bones turn. `t` counts from when it comes down.
fn foot(g: &Gait, i: usize, t: f32, horse: bool) -> [f32; PER] {
    let t = (t - g.falls[i]).rem_euclid(1.0);
    let front = i < 2;
    let reach = g.long * g.down * 0.5;
    // Hind feet push further back than they reach forward.
    let bias = if front { 0.02 } else { -0.03 };
    if t < g.down {
        let k = t / g.down;
        let z = reach * (1.0 - 2.0 * k) + bias;
        let off = step(0.72, 1.0, k);
        [0.0, 0.0, z, 0.0, -z * 1.05 + 0.10 * off, 0.75 * off]
    } else {
        let k = (t - g.down) / (1.0 - g.down);
        // Leaves at the speed of the ground and comes down with it.
        let m = -2.0 * reach * (1.0 - g.down) / g.down;
        let (a, b) = (-reach, reach);
        let z = (2.0 * k * k * k - 3.0 * k * k + 1.0) * a + (k * k * k - 2.0 * k * k + k) * m * 0.6 + (3.0 * k * k - 2.0 * k * k * k) * b + (k * k * k - k * k) * m * 0.6 + bias;
        let up = sin(PI * powf(k, 0.8));
        let fold = sin(PI * powf(k, 0.7)) * if front { 1.12 } else { 0.75 } * (g.lift / 0.12).min(1.6);
        let trail = 0.75 * step(0.45, 0.0, k) + if horse { 0.9 } else { 0.7 } * up * step(1.0, 0.6, k);
        [0.0, g.lift * up * if front { 1.0 } else { 0.85 }, z, 0.0, -z * 1.05 * step(0.0, 0.25, (k - 0.5).abs()) + fold + 0.10 * step(0.25, 0.0, k), trail]
    }
}

struct Clip { name: &'static str, seconds: f32, keys: usize, pose: Box<dyn Fn(f32) -> Pose>, speed: f32 }

pub fn moves(s: &Shape, of: Species, age: Age, dead: bool, scale: f32, first: usize) -> Vec<Motion> {
    clips(s, of, age, dead).into_iter().map(|c| {
        let mut times = vec![];
        let mut turns = vec![vec![]; s.bones.len()];
        let mut places = vec![];
        for i in 0..=c.keys {
            let t = i as f32 / c.keys as f32;
            let (r, at) = stand(s, &(c.pose)(t));
            times.push(t * c.seconds);
            places.push(at * scale);
            for (all, mut q) in turns.iter_mut().zip(r) {
                // The short way round from one key to the next.
                if all.last().is_some_and(|l: &Quat| l.dot(q) < 0.0) { q = -q }
                all.push(q);
            }
        }
        Motion { name: c.name.into(), times, turns: turns.into_iter().enumerate().map(|(i, q)| (first + i, q)).collect(), places: vec![(first, places)], speed: c.speed * scale }
    }).collect()
}

fn clips(s: &Shape, of: Species, age: Age, dead: bool) -> Vec<Clip> {
    // Animals with hoofs go like a horse, small ones with quicker and shorter steps.
    let (horse, cat, hare) = (of.hoofed(), of == Species::Cat, of == Species::Hare);
    let (reach, pace) = match of { Species::Cow => (0.92, 1.12), Species::Pig => (0.66, 0.66), Species::Sheep => (0.76, 0.70), Species::Goat => (0.84, 0.72), Species::Deer => (0.98, 0.86), Species::Bison => (0.86, 1.20), Species::Bear => (0.90, 1.55), _ => (1.0, 1.0) };
    let legs = s.back.min(1.0) * reach;
    let quick = pace * if age == Age::Young { 0.82 } else { 1.0 };
    let hip = s.bones[s.bone("LeftThigh") as usize].at.y;
    let wave = |t: f32, k: f32, phase: f32| sin(TAU * (t * k + phase));
    // Tail in rest: cats carry it a little up, a horse lets it hang.
    let tail = move |p: Pose, up: f32, sway: f32, t: f32, k: f32| (0..4).fold(p, |p, i| p.add(TAIL + i * 2, &[up * [0.5, 0.3, 0.2, 0.1][i], sway * wave(t, k, -0.13 * i as f32)]));
    let mut out: Vec<Clip> = vec![];
    let mut add = |name, seconds: f32, keys, speed, pose: Box<dyn Fn(f32) -> Pose>| out.push(Clip { name, seconds, keys, pose, speed });

    let breathe = move |t: f32| 0.5 - 0.5 * cos(TAU * t);
    let idle = move |t: f32| {
        let look = step(0.15, 0.3, t) * step(0.75, 0.6, t);
        let ear = step(0.40, 0.44, t) * step(0.52, 0.47, t);
        let p = Pose::rest().set(AT, &[0.006 * wave(t, 1.0, 0.0), -0.004 + 0.003 * breathe(t * 3.0 % 1.0), 0.0]).set(CHEST, &[0.006 * breathe(t * 3.0 % 1.0), 0.0, 0.0])
            .set(NECK, &[0.02 * wave(t, 2.0, 0.1), 0.22 * look, 0.0]).set(HEAD, &[-0.03 * wave(t, 2.0, 0.2), 0.25 * look, 0.0]).set(EARS, &[-0.35 * ear, -0.1 * ear]);
        tail(p, if cat { -0.3 } else { 0.0 }, if horse { 0.10 } else { 0.16 }, t, 2.0)
    };
    add("Idle", 6.0, 48, 0.0, Box::new(idle));

    // A hare hops at every speed: both hind feet together, the front feet one shortly after the other.
    let hop = move |g: Gait, high: f32, bend: f32, ears: f32| move |t: f32| {
        // Highest between the push of the hind feet and the landing of the front feet.
        let air = (g.falls[0] + g.down) * 0.5;
        let up = 0.5 + 0.5 * cos(TAU * (t - air));
        let b = bend * cos(TAU * (t - 0.04));
        let p = (0..4).fold(Pose::rest().set(STIFF, &[0.0]), |p, i| p.leg(i, foot(&g, i, t, false)));
        let p = p.set(AT, &[0.0, high * up - 0.02, 0.0]).set(HIPS, &[-0.7 * b + 0.10 * wave(t, 1.0, -air + 0.30), 0.0, 0.0]).set(SPINE, &[0.8 * b, 0.0, 0.0]).set(CHEST, &[0.5 * b, 0.0, 0.0])
            .set(NECK, &[-0.5 * b, 0.0, 0.0]).set(HEAD, &[-0.05 + 0.05 * wave(t, 1.0, 0.2), 0.0, 0.0]).set(EARS, &[ears + 0.10 * wave(t, 1.0, 0.1), ears + 0.10 * wave(t, 1.0, 0.07)]);
        tail(p, 0.3, 0.0, t, 1.0)
    };
    // Walking: left hind, left front, right hind, right front.
    let walk = Gait { falls: [0.25, 0.75, 0.0, 0.5], down: 0.62, long: 0.86 * legs, lift: if horse { 0.09 } else { 0.075 }, seconds: if horse { 1.10 } else { 0.78 } * quick };
    let (sec, speed) = (walk.seconds, walk.long / walk.seconds);
    let gait = move |t: f32, g: &Gait| (0..4).fold(Pose::rest().set(STIFF, &[0.0]), |p, i| p.leg(i, foot(g, i, t, horse)));
    let slow = Gait { falls: [0.46, 0.56, 0.0, 0.02], down: 0.56, long: 0.95 * legs, lift: 0.08, seconds: 0.62 * quick };
    if hare { add("Walk", slow.seconds, 24, slow.long / slow.seconds, Box::new(hop(slow, 0.07, 0.16, 0.10))) } else { add("Walk", sec, 24, speed, Box::new(move |t| {
        let p = gait(t, &walk).set(AT, &[0.010 * wave(t, 1.0, 0.10), -0.022 + 0.007 * wave(t, 2.0, 0.1), 0.0])
            .set(HIPS, &[0.0, 0.045 * wave(t, 1.0, 0.20), 0.035 * wave(t, 1.0, 0.0)]).set(SPINE, &[0.0, -0.05 * wave(t, 1.0, 0.20), -0.03 * wave(t, 1.0, 0.0)]).set(CHEST, &[0.0, -0.035 * wave(t, 1.0, 0.25), 0.025 * wave(t, 1.0, 0.75)])
            .set(NECK, &[if cat { -0.28 } else { -0.10 } + 0.035 * wave(t, 2.0, 0.05), 0.03 * wave(t, 1.0, 0.7), 0.0]).set(HEAD, &[if cat { 0.22 } else { 0.03 } - 0.03 * wave(t, 2.0, 0.12), 0.0, 0.0]);
        tail(p, if cat { -0.5 } else { -0.1 }, 0.14, t, 1.0)
    })) }

    // Trotting: two feet at a time, across.
    let trot = Gait { falls: [0.5, 0.0, 0.0, 0.5], down: 0.44, long: 1.30 * legs, lift: if horse { 0.15 } else { 0.11 }, seconds: if horse { 0.70 } else { 0.44 } * quick };
    let (sec, speed) = (trot.seconds, trot.long / trot.seconds);
    let quicker = Gait { falls: [0.46, 0.56, 0.0, 0.02], down: 0.44, long: 1.7 * legs, lift: 0.12, seconds: 0.42 * quick };
    if hare { add("Trot", quicker.seconds, 20, quicker.long / quicker.seconds, Box::new(hop(quicker, 0.11, 0.24, 0.05))) } else { add("Trot", sec, 20, speed, Box::new(move |t| {
        let p = gait(t, &trot).set(AT, &[0.0, -0.030 + 0.020 * wave(t, 2.0, 0.52), 0.0]).set(HIPS, &[0.012 * wave(t, 2.0, 0.3), 0.03 * wave(t, 1.0, 0.2), 0.0]).set(CHEST, &[0.0, -0.03 * wave(t, 1.0, 0.2), 0.0])
            .set(NECK, &[if horse { 0.03 } else { -0.18 } + 0.025 * wave(t, 2.0, 0.1), 0.0, 0.0]).set(HEAD, &[if horse { -0.05 } else { 0.10 } - 0.025 * wave(t, 2.0, 0.2), 0.0, 0.0]);
        tail(p, if horse { -0.35 } else { -0.45 }, 0.08, t, 1.0)
    })) }

    // Galloping: the back bends and stretches, most in cats.
    let falls = if horse { [0.38, 0.52, 0.0, 0.14] } else { [0.56, 0.46, 0.0, 0.10] };
    let run = Gait { falls, down: if horse { 0.27 } else { 0.24 }, long: if horse { 2.3 } else { 2.5 } * legs, lift: if horse { 0.17 } else { 0.14 }, seconds: if horse { 0.50 } else if cat { 0.36 } else { 0.38 } * quick };
    let (sec, speed) = (run.seconds, run.long / run.seconds);
    let bend = if horse { 0.09 } else if cat { 0.30 } else { 0.24 };
    let flight = Gait { falls: [0.46, 0.58, 0.0, 0.03], down: 0.21, long: 4.8 * legs, lift: 0.16, seconds: 0.26 * quick };
    if hare { add("Run", flight.seconds, 24, flight.long / flight.seconds, Box::new(hop(flight, 0.26, 0.40, 0.75))) } else { add("Run", sec, 24, speed, Box::new(move |t| {
        // Gathered when the hind feet reach forward, stretched after they have pushed.
        let b = bend * cos(TAU * (t + 0.06));
        let p = gait(t, &run).set(AT, &[0.0, -0.055 + 0.030 * wave(t, 1.0, 0.45), 0.0]).set(HIPS, &[-b * 0.9 + if horse { 0.05 * wave(t, 1.0, 0.0) } else { 0.0 }, 0.0, 0.0]).set(SPINE, &[b * 0.9, 0.0, 0.0]).set(CHEST, &[b * 0.55, 0.0, 0.0])
            .set(NECK, &[if horse { -0.22 } else { -0.38 } - b * 0.5 + 0.05 * wave(t, 1.0, 0.1), 0.0, 0.0]).set(HEAD, &[if horse { 0.28 } else { 0.32 }, 0.0, 0.0]).set(EARS, &[0.35, 0.35]).set(JAW, &[if horse || cat { 0.0 } else { 0.18 }]);
        tail(p, if horse { -0.75 } else { -0.75 }, 0.03, t, 1.0)
    })) }

    // Eating from the ground.
    let (bow, low) = if horse { ([-0.99, -0.64, 1.16], -0.03) } else if cat { ([-0.85, -0.55, 0.95], -0.16) } else { ([-1.08, -0.62, 0.80], -0.12) };
    // How far the neck of each species has to go down until the mouth is at the grass. Where it is too short, the whole
    // front comes down with it.
    let (bow, low, kneel) = if hare || horse && of != Species::Horse {
        let at = |name: &str| { let p = s.bones[s.bone(name) as usize].at; vec2(p.z, p.y) };
        let (hip, neck, neck2, head) = (at("Pelvis"), at("Neck"), at("Neck2"), at("Head"));
        let mouth = { let p = s.head.place(if of == Species::Pig { 0.40 } else { s.nose }, -0.07, 0.0); vec2(p.z, p.y) };
        let angle = |v: Vec2| libm::atan2f(v.y, v.x);
        let (a, b, c) = (angle(neck2 - neck), angle(head - neck2), angle(mouth - head));
        let front = |k: f32| (-0.05 * (k - 1.0).max(0.0), -0.04 - 0.30 * (k - 1.0).max(0.0));
        let turns = |k: f32| {
            // The neck from straight ahead to steeply down, the face last nearly upright.
            let (first, second, face) = (a + (-1.10 - a) * k.min(1.0), b + (-1.25 - b) * k.min(1.0), c + (-1.62 - c) * k.min(1.0));
            let chest = front(k).1 - 0.07;
            [first - a - chest, (second - b) - (first - a), (face - c) - (second - b)]
        };
        let end = |k: f32| {
            let (low, tilt) = front(k);
            let t = turns(k);
            let v = neck - hip;
            let of = |v: Vec2, w: f32| v.length() * sin(angle(v) + w);
            let (r1, r2) = (tilt - 0.07 + t[0], tilt - 0.07 + t[0] + t[1]);
            hip.y + low + of(v, tilt - 0.04) + of(neck2 - neck, r1) + of(head - neck2, r2) + of(mouth - head, r2 + t[2])
        };
        let (mut a, mut b) = (0.0f32, 2.0f32);
        for _ in 0..14 { let k = (a + b) * 0.5; if end(k) > 0.02 { a = k } else { b = k } }
        (turns(a), front(a).0 - 0.01, front(a).1)
    } else { (bow, low, -0.04) };
    add("Eat", 3.2, 40, 0.0, Box::new(move |t| {
        let chew = 0.5 + 0.5 * wave(t, if horse { 5.0 } else { 9.0 }, 0.0);
        let nod = 0.04 * wave(t, 2.0, 0.0);
        let p = Pose::rest().set(AT, &[0.0, low, -0.01]).set(HIPS, &[kneel, 0.0, 0.0]).set(CHEST, &[if horse { -0.07 } else { -0.16 }, 0.0, 0.0]).set(NECK, &[bow[0] + nod, 0.05 * wave(t, 1.0, 0.0), 0.0]).set(NECK2, &[bow[1], 0.0, 0.0]).set(HEAD, &[bow[2] - nod, 0.05 * wave(t, 1.0, 0.1), 0.0]).set(JAW, &[0.13 * chew])
            .leg(0, [0.0, 0.0, if horse { 0.15 } else { 0.05 }, 0.0, -0.10, 0.0]).leg(1, [0.0, 0.0, if horse { -0.09 } else { 0.0 }, 0.0, 0.10, 0.0]);
        tail(p, 0.0, 0.14, t, 1.0)
    }));

    // Sitting: the body turns up around the shoulders, the hocks lie on the ground.
    let sitting = if horse { Pose::rest() } else if cat {
        // A cat sits with a round back: the pelvis steep, the chest less so, the thighs beside the belly.
        let at = |name: &str| { let p = s.bones[s.bone(name) as usize].at; vec3(0.0, p.y, p.z) };
        let up = |v: Vec3, a: f32| vec3(0.0, v.y * cos(a) + v.z * sin(a), v.z * cos(a) - v.y * sin(a));
        let (pelvis, loin, chest, shoulder, thigh) = (at("Pelvis"), at("Spine"), at("Chest"), at("LeftUpperArm"), at("LeftThigh"));
        let (loin_bend, chest_bend, seat) = (-0.26, -0.26, 0.19);
        let place = |h: f32| { let root = vec3(0.0, seat, thigh.z) - up(thigh - pelvis, h); (root, root + up(loin - pelvis, h) + up(chest - loin, h + loin_bend) + up(shoulder - chest, h + loin_bend + chest_bend)) };
        let (mut low, mut high) = (0.4f32, 1.3f32);
        for _ in 0..14 { let h = (low + high) * 0.5; if place(h).1.y < shoulder.y * 0.98 { low = h } else { high = h } }
        let (root, front) = place(low);
        let rest = low + loin_bend + chest_bend;
        Pose::rest().set(AT, &[0.0, root.y - pelvis.y, root.z - pelvis.z]).set(HIPS, &[low, 0.0, 0.0]).set(SPINE, &[loin_bend, 0.0, 0.0]).set(CHEST, &[chest_bend, 0.0, 0.0])
            .set(NECK, &[-rest * 0.1, 0.0, 0.0]).set(NECK2, &[-rest * 0.2, 0.0, 0.0]).set(HEAD, &[-rest * 0.7, 0.0, 0.0])
            .legs(true, [-0.02, 0.0, front.z - shoulder.z - 0.03, 0.0, 0.05, 0.0]).legs(false, [0.07, 0.0, 0.46, 0.0, -1.35, 0.0])
            .set(TAIL, &[-low - 0.75, 0.15, 0.25, 0.3, 0.3, 0.4, 0.2, 0.4]).loose()
    } else {
        let long = s.bones[s.bone("LeftUpperArm") as usize].at - s.bones[s.bone("LeftThigh") as usize].at;
        let seat = 0.22;
        // As steep as the front legs are long, so that they stand nearly straight.
        let shoulder = s.bones[s.bone("LeftUpperArm") as usize].at.y;
        let mut up = 0.7f32;
        for _ in 0..8 { up = libm::asinf(((shoulder * 0.98 - seat + 0.03 - long.y * cos(up)) / long.z).clamp(0.1, 0.85)) }
        let back = long.z * (1.0 - cos(up)) - 0.02;
        Pose::rest().set(AT, &[0.0, seat - hip, back]).set(HIPS, &[up, 0.0, 0.0]).set(SPINE, &[0.02, 0.0, 0.0]).set(CHEST, &[0.05, 0.0, 0.0])
            .set(NECK, &[-up * 0.35, 0.0, 0.0]).set(NECK2, &[-up * 0.2, 0.0, 0.0]).set(HEAD, &[-up * 0.5, 0.0, 0.0])
            .legs(true, [-0.02, 0.0, back + long.z * (cos(up) - 1.0) - long.y * sin(up) - if cat { 0.06 } else { 0.03 }, 0.0, 0.05, 0.0]).legs(false, [0.085, 0.0, back + if cat { 0.36 } else { 0.40 }, 0.0, -1.25, 0.0]).loose()
    };
    if !horse && !hare {
        add("Sit", 4.0, 32, 0.0, Box::new(move |t| {
            let p = sitting.add(CHEST, &[0.010 * breathe(t * 2.0 % 1.0), 0.0, 0.0]).add(HEAD, &[0.0, 0.20 * wave(t, 1.0, 0.0), 0.05 * wave(t, 1.0, 0.1)]);
            let p = if cat { p } else { p.set(TAIL, &[-0.45, 0.2, -0.35, 0.3, -0.2, 0.5, 0.1, 0.5]) };
            tail(p, 0.0, if cat { 0.08 } else { 0.18 }, t, 2.0)
        }));
    }

    // Lying on the belly: elbows down, hind legs folded at the sides.
    let sink = 0.015 - s.body.lofts[0].bottom();
    let lying = if horse {
        Pose::rest().set(AT, &[0.0, sink, 0.0]).legs(true, [0.05, 0.05, -0.16, 0.0, 1.95, 1.4]).legs(false, [0.09, 0.02, 0.32, 0.0, -1.35, 0.2]).set(NECK, &[0.10, 0.0, 0.0])
    } else if hare {
        // Pressed to the ground, the long feet under it.
        Pose::rest().set(AT, &[0.0, sink, 0.0]).legs(true, [0.0, 0.0, 0.14, 0.0, -0.9, 0.0]).set(NECK, &[-0.20, 0.0, 0.0]).set(HEAD, &[0.15, 0.0, 0.0]).set(EARS, &[0.9, 0.9])
    } else if cat {
        // Forearms flat on the ground beside the chest, hind feet under the thighs.
        Pose::rest().set(AT, &[0.0, sink - 0.02, 0.0]).legs(true, [0.0, 0.01 - sink, 0.33, 1.0, -1.45, 0.0]).legs(false, [0.05, 0.0, 0.24, 0.0, -1.40, 0.0]).set(NECK, &[0.12, 0.0, 0.0]).set(TAIL, &[0.0, 0.2, 0.0, 0.3, -0.35, 0.4, -0.1, 0.4])
    } else {
        Pose::rest().set(AT, &[0.0, sink, 0.0]).legs(true, [0.0, 0.0, 0.20, 0.0, -1.35, 0.0]).legs(false, [0.075, 0.0, 0.26, 0.0, -1.40, 0.0]).set(NECK, &[0.05, 0.0, 0.0])
    };
    let lying = lying.loose();
    add("Lie", 5.0, 30, 0.0, Box::new(move |t| {
        let p = lying.add(CHEST, &[0.012 * breathe(t * 2.0 % 1.0), 0.0, 0.0]).add(NECK, &[0.0, 0.12 * wave(t, 1.0, 0.0), 0.0]).add(HEAD, &[0.0, 0.12 * wave(t, 1.0, 0.05), 0.0]);
        tail(p, if horse { 0.2 } else if cat { 0.0 } else { -0.7 }, 0.10, t, 1.0)
    }));

    // Attack: a horse rears and strikes, dogs and cats lunge and bite.
    let bear = of == Species::Bear;
    // Upright on the hind legs, the forelegs hanging before the chest.
    let tall = {
        let up = 1.02;
        Pose::rest().set(AT, &[0.0, 0.04, -0.10]).set(HIPS, &[up, 0.0, 0.0]).set(SPINE, &[0.10, 0.0, 0.0]).set(CHEST, &[0.10, 0.0, 0.0]).set(NECK, &[-0.45, 0.0, 0.0]).set(NECK2, &[-0.30, 0.0, 0.0]).set(HEAD, &[-0.35, 0.0, 0.0])
            .leg(0, [0.02, 0.10, -0.02, 1.0, 0.7, 0.6]).leg(1, [0.02, 0.10, -0.02, 1.0, 0.7, 0.6]).legs(false, [0.03, 0.0, 0.06, 0.0, 0.0, 0.0])
    };
    let attack: Vec<(f32, Pose)> = if bear {
        // Up, one paw and then the other, and down with the whole weight.
        let raised = [0.04, 0.24, 0.16, 1.0, -0.2, -0.5];
        let struck = [-0.10, 0.02, 0.26, 1.0, 0.3, 0.6];
        let hangs = [0.02, 0.10, 0.02, 1.0, 0.6, 0.6];
        let open = tall.set(JAW, &[0.55]).set(EARS, &[0.6, 0.6]);
        vec![(0.0, Pose::rest()), (0.10, Pose::rest().set(AT, &[0.0, -0.08, -0.06]).set(HIPS, &[0.08, 0.0, 0.0]).set(EARS, &[0.6, 0.6])),
            (0.34, open.leg(0, raised).leg(1, hangs).add(CHEST, &[0.0, 0.25, 0.0])), (0.44, open.leg(0, struck).leg(1, raised).add(CHEST, &[-0.12, -0.35, 0.0]).add(HIPS, &[-0.10, 0.0, 0.0])),
            (0.58, open.leg(0, hangs).leg(1, raised).add(CHEST, &[0.0, -0.25, 0.0])), (0.67, open.leg(0, hangs).leg(1, struck).add(CHEST, &[-0.12, 0.35, 0.0]).add(HIPS, &[-0.15, 0.0, 0.0])),
            (0.85, Pose::rest().set(AT, &[0.0, -0.09, 0.02]).set(CHEST, &[-0.08, 0.0, 0.0]).set(NECK, &[-0.15, 0.0, 0.0])), (1.0, Pose::rest())]
    } else if horse && of != Species::Horse {
        // Head down and into it, then a toss upward.
        let down = Pose::rest().set(AT, &[0.0, -0.05, -0.10]).set(NECK, &[-0.62, 0.0, 0.0]).set(HEAD, &[-0.25, 0.0, 0.0]).set(EARS, &[0.6, 0.6]);
        let hit = Pose::rest().set(AT, &[0.0, -0.05, 0.16]).set(NECK, &[-0.70, 0.0, 0.0]).set(HEAD, &[-0.30, 0.0, 0.0]).set(EARS, &[0.6, 0.6]).leg(0, [0.0, 0.0, 0.20, 0.0, -0.15, 0.0]).leg(1, [0.0, 0.0, 0.08, 0.0, -0.05, 0.0]);
        let toss = hit.set(NECK, &[-0.10, 0.10, 0.0]).set(HEAD, &[0.25, 0.10, 0.15]);
        vec![(0.0, Pose::rest()), (0.35, down), (0.52, hit), (0.66, toss), (1.0, Pose::rest())]
    } else if horse {
        let up = 0.62;
        let high = Pose::rest().set(AT, &[0.0, -0.10, -0.02]).set(HIPS, &[up, 0.0, 0.0]).set(CHEST, &[0.08, 0.0, 0.0]).set(NECK, &[-0.10, 0.0, 0.0]).set(HEAD, &[-0.35, 0.0, 0.0]).set(JAW, &[0.3]).set(EARS, &[0.6, 0.6]).legs(false, [0.0, 0.0, 0.10, 0.0, -0.1, 0.0]);
        vec![(0.0, Pose::rest()), (0.18, Pose::rest().set(AT, &[0.0, -0.07, -0.05]).set(NECK, &[0.15, 0.0, 0.0]).set(EARS, &[0.6, 0.6])),
            (0.42, high.leg(0, [0.0, 0.16, 0.06, 1.0, 1.1, 1.2]).leg(1, [0.0, 0.10, 0.02, 1.0, 1.3, 1.3])), (0.56, high.leg(0, [0.0, 0.18, 0.34, 1.0, -0.3, 0.3]).leg(1, [0.0, 0.10, 0.02, 1.0, 1.3, 1.3])), (0.70, high.leg(0, [0.0, 0.10, 0.02, 1.0, 1.2, 1.2]).leg(1, [0.0, 0.18, 0.34, 1.0, -0.3, 0.3])), (1.0, Pose::rest())]
    } else {
        vec![(0.0, Pose::rest()), (0.30, Pose::rest().set(AT, &[0.0, -0.12, -0.10]).set(HIPS, &[-0.05, 0.0, 0.0]).set(CHEST, &[-0.08, 0.0, 0.0]).set(NECK, &[-0.30, 0.0, 0.0]).set(HEAD, &[0.30, 0.0, 0.0]).set(EARS, &[0.7, 0.7]).set(JAW, &[0.15])),
            (0.50, Pose::rest().set(AT, &[0.0, -0.03, 0.16]).set(HIPS, &[0.16, 0.0, 0.0]).set(NECK, &[-0.45, 0.0, 0.0]).set(HEAD, &[0.45, 0.0, 0.0]).set(EARS, &[0.7, 0.7]).set(JAW, &[0.62]).leg(0, [0.0, 0.14, 0.26, 0.0, 0.3, 0.3]).leg(1, [0.0, 0.05, 0.16, 0.0, 0.2, 0.3])),
            (0.60, Pose::rest().set(AT, &[0.0, -0.06, 0.17]).set(HIPS, &[0.06, 0.0, 0.0]).set(NECK, &[-0.55, 0.1, 0.0]).set(HEAD, &[0.40, 0.0, 0.25]).set(EARS, &[0.7, 0.7]).set(JAW, &[0.03]).leg(0, [0.0, 0.0, 0.26, 0.0, -0.25, 0.0]).leg(1, [0.0, 0.0, 0.16, 0.0, -0.15, 0.0])),
            (0.72, Pose::rest().set(AT, &[0.0, -0.06, 0.12]).set(NECK, &[-0.45, -0.2, 0.0]).set(HEAD, &[0.35, -0.2, -0.25]).set(JAW, &[0.03]).leg(0, [0.0, 0.0, 0.26, 0.0, -0.25, 0.0]).leg(1, [0.0, 0.0, 0.16, 0.0, -0.15, 0.0])), (1.0, Pose::rest())]
    };
    add("Attack", if of == Species::Bison { 1.6 } else if bear { 2.2 } else if horse { 1.8 } else { 0.9 }, 36, 0.0, Box::new(move |t| tail(keyed(&attack, t), -0.4, 0.05, t, 1.0)));

    // A threat before the attack: a bear stands up and roars, a bison lowers its head and paws the ground.
    if bear {
        let roar = tall.set(JAW, &[0.75]).set(EARS, &[0.6, 0.6]).add(HEAD, &[0.30, 0.0, 0.0]).add(NECK, &[0.15, 0.0, 0.0]);
        let shake = |a: f32| roar.add(HEAD, &[0.0, a, a * 0.6]).add(NECK, &[0.0, a * 0.5, 0.0]);
        let threat = vec![(0.0, Pose::rest()), (0.24, tall), (0.34, roar), (0.44, shake(0.22)), (0.54, shake(-0.22)), (0.64, shake(0.12)), (0.74, tall), (1.0, Pose::rest())];
        add("Threat", 3.6, 60, 0.0, Box::new(move |t| tail(keyed(&threat, t), 0.0, 0.0, t, 1.0)));
    } else if of == Species::Bison {
        add("Threat", 2.6, 60, 0.0, Box::new(move |t| {
            let on = step(0.0, 0.18, t) * step(1.0, 0.85, t);
            // Three strokes: slowly forward through the air, back along the ground.
            let k = ((t - 0.18) / 0.67).clamp(0.0, 1.0) * 3.0;
            let s = k.fract();
            let (z, up) = if s < 0.45 { (-0.20 + 0.34 * step(0.0, 0.45, s), 0.10 * sin(PI * s / 0.45)) } else { (0.14 - 0.34 * step(0.45, 1.0, s), 0.0) };
            let busy = step(0.12, 0.20, t) * step(0.90, 0.84, t);
            let p = Pose::rest().set(AT, &[0.0, -0.05 * on, -0.04 * on]).set(HIPS, &[-0.05 * on, 0.0, 0.0]).set(NECK, &[-0.45 * on, 0.06 * wave(t, 2.0, 0.0) * on, 0.0]).set(HEAD, &[-0.12 * on, 0.10 * wave(t, 2.0, 0.1) * on, 0.0]).set(EARS, &[0.6 * on, 0.6 * on])
                .leg(0, [0.0, up * busy, z * busy, 0.0, 0.5 * up / 0.1 * busy, 0.9 * up / 0.1 * busy]);
            tail(p, -1.6 * on, 0.10, t, 2.0)
        }));
    }

    // Dying: the knees give in, then the body falls on its left side and stays.
    let wide = s.body.lofts.iter().filter(|l| matches!(l.part, Part::Trunk | Part::Fore | Part::Hind)).map(|l| l.side(s.back * 0.5)).fold(0.0, f32::max);
    let slack = |x: f32, z: f32| [x, 0.10, z, 1.0, 0.35, 0.5];
    let fall = Pose::rest().set(AT, &[wide * 0.8, wide * 0.94 - s.bones[0].at.y, 0.0]).set(HIPS, &[0.0, 0.0, -PI * 0.5]).set(NECK, &[-0.15, -0.10, 0.0]).set(NECK2, &[-0.1, -0.12, 0.0]).set(HEAD, &[0.0, -0.10, 0.0]).set(JAW, &[0.2]).leg(0, slack(0.03, 0.10)).leg(1, slack(0.13, 0.02)).leg(2, slack(0.03, -0.05)).leg(3, slack(0.13, 0.05)).loose();
    let knees = Pose::rest().set(AT, &[0.03, -0.30, 0.02]).set(HIPS, &[-0.12, 0.0, -0.25]).set(NECK, &[0.12, 0.0, 0.0]).set(HEAD, &[0.1, 0.0, 0.2]).legs(true, [0.02, 0.03, -0.10, 0.0, 0.9, 0.6]).legs(false, [0.02, 0.0, 0.12, 0.0, -0.4, 0.0]);
    let death = vec![(0.0, Pose::rest()), (0.32, knees), (0.62, fall.add(NECK, &[0.0, 0.25, 0.0])), (0.72, fall.add(AT, &[0.0, 0.015, 0.0])), (0.80, fall), (1.0, fall)];
    add("Die", if horse || bear { 2.2 } else { 1.5 }, 40, 0.0, Box::new(move |t| tail(keyed(&death, t), 0.1, 0.0, t, 1.0)));

    if dead {
        // The turned: the head hangs and jerks, one foreleg drags, nothing is in time.
        let droop = move |p: Pose, t: f32| {
            let jerk = powf(0.5 + 0.5 * wave(t, 3.0, 0.2), 6.0);
            p.add(NECK, &[-0.34, 0.10, 0.0]).add(NECK2, &[-0.18, 0.08, 0.0]).add(HEAD, &[0.10 + 0.10 * jerk, 0.12 * wave(t, 1.0, 0.0), 0.30 + 0.12 * jerk]).add(JAW, &[0.20 + 0.10 * wave(t, 2.0, 0.3)]).add(EARS, &[0.4, 0.8])
        };
        add("DeadIdle", 4.0, 48, 0.0, Box::new(move |t| {
            let p = Pose::rest().set(AT, &[0.022 * wave(t, 1.0, 0.0), -0.035 + 0.006 * wave(t, 2.0, 0.0), 0.012 * wave(t, 1.0, 0.25)]).set(HIPS, &[0.0, 0.0, 0.05 + 0.03 * wave(t, 1.0, 0.0)]).leg(0, [0.02, 0.0, 0.07, 0.0, -0.1, 0.0]).leg(1, [0.03, 0.0, -0.09, 0.0, 0.2, 0.3]).leg(3, [0.02, 0.0, 0.08, 0.0, -0.1, 0.0]);
            tail(droop(p, t), 0.25, 0.03, t, 1.0)
        }));
        let limp = Gait { falls: [0.22, 0.80, 0.0, 0.46], down: 0.70, long: 0.62 * legs, lift: 0.045, seconds: if horse { 1.7 } else { 1.15 } };
        let (sec, speed) = (limp.seconds, limp.long / limp.seconds);
        add("DeadWalk", sec, 32, speed, Box::new(move |t| {
            let lame = step(0.72, 0.86, t) * step(1.15, 0.98, t) + step(0.12, 0.0, t);
            let mut p = (0..4).fold(Pose::rest().set(STIFF, &[0.0]), |p, i| p.leg(i, foot(&limp, i, t, horse)));
            // The right front foot is dragged on its knuckles.
            let i = LEGS + PER;
            p.0[i + 1] = p.0[i + 1].min(0.012);
            p.0[i + 5] = 0.9 - 0.5 * lame;
            p.0[i + 4] += 0.25;
            let p = p.set(AT, &[0.022 * wave(t, 1.0, 0.05), -0.040 - 0.022 * lame, 0.012 * wave(t, 1.0, 0.0)]).set(HIPS, &[-0.03 * lame, 0.06 * wave(t, 1.0, 0.2), 0.05 * wave(t, 1.0, 0.0)]).set(CHEST, &[-0.05 * lame, -0.06 * wave(t, 1.0, 0.25), -0.05 * lame]).set(NECK, &[-0.12 * lame, 0.0, 0.0]);
            tail(droop(p, t), 0.25, 0.08, t, 1.0)
        }));
    }
    out
}

/// From pose to pose, softly.
fn keyed(keys: &[(f32, Pose)], t: f32) -> Pose {
    let i = keys.iter().rposition(|k| k.0 <= t).unwrap_or(0).min(keys.len() - 2);
    let (a, b) = (&keys[i], &keys[i + 1]);
    a.1.mix(&b.1, step(a.0, b.0, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animal::shape::{Build, shape};

    /// Where the bones are after a move has turned them.
    fn places(s: &Shape, turns: &[Quat], at: Vec3) -> Vec<Vec3> {
        let mut world: Vec<(Quat, Vec3)> = vec![];
        for (i, b) in s.bones.iter().enumerate() {
            let (q, p) = b.parent.map_or((Quat::IDENTITY, at), |p| (world[p].0, world[p].1 + world[p].0 * (b.at - s.bones[p].at)));
            world.push((q * turns[i], p));
        }
        world.into_iter().map(|w| w.1).collect()
    }

    #[test]
    fn feet_stay_where_they_are_put_and_loops_close() {
        for of in Species::ALL {
            let s = shape(of, &Build::default());
            let toes = ["LeftFrontToes", "RightFrontToes", "LeftHindToes", "RightHindToes"].map(|n| s.bone(n) as usize);
            for c in clips(&s, of, Age::Adult, true) {
                let (first, last) = (stand(&s, &(c.pose)(0.0)), stand(&s, &(c.pose)(1.0)));
                if !matches!(c.name, "Die" | "Attack") {
                    let off = first.0.iter().zip(&last.0).map(|(a, b)| 1.0 - a.dot(*b).abs()).fold(first.1.distance(last.1), f32::max);
                    assert!(off < 1e-3, "{of:?} {}: the loop jumps by {off}", c.name);
                }
                let walks = c.speed > 0.0;
                let mut held = 0;
                for k in 0..100 {
                    let (a, b) = (k as f32 / 100.0, (k as f32 + 0.5) / 100.0);
                    let [p, q] = [a, b].map(|t| { let (r, at) = stand(&s, &(c.pose)(t)); places(&s, &r, at) });
                    for t in toes {
                        assert!(p[t].is_finite() && p[t].y > -0.02, "{of:?} {} at {a}: a foot is {} deep", c.name, -p[t].y);
                        // A foot on the ground goes back as fast as the ground.
                        let slip = ((q[t].z - p[t].z) / (c.seconds * 0.005) + c.speed).abs();
                        held += (slip < c.speed * 0.12 && p[t].y < s.bones[t].at.y + 0.03) as usize;
                    }
                }
                if walks {
                    let share = held as f32 / 400.0;
                    assert!(share > if c.name == "Run" { 0.12 } else { 0.25 }, "{of:?} {}: feet hold the ground only {share} of the time", c.name);
                }
            }
        }
    }
}
