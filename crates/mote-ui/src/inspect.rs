//! The UI as an agent sees it: what is where, why it looks as it does, and what is wrong.
//! Elements are named by CSS selectors, and results are JSON.

use crate::dom::{Doc, Dom, El, Inputs, Rect, Time};
use crate::props::*;
use crate::value::Val;
use crate::{css, hint, layout, methods, natural, paint, Diag, Ui, View};
use mote_core::glam::{Vec2, Vec4};
use mote_core::{NodeId, Value, World};
use serde_json::{json, Map, Value as Json};
use std::collections::{BTreeMap, BTreeSet};

/// Bounds on the screen, with transforms.
pub(crate) fn bounds(el: &El) -> Rect {
    let r = el.rect;
    let p = [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)].map(|(x, y)| el.to_screen(Vec2::new(x, y)));
    let (lo, hi) = (p.into_iter().reduce(Vec2::min).unwrap(), p.into_iter().reduce(Vec2::max).unwrap());
    Rect { x: lo.x, y: lo.y, w: hi.x - lo.x, h: hi.y - lo.y }
}
fn cut(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect { x, y, w: ((a.x + a.w).min(b.x + b.w) - x).max(0.0), h: ((a.y + a.h).min(b.y + b.h) - y).max(0.0) }
}
/// The part of an element that can be seen.
fn seen(dom: &Dom, e: usize, size: Vec2) -> Rect {
    let mut r = cut(bounds(&dom.els[e]), Rect { x: 0.0, y: 0.0, w: size.x, h: size.y });
    let mut c = dom.els[e].clip;
    while let Some(i) = c {
        r = cut(r, bounds(&dom.els[i]));
        c = dom.els[i].clip;
    }
    r
}
fn visible(dom: &Dom, e: usize, size: Vec2) -> bool {
    let r = seen(dom, e, size);
    let mut up = Some(e);
    while let Some(i) = up {
        if dom.els[i].style[OPACITY].num() <= 0.0 {
            return false;
        }
        up = dom.els[i].parent;
    }
    dom.els[e].shown && dom.els[e].style.is(VISIBILITY, "visible") && r.w > 0.0 && r.h > 0.0
}
fn written(el: &El) -> bool {
    !el.tag.starts_with(['#', ':'])
}

/// Short selector that names an element: its id, or its place under the nearest id.
fn selector(dom: &Dom, e: usize) -> String {
    let el = &dom.els[e];
    if let Some(id) = &el.id {
        return format!("#{id}");
    }
    let own = match el.tag {
        t if t.starts_with(':') => return el.parent.map_or(String::new(), |p| selector(dom, p)) + t,
        "body" => return "body".into(),
        t => t,
    };
    let Some(p) = el.parent else { return own.into() };
    let kids: Vec<usize> = dom.els[p].children.iter().copied().filter(|c| written(&dom.els[*c])).collect();
    let nth = if kids.len() > 1 { format!(":nth-child({})", kids.iter().position(|c| *c == e).map_or(1, |i| i + 1)) } else { String::new() };
    // Options sit in the drop-down part of their select.
    let p = if dom.els[p].tag == "::options" { dom.els[p].parent.unwrap_or(p) } else { p };
    format!("{} > {own}{nth}", selector(dom, p))
}

fn round(x: f32) -> Json {
    json!((x as f64 * 10.0).round() / 10.0)
}

