//! Does a release run, draw, and play the same as the project? A recording made in development
//! is played by the real program or page, and the fingerprints of the state are compared.

use super::{host, read_settings};
use crate::play::{Scripted, ScriptedReport};
use mote_core::input::InputEvent;
use mote_runtime::{Game, Options, Replay};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Ticks for each picture. A computer without a graphics card needs a second for a picture.
const PER_FRAME: u32 = 20;
const PATIENCE: Duration = Duration::from_secs(180);

/// Input that presses every action of a project for a while, through the first device that is
/// bound to it. For projects without a recording of their own.
pub fn exercise(root: &Path, ticks: u64) -> Result<BTreeMap<u64, Vec<InputEvent>>, String> {
    let s = read_settings(root)?;
    let mut actions: Vec<(&String, &String)> = s.input.iter().filter_map(|(a, b)| Some((a, b.iter().find(|b| !b.starts_with("wheel:"))?))).collect();
    // What stops the game comes last, so that most of the run is spent playing.
    actions.sort_by_key(|(a, _)| ["pause", "menu", "quit", "exit", "back"].iter().any(|w| a.contains(w)));
    let event = |binding: &str, on: bool| {
        let v = on as u8 as f32;
        let (kind, name) = binding.split_once(':').unwrap_or_default();
        match kind {
            "key" => InputEvent::Key { key: name.into(), pressed: on },
            "mouse" => InputEvent::MouseButton { button: name.into(), pressed: on },
            "pad" => InputEvent::PadButton { pad: 0, button: name.into(), value: v },
            _ => InputEvent::PadAxis { pad: 0, axis: name.trim_end_matches(['+', '-']).into(), value: if name.ends_with('-') { -v } else { v } },
        }
    };
    let mut out: BTreeMap<u64, Vec<InputEvent>> = BTreeMap::new();
    let (w, h) = (s.window.width as f32, s.window.height as f32);
    out.entry(5).or_default().push(InputEvent::MouseMove { x: w * 0.5, y: h * 0.6, dx: 0.0, dy: 0.0 });
    let n = actions.len().max(1) as u64;
    let step = (ticks.saturating_sub(20) / n).clamp(4, 90);
    for (i, (_, b)) in actions.iter().enumerate() {
        let at = 10 + i as u64 * step;
        // Longer than the step, so that neighbours overlap.
        out.entry(at).or_default().push(event(b, true));
        out.entry(at + step + step / 3).or_default().push(event(b, false));
    }
    out.retain(|t, _| *t <= ticks);
    Ok(out)
}

/// Play `inputs` in the project as it is developed and record the fingerprints.
pub fn reference(root: &Path, inputs: &BTreeMap<u64, Vec<InputEvent>>, ticks: u64) -> Result<Replay, String> {
    let mut g = Game::open(root, Options { date: || 0, ..Default::default() })?;
    while g.world.tick < ticks && !g.world.quit_requested {
        let e = inputs.get(&(g.world.tick + 1)).cloned().unwrap_or_default();
        g.step(e);
    }
    g.export_replay()
}

