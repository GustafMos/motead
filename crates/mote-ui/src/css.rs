//! Style sheets: rules, selectors, `@media`, `@keyframes`, `@font-face`.

use crate::html::{entities, tag_names};
use crate::props;
use crate::value::Val;
use crate::Diag;
use mote_core::registry::suggest;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Debug, Default)]
pub struct Sheet {
    pub file: Rc<str>,
    pub rules: Vec<Rule>,
    pub keyframes: BTreeMap<String, Rc<Keyframes>>,
    /// Family name and font file.
    pub fonts: Vec<(String, String, u32)>,
    pub imports: Vec<(String, u32)>,
}

#[derive(Debug)]
pub struct Rule {
    pub selectors: Vec<Selector>,
    pub decls: Vec<Decl>,
    pub media: Vec<Rc<Media>>,
    /// `@container` around the rule: a name or nothing, and what its size must be.
    pub containers: Vec<(Option<Rc<str>>, Rc<Media>)>,
    pub file: Rc<str>,
    pub line: u32,
}

#[derive(Debug)]
pub struct Keyframes {
    /// Offset 0..1 and what applies there.
    pub frames: Vec<(f32, Vec<Decl>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Decl {
    /// Property as written, for messages.
    pub name: Rc<str>,
    pub what: What,
    pub important: bool,
    /// Gives way to every rule, as attributes such as `fill` do.
    pub weak: bool,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Set(Rc<Vec<(usize, Val)>>),
    /// Contains `var()`: parsed once the variables are known.
    Late(Rc<str>),
    /// `--name: text`
    Var(Rc<str>),
}

/// Conditions joined by `and`, each a feature, minimum/maximum flag and length in pixels.
#[derive(Debug)]
pub struct Media {
    alternatives: Vec<Vec<Cond>>,
}
#[derive(Debug)]
enum Cond {
    Width(std::cmp::Ordering, f32),
    Height(std::cmp::Ordering, f32),
    Landscape(bool),
    /// `prefers-reduced-motion: reduce`, or `no-preference`.
    Still(bool),
}

impl Media {
    pub fn matches(&self, w: f32, h: f32, still: bool) -> bool {
        self.alternatives.iter().any(|a| a.iter().all(|c| match c {
            Cond::Width(o, v) => w == *v || w.total_cmp(v) == *o,
            Cond::Height(o, v) => h == *v || h.total_cmp(v) == *o,
            Cond::Landscape(l) => (w >= h) == *l,
            Cond::Still(s) => still == *s,
        }))
    }
}

// ---------------------------------------------------------------- selectors

#[derive(Debug, Clone)]
pub struct Selector {
    pub text: Rc<str>,
    /// Right to left. The combinator says how each part relates to the one after it.
    pub parts: Vec<(Comb, Compound)>,
    pub specificity: (u16, u16, u16),
    /// `::before`, `::value`, ... of the element the parts describe.
    pub pseudo: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Comb {
    /// Rightmost part.
    Subject,
    Descendant,
    Child,
    Next,
    Later,
}

#[derive(Debug, Clone, Default)]
pub struct Compound {
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<(String, char, String)>,
    pub pseudos: Vec<Pseudo>,
}

#[derive(Debug, Clone)]
pub enum Pseudo {
    State(u16),
    /// Position `a*n + b`, counted from the end when the first flag is set, and among elements
    /// of the same kind when the second is.
    Nth(i32, i32, bool, bool),
    /// Something that stands in the given relation to the element.
    Has(Vec<(Comb, Selector)>),
    Not(Vec<Compound>),
    Is(Vec<Compound>),
    Root,
    Empty,
}

pub const HOVER: u16 = 1;
pub const ACTIVE: u16 = 2;
pub const FOCUS: u16 = 4;
pub const FOCUS_WITHIN: u16 = 8;
pub const DISABLED: u16 = 16;
pub const ENABLED: u16 = 32;
pub const CHECKED: u16 = 64;
/// The player drags the element; it could be dropped here; it would be dropped here now.
pub const DRAGGING: u16 = 128;
pub const DROP_READY: u16 = 256;
pub const DROP_OVER: u16 = 512;

/// Parts of controls and generated boxes that can be styled.
pub const PSEUDO_ELEMENTS: &[(&str, &str)] = &[
    ("before", "::before"), ("after", "::after"), ("value", "::value"), ("thumb", "::thumb"), ("mark", "::mark"), ("placeholder", "::placeholder"),
    ("options", "::options"), ("arrow", "::arrow"), ("selection", "::selection"), ("backdrop", "::backdrop"), ("tooltip", "::tooltip"),
    ("-webkit-slider-thumb", "::thumb"), ("-webkit-progress-value", "::value"), ("-moz-range-progress", "::value"),
];

/// What a selector is tested against; implemented by the element tree.
pub trait Tree {
    fn parent(&self, e: usize) -> Option<usize>;
    fn previous(&self, e: usize) -> Option<usize>;
    /// Position among element siblings from 1, and their number.
    fn position(&self, e: usize) -> (i32, i32);
    fn tag(&self, e: usize) -> &str;
    fn id(&self, e: usize) -> Option<&str>;
    fn has_class(&self, e: usize, class: &str) -> bool;
    fn attr(&self, e: usize, name: &str) -> Option<&str>;
    fn children(&self, e: usize) -> &[usize];
    fn state(&self, e: usize) -> u16;
    fn is_empty(&self, e: usize) -> bool;
}

impl Compound {
    pub fn matches<T: Tree>(&self, t: &T, e: usize) -> bool {
        self.tag.as_ref().is_none_or(|g| g == t.tag(e) || g == "html" && t.parent(e).is_none())
            && self.id.as_ref().is_none_or(|i| t.id(e) == Some(i))
            && self.classes.iter().all(|c| t.has_class(e, c))
            && self.attrs.iter().all(|(n, op, v)| t.attr(e, n).is_some_and(|a| match op {
                '=' => a == v,
                '^' => a.starts_with(v.as_str()),
                '$' => a.ends_with(v.as_str()),
                '*' => a.contains(v.as_str()),
                '~' => a.split_whitespace().any(|w| w == v),
                _ => true,
            }))
            && self.pseudos.iter().all(|p| match p {
                Pseudo::State(s) => t.state(e) & s != 0,
                Pseudo::Nth(a, b, last, same) => {
                    let (i, n) = if *same { same_kind(t, e) } else { t.position(e) };
                    let i = if *last { n + 1 - i } else { i } - b;
                    if *a == 0 { i == 0 } else { i % a == 0 && i / a >= 0 }
                }
                Pseudo::Not(c) => !c.iter().any(|c| c.matches(t, e)),
                Pseudo::Is(c) => c.iter().any(|c| c.matches(t, e)),
                Pseudo::Has(l) => l.iter().any(|(comb, s)| has(t, e, *comb, s)),
                Pseudo::Root => t.parent(e).is_none(),
                Pseudo::Empty => t.is_empty(e),
            })
    }
}

/// Position among siblings with the same tag, and their number.
fn same_kind<T: Tree>(t: &T, e: usize) -> (i32, i32) {
    let Some(p) = t.parent(e) else { return (1, 1) };
    let (mut at, mut n) = (1, 0);
    for c in t.children(p).iter().filter(|c| t.tag(**c) == t.tag(e)) {
        n += 1;
        if *c == e {
            at = n;
        }
    }
    (at, n)
}

fn has<T: Tree>(t: &T, e: usize, comb: Comb, s: &Selector) -> bool {
    // The leftmost part must be related to `e` itself.
    let anchor = |x: usize| match comb {
        Comb::Child => t.parent(x) == Some(e),
        Comb::Next => t.previous(x) == Some(e),
        Comb::Later => std::iter::successors(t.previous(x), |x| t.previous(*x)).any(|x| x == e),
        _ => std::iter::successors(t.parent(x), |x| t.parent(*x)).any(|x| x == e),
    };
    fn inside<T: Tree>(t: &T, e: usize, f: &mut dyn FnMut(usize) -> bool) -> bool {
        t.children(e).iter().any(|c| !t.tag(*c).starts_with(['#', ':']) && (f(*c) || inside(t, *c, f)))
    }
    let from = if matches!(comb, Comb::Next | Comb::Later) { t.parent(e) } else { Some(e) };
    from.is_some_and(|from| inside(t, from, &mut |x| s.parts[0].1.matches(t, x) && s.rest(t, x, 1, &anchor)))
}

impl Compound {
    /// Every compound in here, also those inside `:not()`, `:is()` and `:has()`.
    pub fn each(&self, f: &mut dyn FnMut(&Compound)) {
        f(self);
        for p in &self.pseudos {
            match p {
                Pseudo::Not(l) | Pseudo::Is(l) => l.iter().for_each(|c| c.each(f)),
                Pseudo::Has(l) => l.iter().flat_map(|s| &s.1.parts).for_each(|c| c.1.each(f)),
                _ => {}
            }
        }
    }
}

impl Selector {
    /// Test the parts, ignoring the pseudo-element.
    pub fn matches<T: Tree>(&self, t: &T, e: usize) -> bool {
        self.parts[0].1.matches(t, e) && self.rest(t, e, 1, &|_| true)
    }
    fn rest<T: Tree>(&self, t: &T, e: usize, i: usize, first: &dyn Fn(usize) -> bool) -> bool {
        let Some((comb, c)) = self.parts.get(i) else { return first(e) };
        let step = |x| if matches!(comb, Comb::Descendant | Comb::Child) { t.parent(x) } else { t.previous(x) };
        let once = matches!(comb, Comb::Child | Comb::Next);
        let mut at = step(e);
        while let Some(x) = at {
            if c.matches(t, x) && self.rest(t, x, i + 1, first) {
                return true;
            }
            if once {
                return false;
            }
            at = step(x);
        }
        false
    }

    /// Everything named in the selector: `(kind, name)` with kind `#`, `.` or ` ` for tags.
    pub fn names(&self) -> Vec<(char, &str)> {
        let mut v = vec![];
        for (_, c) in &self.parts {
            v.extend(c.tag.iter().map(|t| (' ', t.as_str())));
            v.extend(c.id.iter().map(|t| ('#', t.as_str())));
            v.extend(c.classes.iter().map(|t| ('.', t.as_str())));
        }
        v
    }
}

/// Split at commas outside brackets.
fn split_list(s: &str) -> Vec<&str> {
    let mut depth = 0;
    s.split(|c| {
        depth += (c == '(' || c == '[') as i32 - (c == ')' || c == ']') as i32;
        c == ',' && depth == 0
    }).collect()
}

pub fn parse_selectors(s: &str) -> Result<Vec<Selector>, String> {
    split_list(s).into_iter().map(|s| parse_selector(s.trim())).collect()
}

fn parse_selector(s: &str) -> Result<Selector, String> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut parts: Vec<(Comb, Compound)> = vec![];
    let mut comb = Comb::Subject;
    let mut pseudo = None;
    if c.is_empty() {
        return Err("empty selector".into());
    }
    loop {
        if pseudo.is_some() {
            return Err(format!("`{s}`: a pseudo-element must come last"));
        }
        let (compound, p) = compound(&c, &mut i, s)?;
        pseudo = p;
        // Store how the previous part relates to its right neighbour.
        if let Some(last) = parts.last_mut() {
            last.0 = comb;
        }
        parts.push((Comb::Subject, compound));
        let space = c.get(i).is_some_and(|c| c.is_whitespace());
        while c.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        comb = match c.get(i) {
            None => break,
            Some('>') => Comb::Child,
            Some('+') => Comb::Next,
            Some('~') => Comb::Later,
            Some(_) if space => {
                comb = Comb::Descendant;
                continue;
            }
            Some(x) => return Err(format!("unexpected `{x}` in selector `{s}`")),
        };
        i += 1;
        while c.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
    }
    parts.reverse();
    let mut spec = (0, 0, pseudo.is_some() as u16);
    parts.iter().for_each(|p| weigh(&p.1, &mut spec));
    Ok(Selector { text: s.into(), parts, specificity: spec, pseudo })
}

fn weigh(c: &Compound, s: &mut (u16, u16, u16)) {
    s.0 += c.id.is_some() as u16;
    s.1 += (c.classes.len() + c.attrs.len()) as u16;
    s.2 += c.tag.is_some() as u16;
    for p in &c.pseudos {
        match p {
            Pseudo::Not(l) | Pseudo::Is(l) => {
                let best = l.iter().map(|c| {
                    let mut s = (0, 0, 0);
                    weigh(c, &mut s);
                    s
                }).max().unwrap_or_default();
                *s = (s.0 + best.0, s.1 + best.1, s.2 + best.2);
            }
            Pseudo::Has(l) => {
                let best = l.iter().map(|s| s.1.specificity).max().unwrap_or_default();
                *s = (s.0 + best.0, s.1 + best.1, s.2 + best.2);
            }
            _ => s.1 += 1,
        }
    }
}

fn name(c: &[char], i: &mut usize) -> String {
    let start = *i;
    while c.get(*i).is_some_and(|c| c.is_alphanumeric() || matches!(c, '-' | '_') || *c as u32 > 127) {
        *i += 1;
    }
    c[start..*i].iter().collect()
}

fn compound(c: &[char], i: &mut usize, all: &str) -> Result<(Compound, Option<&'static str>), String> {
    let mut out = Compound::default();
    let start = *i;
    let mut pseudo = None;
    if c.get(*i) == Some(&'*') {
        *i += 1;
    } else {
        let n = name(c, i).to_ascii_lowercase();
        if !n.is_empty() {
            if !tag_names().any(|t| t == n) {
                let hint = suggest(&n, tag_names()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_else(|| format!(" For a class write `.{n}`, for an id `#{n}`."));
                return Err(format!("no element <{n}> exists, in selector `{all}`.{hint}"));
            }
            out.tag = Some(n);
        }
    }
    let need = |n: String, what: &str| if n.is_empty() { Err(format!("a name is missing after `{what}` in selector `{all}`")) } else { Ok(n) };
    loop {
        match c.get(*i) {
            Some('.') => {
                *i += 1;
                out.classes.push(need(name(c, i), ".")?);
            }
            Some('#') => {
                *i += 1;
                out.id = Some(need(name(c, i), "#")?);
            }
            Some('[') => {
                let end = c[*i..].iter().position(|x| *x == ']').ok_or_else(|| format!("missing `]` in selector `{all}`"))? + *i;
                let inner: String = c[*i + 1..end].iter().collect();
                *i = end + 1;
                out.attrs.push(match inner.split_once('=') {
                    None => (inner.trim().to_ascii_lowercase(), ' ', String::new()),
                    Some((n, v)) => {
                        let op = n.chars().last().filter(|c| "^$*~".contains(*c));
                        (n.trim_end_matches(['^', '$', '*', '~']).trim().to_ascii_lowercase(), op.unwrap_or('='), v.trim().trim_matches(['"', '\'']).into())
                    }
                });
            }
            Some(':') if c.get(*i + 1) == Some(&':') || matches!(c[*i + 1..].iter().take(6).collect::<String>().as_str(), "before" | "after") => {
                *i += if c.get(*i + 1) == Some(&':') { 2 } else { 1 };
                let n = name(c, i);
                pseudo = Some(PSEUDO_ELEMENTS.iter().find(|p| p.0 == n).map(|p| p.1).ok_or_else(|| {
                    let mut known: Vec<_> = PSEUDO_ELEMENTS.iter().map(|p| p.1).collect();
                    known.sort();
                    known.dedup();
                    format!("no pseudo-element `::{n}`; there are {}", known.join(", "))
                })?);
                // `::thumb:hover` means the hovered control's thumb.
            }
            Some(':') => {
                *i += 1;
                let n = name(c, i).to_ascii_lowercase();
                let mut arg = String::new();
                if c.get(*i) == Some(&'(') {
                    let (from, mut depth) = (*i + 1, 0);
                    while *i < c.len() {
                        depth += (c[*i] == '(') as i32 - (c[*i] == ')') as i32;
                        *i += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    if depth != 0 {
                        return Err(format!("missing `)` in selector `{all}`"));
                    }
                    arg = c[from..*i - 1].iter().collect();
                }
                let list = |arg: &str| -> Result<Vec<Compound>, String> {
                    parse_selectors(arg)?.into_iter().map(|mut s| {
                        if s.parts.len() == 1 && s.pseudo.is_none() { Ok(s.parts.remove(0).1) } else { Err(format!("`:{n}()` takes simple selectors such as `.a` or `#b.c`")) }
                    }).collect()
                };
                let p = match n.as_str() {
                    "hover" => Pseudo::State(HOVER),
                    "active" => Pseudo::State(ACTIVE),
                    "focus" | "focus-visible" => Pseudo::State(FOCUS),
                    "focus-within" => Pseudo::State(FOCUS_WITHIN),
                    "disabled" => Pseudo::State(DISABLED),
                    "enabled" => Pseudo::State(ENABLED),
                    "checked" => Pseudo::State(CHECKED),
                    "dragging" => Pseudo::State(DRAGGING),
                    "drop-ready" => Pseudo::State(DROP_READY),
                    "drop-over" => Pseudo::State(DROP_OVER),
                    "first-child" | "first-of-type" => Pseudo::Nth(0, 1, false, n.ends_with("type")),
                    "last-child" | "last-of-type" => Pseudo::Nth(0, 1, true, n.ends_with("type")),
                    "only-child" | "only-of-type" => {
                        out.pseudos.push(Pseudo::Nth(0, 1, false, n.ends_with("type")));
                        Pseudo::Nth(0, 1, true, n.ends_with("type"))
                    }
                    "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                        let (a, b) = nth(&arg).ok_or_else(|| format!("`:{n}({arg})`: write a number, odd, even or 3n+1"))?;
                        Pseudo::Nth(a, b, n.contains("last"), n.ends_with("type"))
                    }
                    "has" => Pseudo::Has(split_list(&arg).into_iter().map(|s| {
                        let (comb, rest) = match s.trim().chars().next() {
                            Some('>') => (Comb::Child, &s.trim()[1..]),
                            Some('+') => (Comb::Next, &s.trim()[1..]),
                            Some('~') => (Comb::Later, &s.trim()[1..]),
                            _ => (Comb::Descendant, s),
                        };
                        let inner = parse_selector(rest.trim())?;
                        if inner.pseudo.is_some() { Err(format!("`:has()` cannot look for `{}`", inner.text)) } else { Ok((comb, inner)) }
                    }).collect::<Result<_, String>>()?),
                    "not" => Pseudo::Not(list(&arg)?),
                    "is" | "where" => Pseudo::Is(list(&arg)?),
                    "root" => Pseudo::Root,
                    "empty" => Pseudo::Empty,
                    _ => {
                        let known = ["hover", "active", "focus", "focus-visible", "focus-within", "disabled", "enabled", "checked", "first-child", "last-child", "only-child", "nth-child", "nth-last-child", "first-of-type", "last-of-type", "only-of-type", "nth-of-type", "nth-last-of-type", "not", "is", "has", "root", "empty", "dragging", "drop-ready", "drop-over"];
                        let hint = suggest(&n, known).map(|s| format!(" Did you mean `:{s}`?")).unwrap_or_else(|| format!(" There are :{}.", known.join(" :")));
                        return Err(format!("no pseudo-class `:{n}`.{hint}"));
                    }
                };
                out.pseudos.push(p);
            }
            _ => break,
        }
    }
    if *i == start {
        return Err(match c.get(*i) {
            Some(x) => format!("unexpected `{x}` in selector `{all}`"),
            None => format!("selector `{all}` ends too early"),
        });
    }
    Ok((out, pseudo))
}

fn nth(s: &str) -> Option<(i32, i32)> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    match s.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    match s.split_once('n') {
        None => Some((0, s.parse().ok()?)),
        Some((a, b)) => {
            let a = match a {
                "" | "+" => 1,
                "-" => -1,
                a => a.parse().ok()?,
            };
            Some((a, if b.is_empty() { 0 } else { b.parse().ok()? }))
        }
    }
}

// ---------------------------------------------------------------- sheets

struct Src<'a> {
    file: Rc<str>,
    /// Line of the first character.
    line: u32,
    text: &'a str,
}

impl Src<'_> {
    fn line_at(&self, i: usize) -> u32 {
        self.line + self.text.as_bytes()[..i].iter().filter(|b| **b == b'\n').count() as u32
    }
}

