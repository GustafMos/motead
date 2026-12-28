//! Making releases: `export` builds one target, `verify` starts the result and compares it with
//! the project, `ci` writes a workflow that does both on every system, `console_check` tells
//! what stands between a game and a console port.

mod bundle;
mod ci;
mod command;
mod compare;
mod console;
mod licenses;
mod player;
mod updates;
mod verify;

pub use ci::workflow;
pub use command::{command, HELP};
pub use compare::{amount, compare, Cause, Comparison};
pub use console::{console_check, console_main, ConsoleReport, Memory};
pub use player::{player, web_player};
pub use updates::{compare_command, publish_command, update_command};
pub use verify::{exercise, in_browser, reference, verify, WebHost};

use mote_core::{AssetSource, Settings};
use mote_runtime::assets::DirAssets;
use mote_runtime::packs::Content;
use mote_script::project;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const TARGETS: [&str; 4] = ["web", "windows", "macos", "linux"];

#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Player to use: a `mote-game` program, or a folder made by [`web_player`]. Without it the
    /// one that came with the engine is used, or one is built from the engine's source.
    pub player: Option<PathBuf>,
    /// Compiled scripts to use. Needed for macOS on another system, and smaller for Windows, because
    /// .NET compiles machine code only for the system it runs on.
    pub scripts: Option<PathBuf>,
    /// Web: compile scripts to wasm code. Several times faster scripts, larger download.
    pub aot: bool,
    /// For developers, never for players. Web: keep `window.mote` for agents. Windows, macOS and Linux: the project as open
    /// files, with the chat, the agent server and hot reload of `mote play`, on computers without the engine and the SDK.
    pub dev: bool,
    /// With `dev`: every start of the release is a recorded test.
    pub recorded: bool,
    /// Windows, macOS and Linux: a release for testers. It shows its speed and errors, and writes reports
    /// (docs/MEASURING.md); otherwise it is one for players.
    pub test: bool,
    /// Web: on claude.ai, the owner of the page can talk to Claude while playing.
    pub talk: bool,
    /// Also write one archive with everything.
    pub archive: bool,
    /// Go on although `check` finds errors in the project (it runs with the feature `tools`).
    pub force: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub target: String,
    pub dir: PathBuf,
    pub archive: Option<PathBuf>,
    /// Files of the release with their size in bytes.
    pub files: BTreeMap<String, u64>,
    pub bytes: u64,
    /// Size of the archive, or for the web what a visitor downloads when the host compresses.
    pub compressed: u64,
    pub notes: Vec<String>,
    pub seconds: f64,
}

/// `linux`, `windows` or `macos`: where this runs.
pub fn host() -> &'static str {
    if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" }
}

/// What every target needs to know.
struct Job<'a> {
    root: &'a Path,
    out: &'a Path,
    settings: Settings,
    /// Name for files: letters, digits and dashes.
    slug: String,
    options: &'a ExportOptions,
    notes: Vec<String>,
}

