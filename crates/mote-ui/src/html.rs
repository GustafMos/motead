//! Markup parser. Accepts the HTML that makes sense in a game and explains everything else.

use crate::expr::{Expr, Template};
use crate::Diag;
use mote_core::registry::suggest;
use std::rc::Rc;

/// One element or text of the markup, before data is filled in.
#[derive(Debug)]
pub struct Tpl {
    /// Tag name; `#text` for text.
    pub tag: &'static str,
    pub attrs: Vec<(String, Template)>,
    pub text: Template,
    pub show_if: Option<Expr>,
    pub repeat: Option<Repeat>,
    pub children: Vec<Tpl>,
    pub file: Rc<str>,
    pub line: u32,
}

#[derive(Debug)]
pub struct Repeat {
    pub item: String,
    pub index: Option<String>,
    pub list: Expr,
}

/// Tags with the attributes they accept besides the global ones.
const TAGS: &[(&str, &[&str])] = &[
    ("body", &[]), ("div", &[]), ("span", &[]), ("p", &[]),
    ("h1", &[]), ("h2", &[]), ("h3", &[]), ("h4", &[]), ("h5", &[]), ("h6", &[]),
    ("header", &[]), ("footer", &[]), ("main", &[]), ("section", &[]), ("nav", &[]), ("aside", &[]), ("article", &[]),
    ("button", &["type"]), ("input", &["type", "value", "min", "max", "step", "checked", "placeholder", "maxlength", "readonly"]),
    ("select", &["value"]), ("option", &["value", "selected"]), ("progress", &["value", "max"]),
    ("img", &["src", "alt", "width", "height"]), ("label", &["for"]), ("ul", &[]), ("ol", &[]), ("li", &[]), ("br", &[]), ("hr", &[]),
    ("b", &[]), ("strong", &[]), ("i", &[]), ("em", &[]), ("u", &[]), ("s", &[]), ("small", &[]), ("code", &[]), ("pre", &[]), ("sub", &[]), ("sup", &[]), ("mark", &[]),
    ("details", &["open"]), ("summary", &[]), ("dialog", &["open"]),
    ("svg", &["viewbox", "width", "height", "xmlns", "preserveaspectratio", "fill", "fill-rule", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-dasharray", "opacity"]), ("g", SHAPE), ("path", SHAPE), ("circle", SHAPE), ("ellipse", SHAPE), ("line", SHAPE), ("rect", SHAPE), ("polygon", SHAPE), ("polyline", SHAPE),
    ("link", &["rel", "href"]), ("style", &[]), ("title", &[]), ("meta", &["charset", "name", "content"]), ("html", &["lang"]), ("head", &[]),
    ("component", &["src"]), ("include", &["src"]), ("slot", &[]),
];
const GLOBAL: &[&str] = &["id", "class", "style", "disabled", "hidden", "tabindex", "title", "draggable", "data-drag", "data-drop", "data-handle", "data-if", "data-for"];
const SHAPE: &[&str] = &["d", "cx", "cy", "r", "rx", "ry", "x", "y", "x1", "y1", "x2", "y2", "width", "height", "points", "transform", "fill", "fill-rule", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-dasharray", "stroke-dashoffset", "opacity"];
/// Attributes of shapes that are CSS properties.
pub const LOOKS: &[&str] = &["fill", "fill-rule", "stroke", "stroke-width", "stroke-linecap", "stroke-dasharray", "stroke-dashoffset", "opacity"];

/// A drawn part of an `<svg>`.
pub fn is_shape(tag: &str) -> bool {
    matches!(tag, "g" | "path" | "circle" | "ellipse" | "line" | "rect" | "polygon" | "polyline")
}
const VOID: &[&str] = &["br", "hr", "img", "input", "link", "meta"];

pub fn tag_names() -> impl Iterator<Item = &'static str> {
    TAGS.iter().map(|t| t.0)
}

fn hint<'a>(word: &str, options: impl IntoIterator<Item = &'a str>) -> String {
    suggest(word, options).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default()
}

struct Parser<'a> {
    src: &'a str,
    at: usize,
    file: Rc<str>,
    diags: &'a mut Vec<Diag>,
}