/// Blank out comments, keeping line numbers.
fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && rest.starts_with("/*") {
            let end = rest.find("*/").map_or(rest.len(), |e| e + 2);
            out.extend(rest[..end].chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
            rest = &rest[end..];
            continue;
        }
        match quote {
            Some(q) if q == c || c == '\n' => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// First of `stops` outside strings and parentheses.
fn scan(s: &str, stops: &[char]) -> Option<usize> {
    let (mut quote, mut depth) = (None, 0);
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => {
                if q == c {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            None if stops.contains(&c) && depth <= 0 => return Some(i),
            None if c == '(' => depth += 1,
            None if c == ')' => depth -= 1,
            None if (c == '{' || c == '}') && stops.contains(&c) => return Some(i),
            None => {}
        }
    }
    None
}

/// Index of the brace that closes the block starting after `{`.
fn block_end(s: &str) -> Option<usize> {
    let (mut quote, mut depth) = (None, 1);
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if q == c => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '{' => depth += 1,
            None if c == '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            None => {}
        }
    }
    None
}

pub fn parse_sheet(file: &str, first_line: u32, text: &str, diags: &mut Vec<Diag>) -> Sheet {
    let clean = strip_comments(text);
    let mut out = Sheet { file: file.into(), ..Default::default() };
    rules(&Src { file: file.into(), line: first_line, text: &clean }, &Around::default(), &mut out, diags);
    out
}

