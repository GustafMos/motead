//! Is a game ready for a console port? The rules that all makers share can be checked here:
//! scripts as a static library without calls that consoles lack, nothing read except the pack,
//! play with a gamepad alone, and memory that stops growing.

use super::{pack, player, read_settings};
use mote_core::input::InputEvent;
use mote_core::nodes::UILayer;
use mote_core::scene::SceneDoc;
use mote_core::AssetSource;
use mote_runtime::assets::DirAssets;
use mote_runtime::{Game, Options, Replay};
use mote_script::project;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, Default, Serialize)]
pub struct ConsoleReport {
    pub problems: Vec<String>,
    pub notes: Vec<String>,
    /// From a run of the statically linked game; only on Linux.
    pub memory: Option<Memory>,
}

/// Megabytes, except where noted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub pack: f64,
    /// Most memory of the engine at one time, without the pack, scripts and graphics.
    pub engine_peak: f64,
    pub engine_halfway: f64,
    pub engine_end: f64,
    /// The whole process, including .NET's heap; without graphics.
    pub process_peak: f64,
    pub ticks: u64,
    pub hashes: BTreeMap<u64, String>,
    pub errors: Vec<String>,
}

/// Script diagnostics that a console rejects: threads, clock and files outside the engine.
const FORBIDDEN: &[&str] = &["MOTE102", "MOTE103", "MOTE104", "MOTE108"];

