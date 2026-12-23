#![forbid(unsafe_code)]
//! Other programs on this computer. [`make`] turns their project files into files of the game, so that
//! `art/fire.rsmps.json` becomes `art/fire.png` whenever it is saved; [`mcp`] calls the tools they offer.
//!
//! A project cannot name a program to run: that comes from here or from the user's own `tools.toml`.

pub mod make;
pub mod mcp;
mod rsmps;
mod sheet;
pub mod film;

pub use rsmps::{character_graph, graph_of_link};

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A program that Mote works with.
#[derive(Clone, Debug, Default)]
pub struct Tool {
    pub name: String,
    pub doc: String,
    /// Ends of the names of its project files, such as `.blend`.
    pub files: Vec<String>,
    /// Program and first arguments; empty when it was not found.
    pub run: Vec<String>,
    /// Arguments that make files: `{in}`, `{out}` (a folder) and `{name}`.
    pub make: Vec<String>,
    /// Its MCP server: `http://127.0.0.1:port/path`, or a command.
    pub mcp: Option<mcp::Server>,
    /// What to do when it was not found.
    pub hint: String,
}

/// An entry of the user's `tools.toml`.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Entry {
    doc: Option<String>,
    files: Option<Vec<String>>,
    run: Option<Vec<String>>,
    make: Option<Vec<String>>,
    mcp: Option<Address>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Address {
    Url(String),
    Command(Vec<String>),
}

/// `~/.mote/tools.toml`, or what `MOTE_TOOLS` names.
pub fn user_file() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MOTE_TOOLS").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(|h| PathBuf::from(h).join(".mote/tools.toml"))
}

/// The programs Mote knows, changed and extended by the user's file.
pub fn tools() -> Result<Vec<Tool>, String> {
    let text = match user_file() {
        Some(f) => match std::fs::read_to_string(&f) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("{}: {e}", f.display())),
        },
        None => String::new(),
    };
    with(&text).map_err(|e| format!("{}: {e}", user_file().unwrap_or_default().display()))
}

/// [`tools`] with the text of a `tools.toml`.
pub fn with(text: &str) -> Result<Vec<Tool>, String> {
    let entries: BTreeMap<String, Entry> = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut all = known();
    for (name, e) in entries {
        let i = all.iter().position(|t| t.name == name).unwrap_or_else(|| {
            all.push(Tool { name: name.clone(), ..Default::default() });
            all.len() - 1
        });
        let t = &mut all[i];
        t.doc = e.doc.unwrap_or(std::mem::take(&mut t.doc));
        t.files = e.files.unwrap_or(std::mem::take(&mut t.files));
        t.make = e.make.unwrap_or(std::mem::take(&mut t.make));
        if let Some(run) = e.run {
            t.run = run;
            if name == "rsmps" {
                t.mcp = Some(rsmps::server(&t.run));
            }
        }
        match e.mcp {
            Some(Address::Url(u)) => t.mcp = Some(mcp::Server { url: Some(u), run: vec![] }),
            Some(Address::Command(run)) => t.mcp = Some(mcp::Server { url: None, run }),
            None => {}
        }
        if !t.files.is_empty() && t.make.is_empty() && name != "rsmps" {
            return Err(format!("[{name}] has `files` but no `make`, the arguments that turn {{in}} into files in {{out}}"));
        }
    }
    for t in &mut all {
        // Longer than an extension, so `.rsmps.json` is no other JSON file.
        t.files.iter_mut().for_each(|f| *f = f.trim_start_matches('*').to_lowercase());
        if t.files.iter().any(|f| !f.starts_with('.') || f.len() < 2) {
            return Err(format!("[{}] files are ends of names, such as \".blend\"", t.name));
        }
    }
    Ok(all)
}

