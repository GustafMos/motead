//! Methods of `UILayer`. They change node properties only; the look follows after the scripts.

use crate::dom::{Doc, Dom};
use crate::{css, edit, expr, hint, input, inputs, Layer, Ui};
use mote_core::nodes::UILayer as L;
use mote_core::registry;
use mote_core::world::{Args, CallResult};
use mote_core::{NodeId, Value, World};
use std::collections::BTreeMap;

/// Elements for a selector, or what went wrong.
pub(crate) fn select(doc: &Doc, dom: &Dom, target: &str) -> Result<Vec<usize>, String> {
    let found = dom.select(target)?;
    if !found.is_empty() {
        return Ok(found);
    }
    let names: Vec<String> = dom.els.iter().flat_map(|e| e.id.iter().map(|i| format!("#{i}")).chain(e.classes.iter().map(|c| format!(".{c}")))).collect();
    let near = hint(target, names.iter().map(String::as_str));
    let near = if near.is_empty() { hint(&format!("#{target}"), names.iter().map(String::as_str)) } else { near };
    Err(format!("no element matches `{target}` in {}.{near}", doc.path))
}

/// Attributes that are on or off.
const FLAGS: [&str; 4] = ["disabled", "hidden", "checked", "readonly"];

impl Ui {
    /// The elements as they are at this moment, which may be ahead of the screen.
    fn now<R>(&mut self, w: &mut World, id: NodeId, f: impl FnOnce(&mut World, &mut crate::State, &Doc, &mut Dom) -> Result<R, String>) -> Result<R, String> {
        if w.node(id).str(L::document).is_empty() {
            return Err(format!("{}: set `document` first", w.path_of(id)));
        }
        let mut l = self.layers.remove(&id).unwrap_or_default();
        let inp = inputs(w, id, &l.s, self.viewport(w));
        let doc = self.doc(w, id, &inp);
        let Layer { s, view, scratch, .. } = &mut l;
        let dom = match view {
            Some(v) if inp.same(&s.applied) => &mut v.dom,
            _ => {
                if scratch.as_ref().is_none_or(|c| !c.0.same(&inp)) {
                    let dom = Dom::build(&doc, &inp);
                    *scratch = Some((inp, dom));
                }
                &mut scratch.as_mut().expect("filled above").1
            }
        };
        let r = f(w, s, &doc, dom);
        self.layers.insert(id, l);
        r
    }

    /// The first element that a selector matches, laid out as it is at this moment.
    fn placed<R>(&mut self, w: &mut World, id: NodeId, target: &str, f: impl FnOnce(&mut World, &mut Dom, usize) -> R) -> Result<R, String> {
        let key = self.now(w, id, |_, _, doc, dom| Ok(dom.els[select(doc, dom, target)?[0]].key.clone()))?;
        self.current(w, id, |w, dom, _| {
            let e = dom.by_key(&key).expect("found above");
            f(w, dom, e)
        })
    }
    fn current<R>(&mut self, w: &mut World, id: NodeId, f: impl FnOnce(&mut World, &mut Dom, &[usize]) -> R) -> Result<R, String> {
        if w.node(id).str(L::document).is_empty() {
            return Err(format!("{}: set `document` first", w.path_of(id)));
        }
        let mut l = self.layers.remove(&id).unwrap_or_default();
        let inp = inputs(w, id, &l.s, self.viewport(w));
        if l.view.is_none() || !inp.same(&l.s.applied) {
            self.build(w, id, &mut l, inp);
            l.s.redo = true;
        }
        let v = l.view.as_mut().expect("just built");
        let r = f(w, &mut v.dom, &v.order);
        self.layers.insert(id, l);
        Ok(r)
    }

