//! Pointer, touch, keyboard and gamepad. Runs before scripts, on the layout of the last tick.
//! Whatever the UI uses is blocked in `World::input` and taken out of its events: a press on the
//! UI with everything up to its release, the wheel over it, and keys that steer the focus.

use crate::dom::{Dom, El};
use crate::value::Val;
use crate::{edit, inspect, paint, props, Drag, Layer, State, Ui};
use mote_core::glam::Vec2;
use mote_core::input::{InputEvent, TouchPhase};
use mote_core::nodes::UILayer as L;
use mote_core::{NodeId, Value, World};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Input state that is not about one layer. Saved in snapshots.
#[derive(Default, Serialize, Deserialize)]
pub struct Pointers {
    mouse: Vec2,
    /// Presses in progress, by `mouse` or touch number.
    presses: BTreeMap<String, Press>,
    /// `ui_*` actions that were down in the last tick.
    held: BTreeSet<String>,
    /// Direction or editing key that repeats, and the tick of the next repeat.
    repeat: Option<(String, u64)>,
    /// Element activated by a key that is still down.
    accept: Option<(NodeId, String)>,
    pub(crate) clipboard: String,
    #[serde(skip)]
    pub copied: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Press {
    layer: NodeId,
    key: String,
    start: Vec2,
    last: Vec2,
    kind: Kind,
    /// Key of the element itself, not of the control around it.
    #[serde(default)]
    on: String,
    /// Key of the element that moves along if the pointer moves.
    #[serde(default)]
    grab: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
enum Kind {
    Click,
    Slide,
    Text,
    /// Scrollbar; true for the vertical one.
    Bar(bool),
    /// Touch that moves the content.
    Pan,
    /// Another mouse button, or a press on something that went away: only reported.
    Hold,
    Drag,
}

impl Pointers {
    pub fn release(&mut self, layer: NodeId) {
        self.presses.retain(|_, p| p.layer != layer);
    }
}

const NAV: [&str; 6] = ["ui_accept", "ui_left", "ui_right", "ui_up", "ui_down", "ui_focus_next"];
/// Seconds before a held direction repeats, and between repeats.
const REPEAT: (f64, f64) = (0.4, 0.09);
const WHEEL: f32 = 60.0;
/// How far the mouse or a finger moves before it drags.
const FAR: (f32, f32) = (4.0, 8.0);

/// What a pointer acts on: the control around an element, or the element itself.
fn target(dom: &Dom, e: usize) -> usize {
    dom.up(e, |x| x.interactive() || x.tag == "label").unwrap_or(e)
}

fn scroller(dom: &Dom, e: usize, axis: Option<Vec2>) -> Option<usize> {
    let room = |x: &El| match axis {
        None => x.scroll_max != Vec2::ZERO,
        Some(d) => (d.x != 0.0 && (x.scroll + d).clamp(Vec2::ZERO, x.scroll_max).x != x.scroll.x) || (d.y != 0.0 && (x.scroll + d).clamp(Vec2::ZERO, x.scroll_max).y != x.scroll.y),
    };
    dom.up(e, room)
}

pub(crate) fn scroll_to(w: &mut World, id: NodeId, dom: &mut Dom, e: usize, to: Vec2) {
    let to = to.clamp(Vec2::ZERO, dom.els[e].scroll_max);
    if to != dom.els[e].scroll {
        dom.scroll(e, to);
        edit(w, id, &dom.els[e].key.clone(), |m| {
            m.insert("scroll".into(), to.into());
        });
    }
}

/// Scroll everything around an element so that it can be seen.
pub(crate) fn reveal(w: &mut World, id: NodeId, dom: &mut Dom, e: usize) {
    let mut r = dom.els[e].rect;
    let mut up = dom.els[e].parent;
    while let Some(p) = up {
        if dom.els[p].scroll_max != Vec2::ZERO {
            let (_, view, _) = paint::clip_box(dom, p);
            let need = |a: f32, len: f32, from: f32, room: f32| {
                let pad = 8f32.min(((room - len) / 2.0).max(0.0));
                if a - pad < from { a - pad - from } else { (a + len + pad - from - room).max(0.0).min(a - pad - from) }
            };
            let old = dom.els[p].scroll;
            scroll_to(w, id, dom, p, old + Vec2::new(need(r.x, r.w, view.x, view.w), need(r.y, r.h, view.y, view.h)));
            let moved = dom.els[p].scroll - old;
            (r.x, r.y) = (r.x - moved.x, r.y - moved.y);
        }
        up = dom.els[p].parent;
    }
}

pub(crate) fn set_focus(w: &mut World, id: NodeId, s: &mut State, dom: &Dom, e: Option<usize>) {
    let key = e.map_or("", |e| &*dom.els[e].key);
    if w.node(id).str(L::focused) != key {
        w.put(id, L::focused, key);
        // Like browsers, moving into an input selects what is in it.
        // The end, as a number that 32-bit systems have too: it is part of the saved state.
        (s.anchor, s.caret, s.blink) = (0, u32::MAX as usize, w.tick);
    }
}

/// Store what the player entered, and tell the game.
pub(crate) fn enter(w: &mut World, id: NodeId, dom: &mut Dom, e: usize, v: Value, tell: bool) {
    let el = &mut dom.els[e];
    if el.value == v {
        return;
    }
    el.value = v.clone();
    let from = el.bound().to_string();
    let key = el.key.to_string();
    edit(w, id, &key, |m| {
        m.insert("value".into(), v.clone());
        m.insert("from".into(), from.into());
    });
    if tell {
        w.defer_emit(id, "changed", vec![key.into(), v]);
    }
}

/// Id of an element, or of the nearest one around it that has one.
pub(crate) fn named(dom: &Dom, e: usize) -> String {
    dom.up(e, |x| x.id.is_some()).and_then(|e| dom.els[e].id.as_ref()).map_or(String::new(), |i| i.to_string())
}

/// What the pointer signals tell about element `e`.
fn details(dom: &Dom, e: usize, pointer: &str, p: Vec2) -> BTreeMap<String, Value> {
    let el = &dom.els[e];
    let local = el.to_local(p).unwrap_or_default() - Vec2::new(el.rect.x, el.rect.y);
    let (kind, button) = match pointer.strip_prefix("mouse") {
        Some(b) => ("mouse", b.strip_prefix(':').unwrap_or("left")),
        None => (pointer, "touch"),
    };
    [("position", p.into()), ("local", local.into()), ("size", Vec2::new(el.rect.w, el.rect.h).into()), ("pointer", kind.into()), ("button", button.into())].map(|(k, v): (&str, Value)| (k.to_string(), v)).into()
}

/// Tell the game about a pointer, if something listens: these come often.
#[allow(clippy::too_many_arguments)]
fn tell(w: &mut World, id: NodeId, signal: &str, dom: &Dom, e: usize, pointer: &str, p: Vec2, more: &[(&str, Value)]) {
    let Some(e) = dom.up(e, |x| x.id.is_some()) else { return };
    let name = named(dom, e);
    if !w.node(id).connections.iter().any(|c| *c.signal == *signal) {
        return;
    }
    let mut m = details(dom, e, pointer, p);
    m.extend(more.iter().map(|(k, v)| (k.to_string(), v.clone())));
    w.defer_emit(id, signal, vec![name.into(), m.into()]);
}

/// The element that a press on `e` can drag. Controls inside keep their presses, and if there
/// are `data-handle` elements inside, only those take hold.
fn grabbed(dom: &Dom, e: usize) -> Option<usize> {
    let d = dom.up(e, |x| x.drag().is_some() && !x.disabled())?;
    let t = target(dom, e);
    if t != d && dom.within(t, d) && dom.els[t].interactive() {
        return None;
    }
    let handled = (d..dom.els.len()).any(|x| dom.els[x].attr("data-handle").is_some() && dom.within(x, d));
    (!handled || dom.up(e, |x| x.attr("data-handle").is_some()).is_some_and(|h| dom.within(h, d))).then_some(d)
}

/// Movement of the pointer in the space that the element is placed in.
fn travel(dom: &Dom, e: usize, from: Vec2, to: Vec2) -> Vec2 {
    let at = |p: Vec2| dom.els[e].parent.map_or(Some(p), |up| dom.els[up].to_local(p));
    at(from).zip(at(to)).map_or(to - from, |(a, b)| b - a)
}

/// Keep something that stays where it is dropped inside what cuts it off, or inside the screen.
/// What is larger than that, such as a map, always covers it.
fn keep_inside(dom: &Dom, e: usize, offset: Vec2) -> Vec2 {
    let r = dom.els[e].rect;
    let room = dom.els[e].clip.map_or(dom.els[0].rect, |c| paint::clip_box(dom, c).1);
    let axis = |o: f32, at: f32, size: f32, from: f32, room: f32| {
        let (a, b) = (from - at, from + room - at - size);
        o.max(a.min(b)).min(a.max(b))
    };
    Vec2::new(axis(offset.x, r.x, r.w, room.x, room.w), axis(offset.y, r.y, r.h, room.y, room.h))
}

/// Click an element, or activate it by key. False if it does not react.
pub(crate) fn activate(w: &mut World, id: NodeId, s: &mut State, dom: &mut Dom, e: usize) -> bool {
    let el = &dom.els[e];
    if el.disabled() || el.tag == "::backdrop" {
        return false;
    }
    if el.tag == "label" {
        let inside = |c: &usize| *c != e && dom.els[*c].interactive() && dom.up(*c, |x| std::ptr::eq(x, el)).is_some();
        let to = match el.attr("for") {
            Some(f) => dom.by_key(f),
            None => dom.order().into_iter().find(|c| inside(c)),
        };
        if let Some(c) = to {
            return activate(w, id, s, dom, c);
        }
    }
    if el.tag == "option" {
        let Some(select) = dom.up(e, |x| x.tag == "select") else { return false };
        let v = el.attr("value").map(String::from).unwrap_or_else(|| dom.text_of(e).trim().to_string());
        s.open.clear();
        if !w.node(id).str(L::focused).is_empty() {
            set_focus(w, id, s, dom, Some(select));
        }
        enter(w, id, dom, select, v.into(), true);
        return true;
    }
    match el.kind() {
        "checkbox" => {
            let v = !el.value.as_bool();
            enter(w, id, dom, e, v.into(), true);
        }
        "summary" => {
            if let Some(d) = el.parent.filter(|p| dom.els[*p].tag == "details") {
                let v = !dom.els[d].value.as_bool();
                enter(w, id, dom, d, v.into(), true);
            }
        }
        "text" if el.is_text_input() => set_focus(w, id, s, dom, Some(e)),
        "select" => {
            if *s.open == *el.key {
                s.open.clear();
                set_focus(w, id, s, dom, Some(e));
            } else {
                s.open = el.key.to_string();
                // The options become the focus scope; they show from the next layout on.
                let list: Vec<usize> = dom.order().into_iter().filter(|o| dom.els[*o].tag == "option" && dom.up(*o, |x| x.key == el.key).is_some()).collect();
                let first = list.iter().find(|o| dom.els[**o].state & crate::css::CHECKED != 0).or(list.first()).copied();
                set_focus(w, id, s, dom, first.or(Some(e)));
            }
        }
        _ => {}
    }
    if let Some(name) = dom.up(e, |x| x.id.is_some()).and_then(|e| dom.els[e].id.clone()) {
        w.defer_emit(id, "clicked", vec![(&*name).into()]);
    }
    true
}

/// Minimum, maximum and step of a range. Without a step it is continuous.
fn range(el: &El) -> (f64, f64, Option<f64>) {
    let n = |a: &str| el.attr(a).and_then(|v| v.trim().parse::<f64>().ok());
    (n("min").unwrap_or(0.0), n("max").unwrap_or(100.0), n("step").filter(|s| *s > 0.0))
}

fn set_range(w: &mut World, id: NodeId, dom: &mut Dom, e: usize, v: f64) {
    let (lo, hi, step) = range(&dom.els[e]);
    let v = step.map_or(v, |s| ((v - lo) / s).round() * s + lo).min(hi).max(lo);
    // Steps such as 0.1 do not add up exactly.
    enter(w, id, dom, e, ((v * 1e6).round() / 1e6).into(), true);
}

fn slide(w: &mut World, id: NodeId, dom: &mut Dom, e: usize, p: Vec2) {
    let el = &dom.els[e];
    let thumb = el.children.iter().find(|c| dom.els[**c].tag == "::thumb").map_or(0.0, |c| dom.els[*c].rect.w);
    let Some(x) = el.to_local(p).map(|q| q.x) else { return };
    let f = ((x - el.rect.x - thumb / 2.0) / (el.rect.w - thumb).max(1.0)).clamp(0.0, 1.0) as f64;
    let (lo, hi, _) = range(el);
    set_range(w, id, dom, e, lo + f * (hi - lo));
}

fn caret_at(s: &State, dom: &Dom, e: usize, p: Vec2) -> usize {
    let el = &dom.els[e];
    let Some(t) = el.texts.first() else { return 0 };
    let q = el.to_local(p).unwrap_or_default() - t.at + Vec2::new(s.text_scroll, 0.0);
    t.layout.hit(&t.text, q).min(el.value.as_str().len())
}

/// The open dialog in front, which the focus does not leave.
fn dialog(dom: &Dom) -> Option<usize> {
    (0..dom.els.len()).rev().find(|e| dom.els[*e].tag == "dialog" && dom.els[*e].shown && dom.els[*e].style.is(props::POSITION, "fixed"))
}
/// Elements that keys can reach, in document order.
fn stops(dom: &Dom) -> Vec<usize> {
    let scope = dialog(dom);
    dom.order().into_iter().filter(|e| dom.els[*e].focusable() && scope.is_none_or(|s| dom.within(*e, s))).collect()
}

/// Middle and half size on the screen.
fn area(el: &El) -> (Vec2, Vec2) {
    let r = inspect::bounds(el);
    (r.center(), Vec2::new(r.w, r.h) / 2.0)
}

/// The best element to move to from something at `from`, and the best at the other end if there
/// is nothing in that direction, each with a score: less is better. `dir` is a unit vector.
fn neighbor(dom: &Dom, list: &[usize], from: (Vec2, Vec2), dir: Vec2) -> [Option<(f32, usize)>; 2] {
    let (c, h) = from;
    let cross = dir.perp().abs();
    let (mut best, mut wrap): (Option<(f32, usize)>, Option<(f32, usize)>) = (None, None);
    for &e in list {
        let (c2, h2) = area(&dom.els[e]);
        let d = c2 - c;
        let along = d.dot(dir);
        let side = (d.dot(cross).abs() - h.dot(cross) - h2.dot(cross)).max(0.0);
        let gap = (along - h.dot(dir.abs()) - h2.dot(dir.abs())).max(0.0);
        if along > 0.5 && (gap > 0.0 || side == 0.0 || along >= d.dot(cross).abs()) {
            // What is straight ahead wins over what is nearer but off to the side.
            let score = gap + 6.0 * side + 0.3 * d.dot(cross).abs() + 0.01 * along;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, e));
            }
        } else if side == 0.0 && along < 0.0 {
            // Past the end of a row or column, go on from its other end.
            let score = along + 0.3 * d.dot(cross).abs();
            if wrap.is_none_or(|b| score < b.0) {
                wrap = Some((score, e));
            }
        }
    }
    [best, wrap]
}