/// Build a release of the project in `root` into the folder `out`, which is replaced.
/// `target` is one of [`TARGETS`] or `host`.
pub fn export(root: &Path, target: &str, out: &Path, options: &ExportOptions) -> Result<Report, String> {
    let start = std::time::Instant::now();
    let target = if target == "host" { host() } else { target };
    if !TARGETS.contains(&target) {
        return Err(match target {
            "console" => "consoles need the maker's development kit; `mote export --check-console` tells whether the game is ready, docs/PLATFORMS.md what a port consists of".into(),
            "android" | "ios" => format!("{target} is not supported. The web export runs in mobile browsers"),
            _ => format!("unknown target `{target}`; use {} or host", TARGETS.join(", ")),
        });
    }
    let root = &mote_script::project::real_path(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let settings = read_settings(root)?;
    let has_scripts = has_scripts(root)?;
    if has_scripts && !["web", "windows", host()].contains(&target) && options.scripts.is_none() {
        let script = if target == "macos" { "scripts.dylib" } else { "scripts.so" };
        return Err(format!(
            "this game has C# scripts, and .NET compiles them to machine code only on the system they are for. Either run `mote export {target}` on {target}, or let \
             GitHub build all systems: `mote export --ci` writes the workflow. If you already have a {script} from there, pass it as the scripts option."
        ));
    }
    #[cfg(feature = "tools")]
    mote_agent::packs::sync(root);
    #[cfg(feature = "tools")]
    mote_agent::link::sync(root);
    for m in mote_import::sync_now(root) {
        match m.result {
            Ok(t) => eprintln!("{}: {t}", m.model),
            Err(e) => eprintln!("{}: {e}", m.model),
        }
    }
    #[cfg(feature = "tools")]
    if !options.force {
        gate(root)?;
    }
    let before = prepare_out(root, out)?;
    let mut job = Job { root, out, slug: slug(&settings.name), settings, options, notes: vec![] };
    if target == "web" { bundle::web(&mut job, has_scripts)? } else { bundle::desktop(&mut job, target, has_scripts)? }
    std::fs::write(out.join(licenses::FILE), licenses::text(root, &job.settings, has_scripts, has_scripts && options.dev && target != "web")).map_err(|e| format!("{}: {e}", out.display()))?;

    let mut report = Report { target: target.into(), dir: out.into(), notes: job.notes, ..Default::default() };
    list(out, "", &mut report.files);
    report.bytes = report.files.values().sum();
    if let Some(b) = &before {
        // Whoever releases often sees at once when something makes the update large. No reason to fail.
        if let Ok(c) = compare(&b.0, out) {
            report.notes.insert(0, format!("update from the release that was here before: {}", c.short()));
        }
    }
    if options.archive || target == "web" {
        let name = format!("{}-{}-{target}", job.slug, slug(&job.settings.version.replace('.', "-")).replace('-', "."));
        // Archives of Unix systems keep the mark that makes a file a program.
        let file = out.with_file_name(format!("{name}{}", if target == "linux" { ".tar.gz" } else { ".zip" }));
        report.compressed = bundle::archive(out, &file, &name, target == "web")?;
        if options.archive {
            report.archive = Some(file);
        } else {
            let _ = std::fs::remove_file(file);
        }
    }
    report.seconds = start.elapsed().as_secs_f64();
    Ok(report)
}

/// A project with errors is not released by accident.
#[cfg(feature = "tools")]
fn gate(root: &Path) -> Result<(), String> {
    let game = mote_runtime::Game::open(root, mote_runtime::Options::default())?;
    let problems = mote_agent::check::project(&mut mote_agent::Session::new(game))?;
    let errors: Vec<String> = problems.iter().filter(|p| p.level == "error").map(ToString::to_string).collect();
    if errors.is_empty() {
        return Ok(());
    }
    let more = errors.len().saturating_sub(20);
    Err(format!("the project has errors; correct them, or export with --force:\n{}{}", errors[..errors.len() - more].join("\n"), if more > 0 { format!("\nand {more} more") } else { String::new() }))
}

fn read_settings(root: &Path) -> Result<Settings, String> {
    let file = root.join("mote.toml");
    Settings::parse(&std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?)
}

fn has_scripts(root: &Path) -> Result<bool, String> {
    Ok(DirAssets(root.into()).scan().keys().any(|f| f.ends_with(".cs")))
}

/// The release that was in a folder before, set aside to compare. It goes when this is dropped.
#[derive(Debug)]
struct Before(PathBuf);
impl Drop for Before {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Above this many bytes a second copy of a release takes too much room and time without being asked for.
const COMPARED: u64 = 4 << 30;

/// An empty folder. Only one that an earlier export made is ever emptied.
fn prepare_out(root: &Path, out: &Path) -> Result<Option<Before>, String> {
    const MARK: &str = ".mote-export";
    let err = |e: std::io::Error| format!("{}: {e}", out.display());
    let mut before = None;
    if out.exists() {
        let full = mote_script::project::real_path(out).map_err(err)?;
        if root.starts_with(&full) {
            return Err(format!("{} contains the project itself; choose another output folder", out.display()));
        }
        let mark = full.with_file_name(format!("{MARK}-{}", full.file_name().unwrap_or_default().to_string_lossy()));
        let empty = std::fs::read_dir(&full).map_err(err)?.next().is_none();
        if !empty && !mark.is_file() {
            return Err(format!("{} is not empty and was not made by an export; delete it or choose another output folder", out.display()));
        }
        let mut there = BTreeMap::new();
        list(&full, "", &mut there);
        let aside = mark.with_extension("before");
        if !empty && there.values().sum::<u64>() <= COMPARED {
            // Left over from an export that was stopped.
            let _ = std::fs::remove_dir_all(&aside);
            before = std::fs::rename(&full, &aside).ok().map(|()| Before(aside));
        }
        if before.is_none() {
            std::fs::remove_dir_all(&full).map_err(err)?;
        }
    }
    std::fs::create_dir_all(out).map_err(err)?;
    let full = mote_script::project::real_path(out).map_err(err)?;
    let name = full.file_name().ok_or("choose a folder with a name for the output")?.to_string_lossy().into_owned();
    std::fs::write(full.with_file_name(format!("{MARK}-{name}")), "This folder is replaced by every export.\n").map_err(err)?;
    Ok(before)
}

/// A name for files and programs.
fn slug(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "Game".into() } else { s }
}

fn list(dir: &Path, prefix: &str, out: &mut BTreeMap<String, u64>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        if e.path().is_dir() {
            list(&e.path(), &format!("{name}/"), out);
        } else {
            out.insert(name, e.metadata().map_or(0, |m| m.len()));
        }
    }
}

