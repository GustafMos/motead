//! Editing a scene by hand while its game runs, instead of in a program of its own. F6 opens it. For people:
//! `docs/SCENE_EDIT.md`.
//!
//! [`files`] writes every gesture into the scene file and undoes it, [`space`] looks around and finds what is under the
//! mouse, [`shelf`] knows what can be put down, [`panel`] is what the page shows. Two small worlds of their own draw the
//! page and the lines over the game, so the game's state never contains them.

mod files;
mod keep;
mod panel;
mod shelf;
mod space;
mod town;

pub use keep::carry_on;

use crate::edit::{as_written, origin};
use crate::playtest::overlay::{Act, Overlay};
use crate::{screen, show, Session};
use files::History;
use mote_core::draw::DrawList;
use mote_core::glam::{Mat4, Vec2, Vec3};
use mote_core::input::InputEvent;
use mote_core::nodes::{self, MultiMeshInstance3D};
use mote_core::{NodeId, Value, World};
use mote_render::{Renderer, View};
use mote_runtime::{resolve, Edit};
use mote_text::TextEngine;
use panel::Row;
use serde_json::{json, Value as Json};
use shelf::{Shelf, Thing};
use space::Eye;
use town::Town;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

const PANEL: &[(&str, &str)] = &[
    ("main.scene", "[Node] Edit\n  [UILayer] Page\n    document = \"overlay.html\"\n"),
    ("overlay.html", include_str!("ui/panel.html")),
    ("panel.css", include_str!("ui/panel.css")),
];
const LINES: &[(&str, &str)] = &[
    ("main.scene", "[Node] Lines\n  [UILayer] Page\n    document = \"overlay.html\"\n    layer = -1\n"),
    ("overlay.html", include_str!("ui/lines.html")),
];

/// Something generated that the game lets go of when it is first changed, see `EditTake` in `docs/SCENE_EDIT.md`.
#[derive(Clone)]
struct Offer {
    into: String,
    name: String,
    what: String,
    props: serde_json::Map<String, Json>,
    /// Node, property and value.
    also: Vec<(String, String, Json)>,
}

/// What is selected.
#[derive(Clone)]
struct Picked {
    node: NodeId,
    path: String,
    /// One copy of a `MultiMeshInstance3D`.
    copy: Option<usize>,
    offer: Option<Offer>,
    /// The node that was seen, for going deeper with further clicks.
    seen: NodeId,
    /// Corners in its own space.
    extent: Option<(Vec3, Vec3)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Handle {
    X,
    Y,
    Z,
    Turn,
}

enum Drag {
    Look,
    Slide,
    /// Pressed on something, not moved yet.
    Press { at: Vec2 },
    /// Along the ground: from the point under the mouse to the thing.
    Move { off: Vec3, level: f32 },
    Flat { off: Vec2 },
    /// Along an axis of the world: where it began, and where on the axis the mouse was.
    Axis { axis: Vec3, from: Vec3, at: f32 },
    Turn { mouse: f32, turn: f32 },
    /// Strewing things while the button is down.
    Strew { last: Vec3 },
    /// Drawing an area for tiles; size of a cell.
    Paint { first: mote_collapse::At, size: Vec3 },
}

/// A thing on its way from the shelf into the scene.
struct Placing {
    thing: Thing,
    turn: f32,
    size: f32,
    /// Path of a node that shows it at the mouse.
    ghost: Option<String>,
    at: Option<Vec3>,
}

pub struct Editor {
    panel: Overlay,
    lines: Overlay,
    text: Rc<RefCell<TextEngine>>,
    open: bool,
    held_before: bool,
    /// None: the game's camera.
    eye: Option<Eye>,
    pace: f32,
    keys: BTreeSet<String>,
    mouse: Vec2,
    drag: Option<Drag>,
    picked: Option<Picked>,
    placing: Option<Placing>,
    town: Option<Town>,
    /// Many at once, each turned and sized a little differently.
    strew: bool,
    dice: u64,
    history: History,
    shelf: Shelf,
    /// The page: which side is shown, what is searched, what is being typed.
    tree: bool,
    find: String,
    every: bool,
    rows: Vec<Row>,
    typed: Option<(String, String)>,
    focus: String,
    outline: Vec<panel::Leaf>,
    asked: Vec<String>,
    told: String,
    bad: bool,
    told_until: f64,
    t: f64,
    /// The panel follows the game a few times a second, and at once after changes.
    look_again: f64,
}

/// Whether F6 is free; with Control it always is.
fn free(w: &World) -> bool {
    !w.settings.input.values().flatten().any(|b| b == "key:F6")
}

/// Lend the session to its editor.
fn with<R>(s: &mut Session, f: impl FnOnce(&mut Editor, &mut Session) -> R) -> Option<R> {
    let mut e = s.editor.take()?;
    let r = f(&mut e, s);
    s.editor = Some(e);
    Some(r)
}

/// Give every window event here before the playtest and the game, in design pixels. True: it was used.
pub fn event(s: &mut Session, e: &InputEvent) -> bool {
    if let InputEvent::Key { key, pressed } = e {
        if key == "F6" {
            let control = s.game.world.input.raw("key:ControlLeft").1 || s.editor.as_ref().is_some_and(|e| e.control());
            if !(free(&s.game.world) || control) {
                return false;
            }
            if *pressed {
                toggle(s);
            }
            return true;
        }
    }
    with(s, |x, s| x.event(s, e)).unwrap_or(false)
}

pub fn is_open(s: &Session) -> bool {
    s.editor.as_ref().is_some_and(|e| e.open)
}

/// Whether the game will stand still once the open editor closes. None when it is not open.
pub(crate) fn held_after(s: &mut Session) -> Option<&mut bool> {
    s.editor.as_mut().filter(|e| e.open).map(|e| &mut e.held_before)
}

pub fn toggle(s: &mut Session) {
    if s.editor.is_none() {
        match Editor::new(s) {
            Ok(e) => s.editor = Some(Box::new(e)),
            Err(e) => return s.game.world.log(mote_core::world::Level::Warning, "edit", NodeId::NONE, e),
        }
    }
    with(s, |x, s| if x.open { x.close(s) } else { x.start(s) });
}

/// Metres above the ground where rising ends.
const HIGHEST: f32 = 600.0;

/// Once per frame, after the ticks and before drawing. `dt` is real time in seconds.
pub fn update(s: &mut Session, dt: f64) {
    with(s, |x, s| x.update(s, dt));
}

/// Look from where the editor looks.
pub fn view(s: &Session, v: &mut View) {
    if let Some(eye) = s.editor.as_ref().filter(|e| e.open).and_then(|e| e.eye.as_ref()) {
        eye.show(v);
    }
    // The game's interface would lie under the panels, and in the way of the mouse.
    v.hide_ui |= is_open(s);
}

impl Editor {
    fn new(s: &Session) -> Result<Editor, String> {
        let text = s.game.text.clone();
        s.game.root().ok_or("A packed game cannot be edited.")?;
        Ok(Editor {
            panel: Overlay::new(text.clone(), PANEL)?,
            lines: Overlay::new(text.clone(), LINES)?,
            text,
            open: false,
            held_before: false,
            eye: None,
            pace: 20.0,
            keys: BTreeSet::new(),
            mouse: Vec2::ZERO,
            drag: None,
            picked: None,
            placing: None,
            town: None,
            strew: false,
            dice: 1,
            history: History::default(),
            shelf: Shelf::default(),
            tree: false,
            find: String::new(),
            every: false,
            rows: vec![],
            typed: None,
            focus: String::new(),
            outline: vec![],
            asked: vec![],
            told: String::new(),
            bad: false,
            told_until: 0.0,
            t: 0.0,
            look_again: 0.0,
        })
    }

    fn start(&mut self, s: &mut Session) {
        self.open = true;
        self.held_before = s.held;
        s.held = true;
        self.keys.clear();
        self.shelf = shelf::read(s, matches!(Eye::of(&s.game.world), Eye::Flat { .. }));
        if !self.shelf.problem.is_empty() {
            self.bad(self.shelf.problem.clone());
        }
        self.fresh();
        // The panels are there for a click that comes before the next picture.
        let data = self.page(s);
        self.panel.show(data);
    }

