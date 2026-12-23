//! Game UI written in HTML and CSS. `docs/UI_CSS.md` lists what is supported.
//!
//! Every tick, [`Ui`] compares what each `UILayer` depends on ([`dom::Inputs`]) with what is on
//! screen. If something differs it goes markup ([`html`]) and data ([`expr`]) → elements, cascade
//! and computed styles ([`dom`], [`css`], [`props`]) → boxes ([`layout`]) → drawing ([`paint`]).
//! Each step starts only where it must: a changed class is patched into the elements, a changed
//! text into its box, and a transform or color never reaches the layout ([`props::work`]).
//! Pointer, keyboard and gamepad handling is in [`input`], agent inspection in [`inspect`].

pub mod css;
pub mod dom;
pub mod expr;
pub mod html;
mod input;
pub mod inspect;
pub mod layout;
mod methods;
pub mod paint;
pub mod props;
pub mod svg;
pub mod value;

use dom::{Anim, Doc, Dom, Fit, Inputs, More, Time};
use props::Work;
use mote_core::draw::DrawList;
use mote_core::glam::Vec2;
use mote_core::nodes::UILayer as L;
use mote_core::registry::suggest;
use mote_core::value::{put_str, Reader};
use mote_core::world::{Args, CallResult, Level, Phase};
use mote_core::{AssetSource, Module, NodeId, Value, World};
use mote_text::TextEngine;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// A problem in a document or style sheet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Diag {
    /// `error` or `warning`.
    pub level: &'static str,
    pub file: String,
    pub line: u32,
    pub message: String,
}

impl Diag {
    pub fn error(file: &str, line: u32, message: String) -> Diag {
        Diag { level: "error", file: file.into(), line, message }
    }
    pub fn warning(file: &str, line: u32, message: String) -> Diag {
        Diag { level: "warning", ..Diag::error(file, line, message) }
    }
}

/// What a layer remembers between ticks. Saved in snapshots.
#[derive(Clone, Default, Serialize, Deserialize)]
struct State {
    /// What the current look was made from. The two data values are saved separately.
    #[serde(skip)]
    applied: Inputs,
    anims: BTreeMap<String, Anim>,
    /// Keys of the element under the pointer, the pressed one and the open select.
    hover: String,
    active: String,
    open: String,
    /// Text cursor and other end of the selection, as byte offsets.
    caret: usize,
    anchor: usize,
    text_scroll: f32,
    /// Tick from which the caret blinks.
    blink: u64,
    shown: bool,
    /// Last focus that `focus_changed` told about.
    focus_told: String,
    /// The part of `applied` that is not saved separately.
    #[serde(default)]
    more: More,
    /// A method has built the current look before the end of the tick.
    #[serde(default)]
    redo: bool,
    #[serde(default)]
    drag: Drag,
    /// Since which tick the pointer or the focus rests on the element with this key.
    #[serde(default)]
    rest: (String, u64),
    /// Key of the element whose tooltip shows.
    #[serde(default)]
    tip: String,
}

/// The drag in progress, by the key of its element.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Drag {
    key: String,
    offset: Vec2,
    /// Key of the element that it would be dropped on.
    over: String,
}

/// What is derived from the state and the files.
struct View {
    doc: Rc<Doc>,
    dom: Dom,
    boxes: layout::Boxes,
    /// Elements from back to front.
    order: Vec<usize>,
}

#[derive(Default)]
struct Layer {
    s: State,
    view: Option<View>,
    moving: bool,
    /// Elements for the inputs of this moment, for methods called before the next layout.
    scratch: Option<(Inputs, Dom)>,
    /// Messages already logged.
    told: BTreeSet<String>,
}

pub struct Ui {
    text: Rc<RefCell<TextEngine>>,
    layers: BTreeMap<NodeId, Layer>,
    pointers: input::Pointers,
    docs: HashMap<(String, Vec<String>), Rc<Doc>>,
    images: HashMap<String, Option<Vec2>>,
    families: BTreeSet<String>,
    size: Option<Vec2>,
    scale: f32,
    /// Messages about files, logged at the next tick.
    pending: Vec<(NodeId, Diag)>,
}

fn hint<'a>(word: &str, options: impl IntoIterator<Item = &'a str>) -> String {
    suggest(word, options).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default()
}

