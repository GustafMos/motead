//! `mote compare`: how large an update is, and what in it is to blame.

use mote_core::AssetSource;
use mote_runtime::packs::{PackAssets, Spot, MAIN};
use mote_update::shop;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What players of one release download for another.
#[derive(Clone, Debug, Default)]
pub struct Comparison {
    /// Bytes of the new release.
    pub size: u64,
    /// On Steam and in other shops that compare pieces of 1 MB and find them wherever they are.
    pub shop: u64,
    /// The same, when a shop finds pieces only in their old places.
    pub shop_in_place: u64,
    /// For copies that update themselves from a folder made by `mote publish`, without the list of files.
    pub own: u64,
    /// What is new or different, with the most expensive first.
    pub causes: Vec<Cause>,
    pub removed: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cause {
    pub name: String,
    /// It was not in the old release.
    pub added: bool,
    pub size: u64,
    /// Its share of the update in shops, before compression. With small files most of it belongs to their neighbours.
    pub share: u64,
}

/// A release or a part of it.
struct Release {
    dir: PathBuf,
    files: BTreeMap<String, u64>,
    /// Packs by the folder they are in, and which file is which pack.
    packs: Option<(PackAssets, String)>,
}

impl Release {
    fn open(dir: &Path) -> Result<Release, String> {
        let files: BTreeMap<String, u64> = mote_update::files(dir)?.into_iter().collect();
        if files.is_empty() {
            return Err(format!("{} is empty", dir.display()));
        }
        let main = files.keys().find(|f| f.rsplit('/').next() == Some(MAIN)).cloned();
        // Older engines packed in another way; their packs are compared like any other file.
        let packs = main.and_then(|m| Some((PackAssets::open_file(&dir.join(&m)).ok()?, m[..m.len() - MAIN.len()].to_string())));
        Ok(Release { dir: dir.into(), files, packs })
    }

