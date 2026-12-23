//! Moving through the recording and comparing moments.

use crate::commands::{p, Args, Command};
use crate::expr::Cx;
use crate::run::{exprs, section, Job, Trace};
use crate::session::Mark;
use crate::state::State;
use crate::{play, show, Reply, Session};
#[cfg(not(target_arch = "wasm32"))]
use mote_runtime::{Game, Options, Replay};
use mote_runtime::{MemoryStore, Storage};
use serde_json::Value as Json;

impl Session {
    /// Look at another moment and come back. What is logged meanwhile is dropped.
    pub(crate) fn visit<R>(&mut self, tick: u64, f: impl FnOnce(&mut Session) -> Result<R, String>) -> Result<R, String> {
        let here = self.game.course();
        self.elsewhere(|s| {
            let r = s.game.seek(tick).and_then(|()| f(s));
            s.game.resume(&here)?;
            r
        })
    }

    /// Run something without it leaving events or log entries.
    pub(crate) fn elsewhere<R>(&mut self, f: impl FnOnce(&mut Session) -> Result<R, String>) -> Result<R, String> {
        let w = &mut self.game.world;
        let (log, events) = (w.log.clone(), std::mem::take(&mut w.events));
        let record = std::mem::replace(&mut w.record_events, false);
        // Nor files in the player's folder.
        let store = self.game.options.store.clone();
        self.game.options.store = Storage(std::rc::Rc::new(MemoryStore::over(store.0.clone())));
        let r = f(self);
        self.game.options.store = store;
        let w = &mut self.game.world;
        (w.log, w.events, w.record_events) = (log, events, record);
        r
    }

    /// Go back or forth for good. Events and messages of the ticks after it are forgotten,
    /// because they have not happened yet.
    fn go(&mut self, tick: u64) -> Result<(), String> {
        self.work.job = None;
        self.elsewhere(|s| s.game.seek(tick))?;
        let w = &mut self.game.world;
        w.events.retain(|e| e.tick <= tick);
        w.log.retain(|l| l.tick <= tick || l.source == "build");
        Ok(())
    }

    /// Tick from a number, a negative number of ticks back, or a mark.
    pub(crate) fn when(&self, t: &str) -> Result<u64, String> {
        let now = self.game.world.tick;
        match t {
            "now" => return Ok(now),
            "start" => return Ok(self.game.range().0),
            "end" => return Ok(self.game.range().1),
            _ => {}
        }
        if let Some(m) = self.work.marks.get(t) {
            return Ok(m.tick);
        }
        if let Some(back) = t.strip_prefix('-') {
            return Ok(now.saturating_sub(play::duration(&self.game.world, back)?).max(self.game.range().0));
        }
        t.parse().map_err(|_| {
            let marks: Vec<&str> = self.work.marks.keys().map(String::as_str).collect();
            format!("`{t}` is no tick, `-60`, `-1.5s`, `start`, `end` or mark. Marks: {}", if marks.is_empty() { "none".into() } else { marks.join(", ") })
        })
    }
}

fn rewind(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let to = s.when(a.text("to"))?;
    let (now, end) = (s.game.world.tick, s.game.range().1);
    s.go(to)?;
    let held = if s.live && !s.held {
        s.held = true;
        " The window is held there; op=run lets it go on."
    } else {
        ""
    };
    Ok(format!("tick {now} -> {to}. Recorded up to {}; `step` or an edit from here replaces what came after.{held}", end.max(now)).into())
}

fn mark(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let (name, tick) = (a.text("name").to_string(), s.game.world.tick);
    if name.parse::<f64>().is_ok() || ["now", "start", "end"].contains(&name.as_str()) {
        if name.parse::<f64>().is_err() {
            return Err(format!("`{name}` always names a moment by itself; choose another name"));
        }
        return Err("a mark needs a name that is not a number".into());
    }
    s.work.marks.insert(name.clone(), Mark { tick, state: State::of(&s.game.world) });
    Ok(format!("`{name}` is tick {tick}").into())
}

