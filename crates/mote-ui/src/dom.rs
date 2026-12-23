//! From markup, data and overrides to a tree of elements with matched rules and computed styles.
//!
//! The tree is rebuilt whenever something it depends on changes. Elements are recognised across
//! rebuilds by `key`: their id, or their place under the nearest ancestor with an id.

use crate::css::*;
use crate::expr::{truthy, Expr, Scope};
use crate::html::{self, Tpl};
use crate::props::{self, *};
use crate::value::*;
use crate::svg::Ring;
use crate::{layout::TextBox, Diag};
use mote_core::glam::{Affine2, Mat3, Vec2};
use mote_core::registry::suggest;
use mote_core::{AssetSource, Value};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

// ---------------------------------------------------------------- documents

#[derive(Clone, Copy, PartialEq)]
pub struct RuleRef {
    pub sheet: usize,
    pub rule: usize,
    pub selector: usize,
}

/// A parsed document with everything it includes.
#[derive(Default)]
pub struct Doc {
    pub path: String,
    body: Vec<Tpl>,
    body_attrs: Vec<(String, crate::expr::Template)>,
    components: BTreeMap<String, Vec<Tpl>>,
    pub sheets: Vec<Sheet>,
    /// Every file read, for hot reload.
    pub files: BTreeSet<String>,
    pub diags: Vec<Diag>,
    /// Rules by the most selective name of their subject: `#id`, `.class`, tag, `::part` or `*`.
    index: HashMap<String, Vec<RuleRef>>,
    /// Some rule has `:has()`, `:empty` or `@container`.
    looks_down: bool,
    asks_empty: bool,
    pub asks_size: bool,
}

const BUILT_IN: &str = "built-in styles";

impl Doc {
    pub fn load(assets: &dyn AssetSource, path: &str, extra: &[String]) -> Doc {
        let mut d = Doc { path: path.into(), ..Default::default() };
        d.sheets.push(parse_sheet(BUILT_IN, 1, include_str!("builtin.css"), &mut d.diags));
        let body = d.markup(assets, path, None, 0);
        d.body = body;
        for css in extra {
            d.sheet(assets, css, None, 0);
        }
        for (s, sheet) in d.sheets.iter().enumerate() {
            for (r, rule) in sheet.rules.iter().enumerate() {
                for (i, sel) in rule.selectors.iter().enumerate() {
                    let c = &sel.parts[0].1;
                    let key = match (sel.pseudo, &c.id, c.classes.first(), &c.tag) {
                        (Some(p), ..) => p.to_string(),
                        (_, Some(id), ..) => format!("#{id}"),
                        (_, _, Some(class), _) => format!(".{class}"),
                        (_, _, _, Some(tag)) if tag != "html" => tag.clone(),
                        _ => "*".into(),
                    };
                    d.index.entry(key).or_default().push(RuleRef { sheet: s, rule: r, selector: i });
                    for (_, c) in &sel.parts {
                        c.each(&mut |c| {
                            d.looks_down |= c.pseudos.iter().any(|p| matches!(p, Pseudo::Has(_)));
                            d.asks_empty |= c.pseudos.iter().any(|p| matches!(p, Pseudo::Empty));
                        });
                    }
                }
                d.asks_size |= !rule.containers.is_empty();
            }
        }
        d
    }

    fn read(&mut self, assets: &dyn AssetSource, path: &str, from: Option<(&str, u32)>) -> Option<(String, String)> {
        // Project paths first, then relative to the file that asks.
        let near = from.and_then(|f| f.0.rsplit_once('/')).map(|(dir, _)| format!("{dir}/{path}"));
        for p in std::iter::once(path.to_string()).chain(near) {
            if let Some(b) = assets.read(&p) {
                self.files.insert(p.clone());
                return match std::str::from_utf8(&b) {
                    Ok(t) => Some((p, t.into())),
                    Err(_) => {
                        self.diags.push(Diag::error(&p, 1, "not UTF-8 text".into()));
                        None
                    }
                };
            }
        }
        self.files.insert(path.into());
        let files = assets.list();
        let ext = path.rsplit('.').next().unwrap_or("");
        let hint = suggest(path, files.iter().map(String::as_str).filter(|f| f.ends_with(ext))).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        let (file, line) = from.unwrap_or((path, 1));
        self.diags.push(Diag::error(file, line, format!("file `{path}` not found.{hint}")));
        None
    }

    fn markup(&mut self, assets: &dyn AssetSource, path: &str, from: Option<(&str, u32)>, depth: u32) -> Vec<Tpl> {
        let Some((path, text)) = self.read(assets, path, from) else { return vec![] };
        let nodes = html::parse(&path, &text, &mut self.diags);
        let mut out = vec![];
        self.unwrap(assets, nodes, &mut out, depth);
        self.load_components(assets, &out, depth);
        out
    }

    /// Take styles out and drop the page scaffolding.
    fn unwrap(&mut self, assets: &dyn AssetSource, nodes: Vec<Tpl>, out: &mut Vec<Tpl>, depth: u32) {
        for mut n in nodes {
            match n.tag {
                "html" | "head" => self.unwrap(assets, n.children, out, depth),
                "body" => {
                    if depth == 0 {
                        self.body_attrs = std::mem::take(&mut n.attrs);
                    }
                    self.unwrap(assets, n.children, out, depth);
                }
                "title" | "meta" => {}
                "style" => {
                    let s = parse_sheet(&n.file, n.line, n.text.fixed().unwrap_or(""), &mut self.diags);
                    self.add_sheet(assets, s, &n.file, 0);
                }
                "link" => match n.attrs.iter().find(|a| a.0 == "href").and_then(|a| a.1.fixed()) {
                    Some(href) => self.sheet(assets, href, Some((&n.file, n.line)), 0),
                    None => self.diags.push(Diag::error(&n.file, n.line, "<link> needs href=\"file.css\"".into())),
                },
                _ => {
                    let mut kids = vec![];
                    self.unwrap(assets, std::mem::take(&mut n.children), &mut kids, depth);
                    n.children = kids;
                    out.push(n);
                }
            }
        }
    }

    fn sheet(&mut self, assets: &dyn AssetSource, path: &str, from: Option<(&str, u32)>, depth: u32) {
        if self.files.contains(path) || depth > 8 {
            return;
        }
        if let Some((path, text)) = self.read(assets, path, from) {
            let s = parse_sheet(&path, 1, &text, &mut self.diags);
            self.add_sheet(assets, s, &path, depth);
        }
    }
    fn add_sheet(&mut self, assets: &dyn AssetSource, s: Sheet, file: &str, depth: u32) {
        for (path, line) in &s.imports {
            self.sheet(assets, path, Some((file, *line)), depth + 1);
        }
        self.sheets.push(s);
    }

    fn load_components(&mut self, assets: &dyn AssetSource, nodes: &[Tpl], depth: u32) {
        for n in nodes {
            if matches!(n.tag, "component" | "include") {
                match n.attrs.iter().find(|a| a.0 == "src").and_then(|a| a.1.fixed()) {
                    None => self.diags.push(Diag::error(&n.file, n.line, format!("<{}> needs a fixed src=\"ui/part.html\"", n.tag))),
                    Some(src) if !self.components.contains_key(src) => {
                        // Entered first, so a component that contains itself loads once.
                        self.components.insert(src.into(), vec![]);
                        let c = self.markup(assets, src, Some((&n.file, n.line)), depth + 1);
                        self.components.insert(src.into(), c);
                    }
                    _ => {}
                }
            }
            self.load_components(assets, &n.children, depth);
        }
    }

    /// Every node of the markup and of the components it uses.
    pub fn templates<'a>(&'a self, f: &mut dyn FnMut(&'a Tpl)) {
        fn walk<'a>(v: &'a [Tpl], f: &mut dyn FnMut(&'a Tpl)) {
            for t in v {
                f(t);
                walk(&t.children, f);
            }
        }
        walk(&self.body, f);
        self.components.values().for_each(|c| walk(c, f));
    }
    pub fn body_attributes(&self) -> &[(String, crate::expr::Template)] {
        &self.body_attrs
    }

    pub fn keyframes(&self, name: &str) -> Option<&Rc<Keyframes>> {
        self.sheets.iter().rev().find_map(|s| s.keyframes.get(name))
    }
    pub fn rule(&self, r: RuleRef) -> (&Rule, &Selector) {
        let rule = &self.sheets[r.sheet].rules[r.rule];
        (rule, &rule.selectors[r.selector])
    }
}

// ---------------------------------------------------------------- elements

/// Computed values by property index, and custom properties.
#[derive(Debug, PartialEq)]
pub struct Style {
    pub v: Vec<Val>,
    pub vars: Rc<BTreeMap<Rc<str>, Rc<str>>>,
}

impl std::ops::Index<usize> for Style {
    type Output = Val;
    fn index(&self, p: usize) -> &Val {
        &self.v[p]
    }
}

