//! Where a released game finds its parts, and how it starts.
//!
//! ```text
//! game/            Windows, Linux        Game.app/Contents/        macOS
//!   Game[.exe]                             MacOS/Game
//!   game.pack                              Resources/game.pack
//!   game-*.pack                            Resources/game-*.pack              large games
//!   scripts.dll|so                         Frameworks/scripts.dylib
//!   steam_api64.dll|libsteam_api.so        Frameworks/libsteam_api.dylib     with Steam
//! ```
//!
//! Instead of the library there may be `scripts/` with .NET assemblies and `dotnet/` with the runtime for them.

use mote_runtime::{Game, Options};
use mote_script::CSharpHost;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use mote_runtime::packs::MAIN as PACK;
/// A file in the pack of a release for testers. Its name keeps it out of what two computers compare to play together.
pub const TEST: &str = ".test";
pub const SCRIPTS: &str = if cfg!(windows) { "scripts.dll" } else if cfg!(target_os = "macos") { "scripts.dylib" } else { "scripts.so" };
/// Folders of a release that brings .NET along.
pub const ASSEMBLIES: &str = "scripts";
pub const DOTNET: &str = "dotnet";

fn bundled(dir: &Path) -> Option<PathBuf> {
    Some(dir.join(ASSEMBLIES)).filter(|d| d.join("Mote.Host.dll").is_file())
}

/// The files of a released game on this computer.
#[derive(Clone, Debug)]
pub struct Release {
    pub pack: PathBuf,
    /// A library, or the folder `scripts` with assemblies, which has `dotnet` beside it.
    pub scripts: Option<PathBuf>,
}

impl Release {
    /// Next to a program file, or in its bundle.
    pub fn beside(exe: &Path) -> Option<Release> {
        let dir = exe.parent()?;
        let find = |name: &str, folder: &str| [dir.join(name), dir.join("..").join(folder).join(name)].into_iter().find(|p| p.is_file());
        Some(Release { pack: find(PACK, "Resources")?, scripts: find(SCRIPTS, "Frameworks").or_else(|| bundled(dir)) })
    }

    /// A pack given by name; scripts lie next to it.
    pub fn of_pack(pack: &Path) -> Release {
        let scripts = pack.with_file_name(SCRIPTS);
        let folder = || bundled(pack.parent()?);
        Release { pack: pack.into(), scripts: scripts.is_file().then_some(scripts).or_else(folder) }
    }

    /// The pack, of which the game reads what it needs when it needs it, and the settings in it.
    pub fn read(&self) -> Result<(Rc<mote_runtime::PackAssets>, mote_core::Settings), String> {
        let assets = Rc::new(mote_runtime::PackAssets::open_file(&self.pack)?);
        let toml = mote_core::AssetSource::read(&*assets, "mote.toml").unwrap_or_default();
        let settings = mote_core::Settings::parse(&String::from_utf8_lossy(&toml))?;
        Ok((assets, settings))
    }

    /// `scripted`: a recording must not depend on the player's saved games, nor change them.
    pub fn open(&self, (assets, settings): (Rc<mote_runtime::PackAssets>, mote_core::Settings), mut options: Options, scripted: bool) -> Result<Game, String> {
        // Players do not rewind; crash reports keep the input themselves.
        options.rewind_memory = 0;
        if scripted {
            options.date = || 0;
        } else {
            options.store = mote_runtime::Storage(Rc::new(mote_runtime::FileStore::new(data_dir(&settings.id).join("saves"))));
        }
        let host = match &self.scripts {
            Some(p) if p.is_dir() => Some(Rc::new(CSharpHost::new(mote_script::CoreClr::bundled(p, &p.with_file_name(DOTNET))?)?)),
            Some(p) => Some(Rc::new(CSharpHost::new(mote_script::NativeLibrary::load(p)?)?)),
            None => None,
        };
        Game::from_assets(assets, host, options)
    }
}

/// Where Valve's library lies in a release that uses Steam.
#[cfg(feature = "window")]
pub fn steam_library(what: &Path) -> Option<PathBuf> {
    let dir = what.parent()?;
    let name = mote_steam::library_name();
    [dir.join(name), dir.join("../Frameworks").join(name)].into_iter().find(|p| p.is_file())
}

/// Folder for files the player's computer keeps for a game, by its `id` in mote.toml.
#[cfg_attr(not(feature = "window"), allow(dead_code))]
pub fn data_dir(id: &str) -> PathBuf {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = || var("HOME").unwrap_or_else(std::env::temp_dir);
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or_else(std::env::temp_dir)
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
    };
    // The id comes from the game's files and must stay one folder name.
    let id: String = id.chars().map(|c| if c.is_alphanumeric() || ".-_".contains(c) { c } else { '_' }).collect();
    base.join(id.trim_matches('.'))
}

/// Where a release for developers or testers keeps what it writes for them: `MOTE_KEEP`, or a folder beside the saved games.
#[cfg(feature = "window")]
pub fn keep(settings: &mote_core::Settings) -> PathBuf {
    std::env::var_os("MOTE_KEEP").filter(|v| !v.is_empty()).map_or_else(|| data_dir(&settings.id).join("kept"), Into::into)
}

/// First argument that lets a developer's release fetch speech recognition and write down the voices of its
/// recorded tests.
#[cfg(all(feature = "window", feature = "tools"))]
pub const SPEECH: &str = "--mote-speech";

/// `main` of a released game.
#[cfg(feature = "window")]
pub fn release_main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    #[cfg(feature = "tools")]
    if std::env::args().nth(1).as_deref() == Some(mote_script::project::COMPILE) {
        return crate::tools::compile(&args.skip(1).collect::<Vec<_>>());
    }
    #[cfg(feature = "tools")]
    if std::env::args().nth(1).as_deref() == Some(SPEECH) {
        return crate::tools::speech();
    }
    let mut options = crate::PlayOptions::default();
    let mut pack = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--mote-scripted" => {
                let file = args.next().unwrap_or_default();
                let text = std::fs::read_to_string(&file).map_err(|e| e.to_string());
                match text.and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
                    Ok(s) => options.scripted = Some(s),
                    Err(e) => {
                        eprintln!("{file}: {e}");
                        return std::process::ExitCode::FAILURE;
                    }
                }
            }
            // Development: a project instead of a release.
            #[cfg(feature = "tools")]
            a if std::path::Path::new(a).is_dir() => pack = Some(PathBuf::from(a)),
            a if a.ends_with(".pack") => pack = Some(PathBuf::from(a)),
            // Shops and systems add arguments of their own.
            _ => {}
        }
    }
    #[cfg(feature = "tools")]
    if let (None, Some(d)) = (&pack, mote_script::project::Delivered::here()) {
        pack = Some(d.project.clone());
        if options.scripted.is_none() {
            options.playtest = crate::tools::delivered(&d.project);
        }
    }
    let here = pack.or_else(|| std::env::current_exe().ok());
    let result = here.ok_or("cannot find the program's own folder".to_string()).and_then(|p| crate::run(p, options));
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            crate::crash::tell(&e);
            std::process::ExitCode::FAILURE
        }
    }
}