fn describe(dom: &Dom, e: usize, size: Vec2) -> Map<String, Json> {
    let el = &dom.els[e];
    let mut m = Map::new();
    m.insert("tag".into(), el.tag.into());
    match &el.id {
        Some(id) => m.insert("id".into(), (**id).into()),
        None => m.insert("selector".into(), selector(dom, e).into()),
    };
    if !el.classes.is_empty() {
        m.insert("classes".into(), el.classes.iter().map(|c| &**c).collect::<Vec<_>>().into());
    }
    let kids_text: String = el.children.iter().filter(|c| !written(&dom.els[**c]) && !matches!(dom.els[**c].tag, "::options" | "::arrow")).map(|c| dom.text_of(*c)).collect();
    let text = if el.text.is_empty() { kids_text } else { el.text.clone() };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() {
        m.insert("text".into(), text.into());
    }
    let r = bounds(el);
    m.insert("rect".into(), json!([round(r.x), round(r.y), round(r.w), round(r.h)]));
    m.insert("visible".into(), visible(dom, e, size).into());
    if el.focusable() {
        m.insert("focusable".into(), true.into());
    }
    let states: Vec<&str> = [(css::HOVER, "hover"), (css::ACTIVE, "active"), (css::FOCUS, "focus"), (css::DISABLED, "disabled"), (css::CHECKED, "checked")].iter().filter(|s| el.state & s.0 != 0).map(|s| s.1).collect();
    if !states.is_empty() {
        m.insert("state".into(), states.into());
    }
    if el.value != Value::Nil {
        m.insert("value".into(), el.value.to_json());
    }
    if !el.options.is_empty() {
        m.insert("options".into(), el.options.iter().map(|o| o.0.as_str()).collect::<Vec<_>>().into());
    }
    if el.scroll_max != Vec2::ZERO {
        m.insert("scroll".into(), json!([round(el.scroll.x), round(el.scroll.y)]));
        m.insert("scroll_max".into(), json!([round(el.scroll_max.x), round(el.scroll_max.y)]));
    }
    m
}

impl Ui {
    fn view(&self, w: &World, layer: NodeId) -> Result<(&View, Vec2), String> {
        match self.layers.get(&layer) {
            Some(l) if l.view.is_some() => Ok((l.view.as_ref().unwrap(), l.s.applied.size)),
            _ if w.get_node(layer).is_none_or(|n| n.ty != mote_core::nodes::UILayer::ID) => Err("not a UILayer".into()),
            _ if !w.visible_in_tree(layer) => Err(format!("{} is hidden", w.path_of(layer))),
            _ => Err(format!("{} has not been laid out yet; run one tick and check that `document` is set", w.path_of(layer))),
        }
    }

    /// All elements of a layer as nested objects: tag, id or selector, classes, text, rect
    /// `[x, y, width, height]` on the screen, visible, focusable, state, value and children.
    pub fn tree(&self, w: &World, layer: NodeId) -> Result<Json, String> {
        fn node(dom: &Dom, e: usize, size: Vec2) -> Json {
            let mut m = describe(dom, e, size);
            let mut kids = vec![];
            for c in &dom.els[e].children {
                match dom.els[*c].tag {
                    "::options" if dom.els[*c].shown => kids.extend(dom.els[*c].children.iter().filter(|c| written(&dom.els[**c])).map(|c| node(dom, *c, size))),
                    t if t.starts_with(['#', ':']) => {}
                    _ => kids.push(node(dom, *c, size)),
                }
            }
            if !kids.is_empty() {
                m.insert("children".into(), kids.into());
            }
            m.into()
        }
        let (v, size) = self.view(w, layer)?;
        Ok(node(&v.dom, 0, size))
    }

    /// The elements that a selector matches, as in [`Ui::tree`] but without children.
    pub fn find(&self, w: &World, layer: NodeId, target: &str) -> Result<Vec<Json>, String> {
        let (v, size) = self.view(w, layer)?;
        Ok(methods::select(&v.doc, &v.dom, target)?.into_iter().map(|e| describe(&v.dom, e, size).into()).collect())
    }