impl Style {
    /// Always the same one, because caches go by the parent's address.
    pub fn initial() -> Rc<Style> {
        thread_local! { static INIT: Rc<Style> = Rc::new(Style { v: (*initial()).clone(), vars: Default::default() }); }
        INIT.with(Rc::clone)
    }
    pub fn kw(&self, p: usize) -> &'static str {
        match &self.v[p] {
            Val::Kw(k) => k,
            _ => "",
        }
    }
    pub fn is(&self, p: usize, k: &str) -> bool {
        self.v[p].is(k)
    }
    pub fn color(&self, p: usize) -> mote_core::glam::Vec4 {
        match &self.v[p] {
            Val::Color(c) => *c,
            Val::Kw("currentcolor") if p != COLOR => self.color(COLOR),
            _ => mote_core::glam::Vec4::ZERO,
        }
    }
    pub fn font_size(&self) -> f32 {
        self.v[FONT_SIZE].len(16.0).max(1.0)
    }
    /// Width of a border or outline side; none without a line style.
    pub fn line(&self, width: usize, style: usize) -> f32 {
        if self.is(style, "none") { 0.0 } else { self.v[width].len(0.0) }
    }
    pub fn borders(&self) -> [f32; 4] {
        [
            self.line(BORDER_TOP_WIDTH, BORDER_TOP_STYLE),
            self.line(BORDER_RIGHT_WIDTH, BORDER_RIGHT_STYLE),
            self.line(BORDER_BOTTOM_WIDTH, BORDER_BOTTOM_STYLE),
            self.line(BORDER_LEFT_WIDTH, BORDER_LEFT_STYLE),
        ]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn has(&self, p: Vec2) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.x + self.w && p.y < self.y + self.h
    }
    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn shrink(&self, t: f32, r: f32, b: f32, l: f32) -> Rect {
        Rect { x: self.x + l, y: self.y + t, w: (self.w - l - r).max(0.0), h: (self.h - t - b).max(0.0) }
    }
    pub fn vec4(&self) -> mote_core::glam::Vec4 {
        mote_core::glam::Vec4::new(self.x, self.y, self.w, self.h)
    }
}

pub struct El {
    /// Tag name, `#text`, or `::part` for generated parts.
    pub tag: &'static str,
    pub key: Rc<str>,
    pub id: Option<Rc<str>>,
    pub classes: Vec<Rc<str>>,
    pub attrs: Vec<(Rc<str>, String)>,
    pub text: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    prev: Option<usize>,
    position: (i32, i32),
    pub file: Rc<str>,
    pub line: u32,
    /// `style` attribute, then styles set at run time.
    pub inline: Vec<Decl>,
    pub state: u16,
    /// Current value of a control.
    pub value: Value,
    /// Filled part 0..1 of a range or progress; on its parts too.
    pub fraction: f32,
    /// Not shown whatever the styles say.
    pub hidden: bool,
    /// Values and labels of a select.
    pub options: Vec<(String, String)>,

    /// Declarations in the order they apply.
    matched: Vec<(RuleRef, usize)>,
    /// What `style` has to look at: this element, or something inside.
    mark: u8,
    /// Not displayed, or inside something that is not.
    off: bool,
    /// `open` as the markup has it.
    open: bool,
    /// The parent's style, and the one computed from it before transitions and animations.
    base: Option<(Rc<Style>, Rc<Style>)>,
    pub style: Rc<Style>,

    // Filled in by layout.
    pub shown: bool,
    /// Has a box of its own; inline text styling does not.
    pub boxed: bool,
    pub rect: Rect,
    /// From the element's place in the document to the screen: `xf`, then `proj`.
    pub xf: Affine2,
    pub proj: Option<Rc<Mat3>>,
    /// Nearest ancestor that cuts this element off.
    pub clip: Option<usize>,
    /// Nearest element with a `clip-path`, from here upwards.
    pub mask: Option<usize>,
    /// The dragged element, open dialog or other thing in front of everything that it is in:
    /// nothing around that cuts it off.
    pub top: Option<usize>,
    /// Where the player or a script has moved it, in pixels.
    pub offset: Vec2,
    /// Lines of a shape in units of its `<svg>`, and how exact they are.
    pub rings: Option<Rc<(Vec<Ring>, f32)>>,
    pub scroll: Vec2,
    pub scroll_max: Vec2,
    pub texts: Vec<TextBox>,
}

impl El {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| &*a.0 == name).map(|a| a.1.as_str())
    }
    pub fn kind(&self) -> &str {
        if self.tag == "input" { self.attr("type").unwrap_or("text") } else { self.tag }
    }
    pub fn disabled(&self) -> bool {
        self.state & DISABLED != 0
    }
    pub fn interactive(&self) -> bool {
        matches!(self.tag, "button" | "input" | "select" | "option" | "summary") || self.tabindex()
    }
    fn tabindex(&self) -> bool {
        self.attr("tabindex").is_some_and(|t| !t.starts_with('-'))
    }
    pub fn focusable(&self) -> bool {
        self.shown && !self.disabled() && self.interactive() && !self.attr("tabindex").is_some_and(|t| t.starts_with('-')) && self.style.is(VISIBILITY, "visible")
    }
    /// Value that the markup gives a control.
    pub fn bound(&self) -> &str {
        if matches!(self.tag, "details" | "dialog") {
            return if self.open { "open" } else { "" };
        }
        if self.kind() == "checkbox" { self.attr("checked").map_or("", |_| "checked") } else { self.attr("value").unwrap_or("") }
    }
    pub fn is_text_input(&self) -> bool {
        self.tag == "input" && self.kind() == "text"
    }
    /// How it can be dragged: `carry`, `move`, `none` (only reported), or not at all.
    pub fn drag(&self) -> Option<&str> {
        match self.attr("data-drag") {
            Some("" | "true") => Some("carry"),
            Some(m) => Some(m),
            None => self.attr("draggable").filter(|d| *d != "false").map(|_| "carry"),
        }
    }
    /// Replace the styles set at run time.
    fn set_styles(&mut self, styles: &Value) {
        self.inline.retain(|d| d.line != 0);
        for (n, v) in styles.as_map().into_iter().flatten() {
            if let Ok(d) = make_decl(n, v.as_str(), 0) {
                self.inline.push(d);
            }
        }
    }
    /// In front of what is written after it.
    pub fn lifted(s: &Style) -> bool {
        !s.is(POSITION, "static") || matches!(s[Z_INDEX], Val::Num(_)) || s[OPACITY].num() < 1.0 || !s.is(TRANSFORM, "none") || grouped(s)
    }
    pub fn to_screen(&self, p: Vec2) -> Vec2 {
        let q = self.xf.transform_point2(p);
        self.proj.as_ref().map_or(q, |m| {
            let v = **m * q.extend(1.0);
            v.truncate() / if v.z.abs() < 1e-6 { 1e-6 } else { v.z }
        })
    }
    /// A point of the screen in the coordinates of `rect`. None if the element is seen from the edge.
    pub fn to_local(&self, p: Vec2) -> Option<Vec2> {
        let q = match &self.proj {
            None => p,
            Some(m) if m.determinant().abs() < 1e-9 => return None,
            Some(m) => {
                let v = m.inverse() * p.extend(1.0);
                // Points behind the eye have no place on the plane.
                if (**m * (v / v.z)).z <= 0.0 {
                    return None;
                }
                v.truncate() / v.z
            }
        };
        (self.xf.matrix2.determinant().abs() > 1e-9).then(|| self.xf.inverse().transform_point2(q))
    }
}

impl El {
    fn new(tag: &'static str, key: Rc<str>, parent: Option<usize>, file: Rc<str>, line: u32) -> El {
        El {
            tag, key, id: None, classes: vec![], attrs: vec![], text: String::new(), parent, children: vec![], prev: None, position: (1, 1), file, line,
            inline: vec![], state: 0, value: Value::Nil, fraction: 0.0, hidden: false, options: vec![], matched: vec![], mark: SELF, off: false, open: false, base: None, style: Style::initial(),
            shown: false, boxed: false, rect: Rect::default(), xf: Affine2::IDENTITY, proj: None, clip: None, mask: None, top: None, offset: Vec2::ZERO, rings: None,
            scroll: Vec2::ZERO, scroll_max: Vec2::ZERO, texts: vec![],
        }
    }
}

/// Is it drawn as one picture before it is mixed with what is behind?
pub fn grouped(s: &Style) -> bool {
    !s.is(MIX_BLEND, "normal") || s.is(ISOLATION, "isolate") && s[OPACITY].num() < 1.0 || s[FILTER].items().iter().any(|f| matches!(f, Val::Func("blur" | "drop-shadow", _)))
}

/// Bits of `El::mark`.
const SELF: u8 = 1;
const BELOW: u8 = 2;

/// Everything a layer's look depends on. Compared to find out what to redo, and saved with the
/// game so that a restored layer continues exactly.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Inputs {
    pub document: String,
    pub stylesheets: Vec<String>,
    pub data: Value,
    pub overrides: Value,
    pub focused: String,
    /// Key of the element under the pointer.
    pub hovered: String,
    pub active: String,
    pub open_select: String,
    pub size: Vec2,
    pub more: More,
}

/// The part of [`Inputs`] that came later, so that older saved games still load.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct More {
    /// Key of the element that is dragged, how far, and the key of what it is over.
    pub drag: String,
    pub offset: Vec2,
    pub over: String,
    /// Key of the element whose `title` is shown.
    pub tip: String,
    /// The player wants little motion.
    pub still: bool,
}

/// Equality that does not walk through values which are one and the same.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Map(a), Value::Map(b)) => std::sync::Arc::ptr_eq(a, b) || a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.0 == b.0 && same(a.1, b.1)),
        (Value::List(a), Value::List(b)) => std::sync::Arc::ptr_eq(a, b) || a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same(a, b)),
        (a, b) => a == b,
    }
}

impl Inputs {
    /// Everything that is not `data`, `overrides`, or where the pointer and the focus are.
    pub fn same_page(&self, o: &Inputs) -> bool {
        self.document == o.document && self.stylesheets == o.stylesheets && self.size == o.size && self.more.still == o.more.still
    }
    pub fn same(&self, o: &Inputs) -> bool {
        self.same_page(o) && self.focused == o.focused && self.hovered == o.hovered && self.active == o.active && self.open_select == o.open_select && self.more == o.more
            && same(&self.overrides, &o.overrides) && same(&self.data, &o.data)
    }
}