impl Ui {
    /// Topmost element at a design position, over all layers that take input.
    fn pick(&self, stack: &[NodeId], p: Vec2) -> Option<(NodeId, usize)> {
        stack.iter().find_map(|id| {
            let v = self.layers[id].view.as_ref()?;
            Some((*id, paint::hit(&v.dom, &v.order, p, false)?))
        })
    }

    /// Run `f` on a layer's state and elements.
    fn at<R>(&mut self, id: NodeId, f: impl FnOnce(&mut Pointers, &mut State, &mut Dom) -> R) -> Option<R> {
        let Layer { s, view, .. } = self.layers.get_mut(&id)?;
        Some(f(&mut self.pointers, s, &mut view.as_mut()?.dom))
    }

    fn ordered<R>(&mut self, id: NodeId, f: impl FnOnce(&mut Pointers, &mut State, &mut Dom, &[usize]) -> R) -> Option<R> {
        let Layer { s, view, .. } = self.layers.get_mut(&id)?;
        let v = view.as_mut()?;
        Some(f(&mut self.pointers, s, &mut v.dom, &v.order))
    }

    /// Topmost layer with a focused element, and the element.
    fn focus(&self, w: &World, stack: &[NodeId]) -> Option<(NodeId, usize)> {
        stack.iter().find_map(|id| Some((*id, self.layers[id].view.as_ref()?.dom.by_key(w.node(*id).str(L::focused))?)))
    }
    fn el(&self, (id, e): (NodeId, usize)) -> &El {
        &self.layers[&id].view.as_ref().expect("focused layers have a view").dom.els[e]
    }

