//! One or several files that hold all files of a release, laid out so that updates stay small: a change must not move
//! what stands behind it, and what changes often stands together. docs/UPDATES.md has the reasons.

use mote_core::AssetSource;
use std::collections::BTreeMap;
use std::sync::Arc;

/// At the very end, behind the length of the index.
const MAGIC: &[u8; 8] = b"MOTEPK02";
/// The pack that has the index of all.
pub const MAIN: &str = "game.pack";
/// Larger releases get several packs, because shops write a whole file anew when something in it changes.
pub const LARGE: u64 = 256 << 20;
/// The size of the pieces that shops compare.
const PIECE: u64 = 1 << 20;
/// So much belongs together before an empty rest of a piece keeps the next files in their places.
const GROUP: u64 = 16 * PIECE;

/// What is changed most often between two versions. It stands at the end, beside the index, which changes with it.
const LIVELY: &[&str] = &["scene", "html", "css", "toml", "json", "anim", "frames", "tileset", "tiles", "mat", "env", "loot", "wgsl", "svg", "txt", "csv", "id"];

fn lively(name: &str, size: u64) -> bool {
    size < PIECE && name.rsplit_once('.').is_some_and(|(_, e)| LIVELY.iter().any(|l| e.eq_ignore_ascii_case(l)))
}

fn hash(name: &str) -> u64 {
    mote_core::snapshot::fingerprint(name.as_bytes())
}

/// A pack before it is written.
struct Plan<'a> {
    /// The name of its file.
    file: String,
    /// Name, size, and empty bytes before it.
    files: Vec<(&'a str, u64, u32)>,
}

/// Decide by names and sizes alone, so that the same files always give the same packs. The first one is [`MAIN`].
fn plan<'a>(files: &[(&'a str, u64)], large: u64) -> Vec<Plan<'a>> {
    let (last, first): (Vec<_>, Vec<_>) = files.iter().copied().partition(|(n, s)| lively(n, *s));
    let mut parts: Vec<(String, Vec<(&str, u64)>)> = vec![];
    if files.iter().map(|f| f.1).sum::<u64>() <= large {
        parts.push((String::new(), first));
    } else {
        split("", first, large, &mut parts);
    }
    // What was left at the top goes with the index, when it did not have to be split itself.
    let main = parts.iter().position(|p| p.0.is_empty()).map(|i| parts.remove(i).1).unwrap_or_default();
    parts.sort();
    let mut taken = std::collections::BTreeSet::new();
    let mut out = vec![Plan { file: MAIN.into(), files: spaced(main, last) }];
    for (name, files) in parts {
        let plain: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let mut file = format!("game-{plain}.pack");
        while !taken.insert(file.clone()) {
            file.insert(5, '_');
        }
        out.push(Plan { file, files: spaced(files, vec![]) });
    }
    out
}

/// Cut a folder into packs along its folders, and what lies loose in it by names.
fn split<'a>(folder: &str, files: Vec<(&'a str, u64)>, large: u64, out: &mut Vec<(String, Vec<(&'a str, u64)>)>) {
    let sum = |f: &[(&str, u64)]| f.iter().map(|f| f.1).sum::<u64>();
    if files.len() < 2 || sum(&files) <= large {
        return out.push((folder.into(), files));
    }
    let mut folders: BTreeMap<&str, Vec<(&str, u64)>> = BTreeMap::new();
    let mut loose = vec![];
    for f in files {
        let inner = if folder.is_empty() { f.0 } else { &f.0[folder.len() + 1..] };
        match inner.split_once('/') {
            Some((d, _)) => folders.entry(&f.0[..f.0.len() - inner.len() + d.len()]).or_default().push(f),
            None => loose.push(f),
        }
    }
    for (d, files) in folders {
        if sum(&files) > large / 8 { split(d, files, large, out) } else { loose.extend(files) }
    }
    loose.sort();
    // A power of two, so that a file seldom changes its pack when the folder grows.
    let count = sum(&loose).div_ceil(large).next_power_of_two();
    if count == 1 {
        return if loose.is_empty() { } else { out.push((folder.into(), loose)) };
    }
    for i in 0..count {
        let some: Vec<_> = loose.iter().copied().filter(|f| hash(f.0) % count == i).collect();
        if !some.is_empty() {
            out.push((format!("{folder}.{i}"), some));
        }
    }
}

/// Leave the rest of a piece empty now and then, so that a file that grows moves few others. Where that happens is up
/// to names, not to places, or it would happen elsewhere after every change.
fn spaced<'a>(files: Vec<(&'a str, u64)>, last: Vec<(&'a str, u64)>) -> Vec<(&'a str, u64, u32)> {
    let (mut at, mut group) = (0u64, 0u64);
    let quiet = files.len();
    let mut out = vec![];
    for (i, (name, size)) in files.into_iter().chain(last).enumerate() {
        let gap = if group >= GROUP && (hash(name) % 4 == 0 || i == quiet) {
            group = 0;
            at.next_multiple_of(PIECE) - at
        } else {
            0
        };
        at += gap + size;
        group += gap + size;
        out.push((name, size, gap as u32));
    }
    out
}

