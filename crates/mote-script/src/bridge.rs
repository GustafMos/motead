//! Both directions of the language border, independent of how C# is hosted.
//!
//! # Safety of the world pointer
//!
//! A script runs only inside [`dispatch`], which borrows the world for the whole call and stores
//! it as a raw pointer in a thread local. While C# runs, Rust touches the world only in
//! [`engine_call`], which makes one short-lived reference from that pointer. Nesting works like a
//! stack: when the engine calls a script again, the inner `dispatch` stores a pointer derived
//! from the reference in use and puts the outer one back before it returns, so at any moment
//! only the innermost reference is active. A call from another thread, or outside a dispatch,
//! finds no pointer and gets an error. With `&World` the pointer is marked read-only and
//! operations that change the world are refused.

use crate::ops::{engine as op, script};
use mote_core::anim;
use mote_core::nodes::{self, Camera2D};
use mote_core::registry::{suggest, Hint};
use mote_core::value::{put_str, tag, Reader};
use mote_core::world::Level;
use mote_core::{glam, NodeId, Value, World};
use std::cell::{Cell, RefCell};

/// A way to reach compiled scripts. `dispatch` has the shape described in `ops.rs`.
pub trait Bridge {
    /// # Safety
    /// `out` must be valid for writing `cap` bytes.
    unsafe fn dispatch(&self, op: i32, input: &[u8], out: *mut u8, cap: i32) -> i32;
    /// Replace the running code. State is moved by the caller.
    #[cfg(not(target_arch = "wasm32"))]
    fn swap(&self, _assembly: &std::path::Path) -> Result<(), String> {
        Err("this build of the game cannot reload scripts".into())
    }
}

pub type EngineCall = unsafe extern "C" fn(i32, *const u8, i32, *mut u8, i32) -> i32;

#[derive(Clone, Copy)]
struct Current {
    world: *mut World,
    writable: bool,
}

thread_local! {
    static CURRENT: Cell<Current> = const { Cell::new(Current { world: std::ptr::null_mut(), writable: false }) };
    /// Result or error that did not fit, until C# takes it.
    static WAITING: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static SCRATCH: Cell<Vec<u8>> = const { Cell::new(Vec::new()) };
}

struct Restore(Current);
impl Drop for Restore {
    fn drop(&mut self) {
        CURRENT.set(self.0);
    }
}

