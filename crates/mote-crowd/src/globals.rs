//! `crowd.*`: how scripts and tools use the crowd. Positions are `Vec3` as everywhere in 3D; the
//! height is that of the ground where it has one, and otherwise only carried along for drawing.

use crate::agents::{state, Agent, Flight, Goal, Id, MAX_RADIUS};
use crate::grid::{blocks_sight, breakable, walkable, way, Cell, SOLID, WATER};
use crate::Crowd;
use mote_core::glam::{DVec2, Vec2, Vec3, Vec3Swizzles};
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
    GlobalDef { name: "crowd.face", sig: "(id: Int, point: Vec3)", doc: "Turn a standing unit towards a point, by the usual turning speed. Call it each tick." },
    GlobalDef { name: "crowd.place", sig: "(id: Int, position: Vec3)", doc: "Put a unit somewhere at once." },
    GlobalDef { name: "crowd.carry", sig: "(id: Int, position: Vec3, yaw: Float)", doc: "Take a unit along in a boat or on a cart: at that height instead of on the ground, turned that way, and drawn smoothly between ticks. Make it a ghost first and call this each tick; `place` puts it back on the ground." },
    GlobalDef { name: "crowd.throw", sig: "(id: Int, velocity: Vec3)", doc: "Throw a unit, also a ghost, through the air, by a blast for example. Walls stop it. Until it lies still it follows no orders and `states` has bit 16." },
    GlobalDef { name: "crowd.set_speed", sig: "(id: Int, speed: Float)", doc: "Walking speed in metres per second." },
    GlobalDef { name: "crowd.set_team", sig: "(id: Int, team: Int)", doc: "Change sides." },
    GlobalDef { name: "crowd.set_room", sig: "(id: Int, metres: Float)", doc: "While it stands, the unit keeps this much free around its body, up to 0.5 metres: it drifts off walls and off others of its team who stand. For arms and weapons that reach out, as in a fight. 0 ends it. Not part of saved games, so say it again after a load." },
    GlobalDef { name: "crowd.set_opens", sig: "(id: Int, opens: Bool)", doc: "Let a unit through gates." },
    GlobalDef { name: "crowd.set_ghost", sig: "(id: Int, ghost: Bool)", doc: "A ghost stays where it is and nobody walks around it, such as a body on the ground." },
    GlobalDef { name: "crowd.set_look", sig: "(id: Int, look: Int, color: Color, pose: Float = 0)", doc: "Change how a unit is drawn. `look` 0 hides it. `pose` chooses the move of a `CrowdInstance3D` with a model, and reaches the shader. A pose set in the tick when the unit was added counts as old: who is added lying does not fall first." },
    GlobalDef { name: "crowd.set_pose", sig: "(id: Int, pose: Float, again: Bool = false)", doc: "Change only the pose. `again` starts its move anew when the unit already has it." },
    GlobalDef { name: "crowd.set_scale", sig: "(id: Int, scale: Float)", doc: "Size a unit is drawn in, 1 as made. The room it takes on the ground stays." },
    GlobalDef { name: "crowd.position", sig: "(id: Int) -> Vec3", doc: "Where a unit is." },
    GlobalDef { name: "crowd.positions", sig: "(ids: List) -> List", doc: "Where many units are, in the same order. Much faster than asking for each." },
    GlobalDef { name: "crowd.states", sig: "(ids: List) -> List", doc: "What many units are doing, as bits: 1 moving, 2 arrived, 4 there is no way, 8 stopped by a wall or fence that can be broken, 16 thrown through the air." },
    GlobalDef { name: "crowd.wall_of", sig: "(id: Int) -> Vec3", doc: "Middle of the wall cell that stops the unit." },
    GlobalDef { name: "crowd.nearest", sig: "(ids: List, teams: Int, radius: Float, sight: Bool = true) -> List", doc: "For each unit the nearest other one of some teams within a radius, or 0. `teams` is a set of bits, 1 << team. With `sight`, walls hide." },
    GlobalDef { name: "crowd.near", sig: "(point: Vec3, radius: Float, teams: Int = -1, limit: Int = 64) -> List", doc: "Units around a point, nearest first." },
    GlobalDef { name: "crowd.sight", sig: "(from: Vec3, to: Vec3) -> Bool", doc: "Nothing blocks the view between two points." },
    GlobalDef { name: "crowd.distance", sig: "(from: Vec3, to: Vec3, breaks: Bool = false) -> Float", doc: "Length of the walk between two points, or -1 when there is no way." },
    GlobalDef { name: "crowd.open_point", sig: "(point: Vec3) -> Vec3", doc: "The point itself if units can stand there, or else the middle of the nearest free cell; on the ground where its height is known." },
    GlobalDef { name: "crowd.set_cells", sig: "(corner: Vec3, rows: List)", doc: "Describe ground: each text is a row along +x, each character one square metre. `0` to `9` can be walked on, 0 is best. `#` solid, `~` water, `w` breakable wall, `g` gate: a wall that opens for units with `set_opens`, `f` breakable fence that can be seen over, space leaves the cell as it is." },
    GlobalDef { name: "crowd.height", sig: "(point: Vec3) -> Float", doc: "Height of the ground that units walk on; the point's own where none is known. A landscape gives it, see LAND.md." },
    GlobalDef { name: "crowd.set_cell", sig: "(point: Vec3, kind: Str)", doc: "Change the ground of one square metre." },
    GlobalDef { name: "crowd.get_cell", sig: "(point: Vec3) -> Str", doc: "Ground at a point; empty where none is loaded." },
    GlobalDef { name: "crowd.unload_cells", sig: "(corner: Vec3, size: Vec3)", doc: "Forget the ground of an area, in blocks of 32 m. Units there stay where they are." },
    GlobalDef { name: "crowd.count", sig: "(teams: Int = -1) -> Int", doc: "Number of units of some teams." },
];

