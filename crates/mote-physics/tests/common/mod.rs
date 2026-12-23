//! A world with physics and a script host whose one class runs closures.
#![allow(dead_code, unused_imports)]

pub use mote_core::glam::{Quat, Vec2, Vec3, vec2, vec3};
use mote_core::world::{Args, CallResult, Callback, Level, ScriptClass};
pub use mote_core::*;
use mote_physics::Physics;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

type Tick = Box<dyn Fn(&mut World, NodeId, f32)>;
type Hit = Box<dyn Fn(&mut World, NodeId, &str, Args)>;

/// Scripts of class `Bot`: `tick` is `_PhysicsProcess`, `hit` gets every method call.
#[derive(Default)]
pub struct Bots {
    pub tick: RefCell<Option<Tick>>,
    pub hit: RefCell<Option<Hit>>,
}
impl ScriptHost for Bots {
    fn classes(&self) -> Vec<ScriptClass> {
        vec![]
    }
    fn has_class(&self, n: &str) -> bool {
        n == "Bot"
    }
    fn attach(&self, _: &mut World, _: NodeId, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn detach(&self, _: &mut World, _: NodeId) {}
    fn callback(&self, w: &mut World, nodes: &[NodeId], cb: Callback, dt: f64) {
        if let (Callback::PhysicsProcess, Some(f)) = (cb, &*self.tick.borrow()) {
            for n in nodes {
                if w.alive(*n) {
                    f(w, *n, dt as f32);
                }
            }
        }
    }
    fn has_method(&self, _: &World, _: NodeId, m: &str) -> bool {
        m.starts_with("On")
    }
    fn call(&self, w: &mut World, n: NodeId, m: &str, a: &[Value]) -> CallResult {
        if let Some(f) = &*self.hit.borrow() {
            f(w, n, m, a);
        }
        Ok(Value::Nil)
    }
    fn get(&self, _: &World, _: NodeId, _: &str) -> Option<Value> {
        None
    }
    fn set(&self, _: &mut World, _: NodeId, _: &str, _: Value) -> Option<Result<(), String>> {
        None
    }
    fn state(&self, _: &World, _: NodeId) -> BTreeMap<String, Value> {
        BTreeMap::new()
    }
    fn save(&self, _: &World) -> Vec<u8> {
        vec![]
    }
    fn load(&self, _: &mut World, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

pub struct Game {
    pub w: World,
    pub bots: Rc<Bots>,
}
impl std::ops::Deref for Game {
    type Target = World;
    fn deref(&self) -> &World {
        &self.w
    }
}
impl std::ops::DerefMut for Game {
    fn deref_mut(&mut self) -> &mut World {
        &mut self.w
    }
}

pub fn game(scene: &str) -> Game {
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", scene)])));
    let physics = Physics::new(&w.settings);
    w.add_module(Box::new(physics));
    let bots = Rc::new(Bots::default());
    w.set_host(Some(bots.clone()));
    w.record_events = true;
    w.start().unwrap();
    let g = Game { w, bots };
    g.no_errors();
    g
}

impl Game {
    pub fn errors(&self) -> Vec<String> {
        self.w.log.iter().filter(|l| l.level >= Level::Warning).map(|l| l.message.clone()).collect()
    }
    pub fn no_errors(&self) {
        assert_eq!(self.errors(), Vec::<String>::new());
    }
    pub fn at(&self, p: &str) -> NodeId {
        self.w.find(self.w.scene_root(), p).unwrap_or_else(|| panic!("no node {p}"))
    }
    pub fn prop(&self, p: &str, name: &str) -> Value {
        self.w.get(self.at(p), name).unwrap_or_else(|| panic!("{p} has no {name}"))
    }
    pub fn v2(&self, p: &str, name: &str) -> Vec2 {
        self.prop(p, name).as_vec2()
    }
    pub fn v3(&self, p: &str, name: &str) -> Vec3 {
        self.prop(p, name).as_vec3()
    }
    pub fn yes(&self, p: &str, name: &str) -> bool {
        self.prop(p, name).as_bool()
    }
    pub fn put(&mut self, p: &str, name: &str, v: impl Into<Value>) {
        let id = self.at(p);
        self.w.set(id, name, v.into()).unwrap();
    }
    pub fn run(&mut self, p: &str, method: &str, args: &[Value]) -> Value {
        let id = self.at(p);
        self.w.call(id, method, args).unwrap()
    }
    pub fn ask(&mut self, f: &str, args: &[Value]) -> Value {
        self.w.call_global(f, args).unwrap()
    }
    pub fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.w.step(vec![]);
        }
    }
    pub fn on_tick(&self, f: impl Fn(&mut World, NodeId, f32) + 'static) {
        *self.bots.tick.borrow_mut() = Some(Box::new(f));
    }
    pub fn on_hit(&self, f: impl Fn(&mut World, NodeId, &str, Args) + 'static) {
        *self.bots.hit.borrow_mut() = Some(Box::new(f));
    }
    /// Signals since the last call, as `Node.signal(arg)`.
    pub fn signals(&mut self) -> Vec<String> {
        let events = std::mem::take(&mut self.w.events);
        let last = |p: &str| p.rsplit('/').next().unwrap().to_string();
        let arg = |v: &serde_json::Value| {
            if let Some(p) = v["node"].as_str() {
                return last(p);
            }
            let id = v.as_str().and_then(|s| s.strip_prefix('#')).and_then(|_| Value::from_json(v).coerce(Ty::Node).ok());
            match id {
                Some(id) => self.w.get_node(id.as_node()).map_or("freed".into(), |n| n.name.to_string()),
                None => v.as_str().map(str::to_string).unwrap_or(v.to_string()),
            }
        };
        events.iter().filter(|e| e.kind == "signal").map(|e| format!("{}.{}({})", last(&e.node), e.detail, e.args.iter().map(arg).collect::<Vec<_>>().join(","))).collect()
    }
    fn physics(&mut self) -> Vec<u8> {
        self.w.with_module::<Physics, _>(|_, p| p.save()).unwrap()
    }
    /// Play on, go back, and play again: every tick must be the same.
    pub fn same_future(&mut self, ticks: usize) {
        let save = self.w.save_snapshot();
        let run = |g: &mut Game| (0..ticks).map(|_| { g.w.step(vec![]); (g.w.state_hash(), g.w.readable_state(), g.physics()) }).collect::<Vec<_>>();
        let first = run(self);
        self.w.load_snapshot(&save).unwrap();
        assert!(self.w.save_snapshot() == save, "loading and saving gives the same bytes");
        let second = run(self);
        for (tick, (a, b)) in first.iter().zip(&second).enumerate() {
            if a.0 != b.0 {
                let nodes: Vec<_> = a.1.iter().filter(|(k, v)| b.1.get(*k) != Some(v)).map(|(k, v)| format!("{k}: {v:?}\nbut {:?}", b.1.get(k))).take(3).collect();
                panic!("the future differs {tick} ticks after the restore (physics state equal: {}): {}", a.2 == b.2, nodes.join("\n"));
            }
        }
    }
}

#[track_caller]
pub fn near(a: f32, b: f32, tolerance: f32) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b} (within {tolerance})");
}