/// Longhand values of a declaration, or why it is invalid.
type Parsed = Rc<Result<Vec<(usize, Val)>, String>>;
/// Parent style address and declarations that lead to a computed style.
type StyleKey = (usize, Vec<(usize, usize, usize)>);

#[derive(Default)]
pub struct Dom {
    pub els: Vec<El>,
    /// Elements by key.
    keys: HashMap<Rc<str>, usize>,
    pub missing: BTreeSet<String>,
    pub problems: Vec<Diag>,
    /// What to do again since the last layout, and for which elements: their own box changed,
    /// or a text's words did.
    pub work: Work,
    pub boxes: Vec<usize>,
    pub texts: Vec<usize>,
    /// Boxes appeared, went, or changed their kind.
    pub rebuilt: bool,
    /// Some element got another background or border image.
    pub pictures: bool,
    /// Number of elements from the markup; generated ones follow.
    written: usize,
    pub stale: bool,
    /// Elements with running transitions and animations.
    moving: Vec<usize>,
    /// The dragged element, and how far it is from its place.
    pub drag: Option<usize>,
    pub drag_offset: Vec2,
    /// The element whose `title` is shown.
    pub tip: Option<usize>,
    /// Computed styles by parent style and declarations: equal siblings share one.
    shared: HashMap<StyleKey, (Rc<Style>, Rc<Style>)>,
    late: HashMap<(Rc<str>, String), Parsed>,
    size: Vec2,
    still: bool,
    /// Room inside the elements with a `container-type`, by key, as `@container` saw it.
    rooms: BTreeMap<Rc<str>, Vec2>,
}

/// Names whose presence on an element has changed.
#[derive(Default, PartialEq)]
struct Names {
    state: u16,
    classes: Vec<Rc<str>>,
    attrs: Vec<Rc<str>>,
}

impl Names {
    fn in_compound(&self, c: &Compound) -> bool {
        c.classes.iter().any(|x| self.classes.iter().any(|y| **x == **y))
            || c.attrs.iter().any(|x| self.attrs.iter().any(|y| *x.0 == **y))
            || c.pseudos.iter().any(|p| matches!(p, Pseudo::State(s) if self.state & s != 0))
    }
}

/// What one list has and the other has not.
fn differing(a: &[Rc<str>], b: &[Rc<str>]) -> Vec<Rc<str>> {
    a.iter().filter(|x| !b.contains(x)).chain(b.iter().filter(|x| !a.contains(x))).cloned().collect()
}

/// Outcome of [`Dom::patch`] and [`Dom::absorb`].
#[derive(PartialEq)]
pub enum Fit {
    Done,
    /// The change is of another kind; build the elements to compare.
    Unknown,
    /// The elements themselves are other ones.
    Other,
}

impl Tree for Dom {
    fn parent(&self, e: usize) -> Option<usize> {
        self.els[e].parent
    }
    fn previous(&self, e: usize) -> Option<usize> {
        self.els[e].prev
    }
    fn position(&self, e: usize) -> (i32, i32) {
        self.els[e].position
    }
    fn tag(&self, e: usize) -> &str {
        self.els[e].tag
    }
    fn id(&self, e: usize) -> Option<&str> {
        self.els[e].id.as_deref()
    }
    fn has_class(&self, e: usize, class: &str) -> bool {
        self.els[e].classes.iter().any(|c| &**c == class)
    }
    fn attr(&self, e: usize, name: &str) -> Option<&str> {
        match name {
            "type" if self.els[e].tag == "input" => Some(self.els[e].kind()),
            "class" | "id" => self.els[e].attr(name),
            _ => self.els[e].attr(name),
        }
    }
    fn children(&self, e: usize) -> &[usize] {
        &self.els[e].children
    }
    fn state(&self, e: usize) -> u16 {
        self.els[e].state
    }
    fn is_empty(&self, e: usize) -> bool {
        self.els[e].children.iter().all(|c| self.els[*c].tag == "#text" && self.els[*c].text.trim().is_empty())
    }
}

struct Builder<'a> {
    doc: &'a Doc,
    inp: &'a Inputs,
    dom: Dom,
}

/// A slot's content: nodes written inside `<component>`, with the scope they were written in.
type Slot<'a> = Option<(&'a [Tpl], &'a Scope<'a>)>;

impl Dom {
    /// Create the elements, without styles.
    pub fn build(doc: &Doc, inp: &Inputs) -> Dom {
        let dom = Dom { size: inp.size, still: inp.more.still, rebuilt: true, ..Default::default() };
        let mut b = Builder { doc, inp, dom };
        let missing = RefCell::default();
        let scope = Scope { up: None, vars: vec![], data: &inp.data, missing: &missing };
        let file: Rc<str> = doc.path.as_str().into();
        let root = b.add("body", None, "body".into(), file, 1);
        b.attributes(root, &doc.body_attrs, &scope);
        for (i, t) in doc.body.iter().enumerate() {
            b.node(t, root, &scope, None, &i.to_string(), 0);
        }
        b.finish(root);
        if let Some(title) = b.dom.by_key(&inp.more.tip).and_then(|e| b.dom.els[e].attr("title").map(String::from)) {
            b.dom.tip = b.dom.by_key(&inp.more.tip);
            let tip = b.part(root, "::tooltip");
            b.text(tip, title, "0");
        }
        let mut dom = b.dom;
        dom.missing = missing.into_inner();
        dom.link();
        dom.written = dom.els.len();
        for (e, bits) in dom.states(inp) {
            dom.els[e].state |= bits;
        }
        (dom.drag, dom.drag_offset) = (dom.by_key(&inp.more.drag), inp.more.offset);
        dom
    }

    /// States that come from the pointer and the focus.
    fn states(&self, inp: &Inputs) -> BTreeMap<usize, u16> {
        let mut out: BTreeMap<usize, u16> = BTreeMap::new();
        for (key, bit, up) in [(&inp.hovered, HOVER, HOVER), (&inp.active, ACTIVE, ACTIVE), (&inp.focused, FOCUS | FOCUS_WITHIN, FOCUS_WITHIN)] {
            let mut bit = bit;
            for e in std::iter::successors(self.by_key(key), |e| self.els[*e].parent) {
                if !self.els[e].disabled() {
                    *out.entry(e).or_default() |= bit;
                }
                bit = up;
            }
        }
        if let Some(d) = self.by_key(&inp.more.drag) {
            *out.entry(d).or_default() |= DRAGGING;
            let over = self.by_key(&inp.more.over);
            for z in (0..self.els.len()).filter(|z| self.takes(*z, d)) {
                *out.entry(z).or_default() |= DROP_READY | if over == Some(z) { DROP_OVER } else { 0 };
            }
        }
        out
    }

    /// Can `d` be dropped on `zone`? Its `data-drop` is a selector, or empty for everything.
    pub fn takes(&self, zone: usize, d: usize) -> bool {
        let Some(s) = self.els[zone].attr("data-drop") else { return false };
        !self.els[zone].disabled() && !self.within(zone, d) && (s.trim().is_empty() || parse_selectors(s).is_ok_and(|s| s.iter().any(|s| s.matches(self, d))))
    }
    /// Is `e` the element `outer` or inside it?
    pub fn within(&self, e: usize, outer: usize) -> bool {
        std::iter::successors(Some(e), |e| self.els[*e].parent).any(|x| x == outer)
    }

    /// What the last tree of the same document knows about styles.
    pub fn inherit(&mut self, old: Dom) {
        if old.size == self.size && old.still == self.still && old.shared.len() < 4096 {
            self.shared = old.shared;
        }
        self.late = old.late;
        self.rooms = old.rooms;
    }

    /// Sibling links and `:nth-child` positions, counting written elements only.
    fn link(&mut self) {
        for p in 0..self.els.len() {
            let kids: Vec<usize> = self.els[p].children.iter().copied().filter(|c| !self.els[*c].tag.starts_with(['#', ':'])).collect();
            for (i, c) in kids.iter().enumerate() {
                self.els[*c].position = (i as i32 + 1, kids.len() as i32);
                self.els[*c].prev = i.checked_sub(1).map(|i| kids[i]);
            }
        }
    }

    pub fn by_key(&self, key: &str) -> Option<usize> {
        self.keys.get(key).copied()
    }
    /// Text inside an element and its descendants.
    pub fn text_of(&self, e: usize) -> String {
        let el = &self.els[e];
        if el.children.is_empty() {
            return el.text.clone();
        }
        el.children.iter().filter(|c| self.els[**c].tag != "::options").map(|c| self.text_of(*c)).collect()
    }
    /// The nearest element, from here upwards, that passes a test.
    pub fn up(&self, e: usize, f: impl Fn(&El) -> bool) -> Option<usize> {
        std::iter::successors(Some(e), |e| self.els[*e].parent).find(|e| f(&self.els[*e]))
    }

    pub fn select(&self, selector: &str) -> Result<Vec<usize>, String> {
        let s = parse_selectors(selector)?;
        Ok(self.order().into_iter().filter(|e| {
            let el = &self.els[*e];
            s.iter().any(|s| match s.pseudo {
                Some(p) => el.tag == p && el.parent.is_some_and(|p| s.matches(self, p)),
                None => !el.tag.starts_with(['#', ':']) && s.matches(self, *e),
            })
        }).collect())
    }

    /// Elements in document order.
    pub fn order(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.els.len());
        let mut stack = vec![0];
        while let Some(e) = stack.pop() {
            if e < self.els.len() {
                out.push(e);
                stack.extend(self.els[e].children.iter().rev());
            }
        }
        out
    }
}

