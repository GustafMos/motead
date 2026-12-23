//! CSS values: tokens, the dynamic value type `Val`, units, interpolation and printing.

use mote_core::glam::Vec4;
use mote_core::value::{parse_color, COLOR_NAMES};
use serde::{Deserialize, Serialize};
use std::rc::Rc;

// ---------------------------------------------------------------- tokens

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(String),
    Num(f32),
    /// Number with a unit; `%` counts as one.
    Dim(f32, String),
    Hash(String),
    Str(String),
    Func(String, Vec<Tok>),
    Delim(char),
}

/// Split a value into tokens. White space only separates.
pub fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let out = tokens(&c, &mut i, false)?;
    if i < c.len() { Err("unexpected `)`".into()) } else { Ok(out) }
}

fn tokens(c: &[char], i: &mut usize, inside: bool) -> Result<Vec<Tok>, String> {
    let mut out = vec![];
    let digit = |i: usize| c.get(i).is_some_and(|c| c.is_ascii_digit()) || c.get(i) == Some(&'.') && c.get(i + 1).is_some_and(|c| c.is_ascii_digit());
    let name = |c: &char| c.is_alphanumeric() || *c == '-' || *c == '_' || *c as u32 > 127;
    while let Some(&ch) = c.get(*i) {
        if ch.is_whitespace() {
            *i += 1;
        } else if ch == ')' {
            if inside {
                *i += 1;
                return Ok(out);
            }
            return Err("unexpected `)`".into());
        } else if ch == '"' || ch == '\'' {
            let mut s = String::new();
            *i += 1;
            loop {
                match c.get(*i) {
                    None => return Err(format!("missing closing {ch}")),
                    Some(x) if *x == ch => break,
                    Some('\\') => {
                        *i += 1;
                        // `\2713` is a code point, `\"` the character itself.
                        let hex: String = c[*i..].iter().take(6).take_while(|x| x.is_ascii_hexdigit()).collect();
                        match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            Some(x) => {
                                s.push(x);
                                *i += hex.len();
                                if c.get(*i) == Some(&' ') {
                                    *i += 1;
                                }
                            }
                            None => {
                                s.extend(c.get(*i));
                                *i += 1;
                            }
                        }
                    }
                    Some(x) => {
                        s.push(*x);
                        *i += 1;
                    }
                }
            }
            *i += 1;
            out.push(Tok::Str(s));
        } else if ch == '#' {
            let n = c[*i + 1..].iter().take_while(|x| name(x)).count();
            out.push(Tok::Hash(c[*i + 1..*i + 1 + n].iter().collect()));
            *i += n + 1;
        } else if digit(*i) || (ch == '-' || ch == '+') && digit(*i + 1) {
            let start = *i;
            *i += 1;
            while digit(*i) || c.get(*i).is_some_and(|x| x.is_ascii_digit()) {
                *i += 1;
            }
            let n: f32 = c[start..*i].iter().collect::<String>().parse().map_err(|_| "bad number")?;
            if c.get(*i) == Some(&'%') {
                *i += 1;
                out.push(Tok::Dim(n, "%".into()));
            } else {
                let u = c[*i..].iter().take_while(|x| x.is_ascii_alphabetic()).count();
                let unit: String = c[*i..*i + u].iter().collect::<String>().to_ascii_lowercase();
                *i += u;
                out.push(if u == 0 { Tok::Num(n) } else { Tok::Dim(n, unit) });
            }
        } else if name(&ch) && !(ch == '-' && !c.get(*i + 1).is_some_and(name)) {
            let n = c[*i..].iter().take_while(|x| name(x)).count();
            let id: String = c[*i..*i + n].iter().collect();
            *i += n;
            if c.get(*i) != Some(&'(') {
                out.push(Tok::Ident(id));
                continue;
            }
            *i += 1;
            let id = id.to_ascii_lowercase();
            let first = c[*i..].iter().find(|x| !x.is_whitespace());
            if id == "url" && !matches!(first, Some('"' | '\'')) {
                let n = c[*i..].iter().position(|x| *x == ')').ok_or("url( without )")?;
                let path: String = c[*i..*i + n].iter().collect();
                *i += n + 1;
                out.push(Tok::Func(id, vec![Tok::Str(path.trim().into())]));
            } else {
                out.push(Tok::Func(id, tokens(c, i, true)?));
            }
        } else if ch == '(' {
            *i += 1;
            out.push(Tok::Func(String::new(), tokens(c, i, true)?));
        } else {
            out.push(Tok::Delim(ch));
            *i += 1;
        }
    }
    if inside { Err("missing `)`".into()) } else { Ok(out) }
}

