//! Test world, and a slow but simple rasteriser to look at draw lists.
#![allow(dead_code)]

use mote_core::draw::*;
use mote_core::glam::{Vec2, Vec4};
use mote_core::input::InputEvent;
use mote_core::nodes::UILayer as L;
use mote_core::*;
use mote_text::TextEngine;
use mote_ui::Ui;
use std::cell::RefCell;
use std::rc::Rc;

pub struct T {
    pub w: World,
    pub assets: Rc<MemoryAssets>,
    pub text: Rc<RefCell<TextEngine>>,
    pub ui: NodeId,
}

thread_local! { static TEXT: Rc<RefCell<TextEngine>> = Rc::new(RefCell::new(TextEngine::new())); }

/// A world with one layer showing `a.html`.
pub fn show(html: &str, data: serde_json::Value) -> T {
    files(&[("a.html", html)], data)
}
pub fn files(files: &[(&str, &str)], data: serde_json::Value) -> T {
    let mut all = vec![("main.scene", "[Node] Main\n")];
    all.extend(files);
    let assets = Rc::new(MemoryAssets::new(&all));
    let mut settings = Settings::default();
    (settings.window.width, settings.window.height) = (800, 600);
    let mut w = World::new(settings, assets.clone());
    let text = TEXT.with(Rc::clone);
    w.add_module(Box::new(Ui::new(text.clone())));
    w.start().unwrap();
    let root = w.scene_root();
    let ui = w.create("UILayer", "UI", root).unwrap();
    w.set(ui, "document", files[0].0.into()).unwrap();
    w.set(ui, "data", Value::from_json(&data)).unwrap();
    let mut t = T { w, assets, text, ui };
    t.step(vec![]);
    t
}

pub fn key(k: &str) -> InputEvent {
    InputEvent::Key { key: k.into(), pressed: true }
}
pub fn up(k: &str) -> InputEvent {
    InputEvent::Key { key: k.into(), pressed: false }
}
pub fn mouse(x: f32, y: f32) -> InputEvent {
    InputEvent::MouseMove { x, y, dx: 0.0, dy: 0.0 }
}
pub fn button(pressed: bool) -> InputEvent {
    InputEvent::MouseButton { button: "left".into(), pressed }
}
pub fn text(t: &str) -> InputEvent {
    InputEvent::Text { text: t.into() }
}

impl T {
    pub fn step(&mut self, e: Vec<InputEvent>) {
        self.w.step(e);
    }
    pub fn steps(&mut self, n: usize) {
        (0..n).for_each(|_| self.step(vec![]));
    }
    /// Press and release keys, one per two ticks.
    pub fn tap(&mut self, keys: &[&str]) {
        for k in keys {
            self.step(vec![key(k)]);
            self.step(vec![up(k)]);
        }
    }
    pub fn click_at(&mut self, p: Vec2) {
        self.step(vec![mouse(p.x, p.y), button(true)]);
        self.step(vec![button(false)]);
    }
    pub fn module<R>(&mut self, f: impl FnOnce(&mut World, &mut Ui) -> R) -> R {
        self.w.with_module::<Ui, R>(f).unwrap()
    }
    pub fn call(&mut self, m: &str, a: &[Value]) -> Result<Value, String> {
        self.w.call(self.ui, m, a)
    }
    pub fn el(&mut self, sel: &str) -> serde_json::Value {
        let id = self.ui;
        self.module(|w, u| u.find(w, id, sel)).unwrap_or_else(|e| panic!("{e}")).remove(0)
    }
    /// x, y, width, height on the screen.
    pub fn rect(&mut self, sel: &str) -> [f64; 4] {
        serde_json::from_value(self.el(sel)["rect"].clone()).unwrap()
    }
    pub fn center(&mut self, sel: &str) -> Vec2 {
        let r = self.rect(sel);
        Vec2::new((r[0] + r[2] / 2.0) as f32, (r[1] + r[3] / 2.0) as f32)
    }
    pub fn css(&mut self, sel: &str, prop: &str) -> serde_json::Value {
        let id = self.ui;
        self.module(|w, u| u.computed_style(w, id, sel, Some(prop))).unwrap()["style"][prop].clone()
    }
    pub fn value(&mut self, sel: &str, prop: &str) -> String {
        self.css(sel, prop)["value"].as_str().unwrap().to_string()
    }
    pub fn focused(&self) -> String {
        self.w.node(self.ui).str(L::focused).into()
    }
    pub fn log(&self) -> Vec<String> {
        self.w.log.iter().map(|l| l.message.clone()).collect()
    }
    /// Signals of the layer since the last call, as `name args`.
    pub fn signals(&mut self) -> Vec<String> {
        let v = self.w.events.iter().filter(|e| e.kind == "signal").map(|e| format!("{} {}", e.detail, serde_json::to_string(&e.args).unwrap())).collect();
        self.w.events.clear();
        v
    }
    pub fn check(&mut self) -> Vec<String> {
        let id = self.ui;
        self.module(|w, u| u.check_layer(w, id)).unwrap().into_iter().map(|d| format!("{}:{}: {}", d.file, d.line, d.message)).collect()
    }