/// Read an image's size from its header.
fn image_size(b: &[u8]) -> Option<Vec2> {
    let be = |i: usize, n: usize| b.get(i..i + n).map(|s| s.iter().fold(0u32, |a, x| a << 8 | *x as u32));
    let le = |i: usize, n: usize| b.get(i..i + n).map(|s| s.iter().rev().fold(0u32, |a, x| a << 8 | *x as u32));
    let size = |w: u32, h: u32| Some(Vec2::new(w as f32, h as f32));
    if b.starts_with(b"\x89PNG") {
        return size(be(16, 4)?, be(20, 4)?);
    }
    if b.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while *b.get(i)? == 0xff {
            let m = *b.get(i + 1)?;
            if (0xc0..=0xcf).contains(&m) && !matches!(m, 0xc4 | 0xc8 | 0xcc) {
                return size(be(i + 7, 2)?, be(i + 5, 2)?);
            }
            i += if m == 0xff { 1 } else { 2 + be(i + 2, 2)? as usize };
        }
        return None;
    }
    if b.starts_with(b"RIFF") && b.get(8..12)? == b"WEBP" {
        return match b.get(12..16)? {
            b"VP8X" => size(le(24, 3)? + 1, le(27, 3)? + 1),
            b"VP8L" => {
                let v = le(21, 4)?;
                size((v & 0x3fff) + 1, (v >> 14 & 0x3fff) + 1)
            }
            _ => size(le(26, 2)? & 0x3fff, le(28, 2)? & 0x3fff),
        };
    }
    let head = b.get(..b.len().min(4096))?;
    let text = std::str::from_utf8(head).unwrap_or_else(|e| std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or(""));
    let tag = text[text.find("<svg")?..].split('>').next()?;
    let attr = |n: &str| tag.split_once(&format!(" {n}=")).and_then(|t| t.1.trim_start_matches(['"', '\'']).split(['"', '\'']).next());
    let number = |n: &str| attr(n).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok());
    let boxed: Vec<f32> = attr("viewBox").map(|v| v.split([' ', ',']).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    Some(match (number("width"), number("height"), &boxed[..]) {
        (Some(w), Some(h), _) => Vec2::new(w, h),
        (Some(w), None, [_, _, bw, bh]) => Vec2::new(w, w * bh / bw),
        (None, Some(h), [_, _, bw, bh]) => Vec2::new(h * bw / bh, h),
        (_, _, [_, _, w, h]) => Vec2::new(*w, *h),
        _ => Vec2::splat(100.0),
    })
}

fn natural(images: &mut HashMap<String, Option<Vec2>>, assets: &dyn AssetSource, path: &str) -> Option<Vec2> {
    if let Some(s) = images.get(path) {
        return *s;
    }
    let s = assets.read(path).and_then(|b| image_size(&b));
    images.insert(path.into(), s);
    s
}

fn inputs(w: &World, id: NodeId, s: &State, size: Vec2) -> Inputs {
    let n = w.node(id);
    Inputs {
        document: n.str(L::document).into(),
        stylesheets: n.v(L::stylesheets).as_list().iter().map(|v| v.as_str().to_string()).collect(),
        data: n.v(L::data).clone(),
        overrides: n.v(L::overrides).clone(),
        focused: n.str(L::focused).into(),
        hovered: s.hover.clone(),
        active: s.active.clone(),
        open_select: s.open.clone(),
        size,
        more: More { drag: s.drag.key.clone(), offset: s.drag.offset, over: s.drag.over.clone(), tip: s.tip.clone(), still: n.bool(L::reduced_motion) },
    }
}

/// Change the run-time overrides of one element.
fn edit(w: &mut World, layer: NodeId, key: &str, f: impl FnOnce(&mut BTreeMap<String, Value>)) {
    let mut all = w.node(layer).v(L::overrides).as_map().cloned().unwrap_or_default();
    let mut own = all.remove(key).and_then(|v| v.as_map().cloned()).unwrap_or_default();
    f(&mut own);
    if !own.is_empty() {
        all.insert(key.into(), own.into());
    }
    w.put(layer, L::overrides, all);
}

