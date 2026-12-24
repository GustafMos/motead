//! Animation packs of the engine's folder.

use crate::commands::{p, Args, Command};
use crate::{show, Reply, Session};
use mote_core::Settings;
use mote_packs::Pack;
use std::path::Path;

/// Bring the packs into the project, before the game is opened.
pub fn sync(root: &Path) -> Vec<Pack> {
    let only = std::fs::read_to_string(root.join("mote.toml")).ok().and_then(|t| Settings::parse(&t).ok()).map(|s| s.packs.only).unwrap_or_default();
    mote_packs::sync(root, &only)
}

fn row(m: &mote_model::moves::Move, leg: f32) -> String {
    let mut l = format!("{}  {:.2} s", m.name, m.seconds);
    if m.loops {
        l += " loop";
    }
    if m.pace > 0.0 {
        l += &format!(" {:.1} m/s", m.pace * leg);
    }
    if m.travel.length() > 0.1 {
        l += &format!(" goes {:.1} m", m.travel.length() * leg);
    }
    l
}

/// What there is, as text. `filter` is part of a move's or pack's name.
pub fn list(packs: &[Pack], filter: &str) -> String {
    // Leg of a person of 1.75 m.
    const LEG: f32 = 0.85;
    let f = filter.to_lowercase();
    let mut out = String::new();
    for p in packs {
        let all = p.name.contains(&f);
        let found: Vec<String> = p.moves.iter().filter(|m| all || m.name.to_lowercase().contains(&f)).map(|m| row(m, LEG)).collect();
        if found.is_empty() && !(all && p.moves.is_empty()) {
            continue;
        }
        let license = p.license.lines().map(str::trim).find(|l| l.contains(char::is_alphabetic) && !l.trim_end_matches(':').eq_ignore_ascii_case("license")).unwrap_or("no licence file in it");
        out += &format!("{}  {} from {}; {}\n", p.name, show::plural(p.moves.len(), "move"), p.source.display(), show::cut(license, 80));
        // Without a filter the names are enough.
        if f.is_empty() {
            out += &format!("  {}\n", p.moves.iter().map(|m| &*m.name).collect::<Vec<_>>().join(", "));
        } else {
            found.iter().for_each(|l| out += &format!("  {l}\n"));
        }
        p.notes.iter().for_each(|n| out += &format!("  note: {n}\n"));
    }
    if packs.is_empty() {
        let get = mote_model::moves::GET.split(". `mote").next().unwrap_or_default();
        out = format!("No animation packs. {get}. Put one as it was downloaded (.zip, or a folder with .glb or .fbx files) into one of these folders:\n");
    } else if out.is_empty() {
        return format!("no move or pack has `{filter}` in its name");
    } else {
        out += "\nUse a move like an animation of the model: `animation = \"Name\"` or Play(\"Name\"); `pack/Name` when two packs have it. Speeds are for a person of 1.75 m; `Models.MoveInfo(file, name)` tells them for a model.\nFolders for packs: ";
    }
    out + &mote_packs::folders(None).iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ") + ", and `packs` in a project"
}

fn packs(s: &mut Session, a: &Args) -> Result<Reply, String> {
    let delivered = mote_script::project::Delivered::here().is_some();
    let root = s.game.root().filter(|_| !delivered).ok_or("a released game keeps the packs it was made with")?;
    let found = sync(&root);
    // The game sees new files with its next look at the folder; its models are read again then.
    s.poll_files();
    Ok(list(&found, a.text("filter")).into())
}

pub static COMMANDS: &[Command] = &[Command {
    tool: "project",
    name: "packs",
    doc: "Animation packs in the engine's folder, and their moves, which every human character can play. Finds packs that were added meanwhile.",
    params: &[p("filter", "string", "Part of a move's name, such as `walk`; shows length, loop and speed.")],
    example: r#"{"filter": "walk"}"#,
    run: packs,
}];