    /// Keys of the elements that a selector matches.
    fn keys_of(&mut self, w: &mut World, id: NodeId, target: &str) -> Result<Vec<String>, String> {
        // By far the most common case, and ids do not depend on anything else.
        let plain = target.strip_prefix('#').filter(|t| t.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')));
        if let (Some(t), Some(v)) = (plain, self.layers.get(&id).and_then(|l| l.view.as_ref())) {
            if v.doc.path == w.node(id).str(L::document) && v.dom.by_key(t).is_some() {
                return Ok(vec![t.into()]);
            }
        }
        self.now(w, id, |_, _, doc, dom| Ok(select(doc, dom, target)?.into_iter().map(|e| dom.els[e].key.to_string()).collect()))
    }

    pub(crate) fn call(&mut self, w: &mut World, id: NodeId, method: &str, args: Args) -> Option<CallResult> {
        let ty = registry::registry().get(L::ID);
        let sig = ty.methods.iter().find(|m| m.name == method)?.sig;
        Some(mote_core::sig::bind(method, sig, args).and_then(|a| self.run(w, id, method, &a)))
    }

    fn run(&mut self, w: &mut World, id: NodeId, method: &str, a: &[Value]) -> CallResult {
        let text = |i: usize| a[i].as_str();
        // Merge one entry into a map inside the overrides of all matched elements.
        let merge = |ui: &mut Ui, w: &mut World, part: &str, name: &str, v: Option<Value>| -> CallResult {
            for k in ui.keys_of(w, id, text(0))? {
                edit(w, id, &k, |m| {
                    let mut inner = m.get(part).and_then(|x| x.as_map().cloned()).unwrap_or_default();
                    match &v {
                        Some(v) => inner.insert(name.into(), v.clone()),
                        None => inner.remove(name),
                    };
                    m.insert(part.into(), inner.into());
                });
            }
            Ok(Value::Nil)
        };
        match method {
            "set_data" => {
                let mut data: BTreeMap<String, Value> = w.node(id).v(L::data).as_map().cloned().unwrap_or_default();
                expr::set_path(&mut data, text(0), a[1].clone())?;
                w.put(id, L::data, data);
            }
            "set_text" => {
                for k in self.keys_of(w, id, text(0))? {
                    edit(w, id, &k, |m| {
                        m.insert("text".into(), a[1].clone());
                    });
                }
            }
            "set_class" => {
                let name = text(1).trim_start_matches('.');
                if name.is_empty() || name.contains(char::is_whitespace) {
                    return Err(format!("set_class: `{}` is not one class name", text(1)));
                }
                return merge(self, w, "classes", name, Some(a[2].clone()));
            }
            "set_style" => {
                if text(2).trim().is_empty() {
                    return merge(self, w, "styles", text(1), None);
                }
                css::make_decl(text(1), text(2), 0).map_err(|e| format!("set_style: {e}"))?;
                return merge(self, w, "styles", text(1), Some(a[2].clone()));
            }
            "set_attribute" => {
                let name = text(1);
                if matches!(name, "id" | "class" | "style") {
                    return Err(format!("set_attribute cannot change `{name}`{}", match name {
                        "class" => "; use set_class",
                        "style" => "; use set_style",
                        _ => ", because elements are recognised by it",
                    }));
                }
                if name == "open" {
                    // It changes by itself, like the value of a control.
                    return self.run(w, id, "set_value", &[a[0].clone(), (!matches!(text(2), "false" | "0")).into()]);
                }
                let off = FLAGS.contains(&name) && matches!(text(2), "false" | "0");
                return merge(self, w, "attributes", name, Some(if off { Value::Nil } else { a[2].clone() }));
            }
            "copy" => {
                self.pointers.clipboard = text(0).into();
                self.pointers.copied = Some(text(0).into());
            }
            "get_value" => {
                return self.now(w, id, |_, _, doc, dom| {
                    let el = &dom.els[select(doc, dom, text(0))?[0]];
                    if el.value == Value::Nil { Err(format!("get_value: `{}` is a <{}>, which has no value", text(0), el.tag)) } else { Ok(el.value.clone()) }
                });
            }
            "set_value" => {
                return self.now(w, id, |w, _, doc, dom| {
                    for e in select(doc, dom, text(0))? {
                        let el = &dom.els[e];
                        let number = matches!(a[1], Value::Int(_) | Value::Float(_));
                        let v: Value = match (el.tag, el.kind()) {
                            ("details" | "dialog", _) => a[1].as_bool().into(),
                            (_, "checkbox") => a[1].as_bool().into(),
                            (_, "range") if number => a[1].as_f64().into(),
                            ("input", "text") => expr::show(&a[1]).into(),
                            ("select", _) => {
                                let v = expr::show(&a[1]);
                                if !el.options.iter().any(|o| o.0 == v) {
                                    let all: Vec<&str> = el.options.iter().map(|o| o.0.as_str()).collect();
                                    return Err(format!("set_value: `{}` has no option `{v}`; there are {}", text(0), all.join(", ")));
                                }
                                v.into()
                            }
                            (_, "range") => return Err(format!("set_value: a range needs a number, got {}", a[1].to_json())),
                            (t, _) => return Err(format!("set_value: `{}` is a <{t}>; only input, select, details and dialog hold values. Bind the `value` attribute to data instead", text(0))),
                        };
                        // The player did not do this, so there is no `changed`.
                        input::enter(w, id, dom, e, v, false);
                    }
                    Ok(Value::Nil)
                });
            }
            "grab_focus" => {
                if text(0).is_empty() {
                    w.put(id, L::focused, "");
                    return Ok(Value::Nil);
                }
                return self.now(w, id, |w, s, doc, dom| {
                    let e = select(doc, dom, text(0))?[0];
                    let el = &dom.els[e];
                    if !el.interactive() || el.disabled() {
                        let why = if el.disabled() { "is disabled".into() } else { format!("is a <{}>; buttons, inputs, selects and elements with tabindex=\"0\" can have focus", el.tag) };
                        return Err(format!("grab_focus: `{}` {why}", text(0)));
                    }
                    input::set_focus(w, id, s, dom, Some(e));
                    input::reveal(w, id, dom, e);
                    Ok(Value::Nil)
                });
            }
            "click" => {
                if !w.visible_in_tree(id) {
                    return Ok(false.into());
                }
                let seen = |ui: &Ui, key: &str| ui.layers.get(&id).and_then(|l| l.view.as_ref()).and_then(|v| v.dom.by_key(key).map(|e| v.dom.els[e].shown));
                let key = self.now(w, id, |_, _, doc, dom| Ok(dom.els[select(doc, dom, text(0))?[0]].key.to_string()))?;
                // An option of a closed select can be picked too, which spares agents opening it.
                let option = self.now(w, id, |_, _, _, dom| Ok(dom.by_key(&key).is_some_and(|e| dom.els[e].tag == "option")))?;
                if seen(self, &key) == Some(false) && !option {
                    return Ok(false.into());
                }
                return self.now(w, id, |w, s, _, dom| {
                    let e = dom.by_key(&key).expect("found above");
                    let t = dom.up(e, |x| x.interactive() || x.tag == "label").unwrap_or(e);
                    Ok(input::activate(w, id, s, dom, t).into())
                });
            }
            "get_rect" => {
                return self.placed(w, id, text(0), |_, dom, e| {
                    let r = crate::inspect::bounds(&dom.els[e]);
                    if dom.els[e].shown { r.vec4().into() } else { mote_core::glam::Vec4::ZERO.into() }
                });
            }
            "element_at" => {
                if !w.visible_in_tree(id) {
                    return Ok("".into());
                }
                let p = a[0].as_vec2();
                return self.current(w, id, |_, dom, order| crate::paint::hit(dom, order, p, true).map_or(String::new(), |e| input::named(dom, e)).into());
            }
            "get_scroll" => return self.placed(w, id, text(0), |_, dom, e| dom.els[e].scroll.into()),
            "set_scroll" => {
                let to = a[1].as_vec2();
                return self.placed(w, id, text(0), |w, dom, e| {
                    input::scroll_to(w, id, dom, e, to);
                    Value::Nil
                });
            }
            "scroll_into_view" => {
                return self.placed(w, id, text(0), |w, dom, e| {
                    input::reveal(w, id, dom, e);
                    Value::Nil
                });
            }
            "get_offset" => return self.now(w, id, |_, _, doc, dom| Ok(dom.els[select(doc, dom, text(0))?[0]].offset.into())),
            "set_offset" => {
                for k in self.keys_of(w, id, text(0))? {
                    edit(w, id, &k, |m| {
                        m.insert("offset".into(), a[1].as_vec2().into());
                    });
                }
            }
            "show" => w.put(id, L::visible, true),
            "hide" => w.put(id, L::visible, false),
            _ => return Err(format!("UILayer has no method `{method}`")),
        }
        Ok(Value::Nil)
    }
}
