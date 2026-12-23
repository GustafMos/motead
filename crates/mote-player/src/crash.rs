//! What is written down when a game dies: message, last log lines, and a replay that leads to
//! the same moment. Kept in a static, because releases abort on a panic and the hook is the
//! last code that runs.

use mote_core::input::InputEvent;
use mote_runtime::{Game, Replay};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

const LINES: usize = 200;
/// Input events kept for the replay: several hours of play.
const EVENTS: usize = 2_000_000;
/// A development build survives most panics; one that comes back in every frame is enough once.
const REPORTS: usize = 3;

struct Journal {
    /// Game, version, system and graphics card.
    about: String,
    replay: Replay,
    events: usize,
    reports: usize,
    lines: VecDeque<String>,
    /// Last log entry copied, and which past `replay` was copied from.
    seq: u64,
    source: (usize, u64),
    /// Second value of `Game::began`.
    begun: u64,
    /// Where reports go; the browser has the console and its local storage instead.
    #[cfg(not(target_arch = "wasm32"))]
    dir: std::path::PathBuf,
}

static JOURNAL: Mutex<Option<Journal>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Journal) -> R) -> Option<R> {
    // The hook may run while this very lock is held.
    JOURNAL.try_lock().ok().and_then(|mut j| j.as_mut().map(f))
}

/// Start a report for this game and write it when anything panics.
pub fn watch(game: &Game, adapter: &str, #[cfg(not(target_arch = "wasm32"))] dir: std::path::PathBuf) {
    let s = &game.world.settings;
    let about = format!("{} {} on {} {} with {adapter}", s.name, s.version, std::env::consts::OS, std::env::consts::ARCH);
    let replay = Replay { game: s.name.clone(), version: s.version.clone(), seed: s.seed, scene: s.main_scene.clone(), ticks: 0, inputs: BTreeMap::new(), edits: BTreeMap::new(), hashes: BTreeMap::new(), files: BTreeMap::new(), begin: game.began().0.clone() };
    let j = Journal {
        about,
        replay,
        events: 0,
        reports: 0,
        lines: VecDeque::new(),
        seq: 0,
        source: (0, 0),
        begun: game.began().1,
        #[cfg(not(target_arch = "wasm32"))]
        dir,
    };
    *JOURNAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(j);
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            before(info);
            report(&info.to_string());
        }));
    });
}

/// This is about to happen, so it belongs to the replay even if it is the last thing.
pub fn before_tick(tick: u64, events: &[InputEvent]) {
    with(|j| {
        j.replay.ticks = tick;
        if !events.is_empty() && j.events < EVENTS {
            j.events += events.len();
            j.replay.inputs.insert(tick, events.to_vec());
        }
    });
}

/// Follow the log, and what tools did to the game besides the regular ticks.
pub fn sync(game: &Game) {
    with(|j| {
        for l in game.world.log.iter().rev().take_while(|l| l.seq > j.seq).collect::<Vec<_>>().into_iter().rev() {
            j.lines.push_back(format!("{:>6} {:?} {} {}: {}", l.tick, l.level, l.source, l.node, l.message));
            j.seq = l.seq;
        }
        while j.lines.len() > LINES {
            j.lines.pop_front();
        }
        // A loaded game goes on from its own beginning.
        let (begin, begun) = game.began();
        if begun != j.begun {
            j.begun = begun;
            j.replay.begin = begin.clone();
            j.replay.ticks = game.world.tick;
            j.replay.inputs.clear();
        }
        if game.options.rewind_memory == 0 {
            return;
        }
        let (inputs, edits, forks) = game.recorded();
        // Every restarted game has a text engine of its own.
        let source = (std::rc::Rc::as_ptr(&game.text) as usize, forks);
        if source != j.source {
            j.source = source;
            (j.replay.inputs, j.replay.edits) = (inputs.clone(), edits.clone());
        } else {
            let from = |last: Option<u64>| last.unwrap_or(0)..;
            let seen = from(j.replay.inputs.keys().next_back().copied());
            j.replay.inputs.extend(inputs.range(seen).map(|(k, v)| (*k, v.clone())));
            let seen = from(j.replay.edits.keys().next_back().copied());
            j.replay.edits.extend(edits.range(seen).map(|(k, v)| (*k, v.clone())));
        }
        j.replay.ticks = game.world.tick;
    });
}