    pub fn png(&mut self, name: &str, back: impl Fn(Vec2) -> Vec4) {
        let text = self.text.clone();
        text.borrow_mut().begin_frame();
        let lists = self.module(|w, u| u.draw_lists(w));
        let size = (self.w.settings.window.width as usize, self.w.settings.window.height as usize);
        let px = raster(&lists, &text.borrow(), &*self.assets, size, back);
        let path = format!("{}/{name}.png", env!("CARGO_TARGET_TMPDIR"));
        let mut e = png::Encoder::new(std::fs::File::create(path).unwrap(), size.0 as u32, size.1 as u32);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&px).unwrap();
    }
}

pub fn encode(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    let px: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect();
    e.write_header().unwrap().write_image_data(&px).unwrap();
    out
}

/// Distance to the edge of a rounded box, negative inside.
fn sdf(p: Vec2, r: Vec4, radius: Vec4) -> f32 {
    let half = Vec2::new(r.z, r.w) / 2.0;
    let q = p - Vec2::new(r.x, r.y) - half;
    let k = match (q.x < 0.0, q.y < 0.0) { (true, true) => radius.x, (false, true) => radius.y, (false, false) => radius.z, _ => radius.w }.min(half.min_element());
    let d = q.abs() - half + k;
    d.max(Vec2::ZERO).length() + d.max_element().min(0.0) - k
}

fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

pub fn raster(lists: &[DrawList], text: &TextEngine, assets: &dyn AssetSource, (w, h): (usize, usize), back: impl Fn(Vec2) -> Vec4) -> Vec<u8> {
    let mut px: Vec<Vec4> = (0..w * h).map(|i| back(Vec2::new((i % w) as f32, (i / w) as f32))).collect();
    let mut images: std::collections::HashMap<String, (usize, usize, Vec<u8>)> = Default::default();
    let mut clips: Vec<(glam::Affine2, Vec4, Vec4)> = vec![];
    for c in lists.iter().flat_map(|l| &l.cmds) {
        let (xf, rect, grow) = match c {
            DrawCmd::PushClip { transform, rect, radius } => {
                clips.push((transform.inverse(), *rect, *radius));
                continue;
            }
            // Not shown here: the renderer's own tests cover them.
            DrawCmd::PushShape { transform, shape } => {
                clips.push((transform.inverse(), shape.bounds(), Vec4::ZERO));
                continue;
            }
            DrawCmd::Project(_) | DrawCmd::PushGroup(_) | DrawCmd::PopGroup => continue,
            DrawCmd::PopClip => {
                clips.pop();
                continue;
            }
            DrawCmd::Quad(q) => (q.transform, q.rect, q.blur + 1.0),
            DrawCmd::BackdropBlur { transform, rect, .. } => (*transform, *rect, 1.0),
        };
        let r = rect + Vec4::new(-grow, -grow, 2.0 * grow, 2.0 * grow);
        let corners = [(r.x, r.y), (r.x + r.z, r.y), (r.x, r.y + r.w), (r.x + r.z, r.y + r.w)].map(|(x, y)| xf.transform_point2(Vec2::new(x, y)));
        let lo = corners.into_iter().reduce(Vec2::min).unwrap().max(Vec2::ZERO).as_uvec2();
        let hi = corners.into_iter().reduce(Vec2::max).unwrap().ceil().clamp(Vec2::ZERO, Vec2::new(w as f32, h as f32)).as_uvec2();
        let inv = xf.inverse();
        let old = if matches!(c, DrawCmd::BackdropBlur { .. }) { px.clone() } else { vec![] };
        for y in lo.y..hi.y {
            for x in lo.x..hi.x {
                let s = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let clip = clips.iter().fold(1.0f32, |a, c| a * cover(sdf(c.0.transform_point2(s), c.1, c.2)));
                if clip <= 0.0 {
                    continue;
                }
                let p = inv.transform_point2(s);
                let at = &mut px[y as usize * w + x as usize];
                let (color, a) = match c {
                    DrawCmd::BackdropBlur { rect, radius, blur, .. } => {
                        let n = (*blur * 1.5) as i32;
                        let mut sum = Vec4::ZERO;
                        for dy in (-n..=n).step_by(3) {
                            for dx in (-n..=n).step_by(3) {
                                let (sx, sy) = ((x as i32 + dx).clamp(0, w as i32 - 1), (y as i32 + dy).clamp(0, h as i32 - 1));
                                sum += old[sy as usize * w + sx as usize];
                            }
                        }
                        (sum / sum.w, cover(sdf(p, *rect, *radius)))
                    }
                    DrawCmd::Quad(q) => shade(q, p, text, assets, &mut images),
                    _ => unreachable!(),
                };
                let a = (a * clip).clamp(0.0, 1.0);
                *at = at.lerp(color.truncate().extend(1.0), a);
            }
        }
    }
    assert!(clips.is_empty(), "every PushClip has a PopClip");
    px.iter().flat_map(|c| (c.clamp(Vec4::ZERO, Vec4::ONE) * 255.0).round().to_array().map(|v| v as u8)).collect()
}