/// What encloses a rule.
#[derive(Clone, Default)]
struct Around {
    media: Vec<Rc<Media>>,
    containers: Vec<(Option<Rc<str>>, Rc<Media>)>,
    /// Selector of the rule that this one is nested in.
    parent: Option<String>,
}

/// Selector of a nested rule as it would be written on its own.
fn nest(parent: &str, own: &str) -> String {
    let mut out: Vec<String> = vec![];
    for p in split_list(parent) {
        for c in split_list(own) {
            let (p, c) = (p.trim(), c.trim());
            out.push(if c.contains('&') { c.replace('&', p) } else { format!("{p} {c}") });
        }
    }
    out.join(", ")
}

fn rules(s: &Src, around: &Around, out: &mut Sheet, diags: &mut Vec<Diag>) {
    let mut at = 0;
    while at < s.text.len() {
        let rest = &s.text[at..];
        let skip = rest.len() - rest.trim_start().len();
        at += skip;
        let rest = &s.text[at..];
        if rest.is_empty() {
            return;
        }
        let line = s.line_at(at);
        let Some(p) = scan(rest, &['{', ';', '}']) else {
            diags.push(Diag::warning(&s.file, line, format!("`{}` has no {{ }} block", rest.trim())));
            return;
        };
        let prelude = rest[..p].trim();
        let stop = rest.as_bytes()[p];
        if stop != b'{' {
            at += p + 1;
            if let Some(i) = prelude.strip_prefix("@import") {
                let path = i.trim().trim_start_matches("url(").trim_end_matches(')').trim_matches(['"', '\'']);
                out.imports.push((path.into(), line));
            } else if stop == b'}' {
                diags.push(Diag::warning(&s.file, line, "`}` closes nothing".into()));
            } else if !prelude.starts_with("@charset") {
                diags.push(Diag::warning(&s.file, line, format!("`{prelude};` is outside a rule")));
            }
            continue;
        }
        let body_at = at + p + 1;
        let end = block_end(&s.text[body_at..]).map(|e| body_at + e);
        if end.is_none() {
            diags.push(Diag::warning(&s.file, line, format!("the block of `{prelude}` is never closed")));
        }
        let body_end = end.unwrap_or(s.text.len());
        let body = Src { file: s.file.clone(), line: s.line_at(body_at), text: &s.text[body_at..body_end] };
        at = body_end + 1;
        if prelude.starts_with("@media") || prelude.starts_with("@container") {
            enclosed(prelude, &body, line, around, out, diags);
        } else if let Some(n) = prelude.strip_prefix("@keyframes") {
            keyframes(&body, n.trim(), out, diags);
        } else if prelude == "@font-face" {
            font_face(&body, line, out, diags);
        } else if prelude.starts_with('@') {
            let n = prelude.split_whitespace().next().unwrap_or("@");
            diags.push(Diag::warning(&s.file, line, format!("`{n}` is not supported; there are @media, @container, @keyframes, @font-face and @import")));
        } else {
            style_rule(prelude, &body, line, around, out, diags);
        }
    }
}

