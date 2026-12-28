//! `mote export`.

use super::*;
use std::time::Instant;

pub const HELP: &str = "\
mote export [project] <target> [options]    build a release

  target          web, windows, macos, linux, or host for this system
  --out <dir>     where to put it (default <project>/dist/<target>); replaced each time
  --archive       also one .zip or .tar.gz with everything, next to the folder
  --verify [rec]  start the release, let it play a recording and compare with the project;
                  without a recording every action of mote.toml is pressed once
  --record <f>    with --verify: keep the recording and its fingerprints in this file
  --serve         web: then show it to the browsers of this computer, until Control+C
  --aot           web: compile scripts to wasm code; faster scripts, larger download
  --dev           for developers, not for players: web keeps window.mote for agents, the others are
                  like `mote play` on a computer without the engine (docs/PLAYTEST.md)
  --recorded      with --dev: every start is a recorded test, with actions, voice and questions at the end
  --test          windows, macos, linux: for testers. F7 shows pictures a second and where the time goes,
                  F8 writes a report, errors are shown (docs/MEASURING.md)
  --talk          web: on claude.ai the page's owner can talk to Claude while playing (docs/PLAYTEST.md)
  --force         go on although the project has errors
  --player <p>    use this mote-game program, or for the web this folder
  --scripts <p>   use these compiled scripts, for systems other than this one

mote export [project] --ci                  write a GitHub workflow that builds all targets
mote export [project] --check-console       what a console port of this game would run into
";

/// Run the command; the result is what to print.
pub fn command(args: &[String]) -> Result<String, String> {
    let mut o = ExportOptions::default();
    let (mut root, mut target, mut out, mut verify, mut recording, mut record, mut mode) = (None, None, None, false, None, None, "");
    let mut serve = false;
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        let mut path = |name: &str| it.next().map(PathBuf::from).ok_or_else(|| format!("{name} needs a path"));
        match a.as_str() {
            "--help" | "-h" => return Ok(HELP.into()),
            "--out" => out = Some(path("--out")?),
            "--player" => o.player = Some(path("--player")?),
            "--scripts" => o.scripts = Some(path("--scripts")?),
            "--record" => record = Some(path("--record")?),
            "--archive" => o.archive = true,
            "--serve" => serve = true,
            "--aot" => o.aot = true,
            "--dev" => o.dev = true,
            "--recorded" => o.recorded = true,
            "--test" => o.test = true,
            "--talk" => o.talk = true,
            "--force" => o.force = true,
            "--ci" => mode = "ci",
            "--check-console" => mode = "console",
            "--verify" => {
                verify = true;
                recording = it.next_if(|n| n.ends_with(".json") || n.ends_with(".replay")).map(PathBuf::from);
            }
            t if TARGETS.contains(&t) || ["host", "console", "android", "ios"].contains(&t) => target = Some(t.to_string()),
            f if f.starts_with('-') => return Err(format!("unknown option `{f}`\n\n{HELP}")),
            p if root.is_none() && Path::new(p).is_dir() => root = Some(PathBuf::from(p)),
            p => return Err(format!("`{p}` is neither a project folder nor a target\n\n{HELP}")),
        }
    }
    let root = root.unwrap_or_else(|| ".".into());
    match mode {
        "ci" => {
            let (file, text) = workflow(&root)?;
            std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
            std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
            return Ok(format!("wrote {}\nCommit it, then start it under Actions, or push a tag such as v1.0.0.\n", file.display()));
        }
        "console" => {
            let r = console_check(&root, 1200)?;
            let mut t = if r.problems.is_empty() { "ready as far as can be checked here; docs/PLATFORMS.md says what a port consists of\n".to_string() } else { format!("{} problems\n", r.problems.len()) };
            r.problems.iter().for_each(|p| t += &format!("- {p}\n"));
            r.notes.iter().for_each(|p| t += &format!("note: {p}\n"));
            if let Some(m) = r.memory {
                t += &format!("memory over {} ticks: pack {} MB, engine at most {} MB ({} MB at half time, {} MB at the end), process with .NET {} MB; graphics not included\n", m.ticks, m.pack, m.engine_peak, m.engine_halfway, m.engine_end, m.process_peak);
            }
            return if r.problems.is_empty() { Ok(t) } else { Err(t) };
        }
        _ => {}
    }
    let target = target.ok_or_else(|| format!("name a target: {} or host\n\n{HELP}", TARGETS.join(", ")))?;
    let target = if target == "host" { host().to_string() } else { target };
    if serve && target != "web" {
        return Err("--serve is for `mote export web`".into());
    }
    let out = out.unwrap_or_else(|| root.join("dist").join(&target));
    let r = export(&root, &target, &out, &o)?;
    let mb = |b: u64| format!("{:.1} MB", b as f64 / 1048576.0);
    let mut t = format!("{} in {} ({} files, {}{}, {:.0} s)\n", r.target, r.dir.display(), r.files.len(), mb(r.bytes), if r.compressed > 0 { format!(", {} compressed", mb(r.compressed)) } else { String::new() }, r.seconds);
    if let Some(a) = &r.archive {
        t += &format!("archive {}\n", a.display());
    }
    r.notes.iter().for_each(|n| t += &format!("note: {n}\n"));
    if verify {
        let start = Instant::now();
        let replay = match &recording {
            Some(f) => serde_json::from_str(&std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?).map_err(|e| format!("{} is not a recording: {e}", f.display()))?,
            None => reference(&root, &exercise(&root, 600)?, 600)?,
        };
        if let Some(f) = &record {
            std::fs::write(f, serde_json::to_string(&replay).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", f.display()))?;
        }
        let picture = out.with_file_name(format!("{target}.png"));
        let v = super::verify(&out, &replay, Some(&root), Some(&picture)).map_err(|e| format!("{t}CHECK FAILED: {e}"))?;
        t += &format!("checked: {} ticks played as in the project ({} fingerprints equal) on {}; tick {} ms, frame {} ms; last picture {} ({:.0} s)\n", v.ticks, v.hashes.len(), v.adapter, v.tick_ms, v.draw_ms, picture.display(), start.elapsed().as_secs_f64());
    }
    if serve {
        let host = super::verify::WebHost::start(&out, Default::default())?;
        println!("{t}play it at {}  (Control+C ends this)", host.url);
        loop {
            std::thread::park();
        }
    }
    if target == "web" {
        t += "browsers do not run it from the disk; `mote export web --serve` shows it here\n";
    }
    Ok(t)
}