    /// The files of a pack in their order, when `file` is one.
    fn inside(&self, file: &str) -> Option<Vec<(&str, Spot)>> {
        let (p, folder) = self.packs.as_ref()?;
        let i = p.packs().iter().position(|n| file.strip_prefix(folder.as_str()) == Some(n))?;
        let mut all: Vec<(&str, Spot)> = p.spots().iter().filter(|s| s.1.pack == i).map(|(n, s)| (n.as_str(), *s)).collect();
        all.sort_by_key(|(_, s)| (s.at, s.size));
        Some(all)
    }
    fn read(&self, file: &str) -> Option<std::sync::Arc<[u8]>> {
        self.packs.as_ref()?.0.read(file)
    }
    fn has(&self, file: &str) -> bool {
        self.packs.as_ref().is_some_and(|p| p.0.spots().contains_key(file))
    }
}

fn same(a: &Path, b: &Path) -> Result<bool, String> {
    use std::io::{BufRead, BufReader};
    let open = |p: &Path| std::fs::File::open(p).map(|f| BufReader::with_capacity(1 << 20, f)).map_err(|e| format!("{}: {e}", p.display()));
    let (mut a, mut b) = (open(a)?, open(b)?);
    loop {
        let (x, y) = (a.fill_buf().map_err(|e| e.to_string())?, b.fill_buf().map_err(|e| e.to_string())?);
        let n = x.len().min(y.len());
        if n == 0 || x[..n] != y[..n] {
            return Ok(x.is_empty() && y.is_empty());
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Compare two releases, folders that `mote export` made.
pub fn compare(old: &Path, new: &Path) -> Result<Comparison, String> {
    let (old, new) = (Release::open(old)?, Release::open(new)?);
    let mut c = Comparison { size: new.files.values().sum(), ..Default::default() };
    let mut changed = vec![];
    for (f, size) in &new.files {
        if old.files.get(f) != Some(size) || !same(&old.dir.join(f), &new.dir.join(f))? {
            changed.push(f);
        }
    }
    c.removed = old.files.keys().filter(|f| !new.files.contains_key(*f) && old.inside(f).is_none()).count();
    if let Some((p, _)) = &old.packs {
        c.removed += p.spots().keys().filter(|f| !new.has(f)).count();
    }
    if changed.is_empty() {
        return Ok(c);
    }
    let mut known = shop::Old::default();
    for f in old.files.keys() {
        known.add(&old.dir.join(f))?;
    }
    for f in &changed {
        let u = known.update(&new.dir.join(f))?;
        c.shop += u.download;
        c.shop_in_place += u.download_in_place;
        let raw = |from: u64, to: u64| u.pieces.iter().map(|p| (p.end as u64).min(to).saturating_sub((p.start as u64).max(from))).sum::<u64>();
        let Some(files) = new.inside(f) else {
            c.causes.push(Cause { name: f.to_string(), added: !old.files.contains_key(*f), size: new.files[*f], share: raw(0, u64::MAX) });
            continue;
        };
        let different: Vec<(&str, Spot)> = files.into_iter().filter(|(n, _)| new.read(n) != old.read(n)).collect();
        let begin = c.causes.len();
        c.causes.extend(different.iter().map(|(n, s)| Cause { name: n.to_string(), added: !old.has(n), size: s.size, share: 0 }));
        // New pieces in a row belong to what changed in them. When that is nothing, something beside them moved or went, or the index changed.
        let mut rest = 0;
        let mut runs: Vec<std::ops::Range<usize>> = vec![];
        for p in &u.pieces {
            match runs.last_mut() {
                Some(r) if r.end == p.start => r.end = p.end,
                _ => runs.push(p.clone()),
            }
        }
        for p in &runs {
            let (from, to) = (p.start as u64, p.end as u64);
            let part = |s: &Spot| (s.at + s.size).min(to).saturating_sub(s.at.max(from));
            let all: u64 = different.iter().map(|d| part(&d.1)).sum();
            if all == 0 {
                rest += to - from;
                continue;
            }
            for (i, d) in different.iter().enumerate() {
                c.causes[begin + i].share += (to - from) * part(&d.1) / all;
            }
        }
        if rest > 0 {
            c.causes.push(Cause { name: format!("{f}: the list of files, and neighbours of what moved or went away"), added: false, size: rest, share: rest });
        }
    }
    let paths = |r: &Release, names: &mut dyn Iterator<Item = &String>| names.map(|f| r.dir.join(f)).collect::<Vec<_>>();
    c.own = shop::own_download(&paths(&old, &mut old.files.keys()), &paths(&new, &mut changed.into_iter()))?;
    c.causes.sort_by(|a, b| (b.share, &a.name).cmp(&(a.share, &b.name)));
    Ok(c)
}

/// `850 bytes`, `12 KB`, `1.4 MB`.
pub fn amount(bytes: u64) -> String {
    match bytes {
        0..=999 => format!("{bytes} bytes"),
        1000..=999_999 => format!("{} KB", bytes.div_ceil(1000)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

impl Comparison {
    /// In one line.
    pub fn short(&self) -> String {
        if self.causes.is_empty() {
            return if self.removed == 0 { "nothing changed".into() } else { "nothing to download, files only went away".into() };
        }
        format!("{} on Steam and similar shops, {} from a folder made by `mote publish`; the whole release has {}", amount(self.shop), amount(self.own), amount(self.size))
    }
}

impl std::fmt::Display for Comparison {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        writeln!(f, "update: {}", self.short())?;
        if self.shop_in_place > self.shop * 2 {
            writeln!(f, "        up to {} in a shop that finds content only in its old place", amount(self.shop_in_place))?;
        }
        if self.causes.is_empty() {
            return Ok(());
        }
        let added = self.causes.iter().filter(|c| c.added).count();
        writeln!(f, "{} files changed, {added} added, {} removed. What the update consists of, before compression:", self.causes.len() - added, self.removed)?;
        for c in self.causes.iter().take(15) {
            writeln!(f, "  {:>9}  {}{}, {}", amount(c.share), c.name, if c.added { " (new)" } else { "" }, amount(c.size))?;
        }
        if self.causes.len() > 15 {
            let rest = &self.causes[15..];
            writeln!(f, "  {:>9}  {} more", amount(rest.iter().map(|c| c.share).sum()), rest.len())?;
        }
        Ok(())
    }
}
