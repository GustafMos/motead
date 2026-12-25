//! A small world of its own over the game: one `UILayer` with a page of the tools. It shares nothing with
//! the game but the text engine, so the game's state never contains it.

use mote_core::draw::{DrawCmd, DrawList, Quad};
use mote_core::glam::{Affine2, Mat3, Vec2, Vec4};
use mote_core::input::InputEvent;
use mote_core::{MemoryAssets, NodeId, Settings, Value, World};
use mote_render::Renderer;
use mote_text::TextEngine;
use mote_ui::Ui;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::rc::Rc;

/// Drawn in front of every layer that a game can have reason to use.
const LAYER: i64 = 1 << 40;

pub enum Act {
    Click(String),
    Submit(String, String),
    Change(String, Value),
}

pub struct Overlay {
    pub world: World,
    page: NodeId,
    text: Rc<RefCell<TextEngine>>,
    due: f64,
    events: Vec<InputEvent>,
    data: Json,
    seq: u64,
    /// Overlay pixel in target pixels, and design pixel of the game in target pixels.
    scale: f32,
    game: f32,
    size: Vec2,
}

/// The text stays readable from small windows to large screens.
fn scale_for(size: Vec2) -> f32 {
    (size.x / 1280.0).min(size.y / 720.0).max(0.1).powf(0.75).clamp(0.8, 5.0)
}

impl Overlay {
    /// `files` holds the page `overlay.html` and `main.scene`, whose `Page` shows it.
    pub fn new(text: Rc<RefCell<TextEngine>>, files: &[(&str, &str)]) -> Result<Overlay, String> {
        let mut world = World::new(Settings::default(), Rc::new(MemoryAssets::new(files)));
        world.add_module(Box::new(Ui::new(text.clone())));
        world.start()?;
        let page = world.find(world.scene_root(), "Page").ok_or("overlay page")?;
        Ok(Overlay { world, page, text, due: 0.0, events: vec![], data: Json::Null, seq: 0, scale: 1.0, game: 1.0, size: Vec2::new(1280.0, 720.0) })
    }

    pub fn same_text(&self, t: &Rc<RefCell<TextEngine>>) -> bool {
        Rc::ptr_eq(&self.text, t)
    }

    /// From design pixels of the game to pixels of the overlay.
    pub fn to_page(&self, x: f32, y: f32) -> (f32, f32) {
        let k = self.game / self.scale;
        (x * k, y * k)
    }
    pub fn rect(&self, r: Vec4) -> Vec4 {
        r * (self.game / self.scale)
    }

    pub fn event(&mut self, e: &InputEvent) {
        self.events.push(match e {
            InputEvent::MouseMove { x, y, dx, dy } => {
                let ((x, y), (dx, dy)) = (self.to_page(*x, *y), self.to_page(*dx, *dy));
                InputEvent::MouseMove { x, y, dx, dy }
            }
            InputEvent::Touch { id, x, y, phase } => {
                let (x, y) = self.to_page(*x, *y);
                InputEvent::Touch { id: *id, x, y, phase: *phase }
            }
            e => e.clone(),
        });
    }

    /// Something of the overlay is at this place of the game's picture.
    pub fn covers(&mut self, x: f32, y: f32) -> bool {
        let (x, y) = self.to_page(x, y);
        self.world.with_module(|w, u: &mut Ui| u.element_at(w, x, y)).is_some_and(|e| !e.is_null())
    }

