//! A moment for the developers, as a folder: the picture without any tool, the numbers, the end of the log, and a saved
//! game that starts there.

use crate::play::Session;
use mote_core::saves::SaveInfo;
use mote_core::world::Level;
use std::path::{Path, PathBuf};

const LINES: usize = 200;

/// Local date and time, as a name for files that sorts by itself.
pub fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string()
}

pub fn write(dir: &Path, s: &mut Session, rows: &[Vec<(String, String)>]) -> Result<PathBuf, String> {
    let to = dir.join(stamp());
    let err = |e: std::io::Error| format!("{}: {e}", to.display());
    std::fs::create_dir_all(&to).map_err(err)?;
    std::fs::write(to.join("report.txt"), text(s, rows)).map_err(err)?;
    let mut info = SaveInfo { title: "Report".into(), date: (s.game.options.date)(), ..Default::default() };
    std::fs::write(to.join("report.save"), s.game.world.write_save(&mut info)).map_err(err)?;
    if let Some(r) = &s.renderer {
        let picture = r.capture()?;
        let file = to.join("picture.png");
        // A large picture takes a moment to pack.
        std::thread::spawn(move || {
            if let Err(e) = mote_render::encode_png(&picture).and_then(|png| std::fs::write(&file, png).map_err(|e| e.to_string())) {
                eprintln!("{}: {e}", file.display());
            }
        });
    }
    Ok(to)
}

fn text(s: &Session, rows: &[Vec<(String, String)>]) -> String {
    let w = &s.game.world;
    let mut t = format!("{}, {}\n", w.settings.name, chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    for part in rows {
        t.push('\n');
        part.iter().for_each(|(a, b)| t += &format!("{a}: {b}\n"));
    }
    let line = |l: &mote_core::world::LogEntry| format!("{:>7} {:?} {} {}: {}{}\n", l.tick, l.level, l.source, l.node, l.message, if l.count > 1 { format!(" ({} times)", l.count) } else { String::new() });
    let errors: Vec<_> = w.log.iter().filter(|l| l.level == Level::Error).collect();
    if !errors.is_empty() {
        t += "\nErrors:\n";
        errors.iter().rev().take(LINES).rev().for_each(|l| t += &line(l));
    }
    t += "\nLast lines of the log:\n";
    w.log.iter().skip(w.log.len().saturating_sub(LINES)).for_each(|l| t += &line(l));
    t += "\nreport.save is a saved game of this moment. In the folder of saved games it is the slot `report`.\n";
    t
}
