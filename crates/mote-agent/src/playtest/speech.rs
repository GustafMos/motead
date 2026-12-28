//! The voice of a recorded test into words with their times. The work is done by whisper.cpp (MIT, with
//! OpenAI's Whisper models, MIT), a program of its own on the developer's computer: nothing is sent anywhere.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The model that `--get` brings: understands most languages, 550 MB.
pub const MODEL: &str = "ggml-large-v3-turbo-q5_0.bin";
const MODELS: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";
const RELEASE: &str = "https://github.com/ggml-org/whisper.cpp/releases/download/b5454/whisper-bin-x64.zip";

const PROGRAM: &str = if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" };

/// Where the program and the model may lie, beside `PATH`.
pub fn folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".mote/speech"))
}

/// The files of a folder and of the folders in it, one level.
fn within(dir: &Path) -> Vec<PathBuf> {
    let list = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    list(dir).into_iter().flat_map(|p| if p.is_dir() { list(&p) } else { vec![p] }).collect()
}

fn program() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MOTE_WHISPER").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    // Homebrew's folders too: a game that was started from the Finder has a short PATH.
    std::env::split_paths(&path)
        .chain(["/opt/homebrew/bin".into(), "/usr/local/bin".into()])
        .map(|d| d.join(PROGRAM))
        .find(|p| p.is_file())
        .or_else(|| within(&folder()?).into_iter().find(|p| p.file_name().is_some_and(|n| n == PROGRAM)))
}

fn model() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MOTE_WHISPER_MODEL").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    // The largest one understands best.
    within(&folder()?).into_iter().filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ggml-") && n.ends_with(".bin"))).max_by_key(|p| std::fs::metadata(p).map_or(0, |m| m.len()))
}

/// What is missing before speech can be read here, in words for the developer.
pub fn missing() -> Option<String> {
    let mut m = vec![];
    if program().is_none() {
        m.push(if cfg!(target_os = "macos") { "whisper.cpp (`brew install whisper-cpp`)" } else { "whisper.cpp's `whisper-cli`" });
    }
    if model().is_none() {
        m.push("a model");
    }
    (!m.is_empty()).then(|| format!("the voice is kept, but no words yet: {} missing. `mote transcribe --get` brings what it can", m.join(" and ")))
}

/// Fetch the model, and on Windows the program, into [`folder`].
pub fn get() -> Result<String, String> {
    let dir = folder().ok_or("no home folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let curl = |from: &str, to: &Path| {
        let part = to.with_extension("part");
        let ok = Command::new("curl").args(["-fL", "--retry", "3", "-o"]).arg(&part).arg(from).status().map_err(|e| format!("curl: {e}"))?.success();
        if !ok {
            return Err(format!("{from} could not be fetched"));
        }
        std::fs::rename(&part, to).map_err(|e| e.to_string())
    };
    let mut said = vec![];
    if model().is_none() {
        curl(&format!("{MODELS}{MODEL}"), &dir.join(MODEL))?;
        said.push(format!("model: {}", dir.join(MODEL).display()));
    }
    if program().is_none() && cfg!(windows) {
        let zip = dir.join("whisper.zip");
        curl(RELEASE, &zip)?;
        // Windows' own tar reads zip files.
        if !Command::new("tar").arg("-xf").arg(&zip).arg("-C").arg(&dir).status().is_ok_and(|s| s.success()) {
            return Err(format!("{} could not be unpacked", zip.display()));
        }
        let _ = std::fs::remove_file(zip);
    }
    said.push(missing().unwrap_or_else(|| "ready".into()));
    Ok(said.join("\n"))
}

/// The voice files of a session that have no words yet.
fn pending(dir: &Path) -> Vec<PathBuf> {
    super::digest::voice(dir).into_iter().map(|(f, _)| dir.join(f)).filter(|f| f.is_file() && !f.with_extension("json").is_file()).collect()
}

fn run(wav: &Path) -> Option<Command> {
    let mut c = Command::new(program()?);
    let language = std::env::var("MOTE_SPEECH_LANGUAGE").unwrap_or_else(|_| "auto".into());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(2).max(1));
    // It writes `<name>.json` beside the sound.
    c.arg("-m").arg(model()?).arg("-f").arg(wav).args(["-l", &language, "-t", &threads.to_string(), "-oj", "-of"]).arg(wav.with_extension(""));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window, and it goes on when the game is closed.
        c.creation_flags(0x0800_0000);
    }
    Some(c)
}

/// Start reading the voice and do not wait: for the end of a test, when the player wants to leave.
pub fn behind(dir: &Path) {
    for f in pending(dir) {
        if let Some(mut c) = run(&f) {
            let _ = c.spawn();
        }
    }
}

/// Read what is left to read, and wait.
pub fn transcribe(dir: &Path) -> Result<String, String> {
    let list = pending(dir);
    if !list.is_empty() {
        if let Some(m) = missing() {
            return Err(m);
        }
    }
    for f in &list {
        let ok = run(f).ok_or("no speech program")?.status().map_err(|e| e.to_string())?.success();
        if !ok {
            return Err(format!("whisper could not read {}", f.display()));
        }
    }
    Ok(super::digest::write(dir))
}

/// A recorded test by the path of its folder, by its name in the project's `playtests`, or `last`.
pub fn session(root: Option<&Path>, name: &str) -> Result<PathBuf, String> {
    if Path::new(name).join("voice.json").is_file() {
        return Ok(name.into());
    }
    let dir = super::folder(root.ok_or_else(|| format!("`{name}` is no folder of a recorded test with a voice"))?);
    let mut all: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("voice.json").is_file()).collect();
    all.sort();
    let found = if name.is_empty() || name == "last" { all.pop() } else { all.into_iter().find(|p| p.file_name().is_some_and(|n| n == name)) };
    found.ok_or_else(|| format!("no recorded test with a voice{} in {}", if name.is_empty() || name == "last" { String::new() } else { format!(" called {name}") }, dir.display()))
}