/// `@media` and `@container`, around rules or inside one.
fn enclosed(prelude: &str, body: &Src, line: u32, around: &Around, out: &mut Sheet, diags: &mut Vec<Diag>) {
    let mut inner = around.clone();
    let (what, r) = match prelude.strip_prefix("@media") {
        Some(q) => ("@media", parse_media(q).map(|m| inner.media.push(Rc::new(m)))),
        None => {
            let q = prelude["@container".len()..].trim();
            let (name, q) = q.split_at(q.find('(').unwrap_or(q.len()));
            let name = Some(name.trim()).filter(|n| !n.is_empty()).map(Rc::from);
            ("@container", parse_media(q).map(|m| inner.containers.push((name, Rc::new(m)))))
        }
    };
    match (r, &around.parent) {
        (Err(e), _) => diags.push(Diag::warning(&body.file, line, format!("{what}: {e}"))),
        (_, Some(p)) => style_rule(&p.clone(), body, line, &Around { parent: None, ..inner }, out, diags),
        _ => rules(body, &inner, out, diags),
    }
}

fn style_rule(prelude: &str, body: &Src, line: u32, around: &Around, out: &mut Sheet, diags: &mut Vec<Diag>) {
    let full = around.parent.as_ref().map_or_else(|| prelude.to_string(), |p| nest(p, prelude));
    match parse_selectors(&full) {
        Ok(selectors) => {
            let mut nested = vec![];
            let decls = declarations(body, &mut nested, diags);
            if !decls.is_empty() || nested.is_empty() {
                out.rules.push(Rule { selectors, decls, media: around.media.clone(), containers: around.containers.clone(), file: body.file.clone(), line });
            }
            let inner = Around { parent: Some(full), ..around.clone() };
            for (head, body) in nested {
                let line = body.line;
                if head.starts_with("@media") || head.starts_with("@container") {
                    enclosed(head, &body, line, &inner, out, diags);
                } else if head.starts_with('@') {
                    diags.push(Diag::warning(&body.file, line, format!("`{head}` cannot be inside a rule")));
                } else {
                    style_rule(head, &body, line, &inner, out, diags);
                }
            }
        }
        Err(e) => diags.push(Diag::warning(&body.file, line, e)),
    }
}