impl<'a> Builder<'a> {
    fn add(&mut self, tag: &'static str, parent: Option<usize>, key: Rc<str>, file: Rc<str>, line: u32) -> usize {
        let i = self.dom.els.len();
        if let Some(p) = parent {
            self.dom.els[p].children.push(i);
        }
        self.dom.keys.insert(key.clone(), i);
        self.dom.els.push(El::new(tag, key, parent, file, line));
        i
    }

    fn part(&mut self, parent: usize, tag: &'static str) -> usize {
        let p = &self.dom.els[parent];
        let (key, file, line, fraction) = (format!("{}{tag}", p.key), p.file.clone(), p.line, p.fraction);
        let i = self.add(tag, Some(parent), key.into(), file, line);
        self.dom.els[i].fraction = fraction;
        i
    }

    fn text(&mut self, parent: usize, text: String, place: &str) -> usize {
        let p = &self.dom.els[parent];
        let (key, file, line) = (format!("{}>{place}", p.key), p.file.clone(), p.line);
        let i = self.add("#text", Some(parent), key.into(), file, line);
        self.dom.els[i].text = text;
        i
    }

    fn node<'s>(&mut self, t: &'s Tpl, parent: usize, scope: &'s Scope<'s>, slot: Slot<'s>, place: &str, depth: u32) {
        if let Some(r) = &t.repeat {
            let items: Vec<Value> = match r.list.eval(scope) {
                Value::List(l) => l.to_vec(),
                Value::Int(n) => (0..n.clamp(0, 10_000)).map(Value::Int).collect(),
                Value::Map(m) => m.iter().map(|(k, v)| BTreeMap::from([("key".to_string(), k.into()), ("value".to_string(), v.clone())]).into()).collect(),
                _ => vec![],
            };
            for (i, item) in items.into_iter().enumerate() {
                let mut vars = vec![(r.item.clone(), item)];
                if let Some(n) = &r.index {
                    vars.push((n.clone(), i.into()));
                }
                let inner = scope.child(vars);
                self.once(t, parent, &inner, slot, &format!("{place}.{i}"), depth);
            }
            return;
        }
        self.once(t, parent, scope, slot, place, depth);
    }

    fn once(&mut self, t: &Tpl, parent: usize, scope: &Scope, slot: Slot, place: &str, depth: u32) {
        if !t.show_if.as_ref().is_none_or(|c: &Expr| truthy(&c.eval(scope))) {
            return;
        }
        match t.tag {
            "#text" => {
                let i = self.text(parent, t.text.text(scope), place);
                self.dom.els[i].line = t.line;
                return;
            }
            "component" | "include" => {
                let src = t.attrs.iter().find(|a| a.0 == "src").and_then(|a| a.1.fixed()).unwrap_or("");
                let Some(body) = self.doc.components.get(src) else { return };
                if depth > 16 {
                    self.dom.problems.push(Diag::error(&t.file, t.line, format!("`{src}` contains itself")));
                    return;
                }
                let vars = t.attrs.iter().filter(|a| a.0 != "src").map(|(n, v)| (n.clone(), v.value(scope))).collect();
                // Only data and the attributes are visible inside, not the caller's loop variables.
                let inner = Scope { up: None, vars, data: scope.data, missing: scope.missing };
                for (i, c) in body.iter().enumerate() {
                    self.node(c, parent, &inner, Some((&t.children, scope)), &format!("{place}-{i}"), depth + 1);
                }
                return;
            }
            "slot" => {
                match slot {
                    Some((nodes, outer)) if !nodes.is_empty() => {
                        for (i, c) in nodes.iter().enumerate() {
                            self.node(c, parent, outer, None, &format!("{place}-{i}"), depth + 1);
                        }
                    }
                    _ => {
                        for (i, c) in t.children.iter().enumerate() {
                            self.node(c, parent, scope, slot, &format!("{place}-{i}"), depth);
                        }
                    }
                }
                return;
            }
            _ => {}
        }
        let id = t.attrs.iter().find(|a| a.0 == "id").map(|a| a.1.text(scope)).filter(|i| !i.is_empty());
        let mut key: Rc<str> = match &id {
            Some(id) => id.as_str().into(),
            None => format!("{}>{place}", self.dom.els[parent].key).into(),
        };
        if let Some(first) = self.dom.keys.get(&key) {
            let first = &self.dom.els[*first];
            self.dom.problems.push(Diag::warning(&t.file, t.line, format!("the id `{key}` is already used in {}:{}", first.file, first.line)));
            key = format!("{key}~{}", self.dom.els.len()).into();
        }
        let e = self.add(t.tag, Some(parent), key, t.file.clone(), t.line);
        self.attributes(e, &t.attrs, scope);
        // Options live in the drop-down part of their select.
        let inside = if t.tag == "select" { self.part(e, "::options") } else { e };
        for (i, c) in t.children.iter().enumerate() {
            self.node(c, inside, scope, slot, &i.to_string(), depth);
        }
        self.finish(e);
    }

    fn attributes(&mut self, e: usize, attrs: &[(String, crate::expr::Template)], scope: &Scope) {
        let mut set: Vec<(Rc<str>, String)> = vec![];
        for (n, v) in attrs {
            let text = match v.fixed() {
                Some(t) => t.to_string(),
                None => match v.value(scope) {
                    // `disabled="{{!ready}}"`: false leaves the attribute out.
                    Value::Nil | Value::Bool(false) => continue,
                    Value::Bool(true) => String::new(),
                    v => crate::expr::show(&v),
                },
            };
            set.push((n.as_str().into(), text));
        }
        let own = self.own(e);
        for (n, v) in own.field("attributes").as_map().into_iter().flatten() {
            set.retain(|a| *a.0 != **n);
            if *v != Value::Nil {
                set.push((n.as_str().into(), v.as_str().into()));
            }
        }
        let el = &mut self.dom.els[e];
        for (n, v) in &set {
            match &**n {
                "id" if !v.is_empty() => el.id = Some(v.as_str().into()),
                "class" => el.classes = v.split_whitespace().map(Rc::from).collect(),
                "disabled" => el.state |= DISABLED,
                "hidden" => el.hidden = true,
                "style" => el.inline = inline(v, &el.file, el.line, &mut self.dom.problems),
                _ => {}
            }
        }
        el.attrs = set;
        if el.state & DISABLED == 0 && el.interactive() {
            el.state |= ENABLED;
        }
        for (n, on) in own.field("classes").as_map().into_iter().flatten() {
            el.classes.retain(|c| **c != **n);
            if on.as_bool() {
                el.classes.push(n.as_str().into());
            }
        }
        // Looks of a shape written as attributes give way to every rule.
        if html::is_shape(el.tag) || el.tag == "svg" {
            for (n, v) in &el.attrs {
                if html::LOOKS.contains(&&**n) {
                    match make_decl(n, v, 0) {
                        Ok(d) => el.inline.push(Decl { weak: true, line: el.line, ..d }),
                        Err(m) => self.dom.problems.push(Diag::warning(&el.file, el.line, m)),
                    }
                }
            }
        }
        if let Some(zone) = el.attr("data-drop").filter(|z| !z.trim().is_empty()) {
            if let Err(m) = parse_selectors(zone) {
                self.dom.problems.push(Diag::warning(&el.file, el.line, format!("data-drop: {m}")));
            }
        }
        if let Some(m) = el.drag().filter(|m| !matches!(*m, "carry" | "move" | "none")) {
            self.dom.problems.push(Diag::warning(&el.file, el.line, format!("data-drag=\"{m}\": write carry, move or none")));
        }
        el.set_styles(own.field("styles"));
        if let Value::Vec2(o) = own.field("offset") {
            el.offset = *o;
        }
    }

    /// Run-time overrides of an element.
    fn own(&self, e: usize) -> Value {
        self.inp.overrides.field(&self.dom.els[e].key).clone()
    }

    /// Text override, control values and generated parts, once the children exist.
    fn finish(&mut self, e: usize) {
        let own = self.own(e);
        if let Value::Str(t) = own.field("text") {
            // Everything after the element is inside it.
            for c in self.dom.els.drain(e + 1..) {
                self.dom.keys.remove(&c.key);
            }
            self.dom.els[e].children.clear();
            self.text(e, t.to_string(), "text");
        }
        if let Value::Vec2(s) = own.field("scroll") {
            self.dom.els[e].scroll = *s;
        }
        self.dom.els[e].open = self.dom.els[e].attr("open").is_some();
        let el = &self.dom.els[e];
        // What the player entered counts until the markup's own value changes.
        let stale = own.field("from").as_str() != el.bound() && *own.field("from") != Value::Nil;
        let set = if stale { Value::Nil } else { own.field("value").clone() };
        let number = |n: &str, or: f64| el.attr(n).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(or);
        let kind = el.kind().to_string();
        match (el.tag, kind.as_str()) {
            ("details" | "dialog", _) => {
                let on = if set == Value::Nil { el.open } else { set.as_bool() };
                let dialog = el.tag == "dialog";
                let el = &mut self.dom.els[e];
                el.value = on.into();
                el.attrs.retain(|a| &*a.0 != "open");
                if on {
                    el.attrs.push(("open".into(), String::new()));
                }
                if dialog {
                    el.hidden |= !on;
                    self.part(e, "::backdrop");
                } else if !on {
                    for c in el.children.clone() {
                        self.dom.els[c].hidden |= self.dom.els[c].tag != "summary";
                    }
                }
            }
            ("input", "checkbox") => {
                let on = if set == Value::Nil { el.attr("checked").is_some() } else { set.as_bool() };
                let el = &mut self.dom.els[e];
                el.value = on.into();
                el.state |= if on { CHECKED } else { 0 };
                self.part(e, "::mark");
            }
            ("input", "range") => {
                let (lo, hi) = (number("min", 0.0), number("max", 100.0));
                let v = if set == Value::Nil { number("value", (lo + hi) / 2.0) } else { set.as_f64() };
                let v = v.min(hi).max(lo);
                let el = &mut self.dom.els[e];
                el.value = v.into();
                el.fraction = if hi > lo { ((v - lo) / (hi - lo)) as f32 } else { 0.0 };
                let bar = self.part(e, "::value");
                self.width(bar);
                self.part(e, "::thumb");
            }
            ("input", kind) => {
                if kind != "text" {
                    let m = format!("input type `{kind}` does not exist here; there are text, range and checkbox");
                    self.dom.problems.push(Diag::error(&el.file.clone(), el.line, m));
                }
                let v = if set == Value::Nil { el.attr("value").unwrap_or("").to_string() } else { crate::expr::show(&set) };
                let hint = el.attr("placeholder").unwrap_or("").to_string();
                self.dom.els[e].value = v.as_str().into();
                if v.is_empty() && !hint.is_empty() {
                    let p = self.part(e, "::placeholder");
                    self.text(p, hint, "0");
                } else {
                    self.text(e, v, "0");
                }
                self.part(e, "::selection");
                let s = self.dom.els.len() - 1;
                self.dom.els[s].hidden = true;
            }
            ("progress", _) => {
                let max = number("max", 1.0);
                let v = number("value", 0.0);
                let el = &mut self.dom.els[e];
                el.value = v.into();
                el.fraction = if max > 0.0 { (v / max).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let bar = self.part(e, "::value");
                self.width(bar);
            }
            ("select", _) => {
                let list = self.dom.els[e].children[0];
                let mut options = vec![];
                let mut first = None;
                for o in self.dom.els[list].children.clone() {
                    if self.dom.els[o].tag == "option" {
                        let label = self.dom.text_of(o).trim().to_string();
                        let v = self.dom.els[o].attr("value").map(String::from).unwrap_or_else(|| label.clone());
                        if self.dom.els[o].attr("selected").is_some() {
                            first.get_or_insert(v.clone());
                        }
                        self.dom.els[o].value = v.as_str().into();
                        options.push((v, label));
                    }
                }
                let v = match set {
                    Value::Nil => self.dom.els[e].attr("value").map(String::from).or(first).or(options.first().map(|o| o.0.clone())).unwrap_or_default(),
                    v => crate::expr::show(&v),
                };
                for o in self.dom.els[list].children.clone() {
                    if self.dom.els[o].value.as_str() == v {
                        self.dom.els[o].state |= CHECKED;
                    }
                }
                let label = options.iter().find(|o| o.0 == v).map(|o| o.1.clone()).unwrap_or_default();
                let open = *self.dom.els[e].key == *self.inp.open_select;
                self.dom.els[list].hidden = !open;
                let el = &mut self.dom.els[e];
                el.value = v.into();
                el.options = options;
                let shown = self.part(e, "::value");
                self.text(shown, label, "0");
                let arrow = self.part(e, "::arrow");
                self.text(arrow, "▾".into(), "0");
                // Label first, drop-down last.
                self.dom.els[e].children.rotate_left(1);
            }
            _ => {}
        }
    }

    fn width(&mut self, part: usize) {
        let f = self.dom.els[part].fraction;
        let v = Val::Len(Len { pct: f, ..Default::default() });
        self.dom.els[part].inline.push(Decl { name: "width".into(), what: What::Set(Rc::new(vec![(WIDTH, v)])), important: false, weak: false, line: 0 });
    }
}

