//! `tests/*.test`: scripted play with expectations, one instruction per line.

use crate::commands::{p, Args, Command};
use crate::expr::{Cx, Expr};
use crate::run::{Job, Trace};
use crate::{shot, show, Reply, Session};
use mote_core::world::Level;
use mote_core::Value;
use mote_render::{encode_png, Image, View};
use mote_runtime::{Game, Options};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::path::Path;

pub const HELP: &str = "\
Files `tests/*.test`. Each test starts the game afresh. One instruction per line; `//` begins a comment.
  test \"lands on the platform\"        begins a test
  scene levels/one.scene              instead of main_scene
  seed 7                              instead of the seed in mote.toml
  set Player.position = [100, 200]    any property; the value is JSON or `=expression`
  call Player.take_damage(1)          any method
  global tree.reload_scene()          an engine function that needs no node; `call tree.reload_scene()` does the same
  reopen                              close the game and open it again: saved games and user data stay
  show Player.position                print a value, also when the test passes: no need for an expectation that fails
  track h = Player.position.y         from now on follow a value: h.min h.max h.start h.end h.changes
  never Player.health < 0             must stay false during every `play` and `until` that follows
  play right 60; right+jump 4         play input, see `api topic=input`; stops the test when it cannot
  until Player.is_on_floor() max 120  let time pass until it is true; default at most 600 ticks
  expect near(Player.position.x, 300, 5) && h.min > 100
  shot start                          compare with tests/golden/<test>-start.png; `shot start 0.5%` allows that many pixels
  replay replays/bug.replay           plays it and compares every fingerprint
  allow \"no path\"                     log errors with this text are expected; any other error fails the test
Expressions are those of `query`; `event(\"died\")` counts since the last `play` or `until`.";

const SHOT_WIDTH: u32 = 640;
/// Pixels may differ this much in every channel before they count as different.
const SHOT_TOLERANCE: u8 = 24;

#[derive(Clone, Debug)]
enum Do {
    Scene(String),
    Seed(u64),
    Set(String, Json),
    Call(String, Vec<Json>),
    Global(String, Vec<Json>),
    Reopen,
    Show(Expr),
    Track(String, Expr),
    Never(Expr),
    Play(String),
    Until(Expr, u64),
    Expect(Expr),
    Shot(String, f32),
    Replay(String),
    Allow(String),
}

#[derive(Clone, Debug)]
pub struct Test {
    pub file: String,
    pub name: String,
    pub line: usize,
    steps: Vec<(usize, Do)>,
}