/// Sizes instead of places, so that a file that grows changes one entry.
fn index(plans: &[Plan]) -> Vec<u8> {
    let mut out = (plans.len() as u32).to_le_bytes().to_vec();
    let text = |out: &mut Vec<u8>, t: &str| {
        out.extend((t.len() as u32).to_le_bytes());
        out.extend(t.as_bytes());
    };
    for p in plans {
        text(&mut out, &p.file);
        out.extend((p.files.len() as u32).to_le_bytes());
        for (name, size, gap) in &p.files {
            text(&mut out, name);
            out.extend(size.to_le_bytes());
            out.extend(gap.to_le_bytes());
        }
    }
    out.extend((out.len() as u32).to_le_bytes());
    out.extend(MAGIC);
    out
}

/// Everything in one pack.
pub fn build_pack<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Vec<u8> {
    build_packs(files, u64::MAX).remove(0).1
}

/// Packs in memory with the names of their files, [`MAIN`] first; more than one when all is larger than `large`.
pub fn build_packs<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>, large: u64) -> Vec<(String, Vec<u8>)> {
    let files: BTreeMap<&str, &[u8]> = files.into_iter().collect();
    let plans = plan(&files.iter().map(|(n, d)| (*n, d.len() as u64)).collect::<Vec<_>>(), large);
    let mut out: Vec<(String, Vec<u8>)> = plans
        .iter()
        .map(|p| {
            let mut data = vec![];
            for (name, _, gap) in &p.files {
                data.resize(data.len() + *gap as usize, 0);
                data.extend(files[name]);
            }
            (p.file.clone(), data)
        })
        .collect();
    out[0].1.extend(index(&plans));
    out
}

/// A file that goes into a pack.
#[cfg(not(target_arch = "wasm32"))]
pub enum Content {
    Here(Vec<u8>),
    /// On disk, with its size. Large games do not fit into memory.
    There(std::path::PathBuf, u64),
}

#[cfg(not(target_arch = "wasm32"))]
impl Content {
    pub fn size(&self) -> u64 {
        match self {
            Content::Here(d) => d.len() as u64,
            Content::There(_, size) => *size,
        }
    }
    pub fn write(&self, to: &mut impl std::io::Write) -> Result<(), String> {
        match self {
            Content::Here(d) => to.write_all(d).map_err(|e| e.to_string()),
            Content::There(path, size) => {
                let n = std::fs::File::open(path).and_then(|mut f| std::io::copy(&mut f, to)).map_err(|e| format!("{}: {e}", path.display()))?;
                if n == *size { Ok(()) } else { Err(format!("{} changed while it was packed", path.display())) }
            }
        }
    }
}

/// Write the packs of a release into a folder.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_packs(dir: &std::path::Path, files: &BTreeMap<String, Content>, large: u64) -> Result<(), String> {
    use std::io::Write;
    let plans = plan(&files.iter().map(|(n, c)| (n.as_str(), c.size())).collect::<Vec<_>>(), large);
    for (i, p) in plans.iter().enumerate() {
        let path = dir.join(&p.file);
        let err = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut to = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&path).map_err(err)?);
        for (name, _, gap) in &p.files {
            to.write_all(&vec![0; *gap as usize]).map_err(err)?;
            files[*name].write(&mut to)?;
        }
        if i == 0 {
            to.write_all(&index(&plans)).map_err(err)?;
        }
        to.flush().map_err(err)?;
    }
    Ok(())
}

enum Part {
    Memory(Arc<[u8]>),
    #[cfg(not(target_arch = "wasm32"))]
    File(std::fs::File),
}

/// Where a file of the release stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Which pack, in the order of [`PackAssets::packs`].
    pub pack: usize,
    pub at: u64,
    pub size: u64,
}

/// All files of a release, read-only.
pub struct PackAssets {
    parts: Vec<Part>,
    names: Vec<String>,
    files: BTreeMap<String, Spot>,
}

impl PackAssets {
    /// A release with one pack, in memory.
    pub fn open(data: Arc<[u8]>) -> Result<PackAssets, String> {
        Self::from_memory(vec![(MAIN.into(), data)])
    }

