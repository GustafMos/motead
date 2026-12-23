//! Expressions over the running game, for `eval`, `where`, `until`, `trace` and tests.
//! They only read. [`HELP`] is the documentation that agents get.

use crate::{screen, show};
use mote_core::registry::suggest;
use mote_core::{registry, NodeId, Value, World};
use mote_runtime::Game;
use std::collections::BTreeMap;

pub const HELP: &str = "\
Expressions read the running game and never change it.
  Player.position.x > 300 && Player.is_on_floor()     nodes by path or unique name, properties, methods that return something
  Player._combo, Player.Score                         script fields, private ones too
  Level/Door.visible, %Door.visible, node(\"a-b\")      paths; put spaces around / to divide
  count(\"enemies\") == 0, count(\"RigidBody2D\")         nodes of a group, or of a type and its descendants
  count(\"enemies\", hp < 3), any(...), all(...), sum(\"coins\", value), list(\"enemies\", position)     per node, with its properties by name
  nearest(\"enemies\", Player).hp                      the closest node of a group or type
  distance(Player, Boss) < 100, length(Player.velocity), near(Player.position.y, 200, 2)
  exists(Boss), on_screen(Boss), screen(Boss)         position on the screen in pixels
  ui(\"#score\").text == \"3\", ui(\"#play\").visible, .focused .hovered .disabled .checked .value; ui_all(\".row\").length; ui(\"Menu #play\") in the layer Menu
  Town._stock[\"wood\"], Town._roads[3], Town._list[-1]  dictionaries by key, lists by number, from the end when negative
  event(\"died\") > 0, event(\"Coin.body_entered\"), event(\"spawn\"), errors() == 0     since the step, trace or test began
  Input.pressed(\"jump\"), Input.strength(\"right\"), Input.mouse, tick, time, paused, scene
  physics2d.raycast([0, 0], [100, 0]).collider, abs min max round floor ceil sqrt clamp
  && || ! == != < <= > >= + - * / %, ( ), [x, y], \"text\", true, false, null; also and, or, not
A node that does not exist counts as null in `until` and `trace`, so waiting for one works: exists(Boss).";

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Name(String),
    Op(&'static str),
}

const OPS: &[&str] = &["&&", "||", "==", "!=", "<=", ">=", "<", ">", "!", "+", "-", "*", "/", "%", "(", ")", "[", "]", ",", ".", "?", ":"];

fn lex(s: &str) -> Result<Vec<(Tok, usize)>, String> {
    let c: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while i < c.len() {
        let at = i;
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit) && !matches!(out.last(), Some((Tok::Name(_) | Tok::Op(")" | "]"), _))) {
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit) || matches!(c[i], 'e' | 'E') && c.get(i + 1).is_some_and(|x| x.is_ascii_digit() || *x == '-')) {
                i += if matches!(c[i], 'e' | 'E') { 2 } else { 1 };
            }
            let t: String = c[at..i].iter().collect();
            out.push((Tok::Num(t.parse().map_err(|_| format!("`{t}` is not a number"))?), at));
        } else if ch == '"' || ch == '\'' {
            let mut t = String::new();
            i += 1;
            loop {
                match c.get(i) {
                    None => return Err("a string is not closed".into()),
                    Some(x) if *x == ch => break,
                    Some('\\') => {
                        i += 1;
                        t.extend(c.get(i).map(|x| if *x == 'n' { '\n' } else { *x }));
                    }
                    Some(x) => t.push(*x),
                }
                i += 1;
            }
            i += 1;
            out.push((Tok::Str(t), at));
        } else if word(ch) || matches!(ch, '%' | '/') && c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_') && !matches!(out.last(), Some((Tok::Num(_) | Tok::Name(_) | Tok::Op(")" | "]"), _))) {
            i += 1;
            while i < c.len() && (word(c[i]) || c[i] == '/' && c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_')) {
                i += 1;
            }
            out.push((Tok::Name(c[at..i].iter().collect()), at));
        } else {
            let two: String = c[i..c.len().min(i + 2)].iter().collect();
            let op = OPS.iter().find(|o| **o == two).or_else(|| OPS.iter().find(|o| **o == ch.to_string()));
            let Some(op) = op else {
                let hint = if ch == '=' { ". Compare with ==" } else { "" };
                return Err(format!("unexpected `{ch}` at character {}{hint}", i + 1));
            };
            i += op.len();
            out.push((Tok::Op(op), at));
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum E {
    Lit(Value),
    List(Vec<E>),
    Name(String),
    Get(Box<E>, String),
    At(Box<E>, Box<E>),
    /// Function, method (with its object) or `physics2d.`-style global.
    Call(Option<Box<E>>, String, Vec<E>),
    Not(Box<E>),
    Neg(Box<E>),
    Bin(&'static str, Box<E>, Box<E>),
    If(Box<E>, Box<E>, Box<E>),
}

/// A parsed expression with its text.
#[derive(Clone, Debug)]
pub struct Expr {
    pub text: String,
    e: E,
}

struct Parser {
    t: Vec<(Tok, usize)>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i).map(|t| &t.0)
    }
    fn eat(&mut self, op: &str) -> bool {
        let word = match op { "&&" => "and", "||" => "or", "!" => "not", _ => "" };
        let hit = matches!(self.peek(), Some(Tok::Op(o)) if *o == op) || matches!(self.peek(), Some(Tok::Name(n)) if !word.is_empty() && n == word);
        self.i += hit as usize;
        hit
    }
    fn need(&mut self, op: &str) -> Result<(), String> {
        if self.eat(op) { Ok(()) } else { Err(format!("expected `{op}`{}", self.place())) }
    }
    fn place(&self) -> String {
        match self.t.get(self.i) {
            Some((_, at)) => format!(" at character {}", at + 1),
            None => " at the end".into(),
        }
    }
    fn expr(&mut self) -> Result<E, String> {
        let c = self.binary(0)?;
        if !self.eat("?") {
            return Ok(c);
        }
        let a = self.expr()?;
        self.need(":")?;
        Ok(E::If(c.into(), a.into(), self.expr()?.into()))
    }
    fn binary(&mut self, level: usize) -> Result<E, String> {
        const LEVELS: &[&[&str]] = &[&["||"], &["&&"], &["==", "!="], &["<=", ">=", "<", ">"], &["+", "-"], &["*", "/", "%"]];
        let Some(ops) = LEVELS.get(level) else { return self.unary() };
        let mut a = self.binary(level + 1)?;
        while let Some(op) = ops.iter().find(|o| self.eat(o)) {
            a = E::Bin(op, a.into(), self.binary(level + 1)?.into());
        }
        Ok(a)
    }
    fn unary(&mut self) -> Result<E, String> {
        if self.eat("!") {
            return Ok(E::Not(self.unary()?.into()));
        }
        if self.eat("-") {
            return Ok(E::Neg(self.unary()?.into()));
        }
        let mut e = self.atom()?;
        loop {
            if self.eat(".") {
                let Some(Tok::Name(n)) = self.peek().cloned() else { return Err(format!("expected a property name{}", self.place())) };
                self.i += 1;
                e = if self.eat("(") { E::Call(Some(e.into()), n, self.args(")")?) } else { E::Get(e.into(), n) };
            } else if self.eat("[") {
                let i = self.expr()?;
                self.need("]")?;
                e = E::At(e.into(), i.into());
            } else {
                return Ok(e);
            }
        }
    }
    fn args(&mut self, end: &str) -> Result<Vec<E>, String> {
        let mut v = vec![];
        while !self.eat(end) {
            if !v.is_empty() {
                self.need(",")?;
            }
            v.push(self.expr()?);
        }
        Ok(v)
    }
    fn atom(&mut self) -> Result<E, String> {
        if self.eat("(") {
            let e = self.expr()?;
            self.need(")")?;
            return Ok(e);
        }
        if self.eat("[") {
            return Ok(E::List(self.args("]")?));
        }
        let t = self.peek().cloned().ok_or("the expression ends too early")?;
        let e = match t {
            Tok::Num(x) => E::Lit(if x.fract() == 0.0 && x.abs() < 1e15 { Value::Int(x as i64) } else { x.into() }),
            Tok::Str(s) => E::Lit(s.into()),
            Tok::Name(n) => match n.as_str() {
                "true" => E::Lit(true.into()),
                "false" => E::Lit(false.into()),
                "null" => E::Lit(Value::Nil),
                _ => {
                    self.i += 1;
                    if !self.eat("(") {
                        return Ok(E::Name(n));
                    }
                    if !FUNCTIONS.contains(&n.as_str()) {
                        let hint = suggest(&n, FUNCTIONS.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                        return Err(format!("no function `{n}`.{hint} Functions: {}", FUNCTIONS.join(" ")));
                    }
                    return Ok(E::Call(None, n, self.args(")")?));
                }
            },
            Tok::Op(o) => return Err(format!("unexpected `{o}`{}", self.place())),
        };
        self.i += 1;
        Ok(e)
    }
}

const FUNCTIONS: &[&str] = &[
    "count", "any", "all", "sum", "list", "nearest", "distance", "length", "near", "exists", "node", "on_screen", "screen", "ui", "ui_all", "event", "errors", "abs", "min", "max", "round", "floor",
    "ceil", "sqrt", "clamp",
];

/// What an expression is evaluated in.
pub struct Cx<'a> {
    pub game: &'a mut Game,
    /// The node whose properties are names of their own, in `where` and `count(x, condition)`.
    pub me: Option<NodeId>,
    /// Missing nodes are errors instead of null.
    pub strict: bool,
    /// Events and log entries after this sequence number count.
    pub since: u64,
    /// The last node that was missing.
    pub missing: Option<String>,
    /// Names with a value of their own, for tests.
    pub vars: BTreeMap<String, Value>,
}

impl<'a> Cx<'a> {
    pub fn new(game: &'a mut Game) -> Cx<'a> {
        Cx { game, me: None, strict: true, since: 0, missing: None, vars: BTreeMap::new() }
    }
}

/// A node by path from the scene root or the root, or by a name that is unique in the tree.
pub fn lookup(w: &World, path: &str) -> Option<NodeId> {
    let by_name = || {
        let mut hits = w.subtree(w.root).into_iter().filter(|n| &*w.node(*n).name == path);
        hits.next().filter(|_| hits.next().is_none())
    };
    w.find(w.scene_root(), path).or_else(|| w.find(w.root, path)).or_else(by_name)
}

/// `_maxHealth`, `MaxHealth` and `max_health` are one name.
fn fold(s: &str) -> String {
    s.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect()
}

/// A property, exported field or private field.
pub fn read(w: &World, id: NodeId, name: &str) -> Option<Value> {
    w.get(id, name).or_else(|| {
        let n = w.get_node(id).filter(|n| n.script_attached)?;
        let fields = w.host()?.state(w, n.id);
        fields.get(name).or_else(|| fields.iter().find(|(k, _)| fold(k) == fold(name)).map(|(_, v)| v)).cloned()
    })
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Nil => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Str(s) => !s.is_empty(),
        Value::List(l) => !l.is_empty(),
        Value::Node(n) => !n.is_none(),
        _ => true,
    }
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Int(_) | Value::Float(_) => Some(v.as_f64()),
        Value::Bool(b) => Some(*b as u8 as f64),
        _ => None,
    }
}

/// Position and vectors in three dimensions, to measure either kind.
fn vector(cx: &Cx, v: &Value) -> Option<mote_core::glam::Vec3> {
    match v {
        Value::Vec2(v) => Some(v.extend(0.0)),
        Value::Vec3(v) => Some(*v),
        Value::Node(n) => vector(cx, &cx.game.world.get(*n, "global_position")?),
        Value::List(l) if matches!(l.len(), 2 | 3) => {
            let x: Vec<f32> = l.iter().filter_map(number).map(|x| x as f32).collect();
            (x.len() == l.len()).then(|| mote_core::glam::Vec3::new(x[0], x[1], x.get(2).copied().unwrap_or(0.0)))
        }
        _ => None,
    }
}

/// Distance between two nodes or positions.
pub fn gap(cx: &Cx, a: &Value, b: &Value) -> Option<f64> {
    Some(vector(cx, a)?.distance(vector(cx, b)?) as f64)
}

fn parts(v: &Value) -> Option<Vec<f32>> {
    Some(match v {
        Value::Vec2(v) => v.to_array().to_vec(),
        Value::Vec3(v) => v.to_array().to_vec(),
        Value::Vec4(v) | Value::Color(v) => v.to_array().to_vec(),
        Value::Quat(v) => v.to_array().to_vec(),
        Value::List(l) if l.len() >= 2 && l.len() <= 4 && l.iter().all(|x| number(x).is_some()) => l.iter().map(|x| x.as_f32()).collect(),
        _ => return None,
    })
}
fn from_parts(p: &[f32]) -> Value {
    match p.len() {
        2 => Value::Vec2(mote_core::glam::Vec2::from_slice(p)),
        3 => Value::Vec3(mote_core::glam::Vec3::from_slice(p)),
        _ => Value::Vec4(mote_core::glam::Vec4::from_slice(p)),
    }
}

fn equal(a: &Value, b: &Value) -> bool {
    match (number(a), number(b), parts(a), parts(b)) {
        (Some(a), Some(b), ..) => a == b,
        (_, _, Some(a), Some(b)) => a == b,
        _ => match (a, b) {
            (Value::Nil, Value::Node(n)) | (Value::Node(n), Value::Nil) => n.is_none(),
            // Scene files and agents write colors as text.
            (Value::Color(c), Value::Str(s)) | (Value::Str(s), Value::Color(c)) => mote_core::value::parse_color(s).is_some_and(|x| x.abs_diff_eq(*c, 0.003)),
            _ => a == b,
        },
    }
}

impl Expr {
    pub fn parse(text: &str) -> Result<Expr, String> {
        let inner = || {
            let mut p = Parser { t: lex(text)?, i: 0 };
            let e = p.expr()?;
            if p.i < p.t.len() {
                return Err(format!("expected an operator{}", p.place()));
            }
            Ok(e)
        };
        inner().map(|e| Expr { text: text.trim().into(), e }).map_err(|e: String| format!("`{}`: {e}", text.trim()))
    }

    pub fn eval(&self, cx: &mut Cx) -> Result<Value, String> {
        self.e.eval(cx).map_err(|e| format!("`{}`: {e}", self.text))
    }

    pub fn holds(&self, cx: &mut Cx) -> Result<bool, String> {
        self.eval(cx).map(|v| truthy(&v))
    }

    /// For a failed condition: the value of every part that is neither a constant nor the whole.
    pub fn explain(&self, cx: &mut Cx) -> String {
        let mut parts = vec![];
        self.e.leaves(&mut parts);
        let mut seen: Vec<String> = vec![];
        for e in parts {
            let name = e.show();
            let v = match e.eval(cx) {
                Ok(v) => show::value(&cx.game.world, &v),
                Err(e) => e,
            };
            let line = format!("{name} = {v}");
            if !seen.contains(&line) {
                seen.push(line);
            }
        }
        seen.join(", ")
    }
}

impl E {
    /// The operands of comparisons and logic.
    fn leaves<'a>(&'a self, out: &mut Vec<&'a E>) {
        match self {
            E::Bin(_, a, b) => {
                a.leaves(out);
                b.leaves(out);
            }
            E::Not(a) | E::Neg(a) => a.leaves(out),
            E::If(a, b, c) => [a, b, c].iter().for_each(|x| x.leaves(out)),
            E::Lit(_) | E::List(_) => {}
            E::Call(None, f, a) if matches!(f.as_str(), "near" | "abs" | "min" | "max") => a.iter().for_each(|x| x.leaves(out)),
            e => out.push(e),
        }
    }
    fn show(&self) -> String {
        let list = |a: &[E]| a.iter().map(E::show).collect::<Vec<_>>().join(", ");
        match self {
            E::Lit(v) => v.to_json().to_string(),
            E::List(a) => format!("[{}]", list(a)),
            E::Name(n) => n.clone(),
            E::Get(a, n) => format!("{}.{n}", a.show()),
            E::At(a, i) => format!("{}[{}]", a.show(), i.show()),
            E::Call(None, f, a) => format!("{f}({})", list(a)),
            E::Call(Some(o), f, a) => format!("{}.{f}({})", o.show(), list(a)),
            E::Not(a) => format!("!{}", a.show()),
            E::Neg(a) => format!("-{}", a.show()),
            E::Bin(op, a, b) => format!("{} {op} {}", a.show(), b.show()),
            E::If(a, b, c) => format!("{} ? {} : {}", a.show(), b.show(), c.show()),
        }
    }

    fn eval(&self, cx: &mut Cx) -> Result<Value, String> {
        Ok(match self {
            E::Lit(v) => v.clone(),
            E::List(l) => {
                let l = l.iter().map(|e| e.eval(cx)).collect::<Result<Vec<_>, _>>()?;
                l.into()
            }
            E::Name(n) => return name(cx, n),
            E::Get(o, n) => {
                if matches!(&**o, E::Name(i) if i == "Input") {
                    return match n.as_str() {
                        "mouse" => Ok(cx.game.world.input.mouse.into()),
                        a => action(cx, a).map(|_| cx.game.world.input.pressed(a).into()),
                    };
                }
                let o = o.eval(cx)?;
                return member(cx, &o, n);
            }
            E::At(o, i) => {
                let (o, i) = (o.eval(cx)?, i.eval(cx)?);
                match (&o, &i) {
                    (Value::Map(m), Value::Str(k)) => m.get(&**k).cloned().unwrap_or_default(),
                    // Dictionaries of scripts have texts as keys here, also those with numbers.
                    (Value::Map(m), Value::Int(k)) => m.get(&k.to_string()).cloned().unwrap_or_default(),
                    (_, i) if number(i).is_some() => {
                        let k = i.as_i64();
                        let len = if let Value::List(l) = &o { l.len() } else { parts(&o).map_or(0, |p| p.len()) } as i64;
                        let at = if k < 0 { k + len } else { k };
                        match &o {
                            Value::List(l) => l.get(at as usize).cloned().unwrap_or_default(),
                            o => parts(o).and_then(|p| p.get(at as usize).copied()).map_or(Value::Nil, Value::from),
                        }
                    }
                    _ => return Err("index a list with a number, a dictionary with its key: `Town._stock[\"wood\"]`, `Town._roads[3]`".into()),
                }
            }
            E::Not(a) => (!truthy(&a.eval(cx)?)).into(),
            E::Neg(a) => {
                let v = a.eval(cx)?;
                match (&v, parts(&v)) {
                    (Value::Int(i), _) => (-i).into(),
                    (_, Some(p)) => from_parts(&p.iter().map(|x| -x).collect::<Vec<_>>()),
                    _ => (-number(&v).ok_or("`-` needs a number")?).into(),
                }
            }
            E::Bin("&&", a, b) => (truthy(&a.eval(cx)?) && truthy(&b.eval(cx)?)).into(),
            E::Bin("||", a, b) => (truthy(&a.eval(cx)?) || truthy(&b.eval(cx)?)).into(),
            E::Bin(op, a, b) => {
                let (x, y) = (a.eval(cx)?, b.eval(cx)?);
                return binary(op, x, y).map_err(|e| format!("{e} in `{}`", self.show()));
            }
            E::If(c, a, b) => return if truthy(&c.eval(cx)?) { a.eval(cx) } else { b.eval(cx) },
            E::Call(None, f, a) => return function(cx, f, a),
            E::Call(Some(o), f, a) => return method(cx, o, f, a),
        })
    }
}

fn name(cx: &mut Cx, n: &str) -> Result<Value, String> {
    if let Some(v) = cx.vars.get(n) {
        return Ok(v.clone());
    }
    if let Some(me) = cx.me {
        if n == "self" {
            return Ok(me.into());
        }
        if n == "name" || n == "type" {
            return member(cx, &me.into(), n);
        }
        if let Some(v) = read(&cx.game.world, me, n) {
            return Ok(v);
        }
    }
    let w = &cx.game.world;
    match n {
        "tick" => return Ok((w.tick as i64).into()),
        "time" => return Ok(w.time.into()),
        "paused" => return Ok(w.paused.into()),
        "scene" => return Ok(w.current_scene.as_str().into()),
        _ => {}
    }
    if let Some(id) = lookup(w, n) {
        return Ok(id.into());
    }
    if cx.me.is_some() && n.chars().next().is_some_and(char::is_lowercase) {
        // Not every node of a group has the property.
        return Ok(Value::Nil);
    }
    if cx.strict {
        return Err(mote_runtime::resolve(w, n).unwrap_err());
    }
    cx.missing = Some(n.into());
    Ok(Value::Nil)
}

fn member(cx: &mut Cx, o: &Value, n: &str) -> Result<Value, String> {
    let axis = |names: [&str; 4]| names.iter().position(|a| *a == n);
    if let (Some(p), Some(i)) = (parts(o), axis(["x", "y", "z", "w"]).or(axis(["r", "g", "b", "a"]))) {
        return p.get(i).map(|x| (*x).into()).ok_or_else(|| format!("a vector of {} has no `{n}`", p.len()));
    }
    let w = &cx.game.world;
    match o {
        Value::Nil if cx.strict => Err(format!("`.{n}` of null")),
        Value::Nil => Ok(Value::Nil),
        Value::Node(id) if !w.alive(*id) => if cx.strict { Err(format!("`.{n}` of a freed node")) } else { Ok(Value::Nil) },
        Value::Node(id) => {
            if let Some(v) = read(w, *id, n) {
                return Ok(v);
            }
            let node = w.node(*id);
            match n {
                "name" => return Ok((&*node.name).into()),
                "type" => return Ok(node.node_type().name().into()),
                "path" => return Ok(w.path_of(*id).into()),
                "parent" => return Ok(node.parent.into()),
                "children" => return Ok(node.children.iter().map(|c| (*c).into()).collect::<Vec<Value>>().into()),
                _ => {}
            }
            if let Some(c) = w.find(*id, n) {
                return Ok(c.into());
            }
            let mut names: Vec<String> = node.node_type().props.iter().map(|p| p.name.to_string()).collect();
            if node.script_attached {
                names.extend(w.host().map(|h| h.state(w, *id).into_keys().collect::<Vec<_>>()).unwrap_or_default());
            }
            let hint = suggest(n, names.iter().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            let call = if node.node_type().has_method(n) { format!(" It is a method: write `{n}()`.") } else { hint };
            Err(format!("{} ({}) has no property `{n}`.{call}", show::name(w, *id), node.node_type().name()))
        }
        Value::Map(m) if m.contains_key("rect") && m.contains_key("tag") && !m.contains_key(n) => {
            // An element says only what it has; the rest has a clear answer too.
            let state = |s: &str| m.get("state").is_some_and(|l| l.as_list().iter().any(|x| x.as_str() == s));
            Ok(match n {
                "focused" | "focus" => state("focus").into(),
                "hovered" | "hover" => state("hover").into(),
                "pressed" | "active" => state("active").into(),
                "disabled" | "checked" => state(n).into(),
                "focusable" => false.into(),
                "text" => "".into(),
                "state" | "classes" | "options" => Value::List(Default::default()),
                "id" | "value" | "scroll" | "scroll_max" | "selector" => Value::Nil,
                _ => return Err(format!("an element has no `{n}`; it has text, value, visible, focused, hovered, pressed, disabled, checked, focusable, rect, id, classes, options, scroll, scroll_max")),
            })
        }
        Value::Map(m) => match (m.get(n), n) {
            (Some(v), _) => Ok(v.clone()),
            (None, "length") => Ok(m.len().into()),
            _ if cx.strict => Err(format!("no `{n}` here; there is {}", m.keys().cloned().collect::<Vec<_>>().join(", "))),
            _ => Ok(Value::Nil),
        },
        Value::List(l) if n == "length" => Ok(l.len().into()),
        Value::Str(s) if n == "length" => Ok(s.chars().count().into()),
        v => Err(format!("{} has no `{n}`", show::value(w, v))),
    }
}

fn binary(op: &str, a: Value, b: Value) -> Result<Value, String> {
    use std::cmp::Ordering::*;
    let bad = |a: &Value, b: &Value| format!("cannot use `{op}` on {} and {}", a.ty().name(), b.ty().name());
    match op {
        "==" => return Ok(equal(&a, &b).into()),
        "!=" => return Ok((!equal(&a, &b)).into()),
        "<" | "<=" | ">" | ">=" => {
            let o = match (number(&a), number(&b), &a, &b) {
                (Some(x), Some(y), ..) => x.partial_cmp(&y),
                (_, _, Value::Str(x), Value::Str(y)) => Some(x.cmp(y)),
                // Nothing is neither less nor more than anything.
                (_, _, Value::Nil, _) | (_, _, _, Value::Nil) => None,
                _ => return Err(bad(&a, &b)),
            };
            return Ok(match op { "<" => o == Some(Less), "<=" => matches!(o, Some(Less | Equal)), ">" => o == Some(Greater), _ => matches!(o, Some(Greater | Equal)) }.into());
        }
        _ => {}
    }
    if matches!((&a, &b), (Value::Nil, _) | (_, Value::Nil)) {
        return Ok(Value::Nil);
    }
    if let (Value::Str(x), "+") = (&a, op) {
        let y = if let Value::Str(y) = &b { y.to_string() } else { b.to_json().to_string() };
        return Ok(format!("{x}{y}").into());
    }
    let f = |x: f64, y: f64| match op { "+" => x + y, "-" => x - y, "*" => x * y, "/" => x / y, _ => x.rem_euclid(y) };
    if let (Some(x), Some(y)) = (number(&a), number(&b)) {
        let r = f(x, y);
        return Ok(if matches!((&a, &b), (Value::Int(_), Value::Int(_))) && r.fract() == 0.0 { Value::Int(r as i64) } else { r.into() });
    }
    let p = match (parts(&a), parts(&b), number(&a), number(&b)) {
        (Some(x), Some(y), ..) if x.len() == y.len() => x.iter().zip(&y).map(|(x, y)| f(*x as f64, *y as f64) as f32).collect::<Vec<_>>(),
        (Some(x), _, _, Some(y)) => x.iter().map(|x| f(*x as f64, y) as f32).collect(),
        (_, Some(y), Some(x), _) => y.iter().map(|y| f(x, *y as f64) as f32).collect(),
        _ => return Err(bad(&a, &b)),
    };
    Ok(from_parts(&p))
}

fn action(cx: &Cx, a: &str) -> Result<(), String> {
    let b = &cx.game.world.input.bindings;
    if b.contains_key(a) {
        return Ok(());
    }
    let hint = suggest(a, b.keys().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
    Err(format!("no input action `{a}`.{hint} Actions: {}", b.keys().filter(|k| !k.starts_with("ui_")).cloned().collect::<Vec<_>>().join(", ")))
}

/// Nodes that a group name, type name or list means.
pub fn select(w: &mut World, v: &Value) -> Result<Vec<NodeId>, String> {
    match v {
        Value::Str(s) => {
            let g = w.group(s);
            if g.is_empty() {
                if let Some(t) = registry().find(s) {
                    let mut v = w.of_type(t.id);
                    let order = w.tree_order();
                    v.sort_by_key(|n| order.iter().position(|o| o == n));
                    return Ok(v);
                }
            }
            Ok(g)
        }
        Value::Node(n) => Ok(vec![*n]),
        Value::List(l) => Ok(l.iter().map(Value::as_node).filter(|n| w.alive(*n)).collect()),
        Value::Nil => Ok(vec![]),
        _ => Err("expected a group, a node type or a list of nodes".into()),
    }
}

fn function(cx: &mut Cx, f: &str, a: &[E]) -> Result<Value, String> {
    let want = |lo: usize, hi: usize| if (lo..=hi).contains(&a.len()) { Ok(()) } else { Err(format!("{f}() takes {} arguments, got {}", if lo == hi { lo.to_string() } else { format!("{lo} to {hi}") }, a.len())) };
    let num = |cx: &mut Cx, e: &E| -> Result<f64, String> {
        let v = e.eval(cx)?;
        match number(&v) {
            Some(x) => Ok(x),
            None if v == Value::Nil => Ok(f64::NAN),
            None => Err(format!("{f}() needs numbers, got {}", v.ty().name())),
        }
    };
    match f {
        "count" | "any" | "all" | "sum" | "list" => {
            want(1, 2)?;
            let first = a[0].eval(cx)?;
            if a.len() == 1 && f == "count" && matches!(first, Value::Map(_) | Value::List(_)) {
                return Ok(first.as_list().len().max(first.as_map().map_or(0, |m| m.len())).into());
            }
            let nodes = select(&mut cx.game.world, &first)?;
            let Some(each) = a.get(1) else {
                return Ok(match f {
                    "count" => nodes.len().into(),
                    "any" => (!nodes.is_empty()).into(),
                    "list" => nodes.into_iter().map(Value::from).collect::<Vec<_>>().into(),
                    _ => return Err(format!("{f}(nodes, expression) needs an expression for each node")),
                });
            };
            let outer = cx.me;
            let mut vals = vec![];
            for n in nodes {
                cx.me = Some(n);
                let v = each.eval(cx);
                cx.me = outer;
                vals.push(v?);
            }
            Ok(match f {
                "count" => vals.iter().filter(|v| truthy(v)).count().into(),
                "any" => vals.iter().any(truthy).into(),
                "all" => vals.iter().all(truthy).into(),
                "sum" => vals.iter().map(|v| number(v).unwrap_or(0.0)).sum::<f64>().into(),
                _ => vals.into(),
            })
        }
        "nearest" => {
            want(2, 2)?;
            let (from, to) = (a[0].eval(cx)?, a[1].eval(cx)?);
            let nodes = select(&mut cx.game.world, &from)?;
            let Some(p) = vector(cx, &to) else { return Ok(Value::Nil) };
            let by = |cx: &mut Cx, n: NodeId| vector(cx, &n.into()).map_or(f32::MAX, |v| v.distance(p));
            let near = nodes.into_iter().filter(|n| to != Value::Node(*n)).map(|n| (by(cx, n), n)).min_by(|a, b| a.0.total_cmp(&b.0));
            Ok(near.map_or(Value::Nil, |n| n.1.into()))
        }
        "distance" => {
            want(2, 2)?;
            let (x, y) = (a[0].eval(cx)?, a[1].eval(cx)?);
            match (vector(cx, &x), vector(cx, &y)) {
                (Some(x), Some(y)) => Ok(x.distance(y).into()),
                _ if x == Value::Nil || y == Value::Nil => Ok(Value::Nil),
                _ => Err("distance() needs two placed nodes or positions".into()),
            }
        }
        "length" => {
            want(1, 1)?;
            let v = a[0].eval(cx)?;
            Ok(match (&v, parts(&v)) {
                (Value::List(l), None) => l.len().into(),
                (_, Some(p)) => p.iter().map(|x| x * x).sum::<f32>().sqrt().into(),
                (Value::Nil, _) => Value::Nil,
                _ => return Err("length() needs a vector".into()),
            })
        }
        "near" => {
            want(3, 3)?;
            let (x, y, t) = (a[0].eval(cx)?, a[1].eval(cx)?, num(cx, &a[2])?);
            if let (Some(x), Some(y)) = (number(&x), number(&y)) {
                return Ok(((x - y).abs() <= t).into());
            }
            match (vector(cx, &x), vector(cx, &y)) {
                (Some(x), Some(y)) => Ok((x.distance(y) as f64 <= t).into()),
                _ if x == Value::Nil || y == Value::Nil => Ok(false.into()),
                _ => Err("near(a, b, tolerance) needs numbers, positions or nodes".into()),
            }
        }
        "exists" => {
            want(1, 1)?;
            let strict = std::mem::replace(&mut cx.strict, false);
            let v = a[0].eval(cx);
            cx.strict = strict;
            Ok(match v? {
                Value::Str(s) => lookup(&cx.game.world, &s).is_some(),
                Value::Node(n) => cx.game.world.alive(n),
                v => v != Value::Nil,
            }.into())
        }
        "node" => {
            want(1, 1)?;
            let v = a[0].eval(cx)?;
            name(cx, v.as_str())
        }
        "screen" | "on_screen" => {
            want(1, 1)?;
            let v = a[0].eval(cx)?;
            let Value::Node(n) = v else { return if v == Value::Nil { Ok(v) } else { Err(format!("{f}() needs a node")) } };
            let p = screen::position(&cx.game.world, n);
            if f == "screen" {
                return Ok(p.map_or(Value::Nil, |p| p.into()));
            }
            let s = &cx.game.world.settings.window;
            Ok(p.is_some_and(|p| p.x >= 0.0 && p.y >= 0.0 && p.x <= s.width as f32 && p.y <= s.height as f32).into())
        }
        "ui" | "ui_all" => {
            want(1, 1)?;
            let sel = a[0].eval(cx)?;
            let hits = screen::elements(cx.game, sel.as_str());
            if f == "ui_all" {
                return Ok(hits.unwrap_or_default().iter().map(|h| Value::from_json(&h.1)).collect::<Vec<_>>().into());
            }
            match hits {
                Ok(h) => Ok(Value::from_json(&h[0].1)),
                Err(e) if cx.strict => Err(e),
                Err(_) => Ok(Value::Nil),
            }
        }
        "event" => {
            want(1, 1)?;
            let v = a[0].eval(cx)?;
            let (node, what) = v.as_str().rsplit_once('.').unwrap_or(("", v.as_str()));
            let at = |p: &str| node.is_empty() || p == node || p.strip_suffix(node).is_some_and(|r| r.ends_with('/'));
            Ok(cx.game.world.events.iter().rev().take_while(|e| e.seq > cx.since).filter(|e| (e.kind == what || e.detail == what) && at(&e.node)).count().into())
        }
        "errors" => {
            want(0, 0)?;
            Ok(cx.game.world.log.iter().rev().take_while(|l| l.seq > cx.since).filter(|l| l.level == mote_core::world::Level::Error).count().into())
        }
        "min" | "max" => {
            want(2, 9)?;
            let v = a.iter().map(|e| num(cx, e)).collect::<Result<Vec<_>, _>>()?;
            Ok(v.into_iter().reduce(if f == "min" { f64::min } else { f64::max }).unwrap().into())
        }
        "clamp" => {
            want(3, 3)?;
            let (x, lo, hi) = (num(cx, &a[0])?, num(cx, &a[1])?, num(cx, &a[2])?);
            Ok(x.max(lo).min(hi).into())
        }
        _ => {
            want(1, 1)?;
            let x = num(cx, &a[0])?;
            Ok(match f { "abs" => x.abs(), "round" => x.round(), "floor" => x.floor(), "ceil" => x.ceil(), _ => x.sqrt() }.into())
        }
    }
}

fn method(cx: &mut Cx, o: &E, f: &str, a: &[E]) -> Result<Value, String> {
    if let E::Name(n) = o {
        let args = |cx: &mut Cx| a.iter().map(|e| e.eval(cx)).collect::<Result<Vec<_>, _>>();
        if n == "Input" {
            let a = args(cx)?;
            let name = a.first().map(|v| v.as_str().to_string()).unwrap_or_default();
            action(cx, &name)?;
            let i = &cx.game.world.input;
            return Ok(match f {
                "pressed" => i.pressed(&name).into(),
                "just_pressed" => i.just_pressed(&name).into(),
                "just_released" => i.just_released(&name).into(),
                "strength" => i.strength(&name).into(),
                _ => return Err("Input has pressed, just_pressed, just_released, strength (action), and mouse".into()),
            });
        }
        let full = format!("{n}.{f}");
        if let Some(g) = cx.game.world.global_defs().into_iter().find(|g| g.name == full) {
            if !g.sig.contains("->") || n == "random" {
                return Err(format!("{full} changes the game; use the `global` command"));
            }
            let a = args(cx)?;
            return cx.game.world.call_global(&full, &a);
        }
    }
    let v = o.eval(cx)?;
    let Value::Node(id) = v else {
        return if v == Value::Nil && !cx.strict { Ok(v) } else { Err(format!("{f}() needs a node, got {}", v.ty().name())) };
    };
    let args = a.iter().map(|e| e.eval(cx)).collect::<Result<Vec<_>, _>>()?;
    let w = &mut cx.game.world;
    if !w.alive(id) {
        return if cx.strict { Err("the node was freed".into()) } else { Ok(Value::Nil) };
    }
    let ask = |n: &str| ["is", "has", "get", "can"].iter().any(|p| n.len() > p.len() && n.to_lowercase().starts_with(p));
    let own = w.node(id).script_attached && w.host().is_some_and(|h| h.has_method(w, id, f));
    let built_in = w.node(id).node_type().methods.iter().find(|m| m.name == f).map(|m| m.sig.contains("->") && !f.starts_with("move_"));
    match built_in {
        Some(false) => Err(format!("{f}() changes the game; use the `call` command")),
        None if own && !ask(f) => Err(format!("only script methods named is.., has.., get.. or can.. are asked here, because others may change the game; use the `call` command for {f}()")),
        _ => w.call(id, f, &args),
    }
}