/// Tests of a file, or its mistakes with their lines.
pub fn parse(file: &str, text: &str) -> Result<Vec<Test>, Vec<(usize, String)>> {
    let (mut out, mut errors): (Vec<Test>, _) = (vec![], vec![]);
    for (i, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with("//") {
            continue;
        }
        let (word, rest) = l.split_once(char::is_whitespace).map_or((l, ""), |(a, b)| (a, b.trim()));
        if word == "test" {
            let name = rest.trim_matches('"').to_string();
            if name.is_empty() || out.iter().any(|t| t.name == name) {
                errors.push((i + 1, "a test needs a name of its own: test \"jumps\"".into()));
            }
            out.push(Test { file: file.into(), name, line: i + 1, steps: vec![] });
            continue;
        }
        match instruction(word, rest) {
            Err(e) => errors.push((i + 1, e)),
            Ok(d) => match out.last_mut() {
                Some(t) => t.steps.push((i + 1, d)),
                None => errors.push((i + 1, "the file must begin with `test \"name\"`".into())),
            },
        }
    }
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

fn instruction(word: &str, rest: &str) -> Result<Do, String> {
    const WORDS: &[&str] = &["test", "scene", "seed", "set", "call", "global", "reopen", "show", "track", "never", "play", "until", "expect", "shot", "replay", "allow"];
    if rest.is_empty() && WORDS.contains(&word) && word != "reopen" {
        return Err(format!("`{word}` needs something after it"));
    }
    let value = |t: &str| if t.starts_with('=') { Json::from(t) } else { serde_json::from_str(t).unwrap_or_else(|_| Json::from(t)) };
    Ok(match word {
        "scene" => Do::Scene(rest.into()),
        "seed" => Do::Seed(rest.parse().map_err(|_| "a seed is a whole number")?),
        "set" => {
            let (k, v) = rest.split_once('=').ok_or("write it as `set Player.speed = 300`")?;
            Do::Set(k.trim().into(), value(v.trim()))
        }
        "call" | "global" => {
            let usage = if word == "call" { "write it as `call Player.take_damage(1)`" } else { "write it as `global tree.reload_scene()`" };
            let (what, args) = rest.split_once('(').ok_or(usage)?;
            let args = args.strip_suffix(')').ok_or(usage)?;
            let what = what.trim();
            if what.ends_with("get_tree") {
                return Err("there is no `get_tree()` in a test: write `global tree.reload_scene()` or `global tree.change_scene(\"level.scene\")`".into());
            }
            if !what.contains('.') {
                return Err(usage.into());
            }
            let args = serde_json::from_str(&format!("[{args}]")).map_err(|e| format!("arguments are JSON values, texts in double quotes, a node as {{\"node\": \"Player\"}}: {e}"))?;
            // `tree.reload_scene()` has no node, however it is written.
            let engine = ["tree.", "save.", "user_data.", "random.", "input."].iter().any(|n| what.starts_with(n));
            if word == "global" || engine { Do::Global(what.into(), args) } else { Do::Call(what.into(), args) }
        }
        "reopen" if rest.is_empty() => Do::Reopen,
        "reopen" => return Err("`reopen` takes nothing after it".into()),
        "show" => Do::Show(Expr::parse(rest)?),
        "track" => {
            let (k, e) = rest.split_once('=').ok_or("write it as `track h = Player.position.y`")?;
            Do::Track(k.trim().into(), Expr::parse(e)?)
        }
        "never" => Do::Never(Expr::parse(rest)?),
        "play" => Do::Play(rest.into()),
        "until" => {
            let (e, max) = match rest.rsplit_once(" max ") {
                Some((e, n)) => (e, n.trim().parse().map_err(|_| "`max` needs a number of ticks")?),
                None => (rest, 600),
            };
            Do::Until(Expr::parse(e)?, max)
        }
        "expect" => Do::Expect(Expr::parse(rest)?),
        "shot" => {
            let (name, tol) = rest.split_once(' ').unwrap_or((rest, "0.2%"));
            let tol: f32 = tol.trim().strip_suffix('%').and_then(|t| t.parse().ok()).ok_or("write the tolerance as `0.5%`")?;
            if !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
                return Err("a shot needs a plain name: letters, digits, - and _".into());
            }
            Do::Shot(name.into(), tol / 100.0)
        }
        "replay" => Do::Replay(rest.into()),
        "allow" => Do::Allow(rest.trim_matches('"').into()),
        _ => {
            let hint = mote_core::registry::suggest(word, WORDS.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            return Err(format!("unknown instruction `{word}`.{hint} There are {}", WORDS.join(", ")));
        }
    })
}

/// A value that is followed during a test.
struct Track {
    expr: Expr,
    values: Vec<f64>,
}

/// File name of a test, for pictures.
fn slug(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect::<String>().trim_matches('-').into()
}

struct Runner<'a> {
    s: &'a mut Session,
    root: &'a Path,
    update: bool,
    allow: Vec<String>,
    tracks: BTreeMap<String, Track>,
    never: Vec<Expr>,
    since: u64,
    /// Things worth telling although the test passes.
    notes: Vec<String>,
}