pub fn show_tok(t: &Tok) -> String {
    match t {
        Tok::Ident(s) => s.clone(),
        Tok::Num(n) => n.to_string(),
        Tok::Dim(n, u) => format!("{n}{u}"),
        Tok::Hash(h) => format!("#{h}"),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Func(n, a) => format!("{n}({})", show_toks(a)),
        Tok::Delim(c) => c.to_string(),
    }
}
pub fn show_toks(t: &[Tok]) -> String {
    t.iter().map(show_tok).collect::<Vec<_>>().join(" ").replace(" ,", ",")
}

/// Split at top level commas.
pub fn commas(t: &[Tok]) -> Vec<&[Tok]> {
    t.split(|t| *t == Tok::Delim(',')).collect()
}

// ---------------------------------------------------------------- values

/// A length as a sum of units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Len {
    pub px: f32,
    /// 1 is 100 %.
    pub pct: f32,
    #[serde(default)]
    pub em: f32,
    #[serde(default)]
    pub rem: f32,
    #[serde(default)]
    pub vw: f32,
    #[serde(default)]
    pub vh: f32,
}

impl Len {
    pub fn px(px: f32) -> Len {
        Len { px, ..Default::default() }
    }
    fn zip(self, o: Len, f: impl Fn(f32, f32) -> f32) -> Len {
        Len { px: f(self.px, o.px), pct: f(self.pct, o.pct), em: f(self.em, o.em), rem: f(self.rem, o.rem), vw: f(self.vw, o.vw), vh: f(self.vh, o.vh) }
    }
    pub fn of(self, basis: f32) -> f32 {
        self.px + self.pct * basis
    }
}

/// Word from the engine's or a document's fixed vocabulary. (Named so serde does not try to borrow it.)
pub type Word = &'static str;

/// Any CSS value. One dynamic type keeps parsing, inheritance, animation, inspection and saving
/// free of per-property code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Val {
    #[serde(with = "keyword")]
    Kw(Word),
    /// Plain number, seconds or degrees, depending on the property.
    Num(f32),
    Len(Len),
    Color(Vec4),
    /// File, family list, name or literal text.
    Str(Rc<str>),
    List(Rc<Vec<Val>>),
    /// `translate`, `linear-gradient`, `shadow`, `minmax`, ... with positional arguments.
    #[serde(with = "func")]
    Func(Word, Rc<Vec<Val>>),
}

mod keyword {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(k: &&'static str, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(k)
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<&'static str, D::Error> {
        Ok(crate::props::intern(&String::deserialize(d)?))
    }
}
mod func {
    use super::Val;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::rc::Rc;
    pub fn serialize<S: Serializer>(k: &&'static str, v: &Rc<Vec<Val>>, s: S) -> Result<S::Ok, S::Error> {
        (k, &**v).serialize(s)
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<(&'static str, Rc<Vec<Val>>), D::Error> {
        let (k, v) = <(String, Vec<Val>)>::deserialize(d)?;
        Ok((crate::props::intern(&k), v.into()))
    }
}

pub const NONE: Val = Val::Kw("none");
pub const AUTO: Val = Val::Kw("auto");

/// What relative units refer to.
#[derive(Clone, Copy, Debug)]
pub struct Units {
    pub em: f32,
    pub rem: f32,
    pub vw: f32,
    pub vh: f32,
}

impl Val {
    pub fn func(name: &'static str, args: Vec<Val>) -> Val {
        Val::Func(name, Rc::new(args))
    }
    pub fn list(v: Vec<Val>) -> Val {
        Val::List(Rc::new(v))
    }
    pub fn px(v: f32) -> Val {
        Val::Len(Len::px(v))
    }
    pub fn items(&self) -> &[Val] {
        match self {
            Val::List(l) => l,
            _ => &[],
        }
    }
    pub fn is(&self, kw: &str) -> bool {
        matches!(self, Val::Kw(k) if *k == kw)
    }
    pub fn num(&self) -> f32 {
        match self {
            Val::Num(n) => *n,
            _ => 0.0,
        }
    }
    /// Length against a basis for percentages; keywords count as zero.
    pub fn len(&self, basis: f32) -> f32 {
        match self {
            Val::Len(l) => l.of(basis),
            Val::Func(f, a) if MATH.contains(f) => {
                let v = |i: usize| a.get(i).map_or(0.0, |v| v.len(basis));
                match *f {
                    "min" => a.iter().map(|v| v.len(basis)).fold(f32::MAX, f32::min),
                    "max" => a.iter().map(|v| v.len(basis)).fold(f32::MIN, f32::max),
                    "sum" => a.iter().map(|v| v.len(basis)).sum(),
                    "mul" => a[0].num() * v(1),
                    _ => v(1).min(v(2)).max(v(0)),
                }
            }
            _ => 0.0,
        }
    }
    /// A length, also one that is still a formula because it depends on a percentage.
    pub fn is_len(&self) -> bool {
        matches!(self, Val::Len(_)) || matches!(self, Val::Func(f, _) if MATH.contains(f))
    }
    pub fn str(&self) -> &str {
        match self {
            Val::Str(s) => s,
            Val::Kw(k) => k,
            _ => "",
        }
    }