fn marks(s: &mut Session, _: &Args) -> Result<Reply, String> {
    let (first, end) = s.game.range();
    let mut rows: Vec<(u64, String)> = s.work.marks.iter().map(|(n, m)| (m.tick, format!("{}  {n}", m.tick))).collect();
    rows.push((s.game.world.tick, format!("{}  (now)", s.game.world.tick)));
    rows.sort();
    Ok(format!("recorded: {first} to {end}\n{}", rows.into_iter().map(|r| r.1).collect::<Vec<_>>().join("\n")).into())
}

fn diff(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let to = a.str("to").unwrap_or("now").to_string();
    let from = a.text("from").to_string();
    let under = a.str("node").map(|n| mote_runtime::resolve(&s.game.world, n).map(|n| s.game.world.path_of(n))).transpose()?;
    let mut states = vec![];
    for t in [&from, &to] {
        let tick = s.when(t)?;
        states.push((tick, match s.work.marks.get(t) {
            // Its own state: the course may have changed since.
            Some(m) => m.state.clone(),
            None if tick == s.game.world.tick => State::of(&s.game.world),
            None => s.visit(tick, |s| Ok(State::of(&s.game.world)))?,
        }));
    }
    let d = states[0].1.diff(&states[1].1, None, &s.game.world, under.as_deref(), 60);
    Ok(format!("tick {} ({from}) -> {} ({to})\n{}", states[0].0, states[1].0, if d.is_empty() { "no difference that lasts".into() } else { d }).into())
}

fn branch(s: &mut Session, a: &Args) -> Result<Reply, String> {
    if s.live && !s.held {
        return Err("someone may be playing in the window; hold it first (op=hold)".into());
    }
    let variants = a.map("variants").filter(|v| !v.is_empty()).ok_or("branch needs `variants`")?.clone();
    if variants.len() > 24 {
        return Err("at most 24 variants at once".into());
    }
    let until = exprs(a, "until")?;
    let list = a.list("exprs");
    let ticks = a.str("ticks").map(|t| play::duration(&s.game.world, t)).transpose()?;
    let from = a.str("from").map(|t| s.when(t)).transpose()?.unwrap_or(s.game.world.tick);
    let keep = a.str("keep").map(str::to_string);
    if keep.as_ref().is_some_and(|k| !variants.contains_key(k)) {
        return Err(format!("`keep` must name a variant: {}", variants.keys().cloned().collect::<Vec<_>>().join(", ")));
    }
    let here = s.game.course();
    let mut head = vec!["variant".to_string(), "ticks".into()];
    if !until.is_empty() {
        head.push("met".into());
    }
    for e in &list {
        head.extend([e.to_string(), "min..max".into()]);
    }
    let (mut rows, mut notes, mut kept) = (vec![head], vec![], None);
    let run = |s: &mut Session, v: &Json| -> Result<Job, String> {
        s.game.seek(from)?;
        let (changes, input) = match v {
            Json::String(i) => (None, Some(i.as_str())),
            Json::Object(o) if o.keys().all(|k| k == "changes" || k == "input") => (o.get("changes").cloned(), o.get("input").and_then(Json::as_str)),
            _ => return Err("a variant is an input text or {\"changes\": {...}, \"input\": \"...\"}".into()),
        };
        if let Some(c) = changes {
            s.handle("set", serde_json::json!({"changes": c}))?;
        }
        let mut t = Trace::parse(&list)?;
        t.sample(&mut Cx { strict: false, ..Cx::new(&mut s.game) })?;
        let input = input.unwrap_or(a.text("input"));
        let n = ticks.or((input.is_empty() && until.is_empty()).then_some(60));
        let mut j = Job::new(&mut s.game, input, n, &until, &[], t)?;
        s.work.down = play::pressed(&s.game.world, &s.work.down);
        while j.end.is_none() {
            let ev = j.input(&mut s.game, &mut s.work.down);
            s.game.step(ev);
            j.ticked(&mut s.game);
        }
        Ok(j)
    };
    s.elsewhere(|s| {
        for (name, v) in &variants {
            s.game.resume(&here)?;
            match run(s, v) {
                Err(e) => notes.push(format!("{name}: {e}")),
                Ok(j) => {
                    if let Some(Err(e)) = &j.end {
                        notes.push(format!("{name}: {e}"));
                    }
                    let errors = j.log(&s.game.world);
                    if !errors.is_empty() {
                        notes.push(format!("{name}: log\n  {}", crate::run::entries(&s.game.world, &errors, 5).replace('\n', "\n  ")));
                    }
                    let mut row = vec![name.clone(), s.game.world.tick.saturating_sub(from).to_string()];
                    if !until.is_empty() {
                        row.push(if matches!(j.end, Some(Ok(true))) { "yes" } else { "NO" }.into());
                    }
                    for i in 0..list.len() {
                        let col: Vec<f64> = j.trace.rows.iter().filter(|r| r.1[i].as_str().is_empty()).map(|r| r.1[i].as_f64()).collect();
                        let last = j.trace.rows.last().map(|r| show::value(&s.game.world, &r.1[i])).unwrap_or_default();
                        let (lo, hi) = (col.iter().copied().fold(f64::MAX, f64::min), col.iter().copied().fold(f64::MIN, f64::max));
                        let plain = matches!(j.trace.rows.last().map(|r| &r.1[i]), Some(mote_core::Value::Int(_) | mote_core::Value::Float(_)));
                        row.extend([last, if plain { format!("{}..{}", show::num(lo), show::num(hi)) } else { "-".into() }]);
                    }
                    rows.push(row);
                }
            }
            if keep.as_deref() == Some(name) {
                kept = Some(s.game.course());
            }
        }
        s.game.resume(kept.as_ref().unwrap_or(&here))
    })?;
    let mut out = format!("each from tick {from}; values at the end\n{}", show::table(&rows));
    if !notes.is_empty() {
        out += &section("notes", &notes.join("\n"));
    }
    out += &match &keep {
        Some(k) => format!("\nThe game goes on with `{k}`, at tick {}. Its changes are live, not saved.", s.game.world.tick),
        None => format!("\nThe game is at tick {} as before; `keep` continues with one of them.", s.game.world.tick),
    };
    Ok(out.into())
}