/// Declarations of a block. Rules inside it are left for the caller.
fn declarations<'a>(s: &Src<'a>, nested: &mut Vec<(&'a str, Src<'a>)>, diags: &mut Vec<Diag>) -> Vec<Decl> {
    let mut out = vec![];
    let mut at = 0;
    while at < s.text.len() {
        let rest = &s.text[at..];
        let end = scan(rest, &[';', '{']).unwrap_or(rest.len());
        let one = &rest[..end];
        let line = s.line_at(at + one.len() - one.trim_start().len());
        if rest[end..].starts_with('{') {
            let body = &rest[end + 1..];
            let len = block_end(body).unwrap_or(body.len());
            nested.push((one.trim(), Src { file: s.file.clone(), line: s.line_at(at + end), text: &body[..len] }));
            at += end + 1 + (len + 1).min(body.len());
            continue;
        }
        at += end + 1;
        if one.trim().is_empty() {
            continue;
        }
        match declaration(one, line) {
            Ok(d) => out.push(d),
            Err(e) => diags.push(Diag::warning(&s.file, line, e)),
        }
    }
    out
}

/// Parse `name: value`, without the semicolon.
fn declaration(s: &str, line: u32) -> Result<Decl, String> {
    let (name, value) = s.split_once(':').ok_or_else(|| format!("`{}` is not `property: value`", s.trim()))?;
    if value.contains('\n') && value.contains(':') && !value.contains("url") {
        return Err(format!("a `;` is missing after `{}`", s.trim().lines().next().unwrap_or("")));
    }
    make_decl(name.trim(), value, line)
}