    /// Replace `em`, `rem`, `vw`, `vh` by pixels, and formulas without percentages by their result.
    pub fn compute(&self, u: Units) -> Val {
        match self {
            Val::Len(l) if l.em == 0.0 && l.rem == 0.0 && l.vw == 0.0 && l.vh == 0.0 => self.clone(),
            Val::Len(l) => Val::Len(Len { px: l.px + l.em * u.em + l.rem * u.rem + (l.vw * u.vw + l.vh * u.vh) / 100.0, pct: l.pct, ..Default::default() }),
            Val::List(l) => Val::list(l.iter().map(|v| v.compute(u)).collect()),
            Val::Func(f, a) => {
                let v = Val::func(f, a.iter().map(|v| v.compute(u)).collect());
                let fixed = |v: &Val| matches!(v, Val::Num(_)) || matches!(v, Val::Len(l) if l.pct == 0.0);
                match &v {
                    Val::Func(f, a) if MATH.contains(f) && a.iter().all(fixed) => Val::px(v.len(0.0)),
                    _ => v,
                }
            }
            v => v.clone(),
        }
    }

    /// Value between two others, or `None` when they do not mix.
    pub fn lerp(&self, to: &Val, t: f32) -> Option<Val> {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Some(match (self, to) {
            (Val::Num(a), Val::Num(b)) => Val::Num(f(*a, *b)),
            (Val::Len(a), Val::Len(b)) => Val::Len(a.zip(*b, f)),
            (Val::Color(a), Val::Color(b)) => Val::Color(mix(*a, *b, t)),
            // Lengths of different kinds meet in a formula.
            (a, b) if a.is_len() && b.is_len() => {
                let part = |v: &Val, k: f32| Val::func("mul", vec![Val::Num(k), v.clone()]);
                Val::func("sum", vec![part(a, 1.0 - t), part(b, t)])
            }
            (Val::List(a), Val::List(b)) if a.len() == b.len() => Val::list(a.iter().zip(b.iter()).map(|(a, b)| a.lerp(b, t)).collect::<Option<_>>()?),
            (Val::Func(x, a), Val::Func(y, b)) if x == y && a.len() == b.len() => Val::func(x, a.iter().zip(b.iter()).map(|(a, b)| a.lerp(b, t)).collect::<Option<_>>()?),
            // `none` is an empty list of the same kinds: no shadow, no transform.
            (Val::Kw("none"), Val::List(b)) => Val::list(b.iter().map(neutral).collect::<Option<_>>()?).lerp(to, t)?,
            (Val::List(a), Val::Kw("none")) => self.lerp(&Val::list(a.iter().map(neutral).collect::<Option<_>>()?), t)?,
            (a, b) if a == b => a.clone(),
            _ => return None,
        })
    }