impl Runner<'_> {
    fn vars(&self) -> BTreeMap<String, Value> {
        self.tracks.iter().map(|(k, t)| {
            let v = &t.values;
            let changes = v.windows(2).filter(|w| w[0] != w[1]).count();
            let (lo, hi) = (v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(f64::NEG_INFINITY, f64::max));
            let m: BTreeMap<String, Value> = [("min", lo), ("max", hi), ("start", v[0]), ("end", v[v.len() - 1]), ("changes", changes as f64)].into_iter().map(|(k, v)| (k.to_string(), v.into())).collect();
            (k.clone(), m.into())
        }).collect()
    }

    fn cx(&mut self, strict: bool) -> Cx<'_> {
        let vars = self.vars();
        Cx { strict, since: self.since, vars, ..Cx::new(&mut self.s.game) }
    }

    fn play(&mut self, input: &str, ticks: Option<u64>, until: &[Expr]) -> Result<(), String> {
        let trace = Trace { exprs: self.tracks.values().map(|t| t.expr.clone()).collect(), ..Default::default() };
        let never = self.never.clone();
        let job = self.s.play(|g| Job::new(g, input, ticks, until, &never, trace))?.expect("no window here");
        self.since = job.since;
        for (i, t) in self.tracks.values_mut().enumerate() {
            t.values.extend(job.trace.rows.iter().map(|r| r.1[i].as_f64()));
        }
        match job.end.as_ref().unwrap() {
            Err(e) => Err(e.clone()),
            Ok(false) if !until.is_empty() => {
                let e = &until[0];
                let why = e.explain(&mut self.cx(false));
                Err(format!("still not true after {} ticks: {}; {why}", self.s.game.world.tick.saturating_sub(job.start), e.text))
            }
            Ok(_) => Ok(()),
        }
    }

    fn errors(&self) -> Result<(), String> {
        let w = &self.s.game.world;
        let bad: Vec<_> = w.log.iter().filter(|l| l.level == Level::Error && !self.allow.iter().any(|a| l.message.contains(a))).cloned().collect();
        if bad.is_empty() { Ok(()) } else { Err(format!("errors in the log:\n{}", crate::run::entries(w, &bad, 6))) }
    }

    fn step(&mut self, t: &Test, d: &Do) -> Result<(), String> {
        match d {
            Do::Scene(_) | Do::Seed(_) => return Err("`scene` and `seed` must come first in a test".into()),
            Do::Allow(a) => self.allow.push(a.clone()),
            Do::Never(e) => self.never.push(e.clone()),
            Do::Set(k, v) => drop(self.s.handle("set", json!({"changes": {k: v}}))?),
            Do::Call(what, args) => {
                let (node, method) = what.rsplit_once('.').unwrap();
                self.s.handle("call", json!({"node": node, "method": method, "args": args}))?;
            }
            Do::Global(func, args) => drop(self.s.handle("global", json!({"func": func, "args": args}))?),
            Do::Reopen => {
                self.s.restart(None, None)?;
                self.since = 0;
            }
            Do::Show(e) => {
                let mut cx = self.cx(true);
                let v = e.eval(&mut cx)?;
                let v = show::value(&cx.game.world, &v);
                self.notes.push(format!("{}: {} = {v}", t.name, e.text));
            }
            Do::Track(k, e) => {
                let v = e.eval(&mut self.cx(true))?.as_f64();
                self.tracks.insert(k.clone(), Track { expr: e.clone(), values: vec![v] });
            }
            Do::Play(i) => self.play(i, None, &[])?,
            Do::Until(e, max) => self.play("", Some(*max), std::slice::from_ref(e))?,
            Do::Expect(e) => {
                let mut cx = self.cx(true);
                // A node that is gone is a failed expectation, not a broken test.
                cx.strict = false;
                if !e.holds(&mut cx)? {
                    let mut why = e.explain(&mut cx);
                    if let Some(m) = cx.missing.take() {
                        why += &format!(". {}", mote_runtime::resolve(&cx.game.world, &m).err().unwrap_or_default());
                    }
                    return Err(format!("expected {}\n  but {why}", e.text));
                }
            }
            Do::Shot(name, tolerance) => self.shot(&format!("{}-{name}", slug(&t.name)), *tolerance)?,
            Do::Replay(f) => {
                let r = crate::time::read_replay(&self.root.join(f))?;
                match self.s.game.verify_replay(&r)? {
                    Ok(()) => {}
                    Err(e) => return Err(format!("{f} plays differently: the same until tick {}, not at {}", e.same_until, e.different_at)),
                }
            }
        }
        Ok(())
    }

    fn shot(&mut self, name: &str, tolerance: f32) -> Result<(), String> {
        let new = self.s.picture(SHOT_WIDTH, &View::default())?;
        let file = format!("tests/golden/{name}.png");
        let path = self.root.join(&file);
        let old = match std::fs::read(&path) {
            Ok(b) if !self.update => Image::decode(&b)?,
            r => {
                if !self.update {
                    return Err(format!("{file} does not exist yet; look at the picture, then run the tests with update=true"));
                }
                let png = encode_png(&new)?;
                if r.is_ok_and(|old| Image::decode(&old).is_ok_and(|old| shot::compare(&old, &new, SHOT_TOLERANCE).share == 0.0)) {
                    return Ok(());
                }
                std::fs::create_dir_all(path.parent().unwrap()).and_then(|()| std::fs::write(&path, png)).map_err(|e| format!("{file}: {e}"))?;
                self.notes.push(format!("wrote {file}"));
                return Ok(());
            }
        };
        let d = shot::compare(&old, &new, SHOT_TOLERANCE);
        if d.share > tolerance {
            let diff = write(self.root, &format!("{name}-diff"), &d.image)?;
            return Err(format!("the picture differs from {file} in {}% of the pixels, at x {} y {} width {} height {} (allowed {}%); differences: {diff}", show::num(d.share as f64 * 100.0), d.rect[0], d.rect[1], d.rect[2], d.rect[3], show::num(tolerance as f64 * 100.0)));
        }
        Ok(())
    }
}