    fn close(&mut self, s: &mut Session) {
        self.leave(s);
        self.town = None;
        self.commit_typed(s);
        self.open = false;
        self.eye = None;
        self.drag = None;
        s.held = self.held_before;
    }

    fn fresh(&mut self) {
        self.look_again = 0.0;
    }
    fn tell(&mut self, text: impl Into<String>) {
        (self.told, self.bad, self.told_until) = (text.into(), false, self.t + 4.0);
    }
    fn bad(&mut self, text: impl Into<String>) {
        (self.told, self.bad, self.told_until) = (text.into(), true, self.t + 9.0);
    }
    fn check(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.bad(e);
        }
        self.fresh();
    }

    fn control(&self) -> bool {
        ["ControlLeft", "ControlRight", "MetaLeft", "MetaRight"].iter().any(|k| self.keys.contains(*k))
    }
    fn shift(&self) -> bool {
        self.keys.contains("ShiftLeft") || self.keys.contains("ShiftRight")
    }
    /// The same numbers every time, without touching the game's own.
    fn chance(&mut self) -> f32 {
        self.dice = self.dice.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.dice >> 40) as f32 / (1u64 << 24) as f32
    }

    // ------------------------------------------------------------ for the host

    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn wants_text(&self) -> bool {
        self.open && self.typing()
    }
    fn typing(&self) -> bool {
        let f = self.panel.focused();
        f == "find" || f.starts_with("p-")
    }
    pub fn take_copied(&mut self) -> Option<String> {
        self.panel.copied().filter(|_| self.open)
    }
    pub fn cursor(&mut self) -> &'static str {
        match self.drag {
            Some(Drag::Look | Drag::Slide) => "grabbing",
            Some(Drag::Move { .. } | Drag::Flat { .. } | Drag::Axis { .. }) => "move",
            _ if (self.placing.is_some() || self.town.is_some()) && !self.panel.covers(self.mouse.x, self.mouse.y) => "copy",
            _ => self.panel.cursor(),
        }
    }

    /// Press a button of the page by its id, such as `undo` or `thing-0`.
    pub fn press_button(&mut self, id: &str) {
        self.asked.push(id.into());
    }

    /// Look from somewhere, for tests: a place, and radians to the side and up.
    pub fn look_from(&mut self, at: Vec3, yaw: f32, pitch: f32) {
        self.eye = Some(Eye::Deep { at, yaw, pitch, fov: 50.0, orthogonal: false });
    }

    /// For the last argument of `Game::draw`.
    pub fn overlay(&mut self, r: &Renderer) -> Vec<DrawList> {
        if !self.open {
            return vec![];
        }
        for o in [&mut self.lines, &mut self.panel] {
            if o.fit(r) {
                o.update(0.0, true);
            }
        }
        let mut out = self.lines.draw();
        out.extend(self.panel.draw());
        out
    }

    // ------------------------------------------------------------ input

    fn event(&mut self, s: &mut Session, e: &InputEvent) -> bool {
        if !self.open || s.playtest.as_ref().is_some_and(|p| p.wants_pointer()) {
            return false;
        }
        match e {
            InputEvent::Key { key, pressed } => {
                if matches!(key.as_str(), "F1" | "F2" | "F3" | "F4" | "F5" | "Backquote") {
                    return false;
                }
                if *pressed { self.keys.insert(key.clone()) } else { self.keys.remove(key) };
                if self.typing() {
                    if *pressed && key == "Escape" {
                        self.typed = None;
                        self.panel.focus("");
                    } else {
                        self.panel.event(e);
                    }
                } else if *pressed {
                    self.key(s, key);
                }
            }
            InputEvent::MouseMove { x, y, dx, dy } => {
                self.mouse = Vec2::new(*x, *y);
                if self.drag.is_none() {
                    self.panel.event(e);
                }
                self.moved(s, *dx, *dy);
            }
            InputEvent::MouseButton { button, pressed: true } => {
                // What was clicked before in the same frame still counts.
                for a in self.panel.update(0.0, true) {
                    self.act(s, a);
                }
                if self.panel.covers(self.mouse.x, self.mouse.y) {
                    self.panel.event(e);
                } else {
                    self.panel.focus("");
                    self.commit_typed(s);
                    self.press(s, button);
                }
            }
            InputEvent::MouseButton { pressed: false, .. } => {
                self.panel.event(e);
                self.release(s);
            }
            InputEvent::Wheel { dy, .. } => {
                if self.panel.covers(self.mouse.x, self.mouse.y) {
                    self.panel.event(e);
                } else {
                    self.zoom(s, *dy);
                }
            }
            InputEvent::ReleaseAll => {
                self.keys.clear();
                self.release(s);
                self.panel.event(e);
                return false;
            }
            InputEvent::Text { .. } | InputEvent::Touch { .. } => self.panel.event(e),
            _ => return false,
        }
        true
    }

    fn key(&mut self, s: &mut Session, key: &str) {
        let step = if self.shift() { 45.0 } else { 15.0 };
        if self.control() {
            match key {
                "Z" if !self.shift() => self.go(s, true),
                "Z" | "Y" => self.go(s, false),
                "D" => {
                    let r = self.copy(s);
                    self.check(r);
                }
                _ => {}
            }
            return;
        }
        if self.town_key(s, key) {
            return;
        }
        match key {
            "Escape" => {
                if self.placing.is_some() {
                    self.leave(s);
                } else {
                    self.picked = None;
                }
                self.fresh();
            }
            "Space" => self.run(s),
            "R" => self.turn(s, step),
            "T" => self.turn(s, -step),
            "BracketLeft" | "Minus" => self.resize(s, 1.0 / 1.1),
            "BracketRight" | "Equal" => self.resize(s, 1.1),
            "PageUp" => self.lift(s, if self.shift() { 1.0 } else { 0.1 }),
            "PageDown" => self.lift(s, if self.shift() { -1.0 } else { -0.1 }),
            "G" => self.drop(s),
            "F" => self.look_at(s),
            "Delete" | "Backspace" | "X" => {
                let r = self.remove(s);
                self.check(r);
            }
            _ => {}
        }
    }

    fn run(&mut self, s: &mut Session) {
        s.held = !s.held;
        self.fresh();
    }

    fn eye(&mut self, s: &Session) -> &mut Eye {
        self.eye.get_or_insert_with(|| Eye::of(&s.game.world))
    }

    fn zoom(&mut self, s: &mut Session, steps: f32) {
        if self.placing.is_some() && self.shift() {
            return self.turn(s, steps * 15.0);
        }
        let ray = space::sight(s, self.mouse.x, self.mouse.y);
        let far = space::reach(s, ray);
        let along = ray.map_or(Vec3::NEG_Z, |r| r.1);
        if steps < 0.0 && along.y < 0.0 && matches!(self.eye(s), Eye::Deep { orthogonal: false, .. }) && space::above_ground(s, ray) > HIGHEST {
            return;
        }
        let mouse = self.mouse - s.game.world.screen_size() / 2.0;
        self.eye(s).zoom(steps, along, far, mouse);
    }

    fn press(&mut self, s: &mut Session, button: &str) {
        self.drag = match button {
            "right" => Some(if matches!(Eye::of(&s.game.world), Eye::Flat { .. }) { Drag::Slide } else { Drag::Look }),
            "middle" => Some(Drag::Slide),
            _ if self.placing.is_some() => {
                let r = self.put(s);
                let last = self.placing.as_ref().and_then(|p| p.at);
                self.check(r);
                last.filter(|_| self.strew).map(|last| Drag::Strew { last })
            }
            _ if self.town.is_some() => self.town_press(s),
            _ => self.handle(s).or_else(|| Some(Drag::Press { at: self.mouse })),
        };
        let middle = s.game.world.screen_size() / 2.0;
        let ray = space::sight(s, middle.x, middle.y);
        self.pace = space::reach(s, ray);
    }

    fn moved(&mut self, s: &mut Session, dx: f32, dy: f32) {
        let Some(drag) = self.drag.take() else {
            if self.placing.is_some() {
                self.follow(s);
            }
            if self.town.is_some() {
                self.town_moved(s, None);
            }
            return;
        };
        let mut next = None;
        match &drag {
            Drag::Look => self.eye(s).look(dx, dy),
            Drag::Slide => {
                let pace = self.pace;
                let k = match self.eye(s) {
                    Eye::Flat { .. } => 1.0,
                    Eye::Deep { fov, .. } => 2.0 * pace * (fov.to_radians() / 2.0).tan() / s.game.world.screen_size().y,
                };
                self.eye(s).fly(Vec3::new(-dx * k, 0.0, dy * k));
            }
            Drag::Press { at } => {
                if at.distance(self.mouse) > 4.0 {
                    next = self.grab(s, *at);
                    if next.is_none() {
                        return;
                    }
                }
            }
            Drag::Move { off, level } => {
                let skip = self.picked.as_ref().map_or(NodeId::NONE, |p| p.node);
                if let Some(p) = space::sight(s, self.mouse.x, self.mouse.y).and_then(|r| space::surface(s, r, skip, *level)) {
                    self.carry(s, p + *off);
                }
            }
            Drag::Flat { off } => {
                let p = self.flat(s, self.mouse) + *off;
                self.carry(s, p.extend(0.0));
            }
            Drag::Axis { axis, from, at } => {
                if let Some(now) = self.along(s, *from, *axis) {
                    self.carry(s, *from + *axis * (now - at));
                }
            }
            Drag::Turn { mouse, turn } => {
                if let Some(now) = self.angle(s) {
                    let mut to = turn + (now - mouse).to_degrees();
                    if !self.shift() {
                        to = (to / 5.0).round() * 5.0;
                    }
                    self.point(s, to);
                }
            }
            Drag::Paint { size, .. } => self.town_moved(s, Some(*size)),
            Drag::Strew { last } => {
                self.follow(s);
                let gap = self.placing.as_ref().map_or(1.0, |p| self.gap(s, p));
                if let Some(at) = self.placing.as_ref().and_then(|p| p.at).filter(|p| p.distance(*last) > gap) {
                    self.history.open = true;
                    let r = self.put(s);
                    self.check(r);
                    next = Some(Drag::Strew { last: at });
                }
            }
        }
        self.drag = next.or(Some(drag));
    }

    fn release(&mut self, s: &mut Session) {
        match self.drag.take() {
            Some(Drag::Press { at }) => self.pick(s, at),
            Some(Drag::Paint { first, .. }) => self.town_release(s, first),
            Some(Drag::Move { .. } | Drag::Flat { .. } | Drag::Axis { .. }) => {
                let r = self.keep(s, "Move", &["position"]);
                self.check(r);
            }
            Some(Drag::Turn { .. }) => {
                let r = self.keep(s, "Turn", &["rotation"]);
                self.check(r);
            }
            _ => {}
        }
        self.history.open = false;
    }

    // ------------------------------------------------------------ selecting

    fn is_flat(&self, w: &World, id: NodeId) -> bool {
        w.get_node(id).is_some_and(|n| n.is(nodes::Node2D::ID))
    }

    /// Mouse to the 2D world.
    fn flat(&self, s: &Session, at: Vec2) -> Vec2 {
        let of = self.picked.as_ref().map_or(NodeId::NONE, |p| p.node);
        space::view2(&s.game.world, of, self.eye).inverse().transform_point2(at)
    }

    /// From what is written in the open scene down to what was clicked.
    fn chain(&self, w: &World, seen: NodeId) -> Vec<NodeId> {
        let mut up = vec![];
        let mut n = seen;
        while let Some(x) = w.get_node(n).filter(|x| x.id != w.root && x.id != w.scene_root()) {
            up.push(x.id);
            n = x.parent;
        }
        // The outermost node that has a place of its own would be the whole island; the nearest one that the open scene
        // names is what a person means. Without one, whatever file names it.
        let named = |scene: Option<&str>| up.iter().position(|n| w.node(*n).origins.last().is_some_and(|o| scene.is_none_or(|s| &*o.scene == s)));
        let mut from = named(Some(&w.current_scene)).or_else(|| named(None)).unwrap_or(0);
        // What a script builds below a plain node is meant by itself: that node may hold half the world.
        if w.node(seen).origins.is_empty() && !w.node(up[from]).script_attached && !up[from..].iter().any(|n| w.node(*n).origins.len() > 1) {
            from = 0;
        }
        up[..=from.min(up.len().saturating_sub(1))].iter().rev().copied().collect()
    }

    fn pick(&mut self, s: &mut Session, at: Vec2) {
        self.fresh();
        let hit = match s.renderer.as_mut().map(|r| r.pick_point(at.x, at.y)) {
            Some(Ok(h)) => h,
            Some(Err(e)) => return self.bad(e),
            None => None,
        };
        let w = &s.game.world;
        let Some((seen, place)) = hit.filter(|(n, _)| w.alive(*n) && *n != w.root) else {
            self.picked = None;
            return;
        };
        if w.node(seen).is(nodes::UILayer::ID) {
            self.picked = None;
            return self.tell("That is the interface. It is written in HTML and CSS; ask Claude (F1) to change it.");
        }
        // A single copy is the same as its node.
        let many = w.node(seen).is(MultiMeshInstance3D::ID) && (w.node(seen).origins.is_empty() || w.node(seen).v(MultiMeshInstance3D::instances).as_list().len() > 1);
        let copy = place.filter(|_| many).and_then(|p| space::instance_at(w, seen, p));
        if let Some(o) = place.and_then(|p| self.offered(s, seen, copy, p)) {
            let extent = copy.and_then(|_| space::piece(&s.game.world, seen));
            self.picked = Some(Picked { node: seen, path: o.name.clone(), copy, offer: Some(o), seen, extent });
            return;
        }
        let w = &s.game.world;
        if w.node(seen).is(nodes::LandMesh3D::ID) || w.node(seen).is(nodes::CrowdInstance3D::ID) {
            self.picked = None;
            return self.tell(if w.node(seen).is(nodes::LandMesh3D::ID) { "That is part of the land and cannot be moved by itself." } else { "That one moves by itself." });
        }
        let chain = self.chain(w, seen);
        // Another click on the same place goes one step further in.
        let again = self.picked.as_ref().filter(|p| p.seen == seen && p.offer.is_none()).and_then(|p| chain.iter().position(|n| *n == p.node));
        let node = again.map_or(chain[0], |i| chain[(i + 1) % chain.len()]);
        self.select(w, node, if node == seen { copy } else { None }, seen);
    }

    fn select(&mut self, w: &World, node: NodeId, copy: Option<usize>, seen: NodeId) {
        let extent = if copy.is_some() { space::piece(w, node) } else { space::extent(w, node) };
        self.picked = Some(Picked { node, path: w.path_of(node), copy, offer: None, seen, extent });
        self.every = false;
        self.fresh();
    }

    fn select_path(&mut self, s: &Session, path: &str) {
        match resolve(&s.game.world, path) {
            Ok(n) if !path.is_empty() => self.select(&s.game.world, n, None, n),
            _ => self.picked = None,
        }
        self.fresh();
    }

    /// Ask the scripts above a generated thing whether it can become one of the scene.
    fn offered(&mut self, s: &mut Session, seen: NodeId, copy: Option<usize>, at: Vec3) -> Option<Offer> {
        const ASK: &str = "EditTake";
        let w = &s.game.world;
        if w.node(seen).origins.last().is_some_and(|_| copy.is_none() && !w.node(seen).is(nodes::LandMesh3D::ID)) {
            return None;
        }
        let host = w.host()?;
        let mut n = seen;
        let asked = loop {
            let x = w.get_node(n)?;
            if x.script_attached && host.has_method(w, n, ASK) {
                break n;
            }
            n = x.parent;
        };
        let args = vec![json!({"node": w.path_of(seen)}), json!(copy.map_or(-1, |c| c as i64)), json!(at.to_array())];
        let r = match s.game.edit(Edit::Call { node: w.path_of(asked), method: ASK.into(), args }) {
            Ok(r) => r,
            Err(e) => {
                self.bad(format!("{ASK}: {e}"));
                return None;
            }
        };
        let what = r["what"].as_str()?.to_string();
        let text = |k: &str| r[k].as_str().unwrap_or_default().to_string();
        let also = r["also"].as_array().into_iter().flatten().map(|a| (a["node"].as_str().unwrap_or_default().into(), a["prop"].as_str().unwrap_or_default().into(), a["value"].clone())).collect();
        Some(Offer { into: if text("into").is_empty() { self.shelf.into.clone() } else { text("into") }, name: text("name"), what, props: r["props"].as_object().cloned().unwrap_or_default(), also })
    }

    /// Where the selected thing is and how it is turned.
    fn place(&self, w: &World) -> Option<Mat4> {
        let p = self.picked.as_ref()?;
        if let Some(o) = &p.offer {
            let v = |k: &str, d: Vec3| o.props.get(k).and_then(|j| Value::from_json(j).coerce(mote_core::Ty::Vec3).ok()).map_or(d, |v| v.as_vec3());
            return Some(mote_core::value::trs(v("position", Vec3::ZERO), mote_core::value::euler_to_quat(v("rotation_degrees", Vec3::ZERO) * (std::f32::consts::PI / 180.0)), v("scale", Vec3::ONE)));
        }
        let n = w.get_node(p.node)?;
        if n.is(nodes::Node2D::ID) {
            return Some(Mat4::from_translation(w.xform2(p.node).translation.extend(0.0)));
        }
        if !n.is(nodes::Node3D::ID) {
            return None;
        }
        let x = w.xform3(p.node);
        Some(match p.copy {
            Some(i) => x * mote_model::instance_transform(n.v(MultiMeshInstance3D::instances).as_list().get(i)?),
            None => x,
        })
    }

    // ------------------------------------------------------------ changing

    /// The first change of something generated makes it a node of the scene.
    fn take(&mut self, s: &mut Session) -> Result<(), String> {
        let Some(o) = self.picked.as_ref().and_then(|p| p.offer.clone()) else { return Ok(()) };
        self.history.open = false;
        let path = self.add(s, &format!("Take {}", o.name), &o.into, &o.what, &o.name, o.props.clone())?;
        self.history.open = true;
        for (node, prop, value) in &o.also {
            let id = resolve(&s.game.world, node)?;
            let at = s.game.world.node(id).origins.first().cloned().ok_or_else(|| format!("{node} is in no scene file"))?;
            self.history.change(s, "Take", &at.scene, |d| d.set_prop(&at.path, prop, Some(value)))?;
        }
        self.select_path(s, &path);
        Ok(())
    }

    /// Write a new node into the file of `into`. `props` are for the world, not for the parent. Its path.
    fn add(&mut self, s: &mut Session, label: &str, into: &str, what: &str, name: &str, mut props: serde_json::Map<String, Json>) -> Result<String, String> {
        let w = &s.game.world;
        let parent = resolve(w, into)?;
        let n = w.node(parent);
        // The root of an instanced scene takes new things in its own file.
        let at = n.origins.first().cloned().ok_or_else(|| format!("{} is in no scene file, so nothing can be added to it.", show::name(w, parent)))?;
        if let Some(p) = props.get("position").cloned() {
            let p = Value::from_json(&p);
            let new = if n.is(nodes::Node3D::ID) { Value::from(w.xform3(parent).inverse().transform_point3(p.coerce(mote_core::Ty::Vec3)?.as_vec3())) } else if n.is(nodes::Node2D::ID) { w.xform2(parent).inverse().transform_point2(p.coerce(mote_core::Ty::Vec2)?.as_vec2()).into() } else { p };
            props.insert("position".into(), tidy(new.to_json()));
        }
        let doc = w.load_scene(&at.scene)?;
        let base: String = name.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).map(|p| p[..p.char_indices().nth(1).map_or(p.len(), |c| c.0)].to_uppercase() + p.char_indices().nth(1).map_or("", |c| &p[c.0..])).collect();
        let base = if base.is_empty() || base.starts_with(|c: char| c.is_ascii_digit()) { format!("Thing{base}") } else { base };
        let below = |n: &str| if &*at.path == "." { n.to_string() } else { format!("{}/{n}", at.path) };
        let taken = |n: &str| doc.find(&below(n)).is_some() || w.find(parent, n).is_some();
        let name = (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}{i}") }).find(|n| !taken(n)).expect("endless");
        let path = format!("{}/{name}", w.path_of(parent));
        let list: Vec<(String, Json)> = props.into_iter().map(|(k, v)| (k, tidy(v))).collect();
        self.history.change(s, label, &at.scene, |d| d.add_node(&at.path, what, &name, &list))?;
        self.history.select(String::new(), path.clone());
        Ok(path)
    }

    /// Set a value of the selected node in the running game only.
    fn set(&mut self, s: &mut Session, prop: &str, value: Json) -> Result<(), String> {
        let Some(p) = &self.picked else { return Ok(()) };
        let path = p.path.clone();
        s.game.edit(Edit::Set { node: path, prop: prop.into(), value }).map(drop)
    }

    /// Put the selected thing somewhere, live. `keep` writes it when the button is let go.
    fn carry(&mut self, s: &mut Session, to: Vec3) {
        let Some(p) = &self.picked else { return };
        let r = match p.copy {
            Some(i) => {
                let local = s.game.world.xform3(p.node).inverse().transform_point3(to);
                self.set_copy(s, i, |c| (c[0], c[1], c[2]) = (local.x, local.y, local.z))
            }
            None if self.is_flat(&s.game.world, p.node) => self.set(s, "global_position", json!([to.x, to.y])),
            None => self.set(s, "global_position", json!(to.to_array())),
        };
        self.check(r);
    }

    fn set_copy(&mut self, s: &mut Session, i: usize, f: impl FnOnce(&mut [f32; 5])) -> Result<(), String> {
        let Some(p) = &self.picked else { return Ok(()) };
        let mut list: Vec<Json> = s.game.world.node(p.node).v(MultiMeshInstance3D::instances).as_list().iter().map(Value::to_json).collect();
        let slot = list.get_mut(i).ok_or("that copy is gone")?;
        let get = |i: usize, d: f64| slot.get(i).and_then(Json::as_f64).unwrap_or(d) as f32;
        let mut c = [get(0, 0.0), get(1, 0.0), get(2, 0.0), get(3, 0.0), get(4, 1.0)];
        f(&mut c);
        // How it leans stays.
        let lean = slot.as_array().into_iter().flatten().skip(5).cloned();
        *slot = c.into_iter().map(|v| json!(v)).chain(lean).collect();
        self.set(s, "instances", list.into())
    }

    /// Write live values of the selected node into its file.
    fn keep(&mut self, s: &mut Session, what: &str, props: &[&str]) -> Result<(), String> {
        let Some(p) = &self.picked else { return Ok(()) };
        let (id, path) = (p.node, p.path.clone());
        let w = &s.game.world;
        let props: Vec<&str> = if p.copy.is_some() { vec!["instances"] } else { props.to_vec() };
        let Some(o) = origin(s, id) else {
            for prop in props {
                let v = w.get(id, prop).unwrap_or_default().to_json();
                self.history.live(what, path.clone(), prop, self.before(prop), v);
            }
            self.tell("Made by a script, so this lasts only until it is made again.");
            return Ok(());
        };
        let flat = self.is_flat(w, id);
        let list: Vec<(String, Json)> = props.into_iter().map(|p| {
            let (k, v) = as_written(w, id, p, None);
            // A 2D angle is one number, in radians for `rotation`.
            if flat && k == "rotation_degrees" { (k, tidy(json!(w.get(id, "rotation").unwrap_or_default().as_f64().to_degrees()))) } else { (k, tidy(v)) }
        }).collect();
        let label = format!("{what} {}", w.node(id).name);
        let old = path.clone();
        self.history.change(s, &label, &o.scene, |d| {
            for (k, v) in &list {
                let same: &[&str] = match k.as_str() {
                    "position" => &["global_position"],
                    "rotation_degrees" => &["rotation", "quaternion", "global_rotation"],
                    _ => &[],
                };
                same.iter().try_for_each(|k| d.set_prop(&o.path, k, None))?;
                d.set_prop(&o.path, k, Some(v))?;
            }
            Ok(())
        })?;
        self.history.select(old, path);
        self.tell(format!("{label}: saved in {}", o.scene));
        self.measure(&s.game.world);
        Ok(())
    }
    /// The value before a gesture, for nodes without a file: what the panel showed.
    fn before(&self, prop: &str) -> Json {
        self.rows.iter().find(|r| r.prop == prop).map(|r| r.value.clone()).unwrap_or_default()
    }

    fn measure(&mut self, w: &World) {
        if let Some(p) = &mut self.picked {
            p.extent = if p.copy.is_some() { space::piece(w, p.node) } else { space::extent(w, p.node) };
        }
    }

    /// Turn, size and height by keys, for what is selected or about to be placed.
    fn turn(&mut self, s: &mut Session, by: f32) {
        if let Some(p) = &mut self.placing {
            p.turn = (p.turn + by).rem_euclid(360.0);
            return self.follow(s);
        }
        let r = self.take(s);
        if let Some(now) = self.heading(&s.game.world).filter(|_| r.is_ok()) {
            self.point(s, now + by);
        }
        let r = r.and_then(|_| self.keep(s, "Turn", &["rotation"]));
        self.history.open = false;
        self.check(r);
    }
    /// Degrees around the upright axis.
    fn heading(&self, w: &World) -> Option<f32> {
        let p = self.picked.as_ref()?;
        if let Some(i) = p.copy {
            return Some(w.node(p.node).v(MultiMeshInstance3D::instances).as_list().get(i)?.as_list().get(3).map_or(0.0, Value::as_f32));
        }
        if self.is_flat(w, p.node) {
            return Some(w.get(p.node, "rotation")?.as_f32().to_degrees());
        }
        Some(w.get(p.node, "rotation_degrees")?.as_vec3().y)
    }
    fn point(&mut self, s: &mut Session, degrees: f32) {
        let Some(p) = &self.picked else { return };
        let r = if let Some(i) = p.copy {
            self.set_copy(s, i, |c| c[3] = degrees)
        } else if self.is_flat(&s.game.world, p.node) {
            self.set(s, "rotation", json!(degrees.to_radians()))
        } else {
            let mut v = s.game.world.get(p.node, "rotation_degrees").unwrap_or_default().as_vec3();
            v.y = degrees;
            self.set(s, "rotation_degrees", json!(v.to_array()))
        };
        self.check(r);
    }

    fn resize(&mut self, s: &mut Session, k: f32) {
        if let Some(p) = &mut self.placing {
            p.size = (p.size * k).clamp(0.05, 50.0);
            return self.follow(s);
        }
        let r = self.take(s).and_then(|_| {
            let Some(p) = &self.picked else { return Ok(()) };
            if let Some(i) = p.copy {
                self.set_copy(s, i, |c| c[4] *= k)?;
            } else {
                let v = s.game.world.get(p.node, "scale").ok_or("That has no size.")?;
                let v = match v {
                    Value::Vec2(v) => json!((v * k).to_array()),
                    v => json!((v.as_vec3() * k).to_array()),
                };
                self.set(s, "scale", v)?;
            }
            self.keep(s, "Size of", &["scale"])
        });
        self.history.open = false;
        self.check(r);
    }

    fn lift(&mut self, s: &mut Session, by: f32) {
        let r = self.take(s);
        if let Some(x) = self.place(&s.game.world).filter(|_| r.is_ok()) {
            let up = if self.picked.as_ref().is_some_and(|p| self.is_flat(&s.game.world, p.node)) { Vec3::new(0.0, -10.0 * by, 0.0) } else { Vec3::Y * by };
            self.carry(s, x.w_axis.truncate() + up);
        }
        let r = r.and_then(|_| self.keep(s, "Move", &["position"]));
        self.history.open = false;
        self.check(r);
    }

    /// Stand on the ground.
    fn drop(&mut self, s: &mut Session) {
        let r = self.take(s);
        let Some(x) = self.place(&s.game.world).filter(|_| r.is_ok()) else { return self.check(r) };
        let at = x.w_axis.truncate();
        let node = self.picked.as_ref().map_or(NodeId::NONE, |p| p.node);
        // What it stands on is its lowest point, not always its origin.
        let foot = self.picked.as_ref().and_then(|p| p.extent).map_or(0.0, |(lo, _)| lo.y.min(0.0) * x.y_axis.truncate().length());
        let y = space::ground(s, at, node).unwrap_or(0.0);
        self.carry(s, at.with_y(y - foot));
        let r = self.keep(s, "Move", &["position"]);
        self.history.open = false;
        self.check(r);
    }

    fn copy(&mut self, s: &mut Session) -> Result<(), String> {
        let Some(p) = self.picked.clone() else { return Ok(()) };
        let w = &s.game.world;
        let aside = p.extent.map_or(1.0, |(a, b)| (b.x - a.x).clamp(0.3, 30.0) + 0.3);
        if let Some(mut o) = p.offer {
            let at = self.place(w).unwrap_or_default().w_axis.truncate() + Vec3::X * aside;
            o.props.insert("position".into(), json!(at.to_array()));
            let path = self.add(s, &format!("Copy {}", o.name), &o.into, &o.what, &o.name, o.props.clone())?;
            self.select_path(s, &path);
            return Ok(());
        }
        let o = origin(s, p.node).ok_or("That is made by a script and in no scene file, so it cannot be copied here.")?;
        if let Some(i) = p.copy {
            let mut list: Vec<Json> = w.node(p.node).v(MultiMeshInstance3D::instances).as_list().iter().map(Value::to_json).collect();
            let mut new = list[i].clone();
            new[0] = json!(new[0].as_f64().unwrap_or(0.0) + aside as f64);
            list.push(new);
            let last = list.len() - 1;
            self.set(s, "instances", list.into())?;
            if let Some(p) = &mut self.picked {
                p.copy = Some(last);
            }
            return self.keep(s, "Copy in", &[]);
        }
        if &*o.path == "." {
            return Err("The root of a scene cannot be copied.".into());
        }
        let doc = w.load_scene(&o.scene)?;
        let n = doc.nodes[doc.find(&o.path).ok_or("It is no longer in its file.")?].clone();
        let (up, old) = o.path.rsplit_once('/').unwrap_or((".", &o.path));
        let base = old.trim_end_matches(|c: char| c.is_ascii_digit());
        let of = |n: &str| if up == "." { n.to_string() } else { format!("{up}/{n}") };
        let name = (2..).map(|i| format!("{base}{i}")).find(|n| doc.find(&of(n)).is_none()).expect("endless");
        let block: Vec<String> = doc.lines[n.line..n.end].to_vec();
        let mut at = as_written(w, p.node, "position", None).1;
        if let Some(a) = at.as_array_mut() {
            a[0] = json!(a[0].as_f64().unwrap_or(0.0) + if a.len() == 2 { 24.0 } else { aside as f64 });
        }
        let (scene, new) = (o.scene.clone(), of(&name));
        self.history.change(s, &format!("Copy {old}"), &scene, |d| {
            let at_line = d.nodes[d.find(&o.path).ok_or("gone")?].end;
            let mut copy = block;
            copy[0] = format!("{}[{}] {name}", "  ".repeat(n.depth), n.kind);
            let mut lines = d.lines.clone();
            lines.splice(at_line..at_line, copy);
            *d = mote_core::scene::SceneDoc::parse(&lines.join("\n")).map_err(|e| e.to_string())?;
            if at.is_null() { Ok(()) } else { d.set_prop(&new, "position", Some(&tidy(at))) }
        })?;
        let parent = p.path.rsplit_once('/').map_or("", |x| x.0);
        let path = format!("{parent}/{name}");
        self.history.select(p.path.clone(), path.clone());
        self.select_path(s, &path);
        self.tell(format!("Copied {old}"));
        Ok(())
    }

    fn remove(&mut self, s: &mut Session) -> Result<(), String> {
        if self.placing.is_some() {
            self.leave(s);
            return Ok(());
        }
        let Some(p) = self.picked.clone() else { return Ok(()) };
        if let Some(o) = p.offer {
            // The game leaves it out; nothing takes its place.
            self.history.open = false;
            for (node, prop, value) in &o.also {
                let id = resolve(&s.game.world, node)?;
                let at = s.game.world.node(id).origins.first().cloned().ok_or_else(|| format!("{node} is in no scene file"))?;
                self.history.change(s, &format!("Remove {}", o.name), &at.scene, |d| d.set_prop(&at.path, prop, Some(value)))?;
                self.history.open = true;
            }
            self.history.open = false;
            self.picked = None;
            self.tell(format!("Removed {}", o.name));
            return Ok(());
        }
        let o = origin(s, p.node).ok_or("That is made by a script and in no scene file, so it cannot be removed here.")?;
        if let Some(i) = p.copy {
            let mut list: Vec<Json> = s.game.world.node(p.node).v(MultiMeshInstance3D::instances).as_list().iter().map(Value::to_json).collect();
            list.remove(i);
            self.set(s, "instances", list.into())?;
            self.keep(s, "Remove from", &[])?;
            self.picked = None;
            return Ok(());
        }
        if &*o.path == "." {
            return Err("The root of a scene cannot be removed.".into());
        }
        let name = s.game.world.node(p.node).name.to_string();
        self.history.change(s, &format!("Remove {name}"), &o.scene, |d| d.remove_node(&o.path))?;
        self.history.select(p.path, String::new());
        self.picked = None;
        self.tell(format!("Removed {name}"));
        Ok(())
    }

    fn go(&mut self, s: &mut Session, back: bool) {
        self.leave(s);
        match self.history.go(s, back) {
            Ok((what, path)) => {
                self.select_path(s, &path);
                self.tell(format!("{} {what}", if back { "Undone:" } else { "Again:" }));
            }
            Err(e) => self.bad(e),
        }
        self.fresh();
    }

    fn look_at(&mut self, s: &Session) {
        let Some(x) = self.place(&s.game.world) else { return };
        let (lo, hi) = self.picked.as_ref().and_then(|p| p.extent).unwrap_or((Vec3::splat(-0.5), Vec3::splat(0.5)));
        let flat = self.picked.as_ref().is_some_and(|p| self.is_flat(&s.game.world, p.node));
        let radius = if flat { 100.0 } else { (hi - lo).length() / 2.0 * x.x_axis.truncate().length() };
        let screen = s.game.world.screen_size();
        self.eye(s).frame(x.transform_point3(if flat { Vec3::ZERO } else { (lo + hi) / 2.0 }), radius, screen);
    }

    // ------------------------------------------------------------ dragging

    /// The mouse moves with the button down on something: take hold of it if it is what is selected.
    fn grab(&mut self, s: &mut Session, at: Vec2) -> Option<Drag> {
        let seen = s.renderer.as_mut()?.pick_point(at.x, at.y).ok().flatten();
        let mine = |x: &Editor, s: &Session| x.picked.as_ref().is_some_and(|p| seen.is_some_and(|(n, place)| {
            let w = &s.game.world;
            w.alive(p.node) && w.subtree(p.node).contains(&n) && match (p.copy, place) {
                (Some(i), Some(at)) => space::instance_at(w, n, at) == Some(i),
                _ => true,
            }
        }));
        if !mine(self, s) {
            self.picked = None;
            self.pick(s, at);
            // Ground is selected by a click, not dragged away by accident.
            if self.picked.as_ref().and_then(|p| p.extent).is_some_and(|(lo, hi)| (hi - lo).max_element() > 50.0) {
                return None;
            }
        }
        self.picked.as_ref()?;
        let r = self.take(s);
        if r.is_err() {
            self.check(r);
            return None;
        }
        let x = self.place(&s.game.world)?.w_axis.truncate();
        let p = self.picked.as_ref()?;
        if self.is_flat(&s.game.world, p.node) {
            return Some(Drag::Flat { off: x.truncate() - self.flat(s, at) });
        }
        let node = p.node;
        let from = space::sight(s, at.x, at.y).and_then(|r| space::surface(s, r, node, x.y))?;
        Some(Drag::Move { off: x - from, level: x.y })
    }

    /// Ends of the arrows, in design pixels: middle, x, y, z.
    fn arrows(&self, s: &Session) -> Option<([Vec2; 4], f32)> {
        let r = s.renderer.as_ref()?;
        if self.picked.as_ref().is_some_and(|p| self.is_flat(&s.game.world, p.node)) {
            return None;
        }
        let at = self.place(&s.game.world)?.w_axis.truncate();
        let (eye, _) = r.ray(0.0, 0.0)?;
        let long = eye.distance(at) * 0.11;
        let p = |v: Vec3| r.project(at + v * long);
        Some(([p(Vec3::ZERO)?, p(Vec3::X)?, p(Vec3::Y)?, p(Vec3::Z)?], long))
    }

    fn handle(&mut self, s: &mut Session) -> Option<Drag> {
        let (a, long) = self.arrows(s)?;
        // On the thing itself a drag moves it along the ground; there only the ends of the arrows count.
        let on = s.renderer.as_mut().and_then(|r| r.pick_point(self.mouse.x, self.mouse.y).ok().flatten()).is_some_and(|(n, _)| self.picked.as_ref().is_some_and(|p| s.game.world.subtree(p.node).contains(&n)));
        let least = if on { 0.8 } else { 0.25 };
        let near = |p: Vec2, q: Vec2| {
            let t = ((self.mouse - p).dot(q - p) / (q - p).length_squared().max(1.0)).clamp(least, 1.0);
            self.mouse.distance(p + (q - p) * t)
        };
        let ring = self.ring(s, long).windows(2).map(|w| near(w[0], w[1])).fold(f32::MAX, f32::min);
        let mut all = [(near(a[0], a[1]), Handle::X), (near(a[0], a[2]), Handle::Y), (near(a[0], a[3]), Handle::Z), (ring + 2.0, Handle::Turn)];
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (d, h) = all[0];
        if d > 9.0 {
            return None;
        }
        let r = self.take(s);
        if r.is_err() {
            self.check(r);
            return None;
        }
        let from = self.place(&s.game.world)?.w_axis.truncate();
        let axis = match h {
            Handle::X => Vec3::X,
            Handle::Y => Vec3::Y,
            Handle::Z => Vec3::Z,
            Handle::Turn => return Some(Drag::Turn { mouse: self.angle(s)?, turn: self.heading(&s.game.world)? }),
        };
        Some(Drag::Axis { axis, from, at: self.along(s, from, axis)? })
    }

    /// The circle to turn by, as points on the screen.
    fn ring(&self, s: &Session, long: f32) -> Vec<Vec2> {
        let (Some(r), Some(x)) = (&s.renderer, self.place(&s.game.world)) else { return vec![] };
        let at = x.w_axis.truncate();
        (0..=40).filter_map(|i| {
            let (y, x) = (i as f32 / 40.0 * std::f32::consts::TAU).sin_cos();
            r.project(at + Vec3::new(x, 0.0, y) * long * 0.8)
        }).collect()
    }

    /// Point of an axis that is nearest to the line of sight.
    fn along(&self, s: &Session, from: Vec3, axis: Vec3) -> Option<f32> {
        let (eye, look) = space::sight(s, self.mouse.x, self.mouse.y)?;
        let (b, d) = (axis.dot(look), from - eye);
        let k = 1.0 - b * b;
        (k > 1e-4).then(|| (b * look.dot(d) - axis.dot(d)) / k)
    }
    /// Direction from the thing to the mouse on its level, in radians.
    fn angle(&self, s: &Session) -> Option<f32> {
        let at = self.place(&s.game.world)?.w_axis.truncate();
        let (eye, look) = space::sight(s, self.mouse.x, self.mouse.y)?;
        let t = (at.y - eye.y) / look.y;
        let p = eye + look * t - at;
        (t > 0.0 && t.is_finite()).then(|| (-p.z).atan2(p.x))
    }

    // ------------------------------------------------------------ putting things down

    fn choose(&mut self, s: &mut Session, i: usize) {
        self.leave(s);
        self.picked = None;
        self.town = None;
        if let Some(t) = self.shelf.things.get(i).cloned() {
            if t.what.ends_with(".tiles") {
                self.fresh();
                return self.paint_with(s, &t.what, &t.name);
            }
            self.placing = Some(Placing { thing: t, turn: 0.0, size: 1.0, ghost: None, at: None });
            self.vary();
        }
        self.fresh();
    }

    /// Something strewn looks different each time.
    fn vary(&mut self) {
        if self.strew {
            let (a, b) = (self.chance(), self.chance());
            if let Some(p) = &mut self.placing {
                (p.turn, p.size) = ((a * 360.0).round(), 0.8 + 0.4 * b);
            }
        }
    }

    fn leave(&mut self, s: &mut Session) {
        if let Some(g) = self.placing.take().and_then(|p| p.ghost) {
            let _ = s.game.edit(Edit::Free { node: g });
        }
        self.fresh();
    }

    /// The thing's properties at a place of the world.
    fn props(&self, s: &Session, p: &Placing, at: Vec3) -> serde_json::Map<String, Json> {
        let mut m = p.thing.props.clone();
        let own = |k: &str| m.get(k).map(|v| Value::from_json(v));
        let deep = !matches!(Eye::of(&s.game.world), Eye::Flat { .. });
        if deep {
            let base = own("rotation_degrees").map_or(Vec3::ZERO, |v| v.coerce(mote_core::Ty::Vec3).unwrap_or_default().as_vec3());
            let size = own("scale").map_or(Vec3::ONE, |v| v.coerce(mote_core::Ty::Vec3).map_or(Vec3::ONE, |v| v.as_vec3()));
            let lift = own("position").map_or(Vec3::ZERO, |v| v.coerce(mote_core::Ty::Vec3).unwrap_or_default().as_vec3());
            m.insert("position".into(), tidy(json!((at + lift).to_array())));
            if p.turn != 0.0 {
                m.insert("rotation_degrees".into(), tidy(json!((base + Vec3::Y * p.turn).to_array())));
            }
            if p.size != 1.0 {
                m.insert("scale".into(), tidy(json!((size * p.size).to_array())));
            }
        } else {
            m.insert("position".into(), tidy(json!([at.x, at.y])));
            if p.turn != 0.0 {
                m.insert("rotation_degrees".into(), json!(p.turn));
            }
            if p.size != 1.0 {
                m.insert("scale".into(), tidy(json!([p.size, p.size])));
            }
        }
        m
    }

    /// Scenes with scripts would begin to act, so only plain things are shown before they are put down.
    fn plain(&self, s: &Session, t: &Thing) -> bool {
        !t.props.contains_key("script") && (!t.what.ends_with(".scene") || s.game.world.load_scene(&t.what).is_ok_and(|d| d.nodes.iter().all(|n| !n.is_instance() && !n.props.iter().any(|p| p.key == "script"))))
    }

    fn follow(&mut self, s: &mut Session) {
        let Some(mut p) = self.placing.take() else { return };
        let skip = p.ghost.as_ref().and_then(|g| resolve(&s.game.world, g).ok()).unwrap_or(NodeId::NONE);
        p.at = if self.panel.covers(self.mouse.x, self.mouse.y) {
            None
        } else if matches!(Eye::of(&s.game.world), Eye::Flat { .. }) {
            Some(self.flat(s, self.mouse).extend(0.0))
        } else {
            space::sight(s, self.mouse.x, self.mouse.y).and_then(|r| space::surface(s, r, skip, 0.0))
        };
        if let Some(at) = p.at {
            let mut props = self.props(s, &p, at);
            if skip.is_none() && self.plain(s, &p.thing) {
                let made = s.game.edit(Edit::Spawn { what: p.thing.what.clone(), parent: s.game.world.path_of(s.game.world.scene_root()), name: "EditGhost".into(), props: props.clone().into_iter().collect() });
                match made {
                    Ok(n) => p.ghost = n.as_str().map(String::from),
                    Err(e) => self.bad(e),
                }
            } else if let Some(g) = &p.ghost {
                for k in ["position", "rotation_degrees", "scale"] {
                    if let Some(v) = props.remove(k) {
                        let k = if k == "position" { "global_position" } else { k };
                        let _ = s.game.edit(Edit::Set { node: g.clone(), prop: k.into(), value: v });
                    }
                }
            }
        }
        self.placing = Some(p);
    }

    /// Metres between strewn things: about their size.
    fn gap(&self, s: &Session, p: &Placing) -> f32 {
        let w = &s.game.world;
        let size = p.ghost.as_ref().and_then(|g| resolve(w, g).ok()).and_then(|g| space::extent(w, g)).map_or(1.5, |(a, b)| (b - a).truncate().max_element().max((b - a).z));
        if matches!(Eye::of(w), Eye::Flat { .. }) { 48.0 } else { (size * p.size * 0.8).max(0.3) }
    }

    fn put(&mut self, s: &mut Session) -> Result<(), String> {
        if self.placing.as_ref().is_some_and(|p| p.at.is_none()) {
            self.follow(s);
        }
        let Some(p) = &self.placing else { return Ok(()) };
        let Some(at) = p.at else { return Err("There is no ground there.".into()) };
        let props = self.props(s, p, at);
        let (thing, into) = (p.thing.clone(), self.shelf.into.clone());
        self.add(s, &format!("Put down {}", thing.name), &into, &thing.what, &thing.name, props)?;
        self.tell(format!("Put down {}. Esc ends it.", thing.name));
        self.vary();
        Ok(())
    }

    // ------------------------------------------------------------ every frame

    fn update(&mut self, s: &mut Session, dt: f64) {
        if !self.open {
            return;
        }
        self.t += dt;
        if !Rc::ptr_eq(&self.text, &s.game.text) {
            // The game has started anew and brought a new text engine.
            self.text = s.game.text.clone();
            if let (Ok(p), Ok(l)) = (Overlay::new(self.text.clone(), PANEL), Overlay::new(self.text.clone(), LINES)) {
                (self.panel, self.lines) = (p, l);
            }
            self.picked = None;
            self.fresh();
        }
        self.walk(s, dt as f32);
        self.find_again(s);
        if self.t >= self.look_again {
            self.look_again = self.t + if s.held { 1.0 } else { 0.25 };
            self.look(s);
        }
        if self.t > self.told_until {
            self.told.clear();
        }
        let data = self.page(s);
        self.panel.show(data);
        let asked = std::mem::take(&mut self.asked).into_iter().map(Act::Click);
        for a in asked.chain(self.panel.update(dt, false)) {
            self.act(s, a);
        }
        if std::mem::take(&mut self.history.news) {
            self.tell_scripts(s);
        }
        let focus = self.panel.focused();
        if focus != self.focus {
            self.commit_typed(s);
            self.focus = focus;
        }
        let marks = self.marks(s);
        self.lines.show(marks);
        self.lines.update(dt, true);
    }

    /// The game may stand still, so its scripts would not notice what was changed.
    fn tell_scripts(&mut self, s: &mut Session) {
        const TELL: &str = "EditChanged";
        let w = &s.game.world;
        let Some(host) = w.host() else { return };
        let all: Vec<String> = w.get_node(w.root).map_or(&[][..], |r| &r.children).iter().filter(|n| w.get_node(**n).is_some_and(|x| x.script_attached) && host.has_method(w, **n, TELL)).map(|n| w.path_of(*n)).collect();
        for node in all {
            if let Err(e) = s.game.edit(Edit::Call { node, method: TELL.into(), args: vec![] }) {
                self.bad(format!("{TELL}: {e}"));
            }
        }
    }

    /// Fly with the keys that games use for walking.
    fn walk(&mut self, s: &mut Session, dt: f32) {
        if self.typing() || self.control() {
            return;
        }
        let on = |k: &str| self.keys.contains(k) as i32 as f32;
        let mut v = Vec3::new(on("D") + on("ArrowRight") - on("A") - on("ArrowLeft"), on("E") - on("Q"), on("W") + on("ArrowUp") - on("S") - on("ArrowDown"));
        if v == Vec3::ZERO {
            return;
        }
        if self.shift() {
            v *= 3.0;
        }
        let k = match self.eye(s) {
            Eye::Flat { .. } => 700.0,
            Eye::Deep { .. } => {
                let middle = s.game.world.screen_size() / 2.0;
                let ray = space::sight(s, middle.x, middle.y);
                self.pace += (space::reach(s, ray).min(1500.0) * 0.8 - self.pace) * (dt * 4.0).min(1.0);
                let pace = self.pace.max(2.0);
                // The higher, the faster would end in the haze within seconds, so rising has a pace and an end of its own.
                if v.y > 0.0 {
                    v.y = if space::above_ground(s, ray) > HIGHEST { 0.0 } else { v.y * (60.0 / pace).min(1.0) };
                }
                pace
            }
        };
        self.eye(s).fly(v * k * dt);
        if self.placing.is_some() {
            self.follow(s);
        }
    }

    /// Nodes are made anew when files change, a scene starts again or time goes back.
    fn find_again(&mut self, s: &Session) {
        let w = &s.game.world;
        let Some(p) = self.picked.as_mut().filter(|p| !w.alive(p.node)) else { return };
        match resolve(w, &p.path) {
            Ok(n) if p.offer.is_none() => p.node = n,
            _ => self.picked = None,
        }
        self.fresh();
    }

    fn act(&mut self, s: &mut Session, a: Act) {
        match a {
            Act::Change(id, v) if id == "find" => {
                self.find = v.as_str().to_lowercase();
                self.fresh();
            }
            Act::Change(id, v) => {
                if let Some(i) = id.strip_prefix("p-").and_then(|i| i.parse::<usize>().ok()) {
                    if self.rows.get(i).is_some_and(|r| r.kind == "text") {
                        self.typed = Some((id, v.as_str().into()));
                    } else {
                        self.write(s, i, v.to_json());
                    }
                }
            }
            Act::Submit(id, text) => {
                self.typed = Some((id, text));
                self.commit_typed(s);
            }
            Act::Click(id) => match id.as_str() {
                "undo" => self.go(s, true),
                "redo" => self.go(s, false),
                "run" => self.run(s),
                "close" => self.close(s),
                "home" => self.eye = None,
                "things" | "tree" => {
                    self.tree = id == "tree";
                    self.fresh();
                }
                "strew" => {
                    self.strew = !self.strew;
                    self.vary();
                }
                "copy" => {
                    let r = self.copy(s);
                    self.check(r);
                }
                "remove" => {
                    let r = self.remove(s);
                    self.check(r);
                }
                "drop" => self.drop(s),
                "look" => self.look_at(s),
                "every" => {
                    self.every = !self.every;
                    self.fresh();
                }
                "up" => {
                    let w = &s.game.world;
                    let up = self.picked.as_ref().and_then(|p| w.get_node(p.node)).map(|n| n.parent).filter(|n| *n != w.root && w.alive(*n));
                    if let Some(n) = up {
                        self.select(w, n, None, n);
                    }
                }
                other => {
                    if self.town_button(s, other) {
                        self.fresh();
                    } else if let Some(i) = other.strip_prefix("thing-").and_then(|i| i.parse().ok()) {
                        self.choose(s, i);
                    } else if let Some(path) = other.strip_prefix("leaf-").and_then(|i| i.parse::<usize>().ok()).and_then(|i| self.outline.get(i)).map(|l| l.path.clone()) {
                        self.leave(s);
                        self.town = None;
                        self.select_path(s, &path);
                    }
                }
            },
        }
    }

    fn commit_typed(&mut self, s: &mut Session) {
        let Some((id, text)) = self.typed.take() else { return };
        let Some(i) = id.strip_prefix("p-").and_then(|i| i.parse::<usize>().ok()) else { return };
        let Some(row) = self.rows.get(i) else { return };
        if text == row.shown {
            return;
        }
        match row.read(&text) {
            Ok(v) => self.write(s, i, v),
            Err(e) => self.bad(e),
        }
    }

    /// A value from the panel, into the game and the file.
    fn write(&mut self, s: &mut Session, i: usize, v: Json) {
        let Some(prop) = self.rows.get(i).map(|r| r.prop.clone()) else { return };
        // A slider that is still held is one step.
        self.history.open = self.drag.is_none() && self.rows[i].kind == "range" && self.focus == format!("p-{i}") && self.rows[i].moved;
        self.rows[i].moved = true;
        let r = self.take(s).and_then(|_| self.set(s, &prop, v)).and_then(|_| self.keep(s, &format!("{} of", crate::playtest::changes::human(&prop)), &[prop.as_str()]));
        self.history.open = false;
        self.check(r);
    }
}