    /// Topmost element at a point in design pixels, what a click there would hit, and the
    /// elements around it. `null` when there is no UI.
    pub fn element_at(&self, w: &World, x: f32, y: f32) -> Json {
        for id in self.stack(w) {
            let Ok((v, size)) = self.view(w, id) else { continue };
            let top = |all: bool| paint::hit(&v.dom, &v.order, Vec2::new(x, y), all).filter(|e| all && *e != 0 || !all);
            let Some(e) = top(true) else { continue };
            let mut m = describe(&v.dom, e, size);
            m.insert("selector".into(), selector(&v.dom, e).into());
            m.insert("layer".into(), w.path_of(id).into());
            m.insert("inside".into(), std::iter::successors(v.dom.els[e].parent, |p| v.dom.els[*p].parent).map(|p| selector(&v.dom, p)).collect::<Vec<_>>().into());
            // Null: the pointer goes through to the game.
            let click = top(false).map(|e| v.dom.up(e, |x| x.interactive() || x.tag == "label").unwrap_or(e));
            m.insert("click".into(), click.map_or(Json::Null, |e| selector(&v.dom, e).into()));
            return m.into();
        }
        Json::Null
    }

    /// What keeps a click at a point from the first match of `target` in a layer: the element that
    /// gets it instead. `None` also when the element itself lets clicks through.
    pub fn cover(&self, w: &World, layer: NodeId, target: &str, at: Vec2) -> Option<String> {
        for id in self.stack(w) {
            let Ok((v, _)) = self.view(w, id) else { continue };
            let Some(e) = paint::hit(&v.dom, &v.order, at, false) else { continue };
            let within = |a: usize, b: usize| std::iter::successors(Some(a), |p| v.dom.els[*p].parent).any(|p| p == b);
            let same = id == layer && methods::select(&v.doc, &v.dom, target).is_ok_and(|l| l.iter().any(|t| within(e, *t) || within(*t, e)));
            return (!same).then(|| format!("{} in {}", selector(&v.dom, e), w.node(id).name));
        }
        None
    }

    /// Computed values of the first match, and for each the declaration that won and the ones
    /// it beat. Properties at their initial value are left out unless `property` asks for one.
    pub fn computed_style(&self, w: &World, layer: NodeId, target: &str, property: Option<&str>) -> Result<Json, String> {
        let (v, _) = self.view(w, layer)?;
        let e = methods::select(&v.doc, &v.dom, target)?[0];
        let only = match property {
            Some(p) => Some(targets(p).ok_or_else(|| format!("no property `{p}`.{}", hint(p, PROPS.iter().map(|p| p.name).chain(SHORTHANDS.iter().map(|s| s.0)))))?),
            None => None,
        };
        let el = &v.dom.els[e];
        let mut from: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        let mut vars = Map::new();
        for o in v.dom.declarations(&v.doc, e) {
            let place = if o.line == 0 { o.selector.to_string() } else { format!("{}:{} {}", o.file, o.line, o.selector) };
            let place = if o.decl.important { place + " !important" } else { place };
            match &o.decl.what {
                css::What::Var(t) => {
                    vars.insert(o.decl.name.to_string(), json!({"value": &**t, "from": place}));
                }
                css::What::Set(list) => list.iter().for_each(|(p, _)| from.entry(*p).or_default().push(place.clone())),
                css::What::Late(_) => targets(&o.decl.name).unwrap_or_default().into_iter().for_each(|p| from.entry(p).or_default().push(place.clone())),
            }
        }
        let init = initial();
        let mut out = Map::new();
        for (p, def) in PROPS.iter().enumerate() {
            let won = from.remove(&p);
            if only.as_ref().map_or(won.is_none() && el.style[p] == init[p], |o| !o.contains(&p)) {
                continue;
            }
            let mut m = Map::new();
            m.insert("value".into(), el.style[p].css().into());
            match won {
                Some(mut w) => {
                    m.insert("from".into(), w.pop().into());
                    w.reverse();
                    if !w.is_empty() {
                        m.insert("beaten".into(), w.into());
                    }
                }
                None if def.inherited && el.style[p] != init[p] => {
                    let giver = v.dom.up(el.parent.unwrap_or(0), |x| x.parent.is_none_or(|q| v.dom.els[q].style[p] != el.style[p]));
                    m.insert("from".into(), format!("inherited from {}", giver.map_or("body".into(), |g| selector(&v.dom, g))).into());
                }
                None => {
                    m.insert("from".into(), "initial".into());
                }
            }
            out.insert(def.name.into(), m.into());
        }
        if only.is_none() && !vars.is_empty() {
            out.insert("variables".into(), vars.into());
        }
        Ok(json!({"selector": selector(&v.dom, e), "style": out}))
    }

