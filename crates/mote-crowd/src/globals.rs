//! `crowd.*`: how scripts and tools use the crowd. Positions are `Vec3` as everywhere in 3D; the
//! height is that of the ground where it has one, and otherwise only carried along for drawing. In a house with storeys
//! it says which floor is meant.

use crate::agents::{state, Agent, Flight, Goal, Id, On, Touch, MAX_RADIUS};
use crate::grid::{breakable, level, on_level, walkable, way, Cell, Floor, LEVELS, SOLID, WATER};
use crate::Crowd;
use mote_core::draw::{body_place, Watch, HANDS};
use mote_core::glam::{DVec2, Vec2, Vec3, Vec3Swizzles};
use mote_core::draw::{Feeling, MOODS};
use mote_core::sig::bind;
use mote_core::world::{Args, CallResult, GlobalDef};
use mote_core::Value;

pub static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "crowd.add", sig: "(position: Vec3, team: Int = 0, speed: Float = 1.5, radius: Float = 0.3, look: Int = 1, color: Color = \"#ffffff\", seed: Float = 0, scale: Float = 1) -> Int", doc: "New unit; returns its id. `team` is 0..31. `look` is a set of 64 bits, in C# `1L << n`: every `CrowdInstance3D` whose `look` shares a bit draws the unit. `seed` only reaches the shader." },
    GlobalDef { name: "crowd.remove", sig: "(id: Int) -> Bool", doc: "Remove a unit; false when it is gone already." },
    GlobalDef { name: "crowd.clear", sig: "()", doc: "Remove all units and all ground." },
    GlobalDef { name: "crowd.move_to", sig: "(id: Int, target: Vec3, anchor: Vec3 = [0, 0, 0], shared: Bool = false, breaks: Bool = false, near: Float = 0.25)", doc: "Walk to a place. Units that go to places close together should get the same `anchor` with `shared`, so they use one path. `breaks` plans through walls and fences; the unit then stops at them, see `states`." },
    GlobalDef { name: "crowd.chase", sig: "(id: Int, target: Int, reach: Float = 0.5, breaks: Bool = false)", doc: "Follow another unit until the gap between both is `reach`, and stay with it." },
    GlobalDef { name: "crowd.stop", sig: "(id: Int)", doc: "Drop the order and stand still." },
    GlobalDef { name: "crowd.face", sig: "(id: Int, point: Vec3, walking: Bool = false)", doc: "Turn a standing unit towards a point, by the usual turning speed. Call it each tick. With `walking` it goes on looking there while it walks elsewhere, backwards for example." },
    GlobalDef { name: "crowd.place", sig: "(id: Int, position: Vec3)", doc: "Put a unit somewhere at once." },
    GlobalDef { name: "crowd.carry", sig: "(id: Int, position: Vec3, yaw: Float)", doc: "Take a unit along in a boat or on a cart: at that height instead of on the ground, turned that way, and drawn smoothly between ticks. Make it a ghost first and call this each tick; `place` puts it back on the ground." },
    GlobalDef { name: "crowd.throw", sig: "(id: Int, velocity: Vec3, up: Float = 0)", doc: "Throw a unit, also a ghost, through the air, by a blast for example, or let it fall from `up` metres above where it is. Walls stop it. Until it lies still it follows no orders and `states` has bit 16." },
    GlobalDef { name: "crowd.set_speed", sig: "(id: Int, speed: Float)", doc: "Walking speed in metres per second." },
    GlobalDef { name: "crowd.set_team", sig: "(id: Int, team: Int)", doc: "Change sides." },
    GlobalDef { name: "crowd.set_room", sig: "(id: Int, metres: Float)", doc: "While it stands, the unit keeps this much free around its body, up to 0.5 metres: it drifts off walls and off others of its team who stand. For arms and weapons that reach out, as in a fight. 0 ends it. Not part of saved games, so say it again after a load." },
    GlobalDef { name: "crowd.feel", sig: "(id: Int, mood: Str, strength: Float = 1, talks: Bool = false)", doc: "What a face shows to a camera close by, see `portrait_model` of `CrowdInstance3D`: `calm`, `glad`, `sad`, `afraid`, `angry`, `disgusted`, `pain`, `surprised`, `tired`, `thinking`, `shouting`, `asleep`, `dead` or `wild`. It stays until something else is said and comes on softly. `talks` moves the mouth as in speech. Blinking and glances come by themselves. Not part of saved games, so say it again after a load." },
    GlobalDef { name: "crowd.set_opens", sig: "(id: Int, opens: Bool)", doc: "Let a unit through gates." },
    GlobalDef { name: "crowd.set_ghost", sig: "(id: Int, ghost: Bool)", doc: "A ghost stays where it is and nobody walks around it, such as a body on the ground." },
    GlobalDef { name: "crowd.set_look", sig: "(id: Int, look: Int, color: Color, pose: Float = 0)", doc: "Change how a unit is drawn. `look` 0 hides it. `pose` chooses the move of a `CrowdInstance3D` with a model, and reaches the shader. A pose set in the tick when the unit was added counts as old: who is added lying does not fall first." },
    GlobalDef { name: "crowd.set_pose", sig: "(id: Int, pose: Float, again: Bool = false)", doc: "Change only the pose. `again` starts its move anew when the unit already has it." },
    GlobalDef { name: "crowd.set_scale", sig: "(id: Int, scale: Float)", doc: "Size a unit is drawn in, 1 as made. The room it takes on the ground stays." },
    GlobalDef { name: "crowd.touch", sig: "(id: Int, hand: Str, other: Int, place: Str, fingers: Vec3 = [0, 0, 0])", doc: "Lay a hand on another person, until `let_go`: `Crowd.Touch(him, \"RightHand\", her, \"LeftWaist\")`. The hand lies on the clothes whatever the sizes of both, the fingers close until they touch, and elbows keep out of bodies, over any move. Places: LeftWaist, LeftHip, LeftRibs, LeftShoulder, LeftShoulderBlade, LeftUpperArm, LeftForearm, LeftThigh, LeftKnee, LeftCheek, the same with Right, and Forehead, Nape, Chest, Belly, Back, LowerBack. `Left` is that of the other one. Only the picture changes. `mote do hands` measures it. See HANDS.md." },
    GlobalDef { name: "crowd.reach", sig: "(id: Int, hand: Str, point: Vec3, out: Vec3, fingers: Vec3 = [0, 0, 0])", doc: "Lay a hand on a point of the world, until `let_go`; `out` is the way out of the surface there. For what moves call it each tick. `fingers` is the way they point; without it they go on from the arm." },
    GlobalDef { name: "crowd.watch", sig: "(id: Int, other: Int)", doc: "Neck and head turn after another unit, as far as a neck goes and on top of any move, until `watch_nothing`. What is behind them they leave alone. Only the picture changes, so it may be called from what runs on one computer only, and it is not saved. See HANDS.md." },
    GlobalDef { name: "crowd.watch_point", sig: "(id: Int, point: Vec3)", doc: "As `watch`, for a point of the world." },
    GlobalDef { name: "crowd.watch_nothing", sig: "(id: Int)", doc: "The head goes back to what the move does with it." },
    GlobalDef { name: "crowd.let_go", sig: "(id: Int, hand: Str = \"\")", doc: "Take one hand off again, or both." },
    GlobalDef { name: "crowd.position", sig: "(id: Int) -> Vec3", doc: "Where a unit is." },
    GlobalDef { name: "crowd.yaw", sig: "(id: Int) -> Float", doc: "Which way a unit looks, in radians, as in `carry`." },
    GlobalDef { name: "crowd.walked", sig: "(id: Int) -> Float", doc: "Metres a unit has walked by itself; starts again after 4096. Its legs go by it: with `together` in a move of `CrowdInstance3D`, that move is `walked / (metres of a round * scale of the unit)` rounds on. For what moves in step with a unit, such as the horse under a rider; ask in `_Process`, when units have made their step." },
    GlobalDef { name: "crowd.positions", sig: "(ids: List) -> List", doc: "Where many units are, in the same order. Much faster than asking for each." },
    GlobalDef { name: "crowd.states", sig: "(ids: List) -> List", doc: "What many units are doing, as bits: 1 moving, 2 arrived, 4 there is no way, 8 stopped by a wall or fence that can be broken, 16 thrown through the air." },
    GlobalDef { name: "crowd.wall_of", sig: "(id: Int) -> Vec3", doc: "Middle of the wall cell that stops the unit." },
    GlobalDef { name: "crowd.nearest", sig: "(ids: List, teams: Int, radius: Float, sight: Bool = true) -> List", doc: "For each unit the nearest other one of some teams within a radius, or 0. `teams` is a set of bits, 1 << team. With `sight`, walls hide." },
    GlobalDef { name: "crowd.near", sig: "(point: Vec3, radius: Float, teams: Int = -1, limit: Int = 64) -> List", doc: "Units around a point, nearest first." },
    GlobalDef { name: "crowd.sight", sig: "(from: Vec3, to: Vec3) -> Bool", doc: "Nothing blocks the view between two points." },
    GlobalDef { name: "crowd.distance", sig: "(from: Vec3, to: Vec3, breaks: Bool = false) -> Float", doc: "Length of the walk between two points, or -1 when there is no way." },
    GlobalDef { name: "crowd.open_point", sig: "(point: Vec3) -> Vec3", doc: "The point itself if units can stand there, or else the middle of the nearest free cell; on the ground where its height is known." },
    GlobalDef { name: "crowd.set_cells", sig: "(corner: Vec3, rows: List)", doc: "Describe ground: each text is a row along +x, each character one square metre. `0` to `9` can be walked on, 0 is best. `#` solid, `~` water, `w` breakable wall, `g` gate: a wall that opens for units with `set_opens`, `f` breakable fence that can be seen over, space leaves the cell as it is." },
    GlobalDef { name: "crowd.lay_floor", sig: "(corner: Vec3, rows: List, level: Int, rise: Float, slope: Vec3 = [0, 0, 0])", doc: "Floor above the ground, in rows as for `set_cells`; a space is a hole. `corner.y` is the height of the ground that the house stands on, `rise` how far this floor is above it. Stairs are a level of their own between two storeys: `rise` is then that of the first cell, and `slope` the metres gained with each metre along x and z. `link` joins levels. `level` 1..40, the higher one above." },
    GlobalDef { name: "crowd.link", sig: "(from: Vec3, from_level: Int, to: Vec3, to_level: Int)", doc: "Units may step between two cells side by side on two levels, both ways: from the floor onto stairs. One link for each cell." },
    GlobalDef { name: "crowd.clear_floors", sig: "(corner: Vec3, size: Vec3)", doc: "Take away all floors above the ground in an area, and their links. Who is up there stands on the ground at the same spot." },
    GlobalDef { name: "crowd.set_flat", sig: "(flat: Bool)", doc: "For games that keep places without the height of the land: `y` of all points then counts from the ground, 0 on it and the `rise` of a floor above it, both in what is given and in what comes back. `carry` alone stays with real heights. Part of saved games." },
    GlobalDef { name: "crowd.levels", sig: "(ids: List) -> List", doc: "The level each unit is on: 0 the ground, others as laid with `lay_floor`." },
    GlobalDef { name: "crowd.height", sig: "(point: Vec3) -> Float", doc: "Height of the ground that units walk on; the point's own where none is known. A landscape gives it, see LAND.md." },
    GlobalDef { name: "crowd.set_cell", sig: "(point: Vec3, kind: Str)", doc: "Change the ground of one square metre." },
    GlobalDef { name: "crowd.get_cell", sig: "(point: Vec3) -> Str", doc: "Ground at a point; empty where none is loaded." },
    GlobalDef { name: "crowd.unload_cells", sig: "(corner: Vec3, size: Vec3)", doc: "Forget the ground of an area, in blocks of 32 m. Units there stay where they are." },
    GlobalDef { name: "crowd.count", sig: "(teams: Int = -1) -> Int", doc: "Number of units of some teams." },
];