// ---------------------------------------------------------------- cascade

/// Progress of transitions and animations of one element.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Anim {
    /// By property index.
    transitions: BTreeMap<usize, Transition>,
    animations: Vec<Running>,
    /// Style without transitions and animations, to notice changes. Rebuilt after loading.
    #[serde(skip)]
    last: Option<Rc<Style>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Transition {
    from: Val,
    to: Val,
    start: u64,
    duration: f32,
    delay: f32,
    ease: Val,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Running {
    name: String,
    start: u64,
    /// Ticks played when it was paused.
    held: Option<u64>,
}

/// Tick count and length for animations.
#[derive(Clone, Copy)]
pub struct Time {
    pub tick: u64,
    pub dt: f64,
}

/// Where a declaration came from, for inspection.
pub struct Origin<'a> {
    pub decl: &'a Decl,
    pub file: Rc<str>,
    pub line: u32,
    pub selector: Rc<str>,
}

impl Dom {
    /// Find the rules of every element and add `::before` and `::after`.
    pub fn cascade(&mut self, doc: &Doc) {
        let generated: Vec<&'static str> = ["::before", "::after"].into_iter().filter(|p| doc.index.contains_key(*p)).collect();
        for e in 0..self.els.len() {
            if self.els[e].tag == "#text" {
                continue;
            }
            self.els[e].matched = self.match_rules(doc, e);
            if !self.generates(e) {
                continue;
            }
            for tag in &generated {
                let m = self.match_part(doc, tag, e);
                if m.is_empty() {
                    continue;
                }
                let i = self.els.len();
                let p = &self.els[e];
                let mut part = El::new(tag, format!("{}{tag}", p.key).into(), Some(e), p.file.clone(), p.line);
                (part.matched, part.style, part.position) = (m, p.style.clone(), (0, 0));
                self.keys.insert(part.key.clone(), i);
                self.els.push(part);
                let at = if *tag == "::before" { 0 } else { self.els[e].children.len() };
                self.els[e].children.insert(at, i);
            }
        }
    }

    /// Can it have `::before` and `::after`?
    fn generates(&self, e: usize) -> bool {
        !self.els[e].tag.starts_with([':', '#']) && !matches!(self.els[e].tag, "input" | "img" | "br" | "progress" | "svg") && !html::is_shape(self.els[e].tag)
    }

    fn match_rules(&self, doc: &Doc, e: usize) -> Vec<(RuleRef, usize)> {
        let el = &self.els[e];
        if el.tag.starts_with(':') {
            return el.parent.map(|p| self.match_part(doc, el.tag, p)).unwrap_or_default();
        }
        let mut found = vec![];
        let mut look = |key: &str| {
            if let Some(v) = doc.index.get(key) {
                found.extend(v.iter().copied().filter(|r| doc.rule(*r).1.matches(self, e)));
            }
        };
        look("*");
        look(el.tag);
        el.classes.iter().for_each(|c| look(&format!(".{c}")));
        if let Some(id) = &el.id {
            look(&format!("#{id}"));
        }
        self.sort(doc, found, e)
    }
    fn match_part(&self, doc: &Doc, tag: &str, parent: usize) -> Vec<(RuleRef, usize)> {
        let found = doc.index.get(tag).map(|v| v.iter().copied().filter(|r| doc.rule(*r).1.matches(self, parent)).collect()).unwrap_or_default();
        self.sort(doc, found, parent)
    }

    /// Room in the nearest container around an element.
    fn room(&self, e: usize, name: Option<&str>) -> Option<Vec2> {
        std::iter::successors(self.els[e].parent, |p| self.els[*p].parent).find_map(|p| {
            let el = &self.els[p];
            self.rooms.get(&el.key).filter(|_| name.is_none_or(|n| el.style[CONTAINER_NAME].str() == n)).copied()
        })
    }

    /// Single declarations in cascade order: built-in, normal, then important ones.
    fn sort(&self, doc: &Doc, mut found: Vec<RuleRef>, e: usize) -> Vec<(RuleRef, usize)> {
        found.retain(|r| {
            let rule = doc.rule(*r).0;
            rule.media.iter().all(|m| m.matches(self.size.x, self.size.y, self.still)) && rule.containers.iter().all(|(n, m)| self.room(e, n.as_deref()).is_some_and(|r| m.matches(r.x, r.y, self.still)))
        });
        found.sort_by_key(|r| (r.sheet > 0, doc.rule(*r).1.specificity, r.sheet, r.rule));
        // One rule can match through several selectors; the strongest one counts.
        let mut seen: Vec<(usize, usize)> = vec![];
        for i in (0..found.len()).rev() {
            let k = (found[i].sheet, found[i].rule);
            if seen.contains(&k) {
                found.remove(i);
            } else {
                seen.push(k);
            }
        }
        let mut out = vec![];
        for important in [false, true] {
            for r in &found {
                out.extend(doc.rule(*r).0.decls.iter().enumerate().filter(|d| d.1.important == important).map(|d| (*r, d.0)));
            }
        }
        out
    }

    /// Declarations of an element in the order they apply, with their origin.
    pub fn declarations<'a>(&'a self, doc: &'a Doc, e: usize) -> Vec<Origin<'a>> {
        let el = &self.els[e];
        let mut rules: Vec<Origin> = el.matched.iter().map(|(r, d)| {
            let (rule, sel) = doc.rule(*r);
            Origin { decl: &rule.decls[*d], file: rule.file.clone(), line: rule.decls[*d].line, selector: sel.text.clone() }
        }).collect();
        // Inline styles beat normal rules; important rules beat normal inline styles.
        let split = rules.iter().position(|o| o.decl.important).unwrap_or(rules.len());
        let own = |important: bool, weak: bool| el.inline.iter().filter(move |d| d.important == important && d.weak == weak).map(move |d| {
            let set = d.line == 0;
            Origin { decl: d, file: if set { "run time".into() } else { el.file.clone() }, line: if set { 0 } else { el.line }, selector: if set { "set_style" } else if weak { "attribute" } else { "style attribute" }.into() }
        });
        let tail = rules.split_off(split);
        rules.extend(own(false, false));
        rules.extend(tail);
        rules.extend(own(true, false));
        own(false, true).chain(rules).collect()
    }