    /// Everything questionable about a layer as it is now.
    pub fn check_layer(&mut self, w: &World, layer: NodeId) -> Result<Vec<Diag>, String> {
        let inp = self.view(w, layer).map(|_| self.layers[&layer].s.applied.clone())?;
        Ok(self.check_inputs(w, inp))
    }

    /// Check a document without a layer, filled with sample `data`.
    pub fn check(&mut self, w: &World, document: &str, stylesheets: &[String], data: &Value) -> Vec<Diag> {
        self.check_inputs(w, Inputs { document: document.into(), stylesheets: stylesheets.to_vec(), data: data.clone(), size: self.viewport(w), ..Default::default() })
    }

    fn check_inputs(&mut self, w: &World, inp: Inputs) -> Vec<Diag> {
        let size = inp.size;
        let doc = self.doc(w, NodeId::NONE, &inp);
        self.pending.retain(|p| !p.0.is_none());
        let mut dom = Dom::build(&doc, &inp);
        dom.cascade(&doc);
        // Far in the future, so that entry animations are over.
        let mut anims = BTreeMap::new();
        dom.style(&doc, &mut anims, Time { tick: 0, dt: 1.0 });
        dom.style(&doc, &mut anims, Time { tick: 3600, dt: 1.0 });
        self.check_fonts(w, &mut dom);
        let mut lost: Vec<String> = vec![];
        let images = &mut self.images;
        layout::layout(&mut dom, &mut Default::default(), &mut self.text.borrow_mut(), size, &mut |p| {
            let s = natural(images, &*w.assets, p);
            if s.is_none() && !lost.iter().any(|l| l == p) {
                lost.push(p.into());
            }
            s
        });
        layout::transforms(&mut dom);
        let mut out = doc.diags.clone();
        out.append(&mut dom.problems);
        let known: Vec<&str> = inp.data.as_map().into_iter().flatten().map(|k| k.0.as_str()).collect();
        for m in &dom.missing {
            out.push(Diag::warning(&doc.path, 0, format!("the markup uses `{m}`, which is not in the data.{}", hint(m, known.iter().copied()))));
        }
        for el in dom.els.iter().filter(|e| e.attr("src").is_some_and(|s| lost.iter().any(|l| l == s))) {
            out.push(Diag::error(&el.file, el.line, format!("image `{}` cannot be read", el.attr("src").unwrap_or(""))));
        }
        names(&doc, &inp, &mut out);
        let order = paint::order(&dom);
        for e in dom.order() {
            boxes(&dom, e, size, &order, &mut out);
        }
        // Rows made by `data-for` repeat their problems.
        let mut told = BTreeSet::new();
        out.retain(|d| told.insert((d.file.clone(), d.line, d.message.clone())));
        out
    }
}