/// Parse a file. Problems are reported and skipped, so the rest still shows.
pub fn parse(file: &str, src: &str, diags: &mut Vec<Diag>) -> Vec<Tpl> {
    let mut p = Parser { src, at: 0, file: file.into(), diags };
    let mut out = vec![];
    while p.at < src.len() {
        p.children(&mut vec![], &mut out);
        if let Some(end) = p.rest().strip_prefix("</") {
            let name = end.split('>').next().unwrap_or("").to_string();
            p.error(p.at, format!("`</{name}>` closes nothing"));
            p.at += 2 + name.len() + 1;
        }
    }
    out
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        self.src.get(self.at..).unwrap_or("")
    }
    fn line(&self, at: usize) -> u32 {
        self.src.as_bytes()[..at.min(self.src.len())].iter().filter(|b| **b == b'\n').count() as u32 + 1
    }
    fn error(&mut self, at: usize, message: String) {
        let line = self.line(at);
        self.diags.push(Diag::error(&self.file, line, message));
    }
    fn skip_space(&mut self) {
        self.at += self.rest().len() - self.rest().trim_start().len();
    }

    /// Parse until the closing tag of one of `open`, which is left for the caller.
    fn children(&mut self, open: &mut Vec<String>, out: &mut Vec<Tpl>) {
        loop {
            let rest = self.rest();
            if rest.is_empty() {
                return;
            }
            let Some(lt) = find_tag(rest) else {
                self.text(rest, out);
                self.at = self.src.len();
                return;
            };
            if lt > 0 {
                self.text(&rest[..lt], out);
                self.at += lt;
            }
            let rest = self.rest();
            if rest.starts_with("<!--") {
                match rest.find("-->") {
                    Some(e) => self.at += e + 3,
                    None => {
                        self.error(self.at, "comment without `-->`".into());
                        self.at = self.src.len();
                    }
                }
            } else if rest.starts_with("<!") {
                self.at += rest.find('>').map_or(rest.len(), |i| i + 1);
            } else if let Some(end) = rest.strip_prefix("</") {
                let name = end.split('>').next().unwrap_or("").trim().to_ascii_lowercase();
                if open.is_empty() || open.contains(&name) {
                    return;
                }
                self.error(self.at, format!("`</{name}>` closes nothing; `<{}>` is open here", open.last().map_or("", |s| s)));
                self.at += rest.find('>').map_or(rest.len(), |i| i + 1);
            } else {
                self.element(open, out);
            }
        }
    }

    fn text(&mut self, raw: &str, out: &mut Vec<Tpl>) {
        let at = self.at;
        match Template::parse(&entities(raw)) {
            Ok(text) => {
                let lead = raw.len() - raw.trim_start().len();
                let line = self.line(at + if lead == raw.len() { 0 } else { lead });
                out.push(Tpl { tag: "#text", attrs: vec![], text, show_if: None, repeat: None, children: vec![], file: self.file.clone(), line });
            }
            Err(e) => self.error(at + raw.find("{{").unwrap_or(0), e),
        }
    }

    fn element(&mut self, open: &mut Vec<String>, out: &mut Vec<Tpl>) {
        let start = self.at;
        let line = self.line(start);
        self.at += 1;
        let n = self.rest().find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).unwrap_or(self.rest().len());
        let name = self.rest()[..n].to_ascii_lowercase();
        self.at += n;
        let known = TAGS.iter().find(|t| t.0 == name);
        let tag = match known {
            Some(t) => t.0,
            None => {
                let why = match name.as_str() {
                    "script" => " Scripts are C# classes on nodes; connect the UILayer signals `clicked` and `changed`.".into(),
                    "a" => " Use <button> or a <span> with an id.".into(),
                    "textarea" => " Use <input type=\"text\">.".into(),
                    "canvas" | "video" => " Use <img> with a png, jpg, webp or svg file.".into(),
                    "table" | "tr" | "td" | "th" => " Use a <div> with display: grid.".into(),
                    "form" => " Use a <div>; inputs report through `changed` and `submitted`.".into(),
                    "text" | "tspan" => " Inside <svg> only shapes are drawn; put a <div> or <span> with the text over it.".into(),
                    "defs" | "use" | "symbol" | "lineargradient" | "radialgradient" | "mask" | "clippath" | "filter" => " Use plain shapes, or an <img> with the svg file.".into(),
                    n => hint(n, tag_names()),
                };
                self.error(start, format!("unknown element <{name}>, shown as <div>.{why}"));
                "div"
            }
        };
        let mut t = Tpl { tag, attrs: vec![], text: Template::default(), show_if: None, repeat: None, children: vec![], file: self.file.clone(), line };
        let mut closed = VOID.contains(&tag);
        loop {
            self.skip_space();
            let rest = self.rest();
            if let Some(r) = rest.strip_prefix("/>") {
                self.at = self.src.len() - r.len();
                closed = true;
                break;
            }
            if rest.starts_with('>') {
                self.at += 1;
                break;
            }
            if rest.is_empty() || rest.starts_with('<') {
                self.error(start, format!("<{name}> is missing its `>`"));
                break;
            }
            self.attribute(&mut t, known.map(|k| k.1));
        }
        if closed {
            out.push(t);
            return;
        }
        if tag == "style" || tag == "title" {
            let close = format!("</{tag}>");
            let end = self.rest().find(&close);
            if end.is_none() {
                self.error(start, format!("<{tag}> is never closed"));
            }
            let body = &self.rest()[..end.unwrap_or(self.rest().len())];
            t.text = Template::literal(body);
            t.line = self.line(self.at);
            self.at += body.len() + end.map_or(0, |_| close.len());
            out.push(t);
            return;
        }
        open.push(name.clone());
        self.children(open, &mut t.children);
        open.pop();
        let rest = self.rest();
        let end = rest.strip_prefix("</").map(|e| e.split('>').next().unwrap_or("").trim().to_ascii_lowercase());
        match end {
            Some(e) if e == name => self.at += rest.find('>').map_or(rest.len(), |i| i + 1),
            Some(e) => self.error(self.at, format!("`</{e}>` found, but <{name}> from line {line} is still open")),
            None => self.error(start, format!("<{name}> is never closed")),
        }
        out.push(t);
    }

    fn attribute(&mut self, t: &mut Tpl, known: Option<&'static [&'static str]>) {
        let start = self.at;
        let rest = self.rest();
        let n = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '<') || c == '/' && rest[1..].starts_with('>')).unwrap_or(rest.len()).max(1);
        let n = (n..=rest.len()).find(|i| rest.is_char_boundary(*i)).unwrap_or(rest.len());
        let name = rest[..n].to_ascii_lowercase();
        self.at += n;
        self.skip_space();
        let mut value = "";
        if self.rest().starts_with('=') {
            self.at += 1;
            self.skip_space();
            let r = self.rest();
            match r.chars().next() {
                Some(q @ ('"' | '\'')) => match r[1..].find(q) {
                    Some(e) => {
                        value = &r[1..1 + e];
                        self.at += e + 2;
                    }
                    None => {
                        self.error(start, format!("attribute {name} has no closing {q}"));
                        self.at = self.src.len();
                    }
                },
                _ => {
                    let e = r.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(r.len());
                    value = &r[..e];
                    self.at += e;
                }
            }
        }
        let component = matches!(t.tag, "component" | "include");
        let ok = component || GLOBAL.contains(&name.as_str()) || name.starts_with("data-") || name.starts_with("aria-") || name == "role" || known.map_or(suggest(&name, GLOBAL.iter().copied()).is_none(), |k| k.contains(&name.as_str()));
        if !ok {
            let why = if name.starts_with("on") {
                " Give the element an id and connect the UILayer signal `clicked` or `changed`.".into()
            } else {
                hint(&name, GLOBAL.iter().copied().chain(known.unwrap_or(&[]).iter().copied()))
            };
            return self.error(start, format!("<{}> has no attribute `{name}`.{why}", t.tag));
        }
        let value = entities(value);
        let r = match name.as_str() {
            "data-if" => Expr::parse(value.trim().trim_start_matches("{{").trim_end_matches("}}")).map(|e| t.show_if = Some(e)),
            "data-for" => repeat(&value).map(|r| t.repeat = Some(r)),
            _ => Template::parse(&value).map(|v| {
                let name = if component { name.replace('-', "_") } else { name.clone() };
                t.attrs.push((name, v));
            }),
        };
        if let Err(e) = r {
            self.error(start, format!("{name}: {e}"));
        }
    }
}

