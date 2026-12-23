//! The small expression language of `{{...}}`, `data-if` and `data-for`:
//! paths into `data`, literals, `! - * / % + < <= > >= == != && || ?:` and a few functions.

use mote_core::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Lit(Value),
    Name(String),
    Field(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(&'static str, Vec<Expr>),
}

/// Function names, argument counts and meaning.
pub const FUNCTIONS: &[(&str, usize)] = &[("round", 1), ("floor", 1), ("ceil", 1), ("abs", 1), ("min", 2), ("max", 2), ("fixed", 2), ("pad", 2), ("len", 1), ("upper", 1), ("lower", 1), ("time", 1)];

/// Names visible to an expression: loop variables and component attributes over `data`.
pub struct Scope<'a> {
    pub up: Option<&'a Scope<'a>>,
    pub vars: Vec<(String, Value)>,
    pub data: &'a Value,
    /// Names that were not found.
    pub missing: &'a RefCell<BTreeSet<String>>,
}

impl<'a> Scope<'a> {
    pub fn child(&'a self, vars: Vec<(String, Value)>) -> Scope<'a> {
        Scope { up: Some(self), vars, data: self.data, missing: self.missing }
    }
    fn get(&self, name: &str) -> Value {
        let mut s = Some(self);
        while let Some(x) = s {
            if let Some((_, v)) = x.vars.iter().find(|v| v.0 == name) {
                return v.clone();
            }
            s = x.up;
        }
        match self.data.as_map().and_then(|m| m.get(name)) {
            Some(v) => v.clone(),
            None => {
                self.missing.borrow_mut().insert(name.into());
                Value::Nil
            }
        }
    }
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Str(s) => !s.is_empty(),
        Value::List(l) => !l.is_empty(),
        v => v.as_bool(),
    }
}

/// Text form of a value. Fractions show at most three decimals.
pub fn show(v: &Value) -> String {
    match v {
        Value::Nil => String::new(),
        Value::Str(s) => s.to_string(),
        Value::Float(f) if f.is_finite() => {
            let s = format!("{f:.3}");
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s == "-0" { "0".into() } else { s.into() }
        }
        v => match v.to_json() {
            serde_json::Value::String(s) => s,
            j => j.to_string(),
        },
    }
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Int(_) | Value::Float(_) | Value::Bool(_) => Some(v.as_f64()),
        Value::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Str(_), _) | (_, Value::Str(_)) => show(a) == show(b),
        _ => a == b || matches!((number(a), number(b)), (Some(x), Some(y)) if x == y),
    }
}

/// Whole results stay whole, so `{{coins * 2}}` prints `10`, not `10.0`.
fn num(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 { Value::Int(x as i64) } else { Value::Float(x) }
}