impl Ui {
    /// `text` is shared with whoever draws `Label2D` and `Label3D`.
    pub fn new(text: Rc<RefCell<TextEngine>>) -> Ui {
        Ui {
            text, layers: BTreeMap::new(), pointers: Default::default(), docs: HashMap::new(), images: HashMap::new(), families: BTreeSet::new(),
            size: None, scale: 1.0, pending: vec![],
        }
    }

    /// Another size than that of the screen, for an interface that tools draw over the game.
    pub fn set_viewport(&mut self, size: Option<Vec2>) {
        self.size = size.filter(|s| s.min_element() >= 1.0);
    }
    /// Physical pixels per design pixel, for sharp text.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.clamp(0.1, 16.0);
    }
    /// CSS name of the mouse cursor to show.
    pub fn cursor(&self) -> &'static str {
        self.layers.values().filter_map(|l| {
            let v = l.view.as_ref()?;
            Some(v.dom.els[v.dom.by_key(&l.s.hover)?].style.kw(props::CURSOR))
        }).find(|c| *c != "auto").unwrap_or("default")
    }
    /// A text input has focus: the host should show an on-screen keyboard and send typed text.
    pub fn wants_text(&self) -> bool {
        self.layers.values().any(|l| l.focused().is_some_and(|(v, e)| v.dom.els[e].is_text_input()))
    }
    /// Text the player has copied since the last call, for the system clipboard. To paste, the
    /// host sends the clipboard as `InputEvent::Text` in the same tick as the paste keys.
    pub fn take_copied(&mut self) -> Option<String> {
        self.pointers.copied.take()
    }

    fn viewport(&self, w: &World) -> Vec2 {
        self.size.unwrap_or(w.screen_size())
    }

    /// Forget a changed file. Layers that use it are rebuilt at the next tick and keep their data,
    /// overrides, scrolling and focus. An empty path means every file.
    pub fn reload(&mut self, path: &str) {
        self.docs.retain(|_, d| !path.is_empty() && !d.files.contains(path));
        let image = self.images.remove(path).is_some() || path.is_empty();
        if path.is_empty() {
            self.images.clear();
        }
        let font = self.families.iter().any(|f| f.contains(path));
        if font {
            self.families.clear();
        }
        for l in self.layers.values_mut() {
            if l.view.as_ref().is_some_and(|v| image || font || path.is_empty() || v.doc.files.contains(path)) {
                l.view = None;
                l.scratch = None;
                l.told.clear();
            }
        }
    }

    fn doc(&mut self, w: &World, id: NodeId, inp: &Inputs) -> Rc<Doc> {
        let key = (inp.document.clone(), inp.stylesheets.clone());
        if let Some(d) = self.docs.get(&key) {
            return d.clone();
        }
        let mut doc = Doc::load(&*w.assets, &inp.document, &inp.stylesheets);
        let mut text = self.text.borrow_mut();
        let fonts: Vec<_> = doc.sheets.iter().flat_map(|s| s.fonts.iter().map(|f| (s.file.clone(), f.clone()))).collect();
        for (file, (name, path, line)) in fonts {
            doc.files.insert(path.clone());
            match text.load_font(&*w.assets, &path) {
                Ok(_) => {
                    text.alias(&name, &path);
                    self.families.insert(name.clone());
                }
                Err(e) => doc.diags.push(Diag::error(&file, line, format!("@font-face {name}: {e}"))),
            }
        }
        self.pending.extend(doc.diags.iter().map(|d| (id, d.clone())));
        let doc = Rc::new(doc);
        self.docs.insert(key, doc.clone());
        doc
    }

    /// Fonts named by path in `font-family`, and names nobody knows.
    fn check_fonts(&mut self, w: &World, dom: &mut Dom) {
        let mut seen: Option<Rc<str>> = None;
        for e in 0..dom.els.len() {
            let value::Val::Str(list) = &dom.els[e].style[props::FONT_FAMILY] else { continue };
            if seen.as_ref().is_some_and(|s| Rc::ptr_eq(s, list)) || self.families.contains(&**list) {
                continue;
            }
            let list = list.clone();
            seen = Some(list.clone());
            let mut text = self.text.borrow_mut();
            for f in list.split(',').map(|f| f.trim().trim_matches(['"', '\''])) {
                let known = text.families();
                let lower = f.to_ascii_lowercase();
                let err = if [".ttf", ".otf", ".ttc", ".woff2", ".woff"].iter().any(|x| lower.ends_with(x)) {
                    text.load_font(&*w.assets, f).err()
                } else if self.families.contains(f) || matches!(lower.as_str(), "sans-serif" | "serif" | "monospace" | "system-ui" | "") || known.iter().any(|k| k.eq_ignore_ascii_case(f)) {
                    None
                } else {
                    Some(format!("font family `{f}` is not loaded; there are {}. Add @font-face or write the font file's path.{}", known.join(", "), hint(f, known.iter().map(|k| &**k))))
                };
                if let Some(m) = err {
                    let el = &dom.els[e];
                    let p = Diag::warning(&el.file, el.line, format!("font-family: {m}"));
                    dom.problems.push(p);
                }
            }
            self.families.insert(list.to_string());
        }
    }

    /// Bring what is on screen up to date with everything it depends on.
    fn build(&mut self, w: &World, id: NodeId, l: &mut Layer, inp: Inputs) {
        let size = inp.size;
        let doc = match &l.view {
            Some(v) if l.s.applied.document == inp.document && l.s.applied.stylesheets == inp.stylesheets => v.doc.clone(),
            _ => self.doc(w, id, &inp),
        };
        let old = l.view.take().filter(|v| Rc::ptr_eq(&v.doc, &doc));
        let mut v = old.unwrap_or_else(|| View { doc: doc.clone(), dom: Dom::default(), boxes: Default::default(), order: vec![] });
        let mut fit = if v.dom.els.is_empty() || !l.s.applied.same_page(&inp) { Fit::Other } else { v.dom.patch(&doc, &l.s.applied, &inp) };
        if fit != Fit::Done {
            let mut new = Dom::build(&doc, &inp);
            if fit == Fit::Unknown {
                fit = v.dom.absorb(&doc, &mut new, &inp);
            }
            if fit != Fit::Done {
                new.inherit(std::mem::take(&mut v.dom));
                new.cascade(&doc);
                v.dom = new;
            }
        }
        // Rules of `@container` depend on sizes, and sizes on rules. After a few rounds the
        // last answer stays, should they contradict each other.
        for round in 0..4 {
            self.refresh(w, id, l, &mut v, size);
            if round == 3 || !v.dom.measure(&doc) {
                break;
            }
            if v.dom.stale {
                let mut new = Dom::build(&doc, &inp);
                new.inherit(std::mem::take(&mut v.dom));
                new.cascade(&doc);
                v.dom = new;
            }
        }
        l.view = Some(v);
        l.s.more = inp.more.clone();
        l.s.applied = inp;
    }

    /// Styles, boxes and places, as far as something in the elements has changed.
    fn refresh(&mut self, w: &World, id: NodeId, l: &mut Layer, v: &mut View, size: Vec2) {
        l.moving = v.dom.style(&v.doc, &mut l.s.anims, Time { tick: w.tick, dt: 1.0 / w.settings.tick_rate as f64 });
        let mut work = std::mem::take(&mut v.dom.work);
        let mut fresh = std::mem::take(&mut v.dom.rebuilt);
        if !fresh && work == Work::Layout {
            fresh = !layout::update(&mut v.dom, &mut v.boxes, &mut self.text.borrow_mut(), size);
        }
        if fresh {
            self.check_fonts(w, &mut v.dom);
        }
        let mut lost = vec![];
        let images = &mut self.images;
        let mut image = |p: &str| {
            let new = !images.contains_key(p);
            let s = natural(images, &*w.assets, p);
            if new && s.is_none() {
                lost.push(p.to_string());
            }
            s
        };
        if fresh {
            work = Work::Layout;
            layout::layout(&mut v.dom, &mut v.boxes, &mut self.text.borrow_mut(), size, &mut image);
            (v.dom.boxes, v.dom.texts) = (vec![], vec![]);
        }
        if fresh || std::mem::take(&mut v.dom.pictures) {
            for i in v.dom.els.iter().flat_map(|e| [props::BACKGROUND_IMAGE, props::BORDER_IMAGE_SOURCE].map(|p| &e.style[p])).flat_map(|v| v.items()) {
                if let value::Val::Func("url", a) = i {
                    image(a[0].str());
                }
            }
        }
        for p in lost {
            let files = w.assets.list();
            let user = v.dom.els.iter().find(|e| e.attr("src") == Some(&p) || e.style[props::BACKGROUND_IMAGE].css().contains(&p) || e.style[props::BORDER_IMAGE_SOURCE].css().contains(&p));
            let (file, line) = user.map_or((v.doc.path.clone(), 1), |e| (e.file.to_string(), e.line));
            let m = if files.contains(&p) { format!("`{p}` is not a PNG, JPEG, WebP or SVG image") } else { format!("image `{p}` not found.{}", hint(&p, files.iter().map(String::as_str).filter(|f| [".png", ".jpg", ".jpeg", ".webp", ".svg"].iter().any(|x| f.ends_with(x))))) };
            self.pending.push((id, Diag::error(&file, line, m)));
        }
        if work == Work::Layout {
            for c in self.text.borrow_mut().take_missing() {
                let user = v.dom.els.iter().find(|e| e.text.contains(c));
                let (file, line) = user.map_or((v.doc.path.clone(), 0), |e| (e.file.to_string(), e.line));
                self.pending.push((id, Diag::warning(&file, line, format!("no loaded font has the character `{c}` (U+{:04X}), so a box is drawn; add a font with @font-face or use another character", c as u32))));
            }
        }
        if work >= Work::Move {
            layout::transforms(&mut v.dom);
        }
        if work >= Work::Order {
            v.order = paint::order(&v.dom);
        }
    }

    /// Make one layer current after the scripts have run.
    fn update(&mut self, w: &mut World, id: NodeId) {
        let mut l = self.layers.remove(&id).unwrap_or_default();
        if !w.visible_in_tree(id) || w.node(id).str(L::document).is_empty() {
            if l.s.shown || l.view.is_some() {
                w.put(id, L::focused, "");
                w.put(id, L::hovered, "");
                self.pointers.release(id);
                l.s = State { focus_told: l.s.focus_told, ..Default::default() };
                (l.view, l.scratch, l.moving) = (None, None, false);
            }
        } else {
            let size = self.viewport(w);
            let wish = w.node(id).str(L::focus).trim_start_matches('#').to_string();
            if !l.s.shown {
                l.s.shown = true;
                if w.node(id).str(L::focused).is_empty() {
                    w.put(id, L::focused, wish.as_str());
                }
            }
            // Focus and scroll limits are only known after layout, and may change the look again.
            for _ in 0..3 {
                let inp = inputs(w, id, &l.s, size);
                if l.view.is_some() && !l.moving && !std::mem::take(&mut l.s.redo) && inp.same(&l.s.applied) {
                    break;
                }
                let focus = inp.focused.clone();
                self.build(w, id, &mut l, inp);
                let v = l.view.as_ref().expect("just built");
                let own: Vec<(String, Value)> = w.node(id).v(L::overrides).as_map().into_iter().flatten().filter(|o| ["scroll", "from"].iter().any(|f| *o.1.field(f) != Value::Nil)).map(|o| (o.0.clone(), o.1.clone())).collect();
                for (key, own) in own {
                    let Some(el) = v.dom.by_key(&key).map(|e| &v.dom.els[e]) else { continue };
                    let scrolled = matches!(own.field("scroll"), Value::Vec2(s) if *s != el.scroll);
                    let stale = matches!(own.field("from"), Value::Str(f) if **f != *el.bound());
                    if scrolled || stale {
                        edit(w, id, &key, |m| {
                            if scrolled {
                                m.insert("scroll".into(), el.scroll.into());
                            }
                            if stale {
                                m.remove("value");
                                m.remove("from");
                            }
                        });
                    }
                }
                // What was cleaned up is already on the screen.
                l.s.applied.overrides = w.node(id).v(L::overrides).clone();
                if !l.s.open.is_empty() && v.dom.by_key(&l.s.open).is_none_or(|e| !v.dom.els[e].shown) {
                    l.s.open.clear();
                }
                if !focus.is_empty() && v.dom.by_key(&focus).is_none_or(|e| !v.dom.els[e].focusable()) {
                    let can = |k: &str| v.dom.by_key(k).is_some_and(|e| v.dom.els[e].focusable());
                    let next = if focus != wish && can(&wish) { wish.clone() } else { String::new() };
                    if focus == wish && v.dom.by_key(&wish).is_none() {
                        let ids: Vec<&str> = v.dom.els.iter().filter_map(|e| e.id.as_deref()).collect();
                        w.log(Level::Warning, "ui", id, format!("focus: no element has the id `{wish}`.{}", hint(&wish, ids)));
                    }
                    w.put(id, L::focused, next);
                }
            }
            self.follow_caret(w, id, &mut l);
            self.tips(w, &mut l);
            self.report(w, id, &mut l);
        }
        let focus = w.node(id).str(L::focused).to_string();
        if focus != l.s.focus_told {
            l.s.focus_told = focus.clone();
            w.defer_emit(id, "focus_changed", vec![focus.into()]);
        }
        self.layers.insert(id, l);
    }

    /// Show the `title` of what the pointer or the focus rests on.
    fn tips(&self, w: &World, l: &mut Layer) {
        let Some(v) = &l.view else { return };
        let titled = |key: &str| v.dom.by_key(key).and_then(|e| v.dom.up(e, |x| x.attr("title").is_some_and(|t| !t.is_empty()))).filter(|e| v.dom.els[*e].shown);
        let quiet = !l.s.drag.key.is_empty() || !l.s.active.is_empty();
        let on = titled(&l.s.hover).or_else(|| titled(&l.s.applied.focused)).filter(|_| !quiet).map_or("", |e| &*v.dom.els[e].key);
        if l.s.rest.0 != on {
            l.s.rest = (on.to_string(), w.tick);
        }
        let wait = (0.5 * w.settings.tick_rate as f64) as u64;
        l.s.tip = if w.tick >= l.s.rest.1 + wait { l.s.rest.0.clone() } else { String::new() };
    }

    /// Log each problem once.
    fn report(&mut self, w: &mut World, id: NodeId, l: &mut Layer) {
        let Some(v) = &l.view else { return };
        let mut news: Vec<Diag> = self.pending.extract_if(.., |p| p.0 == id).map(|p| p.1).collect();
        news.extend(v.dom.problems.iter().cloned());
        let data = w.node(id).v(L::data).clone();
        for name in &v.dom.missing {
            let known: Vec<&str> = data.as_map().into_iter().flatten().map(|k| k.0.as_str()).collect();
            let m = format!("the markup uses `{name}`, which is not in the layer's `data`.{}", hint(name, known));
            news.push(Diag::warning(&v.doc.path, 0, m));
        }
        for d in news {
            let level = if d.level == "error" { Level::Error } else { Level::Warning };
            let place = if d.line > 0 { format!("{}:{}", d.file, d.line) } else { d.file };
            let m = format!("{place}: {}", d.message);
            if l.told.insert(m.clone()) {
                w.log(level, "ui", id, m);
            }
        }
    }

    /// Visible layers, topmost first.
    fn stack(&self, w: &World) -> Vec<NodeId> {
        let mut v: Vec<NodeId> = self.layers.iter().filter(|(id, l)| w.alive(**id) && l.view.is_some()).map(|l| *l.0).collect();
        v.sort_by_key(|id| std::cmp::Reverse((w.node(*id).i64(L::layer), *id)));
        v
    }

    /// Drawing commands of the visible layers, back to front. `TextEngine::begin_frame` must have
    /// been called once in this frame, before anything draws text.
    pub fn draw_lists(&mut self, w: &World) -> Vec<DrawList> {
        let mut out = vec![];
        for id in self.stack(w).into_iter().rev() {
            let l = &self.layers[&id];
            let Some(v) = &l.view else { continue };
            let images = &mut self.images;
            let mut image = |p: &str| natural(images, &*w.assets, p);
            let mut text = self.text.borrow_mut();
            let caret = l.focused().filter(|(v, e)| v.dom.els[*e].is_text_input()).map(|(v, el)| {
                let n = v.dom.els[el].value.as_str().len();
                let phase = (w.tick - l.s.blink.min(w.tick)) as f64 / w.settings.tick_rate as f64;
                paint::Caret { el, caret: l.s.caret.min(n), anchor: l.s.anchor.min(n), scroll: l.s.text_scroll, on: phase % 1.0 < 0.5 }
            });
            let cmds = paint::Painter::new(&v.dom, &mut text, self.scale, &mut image).run(&v.order, caret);
            out.push(DrawList { layer: w.node(id).i64(L::layer), cmds });
        }
        out
    }
}