/// Start the release in `dir`, let it play `replay`, and compare. `Ok` means that it ran, drew a
/// picture, and was in the same state as the project at every fingerprint. The last picture is
/// written to `picture`. With the project's folder `root` a difference is described. The web needs Node.js with playwright; Linux without a display needs Xvfb;
/// a Windows release runs through Wine elsewhere.
pub fn verify(dir: &Path, replay: &Replay, root: Option<&Path>, picture: Option<&Path>) -> Result<ScriptedReport, String> {
    static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = std::env::temp_dir().join(format!("mote-verify-{}-{run}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let r = if dir.join("index.html").is_file() { web(dir, replay, &work) } else { desktop(dir, replay, &work) };
    if let (Ok(_), Some(p)) = (&r, picture) {
        std::fs::copy(work.join("report.png"), p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let _ = std::fs::remove_dir_all(&work);
    let r = r?;
    if r.ticks < replay.ticks {
        return Err(format!("the release stopped at tick {} of {}", r.ticks, replay.ticks));
    }
    if let Some(e) = r.errors.first() {
        return Err(format!("the release logged {} errors, the first is: {e}", r.errors.len()));
    }
    if let Some(t) = r.different_at {
        let what = match root {
            Some(root) => {
                let mut g = Game::open(root, Options { date: || 0, ..Default::default() })?;
                while g.world.tick < t {
                    g.step(replay.inputs.get(&(g.world.tick + 1)).cloned().unwrap_or_default());
                }
                let d = mote_core::snapshot::diff(&g.world.readable_state(), &r.state).to_string();
                format!("; from the project to the release: {}", d.chars().take(2000).collect::<String>())
            }
            None => String::new(),
        };
        return Err(format!("the release plays differently from the project: the state differs at tick {t} ({} instead of {}){what}", r.hashes[&t], replay.hashes[&t]));
    }
    if r.colors < 2 {
        return Err("the release runs but shows only one color".into());
    }
    Ok(r)
}

/// The program of an export folder.
pub(super) fn find_program(dir: &Path) -> Result<PathBuf, String> {
    let entries = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    if let Some(app) = entries(dir).into_iter().find(|p| p.extension().is_some_and(|e| e == "app")) {
        return entries(&app.join("Contents/MacOS")).pop().ok_or_else(|| format!("{} has no program", app.display()));
    }
    let plain = |p: &PathBuf| p.is_file() && (p.extension().is_none_or(|e| e == "exe"));
    entries(dir).into_iter().find(plain).ok_or_else(|| format!("{} is no export: it has neither index.html nor a program", dir.display()))
}

struct Stop(Child);
impl Drop for Stop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A screen nobody sees, for systems without one.
fn screen() -> Result<Option<(Stop, String)>, String> {
    if host() != "linux" || std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Ok(None);
    }
    let mut c = Command::new("Xvfb")
        .args(["-displayfd", "1", "-screen", "0", "1920x1080x24", "-nolisten", "tcp"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "there is no display, and Xvfb, which makes an invisible one, is not installed")?;
    let mut line = String::new();
    let out = c.stdout.take().expect("piped");
    let guard = Stop(c);
    BufReader::new(out).read_line(&mut line).map_err(|e| e.to_string())?;
    if line.trim().is_empty() {
        return Err("Xvfb did not start".into());
    }
    Ok(Some((guard, format!(":{}", line.trim()))))
}

fn desktop(dir: &Path, replay: &Replay, work: &Path) -> Result<ScriptedReport, String> {
    let program = find_program(dir)?;
    let (script, report) = (work.join("scripted.json"), work.join("report.json"));
    let s = Scripted { replay: replay.clone(), per_frame: PER_FRAME, report: report.to_string_lossy().into_owned() };
    std::fs::write(&script, serde_json::to_string(&s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let wine = program.extension().is_some_and(|e| e == "exe") && !cfg!(windows);
    // Two programs on two screens in one Wine setup hide each other's windows, and the second one ends with "BadWindow".
    // A setup for each would cost 700 MB.
    static WINE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = wine.then(|| WINE.lock().unwrap_or_else(|e| e.into_inner()));
    let screen = screen()?;
    let mut c = if wine { Command::new("wine") } else { Command::new(&program) };
    if wine {
        // Wine 9 crashes at its start when this is set.
        c.arg(&program).env_remove("TMPDIR").env("WINEDEBUG", "-all");
    }
    c.arg("--mote-scripted").arg(&script).env("MOTE_QUIET", "1").stdin(Stdio::null()).stdout(Stdio::null());
    if let Some((_, d)) = &screen {
        c.env("DISPLAY", d);
    }
    let log = work.join("log.txt");
    c.stderr(std::fs::File::create(&log).map_err(|e| e.to_string())?);
    let mut child = Stop(c.spawn().map_err(|e| format!("{} does not start: {e}", if wine { Path::new("wine") } else { &program }.display()))?);
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.0.try_wait().map_err(|e| e.to_string())? {
            break Some(s);
        }
        if start.elapsed() > PATIENCE {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let said = || {
        let t = std::fs::read(&log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let lines: Vec<&str> = t.lines().collect();
        lines[lines.len().saturating_sub(15)..].join("\n")
    };
    match status {
        None => return Err(format!("the release did not finish within {} seconds\n{}", PATIENCE.as_secs(), said())),
        Some(s) if !s.success() => return Err(format!("the release ended with {s}\n{}", said())),
        _ => {}
    }
    let text = std::fs::read_to_string(&report).map_err(|_| format!("the release wrote no report\n{}", said()))?;
    serde_json::from_str(&text).map_err(|e| format!("unreadable report: {e}"))
}

// ---------------------------------------------------------------- web

/// A static host as simple as they come: no special headers, the game in a sub-path.
pub struct WebHost {
    pub url: String,
    port: u16,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl WebHost {
    pub fn start(dir: &Path, extra: BTreeMap<String, Vec<u8>>) -> Result<WebHost, String> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (dir, halt) = (dir.to_path_buf(), stop.clone());
        let extra = std::sync::Arc::new(extra);
        std::thread::spawn(move || {
            for c in listener.incoming().flatten() {
                if halt.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                let (dir, extra) = (dir.clone(), extra.clone());
                std::thread::spawn(move || {
                    let _ = serve(c, &dir, &extra);
                });
            }
        });
        Ok(WebHost { url: format!("http://127.0.0.1:{port}/games/test/"), port, stop })
    }
}

impl Drop for WebHost {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn serve(mut c: std::net::TcpStream, dir: &Path, extra: &BTreeMap<String, Vec<u8>>) -> std::io::Result<()> {
    let mut r = BufReader::new(c.try_clone()?.take(64 << 10));
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut skip = String::new();
    while r.read_line(&mut skip)? > 2 {
        skip.clear();
    }
    let path = line.split(' ').nth(1).unwrap_or("").split('?').next().unwrap_or("");
    let name = path.strip_prefix("/games/test/").map(|n| if n.is_empty() { "index.html" } else { n });
    let body = name.and_then(|n| extra.get(n).cloned().or_else(|| if mote_runtime::assets::is_inside(n) { std::fs::read(dir.join(n)).ok() } else { None }));
    let kind = match name.and_then(|n| n.rsplit('.').next()) {
        Some("html") => "text/html",
        Some("js" | "mjs") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
    let body = body.unwrap_or_default();
    write!(c, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())?;
    c.write_all(&body)
}

/// Run a script for Node.js with playwright. It gets `args` and answers with JSON.
pub fn in_browser(script: &str, args: &[&str]) -> Result<serde_json::Value, String> {
    let root = Command::new("npm").args(["root", "-g"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let places = [std::env::var("PLAYWRIGHT").unwrap_or_default(), "playwright".into(), format!("{root}/playwright")];
    let found = places.iter().find(|p| !p.is_empty() && Command::new("node").args(["-e", &format!("require({p:?})")]).output().is_ok_and(|o| o.status.success()));
    let playwright = found.ok_or("the web check needs Node.js with playwright: `npm install -g playwright` and `npx playwright install chromium`")?;
    let head = format!("const {{ chromium }} = require({playwright:?});\n{}", include_str!("browser.js"));
    let mut c = Command::new("node").arg("-").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    c.stdin.take().expect("piped").write_all(format!("{head}\n{script}").as_bytes()).map_err(|e| e.to_string())?;
    let out = c.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text.lines().last().unwrap_or("");
    serde_json::from_str(last).map_err(|_| format!("the browser script failed: {text}{}", String::from_utf8_lossy(&out.stderr)))
}

fn web(dir: &Path, replay: &Replay, work: &Path) -> Result<ScriptedReport, String> {
    let s = Scripted { replay: replay.clone(), per_frame: PER_FRAME, report: String::new() };
    let extra = BTreeMap::from([("scripted.json".to_string(), serde_json::to_vec(&s).map_err(|e| e.to_string())?)]);
    let host = WebHost::start(dir, extra)?;
    let url = format!("{}?mote-scripted=scripted.json", host.url);
    let script = r##"run(async (page, log, [url, picture]) => {
        await page.goto(url);
        await page.waitForFunction(() => globalThis.__moteReport || !document.getElementById("message").hidden, null, { timeout: 170000 });
        const report = await page.evaluate(() => globalThis.__moteReport);
        await page.evaluate(() => (document.getElementById("message").style.display = "none"));
        await page.screenshot({ path: picture });
        return { report, message: await page.textContent("#message"), log };
    });"##;
    let v = in_browser(script, &[&url, &work.join("report.png").to_string_lossy()])?;
    match v["report"].as_str() {
        Some(r) => serde_json::from_str(r).map_err(|e| format!("unreadable report: {e}")),
        None => Err(format!("the page does not run the game: {} {}", v["message"].as_str().unwrap_or(""), v)),
    }
}
