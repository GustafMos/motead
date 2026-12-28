//! The HTML interface as text.

use crate::commands::{p, Args, Command};
use crate::{screen, show, Reply, Session};
use mote_core::glam::Vec4;
use mote_core::{NodeId, World};
use mote_runtime::resolve;
use serde_json::{json, Value as Json};

/// `button#play "Play" at 540,300 200x60 [hover]`.
pub fn line(e: &Json, short: bool) -> String {
    let t = |k: &str| e[k].as_str().unwrap_or("");
    let mut out = match (e["id"].as_str(), e["selector"].as_str()) {
        (Some(id), _) => format!("{}#{id}", t("tag")),
        (_, Some(s)) if short => s.into(),
        _ => t("tag").into(),
    };
    for c in e["classes"].as_array().into_iter().flatten().filter_map(Json::as_str) {
        if !out.contains(&format!(".{c}")) {
            out += &format!(".{c}");
        }
    }
    let text = t("text").trim();
    if !text.is_empty() {
        out += &format!(" {}", show::quoted(text));
    }
    if let Some(v) = e.get("value").filter(|v| !v.is_null()) {
        out += &format!(" value={v}");
    }
    let r = crate::screen::rect(e);
    out += &format!(" at {:.0},{:.0} {:.0}x{:.0}", r.x, r.y, r.z, r.w);
    let state: Vec<&str> = e["state"].as_array().into_iter().flatten().filter_map(Json::as_str).collect();
    if !state.is_empty() {
        out += &format!(" [{}]", state.join(" "));
    }
    if e["visible"] == false {
        out += " HIDDEN";
    }
    if let Some(m) = e.get("scroll_max") {
        out += &format!(" scroll {} of {m}", e["scroll"]);
    }
    out
}

fn chosen(w: &World, a: &Args) -> Result<Vec<NodeId>, String> {
    match a.str("layer") {
        Some(l) => Ok(vec![resolve(w, l)?]),
        None => {
            let l = screen::layers(w);
            if l.is_empty() { Err("no UILayer is shown. A scene gets an interface with a `[UILayer]` node and its `document`".into()) } else { Ok(l) }
        }
    }
}

fn tree(s: &mut Session, a: &Args) -> Result<Reply, String> {
    fn walk(e: &Json, depth: usize, hidden: bool, left: usize, out: &mut Vec<String>) {
        if !hidden && e["visible"] == false {
            // One line says that something is there.
            out.push(format!("{}{}", "  ".repeat(depth), line(e, false)));
            return;
        }
        out.push(format!("{}{}", "  ".repeat(depth), line(e, false)));
        let kids = e["children"].as_array().map_or(&[][..], Vec::as_slice);
        if left == 0 && !kids.is_empty() {
            out.push(format!("{}({} children)", "  ".repeat(depth + 1), kids.len()));
            return;
        }
        kids.iter().for_each(|k| walk(k, depth + 1, hidden, left.saturating_sub(1), out));
    }
    let max = a.count("max", 120);
    if let Some(sel) = a.str("selector") {
        let hits = screen::elements(&mut s.game, sel)?;
        let n = hits.len();
        return Ok(format!("{}\n{}", show::plural(n, "element"), show::lines(hits.iter().map(|(_, e)| format!("{}{}", e["selector"].as_str().map(|s| format!("{s}: ")).unwrap_or_default(), line(e, false))).collect(), max, "raise `max`")).into());
    }
    let mut out = vec![];
    for l in chosen(&s.game.world, a)? {
        let w = &s.game.world;
        out.push(format!("{} document={}", show::name(w, l), show::value(w, &w.get(l, "document").unwrap_or_default())));
        let t = s.game.ui(|w, u| u.tree(w, l))?;
        walk(&t, 1, a.on("hidden"), a.count("depth", 40), &mut out);
    }
    Ok(show::lines(out, max, "use `selector` or raise `max`").into())
}