impl Layer {
    fn focused(&self) -> Option<(&View, usize)> {
        let v = self.view.as_ref()?;
        Some((v, v.dom.by_key(&self.s.applied.focused)?))
    }
}

impl Module for Ui {
    fn name(&self) -> &'static str {
        "ui"
    }

    fn tick(&mut self, w: &mut World, phase: Phase, _dt: f64) {
        match phase {
            Phase::Input => self.input(w),
            Phase::Physics => {}
            Phase::Late => {
                let ids = w.of_type(L::ID);
                self.layers.retain(|id, _| ids.contains(id));
                for id in ids {
                    self.update(w, id);
                }
            }
        }
    }

    fn method(&mut self, w: &mut World, node: NodeId, method: &str, args: Args) -> Option<CallResult> {
        if w.get_node(node)?.ty != L::ID {
            return None;
        }
        self.call(w, node, method, args)
    }

    fn save(&self) -> Vec<u8> {
        let mut o = vec![];
        put_str(&mut o, &serde_json::to_string(&self.pointers).expect("pointer state"));
        o.extend((self.layers.len() as u32).to_le_bytes());
        for (id, l) in &self.layers {
            o.extend(id.0.to_le_bytes());
            let a = &l.s.applied;
            put_str(&mut o, &serde_json::to_string(&l.s).expect("layer state"));
            put_str(&mut o, &serde_json::to_string(&(&a.document, &a.stylesheets, &a.focused, &a.hovered, &a.active, &a.open_select, a.size)).expect("layer inputs"));
            a.data.encode(&mut o);
            a.overrides.encode(&mut o);
            o.push(l.view.is_some() as u8);
        }
        o
    }

    fn reset(&mut self, w: &World) {
        let _ = self.load(w, &[]);
    }

    fn load(&mut self, w: &World, data: &[u8]) -> Result<(), String> {
        fn read(r: &mut Reader) -> Option<(input::Pointers, Vec<(NodeId, State, bool)>)> {
            let p = serde_json::from_str(r.str()?).ok()?;
            let mut v = vec![];
            for _ in 0..r.u32()? {
                let id = NodeId(r.u64()?);
                let mut s: State = serde_json::from_str(r.str()?).ok()?;
                let (document, stylesheets, focused, hovered, active, open_select, size) = serde_json::from_str(r.str()?).ok()?;
                let (data, overrides) = (r.value()?, r.value()?);
                s.applied = Inputs { document, stylesheets, data, overrides, focused, hovered, active, open_select, size, more: s.more.clone() };
                v.push((id, s, r.u8()? != 0));
            }
            Some((p, v))
        }
        self.layers.clear();
        self.pointers = Default::default();
        if data.is_empty() {
            return Ok(());
        }
        let (pointers, layers) = read(&mut Reader::new(data)).ok_or("ui: damaged state in the snapshot")?;
        self.pointers = pointers;
        for (id, s, on) in layers {
            let mut l = Layer { s, ..Default::default() };
            if on {
                // The same look as when it was saved, so clicks and transitions go on from there.
                let inp = l.s.applied.clone();
                self.build(w, id, &mut l, inp);
            }
            self.layers.insert(id, l);
        }
        Ok(())
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// State as it was written before drags and drawings existed, by property number.
#[test]
fn older_snapshots_load() {
    let s: State = serde_json::from_str(r#"{"anims":{"a":{"transitions":{"76":{"from":{"Num":0.0},"to":{"Num":1.0},"start":3,"duration":0.2,"delay":0.0,"ease":{"Num":0.0}}},"animations":[]}},
        "hover":"a","active":"","open":"","caret":0,"anchor":0,"text_scroll":0.0,"blink":3,"shown":true,"focus_told":""}"#).unwrap();
    assert!(s.hover == "a" && s.anims.len() == 1 && s.drag.key.is_empty());
    assert_eq!(props::PROPS[76].name, "opacity");
    let p: Result<input::Pointers, _> = serde_json::from_str(r#"{"mouse":[1.0,2.0],"presses":{"mouse":{"layer":4,"key":"a","start":[1.0,2.0],"last":[1.0,2.0],"kind":"Click"}},"held":[],"repeat":null,"accept":null,"clipboard":""}"#);
    p.unwrap();
}