    /// Packs in memory with their names, [`MAIN`] first.
    pub fn from_memory(packs: Vec<(String, Arc<[u8]>)>) -> Result<PackAssets, String> {
        let size = |i: usize| packs.get(i).map(|p| p.1.len() as u64);
        let main = &packs.first().ok_or("no game pack")?.1;
        let (names, files) = Self::index(main).ok_or(DAMAGED)?;
        // They may come in any order.
        let mut parts = vec![];
        for (i, n) in names.iter().enumerate() {
            let k = if i == 0 { 0 } else { packs.iter().position(|p| p.0 == *n).ok_or_else(|| format!("{n} is missing"))? };
            parts.push((Part::Memory(packs[k].1.clone()), size(k).unwrap_or(0)));
        }
        Self::checked(parts, names, files)
    }

    /// Read from disk what is needed, when it is needed. The other packs lie beside the main one.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_file(main: &std::path::Path) -> Result<PackAssets, String> {
        use std::io::{Read, Seek, SeekFrom};
        let open = |path: &std::path::Path| {
            let err = |e: std::io::Error| match e.kind() {
                std::io::ErrorKind::NotFound => format!("{} is missing. A game consists of all files that were delivered together.", path.display()),
                _ => format!("{}: {e}", path.display()),
            };
            let f = std::fs::File::open(path).map_err(err)?;
            let size = f.metadata().map_err(err)?.len();
            Ok::<_, String>((f, size))
        };
        let (mut f, size) = open(main)?;
        let mut tail = || {
            let mut end = [0; 12];
            f.seek(SeekFrom::End(-12)).ok()?;
            f.read_exact(&mut end).ok()?;
            let n = u32::from_le_bytes(end[..4].try_into().ok()?) as u64 + 12;
            f.seek(SeekFrom::Start(size.checked_sub(n)?)).ok()?;
            let mut data = vec![0; n as usize];
            f.read_exact(&mut data).ok()?;
            Self::index(&data)
        };
        let (names, files) = tail().ok_or_else(|| format!("{}: {DAMAGED}", main.display()))?;
        let mut parts = vec![(Part::File(f), size)];
        for n in &names[1..] {
            let (f, size) = open(&main.with_file_name(n))?;
            parts.push((Part::File(f), size));
        }
        Self::checked(parts, names, files)
    }

    fn checked(parts: Vec<(Part, u64)>, names: Vec<String>, files: BTreeMap<String, Spot>) -> Result<PackAssets, String> {
        if files.values().any(|s| s.at.checked_add(s.size).is_none_or(|end| end > parts[s.pack].1)) {
            return Err(DAMAGED.into());
        }
        Ok(PackAssets { parts: parts.into_iter().map(|p| p.0).collect(), names, files })
    }

    /// From the end of the main pack.
    #[allow(clippy::type_complexity)]
    fn index(data: &[u8]) -> Option<(Vec<String>, BTreeMap<String, Spot>)> {
        let data = data.strip_suffix(MAGIC)?;
        let (data, size) = data.split_at_checked(data.len().checked_sub(4)?)?;
        let size = u32::from_le_bytes(size.try_into().ok()?) as usize;
        let mut r = mote_core::value::Reader::new(&data[data.len().checked_sub(size)?..]);
        let (mut names, mut files) = (vec![], BTreeMap::new());
        for pack in 0..r.u32()? as usize {
            let name = r.str()?.to_string();
            if name.contains(['/', '\\', ':']) || name.starts_with('.') {
                return None;
            }
            names.push(name);
            let mut at = 0u64;
            for _ in 0..r.u32()? {
                let (name, size, gap) = (r.str()?.to_string(), r.u64()?, r.u32()?);
                at = at.checked_add(gap as u64)?;
                files.insert(name, Spot { pack, at, size });
                at = at.checked_add(size)?;
            }
        }
        (!names.is_empty()).then_some((names, files))
    }

    /// Names of the files that hold the release.
    pub fn packs(&self) -> &[String] {
        &self.names
    }
    pub fn spots(&self) -> &BTreeMap<String, Spot> {
        &self.files
    }
}

const DAMAGED: &str = "damaged or incomplete game pack";

impl AssetSource for PackAssets {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        let s = self.files.get(path)?;
        match &self.parts[s.pack] {
            Part::Memory(d) => Some(d[s.at as usize..(s.at + s.size) as usize].into()),
            #[cfg(not(target_arch = "wasm32"))]
            Part::File(f) => {
                let mut data = vec![0; s.size as usize];
                read_at(f, &mut data, s.at).ok()?;
                Some(data.into())
            }
        }
    }
    fn list(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
}