impl Expr {
    pub fn eval(&self, s: &Scope) -> Value {
        match self {
            Expr::Lit(v) => v.clone(),
            Expr::Name(n) => s.get(n),
            Expr::Field(base, key) => {
                let (b, k) = (base.eval(s), key.eval(s));
                match &b {
                    Value::List(l) => match number(&k) {
                        Some(i) if i >= 0.0 => l.get(i as usize).cloned().unwrap_or_default(),
                        _ if k.as_str() == "length" => l.len().into(),
                        _ => Value::Nil,
                    },
                    Value::Map(_) => b.field(&show(&k)).clone(),
                    Value::Vec2(_) | Value::Vec3(_) | Value::Vec4(_) => {
                        let v = b.to_json();
                        let i = match k.as_str() {
                            "x" => 0,
                            "y" => 1,
                            "z" => 2,
                            "w" => 3,
                            _ => k.as_i64() as usize,
                        };
                        v.get(i).map(Value::from_json).unwrap_or_default()
                    }
                    _ => Value::Nil,
                }
            }
            Expr::Not(e) => (!truthy(&e.eval(s))).into(),
            Expr::If(c, a, b) => if truthy(&c.eval(s)) { a.eval(s) } else { b.eval(s) },
            Expr::Bin("&&", a, b) => {
                let v = a.eval(s);
                if truthy(&v) { b.eval(s) } else { v }
            }
            Expr::Bin("||", a, b) => {
                let v = a.eval(s);
                if truthy(&v) { v } else { b.eval(s) }
            }
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval(s), b.eval(s));
                match *op {
                    "==" => return same(&a, &b).into(),
                    "!=" => return (!same(&a, &b)).into(),
                    "+" if matches!(a, Value::Str(_)) || matches!(b, Value::Str(_)) => return (show(&a) + &show(&b)).into(),
                    _ => {}
                }
                let (Some(x), Some(y)) = (number(&a), number(&b)) else { return Value::Nil };
                match *op {
                    "<" => (x < y).into(),
                    "<=" => (x <= y).into(),
                    ">" => (x > y).into(),
                    ">=" => (x >= y).into(),
                    "+" => num(x + y),
                    "-" => num(x - y),
                    "*" => num(x * y),
                    "/" if y != 0.0 => num(x / y),
                    "%" if y != 0.0 => num(x.rem_euclid(y)),
                    _ => Value::Nil,
                }
            }
            Expr::Call(f, args) => {
                let a: Vec<Value> = args.iter().map(|a| a.eval(s)).collect();
                let n = |i: usize| number(&a[i]).unwrap_or(0.0);
                match *f {
                    "round" => num(n(0).round()),
                    "floor" => num(n(0).floor()),
                    "ceil" => num(n(0).ceil()),
                    "abs" => num(n(0).abs()),
                    "min" => num(n(0).min(n(1))),
                    "max" => num(n(0).max(n(1))),
                    "fixed" => format!("{:.*}", n(1).clamp(0.0, 9.0) as usize, n(0)).into(),
                    "pad" => format!("{:0>1$}", show(&a[0]), n(1).clamp(0.0, 99.0) as usize).into(),
                    "len" => match &a[0] {
                        Value::List(l) => l.len().into(),
                        Value::Map(m) => m.len().into(),
                        v => show(v).chars().count().into(),
                    },
                    "upper" => show(&a[0]).to_uppercase().into(),
                    "lower" => show(&a[0]).to_lowercase().into(),
                    // Seconds as m:ss.
                    "time" => {
                        let t = n(0).max(0.0) as i64;
                        format!("{}:{:02}", t / 60, t % 60).into()
                    }
                    _ => Value::Nil,
                }
            }
        }
    }

    pub fn parse(text: &str) -> Result<Expr, String> {
        let mut p = Parser { t: tokens(text)?, i: 0 };
        let e = p.ternary()?;
        match p.t.get(p.i) {
            None => Ok(e),
            Some(t) => Err(format!("unexpected `{}` in expression `{}`", t.text(), text.trim())),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Name(String),
    Op(&'static str),
}

impl Tok {
    fn text(&self) -> String {
        match self {
            Tok::Num(n) => n.to_string(),
            Tok::Str(s) => format!("'{s}'"),
            Tok::Name(n) => n.clone(),
            Tok::Op(o) => o.to_string(),
        }
    }
}

fn tokens(text: &str) -> Result<Vec<Tok>, String> {
    const OPS: [&str; 24] = ["===", "!==", "==", "!=", "<=", ">=", "&&", "||", "<", ">", "+", "-", "*", "/", "%", "!", "?", ":", "(", ")", "[", "]", ".", ","];
    let mut out = vec![];
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
        } else if c.is_ascii_digit() {
            // `items.0.name`: after a dot the number is an index, not a fraction.
            let index = out.last() == Some(&Tok::Op("."));
            let n = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' && !index)).unwrap_or(rest.len());
            out.push(Tok::Num(rest[..n].parse().map_err(|_| format!("bad number `{}`", &rest[..n]))?));
            rest = &rest[n..];
        } else if c == '"' || c == '\'' {
            let end = rest[1..].find(c).ok_or_else(|| format!("missing closing {c} in `{}`", text.trim()))?;
            out.push(Tok::Str(rest[1..1 + end].into()));
            rest = &rest[end + 2..];
        } else if c.is_alphabetic() || c == '_' {
            let n = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
            out.push(Tok::Name(rest[..n].into()));
            rest = &rest[n..];
        } else if let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) {
            out.push(Tok::Op(match *op {
                "===" => "==",
                "!==" => "!=",
                o => o,
            }));
            rest = &rest[op.len()..];
        } else {
            return Err(format!("unexpected `{c}` in expression `{}`", text.trim()));
        }
    }
    Ok(out)
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
}