fn list<T: Into<Value>>(it: impl IntoIterator<Item = T>) -> Value {
    it.into_iter().map(Into::into).collect::<Vec<Value>>().into()
}
fn kind(c: &str) -> Result<u8, String> {
    match c.as_bytes() {
        [k] if walkable(*k) || breakable(*k) || [SOLID, WATER].contains(k) => Ok(*k),
        _ => Err(format!("{c:?} is no kind of ground; use a digit, #, ~, w, g or f")),
    }
}

fn hand(func: &str, name: &str) -> Result<u8, String> {
    HANDS.iter().position(|h| *h == name).map(|h| h as u8).ok_or_else(|| format!("{func}: `hand` is LeftHand or RightHand, got `{name}`"))
}

impl Crowd {
    fn place(&self, u: &Agent) -> Vec3 {
        let p = u.spot();
        Vec3::new(p.x as f32, if self.grid.flat { self.grid.rise(u.at) } else { u.height }, p.y as f32)
    }
    /// Metres that one floor is above another; 0 for two places on the ground.
    fn between(&self, a: DVec2, b: DVec2) -> f32 {
        self.grid.rise(a) - self.grid.rise(b)
    }
    fn agent(&mut self, func: &str, id: &Value) -> Result<&mut Agent, String> {
        let id = id.as_i64();
        self.agents.get_mut(id).ok_or_else(|| format!("{func}: there is no unit {id}"))
    }
    fn team(func: &str, v: &Value) -> Result<u8, String> {
        u8::try_from(v.as_i64()).ok().filter(|t| *t < 32).ok_or_else(|| format!("{func}: team must be 0..31, got {}", v.as_i64()))
    }
    fn see(&mut self) {
        if !self.far_fresh {
            self.far.build(&self.agents, 8.0, true);
            self.far_fresh = true;
        }
    }