#[cfg(unix)]
fn read_at(f: &std::fs::File, data: &mut [u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, data, at)
}
#[cfg(windows)]
fn read_at(f: &std::fs::File, mut data: &mut [u8], mut at: u64) -> std::io::Result<()> {
    while !data.is_empty() {
        match std::os::windows::fs::FileExt::seek_read(f, data, at)? {
            0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            n => (data, at) = (&mut data[n..], at + n as u64),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<'a>(p: &Plan<'a>) -> Vec<&'a str> {
        p.files.iter().map(|f| f.0).collect()
    }

    #[test]
    fn small_games_have_one_pack_with_texts_at_the_end() {
        let p = plan(&[("a.scene", 5), ("b.png", 7), ("huge.json", 9 << 20), ("mote.toml", 3), ("z.ogg", 2)], LARGE);
        assert_eq!(p.len(), 1);
        assert_eq!(names(&p[0]), ["b.png", "huge.json", "z.ogg", "a.scene", "mote.toml"]);
        assert!(p[0].files.iter().all(|f| f.2 == 0));
    }

    #[test]
    fn large_games_are_split_along_folders() {
        const MB: u64 = 1 << 20;
        let loose: Vec<String> = (0..80).map(|i| format!("art/{i:02}.png")).collect();
        let mut files: Vec<(&str, u64)> = loose.iter().map(|n| (n.as_str(), 10 * MB)).collect();
        files.extend([("art/deep/a.mesh", 200 * MB), ("art/tiny/b.mesh", MB), ("a b/c.ogg", 100 * MB), ("a-b/c.ogg", 100 * MB), ("main.scene", 1000), ("film.mp4", 900 * MB)]);
        files.sort();
        let p = plan(&files, LARGE);
        let packs: Vec<&str> = p.iter().map(|p| p.file.as_str()).collect();
        assert_eq!(packs[0], MAIN);
        for n in ["game-art-deep.pack", "game-a-b.pack", "game-_a-b.pack", "game-art-0.pack", "game-art-3.pack"] {
            assert!(packs.contains(&n), "{n} is not in {packs:?}");
        }
        let mut all: Vec<&str> = p.iter().flat_map(names).collect();
        all.sort();
        assert!(all.iter().eq(files.iter().map(|f| &f.0)));
        assert!(names(&p[0]).contains(&"main.scene"));
    }

    /// Where every file stands, by name.
    fn spots(files: &[(&str, u64)]) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for p in plan(files, LARGE) {
            let mut at = 0;
            for (n, size, gap) in p.files {
                at += gap as u64;
                out.insert(n.to_string(), at % PIECE);
                at += size;
            }
        }
        out
    }

    #[test]
    fn a_file_that_grows_moves_few_others() {
        let all: Vec<String> = (0..200).map(|i| format!("art/{i:03}.png")).collect();
        let mut files: Vec<(&str, u64)> = all.iter().map(|n| (n.as_str(), 900_000)).collect();
        let before = spots(&files);
        files[60].1 += 1000;
        let moved = spots(&files).iter().filter(|(n, at)| before[*n] != **at).count();
        assert!((1..60).contains(&moved), "{moved} files moved within their pieces");
    }

    #[test]
    fn packs_are_read_as_they_were_written() {
        let data: Vec<(String, Vec<u8>)> = (0..40u8).map(|i| (format!("d{}/{i}.png", i % 3), vec![i; 3000 + i as usize])).chain([("mote.toml".to_string(), b"name".to_vec())]).collect();
        let files = || data.iter().map(|(n, d)| (n.as_str(), &d[..]));
        let same = |a: &PackAssets| {
            assert_eq!(a.list().len(), data.len());
            data.iter().for_each(|(n, d)| assert_eq!(&*a.read(n).unwrap(), &d[..], "{n}"));
            assert!(a.read("nothing").is_none());
        };
        let one = build_pack(files());
        same(&PackAssets::open(one.clone().into()).unwrap());
        assert_eq!(one, build_pack(files().collect::<Vec<_>>().into_iter().rev()));
        for cut in [0, 5, 12, one.len() / 2, one.len() - 1] {
            assert!(PackAssets::open(one[..cut].into()).is_err());
        }

        let mut several = build_packs(files(), 50_000);
        assert!(several.len() > 2);
        let dir = std::env::temp_dir().join(format!("mote-packs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write_packs(&dir, &data.iter().map(|(n, d)| (n.clone(), Content::Here(d.clone()))).collect(), 50_000).unwrap();
        for (n, d) in &several {
            assert_eq!(&std::fs::read(dir.join(n)).unwrap(), d, "{n}");
        }
        same(&PackAssets::open_file(&dir.join(MAIN)).unwrap());
        several[1..].reverse();
        same(&PackAssets::from_memory(several.iter().map(|(n, d)| (n.clone(), d[..].into())).collect()).unwrap());
        std::fs::write(dir.join(&several[1].0), b"short").unwrap();
        assert!(PackAssets::open_file(&dir.join(MAIN)).err().unwrap().contains("damaged"));
        std::fs::remove_file(dir.join(&several[1].0)).unwrap();
        assert!(PackAssets::open_file(&dir.join(MAIN)).err().unwrap().contains("missing"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