fn list<T: Into<Value>>(it: impl IntoIterator<Item = T>) -> Value {
    it.into_iter().map(Into::into).collect::<Vec<Value>>().into()
}
fn place(u: &Agent) -> Vec3 {
    Vec3::new(u.at.x as f32, u.height, u.at.y as f32)
}
fn kind(c: &str) -> Result<u8, String> {
    match c.as_bytes() {
        [k] if walkable(*k) || breakable(*k) || [SOLID, WATER].contains(k) => Ok(*k),
        _ => Err(format!("{c:?} is no kind of ground; use a digit, #, ~, w, g or f")),
    }
}

impl Crowd {
    fn agent(&mut self, func: &str, id: &Value) -> Result<&mut Agent, String> {
        let id = id.as_i64();
        self.agents.get_mut(id).ok_or_else(|| format!("{func}: there is no unit {id}"))
    }
    fn team(func: &str, v: &Value) -> Result<u8, String> {
        u8::try_from(v.as_i64()).ok().filter(|t| *t < 32).ok_or_else(|| format!("{func}: team must be 0..31, got {}", v.as_i64()))
    }
    fn see(&mut self) {
        if !self.far_fresh {
            self.far.build(&self.agents, 8.0);
            self.far_fresh = true;
        }
    }

    pub(crate) fn call(&mut self, func: &str, args: Args) -> CallResult {
        let def = GLOBALS.iter().find(|g| g.name == func).ok_or("unknown global")?;
        let a = bind(func, def.sig, args)?;
        let v = |i: usize| a[i].as_vec3();
        let flat = |p: Vec3| p.xz().as_dvec2();
        let finite = |i: usize| if v(i).is_finite() { Ok(v(i)) } else { Err(format!("{func}: the position is not a number")) };
        match func {
            "crowd.add" => {
                let p = finite(0)?;
                let radius = a[3].as_f32();
                if !(radius > 0.0 && radius <= MAX_RADIUS) {
                    return Err(format!("{func}: radius must be above 0 and at most {MAX_RADIUS}, got {radius}"));
                }
                self.far_fresh = false;
                let at = flat(p);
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
                let target = flat(finite(1)?);
                let anchor = Cell::at(if a[3].as_bool() { flat(v(2)) } else { target });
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
                let d = (to - u.at).as_vec2();
                crate::agents::turn(u, d, 1.0 / 60.0);
            }
            "crowd.place" => {
                let p = finite(1)?;
                let height = self.grid.height(flat(p)).unwrap_or(p.y);
                let u = self.agent(func, &a[0])?;
                (u.at, u.before, u.height, u.height_before, u.velocity, u.way) = (flat(p), flat(p), height, height, Vec2::ZERO, DVec2::NAN);
                u.state &= !state::THROWN;
                let id = u.id;
                self.agents.flights.retain(|f| f.id != id);
                self.far_fresh = false;
            }
            "crowd.carry" => {
                let p = finite(1)?;
                let u = self.agent(func, &a[0])?;
                (u.at, u.height, u.yaw, u.velocity, u.way) = (flat(p), p.y, a[2].as_f32(), Vec2::ZERO, DVec2::NAN);
                self.far_fresh = false;
            }
            "crowd.throw" => {
                let v = finite(1)?;
                let u = self.agent(func, &a[0])?;
                (u.state, u.velocity, u.way) = (u.state | state::THROWN, Vec2::ZERO, DVec2::NAN);
                let id = u.id;
                match self.agents.flights.iter_mut().find(|f| f.id == id) {
                    // Two blasts at once throw farther than one.
                    Some(f) => (f.velocity, f.rise) = (f.velocity + v.xz(), f.rise + v.y),
                    None => self.agents.flights.push(Flight { id, velocity: v.xz(), rise: v.y, up: 0.0, up_before: 0.0 }),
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
            "crowd.position" => {
                let u = self.agent(func, &a[0])?;
                return Ok(place(u).into());
            }
            "crowd.positions" => return self.each(func, &a[0], |u| place(u).into()),
            "crowd.states" => return self.each(func, &a[0], |u| u.state.into()),
            "crowd.wall_of" => {
                let c = self.agent(func, &a[0])?.wall.center();
                return Ok(Vec3::new(c.x as f32, self.grid.height(c).unwrap_or(0.0), c.y as f32).into());
            }
            "crowd.nearest" => {
                self.see();
                let (teams, r, sight) = (a[1].as_i64() as u32, a[2].as_f32().clamp(0.0, 1000.0), a[3].as_bool());
                let mut found: Vec<(f32, u32, Vec2)> = vec![];
                let mut out = Vec::with_capacity(a[0].as_list().len());
                for id in a[0].as_list() {
                    let Some(u) = self.agents.get(id.as_i64()) else {
                        out.push(Value::Int(0));
                        continue;
                    };
                    found.clear();
                    self.far.around(u.at, r, |s, d, d2, _, team| {
                        if teams >> team & 1 == 1 && self.agents.slots[s as usize].as_ref().is_some_and(|o| o.id != u.id) {
                            found.push((d2, s, d));
                        }
                    });
                    // The first try nearly always succeeds, so sorting all of them would be waste.
                    let mut hit = None;
                    while let Some(i) = (0..found.len()).min_by(|a, b| found[*a].0.total_cmp(&found[*b].0).then(found[*a].1.cmp(&found[*b].1))) {
                        let f = found.swap_remove(i);
                        if !sight || self.grid.line(u.at, u.at + f.2.as_dvec2(), blocks_sight) {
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
                self.far.around(flat(v(0)), a[1].as_f32().clamp(0.0, 1000.0), |s, _, d2, _, team| {
                    if teams >> team & 1 == 1 {
                        found.push((d2, self.agents.slots[s as usize].as_ref().unwrap().id));
                    }
                });
                found.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                return Ok(list(found.into_iter().take(a[3].as_i64().max(0) as usize).map(|f| f.1)));
            }
            "crowd.sight" => return Ok(self.grid.line(flat(v(0)), flat(v(1)), blocks_sight).into()),
            "crowd.distance" => {
                let (from, to) = (self.grid.open(Cell::at(flat(v(0)))), self.grid.open(Cell::at(flat(v(1)))));
                let (Some(from), Some(to)) = (from, to) else { return Ok((-1.0f32).into()) };
                return Ok(self.fields.distance(&self.grid, from, to, if a[2].as_bool() { way::BREAKS } else { way::PLAIN }).unwrap_or(-1.0).into());
            }
            "crowd.open_point" => {
                let c = Cell::at(flat(v(0)));
                let o = self.grid.open(c).ok_or_else(|| format!("{func}: nothing within 24 m of {} can be walked on", v(0)))?;
                let p = if o == c { flat(v(0)) } else { o.center() };
                return Ok(Vec3::new(p.x as f32, self.grid.height(p).unwrap_or(v(0).y), p.y as f32).into());
            }
            "crowd.set_cells" => {
                let c = Cell::at(flat(v(0)) + 0.001);
                for (z, row) in a[1].as_list().iter().enumerate() {
                    for (x, k) in row.as_str().char_indices().filter(|(_, k)| *k != ' ') {
                        self.grid.set(Cell::new(c.x + x as i32, c.z + z as i32), kind(k.encode_utf8(&mut [0; 4]))?);
                    }
                }
            }
            "crowd.height" => return Ok(self.grid.height(flat(v(0))).unwrap_or(v(0).y).into()),
            "crowd.set_cell" => self.grid.set(Cell::at(flat(v(0))), kind(a[1].as_str())?),
            "crowd.get_cell" => {
                let k = self.grid.get(Cell::at(flat(v(0))));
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