    pub(crate) fn call(&mut self, func: &str, args: Args) -> CallResult {
        let def = GLOBALS.iter().find(|g| g.name == func).ok_or("unknown global")?;
        let a = bind(func, def.sig, args)?;
        let v = |i: usize| a[i].as_vec3();
        let flat = |p: Vec3| p.xz().as_dvec2();
        // A place on whatever floor its height belongs to.
        let spot = |g: &crate::Grid, p: Vec3| g.place(flat(p), p.y, g.flat);
        let finite = |i: usize| if v(i).is_finite() { Ok(v(i)) } else { Err(format!("{func}: the position is not a number")) };
        match func {
            "crowd.add" => {
                let p = finite(0)?;
                let radius = a[3].as_f32();
                if !(radius > 0.0 && radius <= MAX_RADIUS) {
                    return Err(format!("{func}: radius must be above 0 and at most {MAX_RADIUS}, got {radius}"));
                }
                self.far_fresh = false;
                let at = spot(&self.grid, p);
                let mut u = Agent::new(at, Self::team(func, &a[1])?, a[2].as_f32().max(0.0));
                u.height = self.grid.height(at).unwrap_or(p.y);
                (u.height_before, u.radius, u.look, u.color) = (u.height, radius, a[4].as_i64(), a[5].as_vec4());
                (u.seed, u.scale) = (a[6].as_f32(), a[7].as_f32());
                return Ok(self.agents.add(u).into());
            }
            "crowd.remove" => {
                self.far_fresh = false;
                return Ok(self.agents.remove(a[0].as_i64()).into());
            }
            "crowd.clear" => *self = Crowd::new(),
            "crowd.move_to" => {
                let target = spot(&self.grid, finite(1)?);
                let anchor = Cell::at(if a[3].as_bool() { spot(&self.grid, v(2)) } else { target });
                let anchor = self.grid.open(anchor).unwrap_or(anchor);
                let u = self.agent(func, &a[0])?;
                u.go(target, anchor, a[5].as_f32());
                u.breaks = a[4].as_bool();
            }
            "crowd.chase" => {
                let t = a[1].as_i64();
                if self.agents.get(t).is_none() {
                    return Err(format!("{func}: there is no unit {t}"));
                }
                let u = self.agent(func, &a[0])?;
                let reach = a[2].as_f32().max(0.0);
                if u.goal != Goal::Chase(t, reach) || u.breaks != a[3].as_bool() {
                    (u.goal, u.breaks) = (Goal::Chase(t, reach), a[3].as_bool());
                    (u.way, u.stuck, u.nearest, u.state) = (DVec2::NAN, 0, f32::MAX, 1);
                }
            }
            "crowd.stop" => {
                let u = self.agent(func, &a[0])?;
                (u.goal, u.state) = (Goal::Stay, 0);
            }
            "crowd.face" => {
                let to = flat(v(1));
                let u = self.agent(func, &a[0])?;
                let d = (to - u.spot()).as_vec2();
                crate::agents::turn(u, d, 1.0 / 60.0);
                if a[2].as_bool() {
                    let id = u.id;
                    self.agents.faces.insert(id, d);
                }
            }
            "crowd.place" => {
                let p = finite(1)?;
                let at = spot(&self.grid, p);
                let height = self.grid.height(at).unwrap_or(p.y);
                let u = self.agent(func, &a[0])?;
                (u.at, u.before, u.height, u.height_before, u.velocity, u.way) = (at, at, height, height, Vec2::ZERO, DVec2::NAN);
                u.state &= !state::THROWN;
                let id = u.id;
                self.agents.flights.retain(|f| f.id != id);
                self.far_fresh = false;
            }
            "crowd.carry" => {
                let p = finite(1)?;
                let at = self.grid.place(flat(p), p.y, false);
                let u = self.agent(func, &a[0])?;
                u.before = on_level(u.before, level(at));
                (u.at, u.height, u.yaw, u.velocity, u.way) = (at, p.y, a[2].as_f32(), Vec2::ZERO, DVec2::NAN);
                self.far_fresh = false;
            }
            "crowd.throw" => {
                let (v, up) = (finite(1)?, a[2].as_f32().max(0.0));
                let u = self.agent(func, &a[0])?;
                (u.state, u.velocity, u.way) = (u.state | state::THROWN, Vec2::ZERO, DVec2::NAN);
                let id = u.id;
                match self.agents.flights.iter_mut().find(|f| f.id == id) {
                    // Two blasts at once throw farther than one.
                    Some(f) => (f.velocity, f.rise) = (f.velocity + v.xz(), f.rise + v.y),
                    None => self.agents.flights.push(Flight { id, velocity: v.xz(), rise: v.y, up, up_before: up }),
                }
            }
            "crowd.set_speed" => self.agent(func, &a[0])?.speed = a[1].as_f32().max(0.0),
            "crowd.set_team" => {
                self.agent(func, &a[0])?.team = Self::team(func, &a[1])?;
                self.far_fresh = false;
            }
            "crowd.set_room" => {
                let id = self.agent(func, &a[0])?.id;
                match a[1].as_f32().clamp(0.0, 0.5) {
                    0.0 => self.agents.room.remove(&id),
                    m => self.agents.room.insert(id, m),
                };
            }
            "crowd.feel" => {
                let id = self.agent(func, &a[0])?.id;
                let mood = MOODS.iter().position(|m| *m == a[1].as_str()).ok_or_else(|| format!("{func}: `{}` is no mood; there are {}", a[1].as_str(), MOODS.join(", ")))? as u8;
                let feeling = Feeling { mood, strength: a[2].as_f32().clamp(0.0, 1.0), talks: a[3].as_bool() };
                match mood == 0 && !feeling.talks {
                    true => self.agents.feelings.remove(&id),
                    false => self.agents.feelings.insert(id, feeling),
                };
            }
            "crowd.set_opens" => {
                let u = self.agent(func, &a[0])?;
                (u.opens, u.way) = (a[1].as_bool(), DVec2::NAN);
            }
            "crowd.set_ghost" => {
                let u = self.agent(func, &a[0])?;
                (u.ghost, u.velocity) = (a[1].as_bool(), Vec2::ZERO);
            }
            "crowd.set_look" => {
                let tick = self.agents.tick;
                let u = self.agent(func, &a[0])?;
                (u.look, u.color) = (a[1].as_i64(), a[2].as_vec4());
                u.set_pose(a[3].as_f32(), false, tick);
            }
            "crowd.set_scale" => {
                let scale = a[1].as_f32();
                if !(scale > 0.0 && scale.is_finite()) {
                    return Err(format!("{func}: scale must be above 0, got {scale}"));
                }
                self.agent(func, &a[0])?.scale = scale;
            }
            "crowd.set_pose" => {
                let tick = self.agents.tick;
                self.agent(func, &a[0])?.set_pose(a[1].as_f32(), a[2].as_bool(), tick);
            }
            "crowd.touch" => {
                let (id, hand) = (self.agent(func, &a[0])?.id, hand(func, a[1].as_str())?);
                let (other, place) = (self.agent(func, &a[2])?.id, a[3].as_str());
                if other == id {
                    return Err(format!("{func}: a unit cannot touch itself this way"));
                }
                body_place(place).map_err(|e| format!("{func}: {e}"))?;
                self.agents.touches.insert((id, hand), Touch { on: On::Unit(other, place.into()), fingers: finite(4)? });
            }
            "crowd.reach" => {
                let (id, hand, at, out) = (self.agent(func, &a[0])?.id, hand(func, a[1].as_str())?, finite(2)?, finite(3)?);
                if out.length_squared() < 1e-9 {
                    return Err(format!("{func}: `out` is the way out of the surface and cannot be zero"));
                }
                let before = match self.agents.touches.get(&(id, hand)) {
                    Some(Touch { on: On::Point { before, .. }, .. }) => *before,
                    _ => at,
                };
                self.agents.touches.insert((id, hand), Touch { on: On::Point { at, before, out }, fingers: finite(4)? });
            }
            "crowd.watch" => {
                let (id, other) = (self.agent(func, &a[0])?.id, self.agent(func, &a[1])?.id);
                if other == id {
                    return Err(format!("{func}: a unit cannot watch itself"));
                }
                self.agents.watches.insert(id, Watch::Unit(other));
            }
            "crowd.watch_point" => {
                let (id, at) = (self.agent(func, &a[0])?.id, finite(1)?);
                self.agents.watches.insert(id, Watch::Point(at));
            }
            "crowd.watch_nothing" => {
                // Also for one that is gone by now.
                self.agents.watches.remove(&a[0].as_i64());
            }
            "crowd.let_go" => {
                let id = self.agent(func, &a[0])?.id;
                match a[1].as_str() {
                    "" => self.agents.touches.retain(|k, _| k.0 != id),
                    name => _ = self.agents.touches.remove(&(id, hand(func, name)?)),
                }
            }
            "crowd.position" => {
                let id = self.agent(func, &a[0])?.id;
                return Ok(self.place(self.agents.get(id).unwrap()).into());
            }
            "crowd.yaw" => return Ok(self.agent(func, &a[0])?.yaw.into()),
            "crowd.walked" => return Ok(self.agent(func, &a[0])?.phase.into()),
            "crowd.positions" => return self.each(func, &a[0], |u| self.place(u).into()),
            "crowd.levels" => return self.each(func, &a[0], |u| (level(u.at) as i64).into()),
            "crowd.states" => return self.each(func, &a[0], |u| u.state.into()),
            "crowd.wall_of" => {
                let c = self.agent(func, &a[0])?.wall.center();
                let y = if self.grid.flat { self.grid.rise(c) } else { self.grid.height(c).unwrap_or(0.0) };
                return Ok(Vec3::new(on_level(c, 0).x as f32, y, c.y as f32).into());
            }
            "crowd.nearest" => {
                self.see();
                let (teams, r, sight) = (a[1].as_i64() as u32, a[2].as_f32().clamp(0.0, 1000.0), a[3].as_bool());
                let mut found: Vec<(f32, u32, DVec2)> = vec![];
                let mut out = Vec::with_capacity(a[0].as_list().len());
                for id in a[0].as_list() {
                    let Some(u) = self.agents.get(id.as_i64()) else {
                        out.push(Value::Int(0));
                        continue;
                    };
                    found.clear();
                    self.far.around(u.spot(), r, |s, d, d2, _, team| {
                        if teams >> team & 1 == 0 {
                            return;
                        }
                        let Some(o) = self.agents.slots[s as usize].as_ref().filter(|o| o.id != u.id) else { return };
                        // On one level the walls are asked along the way from one to the other, as rounded as it was found.
                        let one = level(o.at) == level(u.at);
                        let up = if one { 0.0 } else { self.between(o.at, u.at) };
                        found.push((d2 + up * up, s, if one { u.at + d.as_dvec2() } else { o.at }));
                    });
                    // The first try nearly always succeeds, so sorting all of them would be waste.
                    let mut hit = None;
                    while let Some(i) = (0..found.len()).min_by(|a, b| found[*a].0.total_cmp(&found[*b].0).then(found[*a].1.cmp(&found[*b].1))) {
                        let f = found.swap_remove(i);
                        if !sight || self.grid.sight(u.at, f.2) {
                            hit = Some(f);
                            break;
                        }
                    }
                    out.push(hit.map_or(0, |h| self.agents.slots[h.1 as usize].as_ref().unwrap().id).into());
                }
                return Ok(out.into());
            }
            "crowd.near" => {
                self.see();
                let teams = a[2].as_i64() as u32;
                let mut found: Vec<(f32, Id)> = vec![];
                let (at, r) = (spot(&self.grid, v(0)), a[1].as_f32().clamp(0.0, 1000.0));
                self.far.around(flat(v(0)), r, |s, _, d2, _, team| {
                    if teams >> team & 1 == 1 {
                        let o = self.agents.slots[s as usize].as_ref().unwrap();
                        let up = if level(o.at) == level(at) { 0.0 } else { self.between(o.at, at) };
                        if d2 + up * up <= r * r {
                            found.push((d2 + up * up, o.id));
                        }
                    }
                });
                found.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                return Ok(list(found.into_iter().take(a[3].as_i64().max(0) as usize).map(|f| f.1)));
            }
            "crowd.sight" => return Ok(self.grid.sight(spot(&self.grid, v(0)), spot(&self.grid, v(1))).into()),
            "crowd.distance" => {
                let (from, to) = (self.grid.open(Cell::at(spot(&self.grid, v(0)))), self.grid.open(Cell::at(spot(&self.grid, v(1)))));
                let (Some(from), Some(to)) = (from, to) else { return Ok((-1.0f32).into()) };
                return Ok(self.fields.distance(&self.grid, from, to, if a[2].as_bool() { way::BREAKS } else { way::PLAIN }).unwrap_or(-1.0).into());
            }
            "crowd.open_point" => {
                let at = spot(&self.grid, v(0));
                let c = Cell::at(at);
                let o = self.grid.open(c).ok_or_else(|| format!("{func}: nothing within 24 m of {} can be walked on", v(0)))?;
                let p = if o == c { at } else { o.center() };
                let y = if self.grid.flat { self.grid.rise(p) } else { self.grid.height(p).unwrap_or(v(0).y) };
                return Ok(Vec3::new(on_level(p, 0).x as f32, y, p.y as f32).into());
            }
            "crowd.set_cells" => {
                let c = Cell::at(flat(v(0)) + 0.001);
                for (z, row) in a[1].as_list().iter().enumerate() {
                    for (x, k) in row.as_str().char_indices().filter(|(_, k)| *k != ' ') {
                        self.grid.set(Cell::new(c.x + x as i32, c.z + z as i32), kind(k.encode_utf8(&mut [0; 4]))?);
                    }
                }
            }
            "crowd.lay_floor" => {
                let (corner, l, rise, slope) = (finite(0)?, a[2].as_i64(), a[3].as_f32(), v(4).xz());
                if !(1..=LEVELS as i64).contains(&l) {
                    return Err(format!("{func}: level must be 1..{LEVELS}, got {l}"));
                }
                let c = Cell::at(flat(corner) + 0.001).on_level(l as i32);
                for (z, row) in a[1].as_list().iter().enumerate() {
                    for (x, k) in row.as_str().char_indices().filter(|(_, k)| *k != ' ') {
                        let (dx, dz) = (x as i32, z as i32);
                        let rise = rise + slope.dot(Vec2::new(dx as f32, dz as f32));
                        self.grid.lay(Cell::new(c.x + dx, c.z + dz), kind(k.encode_utf8(&mut [0; 4]))?, Floor { base: corner.y, rise, slope });
                    }
                }
            }
            "crowd.link" => {
                let (la, lb) = (a[1].as_i64(), a[3].as_i64());
                if la == lb || !(0..=LEVELS as i64).contains(&la) || !(0..=LEVELS as i64).contains(&lb) {
                    return Err(format!("{func}: needs two different levels in 0..{LEVELS}, got {la} and {lb}"));
                }
                let (from, to) = (Cell::at(flat(finite(0)?)), Cell::at(flat(finite(2)?)));
                if (from.x - to.x).abs() + (from.z - to.z).abs() != 1 {
                    return Err(format!("{func}: the two cells must lie side by side"));
                }
                self.grid.link(from.on_level(la as i32), to.on_level(lb as i32));
            }
            "crowd.clear_floors" => {
                let (from, to) = (Cell::at(flat(v(0)) + 0.001), Cell::at(flat(v(0)) + flat(v(1)) - 0.001));
                let to = Cell::new(to.x + 1, to.z + 1);
                self.grid.clear_floors(from, to);
                for u in self.agents.slots.iter_mut().flatten() {
                    let c = Cell::at(u.spot());
                    if level(u.at) != 0 && c.x >= from.x && c.z >= from.z && c.x < to.x && c.z < to.z {
                        (u.at, u.before) = (u.spot(), on_level(u.before, 0));
                        u.height = self.grid.height(u.at).unwrap_or(u.height);
                        (u.height_before, u.way) = (u.height, DVec2::NAN);
                    }
                }
                self.far_fresh = false;
            }
            "crowd.set_flat" => self.grid.flat = a[0].as_bool(),
            "crowd.height" => return Ok(self.grid.height(spot(&self.grid, v(0))).unwrap_or(v(0).y).into()),
            "crowd.set_cell" => self.grid.set(Cell::at(spot(&self.grid, v(0))), kind(a[1].as_str())?),
            "crowd.get_cell" => {
                let k = self.grid.get(Cell::at(spot(&self.grid, v(0))));
                return Ok(if k == 0 { String::new() } else { (k as char).to_string() }.as_str().into());
            }
            "crowd.unload_cells" => self.grid.unload(Cell::at(flat(v(0))), Cell::at(flat(v(0)) + flat(v(1)))),
            "crowd.count" => return Ok((self.agents.iter().filter(|u| a[0].as_i64() as u32 >> u.team & 1 == 1).count() as i64).into()),
            _ => return Err(format!("{func} is not implemented")),
        }
        Ok(Value::Nil)
    }

    fn each(&self, func: &str, ids: &Value, f: impl Fn(&Agent) -> Value) -> CallResult {
        let r: Result<Vec<Value>, String> = ids.as_list().iter().map(|i| self.agents.get(i.as_i64()).map(&f).ok_or_else(|| format!("{func}: there is no unit {}", i.as_i64()))).collect();
        Ok(r?.into())
    }
}