/// World made available to scripts during a dispatch.
pub(crate) enum Access<'a> {
    None,
    Read(&'a World),
    Write(&'a mut World),
}

/// Call C#. Errors come back as text; nothing unwinds across the border.
pub(crate) fn dispatch(b: &dyn Bridge, world: Access, op: i32, input: &[u8]) -> Result<Vec<u8>, String> {
    let current = match world {
        Access::None => Current { world: std::ptr::null_mut(), writable: false },
        Access::Read(w) => Current { world: w as *const World as *mut World, writable: false },
        Access::Write(w) => Current { world: w, writable: true },
    };
    let _restore = Restore(CURRENT.replace(current));
    let mut out = Vec::with_capacity(256);
    // SAFETY: `out` has the capacity that is passed, and C# initialises the bytes it reports.
    unsafe {
        let n = b.dispatch(op, input, out.as_mut_ptr(), out.capacity() as i32);
        if n >= 0 {
            out.set_len((n as usize).min(out.capacity()));
            return Ok(out);
        }
        let need = if n == -1 { -b.dispatch(script::TAKE, &[], out.as_mut_ptr(), 0) - 2 } else { -n - 2 };
        out.reserve(need.max(0) as usize);
        let got = b.dispatch(script::TAKE, &[], out.as_mut_ptr(), out.capacity() as i32);
        out.set_len((got.max(0) as usize).min(out.capacity()));
        if n == -1 {
            return Err(String::from_utf8_lossy(&out).into_owned());
        }
    }
    Ok(out)
}

/// The function C# calls. See `ops.rs`.
///
/// # Safety
/// `input` must be readable for `in_len` bytes and `out` writable for `out_cap` bytes, and both
/// must stay so while the call runs.
#[cfg_attr(target_arch = "wasm32", unsafe(export_name = "mote_engine_call"))]
pub unsafe extern "C" fn engine_call(op: i32, input: *const u8, in_len: i32, out: *mut u8, out_cap: i32) -> i32 {
    let input = if in_len <= 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(input, in_len as usize) } };
    let deliver = |bytes: &[u8]| -> i32 {
        if bytes.len() <= out_cap.max(0) as usize {
            if !bytes.is_empty() {
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
            }
            return bytes.len() as i32;
        }
        WAITING.set(bytes.to_vec());
        -(bytes.len() as i32) - 2
    };
    let fail = |e: &str| {
        WAITING.set(e.as_bytes().to_vec());
        -1
    };
    if op == op::TAKE {
        let bytes = WAITING.take();
        return deliver(&bytes);
    }
    let cur = CURRENT.get();
    if cur.world.is_null() {
        return fail("the engine can only be used from game callbacks on the game thread");
    }
    // The buffer is reused between calls; a nested call finds it taken and makes its own.
    let mut buf = SCRATCH.take();
    buf.clear();
    let run = std::panic::AssertUnwindSafe(|| {
        // SAFETY: see the module docs.
        let r = if let Some(r) = read(unsafe { &*cur.world }, op, input, &mut buf) {
            r
        } else if cur.writable {
            write(unsafe { &mut *cur.world }, op, input, &mut buf)
        } else {
            Err("scripts cannot change the game while it is being inspected or saved".into())
        };
        match r {
            Ok(()) => deliver(&buf),
            Err(e) => fail(&e),
        }
    });
    let n = std::panic::catch_unwind(run).unwrap_or_else(|p| {
        let text = p.downcast_ref::<String>().map(String::as_str).or(p.downcast_ref::<&str>().copied()).unwrap_or("unknown");
        fail(&format!("the engine failed in operation {op}: {text}. This is an engine bug."))
    });
    SCRATCH.set(buf);
    n
}

const BAD: &str = "malformed call from C#; Mote.Sdk and the engine have different versions";
const DEAD: &str = "the node was freed";

type Res = Result<(), String>;

fn node(r: &mut Reader) -> Result<NodeId, String> {
    r.u64().map(NodeId).ok_or_else(|| BAD.into())
}
fn text(r: &mut Reader) -> Result<String, String> {
    r.str().map(str::to_string).ok_or_else(|| BAD.into())
}
fn values(r: &mut Reader) -> Result<Vec<Value>, String> {
    let n = r.u32().ok_or(BAD)?;
    (0..n).map(|_| r.value()).collect::<Option<_>>().ok_or_else(|| BAD.into())
}
fn floats(o: &mut Vec<u8>, v: &[f32]) {
    v.iter().for_each(|x| o.extend(x.to_le_bytes()));
}