// ---------------------------------------------------------------- the pack

/// Never needed by a running game.
const SOURCES: &[&str] = &["cs", "csproj", "sln", "slnx", "md", "test", "replay", "psd", "xcf", "kra", "ase", "aseprite", "blend", "blend1", "bak", "log", "gitignore", "zip", "py", "sh", "ps1", "bat"];
/// What the editor of scenes offers, see `mote_agent::scene_edit`. A build without tools has no such crate.
const SHELF: &str = "shelf.json";
/// Those of them that are worked on with an open project.
const OPEN: &[&str] = &["cs", "csproj", "md", "test"];
/// Files that name others.
const TEXT: &[&str] = &["scene", "html", "css", "cs", "toml", "json", "anim", "frames", "tileset", "mat", "env", "loot", "wgsl", "gltf", "svg", "txt", "csv"];
/// Large kinds, for which it is worth telling when nobody seems to use them.
const ASSETS: &[&str] = &["png", "jpg", "jpeg", "webp", "ogg", "wav", "mp3", "flac", "glb", "gltf", "bin", "ttf", "otf", "ttc"];

fn ext(f: &str) -> String {
    f.rsplit_once('.').map_or(String::new(), |e| e.1.to_ascii_lowercase())
}

/// Files that may name others.
fn texts(root: &Path, all: &[String]) -> Vec<String> {
    all.iter().filter(|f| TEXT.contains(&ext(f).as_str())).filter_map(|f| std::fs::read_to_string(root.join(f)).ok()).collect()
}

/// The files a player needs.
fn pack(root: &Path, settings: &Settings, test: bool, notes: &mut Vec<String>) -> Result<BTreeMap<String, Content>, String> {
    let mut files = files(root, settings, false, notes)?;
    // Stands for the scripts when two computers compare whether they have the same game.
    files.insert(mote_runtime::net::SCRIPTS_ID.into(), Content::Here(mote_runtime::net::scripts_id(&DirAssets(root.into())).into_bytes()));
    if test {
        files.insert(crate::release::TEST.into(), Content::Here(vec![]));
    }
    Ok(files)
}

/// The same packs as on disk, for releases that cannot read from it.
fn packs_in_memory(files: &BTreeMap<String, Content>, large: u64) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut all = vec![];
    for (name, content) in files {
        let mut data = vec![];
        content.write(&mut data)?;
        all.push((name.as_str(), data));
    }
    Ok(mote_runtime::packs::build_packs(all.iter().map(|(n, d)| (*n, &d[..])), large))
}

/// The files that belong to a release. With `open` also those that only a developer needs, except what `exclude` names.
fn files(root: &Path, settings: &Settings, open: bool, notes: &mut Vec<String>) -> Result<BTreeMap<String, Content>, String> {
    let assets = DirAssets(root.into());
    let scan = assets.scan();
    let all: Vec<String> = scan.keys().cloned().collect();
    // Moves are not where their name says.
    let content = |f: &String| match f.strip_prefix("packs/") {
        Some(_) => assets.read(f).map(|d| Content::Here(d.to_vec())).ok_or_else(|| format!("{f}: cannot be read")),
        None => Ok(Content::There(root.join(f), scan[f].0)),
    };
    let texts = texts(root, &all);
    let tools = mote_link::tools()?;
    let mut files = BTreeMap::new();
    for f in &all {
        let work = open && OPEN.contains(&ext(f).as_str());
        // Without its scripts the game would not compile again, and the editor of scenes needs its list.
        if work && ext(f) == "cs" || open && f == SHELF {
            files.insert(f.clone(), content(f)?);
            continue;
        }
        if mote_link::make::is_source(&tools, f) || !work && SOURCES.contains(&ext(f).as_str()) || f.ends_with("LICENSE") || settings.export.exclude.iter().any(|p| mote_import::matches(p, f)) {
            continue;
        }
        let data = content(f)?;
        if let (Some(name), Content::Here(data)) = (f.strip_prefix("packs/").and_then(|n| n.strip_suffix(".moves")), &data) {
            if !settings.packs.only.iter().any(|p| p == name) && !uses_pack(name, data, &texts) {
                continue;
            }
            notes.push(format!("animation pack {name} is in the release ({} KB)", data.len() / 1024));
        }
        files.extend(mote_import::made(root, f).into_iter().map(|(n, d)| (n, Content::Here(d))));
        files.insert(f.clone(), data);
    }
    for p in &settings.export.exclude {
        if !all.iter().any(|f| mote_import::matches(p, f)) {
            notes.push(format!("mote.toml: export.exclude `{p}` matches no file"));
        }
    }
    for p in &settings.packs.only {
        if !files.contains_key(&format!("packs/{p}.moves")) {
            return Err(format!("mote.toml: [packs] only names `{p}`, which is not in the engine's folder. {}", mote_model::moves::GET));
        }
    }
    let mut unused: Vec<(u64, &String)> = vec![];
    for (f, data) in &files {
        let name = f.rsplit('/').next().unwrap_or(f);
        let stem = name.rsplit_once('.').map_or(name, |s| s.0);
        // Names built by scripts, as in $"art/{kind}.png", still mention a part.
        if ASSETS.contains(&ext(f).as_str()) && !texts.iter().any(|t| t.contains(name) || t.contains(stem)) {
            unused.push((data.size(), f));
        }
    }
    unused.sort_by(|a, b| b.cmp(a));
    if !unused.is_empty() {
        let kb = unused.iter().map(|u| u.0).sum::<u64>() / 1024;
        let names: Vec<&str> = unused.iter().take(8).map(|u| u.1.as_str()).collect();
        notes.push(format!("{} files ({kb} KB) are packed although no scene, page or script names them: {}{}. If they are not needed, list them in mote.toml under [export] exclude", unused.len(), names.join(", "), if unused.len() > 8 { ", ..." } else { "" }));
    }
    Ok(files)
}