/// Rules that can match nothing, and classes that no rule mentions.
fn names(doc: &Doc, inp: &Inputs, out: &mut Vec<Diag>) {
    let mut have: BTreeSet<(char, String)> = BTreeSet::from([(' ', "body".into()), (' ', "html".into())]);
    let mut starts: Vec<(char, String)> = vec![];
    let mut classes: Vec<(String, String, u32)> = vec![];
    let mut attrs = |attrs: &[(String, crate::expr::Template)], file: &str, line: u32| {
        for (n, v) in attrs {
            let kind = match n.as_str() {
                "id" => '#',
                "class" => '.',
                _ => continue,
            };
            for (word, open) in v.words() {
                for word in word.split_whitespace().map(String::from).chain((word.is_empty() && open).then(String::new)) {
                    if open {
                        starts.push((kind, word));
                    } else {
                        if kind == '.' {
                            classes.push((word.clone(), file.into(), line));
                        }
                        have.insert((kind, word));
                    }
                }
            }
        }
    };
    attrs(doc.body_attributes(), &doc.path, 1);
    let mut tags = vec![];
    doc.templates(&mut |t| {
        tags.push(t.tag);
        attrs(&t.attrs, &t.file, t.line);
    });
    have.extend(tags.into_iter().map(|t| (' ', t.to_string())));
    for o in inp.overrides.as_map().into_iter().flatten() {
        have.extend(o.1.field("classes").as_map().into_iter().flatten().map(|c| ('.', c.0.clone())));
    }
    let mut styled = BTreeSet::new();
    for rule in doc.sheets.iter().skip(1).flat_map(|s| &s.rules) {
        for sel in &rule.selectors {
            for (k, n) in sel.names() {
                if k == '.' {
                    styled.insert(n.to_string());
                }
                if !have.contains(&(k, n.into())) && !starts.iter().any(|(sk, s)| *sk == k && n.contains(s.as_str())) {
                    let near = hint(n, have.iter().filter(|h| h.0 == k).map(|h| h.1.as_str()));
                    let what = match k { '#' => "id", '.' => "class", _ => "element" };
                    let fine = if k == '.' { " Fine if a script adds it with set_class." } else { "" };
                    out.push(Diag::warning(&rule.file, rule.line, format!("rule `{}` is unused: no {what} `{n}` in the markup.{near}{fine}", sel.text)));
                    break;
                }
            }
        }
    }
    for (c, file, line) in classes {
        if !styled.contains(&c) {
            let near = hint(&c, styled.iter().map(String::as_str));
            // Without a likely typo, a class may just be a handle for selectors in scripts.
            out.push(Diag::warning(&file, line, format!("no rule styles the class `{c}`.{near}")));
        }
    }
}