pub fn make_decl(name: &str, value: &str, line: u32) -> Result<Decl, String> {
    let mut value = value.trim();
    let mut important = false;
    if let Some(v) = value.strip_suffix("important") {
        if let Some(v) = v.trim_end().strip_suffix('!') {
            (value, important) = (v.trim_end(), true);
        }
    }
    let what = if name.starts_with("--") {
        What::Var(value.into())
    } else if value.contains("var(") {
        if props::targets(name).is_none() {
            props::parse(name, "0")?;
        }
        What::Late(value.into())
    } else {
        What::Set(Rc::new(props::parse(&name.to_ascii_lowercase(), value)?))
    };
    let name = if name.starts_with("--") { name.into() } else { name.to_ascii_lowercase().into() };
    Ok(Decl { name, what, important, weak: false, line })
}

/// Contents of a `style` attribute.
pub fn inline(text: &str, file: &str, line: u32, diags: &mut Vec<Diag>) -> Vec<Decl> {
    declarations(&Src { file: file.into(), line, text: &entities(text) }, &mut vec![], diags)
}

fn keyframes(s: &Src, name: &str, out: &mut Sheet, diags: &mut Vec<Diag>) {
    let mut frames = vec![];
    let mut at = 0;
    while let Some(p) = scan(&s.text[at..], &['{']) {
        let head = s.text[at..at + p].trim();
        let line = s.line_at(at + p);
        let from = at + p + 1;
        let end = from + block_end(&s.text[from..]).unwrap_or(s.text.len() - from);
        let decls = declarations(&Src { file: s.file.clone(), line: s.line_at(from), text: &s.text[from..end] }, &mut vec![], diags);
        for h in head.split(',') {
            let t = match h.trim() {
                "from" => Some(0.0),
                "to" => Some(1.0),
                h => h.strip_suffix('%').and_then(|h| h.trim().parse::<f32>().ok()).map(|p| p / 100.0),
            };
            match t {
                Some(t) if (0.0..=1.0).contains(&t) => frames.push((t, decls.clone())),
                _ => diags.push(Diag::warning(&s.file, line, format!("@keyframes {name}: expected from, to or a percentage, got `{}`", h.trim()))),
            }
        }
        at = (end + 1).min(s.text.len());
    }
    frames.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.keyframes.insert(name.trim_matches(['"', '\'']).into(), Rc::new(Keyframes { frames }));
}

