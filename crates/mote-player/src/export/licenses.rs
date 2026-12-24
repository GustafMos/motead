//! The notices that a release must carry: for the packages of the player, .NET, and animation packs.

use super::{texts, uses_pack};
use mote_core::{AssetSource, Settings};
use mote_runtime::assets::DirAssets;
use std::path::Path;

pub const FILE: &str = "licenses.txt";
/// Made by `scripts/licenses.py`.
const PLAYER: &str = include_str!("../../licenses.txt");

pub fn text(root: &Path, settings: &Settings, scripts: bool, compiler: bool) -> String {
    let mut out = PLAYER.to_string();
    let mut part = |title: &str, text: &str| {
        out += &format!("{}\n{title}\n\n{}\n", "=".repeat(80), text.replace("\r\n", "\n").trim());
    };
    if scripts {
        let read = |f: &str| mote_script::project::dotnet_root().and_then(|d| std::fs::read(d.join(f)).ok()).map(|t| String::from_utf8_lossy(&t).into_owned());
        part(".NET (MIT)\n  https://github.com/dotnet/runtime", &read("LICENSE.txt").unwrap_or_else(|| "Copyright (c) .NET Foundation and Contributors. The text: https://github.com/dotnet/runtime/blob/main/LICENSE.TXT".into()));
        part("Parts of .NET by others", &read("ThirdPartyNotices.txt").unwrap_or_else(|| "https://github.com/dotnet/runtime/blob/main/THIRD-PARTY-NOTICES.TXT".into()));
    }
    if compiler {
        part("The C# compiler, Microsoft.CodeAnalysis (MIT)\n  https://github.com/dotnet/roslyn", "Copyright (c) .NET Foundation and Contributors. The licence is the one of .NET above.");
    }
    if settings.steam.app_id != 0 {
        part("Steamworks", "The library steam_api64.dll, libsteam_api.so or libsteam_api.dylib, where it comes with the game, is by Valve Corporation, all rights reserved.");
    }
    let assets = DirAssets(root.into());
    let all = assets.list();
    let texts = texts(root, &all);
    for f in &all {
        let file = f.rsplit('/').next().unwrap_or(f).to_ascii_uppercase();
        if let Some(name) = f.strip_prefix("packs/").and_then(|n| n.strip_suffix(".moves")) {
            let Some(data) = assets.read(f).filter(|d| settings.packs.only.iter().any(|p| p == name) || uses_pack(name, d, &texts)) else { continue };
            let about = mote_model::moves::read(&data).map(|m| m.1).unwrap_or_default();
            let license = about["license"].as_str().filter(|l| !l.is_empty()).unwrap_or("It came without a licence file.");
            part(&format!("Animation pack {}", about["source"].as_str().unwrap_or(name)), license);
        } else if ["LICENSE", "LICENCE", "CREDITS"].iter().any(|w| file.starts_with(w)) && !file.ends_with(".CS") {
            // What the makers of a game put next to pictures and sounds.
            part(f, &String::from_utf8_lossy(&assets.read(f).unwrap_or_default()));
        }
    }
    out
}
