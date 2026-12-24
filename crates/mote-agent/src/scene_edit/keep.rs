//! Scenes edited in a developer's release go on into the next one, which brings a fresh project folder.
//!
//! `now/` holds each edited file as it is after the last change, `before/` the hashes of all its earlier states, one a
//! line. A release that comes with one of these knows less than the developer has done, so the edited file goes in.
//! With anything else the release is newer; the edited file then moves to `older/`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Before the project is opened: puts scenes edited in an earlier release into this one and returns their names.
/// Changes from now on are kept too.
pub fn carry_on(project: &Path, folder: PathBuf) -> Vec<String> {
    let mut put = vec![];
    let mut todo = vec![folder.join("now")];
    while let Some(dir) = todo.pop() {
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()) {
            if f.is_dir() {
                todo.push(f);
                continue;
            }
            let name = f.strip_prefix(folder.join("now")).unwrap_or(&f).to_path_buf();
            let (Ok(now), here) = (std::fs::read(&f), std::fs::read(project.join(&name)).unwrap_or_default()) else { continue };
            if here == now {
                continue;
            }
            let before = folder.join("before").join(&name);
            if std::fs::read_to_string(&before).unwrap_or_default().lines().any(|l| l == hash(&here)) {
                match std::fs::write(project.join(&name), now) {
                    Ok(()) => put.push(name.to_string_lossy().replace('\\', "/")),
                    Err(e) => eprintln!("{}: {e}", name.display()),
                }
            } else {
                let to = folder.join("older").join(&name);
                let _ = std::fs::create_dir_all(to.parent().unwrap_or(&folder));
                if std::fs::rename(&f, to).is_ok() {
                    let _ = std::fs::remove_file(before);
                }
            }
        }
    }
    let _ = FOLDER.set(folder);
    put.sort();
    put
}

/// After the editor has changed a file.
pub(super) fn changed(file: &str, before: &str, after: &str) {
    if let Some(folder) = FOLDER.get() {
        if let Err(e) = keep(folder, file, before, after) {
            eprintln!("{}: {e}", folder.display());
        }
    }
}

fn keep(folder: &Path, file: &str, before: &str, after: &str) -> std::io::Result<()> {
    use std::io::Write;
    let (old, now) = (folder.join("before").join(file), folder.join("now").join(file));
    for f in [&old, &now] {
        std::fs::create_dir_all(f.parent().unwrap_or(folder))?;
    }
    writeln!(std::fs::OpenOptions::new().create(true).append(true).open(old)?, "{}", hash(before.as_bytes()))?;
    std::fs::write(now, after)
}

/// FNV-1a: the same in every build, unlike the hasher of the standard library.
fn hash(bytes: &[u8]) -> String {
    format!("{:016x}", bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_go_on_into_the_next_release_unless_it_has_a_newer_file() {
        let dir = std::env::temp_dir().join(format!("mote-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (kept, two, three) = (dir.join("kept"), dir.join("two"), dir.join("three"));
        for d in [&two, &three] {
            std::fs::create_dir_all(d.join("maps")).unwrap();
        }
        keep(&kept, "maps/a.scene", "a", "a1").unwrap();
        keep(&kept, "maps/a.scene", "a1", "a2").unwrap();
        keep(&kept, "b.scene", "b", "b1").unwrap();
        let read = |d: &Path, f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
        // The second release took over the first change to one file, and has a newer other one.
        std::fs::write(two.join("maps/a.scene"), "a1").unwrap();
        std::fs::write(two.join("b.scene"), "newer").unwrap();
        assert_eq!(carry_on(&two, kept.clone()), ["maps/a.scene"]);
        assert_eq!((read(&two, "maps/a.scene"), read(&two, "b.scene")), ("a2".into(), "newer".into()));
        assert_eq!(read(&kept, "older/b.scene"), "b1");
        keep(&kept, "b.scene", "newer", "newest").unwrap();
        // The third took over everything of the one, nothing of the other.
        std::fs::write(three.join("maps/a.scene"), "a2").unwrap();
        std::fs::write(three.join("b.scene"), "newer").unwrap();
        assert_eq!(carry_on(&three, kept.clone()), ["b.scene"]);
        assert_eq!((read(&three, "maps/a.scene"), read(&three, "b.scene")), ("a2".into(), "newest".into()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