    pub(crate) fn input(&mut self, w: &mut World) {
        let all = self.stack(w);
        let stack: Vec<NodeId> = all.iter().copied().filter(|id| w.can_process(*id) && w.visible_in_tree(*id)).collect();
        self.pointers.presses.retain(|_, p| stack.contains(&p.layer));
        self.lost_drags(w);
        let mut keep = vec![];
        for ev in std::mem::take(&mut w.input.events) {
            if !self.event(w, &stack, &ev) {
                keep.push(ev);
            }
        }
        w.input.events = keep;
        self.keys(w, &stack);

        let touching: Vec<u64> = self.pointers.presses.keys().filter_map(|k| k.parse().ok()).collect();
        w.input.touches.retain(|t, _| !touching.contains(t));
        for k in self.pointers.presses.keys().filter(|k| k.starts_with("mouse")) {
            w.input.block(if k == "mouse" { "mouse:left" } else { k });
        }

        let hover = if w.input.mouse_captured { None } else { self.pick(&stack, self.pointers.mouse) };
        for id in all {
            let mut name = String::new();
            self.at(id, |p, s, dom| {
                let e = hover.filter(|h| h.0 == id).map(|h| h.1);
                s.hover = e.map_or(String::new(), |e| dom.els[e].key.to_string());
                name = e.map_or(String::new(), |e| named(dom, e));
                let press = p.presses.values().find(|p| p.layer == id && matches!(p.kind, Kind::Click | Kind::Slide | Kind::Text)).map(|p| p.key.clone());
                s.active = press.or(p.accept.as_ref().filter(|a| a.0 == id).map(|a| a.1.clone())).unwrap_or_default();
            });
            w.put(id, L::hovered, name);
        }
    }