impl Parser {
    fn eat(&mut self, op: &str) -> bool {
        let hit = matches!(self.t.get(self.i), Some(Tok::Op(o)) if *o == op);
        self.i += hit as usize;
        hit
    }
    fn need(&mut self, op: &str) -> Result<(), String> {
        if self.eat(op) { Ok(()) } else { Err(format!("expected `{op}` in expression")) }
    }
    fn ternary(&mut self) -> Result<Expr, String> {
        let c = self.binary(0)?;
        if !self.eat("?") {
            return Ok(c);
        }
        let a = self.ternary()?;
        self.need(":")?;
        Ok(Expr::If(c.into(), a.into(), self.ternary()?.into()))
    }
    fn binary(&mut self, level: usize) -> Result<Expr, String> {
        const LEVELS: [&[&str]; 6] = [&["||"], &["&&"], &["==", "!="], &["<=", ">=", "<", ">"], &["+", "-"], &["*", "/", "%"]];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut a = self.binary(level + 1)?;
        while let Some(op) = LEVELS[level].iter().find(|o| matches!(self.t.get(self.i), Some(Tok::Op(x)) if x == *o)) {
            self.i += 1;
            a = Expr::Bin(op, a.into(), self.binary(level + 1)?.into());
        }
        Ok(a)
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("!") {
            return Ok(Expr::Not(self.unary()?.into()));
        }
        if self.eat("-") {
            return Ok(Expr::Bin("-", Expr::Lit(0i64.into()).into(), self.unary()?.into()));
        }
        let mut e = match self.t.get(self.i).cloned() {
            Some(Tok::Num(n)) => Expr::Lit(num(n)),
            Some(Tok::Str(s)) => Expr::Lit(s.into()),
            Some(Tok::Op("(")) => {
                self.i += 1;
                let e = self.ternary()?;
                self.need(")")?;
                self.i -= 1;
                e
            }
            Some(Tok::Name(n)) => match (n.as_str(), self.t.get(self.i + 1)) {
                (_, Some(Tok::Op("("))) => {
                    self.i += 2;
                    let mut args = vec![];
                    while !self.eat(")") {
                        if !args.is_empty() {
                            self.need(",")?;
                        }
                        args.push(self.ternary()?);
                    }
                    let known = FUNCTIONS.iter().map(|f| f.0).collect::<Vec<_>>().join(", ");
                    let f = FUNCTIONS.iter().find(|f| f.0 == n).ok_or_else(|| format!("no function `{n}`; there are {known}"))?;
                    if args.len() != f.1 {
                        return Err(format!("`{n}` takes {} argument(s), got {}", f.1, args.len()));
                    }
                    self.i -= 1;
                    Expr::Call(f.0, args)
                }
                ("true", _) => Expr::Lit(true.into()),
                ("false", _) => Expr::Lit(false.into()),
                ("null" | "nil", _) => Expr::Lit(Value::Nil),
                _ => Expr::Name(n),
            },
            Some(t) => return Err(format!("unexpected `{}` in expression", t.text())),
            None => return Err("the expression ends too early".into()),
        };
        self.i += 1;
        loop {
            if self.eat(".") {
                let k = match self.t.get(self.i) {
                    Some(Tok::Name(n)) => Value::from(n.as_str()),
                    Some(Tok::Num(n)) => num(*n),
                    _ => return Err("expected a name after `.`".into()),
                };
                self.i += 1;
                e = Expr::Field(e.into(), Expr::Lit(k).into());
            } else if self.eat("[") {
                let k = self.ternary()?;
                self.need("]")?;
                e = Expr::Field(e.into(), k.into());
            } else {
                return Ok(e);
            }
        }
    }
}

/// Text with `{{expressions}}` in it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Template(Vec<Part>);

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Expr(Expr),
}

impl Template {
    pub fn parse(mut s: &str) -> Result<Template, String> {
        let mut v = vec![];
        while let Some(a) = s.find("{{") {
            let b = s[a..].find("}}").ok_or("`{{` without `}}`")? + a;
            if a > 0 {
                v.push(Part::Text(s[..a].into()));
            }
            v.push(Part::Expr(Expr::parse(&s[a + 2..b])?));
            s = &s[b + 2..];
        }
        if !s.is_empty() {
            v.push(Part::Text(s.into()));
        }
        Ok(Template(v))
    }
    pub fn literal(s: &str) -> Template {
        Template(vec![Part::Text(s.into())])
    }
    /// The text, when there is nothing to fill in.
    pub fn fixed(&self) -> Option<&str> {
        match &self.0[..] {
            [] => Some(""),
            [Part::Text(t)] => Some(t),
            _ => None,
        }
    }
    /// Every piece of fixed text in it, with whether more may follow or come before. For
    /// checking class names and ids without knowing the data.
    pub fn words(&self) -> Vec<(String, bool)> {
        fn walk(e: &Expr, out: &mut Vec<(String, bool)>) {
            match e {
                Expr::Lit(Value::Str(s)) => out.push((s.to_string(), false)),
                Expr::If(_, a, b) => [a, b].iter().for_each(|e| walk(e, out)),
                Expr::Bin("+" | "||" | "&&", a, b) => [a, b].iter().for_each(|e| walk(e, out)),
                Expr::Lit(_) => {}
                _ => out.push((String::new(), true)),
            }
        }
        let mut out = vec![];
        for (i, p) in self.0.iter().enumerate() {
            match p {
                Part::Expr(e) => walk(e, &mut out),
                Part::Text(t) => {
                    let n = t.split_whitespace().count();
                    for (k, w) in t.split_whitespace().enumerate() {
                        let open = (k + 1 == n && i + 1 < self.0.len() && !t.ends_with(char::is_whitespace)) || (k == 0 && i > 0 && !t.starts_with(char::is_whitespace));
                        out.push((w.into(), open));
                    }
                }
            }
        }
        out
    }
    /// A lone `{{x}}` keeps the type of `x`; anything else gives text.
    pub fn value(&self, s: &Scope) -> Value {
        match &self.0[..] {
            [Part::Expr(e)] => e.eval(s),
            _ => self.text(s).into(),
        }
    }
    pub fn text(&self, s: &Scope) -> String {
        self.0.iter().map(|p| match p {
            Part::Text(t) => t.clone(),
            Part::Expr(e) => show(&e.eval(s)),
        }).collect()
    }
}

