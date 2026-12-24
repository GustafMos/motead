//! Steam for games with a window: finds the library, and passes news and orders between it and the game.

use crate::play::Play;
use mote_core::input::InputEvent;
use mote_steam::net::{SteamWire, WithSteam};
use mote_steam::{Client, Facts, Start, SERVICE};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub type Shared = Rc<RefCell<Client>>;

pub enum Found {
    On(Shared),
    /// Steam starts the game once more.
    Again,
    NotUsed,
}

/// `what` is as for [`crate::run`]. An error tells why the game has to do without Steam.
pub fn connect(s: &mote_core::settings::Steam, what: &Path) -> Result<Found, String> {
    if s.app_id == 0 {
        return Ok(Found::NotUsed);
    }
    let release = !what.is_dir();
    let library = if release { crate::release::steam_library(what).ok_or("this release came without Steam's library")? } else { of_developer()? };
    Ok(match Client::start(&library, s.app_id, &s.stats, release && s.relaunch)? {
        Start::On(c) => Found::On(Rc::new(RefCell::new(*c))),
        Start::Again => Found::Again,
    })
}

/// Shared games are also open to friends on Steam, next to the ways there are without it.
pub fn connect_friends(game: &mut mote_runtime::Game, c: &Shared) {
    let Some(without) = game.wires() else { return };
    let c = c.clone();
    game.set_wires(Rc::new(move |code| match code {
        Some(k) if k.starts_with("steam:") => Ok(Box::new(SteamWire(c.clone()))),
        Some(_) => without(code),
        None => Ok(Box::new(WithSteam::new(without(None)?, c.clone()))),
    }));
}