    /// Longhand values of a declaration, with variables filled in.
    fn resolve(&mut self, d: &Decl, vars: &BTreeMap<Rc<str>, Rc<str>>, file: &str) -> Option<Parsed> {
        match &d.what {
            What::Var(_) => None,
            What::Set(v) => Some(Rc::new(Ok((**v).clone()))),
            What::Late(t) => {
                let r = match substitute(t, vars, 0) {
                    Ok(text) => self.late.entry((d.name.clone(), text)).or_insert_with_key(|(n, t)| Rc::new(props::parse(n, t))).clone(),
                    Err(e) => Rc::new(Err(format!("{}: {e}", d.name))),
                };
                if let Err(e) = &*r {
                    let p = Diag::warning(file, d.line, e.clone());
                    if !self.problems.contains(&p) {
                        self.problems.push(p);
                    }
                }
                Some(r)
            }
        }
    }

    fn compute(&mut self, doc: &Doc, e: usize, parent: &Rc<Style>, rem: f32) -> Rc<Style> {
        if let Some((_, s)) = self.els[e].base.as_ref().filter(|b| Rc::ptr_eq(&b.0, parent)) {
            return s.clone();
        }
        let plain = self.els[e].inline.is_empty();
        let key = (Rc::as_ptr(parent) as usize, self.els[e].matched.iter().map(|(r, d)| (r.sheet, r.rule, *d)).collect::<Vec<_>>());
        if plain {
            if let Some((_, s)) = self.shared.get(&key) {
                return s.clone();
            }
        }
        let decls: Vec<(Decl, Rc<str>)> = self.declarations(doc, e).into_iter().map(|o| (o.decl.clone(), o.file)).collect();
        let mut vars = parent.vars.clone();
        for (d, _) in &decls {
            if let What::Var(t) = &d.what {
                Rc::make_mut(&mut vars).insert(d.name.clone(), t.clone());
            }
        }
        let init = initial();
        let mut v: Vec<Val> = PROPS.iter().enumerate().map(|(i, p)| if p.inherited { parent.v[i].clone() } else { init[i].clone() }).collect();
        let mut set = vec![false; v.len()];
        for (d, file) in &decls {
            let Some(r) = self.resolve(d, &vars, file) else { continue };
            for (p, val) in r.as_ref().as_ref().into_iter().flatten() {
                v[*p] = match val {
                    Val::Kw("inherit") => parent.v[*p].clone(),
                    Val::Kw("unset") if PROPS[*p].inherited => parent.v[*p].clone(),
                    Val::Kw("initial" | "unset") => init[*p].clone(),
                    val => val.clone(),
                };
                set[*p] = true;
            }
        }
        let mut u = Units { em: parent.font_size(), rem, vw: self.size.x, vh: self.size.y };
        if set[FONT_SIZE] {
            // Percentages of the font size mean the parent's.
            v[FONT_SIZE] = Val::px(v[FONT_SIZE].compute(u).len(u.em).max(1.0));
        }
        u.em = v[FONT_SIZE].len(0.0);
        if v[COLOR].is("currentcolor") {
            v[COLOR] = parent.v[COLOR].clone();
        }
        for p in (0..v.len()).filter(|p| set[*p] && *p != FONT_SIZE) {
            v[p] = v[p].compute(u);
        }
        let s = Rc::new(Style { v, vars });
        if plain {
            // The parent is kept alive with the entry, so its address stays unique.
            self.shared.insert(key, (parent.clone(), s.clone()));
        }
        s
    }

    fn mark(&mut self, e: usize) {
        self.els[e].mark |= SELF;
        let mut up = self.els[e].parent;
        while let Some(p) = up.filter(|p| self.els[*p].mark & BELOW == 0) {
            self.els[p].mark |= BELOW;
            up = self.els[p].parent;
        }
    }

    /// Compute the styles of new and marked elements, starting and advancing transitions and
    /// animations. Returns true while something is still moving.
    pub fn style(&mut self, doc: &Doc, anims: &mut BTreeMap<String, Anim>, time: Time) -> bool {
        if self.shared.len() > 4096 {
            self.shared.clear();
        }
        for e in std::mem::take(&mut self.moving) {
            self.mark(e);
        }
        let mut alive = BTreeSet::new();
        let all = self.rebuilt;
        // Element, its parent's style, and whether that is another one than before.
        let mut stack = vec![(0usize, Style::initial(), all)];
        while let Some((e, parent, moved)) = stack.pop() {
            let mark = std::mem::take(&mut self.els[e].mark);
            if self.els[e].tag == "#text" {
                self.els[e].style = parent;
                continue;
            }
            if !moved && mark & SELF == 0 {
                if mark & BELOW != 0 {
                    let s = self.els[e].style.clone();
                    stack.extend(self.els[e].children.iter().map(|c| (*c, s.clone(), false)));
                }
                continue;
            }
            // Percentages and `rem` go by the root, whose change makes every style new.
            let rem = if e == 0 { 16.0 } else { self.els[0].style.font_size() };
            let base = self.compute(doc, e, &parent, rem);
            self.els[e].base = Some((parent.clone(), base.clone()));
            let off = self.els[e].hidden || base.is(DISPLAY, "none") || self.els[e].parent.is_some_and(|p| self.els[p].off);
            self.els[e].off = off;
            let mut s = base.clone();
            let has = !anims.is_empty() && anims.contains_key(&*self.els[e].key);
            if off {
                // Elements that are hidden start afresh when they come back.
                if has {
                    anims.remove(&*self.els[e].key);
                }
            } else {
                let lasts = |p: usize| base[p].items().iter().any(|d| d.num() > 0.0);
                if has || lasts(TRANSITION_DURATION) || !base[ANIMATION_NAME].items().is_empty() {
                    let key = self.els[e].key.to_string();
                    let mut a = anims.remove(&key).unwrap_or_default();
                    let (style, m) = self.animate(doc, e, &base, &mut a, time, rem);
                    s = style;
                    if m {
                        self.moving.push(e);
                    }
                    if all {
                        alive.insert(key.clone());
                    }
                    anims.insert(key, a);
                }
            }
            if self.els[e].tag == "::before" || self.els[e].tag == "::after" {
                let text = if let Val::Str(t) = &s[CONTENT] { Some(t.to_string()) } else { None };
                let el = &mut self.els[e];
                self.rebuilt |= el.hidden != text.is_none() || text.as_ref().is_some_and(|t| *t != el.text);
                el.hidden = text.is_none();
                el.text = text.unwrap_or_default();
            }
            let old = std::mem::replace(&mut self.els[e].style, s.clone());
            let changed = !Rc::ptr_eq(&old, &s);
            if changed && !self.rebuilt {
                self.compare(e, &old, &s);
            }
            if changed || moved || mark & BELOW != 0 {
                stack.extend(self.els[e].children.iter().map(|c| (*c, s.clone(), changed || moved)));
            }
        }
        if all {
            anims.retain(|k, _| alive.contains(k));
        }
        !self.moving.is_empty()
    }

    /// Note what a change of style means for the layout.
    fn compare(&mut self, e: usize, old: &Style, new: &Style) {
        let inline = new.is(DISPLAY, "inline");
        for (p, _) in old.v.iter().zip(&new.v).enumerate().filter(|(_, (a, b))| a != b) {
            let toggled = old[p].is("none") != new[p].is("none");
            let mut w = work(p);
            let mut own = false;
            match p {
                // Inline elements with a transform or background image become boxes, and a
                // transform places absolute elements inside.
                TRANSFORM if toggled => self.rebuilt |= inline || self.holds_absolute(e),
                BACKGROUND_IMAGE if toggled && inline => self.rebuilt = true,
                BACKGROUND_IMAGE | BORDER_IMAGE_SOURCE => self.pictures = true,
                CLIP_PATH if toggled => w = Work::Move,
                TOP..=LEFT => own = old[p].is("auto") == new[p].is("auto"),
                WIDTH..=BORDER_LEFT_STYLE | FLEX_DIRECTION..=FLEX_BASIS | ALIGN_ITEMS..=GRID_ROW_END => own = true,
                _ => {}
            }
            if w == Work::Layout {
                if own && !inline {
                    if self.boxes.last() != Some(&e) {
                        self.boxes.push(e);
                    }
                } else {
                    self.rebuilt = true;
                }
            }
            self.work = if w > self.work { w } else { self.work };
        }
        if El::lifted(old) != El::lifted(new) && self.work < Work::Order {
            self.work = Work::Order;
        }
    }
    fn holds_absolute(&self, e: usize) -> bool {
        self.els[e].children.iter().any(|c| self.els[*c].tag != "#text" && self.els[*c].style.is(POSITION, "absolute") || self.holds_absolute(*c))
    }

