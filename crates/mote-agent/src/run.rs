//! Playing the game forward: `step`, `trace` and the test runner share one [`Job`]. Without a
//! running window it advances the game itself, otherwise it goes along with the window's ticks.

use crate::commands::{p, Args, Command};
use crate::expr::{Cx, Expr};
use crate::play::{self, Down, Play};
use crate::state::State;
use crate::{show, Reply, Session};
use mote_core::input::InputEvent;
use mote_core::world::{Event, Level, LogEntry};
use mote_core::{Value, World};
use mote_runtime::Game;
use std::collections::BTreeMap;

const MAX_TICKS: u64 = 36_000;
const UNTIL_DEFAULT: u64 = 600;

/// Newest log entry or event so far.
pub fn seq(w: &World) -> u64 {
    w.log.back().map_or(0, |l| l.seq).max(w.events.back().map_or(0, |e| e.seq))
}

#[derive(Default)]
pub struct Trace {
    pub exprs: Vec<Expr>,
    /// Tick and values of every tick, not only of those shown.
    pub rows: Vec<(u64, Vec<Value>)>,
}

impl Trace {
    pub fn parse(list: &[&str]) -> Result<Trace, String> {
        Ok(Trace { exprs: list.iter().map(|e| Expr::parse(e)).collect::<Result<_, _>>()?, ..Default::default() })
    }
    pub fn sample(&mut self, cx: &mut Cx) -> Result<(), String> {
        let row = self.exprs.iter().map(|e| e.eval(cx)).collect::<Result<_, _>>()?;
        self.rows.push((cx.game.world.tick, row));
        Ok(())
    }
}

/// A piece of play.
pub struct Job {
    play: Play,
    /// Over as soon as the input is: nobody said how long it takes.
    brief: bool,
    until: Vec<Expr>,
    /// Conditions that must hold after every tick.
    never: Vec<Expr>,
    last: u64,
    /// Tick after the last step. A saved game that was loaded meanwhile has another number.
    now: u64,
    pub start: u64,
    pub since: u64,
    before: State,
    /// A tick later, see [`State::diff`].
    early: Option<State>,
    pub trace: Trace,
    /// `Ok(true)`: the condition was met.
    pub end: Option<Result<bool, String>>,
    /// Log counts at the start: repeats of an old message get no new entry.
    counts: BTreeMap<u64, u32>,
}

impl Job {
    pub fn new(game: &mut Game, input: &str, ticks: Option<u64>, until: &[Expr], never: &[Expr], trace: Trace) -> Result<Job, String> {
        let play = Play::parse(&game.world, input)?;
        let brief = ticks.is_none() && until.is_empty() && play.len() > 0;
        let ticks = ticks.unwrap_or(match (play.len(), until.is_empty()) {
            (0, true) => 1,
            (0, false) => UNTIL_DEFAULT,
            (n, true) => n,
            (n, false) => n.max(UNTIL_DEFAULT),
        });
        if ticks > MAX_TICKS {
            return Err(format!("at most {MAX_TICKS} ticks at once, got {ticks}"));
        }
        let w = &game.world;
        Ok(Job {
            play,
            brief,
            until: until.to_vec(),
            never: never.to_vec(),
            last: w.tick + ticks,
            now: w.tick,
            start: w.tick,
            since: seq(w),
            before: State::of(w),
            early: None,
            trace,
            end: (ticks == 0).then_some(Ok(false)),
            counts: w.log.iter().map(|l| (l.seq, l.count)).collect(),
        })
    }

    pub fn input(&mut self, game: &mut Game, down: &mut Down) -> Vec<InputEvent> {
        if self.end.is_some() {
            return vec![];
        }
        self.play.next(game, down).unwrap_or_else(|e| {
            self.end = Some(Err(e));
            vec![]
        })
    }

    pub fn ticked(&mut self, game: &mut Game) {
        let tick = game.world.tick;
        // Loading a saved game moves the clock, and what is counted with it.
        for t in [&mut self.last, &mut self.start] {
            *t = (*t + tick).saturating_sub(self.now + 1);
        }
        if self.early.is_none() && tick == self.start + 1 {
            self.early = Some(State::of(&game.world));
        }
        self.now = tick;
        if self.end.is_none() {
            self.end = self.check(game).transpose();
        }
    }