/// Problems of one element that only show after layout.
fn boxes(dom: &Dom, e: usize, size: Vec2, order: &[usize], out: &mut Vec<Diag>) {
    let el = &dom.els[e];
    if !el.shown || el.tag == "#text" || !el.style.is(VISIBILITY, "visible") {
        return;
    }
    let name = selector(dom, e);
    let mut warn = |m: String| out.push(Diag::warning(&el.file, el.line, format!("{name}: {m}")));
    if el.interactive() && el.id.is_none() && el.tag != "option" && el.attr("for").is_none() {
        warn("reacts to input but has no id, so signals cannot name it".into());
    }
    let screen = Rect { x: 0.0, y: 0.0, w: size.x, h: size.y };
    let b = bounds(el);
    let scrolls = dom.up(e, |x| x.scroll_max != Vec2::ZERO).is_some();
    let part = cut(b, screen);
    let up_out = el.parent.is_some_and(|p| {
        let u = bounds(&dom.els[p]);
        let c = cut(u, screen);
        c.w <= 0.0 || c.h <= 0.0
    });
    if el.boxed && b.w > 0.0 && b.h > 0.0 && !scrolls && !up_out && written(el) {
        let r = format!("[{:.0}, {:.0}, {:.0}, {:.0}] of a {:.0}x{:.0} screen", b.x, b.y, b.w, b.h, size.x, size.y);
        if part.w <= 0.0 || part.h <= 0.0 {
            warn(format!("is off screen at {r}"));
        } else if (part.w < b.w - 1.0 || part.h < b.h - 1.0) && (el.interactive() || !el.texts.is_empty()) {
            warn(format!("is partly off screen at {r}"));
        }
    }
    if el.boxed && el.interactive() && !el.disabled() && el.tag != "option" && !el.style.is(POINTER_EVENTS, "none") {
        let s = seen(dom, e, size);
        if s.w > 0.0 && s.h > 0.0 {
            if let Some(h) = paint::hit(dom, order, s.center(), false) {
                if dom.up(h, |x| std::ptr::eq(x, el)).is_none() {
                    warn(format!("cannot be clicked: {} covers it. Raise its z-index or give the cover `pointer-events: none`", selector(dom, h)));
                }
            }
        }
    }
    if el.is_text_input() {
        return;
    }
    for t in &el.texts {
        let short: String = t.text.chars().take(24).collect();
        let [bt, br, bb, bl] = el.style.borders();
        let inner = el.rect.shrink(bt, br, bb, bl);
        let hidden = !el.style.is(OVERFLOW_Y, "visible") && !el.style.is(OVERFLOW_Y, "hidden");
        if t.layout.size.x > t.width + 1.0 {
            warn(format!("text \"{short}\" is {:.0}px wide but has {:.0}px", t.layout.size.x, t.width));
        } else if !hidden && t.at.y + t.layout.size.y > inner.y + inner.h + 1.0 {
            warn(format!("text \"{short}\" is {:.0}px high and runs {:.0}px out of the bottom of its box", t.layout.size.y, t.at.y + t.layout.size.y - inner.y - inner.h));
        }
        for m in t.layout.missing().into_iter().take(1) {
            let c = t.text.get(m).unwrap_or("?");
            warn(format!("no font has the character `{c}`"));
        }
        for (i, span) in t.spans.iter().enumerate() {
            let s = &dom.els[*span].style;
            let owner = dom.up(*span, |x| x.tag != "#text").unwrap_or(e);
            let blank = !t.layout.lines.iter().any(|l| t.layout.span_extent(l, i as u16).is_some());
            if blank || dom.up(owner, |x| x.disabled()).is_some() {
                continue;
            }
            let Some(back) = backdrop(dom, owner) else { continue };
            let c = s.color(COLOR);
            let front = back.truncate().lerp(c.truncate(), c.w);
            let (a, b) = (light(front), light(back.truncate()));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            let big = s.font_size() >= 24.0 || s.font_size() >= 18.5 && s[FONT_WEIGHT].num() >= 700.0;
            let need = if big { 3.0 } else { 4.5 };
            if ratio < need && s[TEXT_SHADOW].items().is_empty() && s[STROKE_WIDTH].len(0.0) == 0.0 {
                let place = if owner == e { String::new() } else { format!(" in {}", selector(dom, owner)) };
                warn(format!("text \"{short}\"{place} has low contrast {ratio:.1}:1 ({} on {}); {need}:1 is readable", Val::Color(c).css(), Val::Color(back).css()));
            }
        }
    }
}

/// Relative luminance as in WCAG.
fn light(c: mote_core::glam::Vec3) -> f32 {
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { libm::powf((v + 0.055) / 1.055, 2.4) };
    0.2126 * f(c.x) + 0.7152 * f(c.y) + 0.0722 * f(c.z)
}

/// Color behind an element, or `None` when the game or an image shows through.
fn backdrop(dom: &Dom, e: usize) -> Option<Vec4> {
    let mut layers = vec![];
    let mut up = Some(e);
    while let Some(i) = up {
        let s = &dom.els[i].style;
        for img in s[BACKGROUND_IMAGE].items() {
            let Val::Func(kind, a) = img else { continue };
            if *kind == "url" {
                return None;
            }
            let stops: Vec<Vec4> = a.iter().filter_map(|x| match x {
                Val::Func(_, v) => v.iter().find_map(|c| if let Val::Color(c) = c { Some(*c) } else { None }),
                _ => None,
            }).collect();
            if !stops.is_empty() {
                layers.push(stops.iter().sum::<Vec4>() / stops.len() as f32);
            }
        }
        if s[OPACITY].num() < 1.0 {
            return None;
        }
        layers.push(s.color(BACKGROUND_COLOR));
        if layers.iter().any(|c| c.w > 0.97) {
            let mut at = layers.iter().position(|c| c.w > 0.97)?;
            let mut c = layers[at].truncate();
            while at > 0 {
                at -= 1;
                c = c.lerp(layers[at].truncate(), layers[at].w);
            }
            return Some(c.extend(1.0));
        }
        up = dom.els[i].parent;
    }
    None
}