    /// Take over the difference between two inputs without building the elements again.
    pub fn patch(&mut self, doc: &Doc, old: &Inputs, new: &Inputs) -> Fit {
        if !same(&old.data, &new.data) || old.open_select != new.open_select || old.more.tip != new.more.tip {
            return Fit::Unknown;
        }
        // Overrides that differ, by element. All are looked at before any is applied.
        let none = BTreeMap::new();
        let (a, b) = (old.overrides.as_map().unwrap_or(&none), new.overrides.as_map().unwrap_or(&none));
        let mut todo: Vec<(usize, &Value, &Value)> = vec![];
        if !same(&old.overrides, &new.overrides) {
            for (k, x) in a.iter().chain(b.iter().filter(|b| !a.contains_key(b.0))) {
                let (was, now) = (if a.contains_key(k) { x } else { &Value::Nil }, b.get(k).unwrap_or(&Value::Nil));
                let Some(e) = self.by_key(k).filter(|_| !same(was, now)) else { continue };
                let fields = was.as_map().into_iter().chain(now.as_map()).flatten().map(|f| f.0.as_str());
                for f in fields.filter(|f| !same(was.field(f), now.field(f))) {
                    let fine = match f {
                        "styles" | "scroll" | "offset" | "classes" => true,
                        "text" => !doc.asks_empty && *now.field(f) != Value::Nil && self.els[e].tag != "option" && self.only_text(e).is_some(),
                        _ => false,
                    };
                    if !fine {
                        return Fit::Unknown;
                    }
                }
                todo.push((e, was, now));
            }
        }
        let mut names: BTreeMap<usize, Names> = BTreeMap::new();
        for (e, was, now) in todo {
            if !same(was.field("styles"), now.field("styles")) {
                self.els[e].set_styles(now.field("styles"));
                self.els[e].base = None;
                self.mark(e);
            }
            if let Value::Vec2(s) = now.field("scroll") {
                if self.els[e].scroll != *s {
                    self.scroll(e, *s);
                }
            }
            let offset = if let Value::Vec2(o) = now.field("offset") { *o } else { Vec2::ZERO };
            if self.els[e].offset != offset {
                self.els[e].offset = offset;
                self.work = self.work.max(Work::Move);
            }
            if let (Value::Str(t), Some(c)) = (now.field("text"), self.only_text(e)) {
                if self.els[c].text != **t {
                    self.els[c].text = t.to_string();
                    self.texts.push(c);
                    self.work = Work::Layout;
                }
            }
            if !same(was.field("classes"), now.field("classes")) {
                let el = &mut self.els[e];
                let mut list: Vec<Rc<str>> = el.attr("class").unwrap_or("").split_whitespace().map(Rc::from).collect();
                for (n, on) in now.field("classes").as_map().into_iter().flatten() {
                    list.retain(|c| **c != **n);
                    if on.as_bool() {
                        list.push(n.as_str().into());
                    }
                }
                let before = std::mem::replace(&mut el.classes, list);
                names.entry(e).or_default().classes = differing(&before, &el.classes);
            }
        }
        if old.hovered != new.hovered || old.active != new.active || old.focused != new.focused || old.more.drag != new.more.drag || old.more.over != new.more.over {
            const POINTED: u16 = HOVER | ACTIVE | FOCUS | FOCUS_WITHIN | DRAGGING | DROP_READY | DROP_OVER;
            let mut now = self.states(new);
            for e in 0..self.els.len() {
                let bits = self.els[e].state;
                let want = bits & !POINTED | now.remove(&e).unwrap_or(0);
                if bits != want {
                    self.els[e].state = want;
                    names.entry(e).or_default().state = bits ^ want;
                }
            }
        }
        self.follow_drag(new);
        if self.rematch(doc, names) { Fit::Done } else { Fit::Other }
    }

    pub fn scroll(&mut self, e: usize, to: Vec2) {
        self.els[e].scroll = to;
        self.boxes.push(e);
        self.work = Work::Layout;
    }

    fn follow_drag(&mut self, new: &Inputs) {
        let drag = self.by_key(&new.more.drag);
        if drag != self.drag {
            self.work = self.work.max(Work::Order);
        } else if drag.is_some() && self.drag_offset != new.more.offset {
            self.work = self.work.max(Work::Move);
        }
        (self.drag, self.drag_offset) = (drag, new.more.offset);
    }

    /// The text inside an element that has nothing else.
    fn only_text(&self, e: usize) -> Option<usize> {
        let mut c = self.els[e].children.iter().filter(|c| !matches!(self.els[**c].tag, "::before" | "::after"));
        c.next().copied().filter(|t| self.els[*t].tag == "#text" && c.next().is_none())
    }

    /// Take over what differs in newly built elements, if they are the same ones.
    pub fn absorb(&mut self, doc: &Doc, new: &mut Dom, inp: &Inputs) -> Fit {
        let n = new.els.len();
        let alike = |a: &El, b: &El| a.tag == b.tag && a.parent == b.parent && (a.key == b.key || a.tag == "#text") && a.hidden == b.hidden && a.options == b.options;
        if n != self.written || !self.els[..n].iter().zip(&new.els).all(|(a, b)| alike(a, b)) {
            return Fit::Other;
        }
        if doc.asks_empty && (0..n).any(|e| self.els[e].tag == "#text" && self.els[e].text.trim().is_empty() != new.els[e].text.trim().is_empty()) {
            return Fit::Other;
        }
        let mut names: BTreeMap<usize, Names> = BTreeMap::new();
        for (e, b) in new.els.iter_mut().enumerate() {
            let a = &mut self.els[e];
            let mut restyle = false;
            if a.tag == "#text" {
                if a.text != b.text {
                    a.text = std::mem::take(&mut b.text);
                    self.texts.push(e);
                    self.work = Work::Layout;
                }
                continue;
            }
            let classes = differing(&a.classes, &b.classes);
            let mut attrs: Vec<Rc<str>> = vec![];
            if a.attrs != b.attrs {
                attrs = a.attrs.iter().filter(|x| !b.attrs.contains(x)).chain(b.attrs.iter().filter(|x| !a.attrs.contains(x))).map(|x| x.0.clone()).collect();
                if html::is_shape(a.tag) {
                    a.rings = None;
                    self.work = self.work.max(Work::Move);
                }
                self.rebuilt |= matches!(a.tag, "img" | "svg") && attrs.iter().any(|n| matches!(&**n, "src" | "width" | "height" | "viewbox"));
                a.attrs = std::mem::take(&mut b.attrs);
            }
            if a.state != b.state || !classes.is_empty() || !attrs.is_empty() {
                names.insert(e, Names { state: a.state ^ b.state, classes, attrs });
                a.classes = std::mem::take(&mut b.classes);
                a.state = b.state;
            }
            if a.inline != b.inline {
                a.inline = std::mem::take(&mut b.inline);
                restyle = true;
            }
            self.rebuilt |= a.fraction != b.fraction;
            (a.value, a.fraction, a.open, a.line) = (std::mem::take(&mut b.value), b.fraction, b.open, b.line);
            if a.scroll != b.scroll {
                a.scroll = b.scroll;
                self.boxes.push(e);
                self.work = Work::Layout;
            }
            if a.offset != b.offset {
                a.offset = b.offset;
                self.work = self.work.max(Work::Move);
            }
            if restyle {
                a.base = None;
                self.mark(e);
            }
        }
        self.missing = std::mem::take(&mut new.missing);
        let news: Vec<Diag> = new.problems.drain(..).filter(|p| !self.problems.contains(p)).collect();
        self.problems.extend(news);
        self.follow_drag(inp);
        if self.rematch(doc, names) { Fit::Done } else { Fit::Other }
    }

    /// Find the rules again for all elements that these changes can matter to. False if boxes
    /// such as `::before` come or go.
    fn rematch(&mut self, doc: &Doc, names: BTreeMap<usize, Names>) -> bool {
        if names.is_empty() {
            return true;
        }
        let mut todo: BTreeSet<usize> = BTreeSet::new();
        let could = |c: &Compound, el: &El| c.tag.as_ref().is_none_or(|t| t == el.tag || t == "html") && c.id.is_none() | (c.id.as_deref() == el.id.as_deref());
        let all = doc.looks_down || names.len() > 200;
        if all {
            todo.extend(0..self.els.len());
        }
        for sel in doc.sheets.iter().flat_map(|s| &s.rules).flat_map(|r| &r.selectors).filter(|_| !all) {
            for (i, (comb, c)) in sel.parts.iter().enumerate() {
                for (e, n) in &names {
                    if !could(c, &self.els[*e]) {
                        continue;
                    }
                    let mut hit = false;
                    c.each(&mut |c| hit |= n.in_compound(c));
                    if !hit {
                        continue;
                    }
                    if i == 0 {
                        todo.insert(*e);
                        continue;
                    }
                    // Everything that can have this element to its left in the selector.
                    let mut stack = self.els[*e].children.clone();
                    if matches!(comb, Comb::Next | Comb::Later) {
                        if let Some(p) = self.els[*e].parent {
                            stack.extend(self.els[p].children.iter().filter(|s| **s > *e));
                        }
                    }
                    let subject = &sel.parts[0].1;
                    while let Some(x) = stack.pop() {
                        let el = &self.els[x];
                        if !el.tag.starts_with(['#', ':']) && could(subject, el) && subject.classes.iter().all(|c| el.classes.iter().any(|x| **x == **c)) {
                            todo.insert(x);
                        }
                        stack.extend(&el.children);
                    }
                }
            }
        }
        self.recascade(doc, todo)
    }

    fn recascade(&mut self, doc: &Doc, todo: BTreeSet<usize>) -> bool {
        let generated: Vec<&'static str> = ["::before", "::after"].into_iter().filter(|p| doc.index.contains_key(*p)).collect();
        for e in todo {
            if self.els[e].tag.starts_with(['#', ':']) {
                continue;
            }
            if self.generates(e) {
                for tag in &generated {
                    if self.match_part(doc, tag, e).is_empty() == self.els[e].children.iter().any(|c| self.els[*c].tag == *tag) {
                        return false;
                    }
                }
            }
            for x in std::iter::once(e).chain(self.els[e].children.clone()) {
                if x != e && !self.els[x].tag.starts_with(':') {
                    continue;
                }
                let m = self.match_rules(doc, x);
                if m != self.els[x].matched {
                    self.els[x].matched = m;
                    self.els[x].base = None;
                    self.mark(x);
                }
            }
        }
        true
    }