fn shade(q: &Quad, p: Vec2, text: &TextEngine, assets: &dyn AssetSource, images: &mut std::collections::HashMap<String, (usize, usize, Vec<u8>)>) -> (Vec4, f32) {
    let d = q.shape.as_ref().map_or_else(|| sdf(p, q.rect, q.radius), |s| if s.has(p) { -1.0 } else { 1.0 });
    let mut a = if q.blur > 0.0 { let t = (0.5 - d / (q.blur * 1.6)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) } else { cover(d) };
    if let (Some(c), Some(r)) = (q.cut_out, q.inset) {
        a = cover(d) * (1.0 - cover(sdf(p, c, r)));
    } else if let Some(c) = q.cut_out {
        a *= 1.0 - cover(sdf(p, c, q.radius));
    }
    let f = (p - Vec2::new(q.rect.x, q.rect.y)) / Vec2::new(q.rect.z, q.rect.w);
    let mut color = q.color;
    let uv = Vec2::new(q.uv.x, q.uv.y).lerp(Vec2::new(q.uv.z, q.uv.w), 0.0) + f * Vec2::new(q.uv.z - q.uv.x, q.uv.w - q.uv.y);
    let sample = |w: usize, h: usize, b: &[u8], near: bool| {
        let get = |x: f32, y: f32| {
            let i = (y.clamp(0.0, h as f32 - 1.0) as usize * w + x.clamp(0.0, w as f32 - 1.0) as usize) * 4;
            Vec4::new(b[i] as f32, b[i + 1] as f32, b[i + 2] as f32, b[i + 3] as f32) / 255.0
        };
        let t = uv * Vec2::new(w as f32, h as f32);
        if near { return get(t.x, t.y); }
        let t = t - 0.5;
        let (b0, fr) = (t.floor(), t - t.floor());
        get(b0.x, b0.y).lerp(get(b0.x + 1.0, b0.y), fr.x).lerp(get(b0.x, b0.y + 1.0).lerp(get(b0.x + 1.0, b0.y + 1.0), fr.x), fr.y)
    };
    match &q.tex {
        Tex::None => {}
        Tex::Page(n) => {
            let g = &text.pages()[*n as usize];
            color *= sample(g.size as usize, g.size as usize, &g.rgba, false);
        }
        Tex::File(path) => {
            let i = images.entry(path.to_string()).or_insert_with(|| {
                let b = assets.read(path).unwrap();
                let mut r = png::Decoder::new(std::io::Cursor::new(&b[..])).read_info().unwrap();
                let mut o = vec![0; r.output_buffer_size().unwrap()];
                let i = r.next_frame(&mut o).unwrap();
                (i.width as usize, i.height as usize, o)
            });
            color *= sample(i.0, i.1, &i.2, q.nearest);
        }
    }
    if let Some(g) = &q.gradient {
        let half = Vec2::new(q.rect.z, q.rect.w) / 2.0;
        let c = (f * 2.0 - 1.0) * half;
        let t = if g.kind != GradientKind::Linear { ((c - g.center) / g.radius.max(Vec2::splat(1.0))).length() } else {
            let (s, co) = g.angle.to_radians().sin_cos();
            let dir = Vec2::new(s, -co);
            c.dot(dir) / (half.x * s.abs() + half.y * co.abs()) / 2.0 + 0.5
        };
        let mut v = g.stops[0].1;
        for s in g.stops.windows(2) {
            if t >= s[0].0 { v = s[0].1.lerp(s[1].1, ((t - s[0].0) / (s[1].0 - s[0].0).max(1e-5)).min(1.0)); }
        }
        let out = v.w + color.w * (1.0 - v.w);
        color = if out > 0.0 { ((v.truncate() * v.w + color.truncate() * color.w * (1.0 - v.w)) / out).extend(out) } else { Vec4::ZERO };
    }
    if q.border != Vec4::ZERO {
        let b = q.border;
        let inner = Vec4::new(q.rect.x + b.w, q.rect.y + b.x, q.rect.z - b.w - b.y, q.rect.w - b.x - b.z);
        let r = (q.radius - Vec4::new(b.x.max(b.w), b.x.max(b.y), b.z.max(b.y), b.z.max(b.w))).max(Vec4::ZERO);
        let k = 1.0 - cover(sdf(p, inner, r));
        let (ca, cb) = (color.w * (1.0 - k), q.border_color.w * k);
        color = if ca + cb > 0.0 { ((color.truncate() * ca + q.border_color.truncate() * cb) / (ca + cb)).extend(ca + cb) } else { Vec4::ZERO };
    }
    (color, a * color.w)
}