/// Files are for people: a tenth of a millimetre is fine enough.
fn tidy(v: Json) -> Json {
    match v {
        Json::Array(a) => a.into_iter().map(tidy).collect(),
        Json::Number(n) if n.is_f64() => {
            let f = (n.as_f64().unwrap_or(0.0) * 1e4).round() / 1e4;
            if f.fract() == 0.0 && f.abs() < 1e15 { json!(f as i64) } else { json!(f) }
        }
        v => v,
    }
}

/// Lines from corner to corner of a box on the screen.
fn edges(c: &[Option<Vec2>; 8]) -> Vec<(Vec2, Vec2)> {
    const E: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
    E.iter().filter_map(|(a, b)| Some((c[*a]?, c[*b]?))).collect()
}

impl Editor {
    /// Lines over the picture: the box around what is selected, arrows, and where a thing will stand.
    fn marks(&self, s: &Session) -> Json {
        let to = |p: Vec2| {
            let (x, y) = self.lines.to_page(p.x, p.y);
            [x.round(), y.round()]
        };
        let line = |a: Vec2, b: Vec2, kind: &str| {
            let (a, b) = (to(a), to(b));
            json!({"x1": a[0], "y1": a[1], "x2": b[0], "y2": b[1], "kind": kind})
        };
        let mut lines = vec![];
        let w = &s.game.world;
        let Some(r) = &s.renderer else { return json!({"lines": lines}) };
        if let (Some(p), Some(x)) = (&self.picked, self.place(w)) {
            if self.is_flat(w, p.node) {
                if let Some(b) = screen::bounds(w, p.node) {
                    let change = space::view2(w, p.node, self.eye) * screen::view2(w, p.node).inverse();
                    let c = [Vec2::new(b.x, b.y), Vec2::new(b.x + b.z, b.y), Vec2::new(b.x + b.z, b.y + b.w), Vec2::new(b.x, b.y + b.w)].map(|p| change.transform_point2(p));
                    (0..4).for_each(|i| lines.push(line(c[i], c[(i + 1) % 4], "box")));
                }
            } else {
                if let Some((lo, hi)) = p.extent {
                    let c = space::corners(lo, hi).map(|p| r.project(x.transform_point3(p)));
                    lines.extend(edges(&c).into_iter().map(|(a, b)| line(a, b, "box")));
                }
                if let Some((a, long)) = self.arrows(s) {
                    lines.extend(self.ring(s, long).windows(2).map(|w| line(w[0], w[1], "turn")));
                    lines.extend([(1, "x"), (2, "y"), (3, "z")].map(|(i, k)| line(a[0], a[i], k)));
                }
            }
        }
        if let Some(at) = self.placing.as_ref().filter(|p| p.ghost.is_none()).and_then(|p| p.at) {
            let flat = matches!(Eye::of(w), Eye::Flat { .. });
            let ring: Vec<Vec2> = (0..=24).filter_map(|i| {
                let (y, x) = (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
                if flat { Some(space::view2(w, NodeId::NONE, self.eye).transform_point2(at.truncate() + Vec2::new(x, y) * 16.0)) } else { r.project(at + Vec3::new(x, 0.0, y) * 0.6) }
            }).collect();
            lines.extend(ring.windows(2).map(|w| line(w[0], w[1], "box")));
        }
        for (a, b, kind) in self.town_lines(s) {
            if let (Some(a), Some(b)) = (r.project(a), r.project(b)) {
                lines.push(line(a, b, kind));
            }
        }
        json!({"lines": lines})
    }
}