    pub fn call(&mut self, method: &str, args: &[Value]) {
        // Elements that are not there now have nothing to do.
        let _ = self.world.call(self.page, method, args);
    }
    /// Where an element is, in pixels of the page.
    pub fn place(&mut self, target: &str) -> Option<Vec4> {
        match self.world.call(self.page, "get_rect", &[target.into()]).ok()?.as_list() {
            [x, y, w, h] => Some(Vec4::new(x.as_f32(), y.as_f32(), w.as_f32(), h.as_f32())),
            _ => None,
        }
    }
    pub fn focus(&mut self, id: &str) {
        let _ = self.world.set(self.page, "focused", id.into());
    }
    pub fn focused(&self) -> String {
        self.world.get(self.page, "focused").map(|v| v.as_str().to_string()).unwrap_or_default()
    }
    pub fn copied(&mut self) -> Option<String> {
        self.world.with_module(|_, u: &mut Ui| u.take_copied()).flatten()
    }
    pub fn cursor(&mut self) -> &'static str {
        self.world.with_module(|_, u: &mut Ui| u.cursor()).unwrap_or("default")
    }

    pub fn show(&mut self, data: Json) {
        if data == self.data {
            return;
        }
        let talk = |d: &Json| (d["lines"].clone(), d["writing"].clone(), d["open"].clone());
        let scroll = talk(&data) != talk(&self.data);
        let _ = self.world.set(self.page, "data", Value::from_json(&data));
        self.data = data;
        if scroll {
            self.scroll_down();
        }
    }

    /// Show the newest line of the conversation.
    pub fn scroll_down(&mut self) {
        let mut all = self.world.get(self.page, "overrides").and_then(|v| v.as_map().cloned()).unwrap_or_default();
        let mut own = all.get("talk").and_then(|v| v.as_map().cloned()).unwrap_or_default();
        own.insert("scroll".into(), Vec2::new(0.0, 1e6).into());
        all.insert("talk".into(), own.into());
        let _ = self.world.set(self.page, "overrides", all.into());
    }

    /// Run the ticks that are due. New input and new content show in the same frame.
    pub fn update(&mut self, dt: f64, now: bool) -> Vec<Act> {
        self.due = (self.due + dt * 60.0).min(4.0);
        let mut n = self.due as u32;
        self.due -= n as f64;
        if n == 0 && (now || !self.events.is_empty()) {
            n = 1;
        }
        for _ in 0..n {
            let events = std::mem::take(&mut self.events);
            self.world.step(events);
        }
        let mut out = vec![];
        for e in self.world.events.iter().filter(|e| e.seq > self.seq && e.kind == "signal") {
            let id = || e.args.first().and_then(Json::as_str).unwrap_or("").to_string();
            match e.detail.as_str() {
                "clicked" => out.push(Act::Click(id())),
                "submitted" => out.push(Act::Submit(id(), e.args[1].as_str().unwrap_or("").into())),
                "changed" => out.push(Act::Change(id(), Value::from_json(&e.args[1]))),
                _ => {}
            }
        }
        self.seq = self.world.events.back().map_or(self.seq, |e| e.seq);
        self.world.events.clear();
        out
    }

    /// Follow the size of the game's picture. True if it changed.
    pub fn fit(&mut self, r: &Renderer) -> bool {
        let vp = r.viewport();
        let size = vp.size * vp.scale;
        let scale = scale_for(size);
        let page = size / scale;
        let new = page != self.size || scale != self.scale || vp.scale != self.game;
        (self.game, self.scale, self.size) = (vp.scale, scale, page);
        if new {
            self.world.with_module(|_, u: &mut Ui| {
                u.set_scale(scale);
                u.set_viewport(Some(page));
            });
        }
        new
    }

    /// In design pixels of the game, as the renderer takes them.
    pub fn draw(&mut self) -> Vec<DrawList> {
        self.draw_with(&[])
    }
    /// The same with plain boxes over the page, in its pixels: what changes in every picture needs no layout that way.
    pub fn draw_with(&mut self, boxes: &[(Vec4, Vec4)]) -> Vec<DrawList> {
        let mut lists = self.world.with_module(|w, u: &mut Ui| u.draw_lists(w)).unwrap_or_default();
        if let Some(l) = lists.last_mut() {
            l.cmds.extend(boxes.iter().map(|(rect, color)| DrawCmd::Quad(Box::new(Quad { rect: *rect, color: *color, ..Default::default() }))));
        }
        let f = self.scale / self.game;
        let k = Affine2::from_scale(Vec2::splat(f));
        for l in &mut lists {
            l.layer += LAYER;
            for c in &mut l.cmds {
                match c {
                    // Without a transform the renderer aligns edges and glyphs to whole pixels.
                    DrawCmd::Quad(q) if q.transform == Affine2::IDENTITY && q.shape.is_none() => {
                        (q.rect, q.radius, q.border, q.blur) = (q.rect * f, q.radius * f, q.border * f, q.blur * f);
                        q.cut_out = q.cut_out.map(|c| c * f);
                        q.inset = q.inset.map(|r| r * f);
                    }
                    DrawCmd::Quad(q) => q.transform = k * q.transform,
                    DrawCmd::PushClip { transform, .. } | DrawCmd::PushShape { transform, .. } | DrawCmd::BackdropBlur { transform, .. } => *transform = k * *transform,
                    DrawCmd::Project(m) => {
                        if let Some(m) = m {
                            **m = Mat3::from_scale(Vec2::splat(f)) * **m * Mat3::from_scale(Vec2::splat(1.0 / f));
                        }
                    }
                    DrawCmd::PushGroup(g) => {
                        g.blur *= f;
                        g.shadows.iter_mut().for_each(|s| (s.0, s.1) = (s.0 * f, s.1 * f));
                    }
                    DrawCmd::PopClip | DrawCmd::PopGroup => {}
                }
            }
        }
        lists
    }
}