/// Next `<` that starts a tag, skipping those inside `{{a < b}}`.
fn find_tag(s: &str) -> Option<usize> {
    let mut from = 0;
    loop {
        let lt = s[from..].find('<')? + from;
        if let Some(b) = s[from..lt].rfind("{{") {
            if let Some(e) = s[from + b..].find("}}") {
                if from + b + e > lt {
                    from += b + e + 2;
                    continue;
                }
            }
        }
        if s[lt + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            return Some(lt);
        }
        from = lt + 1;
    }
}

fn repeat(s: &str) -> Result<Repeat, String> {
    const FORM: &str = "write `item in items` or `item, index in items`";
    let (vars, list) = s.split_once(" in ").ok_or(FORM)?;
    let mut names = vars.trim().trim_matches(['(', ')']).split(',').map(|n| n.trim().to_string());
    let item = names.next().unwrap_or_default();
    let index = names.next();
    let ok = |n: &String| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_');
    if !ok(&item) || index.as_ref().is_some_and(|i| !ok(i)) || names.next().is_some() {
        return Err(FORM.into());
    }
    Ok(Repeat { item, index, list: Expr::parse(list.trim().trim_start_matches("{{").trim_end_matches("}}"))? })
}

pub fn entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let c = end.and_then(|e| {
            let name = &rest[1..e];
            if let Some(n) = name.strip_prefix('#') {
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok()?,
                    None => n.parse().ok()?,
                };
                return char::from_u32(code);
            }
            const NAMED: &[(&str, char)] = &[
                ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", '\u{a0}'), ("copy", '©'), ("reg", '®'), ("trade", '™'),
                ("times", '×'), ("divide", '÷'), ("middot", '·'), ("bull", '•'), ("hellip", '…'), ("ndash", '–'), ("mdash", '—'), ("laquo", '«'), ("raquo", '»'),
                ("larr", '←'), ("uarr", '↑'), ("rarr", '→'), ("darr", '↓'), ("hearts", '♥'), ("spades", '♠'), ("clubs", '♣'), ("diams", '♦'),
                ("check", '✓'), ("star", '☆'), ("starf", '★'), ("euro", '€'), ("pound", '£'), ("deg", '°'), ("infin", '∞'), ("shy", '\u{ad}'),
            ];
            NAMED.iter().find(|n| n.0 == name).map(|n| n.1)
        });
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end.unwrap() + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}