fn known() -> Vec<Tool> {
    let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let program = |names: &[&str], places: &[&str]| find(names, places).map(|p| vec![p.to_string_lossy().into_owned()]).unwrap_or_default();
    let run = rsmps::find();
    vec![
        Tool {
            name: "rsmps".into(),
            doc: "RSMPS, node graphs for pictures, video and sound".into(),
            files: words(&[".rsmps.json"]),
            mcp: Some(rsmps::server(&run)),
            run,
            hint: "install its desktop app from https://github.com/GustafMos/rsmps/releases (0.90.0-beta.55 or later); on macOS and Linux then press Install at Settings > AI assistant > Command line. Another copy can stand in tools.toml: [rsmps] run = [\"node\", \"/path/to/rsmps/dist-cli/rsmps.mjs\"]".into(),
            ..Default::default()
        },
        Tool {
            name: "blender".into(),
            doc: "Blender, 3D models; a .blend becomes a .glb".into(),
            files: words(&[".blend"]),
            run: program(&["blender"], &["C:/Program Files/Blender Foundation/*/blender.exe", "/Applications/Blender.app/Contents/MacOS/Blender"]),
            make: words(&["--background", "{in}", "--python-exit-code", "1", "--python-expr", "import bpy; bpy.ops.export_scene.gltf(filepath=r'''{out}/{name}.glb''', export_format='GLB', export_apply=True)"]),
            hint: "install it from https://www.blender.org, or write its place into tools.toml: [blender] run = [\"/path/to/blender\"]".into(),
            ..Default::default()
        },
        Tool {
            name: "aseprite".into(),
            doc: "Aseprite, pixel art; an .aseprite becomes a sheet and its animations".into(),
            files: words(&[".aseprite", ".ase"]),
            run: program(&["aseprite"], &["C:/Program Files/Aseprite/aseprite.exe", "C:/Program Files (x86)/Steam/steamapps/common/Aseprite/aseprite.exe", "/Applications/Aseprite.app/Contents/MacOS/aseprite"]),
            make: words(&["--batch", "{in}", "--sheet-type", "rows", "--sheet", "{out}/{name}.png", "--data", "{out}/{name}.json", "--format", "json-array", "--list-tags"]),
            hint: "install it from https://www.aseprite.org, or write its place into tools.toml: [aseprite] run = [\"/path/to/aseprite\"]".into(),
            ..Default::default()
        },
        Tool {
            name: "ffmpeg".into(),
            doc: "FFmpeg, writes the films of `mote film`".into(),
            run: program(&["ffmpeg"], &[]),
            hint: "install it from https://ffmpeg.org, or write its place into tools.toml: [ffmpeg] run = [\"/path/to/ffmpeg\"]. Without it, give -o a folder: it gets PNG pictures and a .wav".into(),
            ..Default::default()
        },
    ]
}

/// A program on PATH, or the newest of the usual places.
fn find(names: &[&str], places: &[&str]) -> Option<PathBuf> {
    let ends: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let on_path = std::env::split_paths(&path).filter(|d| d.is_absolute()).flat_map(|d| names.iter().flat_map(move |n| ends.iter().map({ let d = d.clone(); move |e| d.join(format!("{n}{e}")) })).collect::<Vec<_>>()).find(|p| p.is_file());
    on_path.or_else(|| {
        places.iter().find_map(|p| match p.split_once('*') {
            None => Some(PathBuf::from(p)).filter(|p| p.is_file()),
            Some((dir, rest)) => {
                let mut found: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join(rest.trim_start_matches('/'))).filter(|p| p.is_file()).collect();
                found.sort();
                found.pop()
            }
        })
    })
}

/// The command of a tool, or what to do to have it.
pub fn program(name: &str) -> Result<Vec<String>, String> {
    let t = tools()?.into_iter().find(|t| t.name == name).ok_or_else(|| format!("no program `{name}`"))?;
    if t.run.is_empty() { Err(format!("{name} was not found; {}", t.hint)) } else { Ok(t.run) }
}

/// A command that shows no console window. On Windows it may be a `.cmd` with its whole path: Rust starts
/// `cmd` for it, and quotes the words so that they arrive as they are.
fn command(run: &[String]) -> std::process::Command {
    let mut c = std::process::Command::new(&run[0]);
    c.args(&run[1..]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Remove a file or folder that a program worked with. Windows holds on to it for a moment after its end.
fn remove(p: &Path) {
    for _ in 0..20 {
        if !p.exists() || if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

/// Run to the end, but no longer than `seconds`. Output comes back as text; an error has its last lines.
fn output(mut c: std::process::Command, dir: &Path, seconds: u64) -> Result<String, String> {
    use std::io::Read;
    use std::process::Stdio;
    let program = c.get_program().to_string_lossy().into_owned();
    let mut child = c.current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{program}: {e}"))?;
    let reader = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut b = vec![];
            let _ = r.read_to_end(&mut b);
            String::from_utf8_lossy(&b).into_owned()
        })
    };
    let (o, e) = (reader(Box::new(child.stdout.take().expect("piped"))), reader(Box::new(child.stderr.take().expect("piped"))));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    let status = loop {
        match child.try_wait().map_err(|e| format!("{program}: {e}"))? {
            Some(s) => break s,
            None if std::time::Instant::now() > end => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} did not finish within {seconds} s"));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    };
    let (o, e) = (o.join().unwrap_or_default(), e.join().unwrap_or_default());
    if status.success() {
        return Ok(o);
    }
    // Some tell the reason here and only warnings there.
    let text = if e.trim().is_empty() || o.contains(r#""event":"error""#) { o } else { e };
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // The reason stands at the end, or where it says so.
    let from = lines.iter().rposition(|l| l.to_lowercase().starts_with("error:")).map_or(lines.len().saturating_sub(6), |i| i);
    Err(format!("{program} failed: {}", lines[from..].iter().take(24).copied().collect::<Vec<_>>().join("\n  ")))
}
