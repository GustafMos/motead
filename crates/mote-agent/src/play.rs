//! The play language: input as an agent writes it, turned into the events of each tick.

use crate::expr::{self, Cx, Expr};
use crate::{screen, show};
use mote_core::Value;
use mote_core::glam::Vec2;
use mote_core::input::{check_binding, key_name, InputEvent, TouchPhase};
use mote_core::registry::suggest;
use mote_core::World;
use mote_runtime::Game;
use std::collections::BTreeMap;

pub const HELP: &str = "\
Input is a list of steps separated by `;` or new lines. Times are ticks, or seconds as `0.5s`.
  right 60                    hold the action `right` for 60 ticks; without a time: 1 tick
  right 60; right+jump 4      `right` stays down across both, `jump` is pressed at tick 61
  right*0.5 30                half strength
  Space 2, key:A 10, mouse:left 5, pad:south 2     keys, mouse buttons and pads directly; all names are listed below
  right until Player.position.x > 300              hold until it is true, at most 600 ticks; `max 120` after it sets another limit
  wait 20                     nothing pressed; `wait until exists(Boss)`
  press sprint ... release sprint                  stays down over later steps; `release all`
  click 640,360   click #play   click Enemy right  screen position, UI selector or node, and button; 2 ticks
  click Menu #play            the element in the UILayer `Menu`, when several layers have that id
  move nearest(\"enemies\", Player)               any target may be an expression, taken at that moment; `move` to nothing does nothing
  move 100,200   drag 10,10 200,80 20   wheel -1   aim -30,5 10     mouse; `aim` is relative motion, shared over its ticks
  stick left 1,0 30           pad stick, y down
  screen 1600x720             another window size; only stretch `expand` shows more or less of the game then
  type hello world            text for the focused field
  touch 100,200 10            finger on the screen
  steam {\"name\": \"Ada\", \"achievements\": {\"ACH_1\": false}}     play Steam: what the game knows of it from now on
  steam join {\"lobby\": \"7\"}  something that `Steam.Events()` has in this tick; both only where Steam is off
  (jump 2; wait 20) x3        repeat
Whatever is held at the end of a call is released by the next one, unless that one goes on holding it.";

const UNTIL_MAX: u64 = 600;

#[derive(Clone, Debug)]
enum Do {
    /// Sources and strengths that are down for the whole step.
    Hold(Vec<(String, f32)>),
    Press(Vec<(String, f32)>),
    Release(Vec<String>),
    Screen(f32, f32),
    Click(Target, String),
    Move(Target),
    Drag(Target, Target),
    Wheel(f32, f32),
    Aim(Vec2),
    Stick(String, Vec2),
    Type(String),
    Touch(Target),
    /// News as the module `steam` takes them.
    Steam(serde_json::Value),
}

#[derive(Clone, Debug)]
enum Target {
    At(Vec2),
    /// A UI selector or a node path.
    Thing(String),
}

#[derive(Clone, Debug)]
struct Step {
    what: Do,
    ticks: u64,
    until: Option<Expr>,
    text: String,
}

/// A play text that is being played.
#[derive(Clone, Debug, Default)]
pub struct Play {
    steps: Vec<Step>,
    i: usize,
    /// Ticks spent in the current step.
    n: u64,
    from: Vec2,
    waited: bool,
    /// Ticks spent waiting for the layout of an interface, on top of the times in the text.
    pub late: u64,
}

/// Sources pressed by an agent. The value says whether it stays down over later steps.
pub type Down = BTreeMap<String, bool>;

impl Play {
    pub fn parse(w: &World, text: &str) -> Result<Play, String> {
        let mut steps = vec![];
        parse_list(w, text, &mut steps)?;
        if steps.len() > 20_000 {
            return Err("the input has more than 20000 steps".into());
        }
        Ok(Play { steps, ..Default::default() })
    }

    /// Ticks it takes, at most, when steps wait for conditions.
    pub fn len(&self) -> u64 {
        self.steps.iter().map(|s| s.ticks).sum()
    }

    pub fn done(&self) -> bool {
        self.i >= self.steps.len()
    }

    /// Call after a tick: `until` steps end when their condition holds.
    pub fn ticked(&mut self, cx: &mut Cx) -> Result<(), String> {
        let Some(s) = self.steps.get(self.i).filter(|_| !self.waited) else { return Ok(()) };
        let met = match &s.until {
            Some(e) => e.holds(cx)?,
            None => false,
        };
        if s.until.is_some() && !met && self.n >= s.ticks {
            let (text, why) = (s.text.clone(), s.until.as_ref().unwrap().explain(cx));
            return Err(format!("input `{text}` waited {} ticks in vain; {why}", self.n));
        }
        if met || self.n >= s.ticks {
            self.i += 1;
            self.n = 0;
        }
        Ok(())
    }

    /// Events of the next tick.
    pub fn next(&mut self, game: &mut Game, down: &mut Down) -> Result<Vec<InputEvent>, String> {
        let mut ev = vec![];
        let Some(s) = self.steps.get(self.i).cloned() else {
            hold(&mut ev, down, &[]);
            return Ok(ev);
        };
        // A new or changed interface has places for its elements only after a tick.
        let target = match &s.what { Do::Click(t, _) | Do::Move(t) | Do::Drag(t, _) | Do::Touch(t) => Some(t), _ => None };
        if self.n == 0 && !self.waited && target.is_some_and(|t| t.waits(game)) {
            (self.waited, self.late) = (true, self.late + 1);
            hold(&mut ev, down, &[]);
            return Ok(ev);
        }
        self.waited = false;
        let first = self.n == 0;
        self.n += 1;
        let last = self.n == s.ticks;
        let fail = |e: String| format!("input `{}`: {e}", s.text);
        let mouse = |game: &Game, p: Vec2| {
            let d = p - game.world.input.mouse;
            InputEvent::MouseMove { x: p.x, y: p.y, dx: d.x, dy: d.y }
        };
        match &s.what {
            Do::Hold(list) => hold(&mut ev, down, list),
            _ if first => hold(&mut ev, down, &[]),
            _ => {}
        }
        match &s.what {
            Do::Hold(_) => {}
            Do::Screen(width, height) => {
                // As the window does: the design size always fits, and the rest is added around it.
                let w = &game.world.settings.window;
                let k = (width / w.width as f32).min(height / w.height as f32);
                ev.push(InputEvent::Screen { width: (width / k).round(), height: (height / k).round() });
            }
            Do::Press(list) => {
                for (k, v) in list {
                    down.insert(k.clone(), true);
                    ev.push(source(k, *v));
                }
            }
            Do::Release(list) => {
                let all = list.iter().any(|k| k == "all");
                let gone: Vec<String> = down.keys().filter(|k| all || list.contains(k)).cloned().collect();
                for k in gone {
                    down.remove(&k);
                    ev.push(source(&k, 0.0));
                }
            }
            Do::Click(t, b) => {
                if first {
                    let p = t.find(game, true).map_err(fail)?;
                    ev.push(mouse(game, p));
                }
                ev.push(InputEvent::MouseButton { button: b.clone(), pressed: first });
            }
            // `move nearest(...)` with nothing there leaves the mouse where it is.
            Do::Move(t) if !t.nothing(game) => {
                let p = t.find(game, false).map_err(fail)?;
                ev.push(mouse(game, p));
            }
            Do::Move(_) => {}
            Do::Drag(a, b) => {
                if first {
                    self.from = a.find(game, false).map_err(fail)?;
                    ev.push(mouse(game, self.from));
                    ev.push(source("mouse:left", 1.0));
                } else {
                    let to = b.find(game, false).map_err(fail)?;
                    // The last tick only lets go.
                    let k = ((self.n - 1) as f32 / (s.ticks - 2).max(1) as f32).min(1.0);
                    ev.push(mouse(game, self.from.lerp(to, k)));
                    if last {
                        ev.push(source("mouse:left", 0.0));
                    }
                }
            }
            Do::Wheel(dx, dy) => ev.push(InputEvent::Wheel { dx: *dx, dy: *dy }),
            Do::Aim(d) => {
                let (m, d) = (game.world.input.mouse, *d / s.ticks as f32);
                // A captured mouse only moves relatively.
                let p = if game.world.input.mouse_captured { m } else { m + d };
                ev.push(InputEvent::MouseMove { x: p.x, y: p.y, dx: d.x, dy: d.y });
            }
            Do::Stick(side, v) => {
                for (axis, v) in [("x", v.x), ("y", v.y)] {
                    let axis = format!("{side}_{axis}");
                    if first {
                        ev.push(InputEvent::PadAxis { pad: 0, axis: axis.clone(), value: v });
                        down.insert(format!("axis:{axis}"), false);
                    }
                }
            }
            Do::Steam(news) => ev.push(InputEvent::Service { name: "steam".into(), data: news.clone() }),
            Do::Type(t) => ev.push(InputEvent::Text { text: t.clone() }),
            Do::Touch(t) => {
                let p = t.find(game, false).map_err(fail)?;
                let phase = if first { TouchPhase::Start } else if last { TouchPhase::End } else { TouchPhase::Move };
                ev.push(InputEvent::Touch { id: 1, x: p.x, y: p.y, phase });
            }
        }
        Ok(ev)
    }
}

/// Release what is not in `list`, press what is new in it.
fn hold(ev: &mut Vec<InputEvent>, down: &mut Down, list: &[(String, f32)]) {
    let gone: Vec<String> = down.iter().filter(|(k, sticky)| !**sticky && !list.iter().any(|l| l.0 == **k)).map(|(k, _)| k.clone()).collect();
    for k in gone {
        down.remove(&k);
        ev.push(source(&k, 0.0));
    }
    for (k, v) in list {
        if !down.contains_key(k) {
            down.insert(k.clone(), false);
            ev.push(source(k, *v));
        }
    }
}

fn source(k: &str, v: f32) -> InputEvent {
    match k.split_once(':') {
        Some(("key", key)) => InputEvent::Key { key: key.into(), pressed: v > 0.0 },
        Some(("mouse", b)) => InputEvent::MouseButton { button: b.into(), pressed: v > 0.0 },
        Some(("pad", b)) => InputEvent::PadButton { pad: 0, button: b.into(), value: v },
        Some(("axis", a)) => InputEvent::PadAxis { pad: 0, axis: a.into(), value: v },
        _ => InputEvent::Action { action: k.strip_prefix("action:").unwrap_or(k).into(), strength: v },
    }
}

/// What is down in the game now, for a session in which only agents press things.
pub fn pressed(w: &World, sticky: &Down) -> Down {
    let j = serde_json::to_value(&w.input).unwrap_or_default();
    let mut out = Down::new();
    for (field, prefix) in [("down", ""), ("forced", "action:")] {
        for (k, v) in j[field].as_object().into_iter().flatten() {
            let k = format!("{prefix}{k}");
            if !k.starts_with("wheel:") && v.as_f64() != Some(0.0) {
                out.insert(k.clone(), sticky.get(&k).copied().unwrap_or(false));
            }
        }
    }
    out
}

/// Name of an action, key, button as `action:`, `key:`, `mouse:` or `pad:`.
fn named(w: &World, s: &str) -> Result<String, String> {
    let bindings = &w.input.bindings;
    if bindings.contains_key(s) {
        return Ok(format!("action:{s}"));
    }
    match s.split_once(':') {
        Some(("action", a)) if bindings.contains_key(a) => return Ok(s.into()),
        Some(("key", k)) => {
            if let Some(k) = key_name(k) {
                return Ok(format!("key:{k}"));
            }
            return check_binding(s).map(|()| s.into());
        }
        Some(("mouse" | "pad", _)) => return check_binding(s).map(|()| s.into()),
        Some(("axis", _)) => return Err("move a stick with `stick left 1,0 30`".into()),
        Some(("wheel", _)) => return Err("turn the wheel with `wheel -1`".into()),
        _ => {}
    }
    if let Some(k) = key_name(s) {
        return Ok(format!("key:{k}"));
    }
    let own: Vec<&str> = bindings.keys().map(String::as_str).collect();
    let hint = suggest(s, own.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
    Err(format!("`{s}` is no input action, key or button.{hint} Actions: {}. Others: Space, key:A, mouse:left, pad:south; `api topic=input` has all", own.iter().filter(|k| !k.starts_with("ui_")).copied().collect::<Vec<_>>().join(", ")))
}

impl Target {
    fn parse(s: &str) -> Target {
        point(s).map_or_else(|_| Target::Thing(s.into()), Target::At)
    }
    /// An element of an interface that has not been laid out yet.
    fn waits(&self, game: &mut Game) -> bool {
        matches!(self, Target::Thing(s) if !s.contains('(') && expr::lookup(&game.world, s).is_none() && screen::unready(game))
    }
    /// An expression that has no node to give at this moment.
    fn nothing(&self, game: &mut Game) -> bool {
        matches!(self, Target::Thing(s) if s.contains('(') && Expr::parse(s).and_then(|e| e.eval(&mut Cx::new(game))).is_ok_and(|v| v == Value::Nil))
    }
    /// `click`: it must also be what gets a click there.
    fn find(&self, game: &mut Game, click: bool) -> Result<Vec2, String> {
        let s = match self {
            Target::At(p) => return Ok(*p),
            Target::Thing(s) => s.as_str(),
        };
        if s.contains('(') && s.ends_with(')') {
            let v = Expr::parse(s)?.eval(&mut Cx::new(game))?;
            return match v {
                Value::Vec2(p) => Ok(p),
                Value::Node(n) => screen::position(&game.world, n).ok_or_else(|| format!("{} is not on the screen", show::name(&game.world, n))),
                v => Err(format!("`{s}` is {}, not a node or a screen position", show::value(&game.world, &v))),
            };
        }
        if let Some(n) = expr::lookup(&game.world, s) {
            return screen::position(&game.world, n).ok_or_else(|| format!("{} is not on the screen", show::name(&game.world, n)));
        }
        let hits = screen::elements(game, s).map_err(|e| if s.contains(['#', '.', '[']) { e } else { format!("no node or element `{s}`") })?;
        let seen = hits.iter().find(|h| h.1["visible"] == true).ok_or_else(|| format!("{s} is hidden"))?;
        if seen.1["state"].as_array().is_some_and(|a| a.iter().any(|x| x == "disabled")) {
            return Err(format!("{s} is disabled"));
        }
        let at = screen::center(&seen.1);
        if click {
            let own = seen.1["id"].as_str().map(|i| format!("#{i}")).or(seen.1["selector"].as_str().map(String::from)).unwrap_or_default();
            if let Some(by) = game.ui(|w, u| u.cover(w, seen.0, &own, at)) {
                return Err(format!("{s} is covered by {by} at {:.0},{:.0}, which would get the click. `click {:.0},{:.0}` clicks there anyway", at.x, at.y, at.x, at.y));
            }
        }
        Ok(at)
    }
}

fn point(s: &str) -> Result<Vec2, String> {
    let bad = || format!("expected x,y without spaces, got `{s}`");
    let (x, y) = s.split_once(',').ok_or_else(bad)?;
    Ok(Vec2::new(x.trim().parse().map_err(|_| bad())?, y.trim().parse().map_err(|_| bad())?))
}

/// Ticks from `30` or `0.5s`.
pub fn duration(w: &World, s: &str) -> Result<u64, String> {
    let bad = || format!("`{s}` is not a time; write ticks as `30` or seconds as `0.5s`");
    let n = match s.strip_suffix('s') {
        Some(x) => (x.parse::<f64>().map_err(|_| bad())? * w.settings.tick_rate as f64).round(),
        None => s.parse::<u64>().map_err(|_| bad())? as f64,
    };
    if (1.0..=1e6).contains(&n) { Ok(n as u64) } else { Err(bad()) }
}

/// Split at `;` and line ends outside of brackets and strings.
fn split(text: &str) -> Result<Vec<&str>, String> {
    let (mut depth, mut from, mut quote, mut out) = (0i32, 0, None, vec![]);
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"') => quote = Some(c),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            (None, ';' | '\n') if depth == 0 => {
                out.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("input: brackets do not match".into());
    }
    out.push(&text[from..]);
    Ok(out.into_iter().map(str::trim).filter(|s| !s.is_empty()).collect())
}

fn parse_list(w: &World, text: &str, out: &mut Vec<Step>) -> Result<(), String> {
    for item in split(text)? {
        if let Some((body, times)) = item.strip_prefix('(').and_then(|r| r.rsplit_once(')')) {
            let n: usize = times.trim().trim_start_matches(['x', 'X', '*']).trim().parse().map_err(|_| format!("input: write repeats as `(jump 2; wait 20) x3`, got `{item}`"))?;
            let mut inner = vec![];
            parse_list(w, body, &mut inner)?;
            if n.saturating_mul(inner.len()) > 20_000 {
                return Err("the input has more than 20000 steps".into());
            }
            (0..n).for_each(|_| out.extend(inner.iter().cloned()));
        } else {
            out.push(step(w, item).map_err(|e| format!("input `{item}`: {e}"))?);
        }
    }
    Ok(())
}

fn step(w: &World, item: &str) -> Result<Step, String> {
    // `right until x > 5 max 60`: the limit is read as `until` in a test writes it.
    let (body, until, limit) = match item.split_once(" until ") {
        Some((b, e)) => {
            let (e, limit) = match e.rsplit_once(" max ") {
                Some((e, n)) => (e, Some(duration(w, n.trim())?)),
                None => (e, None),
            };
            (b.trim(), Some(Expr::parse(e)?), limit)
        }
        None => (item, None, None),
    };
    let longest = limit.unwrap_or(UNTIL_MAX);
    let mut words: Vec<&str> = body.split_whitespace().collect();
    if let ([_], Ok(n)) = (&words[..], duration(w, words[0])) {
        return Ok(Step { text: item.into(), what: Do::Hold(vec![]), ticks: if until.is_some() { longest } else { n }, until });
    }
    let verb = words[0];
    // The time is the last word where one is allowed.
    let time = |words: &mut Vec<&str>, at: usize, default: u64| -> Result<u64, String> {
        if until.is_some() {
            return Ok(longest);
        }
        if words.len() <= at { Ok(default) } else { duration(w, words.remove(at)) }
    };
    let need = |words: &Vec<&str>, n: usize, usage: &str| if words.len() == n { Ok(()) } else { Err(format!("write it as `{usage}`")) };
    let sources = |s: &str| s.split('+').map(|k| {
        let (k, v) = match k.split_once('*') {
            Some((k, v)) => (k, v.parse::<f32>().ok().filter(|v| (0.0..=1.0).contains(v)).ok_or("strength must be 0 to 1")?),
            None => (k, 1.0),
        };
        Ok((named(w, k)?, v))
    }).collect::<Result<Vec<_>, String>>();
    let is_action = w.input.bindings.contains_key(verb);
    let (what, ticks) = match verb {
        "wait" => {
            let t = time(&mut words, 1, 1)?;
            need(&words, 1, "wait 20")?;
            (Do::Hold(vec![]), t)
        }
        "press" if words.len() > 1 => (Do::Press(sources(&words[1..].join("+"))?), 1),
        "release" if words.len() > 1 => {
            let list = if words[1] == "all" { vec!["all".into()] } else { sources(&words[1..].join("+"))?.into_iter().map(|s| s.0).collect() };
            (Do::Release(list), 1)
        }
        "screen" if !is_action => {
            let size = words.get(1).and_then(|s| s.split_once(['x', ','])).and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)));
            let (x, y) = size.filter(|s| s.0 >= 1.0 && s.1 >= 1.0).ok_or("write it as `screen 1600x720`")?;
            let win = &w.settings.window;
            if win.stretch != "expand" {
                return Err(format!("with stretch = \"{}\" the game always shows {}x{}, whatever the size of the window; only \"expand\" changes that", win.stretch, win.width, win.height));
            }
            (Do::Screen(x, y), 1)
        }
        "click" if !is_action => {
            let button = match words.last() {
                Some(b @ (&"right" | &"left" | &"middle")) if words.len() > 2 => {
                    let b = b.to_string();
                    words.pop();
                    b
                }
                _ => "left".into(),
            };
            if words.len() < 2 {
                return Err("write it as `click 640,360`, `click #play` or `click Enemy right`".into());
            }
            (Do::Click(Target::parse(&words[1..].join(" ")), button), 2)
        }
        "move" if !is_action => {
            if words.len() < 2 {
                return Err("write it as `move 100,200` or `move Enemy`".into());
            }
            (Do::Move(Target::parse(&words[1..].join(" "))), 1)
        }
        "drag" if !is_action => {
            let t = time(&mut words, 3, 10)?;
            need(&words, 3, "drag 10,10 200,80 20")?;
            (Do::Drag(Target::parse(words[1]), Target::parse(words[2])), t.max(3))
        }
        "wheel" => {
            need(&words, 2, "wheel -1")?;
            let v = point(words[1]).or_else(|_| words[1].parse().map(|y| Vec2::new(0.0, y)).map_err(|_| "write it as `wheel -1`; up is positive".to_string()))?;
            (Do::Wheel(v.x, v.y), 1)
        }
        "aim" if !is_action => {
            let t = time(&mut words, 2, 1)?;
            need(&words, 2, "aim -30,5 10")?;
            (Do::Aim(point(words[1])?), t)
        }
        "stick" => {
            let t = time(&mut words, 3, 1)?;
            if words.len() != 3 || !matches!(words[1], "left" | "right") {
                return Err("write it as `stick left 1,0 30`".into());
            }
            (Do::Stick(words[1].into(), point(words[2])?.clamp(-Vec2::ONE, Vec2::ONE)), t)
        }
        "type" if !is_action => (Do::Type(body[4..].trim_start().to_string()), 1),
        "steam" if !is_action && words.len() > 1 => (Do::Steam(steam(body[5..].trim())?), 1),
        "touch" if !is_action => {
            let t = time(&mut words, 2, 3)?;
            need(&words, 2, "touch 100,200 10")?;
            (Do::Touch(Target::parse(words[1])), t.max(2))
        }
        _ => {
            let t = time(&mut words, 1, 1)?;
            if words.len() != 1 {
                return Err("expected `source+source ticks`, such as `right+jump 4`".into());
            }
            (Do::Hold(sources(verb)?), t)
        }
    };
    Ok(Step { what, ticks, until, text: item.into() })
}