    /// Measure the containers. True if some have another size than `@container` rules were
    /// chosen for; then they are chosen again, or `stale` says that boxes such as `::before` come
    /// or go and the elements must be built anew.
    pub fn measure(&mut self, doc: &Doc) -> bool {
        if !doc.asks_size {
            return false;
        }
        let mut rooms = BTreeMap::new();
        for el in self.els.iter().filter(|e| e.boxed && !e.style.is(CONTAINER_TYPE, "normal") && e.tag != "#text") {
            let [t, r, b, l] = el.style.borders();
            let basis = el.parent.map_or(0.0, |p| self.els[p].rect.w);
            let pad = |p: usize| el.style[p].len(basis);
            let inner = el.rect.shrink(t + pad(PADDING_TOP), r + pad(PADDING_RIGHT), b + pad(PADDING_BOTTOM), l + pad(PADDING_LEFT));
            rooms.insert(el.key.clone(), Vec2::new(inner.w, inner.h));
        }
        if rooms == self.rooms {
            return false;
        }
        self.rooms = rooms;
        self.stale = !self.recascade(doc, (0..self.els.len()).collect());
        true
    }

    fn animate(&mut self, doc: &Doc, e: usize, base: &Rc<Style>, a: &mut Anim, time: Time, rem: f32) -> (Rc<Style>, bool) {
        let solid = |s: &Style, p: usize| match &s[p] {
            Val::Kw("currentcolor") => Val::Color(s.color(p)),
            v => v.clone(),
        };
        let cyc = |p: usize, i: usize| base[p].items().get(i % base[p].items().len().max(1)).cloned();
        if let Some(last) = a.last.take().filter(|l| !Rc::ptr_eq(l, base)) {
            let mut wanted: BTreeMap<usize, usize> = BTreeMap::new();
            for (i, n) in base[TRANSITION_PROPERTY].items().iter().enumerate() {
                let list = if n.is("all") { (0..PROPS.len()).collect() } else { targets(n.str()).unwrap_or_default() };
                wanted.extend(list.into_iter().map(|p| (p, i)));
            }
            a.transitions.retain(|p, _| wanted.contains_key(p));
            for (p, i) in wanted {
                if last[p] == base[p] {
                    continue;
                }
                let duration = cyc(TRANSITION_DURATION, i).map_or(0.0, |v| v.num());
                let to = solid(base, p);
                let from = match a.transitions.get(&p) {
                    Some(t) => t.at(time).0,
                    None => solid(&last, p),
                };
                if duration > 0.0 && from.lerp(&to, 0.5).is_some() {
                    let delay = cyc(TRANSITION_DELAY, i).map_or(0.0, |v| v.num());
                    a.transitions.insert(p, Transition { from, to, start: time.tick, duration, delay, ease: cyc(TRANSITION_TIMING, i).unwrap_or(Val::Kw("ease")) });
                } else {
                    a.transitions.remove(&p);
                }
            }
        }
        a.last = Some(base.clone());
        let mut set: Vec<(usize, Val)> = vec![];
        a.transitions.retain(|p, t| {
            let (v, done) = t.at(time);
            if !done {
                set.push((*p, v));
            }
            !done
        });
        let mut moving = !a.transitions.is_empty();

        let names: Vec<String> = base[ANIMATION_NAME].items().iter().map(|n| n.str().to_string()).collect();
        a.animations.retain(|r| names.contains(&r.name));
        for (i, name) in names.iter().enumerate() {
            if name == "none" {
                continue;
            }
            let Some(frames) = doc.keyframes(name).cloned() else {
                let el = &self.els[e];
                let p = Diag::warning(&el.file, el.line, format!("animation: there is no `@keyframes {name}`"));
                if !self.problems.contains(&p) {
                    self.problems.push(p);
                }
                continue;
            };
            let k = a.animations.iter().position(|r| r.name == *name).unwrap_or_else(|| {
                a.animations.push(Running { name: name.clone(), start: time.tick, held: None });
                a.animations.len() - 1
            });
            let r = &mut a.animations[k];
            let paused = cyc(ANIMATION_STATE, i).is_some_and(|s| s.is("paused"));
            let ticks = match (r.held, paused) {
                (Some(h), true) => h,
                (Some(h), false) => {
                    (r.start, r.held) = (time.tick.saturating_sub(h), None);
                    h
                }
                (None, p) => {
                    let t = time.tick.saturating_sub(r.start);
                    r.held = p.then_some(t);
                    t
                }
            };
            let duration = cyc(ANIMATION_DURATION, i).map_or(0.0, |v| v.num()) as f64;
            let delay = cyc(ANIMATION_DELAY, i).map_or(0.0, |v| v.num()) as f64;
            let count = match cyc(ANIMATION_COUNT, i) {
                Some(Val::Num(n)) => n as f64,
                _ => f64::INFINITY,
            };
            let fill = cyc(ANIMATION_FILL, i).map_or("none".to_string(), |v| v.str().into());
            let t = ticks as f64 * time.dt - delay;
            let turn = if duration > 0.0 { t / duration } else { count };
            moving |= turn < count && !paused;
            let (turn, on) = if t < 0.0 {
                (0.0, matches!(fill.as_str(), "backwards" | "both"))
            } else if turn >= count {
                (count, matches!(fill.as_str(), "forwards" | "both"))
            } else {
                (turn, true)
            };
            if !on || !turn.is_finite() {
                continue;
            }
            // The end of the last turn is 1, not 0 of the next.
            let n = if turn >= count && turn > 0.0 && turn.fract() == 0.0 { turn - 1.0 } else { turn.floor() };
            let mut f = (turn - n) as f32;
            let odd = n % 2.0 == 1.0;
            let back = match cyc(ANIMATION_DIRECTION, i).unwrap_or(Val::Kw("normal")).str() {
                "reverse" => true,
                "alternate" => odd,
                "alternate-reverse" => !odd,
                _ => false,
            };
            if back {
                f = 1.0 - f;
            }
            let easing = cyc(ANIMATION_TIMING, i).unwrap_or(Val::Kw("ease"));
            let u = Units { em: base.font_size(), rem, vw: self.size.x, vh: self.size.y };
            let mut points: BTreeMap<usize, Vec<(f32, Val)>> = BTreeMap::new();
            for (at, decls) in &frames.frames {
                for d in decls {
                    let Some(v) = self.resolve(d, &base.vars, "@keyframes") else { continue };
                    for (p, v) in v.as_ref().as_ref().into_iter().flatten() {
                        let v = match v {
                            Val::Kw("currentcolor") => Val::Color(base.color(*p)),
                            v => v.compute(u),
                        };
                        points.entry(*p).or_default().push((*at, v));
                    }
                }
            }
            for (p, mut pts) in points {
                if pts[0].0 > 0.0 {
                    pts.insert(0, (0.0, solid(base, p)));
                }
                if pts[pts.len() - 1].0 < 1.0 {
                    pts.push((1.0, solid(base, p)));
                }
                let i = pts.iter().rposition(|x| x.0 <= f).unwrap_or(0).min(pts.len() - 2);
                let ((a, from), (b, to)) = (&pts[i], &pts[i + 1]);
                let t = ease(&easing, if b > a { (f - a) / (b - a) } else { 1.0 });
                set.push((p, from.lerp(to, t).unwrap_or_else(|| if t < 0.5 { from.clone() } else { to.clone() })));
            }
        }
        if set.is_empty() {
            return (base.clone(), moving);
        }
        let mut v = base.v.clone();
        for (p, val) in set {
            v[p] = val;
        }
        (Rc::new(Style { v, vars: base.vars.clone() }), moving)
    }
}

impl Transition {
    fn at(&self, time: Time) -> (Val, bool) {
        let t = (time.tick.saturating_sub(self.start) as f64 * time.dt) as f32 - self.delay;
        let v = self.from.lerp(&self.to, ease(&self.ease, t / self.duration)).unwrap_or_else(|| self.to.clone());
        (v, t >= self.duration)
    }
}

/// Fill in `var(--name, fallback)`.
fn substitute(text: &str, vars: &BTreeMap<Rc<str>, Rc<str>>, depth: u32) -> Result<String, String> {
    if depth > 16 {
        return Err("variables refer to each other in a loop".into());
    }
    let Some(at) = text.find("var(") else { return Ok(text.into()) };
    let inner = &text[at + 4..];
    let mut level = 1;
    let end = inner.char_indices().find(|(_, c)| {
        level += (*c == '(') as i32 - (*c == ')') as i32;
        level == 0
    }).map(|c| c.0).ok_or("var( without )")?;
    let (name, fallback) = match inner[..end].split_once(',') {
        Some((n, f)) => (n.trim(), Some(f.trim())),
        None => (inner[..end].trim(), None),
    };
    let value = match (vars.get(name), fallback) {
        (Some(v), _) => substitute(v, vars, depth + 1)?,
        (None, Some(f)) => substitute(f, vars, depth + 1)?,
        (None, None) => {
            let hint = suggest(name, vars.keys().map(|k| &**k)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            return Err(format!("variable `{name}` is not defined.{hint}"));
        }
    };
    Ok(format!("{}{value}{}", &text[..at], substitute(&inner[end + 1..], vars, depth)?))
}
