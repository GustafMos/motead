//! Where project files come from: a folder during development, one pack file in releases.

use mote_core::AssetSource;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A project folder on disk. Paths outside it are refused.
#[cfg(not(target_arch = "wasm32"))]
pub struct DirAssets(pub std::path::PathBuf);

/// Folders that never hold game files.
#[cfg(not(target_arch = "wasm32"))]
pub const SKIPPED: &[&str] = &["bin", "obj", "dist", "playtests", "node_modules", "target"];

#[cfg(not(target_arch = "wasm32"))]
impl DirAssets {
    /// Moves of animation packs, made by `mote-packs`.
    fn moves(&self) -> std::path::PathBuf {
        self.0.join(".mote/packs")
    }
    /// Every project file with its size and modification time. `packs/` holds what was bought, and
    /// shows only the moves that were made from it.
    pub fn scan(&self) -> BTreeMap<String, (u64, std::time::SystemTime)> {
        let mut out = BTreeMap::new();
        let mut stack = vec![(self.0.clone(), String::new())];
        while let Some((dir, prefix)) = stack.pop() {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name.ends_with('~') {
                    continue;
                }
                let Ok(meta) = e.metadata() else { continue };
                let path = format!("{prefix}{name}");
                if path == "packs" {
                    continue;
                }
                if meta.is_dir() {
                    if !(prefix.is_empty() && SKIPPED.contains(&name.as_str())) {
                        stack.push((e.path(), format!("{path}/")));
                    }
                } else {
                    out.insert(path, (meta.len(), meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
                }
            }
        }
        for e in std::fs::read_dir(self.moves()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let (true, Ok(meta)) = (name.ends_with(".moves"), e.metadata()) {
                out.insert(format!("packs/{name}"), (meta.len(), meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
            }
        }
        out
    }
}

/// A relative path that stays inside the project.
pub fn is_inside(path: &str) -> bool {
    !path.is_empty() && !path.contains(['\\', ':', '\0']) && path.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}

#[cfg(not(target_arch = "wasm32"))]
impl AssetSource for DirAssets {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        if !is_inside(path) {
            return None;
        }
        let file = match path.strip_prefix("packs/") {
            Some(name) => self.moves().join(name),
            None => self.0.join(path),
        };
        std::fs::read(file).ok().map(Into::into)
    }
    fn list(&self) -> Vec<String> {
        self.scan().into_keys().collect()
    }
}

const MAGIC: &[u8; 8] = b"MOTEPK01";

/// All files of a release in one read-only block.
pub struct PackAssets {
    data: Arc<[u8]>,
    files: BTreeMap<String, (usize, usize)>,
}

/// Layout: magic, u32 count, then per file u32 name length, name, u64 size; then the contents.
pub fn build_pack<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Vec<u8> {
    let files: BTreeMap<&str, &[u8]> = files.into_iter().collect();
    let mut out = MAGIC.to_vec();
    out.extend((files.len() as u32).to_le_bytes());
    for (name, data) in &files {
        out.extend((name.len() as u32).to_le_bytes());
        out.extend(name.as_bytes());
        out.extend((data.len() as u64).to_le_bytes());
    }
    files.values().for_each(|d| out.extend(*d));
    out
}

impl PackAssets {
    pub fn open(data: Arc<[u8]>) -> Result<PackAssets, String> {
        let files = Self::index(&data).ok_or("damaged or incomplete game pack")?;
        Ok(PackAssets { data, files })
    }
    fn index(data: &[u8]) -> Option<BTreeMap<String, (usize, usize)>> {
        let mut r = mote_core::value::Reader::new(data);
        if r.take(8)? != MAGIC {
            return None;
        }
        let count = r.u32()?;
        let mut list = Vec::new();
        for _ in 0..count {
            list.push((r.str()?.to_string(), usize::try_from(r.u64()?).ok()?));
        }
        let mut at = data.len() - r.buf.len();
        let mut files = BTreeMap::new();
        for (name, size) in list {
            let end = at.checked_add(size).filter(|e| *e <= data.len())?;
            files.insert(name, (at, end));
            at = end;
        }
        Some(files)
    }
}

impl AssetSource for PackAssets {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        self.files.get(path).map(|(a, b)| self.data[*a..*b].into())
    }
    fn list(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
}