    /// Whether to go on after a tick.
    fn check(&mut self, game: &mut Game) -> Result<Option<bool>, String> {
        let mut cx = Cx { strict: false, since: self.since, ..Cx::new(game) };
        self.play.ticked(&mut cx)?;
        self.trace.sample(&mut cx)?;
        for e in &self.never {
            if e.holds(&mut cx)? {
                let (why, now) = (e.explain(&mut cx), cx.game.world.tick);
                return Err(format!("`{}` became true at tick {now} (+{}): {why}", e.text, now.saturating_sub(self.start)));
            }
        }
        for e in &self.until {
            if !e.holds(&mut cx)? {
                return Ok((game.world.tick >= self.last + self.play.late || game.world.quit_requested).then_some(false));
            }
        }
        let met = !self.until.is_empty();
        let over = self.brief && self.play.done();
        Ok((met || over || game.world.tick >= self.last + self.play.late || game.world.quit_requested).then_some(met))
    }

    /// Log entries since the start that are worth reading.
    pub fn log(&self, w: &World) -> Vec<LogEntry> {
        w.log.iter().filter_map(|l| {
            let old = self.counts.get(&l.seq).copied().unwrap_or(0);
            (l.count > old).then(|| LogEntry { count: l.count - old, ..l.clone() })
        }).collect()
    }

    pub fn changed(&self, w: &World, under: Option<&str>, max: usize) -> String {
        self.before.diff(&State::of(w), self.early.as_ref(), w, under, max)
    }
}

impl Session {
    /// Play a job to its end. `None`: ask again later, the window's ticks advance it.
    pub(crate) fn play(&mut self, make: impl FnOnce(&mut Game) -> Result<Job, String>) -> Result<Option<Job>, String> {
        if self.waited == 0.0 {
            if let Some(j) = self.work.job.as_ref().filter(|j| j.end.is_none()) {
                return Err(format!("another step is still running, from tick {} to at most {}; now at {}", j.start, j.last, self.game.world.tick));
            }
            let j = make(&mut self.game)?;
            if self.stepping() && !self.live {
                self.work.down = play::pressed(&self.game.world, &self.work.down);
            }
            self.work.job = Some(j);
        }
        if self.stepping() {
            while self.work.job.as_ref().is_some_and(|j| j.end.is_none()) {
                self.tick(vec![]);
            }
        }
        match self.work.job.take() {
            None => Err("the step was dropped because the game was restarted or rewound".into()),
            Some(j) if j.end.is_some() => Ok(Some(j)),
            j => {
                self.work.job = j;
                Ok(None)
            }
        }
    }
}

/// `tick 120 -> 180 (+60, 1 s)`.
pub fn span(w: &World, from: u64) -> String {
    let n = w.tick.saturating_sub(from);
    format!("tick {from} -> {} (+{n}, {} s)", w.tick, show::num(n as f64 / w.settings.tick_rate as f64))
}

pub fn exprs(a: &Args, k: &str) -> Result<Vec<Expr>, String> {
    a.str(k).map(Expr::parse).transpose().map(|e| e.into_iter().collect())
}

fn ticks(s: &Session, a: &Args, k: &str) -> Result<Option<u64>, String> {
    a.str(k).map(|t| if t == "0" { Ok(0) } else { play::duration(&s.game.world, t) }).transpose()
}

fn step(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let until = exprs(a, "until")?;
    let max = match ticks(s, a, "ticks")? {
        None if !until.is_empty() => ticks(s, a, "max")?,
        t => t,
    };
    let shown = a.list("show").iter().map(|e| Expr::parse(e)).collect::<Result<Vec<_>, _>>()?;
    let input = a.text("input").to_string();
    let Some(j) = s.play(|g| Job::new(g, &input, max, &until, &[], Trace::default()))? else { return Ok(Reply::pending()) };
    let mut out = report(s, &j, a.str("node"), &until);
    if !shown.is_empty() {
        let mut cx = Cx { strict: false, since: j.since, ..Cx::new(&mut s.game) };
        out += "\nshow:";
        for e in &shown {
            let v = e.eval(&mut cx).map(|v| show::value(&cx.game.world, &v)).unwrap_or_else(|e| e);
            out += &format!("\n  {} = {v}", e.text);
        }
    }
    #[allow(unused_mut)]
    let mut r = Reply::text(out);
    #[cfg(not(target_arch = "wasm32"))]
    if a.on("shot") {
        r.images.push(crate::shot::plain(s)?);
    }
    Ok(r)
}