/// Save a picture for the reader of a failure. Returns its path in the project.
fn write(root: &Path, name: &str, i: &Image) -> Result<String, String> {
    let file = format!(".mote/tests/{name}.png");
    let path = root.join(&file);
    let png = encode_png(i)?;
    std::fs::create_dir_all(path.parent().unwrap()).and_then(|()| std::fs::write(&path, png)).map_err(|e| format!("{file}: {e}"))?;
    Ok(file)
}

/// Run one test. `Err` says what failed.
fn one(s: &mut Session, root: &Path, t: &Test, update: bool) -> Result<Vec<String>, String> {
    let main = |e: String| format!("{}:{}: {e}", t.file, t.line);
    let (mut scene, mut seed) = (None, None);
    let mut steps = &t.steps[..];
    while let Some(((_, d), rest)) = steps.split_first() {
        match d {
            Do::Scene(f) => scene = Some(f.clone()),
            Do::Seed(n) => seed = Some(*n),
            _ => break,
        }
        steps = rest;
    }
    s.game.options.scene = None;
    s.game.options.seed = None;
    // Nor saved games and options of another test.
    s.game.options.store = Default::default();
    s.restart(scene, seed).map_err(main)?;
    let mut r = Runner { s, root, update, allow: vec![], tracks: BTreeMap::new(), never: vec![], since: 0, notes: vec![] };
    // `allow` may stand anywhere, also below what raises the error.
    r.allow.extend(steps.iter().filter_map(|(_, d)| if let Do::Allow(a) = d { Some(a.clone()) } else { None }));
    let mut fail = r.errors().map_err(main);
    for (line, d) in steps {
        if fail.is_err() {
            break;
        }
        fail = r.step(t, d).and_then(|()| r.errors()).map_err(|e| format!("{}:{line}: {e}", t.file));
    }
    if let Err(e) = &mut fail {
        for n in &r.notes {
            *e += &format!("\n  {n}");
        }
    }
    match fail {
        Ok(()) => Ok(r.notes),
        Err(mut e) => {
            e += &format!("\n  at tick {}", r.s.game.world.tick);
            // The run itself, so that nobody has to play it again by hand to get there.
            if let Ok(replay) = r.s.game.export_replay() {
                let file = format!(".mote/tests/{}.replay", slug(&t.name));
                let path = root.join(&file);
                if std::fs::create_dir_all(path.parent().unwrap()).and_then(|()| std::fs::write(&path, serde_json::to_string(&replay).unwrap())).is_ok() {
                    e += &format!("; go there: `mote do replay load {file}`, then rewind, inspect or eval");
                }
            }
            if let Ok(i) = r.s.picture(SHOT_WIDTH, &View::default()) {
                e += &format!("; picture: {}", write(root, &slug(&t.name), &i).unwrap_or_else(|e| e));
            }
            Err(e)
        }
    }
}