    pub fn css(&self) -> String {
        let join = |a: &[Val], sep: &str| a.iter().map(Val::css).collect::<Vec<_>>().join(sep);
        match self {
            Val::Kw(k) => k.to_string(),
            Val::Num(n) => trim(*n),
            Val::Len(l) => {
                let v: Vec<String> = [(l.px, "px"), (l.pct * 100.0, "%"), (l.em, "em"), (l.rem, "rem"), (l.vw, "vw"), (l.vh, "vh")].iter().filter(|p| p.0 != 0.0).map(|(n, u)| trim(*n) + u).collect();
                match v.len() {
                    0 => "0px".into(),
                    1 => v[0].clone(),
                    _ => format!("calc({})", v.join(" + ").replace("+ -", "- ")),
                }
            }
            Val::Color(c) => match mote_core::Value::Color(*c).to_json() {
                serde_json::Value::String(s) => s,
                j => j.to_string(),
            },
            Val::Str(s) => s.to_string(),
            Val::List(l) => join(l, ", "),
            Val::Func("fr", a) => a[0].css() + "fr",
            Val::Func("url", a) => format!("url({})", a[0].css()),
            Val::Func("stop" | "shadow" | "pair", a) => join(a, " "),
            Val::Func("inset-shadow", a) => format!("inset {}", join(a, " ")),
            Val::Func(f @ ("rotate" | "rotatex" | "rotatey" | "skew" | "hue-rotate"), a) => format!("{f}({}deg)", join(a, "deg, ")),
            Val::Func(f @ ("linear-gradient" | "repeating-linear-gradient"), a) => format!("{f}({}deg, {})", a[0].css(), join(&a[1..], ", ")),
            Val::Func(f @ ("conic-gradient" | "repeating-conic-gradient"), a) => format!("{f}(from {}deg at {}, {})", a[0].css(), a[1].css(), join(&a[2..], ", ")),
            Val::Func(f @ ("radial-gradient" | "repeating-radial-gradient"), a) => format!("{f}({} at {}, {})", a[0].css(), a[1].css(), join(&a[2..], ", ")),
            Val::Func("sum", a) => format!("calc({})", join(a, " + ")),
            Val::Func("mul", a) => format!("calc({} * {})", a[1].css(), a[0].css()),
            Val::Func(f, a) => format!("{f}({})", join(a, ", ")),
        }
    }
}

/// Functions that give a length.
const MATH: &[&str] = &["min", "max", "clamp", "sum", "mul"];

/// Color between two others. Alpha is multiplied in, so fading to `transparent` does not turn grey.
fn mix(a: Vec4, b: Vec4, t: f32) -> Vec4 {
    let w = a.w + (b.w - a.w) * t;
    let p = |v: Vec4| v.truncate() * v.w;
    if w > 0.0 { ((p(a) + (p(b) - p(a)) * t) / w).extend(w) } else { Vec4::ZERO }
}

fn trim(n: f32) -> String {
    let s = format!("{n:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The value of the same shape that has no effect.
fn neutral(v: &Val) -> Option<Val> {
    Some(match v {
        Val::Func(f @ ("scale" | "brightness" | "contrast" | "saturate" | "opacity"), a) => Val::func(f, a.iter().map(|_| Val::Num(1.0)).collect()),
        Val::Func(f @ ("translate" | "rotate" | "shadow" | "inset-shadow" | "rotatex" | "rotatey" | "translatez" | "skew" | "blur" | "drop-shadow" | "grayscale" | "sepia" | "invert" | "hue-rotate"), a) => Val::func(f, a.iter().map(|a| match a {
            Val::Color(c) => Val::Color(c.truncate().extend(0.0)),
            Val::Len(_) => Val::px(0.0),
            Val::Num(_) => Val::Num(0.0),
            v => v.clone(),
        }).collect()),
        _ => return None,
    })
}

// ---------------------------------------------------------------- parsing pieces

pub const LENGTH: &str = "a length such as 12px, 50%, 1.5em, 2rem, 10vw or calc(100% - 8px)";

pub fn parse_len(t: &Tok) -> Result<Val, String> {
    let bad = || Err(format!("expected {LENGTH}, got `{}`", show_tok(t)));
    match t {
        Tok::Num(0.0) => Ok(Val::px(0.0)),
        Tok::Num(n) => Err(format!("`{n}` needs a unit, for example {n}px")),
        Tok::Dim(n, u) => match unit(*n, u) {
            Some(l) => Ok(Val::Len(l)),
            None => Err(format!("unknown unit in `{n}{u}`; use px, %, em, rem, vw or vh")),
        },
        Tok::Func(f, a) if matches!(f.as_str(), "calc" | "" | "min" | "max" | "clamp") => match calc(t)? {
            Calc::Len(l) => Ok(Val::Len(l)),
            Calc::Num(0.0) => Ok(Val::px(0.0)),
            Calc::Fn(v) => Ok(v),
            Calc::Num(_) => Err(format!("calc({}) gives a plain number, not a length", show_toks(a))),
        },
        _ => bad(),
    }
}

fn unit(n: f32, u: &str) -> Option<Len> {
    let mut l = Len::default();
    *(match u {
        "px" => &mut l.px,
        "em" => &mut l.em,
        "rem" => &mut l.rem,
        "vw" => &mut l.vw,
        "vh" => &mut l.vh,
        "%" => {
            l.pct = n / 100.0;
            return Some(l);
        }
        "pt" => {
            l.px = n * 4.0 / 3.0;
            return Some(l);
        }
        _ => return None,
    }) = n;
    Some(l)
}

enum Calc {
    Num(f32),
    Len(Len),
    /// Formula of lengths.
    Fn(Val),
}

impl Calc {
    fn val(self) -> Result<Val, String> {
        match self {
            Calc::Len(l) => Ok(Val::Len(l)),
            Calc::Fn(v) => Ok(v),
            Calc::Num(0.0) => Ok(Val::px(0.0)),
            Calc::Num(n) => Err(format!("`{n}` needs a unit")),
        }
    }
}

fn calc(t: &Tok) -> Result<Calc, String> {
    match t {
        Tok::Num(n) => Ok(Calc::Num(*n)),
        Tok::Dim(n, u) => unit(*n, u).map(Calc::Len).ok_or_else(|| format!("unknown unit `{u}` in calc()")),
        Tok::Func(f, a) if f == "calc" || f.is_empty() => calc_sum(a),
        Tok::Func(f, a) if matches!(f.as_str(), "min" | "max" | "clamp") => {
            let name = crate::props::intern(f);
            let v: Vec<Val> = commas(a).into_iter().map(|a| calc_sum(a)?.val().map_err(|e| format!("{f}(): {e}"))).collect::<Result<_, _>>()?;
            if f == "clamp" && v.len() != 3 {
                return Err("clamp() takes three lengths: minimum, wanted, maximum".into());
            }
            Ok(Calc::Fn(Val::func(name, v)))
        }
        Tok::Func(f, a) if f == "sin" || f == "cos" => {
            let a = calc_as(a, parse_angle)?.to_radians();
            Ok(Calc::Num(if f == "sin" { libm::sinf(a) } else { libm::cosf(a) }))
        }
        t => Err(format!("`{}` cannot be used in calc()", show_tok(t))),
    }
}

fn calc_sum(t: &[Tok]) -> Result<Calc, String> {
    let mut sum: Option<Calc> = None;
    let mut sign = 1.0;
    for (i, part) in t.split_inclusive(|t| matches!(t, Tok::Delim('+' | '-'))).enumerate() {
        let (next, factors) = match part.split_last() {
            Some((Tok::Delim(c @ ('+' | '-')), rest)) => (Some(if *c == '+' { 1.0 } else { -1.0 }), rest),
            _ => (None, part),
        };
        let b = calc_product(factors)?;
        sum = Some(match (sum, b) {
            (None, b) if i == 0 => b,
            (Some(Calc::Num(x)), Calc::Num(y)) => Calc::Num(x + sign * y),
            (Some(Calc::Len(x)), Calc::Len(y)) => Calc::Len(x.zip(y, |a, b| a + sign * b)),
            (Some(Calc::Num(_)), _) | (_, Calc::Num(_)) => return Err("calc() cannot add a length and a plain number".into()),
            (Some(a), b) => {
                let b = b.val()?;
                Calc::Fn(Val::func("sum", vec![a.val()?, if sign < 0.0 { Val::func("mul", vec![Val::Num(-1.0), b]) } else { b }]))
            }
            _ => return Err("calc() misses a value".into()),
        });
        sign = next.unwrap_or(1.0);
        if next.is_some() && i + 1 == t.split_inclusive(|t| matches!(t, Tok::Delim('+' | '-'))).count() {
            return Err("calc() ends too early".into());
        }
    }
    sum.ok_or_else(|| "calc() is empty".into())
}

fn calc_product(t: &[Tok]) -> Result<Calc, String> {
    let mut a = calc(t.first().ok_or("calc() misses a value")?)?;
    for pair in t[1..].chunks(2) {
        let [Tok::Delim(op @ ('*' | '/')), b] = pair else {
            return Err(format!("expected + - * or / before `{}` in calc(), with spaces around it", show_tok(&pair[0])));
        };
        a = match (a, op, calc(b)?) {
            (Calc::Num(x), '*', Calc::Num(y)) => Calc::Num(x * y),
            (Calc::Num(x), '/', Calc::Num(y)) if y != 0.0 => Calc::Num(x / y),
            (Calc::Len(l), '*', Calc::Num(n)) | (Calc::Num(n), '*', Calc::Len(l)) => Calc::Len(l.zip(l, |a, _| a * n)),
            (Calc::Len(l), '/', Calc::Num(n)) if n != 0.0 => Calc::Len(l.zip(l, |a, _| a / n)),
            (Calc::Fn(v), '*', Calc::Num(n)) | (Calc::Num(n), '*', Calc::Fn(v)) => Calc::Fn(Val::func("mul", vec![Val::Num(n), v])),
            (Calc::Fn(v), '/', Calc::Num(n)) if n != 0.0 => Calc::Fn(Val::func("mul", vec![Val::Num(1.0 / n), v])),
            _ => return Err("calc() can multiply or divide a length only by a number".into()),
        };
    }
    Ok(a)
}

/// Calculate with angles or times, which `unit` turns into plain numbers.
fn calc_as(t: &[Tok], unit: fn(&Tok) -> Result<f32, String>) -> Result<f32, String> {
    fn plain(t: &[Tok], unit: fn(&Tok) -> Result<f32, String>) -> Result<Vec<Tok>, String> {
        t.iter().map(|t| Ok(match t {
            Tok::Dim(..) => Tok::Num(unit(t)?),
            Tok::Func(f, a) if f.is_empty() || f == "calc" => Tok::Func(f.clone(), plain(a, unit)?),
            t => t.clone(),
        })).collect()
    }
    match calc_sum(&plain(t, unit)?)? {
        Calc::Num(n) => Ok(n),
        _ => Err(format!("`calc({})` is not one kind of value", show_toks(t))),
    }
}

/// Number, also written as `calc()` or a percentage.
pub fn parse_num(t: &Tok) -> Result<f32, String> {
    match t {
        Tok::Num(n) => Ok(*n),
        Tok::Dim(n, u) if u == "%" => Ok(n / 100.0),
        Tok::Func(f, _) if f == "calc" => match calc(t)? {
            Calc::Num(n) => Ok(n),
            _ => Err("expected a plain number".into()),
        },
        t => Err(format!("expected a number, got `{}`", show_tok(t))),
    }
}
pub fn parse_time(t: &Tok) -> Result<f32, String> {
    match t {
        Tok::Dim(n, u) if u == "s" => Ok(*n),
        Tok::Dim(n, u) if u == "ms" => Ok(n / 1000.0),
        Tok::Func(f, a) if f == "calc" => calc_as(a, parse_time),
        t => Err(format!("expected a time such as 0.2s or 200ms, got `{}`", show_tok(t))),
    }
}
pub fn parse_angle(t: &Tok) -> Result<f32, String> {
    match t {
        Tok::Num(0.0) => Ok(0.0),
        Tok::Dim(n, u) if u == "deg" => Ok(*n),
        Tok::Dim(n, u) if u == "turn" => Ok(n * 360.0),
        Tok::Dim(n, u) if u == "rad" => Ok(n.to_degrees()),
        Tok::Func(f, a) if f == "calc" => calc_as(a, parse_angle),
        t => Err(format!("expected an angle such as 45deg, got `{}`", show_tok(t))),
    }
}

/// `in srgb, red 30%, blue`.
fn color_mix(a: &[Tok]) -> Result<Vec4, String> {
    let bad = || "write color-mix(in srgb, #ff8800 30%, white); the color space is srgb or oklab".to_string();
    let parts = commas(a);
    let [[Tok::Ident(i), Tok::Ident(space)], x, y] = parts[..] else { return Err(bad()) };
    if i != "in" || !matches!(space.as_str(), "srgb" | "oklab") {
        return Err(bad());
    }
    let one = |t: &[Tok]| -> Result<(Vec4, Option<f32>), String> {
        let share = t.iter().find_map(|t| if let Tok::Dim(n, u) = t { (u == "%").then_some(n / 100.0) } else { None });
        match parse_col(t.iter().find(|t| !matches!(t, Tok::Dim(..))).ok_or_else(bad)?)? {
            Val::Color(c) => Ok((c, share)),
            _ => Err("color-mix() cannot use currentcolor".into()),
        }
    };
    let ((x, p), (y, q)) = (one(x)?, one(y)?);
    let (p, q) = match (p, q) {
        (Some(p), Some(q)) => (p, q),
        (Some(p), None) => (p, 1.0 - p),
        (None, Some(q)) => (1.0 - q, q),
        _ => (0.5, 0.5),
    };
    if p + q <= 0.0 {
        return Err("color-mix() needs a share above 0%".into());
    }
    let t = q / (p + q);
    let mut c = if space == "srgb" { mix(x, y, t) } else { from_oklab(mix(to_oklab(x), to_oklab(y), t)) };
    // Shares below 100 % together leave the rest transparent.
    c.w *= (p + q).min(1.0);
    Ok(c)
}

fn to_oklab(c: Vec4) -> Vec4 {
    let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { libm::powf((v + 0.055) / 1.055, 2.4) };
    let (r, g, b) = (l(c.x), l(c.y), l(c.z));
    let x = libm::cbrtf(0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b);
    let y = libm::cbrtf(0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b);
    let z = libm::cbrtf(0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b);
    Vec4::new(0.210_454_26 * x + 0.793_617_8 * y - 0.004_072_047 * z, 1.977_998_5 * x - 2.428_592_2 * y + 0.450_593_7 * z, 0.025_904_037 * x + 0.782_771_77 * y - 0.808_675_77 * z, c.w)
}
fn from_oklab(c: Vec4) -> Vec4 {
    let cube = |v: f32| v * v * v;
    let x = cube(c.x + 0.396_337_78 * c.y + 0.215_803_76 * c.z);
    let y = cube(c.x - 0.105_561_346 * c.y - 0.063_854_17 * c.z);
    let z = cube(c.x - 0.089_484_18 * c.y - 1.291_485_5 * c.z);
    let s = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * libm::powf(v, 1.0 / 2.4) - 0.055 };
    Vec4::new(s(4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z), s(-1.268_438 * x + 2.609_757_4 * y - 0.341_319_38 * z), s(-0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z), c.w).clamp(Vec4::ZERO, Vec4::ONE)
}

pub fn parse_col(t: &Tok) -> Result<Val, String> {
    let c = match t {
        Tok::Hash(h) => parse_color(&format!("#{h}")),
        Tok::Ident(n) if n.eq_ignore_ascii_case("currentcolor") => return Ok(Val::Kw("currentcolor")),
        Tok::Ident(n) => parse_color(n),
        Tok::Func(f, a) if f == "color-mix" => Some(color_mix(a)?),
        Tok::Func(f, a) if matches!(f.as_str(), "rgb" | "rgba" | "hsl" | "hsla") => {
            let a: Vec<&Tok> = a.iter().filter(|t| !matches!(t, Tok::Delim(',' | '/'))).collect();
            if a.len() < 3 || a.len() > 4 {
                return Err(format!("{f}() takes three channels and an optional alpha"));
            }
            let alpha = a.get(3).map_or(Ok(1.0), |t| parse_num(t))?.clamp(0.0, 1.0);
            let ch = |i: usize| match a[i] {
                Tok::Dim(n, u) if u == "%" => Ok(n / 100.0),
                t => parse_num(t).map(|n| n / 255.0),
            };
            Some(if f.starts_with("rgb") {
                Vec4::new(ch(0)?, ch(1)?, ch(2)?, alpha).clamp(Vec4::ZERO, Vec4::ONE)
            } else {
                let h = match a[0] {
                    Tok::Num(n) => *n,
                    t => parse_angle(t)?,
                };
                let (s, l) = (parse_num(a[1])?.clamp(0.0, 1.0), parse_num(a[2])?.clamp(0.0, 1.0));
                let k = |n: f32| {
                    let k = (n + h / 30.0).rem_euclid(12.0);
                    l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
                };
                Vec4::new(k(0.0), k(8.0), k(4.0), alpha)
            })
        }
        _ => None,
    };
    c.map(Val::Color).ok_or_else(|| {
        let hint = match t {
            Tok::Ident(n) => mote_core::registry::suggest(n, COLOR_NAMES.iter().map(|c| c.0)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default(),
            _ => String::new(),
        };
        format!("expected a color such as #ff8800, rgba(0, 0, 0, 0.5) or gold, got `{}`.{hint}", show_tok(t))
    })
}
