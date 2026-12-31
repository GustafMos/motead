//! Commands for game projects. `docs/AGENT_TOOLS.md` lists what `mote do` and the MCP tools offer.

use mote_agent::commands;
use mote_agent::server::{Client, Server};
use mote_agent::{mcp, Reply, Session};
use mote_runtime::{Game, Options};
use serde_json::{json, Map, Value as Json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const HELP: &str = "\
GAMES (in a project folder, or with --project <dir>)
  mote new <dir> [--template 2d|3d|ui|empty]   start a project
  mote play [scene] [--playtest] [--no-chat] [--mute] [--size WxH]   play in a window; F1 talks to Claude
  mote play --record [--no-mic]      a recorded test: actions, voice, pictures at random moments, questions at the end
  mote transcribe [test] [--get]     the voice of a recorded test into words; --get fetches the speech model
  mote do <command> [values]   run one command in the game; `mote do` lists them
  mote check [--json]          find mistakes in all files
  mote slim <files> [error=0.0012]   fewer triangles for .glb models, their detail baked into the pictures
  mote test [filter] [--update]   run tests/*.test
  mote shot [node] [-o file.png] [key=value ...]   picture of the game
  mote replay save|load|verify <file>
  mote film [recording] [-o film.mp4|film.mov|folder] [--input \"right 60\" [--scene s]]
            [--from s] [--to s]
            [--fps 60] [--width 1920] [--look look.rsmps.json]
                               film a recording, new input, or what the running game just played
  mote api [name or words]     engine reference; `mote api topic=scene`
  mote mcp [dir]               MCP server on stdin/stdout, for .mcp.json
  mote build                   compile the C# scripts
  mote export <target>         release for web, windows, macos, linux; `mote export --help`
  mote compare <old release> <new release>   how large the update is for players, and why
  mote publish <release> <folder> [--version v] [--news text]
                               add a release to a folder for a web host, from which copies update themselves
  mote update <folder> <installed release>   what such a copy does (docs/UPDATES.md)
  mote packs [words]           animation packs in the engine's folder and their moves
  mote steam                   the game's Steam: library, sign-in, names, cloud
  mote doctor                  what this computer lacks
  mote stop                    end the background game of `mote do`

`mote do` keeps a game running in the background, so calls continue one another:
  mote do step \"right 60; jump 4\" until=\"Player.is_on_floor()\"
  mote do set Player.speed=300 save=true
When a window from `mote play` is open, commands go there instead.
";

type Res = Result<(), String>;

/// `None`: not a command of this file.
pub fn main(args: &[String]) -> Option<ExitCode> {
    let mut args = args.to_vec();
    let mut project = None;
    if let Some(i) = args.iter().position(|a| a == "--project") {
        args.remove(i);
        if i < args.len() {
            project = Some(PathBuf::from(args.remove(i)));
        }
    }
    let rest = args.get(1..).unwrap_or_default();
    if args[0] != "export" && rest.iter().any(|a| a == "--help" || a == "-h") {
        if let Some(h) = help(&args[0], rest) {
            println!("{h}");
            return Some(ExitCode::SUCCESS);
        }
    }
    let root = || find_root(project.clone());
    let r = match args.first()?.as_str() {
        "new" => new(rest),
        "play" => root().and_then(|r| play(&r, rest)),
        "do" => root().and_then(|r| act(&r, rest)),
        "check" => root().and_then(|r| check(&r, rest)),
        "slim" => slim(rest),
        "test" => root().and_then(|r| test(&r, rest)),
        "shot" => root().and_then(|r| shot(&r, rest)),
        "replay" => root().and_then(|r| replay(&r, rest)),
        "transcribe" => transcribe(root().ok(), rest),
        "film" => root().and_then(|r| film(&r, rest)),
        "api" => api(rest),
        "mcp" => serve_mcp(project.or(rest.first().map(PathBuf::from)).unwrap_or(".".into())),
        "host" => root().and_then(|r| host(&r)),
        "stop" => root().and_then(|r| stop(&r)),
        "build" => root().and_then(|r| build(&r)),
        "export" => export(project, rest),
        "compare" => compare(rest),
        "publish" => publish(rest),
        "update" => update(rest),
        "packs" => packs(root().ok(), rest),
        "steam" => root().and_then(|r| mote_player::steam_report(&r)).map(|t| println!("{t}")),
        "doctor" => doctor(project),
        _ => return None,
    };
    Some(match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", e.trim_end());
            ExitCode::FAILURE
        }
    })
}

fn help(cmd: &str, rest: &[String]) -> Option<String> {
    if let Some(c) = rest.first().filter(|c| cmd == "do" && !c.starts_with('-')) {
        return explain(c).ok();
    }
    let line = HELP.lines().find(|l| l.trim_start().strip_prefix("mote ").and_then(|l| l.strip_prefix(cmd)).is_some_and(|l| l.is_empty() || l.starts_with(' ')))?.trim();
    let more = match cmd {
        "do" => list(),
        "shot" => explain("screenshot").ok()?,
        "check" | "test" | "api" | "replay" => explain(cmd).ok()?,
        _ => String::new(),
    };
    Some(format!("{line}\n{more}").trim_end().to_string())
}

/// The project folder: the given one, or the nearest one upwards.
fn find_root(given: Option<PathBuf>) -> Result<PathBuf, String> {
    let from = given.clone().unwrap_or(".".into());
    let from = mote_script::project::real_path(&from).map_err(|e| format!("{}: {e}", from.display()))?;
    if given.is_some() {
        return if from.join("mote.toml").is_file() { Ok(from) } else { Err(format!("{} is not a Mote project: it has no mote.toml", from.display())) };
    }
    from.ancestors().find(|d| d.join("mote.toml").is_file()).map(Path::to_path_buf).ok_or_else(|| match projects_below(&from).as_slice() {
        [] => "no mote.toml here or above; change into a project, name it with --project <dir>, or make one with `mote new <dir>`".into(),
        found => format!("no mote.toml here or above. There are projects below: {}. Change into one, or add `--project {}`", found.join(", "), found[0]),
    })
}

/// Folders up to three levels down that hold a game, for whoever stands at the top of a repository.
fn projects_below(top: &Path) -> Vec<String> {
    let (mut found, mut todo) = (vec![], vec![(top.to_path_buf(), 0)]);
    while let Some((dir, depth)) = todo.pop() {
        if depth > 0 && dir.join("mote.toml").is_file() {
            found.push(dir.strip_prefix(top).unwrap_or(&dir).display().to_string());
        } else if depth < 3 {
            let below = std::fs::read_dir(&dir).into_iter().flatten().flatten().take(200);
            todo.extend(below.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "target" || n == "node_modules")).map(|p| (p, depth + 1)));
        }
    }
    found.sort();
    found.truncate(8);
    found
}

// ------------------------------------------------------------ mote do

fn list() -> String {
    let mut out = String::from("mote do <command> [values]     values: in the order of the parameters, or key=value\n");
    for (tool, about, _) in mcp::TOOLS {
        let all: Vec<_> = commands::commands().filter(|c| c.tool == *tool).collect();
        if all.is_empty() {
            continue;
        }
        out += &format!("\n{about}\n");
        for c in all {
            let ps: Vec<String> = c.params.iter().map(|p| if p.required() { format!("<{}>", p.name) } else { format!("[{}]", p.name) }).collect();
            out += &format!("  {} {}\n", c.name, ps.join(" "));
        }
    }
    out + "\
\nLists (exprs, show, args): every following word is one item, or a single word is the whole list as JSON:
  mote do eval tick Player.position          the same as  mote do eval '[\"tick\", \"Player.position\"]'
  mote do call Game.SetSpeed 3               the same as  mote do call Game SetSpeed '[3]'
  mote do global user_data.get '[\"music\", 7]'  the same as  mote do global user_data.get music 7
Arguments are JSON where they can be read as such, else text; an argument that is itself a list needs '[[1, 2]]'.
Texts are used as written, so quote a word with spaces once, for the shell.
\n`mote do help <command>` explains one."
}

fn explain(name: &str) -> Result<String, String> {
    let c = commands::find(name)?;
    let mut out = format!("{}: {}\n", c.name, c.about());
    for p in c.params {
        out += &format!("  {} ({}): {}\n", p.name, p.ty.replace('!', ", required"), p.doc);
    }
    Ok(out + &format!("example: {}", c.example))
}

/// Parameters from the command line.
fn params(cmd: &str, words: &[String]) -> Result<Json, String> {
    let c = commands::find(cmd)?;
    if let [w] = words {
        if let Ok(j @ Json::Object(_)) = serde_json::from_str(w) {
            return Ok(j);
        }
    }
    let changes = c.params.iter().any(|p| p.name == "changes");
    let value = |v: &str| serde_json::from_str(v).unwrap_or_else(|_| Json::from(v));
    let mut out = Map::new();
    let mut free = c.params.iter().filter(|p| p.kind() != "map");
    for (i, w) in words.iter().enumerate() {
        match w.split_once('=') {
            Some((k, v)) if c.params.iter().any(|p| p.name == k) => {
                let text = c.params.iter().any(|p| p.name == k && matches!(p.kind(), "string" | "strings"));
                // A text stays what was written, but a list may be given as JSON.
                let v = if text && !v.starts_with('[') { Json::from(v) } else { value(v) };
                out.insert(k.into(), v);
            }
            Some((k, v)) if changes && k.contains('.') => {
                out.insert(k.into(), value(v));
            }
            // `min=3`, but not `a == b` or `x = 3` in an expression.
            Some((k, v)) if !k.is_empty() && !v.starts_with('=') && k.chars().all(|c| c.is_ascii_lowercase() || c == '_') => return Err(format!("{cmd} has no parameter `{k}`. {}", c.usage())),
            _ => {
                let p = free.find(|p| !out.contains_key(p.name)).ok_or_else(|| format!("`{w}` does not belong to a parameter. {}", c.usage()))?;
                // `call Player.heal 5`: node and method in one word, as everywhere else.
                if let Some((n, m)) = w.rsplit_once('.').filter(|(n, m)| p.name == "node" && !n.is_empty() && !m.contains('/') && c.params.iter().any(|p| matches!(p.name, "method" | "signal"))) {
                    out.insert("node".into(), n.into());
                    out.insert(if c.params.iter().any(|p| p.name == "method") { "method" } else { "signal" }.into(), m.into());
                    continue;
                }
                if matches!(p.kind(), "strings" | "args") {
                    // Everything that follows without a name belongs to the list.
                    let rest: Vec<&String> = words[i..].iter().filter(|x| !x.split_once('=').is_some_and(|(k, _)| c.params.iter().any(|p| p.name == k))).collect();
                    out.insert(p.name.into(), match &rest[..] {
                        // One word may be the whole list; the table of commands decides.
                        [w] if p.kind() == "strings" => json!(w),
                        [w] => value(w),
                        l if p.kind() == "args" => l.iter().map(|w| value(w)).collect(),
                        l => json!(l),
                    });
                    for w in words {
                        if let Some((k, v)) = w.split_once('=').filter(|(k, _)| c.params.iter().any(|p| p.name == *k)) {
                            out.entry(k).or_insert(value(v));
                        }
                    }
                    break;
                }
                out.insert(p.name.into(), Json::from(w.as_str()));
            }
        }
    }
    Ok(out.into())
}

fn act(root: &Path, words: &[String]) -> Res {
    match words.first().map(String::as_str) {
        None | Some("--help") => {
            println!("{}", list());
            return Ok(());
        }
        Some("help") => {
            println!("{}", words.get(1).map_or_else(|| Ok(list()), |c| explain(c))?);
            return Ok(());
        }
        _ => {}
    }
    // `time op=rewind to=-60`, as replies and the MCP tools name it, is `rewind to=-60`.
    let mut words = words.to_vec();
    if let Some(i) = words.iter().position(|w| w.starts_with("op=")) {
        let op = words.remove(i);
        words[0] = mote_agent::mcp::resolve(&words[0], json!({"op": &op[3..]}))?.0.name.into();
    }
    let p = params(&words[0], &words[1..])?;
    commands::find(&words[0])?.args(p.clone())?;
    let mut c = background(root)?;
    let r = c.call(&words[0], &p).map_err(|e| e.unwrap_or("the game has closed while it worked on this".into()))?;
    print_reply(root, &words[0], &r)
}

fn print_reply(root: &Path, cmd: &str, r: &Reply) -> Res {
    let text = r.show();
    if !text.is_empty() {
        println!("{text}");
    }
    for (caption, png) in &r.images {
        let dir = root.join(".mote/shots");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // The last pictures stay; an agent may still want to look at them.
        let n = (0..50).find(|n| !dir.join(format!("{cmd}-{n}.png")).exists()).unwrap_or(0);
        let _ = std::fs::remove_file(dir.join(format!("{cmd}-{}.png", (n + 1) % 50)));
        let file = dir.join(format!("{cmd}-{n}.png"));
        std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("{} ({caption})", file.display());
    }
    Ok(())
}

/// The game that is running, or a new one without a window in the background.
fn background(root: &Path) -> Result<Client, String> {
    if let Some(c) = Client::connect(root) {
        return Ok(c);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let _ = std::fs::create_dir_all(root.join(".mote"));
    let log = root.join(".mote/host.log");
    let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let mut c = Command::new(exe);
    c.arg("host").arg("--project").arg(root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(file);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group, so that ending the caller's command does not end the game.
        c.process_group(0);
    }
    let mut child = c.spawn().map_err(|e| format!("the background game does not start: {e}"))?;
    loop {
        if let Some(c) = Client::connect(root) {
            return Ok(c);
        }
        if child.try_wait().is_ok_and(|s| s.is_some()) {
            return Err(std::fs::read_to_string(&log).unwrap_or_else(|e| e.to_string()));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// `mote host`: a game without a window that answers `mote do`, until it is not needed for half
/// an hour or another host has taken its place.
fn host(root: &Path) -> Res {
    let mut s = open(root)?;
    let mut server = Server::start_for(root, false)?;
    let mut looked = Instant::now();
    while server.last_used.elapsed() < Duration::from_secs(1800) {
        server.wait(Duration::from_millis(250));
        server.poll(&mut s);
        if looked.elapsed() > Duration::from_secs(1) {
            looked = Instant::now();
            if !server.current() {
                break;
            }
        }
    }
    Ok(())
}

fn stop(root: &Path) -> Res {
    match Client::connect(root) {
        Some(c) if c.live.window => Err("the game runs in a window; close that".into()),
        Some(_) => {
            // The host ends by itself when nothing names it any more.
            std::fs::remove_file(root.join(".mote/live.json")).map_err(|e| e.to_string())?;
            println!("stopped");
            Ok(())
        }
        None => {
            println!("no game is running");
            Ok(())
        }
    }
}

fn open(root: &Path) -> Result<Session, String> {
    mote_agent::packs::sync(root);
    let made = mote_agent::link::sync(root);
    Game::open(root, Options { store: mote_runtime::project_storage(root), ..Default::default() }).map(|mut g| {
        g.set_internet(root.join(".mote/net.key"));
        Session::new(g).opened_after(made)
    })
}

fn film(root: &Path, a: &[String]) -> Res {
    let (mut to, mut input, mut from, mut until, mut fps, mut width, mut look, mut file, mut scene) = (PathBuf::from("film.mp4"), None, 0.0, None, 60, 1920, None, None, None);
    let mut it = a.iter();
    while let Some(w) = it.next() {
        let mut next = || it.next().ok_or(format!("{w} needs a value"));
        let number = |s: &String| s.parse::<f64>().ok().filter(|v| *v >= 0.0).ok_or(format!("{w} needs a number, not `{s}`"));
        match w.as_str() {
            "-o" | "--out" => to = next()?.into(),
            "--input" => input = Some(next()?.clone()),
            "--scene" => scene = Some(next()?.clone()),
            "--from" => from = number(next()?)?,
            "--to" => until = Some(number(next()?)?),
            "--fps" => fps = number(next()?)? as u32,
            "--width" => width = number(next()?)?.clamp(16.0, 7680.0) as u32,
            "--look" => look = Some(PathBuf::from(next()?)),
            f if f.starts_with('-') => return Err(format!("unknown option `{f}`; there are -o --input --scene --from --to --fps --width --look")),
            f => file = Some(f.to_string()),
        }
    }
    mote_agent::packs::sync(root);
    mote_agent::link::sync(root);
    let find = |f: &str| [PathBuf::from(f), root.join(f), root.join("replays").join(f), root.join("replays").join(format!("{f}.replay")), root.join("playtests").join(f).join("replay.json")].into_iter().find(|p| p.is_file()).ok_or(format!("no recording `{f}`"));
    let replay = match (file, input) {
        (Some(_), Some(_)) => return Err("name a recording or give --input, not both".into()),
        (Some(f), None) => mote_agent::read_replay(&find(&f)?)?,
        (None, Some(i)) => mote_agent::film::play(root, &i, scene)?,
        (None, None) => {
            let mut c = Client::connect(root).ok_or("no game is running; name a recording, or give --input \"right 60; jump 4\"")?;
            c.call("replay", &json!({"action": "save", "file": ".film"})).map_err(|e| e.unwrap_or("the game has closed".into()))?;
            let f = root.join("replays/.film.replay");
            let r = mote_agent::read_replay(&f);
            let _ = std::fs::remove_file(f);
            r?
        }
    };
    let take = mote_agent::film::Take { replay, to, fps, width, from, until, look };
    let mut told = Instant::now();
    let text = mote_agent::film::film(root, &take, |n, all| {
        if told.elapsed() > Duration::from_secs(5) {
            told = Instant::now();
            eprintln!("{n} of {all} pictures");
        }
    })?;
    println!("{text}");
    Ok(())
}

/// Works on a folder that a player sent, too, without their project.
fn transcribe(root: Option<PathBuf>, a: &[String]) -> Res {
    use mote_agent::playtest::speech;
    let mut name = "last";
    for w in a {
        match w.as_str() {
            "--get" => {
                println!("{}", speech::get()?);
                if a.len() == 1 {
                    return Ok(());
                }
            }
            f if f.starts_with('-') => return Err(format!("unknown option `{f}`; there is --get")),
            n => name = n,
        }
    }
    let dir = speech::session(root.as_deref(), name)?;
    println!("{}", speech::transcribe(&dir)?);
    Ok(())
}

/// Works outside of projects too, because packs are there for all of them.
fn packs(root: Option<PathBuf>, a: &[String]) -> Res {
    mote_packs::make_user_folder()?;
    let filter = a.join(" ");
    let text = match root {
        Some(r) => once(&r, "packs", json!({"filter": filter}))?.show(),
        None => mote_agent::packs::list(&mote_packs::installed(), &filter),
    };
    println!("{text}");
    Ok(())
}

/// Run a command in the game that is running, or in one just for this.
fn once(root: &Path, cmd: &str, p: Json) -> Result<Reply, String> {
    match Client::connect(root) {
        Some(mut c) => c.call(cmd, &p).map_err(|e| e.unwrap_or("the game has closed while it worked on this".into())),
        None => open(root)?.handle(cmd, p),
    }
}

fn check(root: &Path, a: &[String]) -> Res {
    let r = once(root, "check", json!({"json": true}))?;
    let list = r.body.as_array().cloned().unwrap_or_default();
    let errors = list.iter().filter(|p| p["level"] == "error").count();
    if a.iter().any(|a| a == "--json") {
        println!("{}", serde_json::to_string_pretty(&list).unwrap());
    } else {
        for p in &list {
            println!("{}:{}: {}: {}", p["file"].as_str().unwrap_or(""), p["line"], p["level"].as_str().unwrap_or(""), p["message"].as_str().unwrap_or(""));
        }
        println!("{errors} errors, {} warnings", list.len() - errors);
    }
    if errors > 0 { Err(String::new()) } else { Ok(()) }
}

fn slim(a: &[String]) -> Res {
    mote_import::slim::command(a)?.iter().for_each(|l| println!("{l}"));
    Ok(())
}

fn test(root: &Path, a: &[String]) -> Res {
    let update = a.iter().any(|a| a == "--update");
    let filter = a.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    println!("{}", once(root, "test", json!({"filter": filter, "update": update}))?.show());
    Ok(())
}

fn shot(root: &Path, a: &[String]) -> Res {
    let mut a = a.to_vec();
    let out = match a.iter().position(|a| a == "-o") {
        Some(i) if i + 1 < a.len() => {
            a.remove(i);
            PathBuf::from(a.remove(i))
        }
        _ => root.join(".mote/shots/shot.png"),
    };
    let r = once(root, "screenshot", params("screenshot", &a)?)?;
    let (caption, png) = r.images.first().ok_or("no picture")?;
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(&out, png).map_err(|e| format!("{}: {e}", out.display()))?;
    let text = r.show();
    if !text.is_empty() {
        println!("{text}");
    }
    println!("{} ({caption})", out.display());
    Ok(())
}

fn replay(root: &Path, a: &[String]) -> Res {
    let [action, file] = a else { return Err("mote replay save|load|verify <file>".into()) };
    let p = json!({"action": action, "file": file});
    // Saving and loading only make sense in a game that stays.
    let r = if action == "verify" { once(root, "replay", p)? } else { background(root)?.call("replay", &p).map_err(|e| e.unwrap_or("the game has closed".into()))? };
    println!("{}", r.show());
    Ok(())
}

fn api(a: &[String]) -> Res {
    let c = commands::find("api")?;
    let named = a.iter().any(|w| w.split_once('=').is_some_and(|(k, _)| c.params.iter().any(|p| p.name == k)));
    let p = match a {
        _ if named => params("api", a)?,
        [] => json!({}),
        words => json!({"name": words.join(" ")}),
    };
    println!("{}", mote_agent::api::lookup(&c.args(p)?, &[])?.show());
    Ok(())
}

fn build(root: &Path) -> Res {
    let start = Instant::now();
    if !mote_runtime::assets::DirAssets(root.into()).scan().keys().any(|f| f.ends_with(".cs")) {
        println!("no C# scripts in this project");
        return Ok(());
    }
    let r = mote_script::project::build(root)?;
    for d in &r.diagnostics {
        println!("{}:{}:{}: {} {}: {}", d.file, d.line, d.column, if d.error { "error" } else { "warning" }, d.code, d.message);
    }
    if !r.ok {
        return Err("the scripts do not compile".into());
    }
    println!("built {} in {:.1} s", r.assembly.display(), start.elapsed().as_secs_f64());
    Ok(())
}

// ------------------------------------------------------------ mote mcp

/// Where MCP calls go: to a game that runs already, or to one of this process.
struct Agent {
    root: Option<PathBuf>,
    client: Option<Client>,
    own: Option<(Session, Server)>,
    /// Told with the next answer.
    news: String,
}

impl Agent {
    fn call(&mut self, cmd: &str, p: Json) -> Result<Reply, String> {
        let r = self.answer(cmd, p);
        let news = std::mem::take(&mut self.news);
        if news.is_empty() {
            return r;
        }
        r.map(|mut r| {
            r.body = format!("{news}\n\n{}", r.show()).into();
            r
        }).map_err(|e| format!("{news}\n\n{e}"))
    }

    fn answer(&mut self, cmd: &str, p: Json) -> Result<Reply, String> {
        let c = commands::find(cmd)?;
        let Some(root) = self.root.clone() else {
            // The reference needs no project.
            return if cmd == "api" { mote_agent::api::lookup(&c.args(p)?, &[]) } else { Err("this folder is not a Mote project: it has no mote.toml. Make one with `mote new <dir>` and start `mote mcp <dir>` there".into()) };
        };
        c.args(p.clone())?;
        if self.client.as_ref().is_some_and(|c| !c.current(&root)) {
            self.client = None;
        }
        if self.client.is_none() && !self.own.as_ref().is_some_and(|o| o.1.current()) {
            self.client = Client::connect(&root);
            if let Some(c) = &self.client {
                if self.own.take().is_some() || c.live.window {
                    self.news = format!("(now connected to the game {}; its state is not the one from before)", if c.live.window { "in the window" } else { "of another program" });
                }
            }
        }
        if let Some(c) = &mut self.client {
            match c.call(cmd, &p) {
                Ok(r) => return Ok(r),
                Err(Some(e)) => return Err(e),
                Err(None) => {
                    self.client = None;
                    self.news = "(the game that was running has closed; this is a new one without a window, from its start)".into();
                }
            }
        }
        if self.own.is_none() {
            let s = open(&root)?;
            self.own = Some((s, Server::start_for(&root, false)?));
        }
        self.own.as_mut().unwrap().0.handle(cmd, p)
    }

    /// Others may use the game of this process too.
    fn poll(&mut self) {
        if let Some((s, server)) = &mut self.own {
            server.poll(s);
        }
    }
}

fn serve_mcp(dir: PathBuf) -> Res {
    let root = find_root(Some(dir.clone())).ok().or_else(|| mote_script::project::real_path(&dir).ok()?.ancestors().find(|d| d.join("mote.toml").is_file()).map(Path::to_path_buf));
    let mut agent = Agent { root, client: None, own: None, news: String::new() };
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().split(b'\n') {
            let Ok(l) = l else { return };
            if !l.iter().all(u8::is_ascii_whitespace) && tx.send(l).is_err() {
                return;
            }
        }
    });
    loop {
        let line = match lines.recv_timeout(Duration::from_millis(20)) {
            Ok(l) => l,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                agent.poll();
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        };
        let answer = match serde_json::from_slice::<Json>(&line) {
            Ok(m) => mcp::handle(&m, None, &mut |cmd, p| agent.call(cmd, p)),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("Parse error: {e}")}})),
        };
        if let Some(a) = answer {
            let mut out = std::io::stdout().lock();
            if writeln!(out, "{a}").and_then(|()| out.flush()).is_err() {
                return Ok(());
            }
        }
    }
}

// ------------------------------------------------------------ mote new

macro_rules! files {
    ($t:literal: $($f:literal),*) => { &[$(($f, include_bytes!(concat!("../templates/", $t, "/", $f)))),*] };
}
type Files = &'static [(&'static str, &'static [u8])];

const COMMON: Files = files!["common": "CLAUDE.md", "gitignore"];
const TEMPLATES: &[(&str, Files)] = &[
    ("2d", files!["2d": "mote.toml", "main.scene", "player.scene", "coin.scene", "scripts/Player.cs", "scripts/Coin.cs", "scripts/Main.cs", "ui/hud.html", "ui/hud.css", "tests/play.test"]),
    ("3d", files!["3d": "mote.toml", "main.scene", "gem.scene", "scripts/Player.cs", "scripts/Gem.cs", "scripts/Main.cs", "ui/hud.html", "ui/hud.css", "tests/play.test"]),
    ("ui", files!["ui": "mote.toml", "main.scene", "scripts/Menu.cs", "ui/menu.html", "ui/menu.css", "tests/menu.test"]),
    ("empty", files!["empty": "mote.toml", "main.scene", "scripts/Main.cs", "tests/start.test"]),
];

fn new(a: &[String]) -> Res {
    let mut a = a.to_vec();
    let mut template = "2d".to_string();
    if let Some(i) = a.iter().position(|x| x == "--template" || x == "-t") {
        a.remove(i);
        template = if i < a.len() { a.remove(i) } else { String::new() };
    }
    let names: Vec<&str> = TEMPLATES.iter().map(|t| t.0).collect();
    let [dir] = &a[..] else { return Err(format!("mote new <dir> [--template {}]", names.join("|"))) };
    let files = TEMPLATES.iter().find(|t| t.0 == template).ok_or_else(|| format!("no template `{template}`; there are {}", names.join(", ")))?.1;
    let dir = Path::new(dir);
    if std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some()) {
        return Err(format!("{} exists and is not empty", dir.display()));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let dir = mote_script::project::real_path(&dir).map_err(|e| e.to_string())?;
    let title = dir.file_name().unwrap_or_default().to_string_lossy().replace(['-', '_'], " ").replace(['"', '\\'], "");
    let id: String = title.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    let write = |f: &str, data: &[u8]| {
        let p = dir.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).and_then(|()| std::fs::write(&p, data)).map_err(|e| format!("{}: {e}", p.display()))
    };
    for (f, data) in COMMON.iter().chain(files) {
        let text = String::from_utf8_lossy(data).replace("{TITLE}", &title).replace("{ID}", if id.is_empty() { "game" } else { &id });
        write(if *f == "gitignore" { ".gitignore" } else { f }, text.as_bytes())?;
    }
    // The first build would write it, as a new file that nobody asked for in the middle of some other work.
    if files.iter().any(|(f, _)| f.ends_with(".cs")) {
        write("Game.csproj", include_bytes!("../../../csharp/template/Game.csproj"))?;
    }
    let me = std::env::current_exe().ok();
    let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(if cfg!(windows) { "mote.exe" } else { "mote" }).is_file()));
    let command = if on_path { "mote".into() } else { me.map_or("mote".into(), |m| m.to_string_lossy().into_owned()) };
    let config = json!({"mcpServers": {"mote": {"command": command, "args": ["mcp", "."]}}});
    write(".mcp.json", (serde_json::to_string_pretty(&config).unwrap() + "\n").as_bytes())?;
    println!("made {} from the {template} template\n\n  cd {}\n  mote test        its tests\n  mote play        in a window\n  claude           works on it through .mcp.json; CLAUDE.md tells how", dir.display(), a[0]);
    if mote_script::project::dotnet_root().is_none() {
        println!("\nC# scripts need the .NET SDK, which is missing here; `mote doctor` tells more.");
    }
    Ok(())
}

// ------------------------------------------------------------ window and releases

#[cfg(feature = "player")]
fn play(root: &Path, a: &[String]) -> Res {
    let mut o = mote_player::PlayOptions::default();
    let mut chat = true;
    let (mut record, mut mic) = (false, true);
    let mut it = a.iter();
    while let Some(w) = it.next() {
        match w.as_str() {
            "--no-chat" => chat = false,
            "--playtest" => o.playtest = Some(Default::default()),
            "--mute" => o.mute = true,
            "--record" => record = true,
            "--no-mic" => mic = false,
            "--fullscreen" => o.fullscreen = Some(true),
            "--size" => {
                let v = it.next().and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                o.size = Some(v.ok_or("write it as `--size 1280x720`")?);
            }
            f if f.starts_with('-') => return Err(format!("unknown option `{f}`; there are --record --no-mic --playtest --no-chat --mute --fullscreen --size WxH")),
            s => o.scene = Some(s.into()),
        }
    }
    if record {
        let p = o.playtest.get_or_insert_with(|| mote_agent::playtest::PlaytestOptions { quiet: true, ..Default::default() });
        (p.record, p.mic) = (true, mic);
        println!("This test is recorded into playtests/: your actions{}.", if mic { " and your voice (F10 switches the microphone)" } else { "" });
    }
    if chat && o.playtest.is_none() {
        o.playtest = mote_agent::playtest::PlaytestOptions::chat(root);
        if o.playtest.is_some() {
            println!("F1 in the game opens a chat with Claude; `--no-chat` leaves it out");
        }
    }
    mote_agent::packs::sync(root);
    mote_agent::link::sync(root);
    mote_player::run(root, o)
}

#[cfg(feature = "player")]
fn export(project: Option<PathBuf>, a: &[String]) -> Res {
    let mut a = a.to_vec();
    if let Some(p) = project {
        a.insert(0, p.to_string_lossy().into_owned());
    }
    println!("{}", mote_player::export::command(&a)?.trim_end());
    Ok(())
}

#[cfg(feature = "player")]
fn updates(done: Result<String, String>) -> Res {
    println!("{}", done?.trim_end());
    Ok(())
}
#[cfg(feature = "player")]
fn compare(a: &[String]) -> Res {
    updates(mote_player::export::compare_command(a))
}
#[cfg(feature = "player")]
fn publish(a: &[String]) -> Res {
    updates(mote_player::export::publish_command(a))
}
#[cfg(feature = "player")]
fn update(a: &[String]) -> Res {
    updates(mote_player::export::update_command(a))
}

#[cfg(not(feature = "player"))]
fn compare(_: &[String]) -> Res {
    export(None, &[])
}
#[cfg(not(feature = "player"))]
fn publish(_: &[String]) -> Res {
    export(None, &[])
}
#[cfg(not(feature = "player"))]
fn update(_: &[String]) -> Res {
    export(None, &[])
}

#[cfg(not(feature = "player"))]
fn play(_: &Path, _: &[String]) -> Res {
    Err("this `mote` was built without windows (feature `player`)".into())
}
#[cfg(not(feature = "player"))]
fn export(_: Option<PathBuf>, _: &[String]) -> Res {
    Err("this `mote` was built without exports (feature `player`)".into())
}

// ------------------------------------------------------------ mote doctor

/// What `mote doctor` thinks of one part.
enum Found {
    Ok(String),
    /// Games do not work properly without it.
    Missing(String),
    /// Only one feature needs it, which the text names.
    Optional(String),
}

fn doctor(project: Option<PathBuf>) -> Res {
    use Found::{Missing, Optional};
    let mut bad = 0;
    let mut say = |what: &str, f: Found| {
        let (mark, text) = match f {
            Found::Ok(t) => ("ok      ", t),
            Missing(t) => {
                bad += 1;
                ("MISSING ", t)
            }
            Optional(t) => ("optional", t),
        };
        println!("{mark} {what}: {text}");
    };
    let run = |program: &Path, args: &[&str]| -> Option<String> {
        let o = Command::new(program).args(args).stdin(Stdio::null()).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    println!("system   {} {}\n", std::env::consts::OS, std::env::consts::ARCH);
    let dotnet = mote_script::project::dotnet_root().map(|d| d.join(if cfg!(windows) { "dotnet.exe" } else { "dotnet" }));
    let sdk = dotnet.as_ref().and_then(|d| run(d, &["--list-sdks"])).unwrap_or_default();
    let ten = sdk.lines().any(|l| l.split('.').next().and_then(|v| v.parse::<u32>().ok()).is_some_and(|v| v >= 10));
    let get = if cfg!(windows) { "run `winget install Microsoft.DotNet.SDK.10`" } else if cfg!(target_os = "macos") { "run `brew install --cask dotnet-sdk`" } else { "on Ubuntu run `sudo apt install dotnet-sdk-10.0`" };
    // The list is only folders; this starts the SDK, which an incomplete installation cannot. Outside of projects,
    // because a global.json may ask for another version.
    let starts = dotnet.as_ref().is_some_and(|d| Command::new(d).arg("--version").current_dir(std::env::temp_dir()).stdin(Stdio::null()).output().is_ok_and(|o| o.status.success()));
    say("C# scripts", if ten && !starts {
        Missing("the .NET SDK is here but does not start; run `dotnet --version` to see why, and install it again from https://dotnet.microsoft.com/download".into())
    } else if ten {
        Found::Ok(format!(".NET SDK {}", sdk.lines().last().unwrap_or("").split(' ').next().unwrap_or("")))
    } else {
        let have = if dotnet.is_none() { "" } else if sdk.is_empty() { "there is a .NET here, but without its SDK; " } else { "the .NET SDK here is older than 10; " };
        Missing(format!("{have}{get}, or get the .NET 10 SDK from https://dotnet.microsoft.com/download. If you have it, set DOTNET_ROOT to its folder. Every template needs it"))
    });
    say("engine's C# files", match mote_script::project::csharp_dir() {
        Ok(d) => Found::Ok(d.display().to_string()),
        Err(e) => Missing(format!("{e}. It is in the cloned repository, so keep that where it was when you installed, or install again")),
    });
    say("pictures", match mote_render::Renderer::new_headless(64, 64) {
        Ok(r) => Found::Ok(r.adapter()),
        Err(e) => Missing(format!("{e}. Install a graphics driver, or on servers a software one such as mesa-vulkan-drivers (lavapipe)")),
    });
    say("Claude while playing", match mote_agent::playtest::claude::find().and_then(|c| run(&c, &["--version"])) {
        Some(v) => Found::Ok(v),
        None => Optional("the `claude` program is not on PATH; see https://claude.com/claude-code. Without it `mote play` has no chat, and `--playtest` only takes notes".into()),
    });
    let cargo = run(Path::new("cargo"), &["--version"]);
    say("releases for this system", match &cargo {
        Some(v) => Found::Ok(v.clone()),
        None => Optional("`mote export` builds players with Rust, but `cargo` is not on PATH; see https://rustup.rs".into()),
    });
    if cargo.is_some() {
        let targets = run(Path::new("rustup"), &["target", "list", "--installed"]);
        say("releases for the web", match targets {
            Some(t) if !t.contains("wasm32-unknown-unknown") => Optional("run `rustup target add wasm32-unknown-unknown`; needed for `mote export web`".into()),
            Some(_) => Found::Ok("wasm32-unknown-unknown".into()),
            None => Optional("cannot tell, because `rustup` is not on PATH; `mote export web` needs Rust's target wasm32-unknown-unknown".into()),
        });
    }
    let work = dotnet.as_ref().and_then(|d| run(d, &["workload", "list"])).unwrap_or_default();
    say("faster scripts on the web", if work.contains("wasm-tools") { Found::Ok("workload wasm-tools".into()) } else { Optional("run `dotnet workload install wasm-tools`; only needed for `mote export web --aot`".into()) });
    if let Ok(root) = find_root(project) {
        println!("\nproject  {}", root.display());
        if !root.join(".mcp.json").is_file() {
            println!("hint     no .mcp.json; an agent started here does not get the mote tools. `mote new` shows what it contains");
        }
        if let Some(c) = Client::connect(&root) {
            println!("running  a game {} answers at {}", if c.live.window { "in a window" } else { "without a window" }, c.live.url);
        }
    }
    if bad > 0 {
        return Err(format!("\n{bad} missing"));
    }
    println!("\nready; what is optional can wait until you need it");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &[&str]) -> Json {
        let words: Vec<String> = line[1..].iter().map(|s| s.to_string()).collect();
        Json::Object(commands::find(line[0]).unwrap().args(params(line[0], &words).unwrap()).unwrap().0)
    }

    #[test]
    fn lists_are_read_by_one_rule() {
        assert_eq!(read(&["global", "user_data.get", "[\"music\",7]"])["args"], json!(["music", 7]));
        assert_eq!(read(&["global", "user_data.get", "music", "7"])["args"], json!(["music", 7]));
        assert_eq!(read(&["global", "user_data.get", "args=[\"music\",7]"])["args"], json!(["music", 7]));
        for line in [&["call", "Game", "SetSpeed", "3"][..], &["call", "Game.SetSpeed", "3"], &["call", "Game", "SetSpeed", "[3]"], &["call", "Game", "SetSpeed", "args=3"]] {
            assert_eq!(read(line), json!({"node": "Game", "method": "SetSpeed", "args": [3]}));
        }
        assert_eq!(read(&["call", "Game", "Say", "hello there"])["args"], json!(["hello there"]));
        assert_eq!(read(&["call", "Game", "Go", "[[1,2]]"])["args"], json!([[1, 2]]));
        assert_eq!(read(&["call", "Game", "Go", "[1,2]", "3"])["args"], json!([[1, 2], 3]));
        assert_eq!(read(&["eval", "[\"a\",\"b\"]"])["exprs"], json!(["a", "b"]));
        assert_eq!(read(&["eval", "a", "b"])["exprs"], json!(["a", "b"]));
        assert_eq!(read(&["eval", "[1, 2]"])["exprs"], json!(["[1, 2]"]));
        assert_eq!(read(&["emit", "Coin.collected"]), json!({"node": "Coin", "signal": "collected"}));
    }
}