    /// Handle one event; false leaves it to the game.
    fn event(&mut self, w: &mut World, stack: &[NodeId], ev: &InputEvent) -> bool {
        match ev {
            InputEvent::MouseMove { x, y, .. } => {
                self.pointers.mouse = Vec2::new(*x, *y);
                self.moved(w, "mouse", Vec2::new(*x, *y))
            }
            InputEvent::MouseButton { button, pressed } => {
                if w.input.mouse_captured {
                    return false;
                }
                let p = self.pointers.mouse;
                let name = if button == "left" { "mouse".to_string() } else { format!("mouse:{button}") };
                if !pressed {
                    return self.released(w, stack, &name, p);
                }
                let hit = self.pick(stack, p);
                self.pressed(w, stack, &name, hit, p);
                if hit.is_some() {
                    w.input.block(&format!("mouse:{button}"));
                }
                hit.is_some()
            }
            InputEvent::Wheel { dx, dy } => {
                let Some((id, e)) = self.pick(stack, self.pointers.mouse).filter(|_| !w.input.mouse_captured) else { return false };
                let d = Vec2::new(*dx, -*dy) * WHEEL;
                let at = self.pointers.mouse;
                self.at(id, |_, _, dom| {
                    // A wheel also moves lists that only scroll sideways.
                    let side = Vec2::new(d.y, 0.0);
                    let (to, d) = match scroller(dom, e, Some(d)) {
                        Some(s) => (Some(s), d),
                        None => (scroller(dom, e, Some(side)).filter(|s| dom.els[*s].scroll_max.y == 0.0), side),
                    };
                    if let Some(s) = to {
                        let at = dom.els[s].scroll + d;
                        scroll_to(w, id, dom, s, at);
                    } else {
                        tell(w, id, "wheel", dom, e, "mouse", at, &[("delta", (Vec2::new(*dx, -*dy) * WHEEL).into())]);
                    }
                });
                w.input.block(if *dy > 0.0 { "wheel:up" } else { "wheel:down" });
                true
            }
            InputEvent::Touch { id, x, y, phase } => {
                let (name, p) = (id.to_string(), Vec2::new(*x, *y));
                match phase {
                    TouchPhase::Start => {
                        let hit = self.pick(stack, p);
                        self.pressed(w, stack, &name, hit, p);
                        hit.is_some()
                    }
                    TouchPhase::Move => self.moved(w, &name, p),
                    TouchPhase::End => self.released(w, stack, &name, p),
                }
            }
            InputEvent::Key { key, pressed: true } if self.drops(w, &format!("key:{key}")) => true,
            InputEvent::PadButton { button, value, .. } if *value > 0.0 && self.drops(w, &format!("pad:{button}")) => true,
            InputEvent::Key { key, pressed: true } => {
                let Some(f) = self.focus(w, stack) else { return false };
                if self.el(f).is_text_input() {
                    let repeats = self.pointers.repeat.as_ref().is_some_and(|r| r.0 == *key);
                    return repeats || self.text_key(w, f, key);
                }
                self.bound(w, &format!("key:{key}"))
            }
            InputEvent::PadButton { button, value, .. } => *value > 0.0 && self.focus(w, stack).is_some() && self.bound(w, &format!("pad:{button}")),
            InputEvent::Text { text } => {
                let Some(f) = self.focus(w, stack).filter(|f| self.el(*f).is_text_input()) else { return false };
                self.insert(w, f, text);
                true
            }
            InputEvent::ReleaseAll => {
                self.cancel_drags(w, |_| true);
                self.pointers.presses.clear();
                false
            }
            _ => false,
        }
    }

    /// Does a source steer the focus?
    fn bound(&self, w: &World, source: &str) -> bool {
        NAV.iter().any(|a| w.input.bindings.get(*a).is_some_and(|b| b.iter().any(|b| b == source)))
    }

    /// A key that cancels gives up the drag in progress.
    fn drops(&mut self, w: &mut World, source: &str) -> bool {
        let cancels = w.input.bindings.get("ui_cancel").is_some_and(|b| b.iter().any(|b| b == source));
        let dragging = cancels && self.pointers.presses.values().any(|p| p.kind == Kind::Drag);
        if dragging {
            self.cancel_drags(w, |_| true);
            w.input.block(source);
        }
        dragging
    }

    fn cancel_drags(&mut self, w: &mut World, which: impl Fn(&str) -> bool) {
        let list: Vec<(String, Press)> = self.pointers.presses.iter().filter(|p| p.1.kind == Kind::Drag && which(&p.1.key)).map(|p| (p.0.clone(), p.1.clone())).collect();
        for (pointer, mut press) in list {
            self.end_drag(w, &pointer, &press, press.last, true);
            // The button is still down, and its release is not for the game.
            press.kind = Kind::Hold;
            self.pointers.presses.insert(pointer, press);
        }
    }
    /// Drags whose element went away.
    fn lost_drags(&mut self, w: &mut World) {
        let gone: Vec<String> = self.pointers.presses.values().filter(|p| p.kind == Kind::Drag).filter(|p| {
            let v = self.layers.get(&p.layer).and_then(|l| l.view.as_ref());
            v.is_none_or(|v| v.dom.by_key(&p.key).is_none_or(|e| !v.dom.els[e].shown))
        }).map(|p| p.key.clone()).collect();
        if !gone.is_empty() {
            self.cancel_drags(w, |k| gone.iter().any(|g| g == k));
        }
        for (id, l) in &mut self.layers {
            if !l.s.drag.key.is_empty() && !self.pointers.presses.values().any(|p| p.layer == *id && p.kind == Kind::Drag) {
                l.s.drag = Drag::default();
            }
        }
    }