/// Operations that only look. `None` when `op` is not one of them.
fn read(w: &World, op: i32, input: &[u8], o: &mut Vec<u8>) -> Option<Res> {
    let r = &mut Reader::new(input);
    let mut go = || -> Result<bool, String> {
        match op {
            op::GET => {
                let (id, p) = (node(r)?, r.u32().ok_or(BAD)? as usize);
                let n = w.get_node(id).ok_or(DEAD)?;
                let def = n.node_type().props.get(p).ok_or(BAD)?;
                match def.hint {
                    Hint::Virtual => w.get(id, def.name).unwrap_or_default().encode(o),
                    _ => n.props[p].encode(o),
                }
            }
            op::GET_NAMED => {
                let (id, name) = (node(r)?, text(r)?);
                let n = w.get_node(id).ok_or(DEAD)?;
                let v = w.get(id, &name).ok_or_else(|| {
                    let hint = suggest(&name, n.node_type().props.iter().map(|p| p.name)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                    format!("{} has no property `{name}`.{hint}", n.node_type().name())
                })?;
                v.encode(o);
            }
            op::FIND => {
                let (id, path) = (node(r)?, r.str().ok_or(BAD)?);
                o.extend(w.find(id, path).unwrap_or_default().0.to_le_bytes());
            }
            op::INFO => {
                let id = node(r)?;
                match w.get_node(id) {
                    Some(n) => {
                        o.extend([1 + n.freeing as u8, w.in_tree(id) as u8]);
                        o.extend(n.ty.to_le_bytes());
                        o.extend(n.parent.0.to_le_bytes());
                        put_str(o, &n.name);
                    }
                    None => o.extend([0; 16]),
                }
            }
            op::CHILDREN => {
                let n = w.get_node(node(r)?).ok_or(DEAD)?;
                o.extend((n.children.len() as u32).to_le_bytes());
                n.children.iter().for_each(|c| o.extend(c.0.to_le_bytes()));
            }
            op::PATH => o.extend(w.path_of(node(r)?).bytes()),
            op::POINTER => {
                let i = &w.input;
                floats(o, &[i.mouse.x, i.mouse.y, i.mouse_delta.x, i.mouse_delta.y, i.wheel.x, i.wheel.y]);
                o.push(i.mouse_captured as u8);
            }
            op::WORLD => {
                o.extend(w.tick.to_le_bytes());
                o.extend(w.time.to_le_bytes());
                o.extend(w.time_scale.to_le_bytes());
                o.extend(w.settings.tick_rate.to_le_bytes());
                o.push(w.paused as u8);
                o.extend(w.root.0.to_le_bytes());
                o.extend(w.scene_root().0.to_le_bytes());
                o.extend((w.screen_size().x.round() as u32).to_le_bytes());
                o.extend((w.screen_size().y.round() as u32).to_le_bytes());
            }
            op::XFORM => {
                let id = node(r)?;
                let n = w.get_node(id).ok_or(DEAD)?;
                if n.is(nodes::Node3D::ID) {
                    floats(o, &w.xform3(id).to_cols_array());
                } else if n.is(nodes::Node2D::ID) {
                    floats(o, &w.xform2(id).to_cols_array());
                } else {
                    return Err(BAD.into());
                }
            }
            op::ASSET => {
                let path = r.str().ok_or(BAD)?;
                let bytes = w.assets.read(path).ok_or_else(|| {
                    let files = w.assets.list();
                    let hint = suggest(path, files.iter().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                    format!("file `{path}` not found.{hint}")
                })?;
                o.extend(bytes.iter());
            }
            op::MOUSE_WORLD => {
                let win = w.screen_size();
                let mut p = w.input.mouse - win / 2.0;
                match anim::active_camera2(w).and_then(|c| w.get_node(c)) {
                    Some(c) => {
                        p /= c.vec2(Camera2D::zoom).max(glam::Vec2::splat(0.001));
                        if c.bool(Camera2D::rotating) {
                            p = glam::Vec2::from_angle(w.xform2(c.id).to_scale_angle_translation().1).rotate(p);
                        }
                        p += c.vec2(Camera2D::screen_center) + c.vec2(Camera2D::offset);
                    }
                    None => p = w.input.mouse,
                }
                floats(o, &[p.x, p.y]);
            }
            _ => return Ok(false),
        }
        Ok(true)
    };
    match go() {
        Ok(true) => Some(Ok(())),
        Ok(false) => None,
        Err(e) => Some(Err(e)),
    }
}

fn write(w: &mut World, op: i32, input: &[u8], o: &mut Vec<u8>) -> Res {
    let r = &mut Reader::new(input);
    match op {
        op::SET => {
            let (id, p, v) = (node(r)?, r.u32().ok_or(BAD)? as usize, r.value().ok_or(BAD)?);
            let ty = w.get_node(id).ok_or(DEAD)?.node_type();
            let def = ty.props.get(p).ok_or(BAD)?;
            if matches!(def.hint, Hint::None | Hint::State | Hint::Range(..)) && p != nodes::Node::script {
                w.put(id, p, World::check_prop(ty, p, v)?);
            } else {
                w.set(id, def.name, v)?;
            }
        }
        op::SET_NAMED => {
            let (id, name, v) = (node(r)?, text(r)?, r.value().ok_or(BAD)?);
            w.set(id, &name, v)?;
        }
        op::CALL => {
            let (id, builtin, method, args) = (node(r)?, r.u8().ok_or(BAD)?, text(r)?, values(r)?);
            if !w.alive(id) {
                return Err(DEAD.into());
            }
            if builtin == 1 { w.call_builtin(id, &method, &args) } else { w.call(id, &method, &args) }?.encode(o);
        }
        op::GLOBAL => {
            let (name, args) = (text(r)?, values(r)?);
            w.call_global(&name, &args)?.encode(o);
        }
        op::CONNECT => {
            let (id, signal, target, method, once) = (node(r)?, text(r)?, node(r)?, text(r)?, r.u8().ok_or(BAD)? != 0);
            if !w.alive(target) {
                return Err(DEAD.into());
            }
            w.connect(id, &signal, target, &method, values(r)?, once)?;
        }
        op::DISCONNECT => {
            let (id, signal, target, method) = (node(r)?, text(r)?, node(r)?, text(r)?);
            w.disconnect(id, &signal, target, &method);
        }
        op::EMIT => {
            let (id, signal, args) = (node(r)?, text(r)?, values(r)?);
            w.emit(id, &signal, &args);
        }
        op::DEFER => {
            let (id, method, args) = (node(r)?, text(r)?, values(r)?);
            w.defer_call(id, &method, args);
        }
        op::RENAME => {
            let (id, name) = (node(r)?, text(r)?);
            if !w.alive(id) {
                return Err(DEAD.into());
            }
            w.rename(id, &name)?;
        }
        op::CREATE => {
            let (ty, script) = (text(r)?, text(r)?);
            let id = w.create_orphan(&ty, if script.is_empty() { &ty } else { &script })?;
            if !script.is_empty() {
                // C# recognises the object that it is constructing right now.
                w.set(id, "script", script.into())?;
                w.attach_script(id);
            }
            o.extend(id.0.to_le_bytes());
        }
        op::INSTANTIATE => {
            let path = text(r)?;
            o.extend(w.instantiate_orphan(&path)?.0.to_le_bytes());
        }
        op::FREE => w.free_now(node(r)?),
        op::INPUT => {
            let (kind, name) = (r.u8().ok_or(BAD)?, r.str().ok_or(BAD)?);
            if kind < 4 && !w.input.bindings.contains_key(name) {
                let known: Vec<&str> = w.input.bindings.keys().map(String::as_str).collect();
                let hint = suggest(name, known.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                let list = known.into_iter().filter(|k| !k.starts_with("ui_")).collect::<Vec<_>>().join(", ");
                w.error("input", NodeId::NONE, format!("no input action `{name}` in mote.toml.{hint} Actions: {list}, ui_*"));
            }
            let i = &w.input;
            let v = match kind {
                0 => i.pressed(name) as u8 as f32,
                1 => i.just_pressed(name) as u8 as f32,
                2 => i.just_released(name) as u8 as f32,
                3 => i.strength(name),
                _ => i.source(name),
            };
            floats(o, &[v]);
        }
        op::SET_XFORM => {
            let id = node(r)?;
            let mut f = [0f32; 16];
            let is3 = w.get_node(id).ok_or(DEAD)?.is(nodes::Node3D::ID);
            for x in &mut f[..if is3 { 16 } else { 6 }] {
                *x = r.f32().ok_or(BAD)?;
            }
            if is3 {
                w.set_xform3(id, glam::Mat4::from_cols_array(&f));
            } else {
                w.set_xform2(id, glam::Affine2::from_cols_slice(&f[..6]));
            }
        }
        op::LOG => {
            let (level, id, message) = (r.u8().ok_or(BAD)?, node(r)?, text(r)?);
            let level = [Level::Debug, Level::Info, Level::Warning, Level::Error][level.min(3) as usize];
            w.log(level, "script", id, message);
        }
        _ => return Err(BAD.into()),
    }
    Ok(())
}

/// Type and tag table, for the generator.
pub(crate) const TAGS: &[(&str, u8)] = &[
    ("Nil", tag::NIL), ("Bool", tag::BOOL), ("Int", tag::INT), ("Float", tag::FLOAT), ("Str", tag::STR), ("Vec2", tag::VEC2),
    ("Vec3", tag::VEC3), ("Vec4", tag::VEC4), ("Quat", tag::QUAT), ("Color", tag::COLOR), ("Node", tag::NODE), ("List", tag::LIST), ("Map", tag::MAP),
];