/// A scene or script names the pack or one of its moves, in quotes.
fn uses_pack(name: &str, data: &[u8], texts: &[String]) -> bool {
    let Ok((moves, _)) = mote_model::moves::read(data) else { return false };
    let words: Vec<String> = moves.iter().map(|m| format!("\"{}\"", m.name)).chain([format!("\"{name}\""), format!("{name}/")]).collect();
    texts.iter().any(|t| words.iter().any(|w| t.contains(w)))
}

/// Run a script build and turn compiler errors into one message.
fn scripts(r: Result<project::BuildResult, String>) -> Result<PathBuf, String> {
    let r = r?;
    if r.ok {
        return Ok(r.assembly);
    }
    let lines: Vec<String> = r.diagnostics.iter().filter(|d| d.error).map(|d| if d.file.is_empty() { format!("{} {}", d.code, d.message) } else { format!("{}:{}: {} {}", d.file, d.line, d.code, d.message) }).collect();
    Err(format!("the scripts do not compile:\n{}", lines.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclude_patterns() {
        for (p, f, yes) in [("art/src/*", "art/src/a/b.png", true), ("*.psd", "a/b.psd", true), ("a*c*e", "abcde", true), ("a*c*e", "abde", false), ("art/a.png", "art/a.png", true), ("art/a.png", "art/a.png2", false), ("*", "x", true), ("ab*ba", "aba", false)] {
            assert_eq!(mote_import::matches(p, f), yes, "{p} {f}");
        }
    }

    #[test]
    fn a_pack_comes_along_when_it_is_named() {
        let name = |n: &str| n.to_string();
        let data = mote_model::moves::write(&[], serde_json::json!({}));
        assert!(!uses_pack("set", &data, &[name("Play(\"Walk\")"), name("the set of")]));
        assert!(uses_pack("set", &data, &[name("Play($\"set/{kind}\")")]));
        assert!(uses_pack("set", &data, &[name("Models.Moves(\"set\")")]));
    }

    #[test]
    fn names_for_files() {
        assert_eq!(slug("Coin Run: II"), "Coin-Run-II");
        assert_eq!(slug("../../etc"), "etc");
        assert_eq!(slug("?"), "Game");
    }

    #[test]
    fn foreign_folders_are_not_emptied() {
        let base = std::env::temp_dir().join(format!("mote-out-{}", std::process::id()));
        let (root, out) = (base.join("game"), base.join("precious"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("thesis.txt"), "").unwrap();
        assert!(prepare_out(&root, &out).unwrap_err().contains("not made by an export"));
        assert!(prepare_out(&root, &base).unwrap_err().contains("contains the project"));
        let fresh = base.join("dist/web");
        prepare_out(&root, &fresh).unwrap();
        std::fs::write(fresh.join("index.html"), "").unwrap();
        prepare_out(&root, &fresh).unwrap();
        assert!(!fresh.join("index.html").exists() && out.join("thesis.txt").exists());
        std::fs::remove_dir_all(base).unwrap();
    }
}