    /// Move the dragged element after the pointer.
    #[allow(clippy::too_many_arguments)]
    fn drag(w: &mut World, id: NodeId, s: &mut State, dom: &Dom, order: &[usize], pointer: &str, press: &Press, p: Vec2) {
        let Some(e) = dom.by_key(&press.key) else { return };
        let mode = dom.els[e].drag().unwrap_or("none").to_string();
        let by = travel(dom, e, press.start, p);
        let base = dom.els[e].offset;
        s.drag.offset = match mode.as_str() {
            "none" => Vec2::ZERO,
            "move" => keep_inside(dom, e, base + by) - base,
            _ => by,
        };
        let over = paint::zone(dom, order, p, e);
        s.drag.over = over.map_or(String::new(), |z| dom.els[z].key.to_string());
        let target = over.map_or(String::new(), |z| named(dom, z));
        tell(w, id, "dragged", dom, e, pointer, p, &[("start", press.start.into()), ("offset", (p - press.start).into()), ("delta", (p - press.last).into()), ("target", target.into())]);
    }

    fn end_drag(&mut self, w: &mut World, pointer: &str, press: &Press, p: Vec2, cancelled: bool) {
        let id = press.layer;
        self.at(id, |_, s, dom| {
            let drag = std::mem::take(&mut s.drag);
            let mut m = BTreeMap::new();
            let mut name = press.key.clone();
            if let Some(e) = dom.by_key(&press.key) {
                m = details(dom, e, pointer, p);
                name = named(dom, e);
                if !cancelled && dom.els[e].drag() == Some("move") {
                    let to = dom.els[e].offset + drag.offset;
                    edit(w, id, &press.key, |m| {
                        m.insert("offset".into(), to.into());
                    });
                }
            }
            let target = dom.by_key(&drag.over).filter(|_| !cancelled).map_or(String::new(), |z| named(dom, z));
            m.extend([("start", press.start.into()), ("offset", (p - press.start).into()), ("target", Value::from(target.as_str())), ("cancelled", cancelled.into())].map(|(k, v): (&str, Value)| (k.to_string(), v)));
            w.defer_emit(id, "dropped", vec![name.into(), target.into(), m.into()]);
        });
    }

    fn pressed(&mut self, w: &mut World, stack: &[NodeId], pointer: &str, hit: Option<(NodeId, usize)>, p: Vec2) {
        // Pressing elsewhere closes a drop-down and leaves a text input.
        for id in stack {
            self.at(*id, |_, s, dom| {
                let inside = |key: &str, tag: &str| hit.is_some_and(|h| h.0 == *id && dom.up(h.1, |x| x.tag == tag && *x.key == *key).is_some());
                if !s.open.is_empty() && !inside(&s.open, "select") {
                    s.open.clear();
                    set_focus(w, *id, s, dom, None);
                }
                let f = w.node(*id).str(L::focused).to_string();
                if dom.by_key(&f).is_some_and(|e| dom.els[e].is_text_input()) && !inside(&f, "input") {
                    set_focus(w, *id, s, dom, None);
                }
            });
        }
        let Some((id, e)) = hit else { return };
        let mouse = pointer == "mouse";
        let press = self.at(id, |_, s, dom| {
            tell(w, id, "pressed", dom, e, pointer, p, &[]);
            let on = dom.els[e].key.to_string();
            if pointer.starts_with("mouse:") {
                return Press { layer: id, key: on.clone(), start: p, last: p, kind: Kind::Hold, on, grab: None };
            }
            let mut up = mouse.then_some(e);
            while let Some(x) = up {
                let el = &dom.els[x];
                let q = el.to_local(p).unwrap_or_default();
                if el.scroll_max != Vec2::ZERO {
                    for (i, bar) in paint::bars(dom, x, 10.0).into_iter().enumerate() {
                        if bar.is_some_and(|b| b.0.has(q)) {
                            return Press { layer: id, key: el.key.to_string(), start: p, last: p, kind: Kind::Bar(i == 1), on, grab: None };
                        }
                    }
                }
                up = el.parent;
            }
            let t = target(dom, e);
            let el = &dom.els[t];
            let mut kind = Kind::Click;
            let key = el.key.to_string();
            if !el.disabled() {
                if el.is_text_input() {
                    kind = Kind::Text;
                    set_focus(w, id, s, dom, Some(t));
                    let c = caret_at(s, dom, t, p);
                    (s.caret, s.anchor, s.blink) = (c, c, w.tick);
                } else if el.kind() == "range" {
                    kind = Kind::Slide;
                    slide(w, id, dom, t, p);
                }
                // The mouse takes the focus along only when something has it already, so that
                // Space keeps meaning "jump" after a click on the HUD.
                if dom.els[t].focusable() && dom.els[t].tag != "option" && kind != Kind::Text && !w.node(id).str(L::focused).is_empty() {
                    set_focus(w, id, s, dom, Some(t));
                }
            }
            let grab = grabbed(dom, e).filter(|_| kind == Kind::Click).map(|d| dom.els[d].key.to_string());
            Press { layer: id, key, start: p, last: p, kind, on, grab }
        });
        if let Some(press) = press {
            self.pointers.presses.insert(pointer.into(), press);
        }
    }

