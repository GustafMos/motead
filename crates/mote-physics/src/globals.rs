//! `physics2d.*` and `physics3d.*`: questions and settings that belong to no node.

use super::*;
use mote_core::sig::bind;
use std::collections::BTreeMap;

pub static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "physics2d.raycast", sig: "(from: Vec2, to: Vec2, mask: Int = 4294967295, exclude: List = [], areas: Bool = false) -> Any", doc: "First body on a line, as {collider, position, normal, distance}, or null. `exclude` is a list of nodes." },
    GlobalDef { name: "physics2d.shape_overlap", sig: "(shape: Str, position: Vec2, size: Vec2, rotation: Float = 0, mask: Int = 4294967295, exclude: List = [], areas: Bool = false) -> List", doc: "Bodies touching a `rect` of a size, or a `circle` with the diameter `size.x`." },
    GlobalDef { name: "physics2d.point", sig: "(position: Vec2, mask: Int = 4294967295, exclude: List = [], areas: Bool = false) -> List", doc: "Bodies that contain a point." },
    GlobalDef { name: "physics2d.find_path", sig: "(from: Vec2, to: Vec2, radius: Float = 12, mask: Int = 1, cell_size: Float = 16) -> List", doc: "Points of a way around static bodies and tiles, ending at `to`. Empty when there is none." },
    GlobalDef { name: "physics2d.set_gravity", sig: "(gravity: Vec2)", doc: "Gravity in pixels per second squared, from now on." },
    GlobalDef { name: "physics2d.get_gravity", sig: "() -> Vec2", doc: "Current gravity, without the effect of areas." },
    GlobalDef { name: "physics3d.raycast", sig: "(from: Vec3, to: Vec3, mask: Int = 4294967295, exclude: List = [], areas: Bool = false) -> Any", doc: "First body on a line, as {collider, position, normal, distance}, or null. `exclude` is a list of nodes." },
    GlobalDef { name: "physics3d.shape_cast", sig: "(from: Vec3, to: Vec3, radius: Float, mask: Int = 4294967295, exclude: List = []) -> Any", doc: "First body met by a moving sphere, as {collider, position, normal, distance}, or null. `distance` is how far the sphere moves freely." },
    GlobalDef { name: "physics3d.sphere_overlap", sig: "(position: Vec3, radius: Float, mask: Int = 4294967295, exclude: List = [], areas: Bool = false) -> List", doc: "Bodies touching a sphere." },
    GlobalDef { name: "physics3d.box_overlap", sig: "(position: Vec3, size: Vec3, rotation: Quat = [0, 0, 0, 1], mask: Int = 4294967295, exclude: List = [], areas: Bool = false) -> List", doc: "Bodies touching a box." },
    GlobalDef { name: "physics3d.find_path", sig: "(from: Vec3, to: Vec3, radius: Float = 0.5, height: Float = 1.8, max_climb: Float = 0.4, mask: Int = 1, cell_size: Float = 0.5) -> List", doc: "Points of a way over the ground around static bodies, ending at `to`. Empty when there is none." },
    GlobalDef { name: "physics3d.set_gravity", sig: "(gravity: Vec3)", doc: "Gravity in metres per second squared, from now on." },
    GlobalDef { name: "physics3d.get_gravity", sig: "() -> Vec3", doc: "Current gravity, without the effect of areas." },
];

const MAX_SEARCH: usize = 20_000;

fn nodes(v: &Value) -> Vec<NodeId> {
    v.as_list().iter().map(|x| x.clone().coerce(mote_core::Ty::Node).unwrap_or_default().as_node()).collect()
}
fn hit(node: NodeId, position: impl Into<Value>, normal: impl Into<Value>, distance: f32) -> Value {
    let m = [("collider", node.into()), ("position", position.into()), ("normal", normal.into()), ("distance", distance.into())];
    m.into_iter().map(|(k, v)| (k.to_string(), v)).collect::<BTreeMap<_, Value>>().into()
}
fn list<T: Into<Value>>(it: impl IntoIterator<Item = T>) -> Value {
    it.into_iter().map(Into::into).collect::<Vec<Value>>().into()
}
fn positive(what: &str, v: f32) -> Result<f32, String> {
    if v > 0.0 && v.is_finite() { Ok(v) } else { Err(format!("{what} must be above 0, got {v}")) }
}

impl Physics {
    pub(crate) fn call(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        let def = GLOBALS.iter().find(|g| g.name == func).ok_or("unknown global")?;
        let a = bind(func, def.sig, args)?;
        if func.starts_with("physics2d") { self.call2(w, func, &a) } else { self.call3(w, func, &a) }
    }