/// What a finished job did, in words.
fn report(s: &mut Session, j: &Job, node: Option<&str>, until: &[Expr]) -> String {
    let under = node.and_then(|n| mote_runtime::resolve(&s.game.world, n).ok()).map(|n| s.game.world.path_of(n));
    let mut out = span(&s.game.world, j.start);
    match j.end.as_ref().unwrap() {
        Err(e) => out += &format!("\nSTOPPED: {e}"),
        Ok(true) => out += &format!("; met: {}", until[0].text),
        Ok(false) => {
            for e in until {
                let mut cx = Cx { strict: false, since: j.since, ..Cx::new(&mut s.game) };
                out += &format!("\nNOT met: {}; {}", e.text, e.explain(&mut cx));
                if let Some(m) = &cx.missing {
                    out += &format!(". Note: {}", mote_runtime::resolve(&cx.game.world, m).err().unwrap_or_default());
                }
            }
        }
    }
    let w = &s.game.world;
    if w.quit_requested {
        out += "\nThe game has asked to quit.";
    }
    #[cfg(not(target_arch = "wasm32"))]
    if s.game.script_state().state == "failed" {
        out += "\nThe scripts do not compile, so their previous version ran; `status` has the errors.";
    }
    let changed = j.changed(w, under.as_deref(), if under.is_some() { 60 } else { 24 });
    out += &section("changed", if changed.is_empty() { "nothing that lasts" } else { &changed });
    // Animations report every picture; `log` op=events has that too.
    let ev: Vec<&Event> = w.events.iter().filter(|e| e.seq > j.since && !(e.kind == "signal" && e.detail == "frame_changed")).collect();
    if !ev.is_empty() {
        out += &section("events (+ticks)", &events(w, &ev, j.start, 25));
    }
    let sounds = sounds(s, j.start);
    if !sounds.is_empty() {
        out += &section("sounds", &sounds);
    }
    let log = j.log(&s.game.world);
    if !log.is_empty() {
        out += &section("log", &entries(&s.game.world, &log, 20));
    }
    s.work.log_seen = s.work.log_seen.max(seq(&s.game.world));
    out
}

pub fn section(title: &str, body: &str) -> String {
    format!("\n{title}:\n  {}", body.replace('\n', "\n  "))
}

/// Events on one line each; equal ones are counted.
pub fn events(w: &World, list: &[&Event], start: u64, max: usize) -> String {
    let mut lines: Vec<(String, u64, u64, usize, String)> = vec![];
    // A branch of the tree that comes or goes is one event, not one for each of its nodes.
    let moves = |k: &str| matches!(k, "spawn" | "free");
    let tops: std::collections::HashSet<(&str, u64, &str)> = list.iter().filter(|e| moves(e.kind)).map(|e| (e.kind, e.tick, e.node.as_str())).collect();
    let inside = |e: &Event| moves(e.kind) && e.node.rsplit_once('/').is_some_and(|(p, _)| tops.contains(&(e.kind, e.tick, p)));
    for e in list {
        if inside(e) {
            continue;
        }
        let node = show::short(w, &e.node);
        let args: Vec<String> = e.args.iter().map(|a| match a.get("node").and_then(|n| n.as_str()) {
            Some(n) => show::short(w, n),
            None => show::value(w, &Value::from_json(a)),
        }).collect();
        let stem = |n: &str| format!("{}*", n.trim_end_matches(|c: char| c.is_ascii_digit()));
        // Texts tell what happened, numbers and names with numbers differ each time.
        let kin_args: Vec<String> = e.args.iter().zip(&args).map(|(a, s)| if a.get("node").is_some() { stem(s) } else if a.is_string() { s.clone() } else { "..".into() }).collect();
        let list = |args: &[String]| if args.is_empty() { String::new() } else { format!("({})", args.join(", ")) };
        let text = |node: &str, args: &str| match e.kind {
            "signal" => format!("{node}.{}{args}", e.detail),
            k => format!("{k} {node}{}", if e.detail.is_empty() { String::new() } else { format!(" ({})", e.detail) }),
        };
        // Shot, Shot2 and Shot3 are one kind of thing.
        let kin = text(&stem(&node), &list(&kin_args));
        let text = text(&node, &list(&args));
        match lines.iter_mut().find(|l| l.0 == text || l.4 == kin) {
            Some(l) => {
                if l.0 != text {
                    l.0 = kin;
                }
                (l.2, l.3) = (e.tick, l.3 + 1);
            }
            None => lines.push((text, e.tick, e.tick, 1, kin)),
        }
    }
    let at = |t: u64| if start == 0 { t.to_string() } else { format!("+{}", t.saturating_sub(start)) };
    let lines = lines.into_iter().map(|(t, a, b, n, _)| if n == 1 { format!("{} {t}", at(a)) } else { format!("{}..{} {t} x{n}", at(a), at(b)) }).collect();
    show::lines(lines, max, "`log` op=events lists them")
}