fn font_face(s: &Src, line: u32, out: &mut Sheet, diags: &mut Vec<Diag>) {
    let (mut family, mut src) = (None, None);
    for d in s.text.split(';') {
        let Some((n, v)) = d.split_once(':') else { continue };
        match n.trim() {
            "font-family" => family = Some(v.trim().trim_matches(['"', '\'']).to_string()),
            "src" => src = v.split("url(").nth(1).and_then(|v| v.split(')').next()).map(|v| v.trim().trim_matches(['"', '\'']).to_string()),
            // Weight and style are read from the font file itself.
            _ => {}
        }
    }
    match (family, src) {
        (Some(f), Some(s)) => out.fonts.push((f, s, line)),
        _ => diags.push(Diag::warning(&s.file, line, "@font-face needs font-family and src: url(\"fonts/name.ttf\")".into())),
    }
}

fn parse_media(q: &str) -> Result<Media, String> {
    use std::cmp::Ordering::*;
    let alternatives = q.split(',').map(|a| {
        a.split(" and ").map(str::trim).filter(|c| !matches!(*c, "screen" | "all" | "only screen")).map(|c| {
            let bad = || format!("`{c}` is not supported; use (min-width: 800px), (max-height: 600px) (orientation: portrait) or (prefers-reduced-motion: reduce)");
            let inner = c.strip_prefix('(').and_then(|c| c.strip_suffix(')')).ok_or_else(bad)?;
            // `width < 600px` says the same as `max-width: 600px`.
            let range = inner.split_once(['<', '>']).map(|(n, v)| (format!("{}-{}", if inner.contains('<') { "max" } else { "min" }, n.trim()), v.trim_start_matches('=')));
            let (n, v) = range.or_else(|| inner.split_once(':').map(|(n, v)| (n.to_string(), v))).ok_or_else(bad)?;
            let v = v.trim();
            // `inline-size` is what a container calls its width.
            let n = n.replace("inline-size", "width").replace("block-size", "height");
            if n.trim() == "prefers-reduced-motion" {
                return Ok(Cond::Still(v == "reduce"));
            }
            if n.trim() == "orientation" {
                return Ok(Cond::Landscape(v == "landscape"));
            }
            let px: f32 = v.strip_suffix("px").and_then(|v| v.trim().parse().ok()).ok_or_else(|| format!("`{v}`: sizes in @media are in px"))?;
            Ok(match n.trim() {
                "min-width" => Cond::Width(Greater, px),
                "max-width" => Cond::Width(Less, px),
                "width" => Cond::Width(Equal, px),
                "min-height" => Cond::Height(Greater, px),
                "max-height" => Cond::Height(Less, px),
                "height" => Cond::Height(Equal, px),
                _ => return Err(bad()),
            })
        }).collect::<Result<Vec<_>, String>>()
    }).collect::<Result<Vec<_>, _>>()?;
    Ok(Media { alternatives })
}