/// Tests that are still to run, and what came out so far.
pub(crate) struct Suite {
    s: Box<Session>,
    todo: Vec<Test>,
    total: usize,
    failed: Vec<String>,
    notes: Vec<String>,
    update: bool,
}

fn test(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let root = s.game.root().ok_or("a packed game has no tests")?;
    if s.waited == 0.0 {
        if s.work.suite.is_some() {
            return Err("the tests are already running".into());
        }
        let filter = a.text("filter").to_lowercase();
        let (mut todo, mut broken) = (vec![], vec![]);
        for f in s.game.world.assets.list().into_iter().filter(|f| f.ends_with(".test")) {
            match parse(&f, &std::fs::read_to_string(root.join(&f)).map_err(|e| format!("{f}: {e}"))?) {
                Ok(l) => todo.extend(l.into_iter().filter(|t| format!("{} {}", t.file, t.name).to_lowercase().contains(&filter))),
                Err(e) => broken.extend(e.into_iter().map(|(l, m)| format!("{f}:{l}: {m}"))),
            }
        }
        if !broken.is_empty() {
            return Err(broken.join("\n"));
        }
        if todo.is_empty() {
            return Err(if filter.is_empty() { format!("no test in tests/*.test. {HELP}") } else { format!("no test has `{filter}` in its name or file; `project` op=map lists them") });
        }
        if s.game.script_state().state == "failed" {
            // `mote test` may be the first command somebody runs, and .NET the first thing that is missing.
            let why: Vec<&str> = s.game.world.log.iter().filter(|l| l.source == "build" && l.level >= Level::Error).map(|l| l.message.as_str()).take(5).collect();
            return Err(format!("the scripts do not compile, so no test can run:\n{}\n`status` shows all errors", why.join("\n")));
        }
        // The tests get a game of their own, so the one at hand stays where it is.
        let game = match s.work.tester.take() {
            Some(t) => t,
            None => Box::new(Session::new(Game::open(&root, Options { rewind_memory: 32 << 20, ..Default::default() })?)),
        };
        todo.reverse();
        s.work.suite = Some(Suite { s: game, total: todo.len(), todo, failed: vec![], notes: vec![], update: a.on("update") });
    }
    let mut su = s.work.suite.take().ok_or("the tests were stopped by a restart")?;
    while let Some(t) = su.todo.pop() {
        match one(&mut su.s, &root, &t, su.update) {
            Ok(n) => su.notes.extend(n),
            Err(e) => su.failed.push(format!("FAILED {}\n  {}", t.name, e.replace('\n', "\n  "))),
        }
        if s.live && !su.todo.is_empty() {
            // One test per frame, so that the window stays alive.
            s.work.suite = Some(su);
            return Ok(Reply::pending());
        }
    }
    s.work.tester = Some(su.s);
    let ok = su.total - su.failed.len();
    let mut out = format!("{ok} of {} passed", show::plural(su.total, "test"));
    for l in su.failed.iter().chain(&su.notes) {
        out += &format!("\n{l}");
    }
    if su.failed.is_empty() { Ok(out.into()) } else { Err(out) }
}

pub static COMMANDS: &[Command] = &[Command {
    name: "test",
    tool: "project",
    params: &[p("filter", "string", "Only tests whose file or name contains this."), p("update", "bool", "Write golden pictures instead of comparing.")],
    doc: "Run `tests/*.test` in a game of their own. `api topic=tests` explains the format.",
    example: r#"{"filter": "jump"}"#,
    run: test,
}];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_are_reported_with_their_lines() {
        let e = parse("a.test", "play right 3\ntest \"x\"\nexpct a == 1\nexpect a ==\nshot a b\nuntil a max b").unwrap_err();
        let lines: Vec<usize> = e.iter().map(|e| e.0).collect();
        assert_eq!(lines, [1, 3, 4, 5, 6]);
        assert!(e[1].1.contains("Did you mean `expect`"), "{}", e[1].1);
    }
}