fn saves(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let slot = a.str("slot").unwrap_or("quick").to_string();
    let missing = |s: &Session| {
        let names: Vec<&str> = s.game.world.user.saves.keys().map(String::as_str).collect();
        format!("there is no saved game `{slot}`. There {}", if names.is_empty() { "are none".into() } else { format!("is {}", names.join(", ")) })
    };
    Ok(match a.text("action") {
        "write" => {
            s.game.save_as(&slot, String::new(), Default::default())?;
            format!("saved `{slot}` at tick {}", s.game.world.tick)
        }
        "load" => {
            if !s.game.world.user.saves.contains_key(&slot) {
                return Err(missing(s));
            }
            let from = s.game.world.tick;
            s.work.job = None;
            let report = s.game.load(&slot)?;
            let adapted = if report.is_empty() { String::new() } else { section("adapted to the present project", &show::lines(report, 20, "")) };
            format!("loaded `{slot}`: tick {from} -> {} in {}. The recording starts here.{adapted}", s.game.world.tick, s.game.world.current_scene)
        }
        "delete" => {
            if !s.game.world.user.saves.contains_key(&slot) {
                return Err(missing(s));
            }
            s.game.delete_save(&slot)?;
            format!("deleted `{slot}`")
        }
        "list" => {
            let w = &s.game.world;
            let mut rows = vec![["slot", "title", "scene", "version", "seconds", "data"].map(String::from).to_vec()];
            rows.extend(w.user.saves.iter().map(|(n, i)| vec![n.clone(), i.title.clone(), i.scene.clone(), i.version.clone(), show::num(i.seconds), show::value(w, &i.data.clone().into())]));
            let data: Vec<String> = w.user.data.iter().map(|(k, v)| format!("  {k} = {}", show::value(w, v))).collect();
            let list = if rows.len() == 1 { "no saved games".into() } else { show::table(&rows) };
            format!("{list}{}", section("user data", &if data.is_empty() { "none".into() } else { data.join("\n") }))
        }
        x => return Err(format!("`{x}` is not list, write, load or delete")),
    }
    .into())
}