pub fn entries(w: &World, list: &[LogEntry], max: usize) -> String {
    let line = |l: &LogEntry| {
        let level = match l.level { Level::Error => "ERROR", Level::Warning => "WARNING", Level::Info => "info", Level::Debug => "debug" };
        let node = if l.node.is_empty() { String::new() } else { format!(" {}:", show::short(w, &l.node)) };
        let n = if l.count > 1 { format!(" (x{})", l.count) } else { String::new() };
        format!("{} {level} [{}]{node} {}{n}", l.tick, l.source, l.message.trim_end())
    };
    // The newest matter most when there are too many.
    let skip = list.len().saturating_sub(max);
    let mut s = if skip > 0 { format!("... {skip} earlier; `log` has them\n") } else { String::new() };
    s += &list[skip..].iter().map(line).collect::<Vec<_>>().join("\n");
    s
}

pub fn sounds(s: &mut Session, start: u64) -> String {
    let n = s.game.world.tick.saturating_sub(start);
    if n == 0 {
        return String::new();
    }
    let j = s.game.audio(|_, a| a.describe_recent(n));
    let t = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    let mut lines: Vec<(String, u64, usize)> = vec![];
    for e in j["events"].as_array().into_iter().flatten() {
        let mut text = format!("{} {} on {}", t(&e["event"]), show::cut(&t(&e["sound"]), 48), t(&e["bus"]));
        if e["note"].is_string() {
            text += &format!(" ({})", t(&e["note"]));
        }
        if e["event"] == "finish" {
            continue;
        }
        let tick = e["tick"].as_u64().unwrap_or(0);
        match lines.iter_mut().find(|l| l.0 == text) {
            Some(l) => l.2 += 1,
            None => lines.push((text, tick, 1)),
        }
    }
    show::lines(lines.into_iter().map(|(t, at, n)| format!("+{} {t}{}", at.saturating_sub(start), if n > 1 { format!(" x{n}") } else { String::new() })).collect(), 12, "`log` op=sound has them")
}

fn trace(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let list = a.list("exprs");
    if list.is_empty() {
        return Err("trace needs at least one expression in `exprs`".into());
    }
    let mut t = Trace::parse(&list)?;
    let every = a.count("every", 0) as u64;
    if let Some(from) = a.int("from") {
        let now = s.game.world.tick;
        let (first, end) = s.game.range();
        let from = if from < 0 { now.saturating_add_signed(from) } else { from as u64 }.max(first);
        let to = ticks(s, a, "ticks")?.map_or(now, |n| from + n).min(end);
        s.visit(from, |s| {
            while s.game.world.tick < to {
                t.sample(&mut Cx { strict: false, ..Cx::new(&mut s.game) })?;
                let next = s.game.world.tick + 1;
                s.game.seek(next)?;
            }
            t.sample(&mut Cx { strict: false, ..Cx::new(&mut s.game) })
        })?;
        return Ok(format!("recorded ticks {from} to {to}; the game stays at {now}\n{}", table(&s.game.world, &t, every)).into());
    }
    let until = exprs(a, "until")?;
    let n = ticks(s, a, "ticks")?;
    let input = a.text("input").to_string();
    let j = s.play(|g| {
        let since = seq(&g.world);
        t.sample(&mut Cx { strict: false, since, ..Cx::new(g) })?;
        Job::new(g, &input, n.or((input.is_empty() && until.is_empty()).then_some(60)), &until, &[], t)
    })?;
    let Some(j) = j else { return Ok(Reply::pending()) };
    let mut out = span(&s.game.world, j.start);
    match j.end.as_ref().unwrap() {
        Err(e) => out += &format!("\nSTOPPED: {e}"),
        Ok(true) => out += "; condition met",
        Ok(false) if !until.is_empty() => out += &format!("\nNOT met: {}", until[0].text),
        _ => {}
    }
    out += &format!("\n{}", table(&s.game.world, &j.trace, every));
    let log = j.log(&s.game.world);
    if !log.is_empty() {
        out += &section("log", &entries(&s.game.world, &log, 10));
    }
    Ok(out.into())
}