    fn moved(&mut self, w: &mut World, pointer: &str, p: Vec2) -> bool {
        let Some(mut press) = self.pointers.presses.remove(pointer) else { return false };
        let id = press.layer;
        let far = if pointer == "mouse" { FAR.0 } else { FAR.1 };
        self.ordered(id, |_, s, dom, order| {
            if press.kind == Kind::Click && p.distance(press.start) >= far && s.drag.key.is_empty() {
                if let Some(e) = press.grab.as_ref().and_then(|g| dom.by_key(g)) {
                    (press.key, press.kind) = (dom.els[e].key.to_string(), Kind::Drag);
                    s.drag.key = press.key.clone();
                    let mut m = details(dom, e, pointer, press.start);
                    m.insert("start".into(), press.start.into());
                    w.defer_emit(id, "drag_started", vec![named(dom, e).into(), m.into()]);
                }
            }
            let Some(e) = dom.by_key(&press.key) else { return };
            let d = p - press.last;
            match press.kind {
                Kind::Slide => slide(w, id, dom, e, p),
                Kind::Text => (s.caret, s.blink) = (caret_at(s, dom, e, p), w.tick),
                Kind::Bar(vertical) => {
                    let el = &dom.els[e];
                    if let Some((track, thumb)) = paint::bars(dom, e, 10.0)[vertical as usize] {
                        let room = if vertical { track.h - thumb.h } else { track.w - thumb.w }.max(1.0);
                        let axis = if vertical { Vec2::Y } else { Vec2::X };
                        scroll_to(w, id, dom, e, el.scroll + axis * d * el.scroll_max / room);
                    }
                }
                Kind::Click if pointer != "mouse" && p.distance(press.start) > 10.0 => {
                    if let Some(s) = scroller(dom, e, None) {
                        press.key = dom.els[s].key.to_string();
                        press.kind = Kind::Pan;
                        scroll_to(w, id, dom, s, dom.els[s].scroll - d);
                    }
                }
                Kind::Pan => scroll_to(w, id, dom, e, dom.els[e].scroll - d),
                Kind::Drag => Self::drag(w, id, s, dom, order, pointer, &press, p),
                Kind::Click | Kind::Hold => return,
            }
            press.last = p;
        });
        self.pointers.presses.insert(pointer.into(), press);
        true
    }

    fn released(&mut self, w: &mut World, stack: &[NodeId], pointer: &str, p: Vec2) -> bool {
        let Some(press) = self.pointers.presses.remove(pointer) else { return false };
        if press.kind == Kind::Drag {
            self.end_drag(w, pointer, &press, p, false);
        }
        self.at(press.layer, |_, _, dom| {
            if let Some(e) = dom.by_key(&press.on) {
                tell(w, press.layer, "released", dom, e, pointer, p, &[]);
            }
        });
        if press.kind == Kind::Click {
            if let Some((id, e)) = self.pick(stack, p).filter(|h| h.0 == press.layer) {
                self.at(id, |_, s, dom| {
                    let t = target(dom, e);
                    if *dom.els[t].key == *press.key {
                        activate(w, id, s, dom, t);
                    }
                });
            }
        }
        true
    }

    /// Focus movement and activation, from actions so that projects can rebind them.
    fn keys(&mut self, w: &mut World, stack: &[NodeId]) {
        let focus = self.focus(w, stack);
        let typing = focus.is_some_and(|f| self.el(f).is_text_input());
        let mut down = BTreeSet::new();
        let mut fired = vec![];
        for a in NAV.into_iter().chain(["ui_cancel"]) {
            // While typing, these keys belong to the text.
            let text = typing && matches!(a, "ui_accept" | "ui_left" | "ui_right" | "ui_cancel");
            let (mut held, mut tap) = w.input.raw(&format!("action:{a}"));
            for b in w.input.bindings.get(a).into_iter().flatten().filter(|b| !(text && b.starts_with("key:"))) {
                let (h, t) = w.input.raw(b);
                (held, tap) = (held.max(h), tap | t);
            }
            if (held > 0.5 || tap) && !self.pointers.held.contains(a) {
                fired.push(a);
            }
            if held > 0.5 {
                down.insert(a.to_string());
            }
        }
        self.pointers.held = down;
        if !self.pointers.held.contains("ui_accept") {
            self.pointers.accept = None;
        }
        // Repeats of a held direction or editing key.
        let secs = |s: f64| w.tick + (s * w.settings.tick_rate as f64).round().max(1.0) as u64;
        if let Some(d) = fired.iter().find(|a| matches!(**a, "ui_left" | "ui_right" | "ui_up" | "ui_down")) {
            self.pointers.repeat = Some((d.to_string(), secs(REPEAT.0)));
        } else if let Some((name, next)) = self.pointers.repeat.clone() {
            let nav = NAV.iter().find(|n| **n == name);
            let on = if nav.is_some() { self.pointers.held.contains(&name) } else { typing && w.input.raw(&format!("key:{name}")).0 > 0.0 };
            if !on {
                self.pointers.repeat = None;
            } else if w.tick >= next {
                self.pointers.repeat = Some((name.clone(), secs(REPEAT.1)));
                match (nav, focus) {
                    (Some(n), _) => fired.push(n),
                    (None, Some(f)) => {
                        self.text_key(w, f, &name);
                    }
                    _ => {}
                }
            }
        }

        if fired.contains(&"ui_cancel") && self.close_dialog(w, stack) {
            return;
        }
        let Some((id, e)) = focus.or_else(|| self.first(w, stack, fired.contains(&"ui_focus_next"))) else { return };
        for a in NAV {
            for b in w.input.bindings.get(a).cloned().unwrap_or_default() {
                let (held, tap) = w.input.raw(&b);
                if held > 0.0 || tap {
                    w.input.block(&b);
                }
            }
        }
        if focus.is_none() {
            return;
        }
        let back = ["key:ShiftLeft", "key:ShiftRight"].iter().any(|k| w.input.raw(k).0 > 0.0 || w.input.raw(k).1);
        let stick = w.input.raw("axis:right_y+").0 - w.input.raw("axis:right_y-").0;
        let rate = w.settings.tick_rate as f32;
        let mut cancelled = false;
        let mut at = (id, e);
        // A dialog that has opened takes the focus.
        self.at(id, |_, s, dom| {
            if dialog(dom).is_some_and(|d| !dom.within(e, d)) && s.open.is_empty() {
                if let Some(first) = stops(dom).first() {
                    at.1 = *first;
                    set_focus(w, id, s, dom, Some(*first));
                }
            }
        });
        for a in fired {
            let (id, e) = at;
            let to = match a {
                "ui_accept" => {
                    self.at(id, |p, s, dom| {
                        p.accept = Some((id, dom.els[e].key.to_string()));
                        activate(w, id, s, dom, e);
                    });
                    // Whatever has the focus now did not get this press.
                    return;
                }
                "ui_cancel" => {
                    cancelled |= self.at(id, |_, s, dom| {
                        if s.open.is_empty() {
                            return false;
                        }
                        let select = dom.by_key(&s.open);
                        s.open.clear();
                        set_focus(w, id, s, dom, select);
                        true
                    }).unwrap_or(false);
                    None
                }
                "ui_focus_next" => self.next(stack, at, back),
                "ui_left" | "ui_right" if self.el(at).kind() == "range" => {
                    self.at(id, |_, _, dom| {
                        let (lo, hi, step) = range(&dom.els[e]);
                        let by = step.unwrap_or((hi - lo) / 20.0) * if a == "ui_left" { -1.0 } else { 1.0 };
                        let v = dom.els[e].value.as_f64() + by;
                        set_range(w, id, dom, e, v);
                    });
                    None
                }
                _ => self.toward(w, stack, at, a),
            };
            let Some(to) = to else { continue };
            if to.0 != id {
                self.at(id, |_, s, dom| set_focus(w, id, s, dom, None));
            }
            at = to;
            self.at(to.0, |_, s, dom| {
                set_focus(w, to.0, s, dom, Some(to.1));
                reveal(w, to.0, dom, to.1);
            });
        }
        let (id, e) = at;
        self.at(id, |_, _, dom| {
            if stick != 0.0 {
                let to = scroller(dom, e, None).or_else(|| dom.order().into_iter().find(|x| dom.els[*x].scroll_max.y > 0.0));
                if let Some(x) = to {
                    let at = dom.els[x].scroll + Vec2::new(0.0, stick * 900.0 / rate);
                    scroll_to(w, id, dom, x, at);
                    w.input.block("axis:right_y+");
                    w.input.block("axis:right_y-");
                }
            }
        });
        if cancelled {
            for b in w.input.bindings.get("ui_cancel").cloned().unwrap_or_default() {
                w.input.block(&b);
            }
        }
    }