#[cfg(not(target_arch = "wasm32"))]
fn replay_path(s: &Session, a: &Args) -> Result<(String, std::path::PathBuf), String> {
    let root = s.game.root().ok_or("a packed game has no folder for replays")?;
    let mut f = a.str("file").ok_or("name a `file`, such as `replays/bug.replay`")?.to_string();
    if !f.contains('/') {
        f = format!("replays/{f}");
    }
    // Playtests keep theirs as `playtests/<date>/replay.json`.
    if !f.ends_with(".replay") && !f.ends_with(".json") {
        f += ".replay";
    }
    if !mote_runtime::assets::is_inside(&f) {
        return Err(format!("`{f}` is not a path inside the project"));
    }
    let p = root.join(&f);
    Ok((f, p))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_replay(p: &std::path::Path) -> Result<Replay, String> {
    let t = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    serde_json::from_str(&t).map_err(|e| format!("{}: not a replay: {e}", p.display()))
}

#[cfg(not(target_arch = "wasm32"))]
fn replay(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let action = a.text("action");
    let (name, path) = replay_path(s, a)?;
    Ok(match action {
        "save" => {
            let r = s.game.export_replay()?;
            std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&path, serde_json::to_string(&r).unwrap()).map_err(|e| format!("{name}: {e}"))?;
            format!("saved {name}: ticks 0 to {}, {} with input, {} fingerprints. A test can play it: `replay {name}`", r.ticks, show::plural(r.inputs.len(), "tick"), r.hashes.len())
        }
        "load" => {
            let r = read_replay(&path)?;
            s.forget();
            s.game.load_replay(&r)?;
            s.go(r.ticks)?;
            let mut out = format!("loaded {name}; at its end, tick {}. `time` op=rewind reaches every tick of it.", r.ticks);
            if !r.files.is_empty() {
                out += " It brought its own project files, as they were then; op=restart returns to the project.";
            }
            if s.live {
                s.held = true;
                out += " The window is held.";
            }
            out
        }
        "verify" => {
            let r = read_replay(&path)?;
            let root = s.game.root().ok_or("no project folder")?;
            let mut g = Game::open(root, Options { rewind_memory: 64 << 20, ..Default::default() })?;
            match g.verify_replay(&r)? {
                Ok(()) => format!("{name}: exact. All {} fingerprints over {} ticks are as recorded.", r.hashes.len(), r.ticks),
                Err(e) => format!("{name}: DIFFERENT. The same until tick {}, not at tick {}. The rules of the game changed since it was recorded, or something is not deterministic (clock, unordered collection, Random.Shared).", e.same_until, e.different_at),
            }
        }
        _ => return Err(format!("`action` must be save, load or verify, got `{action}`")),
    }
    .into())
}

impl Session {
    /// Drop what belonged to another run of the game.
    pub(crate) fn forget(&mut self) {
        let w = &mut self.work;
        w.job = None;
        w.marks.clear();
        w.down.clear();
        w.saved.clear();
        w.log_seen = 0;
        w.listening = false;
        w.shots = None;
        if !self.live {
            self.renderer = None;
        }
    }

    /// Start again, with another scene or seed if given.
    pub fn restart(&mut self, scene: Option<String>, seed: Option<u64>) -> Result<(), String> {
        let mut o = self.game.options.clone();
        o.scene = scene.or(o.scene);
        o.seed = seed.or(o.seed);
        self.game.restart_with(o)?;
        self.forget();
        Ok(())
    }
}

fn restart(s: &mut Session, a: &Args) -> Result<Reply, String> {
    if a.str("scene") == Some("main") {
        s.game.options.scene = None;
    }
    s.restart(a.str("scene").filter(|x| *x != "main").map(str::to_string), a.int("seed").map(|x| x as u64))?;
    let w = &s.game.world;
    let log: Vec<_> = w.log.iter().cloned().collect();
    let mut out = format!("restarted {} with seed {}, tick {}", w.current_scene, w.settings.seed, w.tick);
    if !log.is_empty() {
        out += &section("log", &crate::run::entries(w, &log, 15));
    }
    Ok(out.into())
}

fn hold(s: &mut Session, _: &Args) -> Result<Reply, String> {
    if !s.live {
        return Ok("No window is open: the game only moves with `step` and `trace` anyway.".to_string().into());
    }
    s.held = true;
    Ok(format!("held at tick {}. `step` moves it on tick by tick; op=run lets it go on.", s.game.world.tick).into())
}