fn style(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let sel = a.text("selector");
    let prop = a.str("property");
    let mut err = String::new();
    for l in screen::layers(&s.game.world) {
        match s.game.ui(|w, u| u.computed_style(w, l, sel, prop)) {
            Err(e) => err = e,
            Ok(j) => {
                let mut out = vec![format!("{} in {}", j["selector"].as_str().unwrap_or(sel), show::name(&s.game.world, l))];
                let mut lines: Vec<(String, String)> = vec![];
                for (k, v) in j["style"].as_object().into_iter().flatten().filter(|(k, _)| *k != "variables") {
                    let t = |x: &Json| x.as_str().map_or_else(|| x.to_string(), str::to_string);
                    let beaten = v["beaten"].as_array().map(|b| format!("; overrides {}", b.iter().map(t).collect::<Vec<_>>().join(", "))).unwrap_or_default();
                    lines.push((k.clone(), format!("{}   <- {}{beaten}", t(&v["value"]), t(&v["from"]))));
                }
                // Four alike sides or corners are one line: `padding-*`, `border-*-width`.
                let general = |k: &str| k.split('-').map(|w| if ["top", "right", "bottom", "left"].contains(&w) { "*" } else { w }).collect::<Vec<_>>().join("-").replace("*-*", "*");
                let mut done = std::collections::HashSet::new();
                for (k, v) in &lines {
                    let g = general(k);
                    let alike = lines.iter().filter(|l| general(&l.0) == g && l.1 == *v).count() == 4;
                    if !alike {
                        out.push(format!("{k}: {v}"));
                    } else if done.insert(g.clone()) {
                        out.push(format!("{g}: {v}"));
                    }
                }
                for (k, v) in j["style"]["variables"].as_object().into_iter().flatten() {
                    out.push(format!("{k}: {}   <- {}", v["value"].as_str().unwrap_or(""), v["from"].as_str().unwrap_or("")));
                }
                return Ok(out.join("\n").into());
            }
        }
    }
    Err(if err.is_empty() { "no UILayer is shown".into() } else { err })
}

fn check(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let mut out = vec![];
    for l in chosen(&s.game.world, a)? {
        for d in s.game.ui(|w, u| u.check_layer(w, l))? {
            out.push(format!("{}:{}: {}: {}", d.file, d.line, d.level, d.message));
        }
    }
    out.dedup();
    Ok(if out.is_empty() { "no problems in the shown interface".to_string() } else { out.join("\n") }.into())
}

fn click(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let sel = a.text("selector");
    s.handle("step", json!({"input": format!("click {sel}; wait 2")}))
}

/// Visible UI elements that carry text, a value or can be used.
pub(crate) fn lines(s: &mut Session, short: bool) -> Vec<(String, Vec4)> {
    fn walk(e: &Json, short: bool, out: &mut Vec<(String, Vec4)>) {
        if e["visible"] == false {
            return;
        }
        let kids = e["children"].as_array().map_or(&[][..], Vec::as_slice);
        let text = e["text"].as_str().unwrap_or("").trim();
        if !text.is_empty() || e["focusable"] == true || e.get("value").is_some() {
            out.push((line(e, short), screen::rect(e)));
        }
        kids.iter().for_each(|k| walk(k, short, out));
    }
    let mut out = vec![];
    for l in screen::layers(&s.game.world) {
        if let Ok(t) = s.game.ui(|w, u| u.tree(w, l)) {
            walk(&t, short, &mut out);
        }
    }
    out
}

pub static COMMANDS: &[Command] = &[
    Command {
        name: "ui_tree",
        tool: "ui",
        params: &[
            p("selector", "string", "List only what this CSS selector matches."),
            p("layer", "string", "One UILayer node; default all that are shown."),
            p("depth", "int", "Levels to show."),
            p("hidden", "bool", "Look inside hidden elements too."),
            p("max", "int", "Most lines; default 120."),
        ],
        doc: "Elements with text, value, place on the screen and state.",
        example: r##"{"selector": "#hud .slot"}"##,
        run: tree,
    },
    Command {
        name: "ui_style",
        tool: "ui",
        params: &[p("selector", "string!", "Element; the first match counts."), p("property", "string", "One CSS property, also when it has its initial value.")],
        doc: "Computed style of an element, and which rule in which file and line gave each value.",
        example: r##"{"selector": "#play", "property": "color"}"##,
        run: style,
    },
    Command {
        name: "ui_check",
        tool: "ui",
        params: &[p("layer", "string", "One UILayer node; default all that are shown.")],
        doc: "Layout and CSS problems of the interface as it is now: cut text, overflow, low contrast, unknown properties.",
        example: "{}",
        run: check,
    },
    Command {
        name: "click",
        tool: "ui",
        params: &[p("selector", "string!", "Element, or a node of the scene.")],
        doc: "Click in the middle of an element and report what happened, as `step` does.",
        example: r##"{"selector": "#play"}"##,
        run: click,
    },
];
