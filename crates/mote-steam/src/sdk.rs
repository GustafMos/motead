//! Where a developer keeps the Steamworks SDK. Nobody else may give it to them, so the engine only
//! looks for it: in the folder that `STEAMWORKS_SDK` names, or in `~/.mote/steam`, unpacked or as the zip
//! from Valve's partner site.

use std::path::{Path, PathBuf};

/// How to get it, for messages.
pub const GET: &str = "Download the Steamworks SDK from https://partner.steamgames.com (it needs a Steamworks account) and put the zip into ~/.mote/steam, or name its folder in STEAMWORKS_SDK";

/// Its folder in `redistributable_bin`, and the name of the library.
fn place(target: &str, arm: bool) -> Option<(&'static str, &'static str)> {
    Some(match target {
        "windows" => ("win64", "steam_api64.dll"),
        "macos" => ("osx", "libsteam_api.dylib"),
        "linux" if arm => ("linuxarm64", "libsteam_api.so"),
        "linux" => ("linux64", "libsteam_api.so"),
        _ => return None,
    })
}

pub fn folder() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("STEAMWORKS_SDK") {
        return Some(d.into());
    }
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(|h| PathBuf::from(h).join(".mote/steam"))
}

/// The library for `windows`, `macos` or `linux`.
pub fn library(target: &str) -> Result<PathBuf, String> {
    let dir = folder().ok_or("there is no home folder")?;
    library_in(&dir, target)
}

/// The same in a given folder. A zip is unpacked beside itself, as far as needed.
pub fn library_in(dir: &Path, target: &str) -> Result<PathBuf, String> {
    let (sub, name) = place(target, cfg!(target_arch = "aarch64")).ok_or_else(|| format!("Steam does not exist for {target}"))?;
    let inside = Path::new("redistributable_bin").join(sub).join(name);
    let places = [dir.join(&inside), dir.join("sdk").join(&inside), dir.join(name)];
    let zips = || {
        let mut z: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))).collect();
        z.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
        z.pop()
    };
    let age = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    let there = places.iter().find(|p| p.is_file());
    match (there, zips()) {
        // A newer zip replaces what came from an older one.
        (Some(p), Some(z)) if age(&z) <= age(p) => Ok(p.clone()),
        (Some(p), None) => Ok(p.clone()),
        (_, Some(z)) => unpack(&z, &inside, &places[0]).map(|()| places[0].clone()),
        (None, None) => Err(format!("Steam's library {name} is not in {}. {GET}", dir.display())),
    }
}

fn unpack(zip: &Path, inside: &Path, to: &Path) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", zip.display());
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| err(&e))?).map_err(|e| err(&e))?;
    let want = inside.to_string_lossy().replace('\\', "/");
    let end = format!("/{want}");
    let name = z.file_names().flatten().map(|n| n.into_owned()).find(|n| *n == want || n.ends_with(&end)).ok_or_else(|| err(&format!("{want} is not in it; is it the Steamworks SDK?")))?;
    let mut data = vec![];
    std::io::copy(&mut z.by_name(&name).map_err(|e| err(&e))?, &mut data).map_err(|e| err(&e))?;
    std::fs::create_dir_all(to.parent().unwrap()).and_then(|()| std::fs::write(to, data)).map_err(|e| format!("{}: {e}", to.display()))
}
