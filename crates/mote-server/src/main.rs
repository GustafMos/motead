//! `mote-server <project folder or game.pack>`: a game without window, picture and sound.
//!
//! It contains no renderer, interface or sound code at all, so it starts at once and needs little
//! memory. Networking is not here yet; this is the program it will live in.

use mote_core::world::Level;
use mote_runtime::{FileStore, Game, Options, Replay, Storage};
use mote_script::{CSharpHost, NativeLibrary};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

const HELP: &str = "mote-server <project folder | game.pack> [options]
  --scene FILE     start here instead of the main scene
  --ticks N        end after N ticks
  --fast           do not wait for the clock
  --saves FOLDER   keep saved games there (default: `saves` beside the game)
  --replay FILE    play a recording and check that it gives the same states
  --report         tell speed and memory at the end, as JSON";

struct Args {
    what: PathBuf,
    scene: Option<String>,
    ticks: Option<u64>,
    fast: bool,
    saves: Option<PathBuf>,
    replay: Option<PathBuf>,
    report: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args { what: PathBuf::new(), scene: None, ticks: None, fast: false, saves: None, replay: None, report: false };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        let mut next = || it.next().ok_or(format!("{x} needs a value"));
        match x.as_str() {
            "--scene" => a.scene = Some(next()?),
            "--ticks" => a.ticks = Some(next()?.parse().map_err(|_| "--ticks needs a number")?),
            "--saves" => a.saves = Some(next()?.into()),
            "--replay" => a.replay = Some(next()?.into()),
            "--fast" => a.fast = true,
            "--report" => a.report = true,
            "-h" | "--help" => return Err(String::new()),
            x if x.starts_with('-') || !a.what.as_os_str().is_empty() => return Err(format!("unknown argument {x}")),
            x => a.what = x.into(),
        }
    }
    if a.what.as_os_str().is_empty() { Err(String::new()) } else { Ok(a) }
}

fn main() -> ExitCode {
    let done = args().map_err(|e| format!("{e}\n{HELP}").trim_start().to_string()).and_then(|a| run(&a));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn open(a: &Args) -> Result<Game, String> {
    let beside = if a.what.is_dir() { a.what.join(".mote") } else { a.what.parent().unwrap_or(Path::new(".")).into() };
    let store: Rc<FileStore> = Rc::new(FileStore::new(a.saves.clone().unwrap_or(beside.join("saves"))));
    let o = Options { scene: a.scene.clone(), rewind_memory: 0, store: Storage(store), ..Default::default() };
    if a.what.is_dir() {
        return Game::open(&a.what, o);
    }
    let data = std::fs::read(&a.what).map_err(|e| format!("{}: {e}", a.what.display()))?;
    let scripts = a.what.with_file_name(if cfg!(windows) { "scripts.dll" } else if cfg!(target_os = "macos") { "scripts.dylib" } else { "scripts.so" });
    let host = if scripts.is_file() { Some(Rc::new(CSharpHost::new(NativeLibrary::load(&scripts)?)?)) } else { None };
    Game::from_pack(data.into(), host, o)
}

fn run(a: &Args) -> Result<(), String> {
    let start = Instant::now();
    let mut g = open(a)?;
    let mut shown = 0;
    let mut tell = |g: &Game| {
        for l in g.world.log.iter().filter(|l| l.seq > shown) {
            let level = match l.level {
                Level::Error => "error",
                Level::Warning => "warning",
                _ => "info",
            };
            eprintln!("{} {level} [{}] {} {}", l.tick, l.source, l.node, l.message);
        }
        shown = g.world.log.back().map_or(shown, |l| l.seq);
    };
    tell(&g);
    let started = start.elapsed();
    if let Some(f) = &a.replay {
        let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let r: Replay = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", f.display()))?;
        return replay(&mut g, &r);
    }
    let first = g.world.tick;
    let step = Duration::from_secs_f64(1.0 / g.world.settings.tick_rate as f64);
    let (mut due, mut late) = (Instant::now(), 0u64);
    let mut busy = Duration::ZERO;
    while !g.world.quit_requested && a.ticks.is_none_or(|n| g.world.tick < first + n) {
        let t = Instant::now();
        g.step(vec![]);
        busy += t.elapsed();
        tell(&g);
        if a.fast {
            continue;
        }
        due += step;
        match due.checked_duration_since(Instant::now()) {
            Some(wait) => std::thread::sleep(wait),
            None => {
                late += 1;
                // Do not hurry after a long stop.
                if due.elapsed() > step * 10 {
                    due = Instant::now();
                }
            }
        }
    }
    g.close();
    tell(&g);
    if a.report {
        let n = (g.world.tick - first).max(1);
        println!("{}", serde_json::json!({
            "started_ms": started.as_secs_f64() * 1000.0,
            "ticks": n,
            "late_ticks": late,
            "tick_us": busy.as_secs_f64() * 1e6 / n as f64,
            "memory_mb": memory(),
            "state": format!("{:016x}", g.world.state_hash()),
        }));
    }
    Ok(())
}

/// Fingerprints hold the state of interface and sound too, which a server does not have. So the
/// nodes are compared with those of the recording by the caller, from this output.
fn replay(g: &mut Game, r: &Replay) -> Result<(), String> {
    g.load_replay(r)?;
    g.seek(r.ticks)?;
    println!("{}", serde_json::to_string(&g.world.readable_state()).map_err(|e| e.to_string())?);
    Ok(())
}

/// Most memory the process has had, where the system tells.
fn memory() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: f64 = s.lines().find(|l| l.starts_with("VmHWM"))?.split_whitespace().nth(1)?.parse().ok()?;
    Some((kb / 102.4).round() / 10.0)
}