    /// Close the open dialog in front, if no drop-down is open that would close first.
    fn close_dialog(&mut self, w: &mut World, stack: &[NodeId]) -> bool {
        let closed = stack.iter().any(|id| self.at(*id, |_, s, dom| {
            let Some(d) = dialog(dom).filter(|_| s.open.is_empty()) else { return false };
            enter(w, *id, dom, d, false.into(), true);
            true
        }).unwrap_or(false));
        for b in w.input.bindings.get("ui_cancel").cloned().unwrap_or_default().iter().filter(|_| closed) {
            w.input.block(b);
        }
        closed
    }

    /// Can the mouse reach it, or does another layer cover it?
    fn reachable(&self, stack: &[NodeId], (id, e): (NodeId, usize)) -> bool {
        let dom = &self.layers[&id].view.as_ref().expect("in the stack").dom;
        self.pick(stack, area(&dom.els[e]).0).is_some_and(|h| h.0 == id && dom.within(h.1, e))
    }
    fn dom(&self, id: NodeId) -> Option<&Dom> {
        Some(&self.layers.get(&id)?.view.as_ref()?.dom)
    }

    /// Next element with Tab, through all layers.
    fn next(&self, stack: &[NodeId], (id, e): (NodeId, usize), back: bool) -> Option<(NodeId, usize)> {
        let own = self.dom(id)?;
        let alone = dialog(own).is_some();
        let list: Vec<(NodeId, usize)> = stack.iter().filter(|l| **l == id || !alone).flat_map(|l| {
            let dom = self.dom(*l);
            dom.map(stops).unwrap_or_default().into_iter().map(|e| (*l, e)).filter(|x| dom.is_some_and(|d| d.els[x.1].tag != "option") && (*l == id || self.reachable(stack, *x))).collect::<Vec<_>>()
        }).collect();
        let n = list.len().max(1);
        let at = list.iter().position(|x| *x == (id, e));
        list.get(at.map_or(0, |i| if back { i + n - 1 } else { i + 1 } % n)).copied()
    }