/// `{"name": "Ada"}` for facts, `join {"lobby": "7"}` for an event.
fn steam(text: &str) -> Result<serde_json::Value, String> {
    let (event, map) = text.split_at(text.find('{').unwrap_or(text.len()));
    let mut data: serde_json::Value = serde_json::from_str(if map.is_empty() { "{}" } else { map }).map_err(|e| format!("write it as `steam {{\"name\": \"Ada\"}}` or `steam join {{\"lobby\": \"7\"}}`: {e}"))?;
    if event.is_empty() {
        return Ok(serde_json::json!({"facts": data}));
    }
    data["event"] = event.trim().into();
    Ok(serde_json::json!({"event": data}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked() {
        let w = World::new(mote_core::Settings::parse("[input]\njump = [\"key:Space\", \"pad:south\"]").unwrap(), std::rc::Rc::new(mote_core::MemoryAssets::default()));
        for (ok, is) in [("jump", "action:jump"), ("key:a", "key:A"), ("shift", "key:ShiftLeft"), ("pad:r1", "pad:r1"), ("key:IntlBackslash", "key:IntlBackslash")] {
            assert_eq!(named(&w, ok).unwrap(), is);
        }
        for (bad, hint) in [("pad:rb", "pad:r1"), ("key:Spcae", "key:Space"), ("jmp", "`jump`"), ("axis:left_x", "stick left"), ("mouse:lefft", "mouse:left")] {
            let e = named(&w, bad).unwrap_err();
            assert!(e.contains(hint), "{bad}: {e}");
        }
        assert!(step(&w, "screen 1024x768").unwrap_err().contains("expand"));
    }

    #[test]
    fn a_play_can_be_steam() {
        let w = World::new(mote_core::Settings::default(), std::rc::Rc::new(mote_core::MemoryAssets::default()));
        for (text, news) in [
            (r#"steam {"name": "A; B", "stats": {"kills": 2}}"#, r#"{"facts": {"name": "A; B", "stats": {"kills": 2}}}"#),
            (r#"steam join {"lobby": "7"}"#, r#"{"event": {"event": "join", "lobby": "7"}}"#),
            ("steam lobbies", r#"{"event": {"event": "lobbies"}}"#),
        ] {
            let p = Play::parse(&w, text).unwrap();
            assert!(p.steps.len() == 1 && matches!(&p.steps[0].what, Do::Steam(n) if *n == serde_json::from_str::<serde_json::Value>(news).unwrap()), "{p:?}");
        }
        assert!(Play::parse(&w, "steam {name}").unwrap_err().contains("write it as"));
    }
}