/// Values over time, and for each expression its extremes and first change.
pub fn table(w: &World, t: &Trace, every: u64) -> String {
    let n = t.rows.len() as u64;
    let every = if every == 0 { n.div_ceil(30).max(1) } else { every };
    let mut head = vec!["tick".to_string()];
    head.extend(t.exprs.iter().map(|e| e.text.clone()));
    let mut rows = vec![head];
    let shown: Vec<&(u64, Vec<Value>)> = t.rows.iter().enumerate().filter(|(i, _)| *i as u64 % every == 0 || *i as u64 + 1 == n).map(|r| r.1).collect();
    let mut same = 0;
    for (i, (tick, vals)) in shown.iter().enumerate() {
        // Long stretches in which nothing happens become one line.
        let quiet = i > 0 && i + 1 < shown.len() && shown[i - 1].1 == *vals && shown[i + 1].1 == *vals;
        same = if quiet { same + 1 } else { 0 };
        if quiet {
            if same == 1 {
                rows.push(vec!["...".into(), "same".into()]);
            }
            continue;
        }
        let mut r = vec![tick.to_string()];
        r.extend(vals.iter().map(|v| show::value(w, v)));
        rows.push(r);
    }
    let mut out = show::table(&rows);
    for (i, e) in t.exprs.iter().enumerate() {
        let col = || t.rows.iter().map(|(t, r)| (*t, &r[i]));
        let numbers: Vec<(u64, f64)> = col().filter(|(_, v)| matches!(v, Value::Int(_) | Value::Float(_))).map(|(t, v)| (t, v.as_f64())).collect();
        let first = col().next().map(|c| c.1.clone()).unwrap_or_default();
        let change = col().find(|(_, v)| **v != first);
        let mut line = format!("\n{}: ", e.text);
        if let (Some(lo), Some(hi)) = (numbers.iter().min_by(|a, b| a.1.total_cmp(&b.1)), numbers.iter().max_by(|a, b| a.1.total_cmp(&b.1))) {
            if change.is_some() {
                line += &format!("min {} at {}, max {} at {}, ", show::num(lo.1), lo.0, show::num(hi.1), hi.0);
            }
        }
        if let (Some(_), Value::Vec2(_) | Value::Vec3(_)) = (&change, &first) {
            for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                let v: Vec<f64> = col().filter_map(|(_, v)| match v { Value::Vec2(v) => v.to_array().get(k).copied(), Value::Vec3(v) => Some(v[k]), _ => None }).map(f64::from).collect();
                if let (Some(lo), Some(hi)) = (v.iter().copied().reduce(f64::min), v.iter().copied().reduce(f64::max)) {
                    line += &format!("{axis} {}..{}, ", show::num(lo), show::num(hi));
                }
            }
        }
        line += &change.map_or(format!("constant {}", show::value(w, &first)), |(t, v)| format!("first change at {t}: {} -> {}", show::value(w, &first), show::value(w, v)));
        out += &line;
    }
    out
}

pub static COMMANDS: &[Command] = &[
    Command {
        name: "step",
        tool: "step",
        params: &[
            p("input", "string", "What to press, in the play language: `right 60; right+jump 4; wait 20; click #play`. `api topic=input` explains all of it."),
            p("ticks", "string", "How long: ticks (`60`) or seconds (`1.5s`). Default: as long as the input, or 1 tick."),
            p("until", "string", "Stop as soon as this expression is true, after at most `max` ticks."),
            p("max", "string", "Longest time to wait for `until`; default 600 ticks."),
            p("show", "strings", "Expressions to report at the end."),
            p("node", "string", "Report changes of this node and its children only, but all of them."),
            p("shot", "bool", "Add a screenshot of the end."),
        ],
        doc: "Advance the game, optionally playing input, and report what changed, events, sounds and new log entries. In lists and maps `[*]` is any place, `[+]` a new item, `[-]` one that is gone, `(x5)` five such changes. Stepping after a rewind replaces the old future.",
        example: r#"{"input": "right 60; right+jump 4; right 30", "until": "Player.is_on_floor() && Player.position.x > 300"}"#,
        run: step,
    },
    Command {
        name: "trace",
        tool: "trace",
        params: &[
            p("exprs", "strings!", "Expressions, one column each."),
            p("input", "string", "Input to play meanwhile, as in `step`."),
            p("ticks", "string", "How long; default as long as the input, or 60."),
            p("until", "string", "Stop when this is true."),
            p("every", "int", "Show every n-th tick; default about 30 rows. Extremes always count all ticks."),
            p("from", "int", "Look at recorded ticks from this one instead of playing; negative counts back from now. The game stays where it is."),
        ],
        doc: "Values over time as a table with minimum, maximum and first change.",
        example: r#"{"exprs": ["Player.position.y", "Player.velocity.y", "Player.is_on_floor()"], "input": "jump 10; wait 40"}"#,
        run: trace,
    },
];