fn report(message: &str) {
    let Some((text, replay)) = with(|j| {
        j.reports += 1;
        if j.reports > REPORTS {
            return None;
        }
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let lines: Vec<&str> = j.lines.iter().map(String::as_str).collect();
        let text = format!("{}\ntick {}\n\n{message}\n\nLast log lines:\n{}\n\n{trace}\n", j.about, j.replay.ticks, lines.join("\n"));
        Some((text, serde_json::to_string(&j.replay).unwrap_or_default()))
    })
    .flatten() else {
        return;
    };
    write(&text, &replay);
}

#[cfg(not(target_arch = "wasm32"))]
const WHAT: &str = if cfg!(panic = "abort") { "The game has stopped because of an error" } else { "There was an error inside the engine" };

#[cfg(not(target_arch = "wasm32"))]
fn write(text: &str, replay: &str) {
    let Some((dir, n)) = with(|j| (j.dir.clone(), j.reports)) else { return };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (a, b) = (dir.join(format!("crash-{now}-{n}.txt")), dir.join(format!("crash-{now}-{n}.replay.json")));
    let done = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&b, replay)).and_then(|_| std::fs::write(&a, text));
    match done {
        Ok(()) => tell(&format!("{WHAT}. A report is in\n{}", a.display())),
        Err(e) => tell(&format!("{WHAT}, and the report could not be written: {e}")),
    }
}

/// Show a message to someone who may have started the game without a terminal.
#[cfg(not(target_arch = "wasm32"))]
pub fn tell(message: &str) {
    eprintln!("{message}");
    #[cfg(all(windows, not(debug_assertions)))]
    // Set where nobody could close the message.
    if std::env::var_os("MOTE_QUIET").is_none() {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(window: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(message).as_ptr(), wide("Error").as_ptr(), 0x10) };
    }
}

#[cfg(target_arch = "wasm32")]
fn write(text: &str, replay: &str) {
    crate::web::crashed(text, replay);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use mote_runtime::Options;

    #[test]
    fn a_panic_leaves_a_replay_to_the_same_moment() {
        let main = "[Node2D] Main\n";
        let pack = mote_runtime::build_pack([("mote.toml", &b"name = \"Falls\"\nversion = \"2.1\"\n"[..]), ("main.scene", main.as_bytes())]);
        let open = || Game::from_pack(pack.clone().into(), None, Options { rewind_memory: 0, ..Default::default() }).unwrap();
        let mut g = open();
        let dir = std::env::temp_dir().join(format!("mote-crash-{}", std::process::id()));
        watch(&g, "no graphics card", dir.clone());
        for t in 1..=30 {
            let events = if t == 12 { vec![InputEvent::Key { key: "KeyA".into(), pressed: true }] } else { vec![] };
            before_tick(t, &events);
            g.step(events);
        }
        g.world.log(mote_core::world::Level::Warning, "test", mote_core::NodeId::NONE, "the ice is thin".to_string());
        sync(&g);
        for _ in 0..REPORTS + 2 {
            let _ = std::panic::catch_unwind(|| panic!("it broke"));
        }
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        assert_eq!(files.len(), 2 * REPORTS, "{files:?}");
        let text = std::fs::read_to_string(files.iter().find(|f| f.extension().unwrap() == "txt").unwrap()).unwrap();
        for part in ["Falls 2.1 on", "no graphics card", "tick 30", "it broke", "the ice is thin", "crash.rs"] {
            assert!(text.contains(part), "`{part}` is missing in {text}");
        }
        let replay: Replay = serde_json::from_slice(&std::fs::read(files.iter().find(|f| f.extension().unwrap() == "json").unwrap()).unwrap()).unwrap();
        assert_eq!((replay.ticks, replay.inputs.len()), (30, 1));
        let mut again = open();
        again.load_replay(&replay).unwrap();
        again.seek(replay.ticks).unwrap();
        assert_eq!((again.world.tick, again.world.state_hash()), (g.world.tick, g.world.state_hash()));
        std::fs::remove_dir_all(dir).unwrap();
        *JOURNAL.lock().unwrap() = None;
    }
}