/// `set_data("player.hp", 5)`: write inside nested maps and lists.
pub fn set_path(root: &mut BTreeMap<String, Value>, path: &str, v: Value) -> Result<(), String> {
    fn go(at: &mut Value, parts: &[&str], v: Value, path: &str) -> Result<(), String> {
        let Some((k, rest)) = parts.split_first() else {
            *at = v;
            return Ok(());
        };
        if *at == Value::Nil {
            *at = BTreeMap::new().into();
        }
        match at {
            Value::Map(m) => go(std::sync::Arc::make_mut(m).entry(k.to_string()).or_default(), rest, v, path),
            Value::List(l) => {
                let n = l.len();
                let slot = k.parse::<usize>().ok().and_then(|i| std::sync::Arc::make_mut(l).get_mut(i));
                go(slot.ok_or_else(|| format!("set_data: `{path}`: the list has {n} items, no index `{k}`"))?, rest, v, path)
            }
            other => Err(format!("set_data: `{path}`: cannot set `{k}` inside {}", other.ty().name())),
        }
    }
    let parts: Vec<&str> = path.split('.').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(format!("set_data: `{path}` is not a key such as `score` or `player.hp`"));
    }
    go(root.entry(parts[0].into()).or_default(), &parts[1..], v, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions() {
        let data = Value::from_json(&serde_json::json!({"hp": 7, "max": 10, "name": "Ada", "inv": [{"n": "Sword"}, {"n": "Axe"}], "t": 0.1, "on": false}));
        let missing = RefCell::default();
        let s = Scope { up: None, vars: vec![("i".into(), 1.into())], data: &data, missing: &missing };
        for (t, want) in [
            ("{{hp}}/{{max}}", "7/10"),
            ("{{ hp / max * 100 }}%", "70%"),
            ("{{inv.0.n}} {{inv[i].n}} {{len(inv)}}", "Sword Axe 2"),
            ("{{t + 0.2}}", "0.3"),
            ("{{hp > 5 && !on ? 'ok' : \"low\"}}", "ok"),
            ("{{name + '!'}} {{pad(hp, 3)}} {{fixed(t, 2)}} {{time(125)}}", "Ada! 007 0.10 2:05"),
            ("{{-hp + 2 * (1 + 2)}}", "-1"),
            ("{{name == 'Ada'}} {{hp == '7'}}", "true true"),
        ] {
            assert_eq!(Template::parse(t).unwrap().text(&s), want, "{t}");
        }
        assert!(missing.borrow().is_empty());
        assert_eq!(Template::parse("[{{nope.x}}]").unwrap().text(&s), "[]");
        assert!(missing.borrow().contains("nope"));
        for bad in ["{{a", "{{a b}}", "{{(a}}", "{{foo(1)}}", "{{}}", "{{a..b}}"] {
            assert!(Template::parse(bad).is_err(), "{bad}");
        }
        let mut m = data.as_map().unwrap().clone();
        set_path(&mut m, "inv.1.n", "Bow".into()).unwrap();
        set_path(&mut m, "new.deep", 1.into()).unwrap();
        assert_eq!(m["inv"].as_list()[1].field("n").as_str(), "Bow");
        assert_eq!(m["new"].field("deep"), &Value::Int(1));
        assert!(set_path(&mut m, "inv.9", 1.into()).unwrap_err().contains("2 items"));
        assert!(set_path(&mut m, "hp.x", 1.into()).is_err());
    }
}