    /// Where a direction leads: what `nav-*` names, else the best place in the same document,
    /// then in other layers, then at the other end of the row or column.
    fn toward(&self, w: &World, stack: &[NodeId], (id, e): (NodeId, usize), action: &str) -> Option<(NodeId, usize)> {
        let dom = self.dom(id)?;
        let (dir, nav) = match action {
            "ui_left" => (-Vec2::X, props::NAV_LEFT),
            "ui_right" => (Vec2::X, props::NAV_RIGHT),
            "ui_up" => (-Vec2::Y, props::NAV_UP),
            _ => (Vec2::Y, props::NAV_DOWN),
        };
        match &dom.els[e].style[nav] {
            Val::Str(to) => {
                let open = |l: NodeId| self.dom(l).and_then(|d| Some((l, d.by_key(to).filter(|e| d.els[*e].focusable())?)));
                if let Some(to) = open(id).or_else(|| stack.iter().find_map(|l| open(*l))) {
                    return Some(to);
                }
            }
            Val::Kw("none") => return None,
            _ => {}
        }
        let list = |e: usize| dom.up(e, |x| x.tag == "::options");
        let from = area(&dom.els[e]);
        let own: Vec<usize> = stops(dom).into_iter().filter(|x| *x != e && list(*x) == list(e)).collect();
        let [best, wrap] = neighbor(dom, &own, from, dir);
        let found = best.map(|b| (id, b.1));
        found.or_else(|| {
            if list(e).is_some() || dialog(dom).is_some() {
                return None;
            }
            stack.iter().filter(|l| **l != id && w.can_process(**l)).filter_map(|l| {
                let d = self.dom(*l)?;
                let list: Vec<usize> = stops(d).into_iter().filter(|x| self.reachable(stack, (*l, *x))).collect();
                neighbor(d, &list, from, dir)[0].map(|b| (b.0, (*l, b.1)))
            }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
        }).or(wrap.map(|b| (id, b.1)))
    }

    /// Tab starts keyboard control, unless the game uses that key itself.
    fn first(&mut self, w: &mut World, stack: &[NodeId], asked: bool) -> Option<(NodeId, usize)> {
        let keys = w.input.bindings.get("ui_focus_next")?;
        let taken = w.input.bindings.iter().any(|(a, b)| !a.starts_with("ui_") && b.iter().any(|b| keys.contains(b)));
        if !asked || taken {
            return None;
        }
        stack.iter().find_map(|id| {
            self.at(*id, |_, s, dom| {
                let e = *stops(dom).first()?;
                set_focus(w, *id, s, dom, Some(e));
                reveal(w, *id, dom, e);
                Some((*id, e))
            })?
        })
    }

    // ------------------------------------------------------------ text editing

    /// Keys while a text input has focus. All of them stay away from the game, except the ones
    /// that move the focus out.
    fn text_key(&mut self, w: &mut World, (id, e): (NodeId, usize), key: &str) -> bool {
        // Tapped counts: agents send a whole key combination in one tick.
        let down = |k: &[&str]| k.iter().any(|k| w.input.raw(k).0 > 0.0 || w.input.raw(k).1);
        let shift = down(&["key:ShiftLeft", "key:ShiftRight"]);
        let ctrl = down(&["key:ControlLeft", "key:ControlRight", "key:MetaLeft", "key:MetaRight"]);
        if ["Shift", "Control", "Meta", "Alt"].iter().any(|m| key.starts_with(m)) {
            return false;
        }
        let vertical = matches!(key, "ArrowUp" | "ArrowDown" | "Tab");
        if vertical {
            return true;
        }
        w.input.block(&format!("key:{key}"));
        let pasted = w.input.events.iter().any(|e| matches!(e, InputEvent::Text { .. }));
        let mut put: Option<String> = None;
        self.at(id, |p, s, dom| {
            let text = dom.els[e].value.as_str().to_string();
            let fixed = dom.els[e].attr("readonly").is_some();
            s.caret = s.caret.min(text.len());
            s.anchor = s.anchor.min(text.len());
            let (a, b) = (s.caret.min(s.anchor), s.caret.max(s.anchor));
            let before = |i: usize| text[..i].char_indices().next_back().map_or(0, |c| c.0);
            let after = |i: usize| text[i..].chars().next().map_or(i, |c| i + c.len_utf8());
            // Whole words with Ctrl.
            let word = |mut i: usize, step: &dyn Fn(usize) -> usize, left: bool| {
                let is = |i: usize| text[if left { before(i) } else { i }..].chars().next().is_some_and(char::is_alphanumeric);
                let end = |i: usize| if left { i == 0 } else { i == text.len() };
                while !end(i) && !is(i) {
                    i = step(i);
                }
                while !end(i) && is(i) {
                    i = step(i);
                }
                i
            };
            let left = |i: usize| if ctrl { word(i, &before, true) } else { before(i) };
            let right = |i: usize| if ctrl { word(i, &after, false) } else { after(i) };
            let mut to = None;
            let mut cut = None;
            match key {
                "ArrowLeft" => to = Some(if a != b && !shift { a } else { left(s.caret) }),
                "ArrowRight" => to = Some(if a != b && !shift { b } else { right(s.caret) }),
                "Home" => to = Some(0),
                "End" => to = Some(text.len()),
                "Backspace" => cut = Some(if a != b { a..b } else { left(a)..a }),
                "Delete" => cut = Some(if a != b { a..b } else { a..right(a) }),
                "Enter" | "NumpadEnter" => {
                    let name = dom.els[e].key.to_string();
                    w.defer_emit(id, "submitted", vec![name.into(), text.as_str().into()]);
                }
                "Escape" => set_focus(w, id, s, dom, None),
                "A" if ctrl => (s.anchor, s.caret) = (0, text.len()),
                "C" | "X" if ctrl && a != b => {
                    p.clipboard = text[a..b].into();
                    p.copied = Some(p.clipboard.clone());
                    if key == "X" {
                        cut = Some(a..b);
                    }
                }
                // The host may already have sent the system clipboard as text.
                "V" if ctrl && !pasted => put = Some(p.clipboard.clone()),
                _ => {}
            }
            if let Some(i) = to {
                s.caret = i;
                if !shift {
                    s.anchor = i;
                }
            }
            if let Some(r) = cut.filter(|_| !fixed) {
                (s.caret, s.anchor) = (r.start, r.start);
                let mut t = text.clone();
                t.replace_range(r, "");
                enter(w, id, dom, e, t.into(), true);
            }
            s.blink = w.tick;
            if matches!(key, "ArrowLeft" | "ArrowRight" | "Backspace" | "Delete") && p.repeat.as_ref().is_none_or(|r| r.0 != key) {
                p.repeat = Some((key.into(), w.tick + (REPEAT.0 * w.settings.tick_rate as f64) as u64));
            }
        });
        if let Some(t) = put {
            self.insert(w, (id, e), &t);
        }
        true
    }

    fn insert(&mut self, w: &mut World, (id, e): (NodeId, usize), typed: &str) {
        self.at(id, |_, s, dom| {
            let el = &dom.els[e];
            if el.attr("readonly").is_some() {
                return;
            }
            let mut t = el.value.as_str().to_string();
            let (a, b) = (s.caret.min(s.anchor).min(t.len()), s.caret.max(s.anchor).min(t.len()));
            let room = el.attr("maxlength").and_then(|m| m.trim().parse::<usize>().ok()).map_or(usize::MAX, |m| m.saturating_sub(t.chars().count() - t[a..b].chars().count()));
            let new: String = typed.chars().filter(|c| !c.is_control()).take(room).collect();
            t.replace_range(a..b, &new);
            (s.caret, s.anchor, s.blink) = (a + new.len(), a + new.len(), w.tick);
            enter(w, id, dom, e, t.into(), true);
        });
    }

    /// Keep the caret inside its input.
    pub(crate) fn follow_caret(&mut self, _w: &World, _id: NodeId, l: &mut Layer) {
        let Some((v, e)) = l.focused().filter(|(v, e)| v.dom.els[*e].is_text_input()) else { return };
        let el = &v.dom.els[e];
        let n = el.value.as_str().len();
        let Some(t) = el.texts.first() else { return };
        if t.layout.lines.len() > 1 {
            // `white-space: pre-wrap` shows all of it instead of scrolling.
            l.s.text_scroll = 0.0;
            return;
        }
        let x = t.layout.caret(l.s.caret.min(n)).0;
        let end = if n == 0 { 0.0 } else { (t.layout.size.x + 2.0 - t.width).max(0.0) };
        l.s.text_scroll = l.s.text_scroll.clamp((x + 2.0 - t.width).max(0.0), x.max(0.0)).min(end);
    }
}