    fn call2(&mut self, w: &mut World, func: &str, a: &[Value]) -> CallResult {
        use d2::{nav::Walker, query::Filter, rapier::prelude::*};
        let s = &mut self.two;
        s.sync(w);
        let k = s.k;
        let query = |i: usize, skip| Filter { mask: a[i].as_i64() as u32, bodies: true, areas: a[i + 2].as_bool(), obstacles: false, skip };
        let v = |i: usize| a[i].as_vec2() / k;
        Ok(match func {
            "physics2d.raycast" => {
                let skip = nodes(&a[3]);
                s.ray(v(0), v(1), &query(2, &skip)).map_or(Value::Nil, |h| hit(h.node, h.point * k, h.normal, h.distance * k))
            }
            "physics2d.shape_overlap" => {
                let size = v(2);
                let shape = match a[0].as_str() {
                    "circle" => SharedShape::ball(positive("size", size.x)? / 2.0),
                    "rect" => SharedShape::cuboid(positive("size", size.x)? / 2.0, positive("size", size.y)? / 2.0),
                    other => return Err(format!("{func}: shape must be rect or circle, got {other:?}")),
                };
                let skip = nodes(&a[5]);
                list(s.overlaps(&*shape, &Pose::new(v(1), a[3].as_f32()), &query(4, &skip)))
            }
            "physics2d.point" => {
                let skip = nodes(&a[2]);
                list(s.at_point(v(0), &query(1, &skip)))
            }
            "physics2d.find_path" => {
                let who = Walker {
                    radius: (a[2].as_f32() / k).max(d2::MARGIN * 4.0),
                    height: 0.0,
                    climb: 0.0,
                    cell: positive("cell_size", a[4].as_f32())? / k,
                    mask: a[3].as_i64() as u32,
                    max_search: MAX_SEARCH,
                };
                list(s.find_path(&who, v(0), v(1)).unwrap_or_default().into_iter().map(|p| p * k))
            }
            "physics2d.set_gravity" => {
                s.gravity = a[0].as_vec2();
                s.sim.wake_up_all(true);
                Value::Nil
            }
            "physics2d.get_gravity" => s.gravity.into(),
            _ => unreachable!("declared in GLOBALS"),
        })
    }

    fn call3(&mut self, w: &mut World, func: &str, a: &[Value]) -> CallResult {
        use d3::{nav::Walker, query::Filter, rapier::prelude::*, sweep::Mover};
        let s = &mut self.three;
        s.sync(w);
        let query = |i: usize, skip| Filter { mask: a[i].as_i64() as u32, bodies: true, areas: a[i + 2].as_bool(), obstacles: false, skip };
        let v = |i: usize| a[i].as_vec3();
        Ok(match func {
            "physics3d.raycast" => {
                let skip = nodes(&a[3]);
                s.ray(v(0), v(1), &query(2, &skip)).map_or(Value::Nil, |h| hit(h.node, h.point, h.normal, h.distance))
            }
            "physics3d.shape_cast" => {
                let skip = nodes(&a[4]);
                let m = Mover::single(SharedShape::ball(positive("radius", a[2].as_f32())?), v(0));
                let motion = v(1) - v(0);
                s.sweep(&m, motion, 0.0, &Filter::bodies(a[3].as_i64() as u32, &skip)).map_or(Value::Nil, |h| hit(h.node, h.point, h.normal, h.t * motion.length()))
            }
            "physics3d.sphere_overlap" => {
                let skip = nodes(&a[3]);
                list(s.overlaps(&Ball::new(positive("radius", a[1].as_f32())?), &Pose::from_translation(v(0)), &query(2, &skip)))
            }
            "physics3d.box_overlap" => {
                let half = v(1) / 2.0;
                positive("size", half.min_element())?;
                let skip = nodes(&a[4]);
                list(s.overlaps(&Cuboid::new(half), &Pose::from_parts(v(0), a[2].as_quat().normalize()), &query(3, &skip)))
            }
            "physics3d.find_path" => {
                let who = Walker {
                    radius: a[2].as_f32().max(d3::MARGIN * 4.0),
                    height: positive("height", a[3].as_f32())?,
                    climb: a[4].as_f32().max(0.0),
                    cell: positive("cell_size", a[6].as_f32())?,
                    mask: a[5].as_i64() as u32,
                    max_search: MAX_SEARCH,
                };
                list(s.find_path(&who, v(0), v(1)).unwrap_or_default())
            }
            "physics3d.set_gravity" => {
                s.gravity = v(0);
                s.sim.wake_up_all(true);
                Value::Nil
            }
            "physics3d.get_gravity" => s.gravity.into(),
            _ => unreachable!("declared in GLOBALS"),
        })
    }
}