pub fn console_check(root: &Path, ticks: u64) -> Result<ConsoleReport, String> {
    let root = &mote_script::project::real_path(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let settings = read_settings(root)?;
    let mut r = ConsoleReport::default();
    for (action, binds) in &settings.input {
        if !binds.iter().any(|b| b.starts_with("pad:") || b.starts_with("axis:")) {
            r.problems.push(format!("mote.toml: input.{action} has no gamepad binding; add one such as \"pad:south\" or \"axis:left_x+\""));
        }
    }
    screens(root, &mut r)?;
    let data = super::packs_in_memory(&pack(root, &settings, false, &mut r.notes)?, u64::MAX)?.remove(0).1;
    let scripts = super::has_scripts(root)?;
    if cfg!(target_os = "linux") {
        let library = if scripts {
            let b = project::publish_native(root, &project::host_rid(), true)?;
            for d in b.diagnostics.iter().filter(|d| FORBIDDEN.contains(&d.code.as_str()) || d.code.starts_with("IL")) {
                r.problems.push(format!("{}:{}: {} {}", d.file, d.line, d.code, d.message));
            }
            Some(super::scripts(Ok(b))?)
        } else {
            None
        };
        let program = player::console(library.as_deref(), &data, &root.join(".mote/console"))?;
        let recording = pad_only(root, ticks)?;
        let memory = run(&program, &recording, &root.join(".mote/console"))?;
        r.problems.extend(memory.errors.iter().map(|e| format!("in the console build: {e}")));
        if let Some((t, _)) = recording.hashes.iter().find(|(t, h)| memory.hashes.get(t).is_some_and(|x| x != *h)) {
            r.problems.push(format!("the console build plays differently from the project from tick {t} on"));
        }
        if memory.engine_end > memory.engine_halfway * 1.1 + 1.0 {
            r.problems.push(format!("memory keeps growing: {} MB after half of the run, {} MB at its end. Free nodes that are no longer needed", memory.engine_halfway, memory.engine_end));
        }
        r.memory = Some(memory);
    } else {
        r.notes.push("the statically linked run and its memory report exist only on Linux".into());
    }
    Ok(r)
}

/// The project's own recording for a gamepad.
fn pad_only(root: &Path, ticks: u64) -> Result<Replay, String> {
    let mut inputs = super::exercise(root, ticks)?;
    let s = read_settings(root)?;
    // Same moments, but from the pad.
    let pads: BTreeMap<String, String> = s.input.values().filter_map(|b| Some((b.first()?.clone(), b.iter().find(|b| b.starts_with("pad:"))?.clone()))).collect();
    for e in inputs.values_mut().flatten() {
        let (source, on) = match e {
            InputEvent::Key { key, pressed } => (format!("key:{key}"), *pressed),
            InputEvent::MouseButton { button, pressed } => (format!("mouse:{button}"), *pressed),
            _ => continue,
        };
        if let Some(p) = pads.get(&source) {
            *e = InputEvent::PadButton { pad: 0, button: p[4..].into(), value: on as u8 as f32 };
        }
    }
    for v in inputs.values_mut() {
        v.retain(|e| matches!(e, InputEvent::PadButton { .. } | InputEvent::PadAxis { .. }));
    }
    super::reference(root, &inputs, ticks)
}

fn run(program: &Path, recording: &Replay, dir: &Path) -> Result<Memory, String> {
    let file = dir.join("recording.json");
    std::fs::write(&file, serde_json::to_string(recording).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // The recording comes through the standard input, so the game opens no file at all.
    let input = std::fs::File::open(&file).map_err(|e| e.to_string())?;
    let out = std::process::Command::new(program).stdin(input).current_dir("/").output().map_err(|e| format!("{}: {e}", program.display()))?;
    serde_json::from_slice(&out.stdout).map_err(|_| format!("the console build failed: {}", String::from_utf8_lossy(&out.stderr)))
}

/// What `mote-console` does: play a recording from a pack in memory, and measure.
pub fn console_main(pack: &'static [u8], host: Option<Rc<mote_script::CSharpHost>>, heap: fn() -> (usize, usize)) -> Result<Memory, String> {
    let replay: Replay = serde_json::from_reader(std::io::stdin()).map_err(|e| e.to_string())?;
    let before = heap().0;
    let mut game = Game::from_pack(Arc::from(pack), host, Options { rewind_memory: 0, ..Default::default() })?;
    let mb = |bytes: usize| (bytes as f64 / 104_857.6).round() / 10.0;
    let now = || mb(heap().0.saturating_sub(before + pack.len()));
    let mut m = Memory { pack: mb(pack.len()), ..Default::default() };
    while game.world.tick < replay.ticks {
        let t = game.world.tick + 1;
        game.step(replay.inputs.get(&t).cloned().unwrap_or_default());
        if replay.hashes.contains_key(&t) {
            m.hashes.insert(t, format!("{:016x}", game.world.state_hash()));
        }
        if t == replay.ticks / 2 {
            m.engine_halfway = now();
        }
    }
    m.ticks = game.world.tick;
    m.engine_end = now();
    m.engine_peak = mb(heap().1.saturating_sub(before + pack.len()));
    m.process_peak = crate::play::peak_memory_mb();
    m.errors = game.world.log.iter().filter(|l| l.level == mote_core::world::Level::Error).map(|l| format!("{} {}: {}", l.source, l.node, l.message)).collect();
    Ok(m)
}

// ---------------------------------------------------------------- screens

/// The project with a main scene that shows only one interface.
struct OneScreen(DirAssets, String);
impl AssetSource for OneScreen {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        if path == "mote-check.scene" { Some(self.1.as_bytes().into()) } else { self.0.read(path) }
    }
    fn list(&self) -> Vec<String> {
        self.0.list()
    }
}

/// Walk through every interface with the directional buttons alone.
fn screens(root: &Path, r: &mut ConsoleReport) -> Result<(), String> {
    for file in DirAssets(root.into()).scan().into_keys().filter(|f| f.ends_with(".scene")) {
        let text = std::fs::read_to_string(root.join(&file)).map_err(|e| format!("{file}: {e}"))?;
        let doc = SceneDoc::parse(&text).map_err(|e| format!("{file}: {e}"))?;
        for n in doc.nodes.iter().filter(|n| n.kind == "UILayer") {
            let keep = ["document", "stylesheets", "data", "focus"];
            let props: String = n.props.iter().filter(|p| keep.contains(&p.key.as_str())).map(|p| format!("  {} = {}\n", p.key, p.value)).collect();
            let place = format!("{file}:{} {}", n.line + 1, n.name);
            for p in screen(root, format!("[UILayer] Screen\n{props}"))? {
                match p {
                    Ok(p) => r.problems.push(format!("{place}: {p}")),
                    Err(note) => r.notes.push(format!("{place}: {note}")),
                }
            }
        }
    }
    Ok(())
}

type Finding = Result<String, String>;

fn screen(root: &Path, scene: String) -> Result<Vec<Finding>, String> {
    let options = Options { scene: Some("mote-check.scene".into()), scripts: false, rewind_memory: 0, ..Default::default() };
    let mut g = Game::from_assets(Rc::new(OneScreen(DirAssets(root.into()), scene)), None, options)?;
    // Appearing takes a few ticks: layout first, then focus.
    for _ in 0..5 {
        g.step(vec![]);
    }
    let Some(layer) = g.world.of_type(UILayer::ID).first().copied() else { return Ok(vec![]) };
    let tree = g.ui(|w, u| u.tree(w, layer)).unwrap_or_default();
    let mut controls = vec![];
    collect(&tree, &mut controls);
    if controls.is_empty() {
        return Ok(vec![]);
    }
    let focused = |g: &Game| g.world.get(layer, "focused").map(|v| v.as_str().to_string()).unwrap_or_default();
    let mut found = vec![];
    if controls.iter().any(|c| c.1) {
        found.push(Err("has a text input: the port must open the console's own keyboard for it".into()));
    }
    let start = focused(&g);
    let names = |v: &[(String, bool)]| v.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ");
    if start.is_empty() {
        found.push(Ok(format!("nothing has focus, so a gamepad reaches none of: {}. Set `focus` to the id of one, or make them unnecessary for play", names(&controls))));
        return Ok(found);
    }
    let mut seen = BTreeSet::from([start]);
    let mut open = vec![g.world.save_snapshot()];
    while let Some(from) = open.pop() {
        for dir in ["up", "down", "left", "right"] {
            g.world.load_snapshot(&from)?;
            for value in [1.0, 0.0] {
                g.step(vec![InputEvent::PadButton { pad: 0, button: dir.into(), value }]);
            }
            if seen.insert(focused(&g)) {
                open.push(g.world.save_snapshot());
            }
        }
    }
    let missed: Vec<_> = controls.iter().filter(|c| !seen.contains(&c.0)).cloned().collect();
    if !missed.is_empty() {
        found.push(Ok(format!("the directional buttons do not reach: {}", names(&missed))));
    }
    Ok(found)
}

/// Id and "takes text" of everything that can have focus.
fn collect(e: &serde_json::Value, out: &mut Vec<(String, bool)>) {
    if e["focusable"] == true && e["visible"] == true {
        let id = e["id"].as_str().or(e["selector"].as_str()).unwrap_or("(an element without id)");
        out.push((id.into(), matches!(e["tag"].as_str(), Some("input" | "textarea")) && e["value"].is_string()));
    }
    e["children"].as_array().into_iter().flatten().for_each(|c| collect(c, out));
}