#[cfg(feature = "tools")]
fn of_developer() -> Result<PathBuf, String> {
    mote_steam::sdk::library(if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" })
}
#[cfg(not(feature = "tools"))]
fn of_developer() -> Result<PathBuf, String> {
    Err("this player is only for releases".into())
}

impl Play {
    /// Before the ticks of a frame: orders of the last ticks go to Steam, its news into the input.
    pub(crate) fn ask_steam(&mut self) {
        // A recording has what Steam said back then.
        if self.is_scripted() {
            return;
        }
        let news = match &self.steam {
            Some(c) => {
                let news = self.session.game.steam(|s| c.borrow_mut().frame(s));
                self.session.game.options.steam.borrow_mut().clone_from(c.borrow().facts());
                news
            }
            // Also for a saved game from a time with Steam.
            None => self.session.game.steam(|s| {
                s.take_orders();
                s.update(&Facts::new()).into_iter().collect()
            }),
        };
        // While the game stands still, only the latest state of things is of use.
        self.queue.retain(|e| !matches!(e, InputEvent::Service { name, data } if name == SERVICE && !data["facts"].is_null()));
        self.queue.extend(news);
        let problems = self.steam.as_ref().map(|c| c.borrow_mut().take_problems()).unwrap_or_default();
        problems.into_iter().for_each(|p| self.warn(SERVICE, p));
    }

    /// After everything is saved, so that Steam's cloud finds it.
    pub(crate) fn leave_steam(&mut self) {
        if let Some(c) = self.steam.take() {
            self.session.game.steam(|s| c.borrow_mut().finish(s));
        }
    }
}

/// `mote steam`: what works, what is missing, and what to enter on the partner site.
#[cfg(feature = "tools")]
pub fn report(root: &Path) -> Result<String, String> {
    use mote_core::AssetSource;
    let file = root.join("mote.toml");
    let settings = mote_core::Settings::parse(&std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?)?;
    let steam = &settings.steam;
    if steam.app_id == 0 {
        return Err("this game does not use Steam. Put its number into mote.toml:\n\n[steam]\napp_id = 480\n\n480 is Valve's own example, for trying things; docs/STEAM.md has the guide".into());
    }
    let assets = mote_runtime::assets::DirAssets(root.into());
    let code: String = assets.list().iter().filter(|f| f.ends_with(".cs")).filter_map(|f| assets.read(f)).map(|b| String::from_utf8_lossy(&b).into_owned() + "\n").collect();
    let achievements = used(&code, &["Unlock", "IsUnlocked", "ShowProgress", "Lock"]);
    let stats = used(&code, &["GetStat", "SetStat"]);
    let boards = used(&code, &["SubmitScore", "LoadScores"]);

    let mut out = vec![format!("app_id {}", steam.app_id)];
    let missing: Vec<&String> = stats.iter().filter(|s| !steam.stats.contains(s)).collect();
    if !missing.is_empty() {
        out.push(format!("MISSING in mote.toml, [steam] stats: {missing:?}"));
    }
    // Also those that mote.toml lacks, to tell whether Steam has them.
    let all: Vec<String> = steam.stats.iter().chain(missing).cloned().collect();
    match of_developer().and_then(|l| Ok((Client::start(&l, steam.app_id, &all, false)?, l))) {
        Ok((Start::On(mut c), library)) => {
            let mut game = mote_steam::Steam::new();
            let news = c.frame(&mut game);
            let facts = news.iter().find_map(|e| match e { InputEvent::Service { data, .. } => data.get("facts"), _ => None }).cloned().unwrap_or_default();
            out.push(format!("library {}", library.display()));
            out.push(format!("signed in as {} ({}), language {}", facts["name"].as_str().unwrap_or(""), facts["id"].as_str().unwrap_or(""), facts["language"].as_str().unwrap_or("")));
            for (what, names) in [("achievements", &achievements), ("stats", &all)] {
                let there: Vec<&String> = facts[what].as_object().into_iter().flatten().map(|x| x.0).collect();
                let not: Vec<&String> = names.iter().filter(|n| !there.contains(n)).collect();
                out.push(format!("{what} at Steam: {}", if there.is_empty() { "none".into() } else { there.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ") }));
                if !not.is_empty() {
                    out.push(format!("MISSING at Steam, although the game uses them: {not:?}. Make them on the partner site and publish"));
                }
            }
        }
        Ok((Start::Again, _)) => unreachable!("only releases start again"),
        Err(e) => {
            out.push(format!("NOT CONNECTED: {e}"));
            for (what, names) in [("achievements", &achievements), ("stats", &stats)] {
                if !names.is_empty() {
                    out.push(format!("{what} in scripts: {}", names.join(", ")));
                }
            }
        }
    }
    if !boards.is_empty() {
        out.push(format!("leaderboards in scripts, which must exist at Steam: {}", boards.join(", ")));
    }
    let id = crate::release::data_dir(&settings.id);
    let id = id.file_name().unwrap_or_default().to_string_lossy();
    out.push(format!("\nSaved games in Steam's cloud need no code. On the partner site, Application > Steam Cloud:\n  quota: 200000000 bytes, 200 files\n  root path: WinAppDataLocal, subdirectory {id}/saves, pattern *, OS [All OSes], recursive off\n  root override: macOS, MacAppSupport, same subdirectory\n  root override: Linux + SteamOS, LinuxXdgDataHome, same subdirectory\nThen publish."));
    if settings.id.starts_with("com.example.") {
        out.push(format!("Choose the final `id` in mote.toml first: `{}` names the folder of the saved games.", settings.id));
    }
    Ok(out.join("\n"))
}

/// Texts that scripts pass to these functions of `Steam`.
#[cfg(feature = "tools")]
fn used(code: &str, functions: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = functions.iter().flat_map(|f| {
        let call = format!("Steam.{f}(\"");
        code.match_indices(&call).filter_map(|(i, c)| code[i + c.len()..].split('"').next()).map(str::to_string).collect::<Vec<_>>()
    }).collect();
    all.sort();
    all.dedup();
    all
}

#[cfg(all(test, feature = "tools"))]
mod tests {
    #[test]
    fn names_in_scripts() {
        let code = "Steam.Unlock(\"B\"); if (!Steam.IsUnlocked(\"A\")) Steam.Unlock(\"A\"); Steam.Unlock(name); Steam.SetStat(\"kills\", 1);";
        assert_eq!(super::used(code, &["Unlock", "IsUnlocked"]), ["A", "B"]);
    }
}