fn run(s: &mut Session, a: &Args) -> Result<Reply, String> {
    if !s.live {
        return Err("no window is open. `step` with ticks advances the game; `mote play` opens a window".into());
    }
    if let Some(v) = a.num("speed") {
        if !(0.01..=16.0).contains(&v) {
            return Err("speed must be 0.01 to 16".into());
        }
        s.speed = v;
    }
    s.held = false;
    Ok(format!("running from tick {} at {}x", s.game.world.tick, show::num(s.speed)).into())
}

pub static COMMANDS: &[Command] = &[
    Command {
        name: "rewind",
        tool: "time",
        params: &[p("to", "string!", "Tick, `-60` or `-1.5s` back from now, a mark, `start` or `end`.")],
        doc: "Go to a recorded moment, exactly as it was, but with the project's present files. Then `step` tries again.",
        example: r#"{"to": "-2s"}"#,
        run: rewind,
    },
    Command {
        name: "mark",
        tool: "time",
        params: &[p("name", "string!", "Name for this moment.")],
        doc: "Name the present moment for op=rewind, diff and branch.",
        example: r#"{"name": "before_jump"}"#,
        run: mark,
    },
    Command { name: "marks", tool: "time", params: &[], doc: "List marks and the recorded range.", example: "{}", run: marks },
    Command {
        name: "diff",
        tool: "time",
        params: &[p("from", "string!", "Tick or mark, as in op=rewind."), p("to", "string", "The same; default now."), p("node", "string", "This node and its children only.")],
        doc: "What differs between two moments.",
        example: r#"{"from": "before_jump"}"#,
        run: diff,
    },
    Command {
        name: "branch",
        tool: "time",
        params: &[
            p("variants", "map!", "By name: an input text, or {\"changes\": {\"Player.jump_speed\": 450}, \"input\": \"...\"}."),
            p("exprs", "strings", "What to compare; value at the end, minimum and maximum."),
            p("input", "string", "Input for variants without their own."),
            p("ticks", "string", "How long each runs; default as long as the input, or 60."),
            p("until", "string", "End a variant when this is true."),
            p("from", "string", "Moment to start from; default now."),
            p("keep", "string", "Go on with this variant afterwards."),
        ],
        doc: "Try the same moment several ways and compare, for tuning numbers or finding inputs that work. The game returns to the present.",
        example: r#"{"variants": {"400": {"changes": {"Player.jump_speed": 400}}, "500": {"changes": {"Player.jump_speed": 500}}}, "input": "jump 20; wait 40", "exprs": ["Player.position.y"]}"#,
        run: branch,
    },
    Command {
        name: "saves",
        tool: "time",
        params: &[p("action", "string!", "list, write, load or delete."), p("slot", "string", "Name; default `quick`. The engine's own autosave is `auto`.")],
        doc: "Saved games of the project, which hold the whole running game, and the user data beside them. Loading one made before scenes or scripts changed shows what an update does to players' saves.",
        example: r#"{"action": "write", "slot": "before_boss"}"#,
        run: saves,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Command {
        name: "replay",
        tool: "time",
        params: &[p("action", "string!", "save, load or verify."), p("file", "string!", "File name; `replays/` and `.replay` are added.")],
        doc: "Keep the session as a file, play one, or check that the game still behaves exactly as recorded.",
        example: r#"{"action": "save", "file": "boss_bug"}"#,
        run: replay,
    },
    Command {
        name: "restart",
        tool: "time",
        params: &[p("scene", "string", "Start in this scene, also at later restarts; `main` is the one in mote.toml."), p("seed", "int", "Random seed.")],
        doc: "Start again from the files.",
        example: "{}",
        run: restart,
    },
    Command { name: "hold", tool: "time", params: &[], doc: "Pause a running window, so that you can step and edit.", example: "{}", run: hold },
    Command { name: "run", tool: "time", params: &[p("speed", "number", "1 is normal; 0.25 is slow motion.")], doc: "Let a held window go on.", example: r#"{"speed": 1}"#, run },
];
