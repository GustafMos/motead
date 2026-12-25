//! Making a release out of an older one and what is missing.

use crate::table::{read_recipe, Bundle, File, Place, Table, LATEST};
use crate::{files, tell, unpacked, Id, Latest};
use sha2::Digest;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Where a folder of updates is read from. A web address needs only GET requests for whole files, so any program for
/// that will do.
pub trait Source: Sync {
    /// Write the file `name` into `to`.
    fn get(&self, name: &str, to: &mut dyn Write) -> Result<(), String>;
}

/// A folder on this computer or in its network.
pub struct Folder(pub PathBuf);

impl Source for Folder {
    fn get(&self, name: &str, to: &mut dyn Write) -> Result<(), String> {
        let path = self.0.join(name);
        std::fs::File::open(&path).and_then(|mut f| std::io::copy(&mut f, to)).map(|_| ()).map_err(|e| tell(&path, e))
    }
}

/// A folder on a web server, fetched with `curl`, which Windows, macOS and most Linux systems have.
pub struct Web(pub String);

impl Source for Web {
    fn get(&self, name: &str, to: &mut dyn Write) -> Result<(), String> {
        let address = format!("{}/{name}", self.0.trim_end_matches('/'));
        let mut c = std::process::Command::new("curl");
        // No answer for a minute counts as broken off.
        c.args(["--fail", "--location", "--silent", "--show-error", "--proto", "=http,https", "--connect-timeout", "15", "--speed-limit", "1", "--speed-time", "60", "--url", &address]);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let mut child = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| format!("curl does not start: {e}"))?;
        let copied = std::io::copy(child.stdout.as_mut().expect("piped"), to);
        let mut said = String::new();
        let _ = child.stderr.take().expect("piped").read_to_string(&mut said);
        // Ends curl too when nobody listens any more.
        drop(child.stdout.take());
        let status = child.wait().map_err(|e| e.to_string())?;
        copied.map_err(|e| format!("{name}: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("{address}: {}", said.trim())) }
    }
}

/// What is going on, for a line that players see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Looking through the files that are here already.
    Reading { done: u64, all: u64 },
    Downloading { done: u64, all: u64 },
    /// Putting the new version together.
    Writing { done: u64, all: u64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Done {
    /// Bytes that were downloaded now.
    pub downloaded: u64,
    /// Bytes of the new version that were on this computer already.
    pub reused: u64,
}

const AT_ONCE: usize = 4;
const TRIES: usize = 3;

pub fn newest(source: &impl Source) -> Result<Latest, String> {
    let mut text = vec![];
    source.get(LATEST, &mut text)?;
    Latest::read(&text)
}

/// Make the version `latest` in the folder `into`, which appears only when it is whole and every file is as published.
/// `have` are releases on this computer, usually the installed one; they are only read, and may be damaged or changed.
/// `work` keeps downloads: after an interruption the next call goes on with them. It must be on the same disk as `into`,
/// and is deleted at the end.
pub fn install(source: &impl Source, latest: &Latest, have: &[&Path], work: &Path, into: &Path, say: &(dyn Fn(Progress) + Sync)) -> Result<Done, String> {
    std::fs::create_dir_all(work).map_err(|e| tell(work, e))?;
    let before = work.join("before");
    if !into.exists() && before.exists() {
        // The computer went off in the only moment without a version.
        std::fs::rename(&before, into).map_err(|e| tell(into, e))?;
    }
    let store = Store { source, work, now: AtomicU64::new(0) };
    let table = work.join(format!("{}.table", latest.table));
    store.fetch(&table, latest.table, &|_| ())?;
    let table = Table::read(&std::fs::read(&table).map_err(|e| tell(&table, e))?)?;
    let bundles: HashMap<Id, Bundle> = table.bundles.iter().map(|b| (b.id, *b)).collect();

    // Whole files that are here already, under any name.
    let wanted: HashSet<(u64, Id)> = table.files.iter().map(|f| (f.size, f.id)).collect();
    let sizes: HashSet<u64> = table.files.iter().map(|f| f.size).collect();
    let mut old = vec![];
    for dir in have {
        old.extend(files(dir).unwrap_or_default().into_iter().map(|(n, size)| (dir.join(n), size)));
    }
    let all: u64 = old.iter().map(|o| o.1).sum();
    let mut same: HashMap<Id, PathBuf> = HashMap::new();
    let (mut others, mut read) = (vec![], 0);
    for (path, size) in old {
        say(Progress::Reading { done: read, all });
        read += size;
        let id = if sizes.contains(&size) { id_of(&path).ok() } else { None };
        match id.filter(|id| wanted.contains(&(size, *id))) {
            Some(id) => _ = same.insert(id, path),
            None => others.push(path),
        }
    }

    let changed: Vec<&File> = table.files.iter().filter(|f| f.size > 0 && !same.contains_key(&f.id)).collect();
    let need = |places: &mut dyn Iterator<Item = Place>| -> Result<Vec<Bundle>, String> {
        let ids: std::collections::BTreeSet<Id> = places.map(|p| p.bundle).collect();
        ids.iter().map(|b| bundles.get(b).copied().ok_or("the list of files is damaged".to_string())).collect()
    };
    store.bundles(&need(&mut changed.iter().filter(|f| f.recipe).filter_map(|f| f.place))?, &|_, _| ())?;
    let mut shelf = Shelf::new(work, &bundles);
    let mut pieces: BTreeMap<&str, Vec<(Id, Place)>> = BTreeMap::new();
    for f in &changed {
        let place = f.place.ok_or("the list of files is damaged")?;
        let list = if f.recipe { read_recipe(&shelf.get(place)?).ok_or("a list of pieces is damaged")? } else { vec![(f.id, place)] };
        pieces.insert(&f.name, list);
    }

    // Pieces that are here in files which changed.
    let missing: HashMap<Id, Place> = pieces.values().flatten().copied().collect();
    let mut here: HashMap<Id, (usize, u64, u32)> = HashMap::new();
    if !missing.is_empty() {
        for (i, path) in others.iter().enumerate() {
            for (id, at, len) in crate::pieces(path).unwrap_or_default() {
                if missing.contains_key(&id) {
                    here.entry(id).or_insert((i, at, len));
                }
            }
        }
    }
    let list = need(&mut missing.iter().filter(|m| !here.contains_key(m.0)).map(|m| *m.1))?;
    store.bundles(&list, &|done, all| say(Progress::Downloading { done, all }))?;

    let aside = work.join("new");
    let _ = std::fs::remove_dir_all(&aside);
    let (mut written, mut reused) = (0, 0);
    let mut open: Option<(usize, std::fs::File)> = None;
    for f in &table.files {
        say(Progress::Writing { done: written, all: latest.size });
        let to = aside.join(&f.name);
        let err = |e: std::io::Error| tell(&to, e);
        std::fs::create_dir_all(to.parent().unwrap_or(&aside)).map_err(err)?;
        let mut out = Hashed { to: std::io::BufWriter::new(std::fs::File::create(&to).map_err(err)?), hash: sha2::Sha256::new() };
        if let Some(from) = same.get(&f.id).filter(|_| f.size > 0) {
            std::fs::File::open(from).and_then(|mut i| std::io::copy(&mut i, &mut out)).map_err(err)?;
            reused += f.size;
        }
        for (id, place) in pieces.get(&*f.name).into_iter().flatten() {
            if let Some((i, at, len)) = here.get(id) {
                let path = &others[*i];
                if open.as_ref().is_none_or(|o| o.0 != *i) {
                    open = Some((*i, std::fs::File::open(path).map_err(|e| tell(path, e))?));
                }
                let from = &mut open.as_mut().expect("just opened").1;
                let mut data = vec![0; *len as usize];
                from.seek(SeekFrom::Start(*at)).and_then(|_| from.read_exact(&mut data)).map_err(|e| tell(path, e))?;
                out.write_all(&data).map_err(err)?;
                reused += *len as u64;
            } else {
                out.write_all(&shelf.get(*place)?).map_err(err)?;
            }
        }
        out.flush().map_err(err)?;
        if Id::end(out.hash) != f.id {
            return Err(format!("{} did not come out as it was published. Try again", f.name));
        }
        drop(out.to);
        #[cfg(unix)]
        if f.runs {
            std::fs::set_permissions(&to, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(err)?;
        }
        written += f.size;
    }
    // Whatever is there goes in one step too, so that no half of it is left when that fails.
    let _ = std::fs::remove_dir_all(&before);
    if into.exists() {
        std::fs::rename(into, &before).map_err(|e| tell(into, e))?;
    }
    if let Some(p) = into.parent() {
        std::fs::create_dir_all(p).map_err(|e| tell(p, e))?;
    }
    if let Err(e) = std::fs::create_dir_all(&aside).and_then(|()| std::fs::rename(&aside, into)) {
        let _ = std::fs::rename(&before, into);
        return Err(tell(into, e));
    }
    // The version is there; what is left over does no harm.
    let _ = std::fs::remove_dir_all(work);
    Ok(Done { downloaded: store.now.into_inner(), reused })
}

fn id_of(path: &Path) -> std::io::Result<Id> {
    let mut out = Hashed { to: std::io::sink(), hash: sha2::Sha256::new() };
    std::io::copy(&mut std::fs::File::open(path)?, &mut out)?;
    Ok(Id::end(out.hash))
}

struct Hashed<W> {
    to: W,
    hash: sha2::Sha256,
}
impl<W: Write> Write for Hashed<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = self.to.write(data)?;
        self.hash.update(&data[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

/// Downloads in the folder `work`. A file with its final name is whole.
struct Store<'a, S> {
    source: &'a S,
    work: &'a Path,
    now: AtomicU64,
}

impl<S: Source> Store<'_, S> {
    /// `add` hears of every byte, and of bytes that do not count after all.
    fn fetch(&self, to: &Path, id: Id, add: &dyn Fn(i64)) -> Result<(), String> {
        if to.is_file() {
            // It may come from a computer that lost its power.
            if id_of(to).is_ok_and(|i| i == id) {
                return Ok(());
            }
            std::fs::remove_file(to).map_err(|e| tell(to, e))?;
        }
        let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let part = to.with_extension("part");
        let mut trouble = String::new();
        for _ in 0..TRIES {
            let mut count = 0;
            let result = std::fs::File::create(&part).map_err(|e| tell(&part, e)).and_then(|f| {
                let mut out = Hashed { to: Told { to: f, add, count: &mut count }, hash: sha2::Sha256::new() };
                self.source.get(&name, &mut out)?;
                Ok(Id::end(out.hash))
            });
            match result {
                Ok(i) if i == id => {
                    self.now.fetch_add(count as u64, Ordering::Relaxed);
                    return std::fs::rename(&part, to).map_err(|e| tell(to, e));
                }
                Ok(_) => trouble = format!("{name} arrived damaged"),
                Err(e) => trouble = e,
            }
            add(-count);
        }
        let _ = std::fs::remove_file(part);
        Err(trouble)
    }

    fn bundles(&self, list: &[Bundle], say: &(dyn Fn(u64, u64) + Sync)) -> Result<(), String> {
        let all: u64 = list.iter().map(|b| b.size as u64).sum();
        let (next, done) = (AtomicUsize::new(0), Mutex::new(0i64));
        let trouble = Mutex::new(None);
        std::thread::scope(|s| {
            for _ in 0..AT_ONCE.min(list.len()) {
                s.spawn(|| {
                    while let Some(b) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let mine = std::cell::Cell::new(0);
                        let add = |n: i64| {
                            mine.set(mine.get() + n);
                            let mut d = done.lock().unwrap();
                            *d += n;
                            say((*d).max(0) as u64, all);
                        };
                        match self.fetch(&self.work.join(format!("{}.bundle", b.id)), b.id, &add) {
                            // One that was there from the last time.
                            Ok(()) => add(b.size as i64 - mine.get()),
                            Err(e) => {
                                // The others stop after the file they are at.
                                next.store(list.len(), Ordering::Relaxed);
                                trouble.lock().unwrap().get_or_insert(e);
                            }
                        }
                    }
                });
            }
        });
        trouble.into_inner().unwrap().map_or(Ok(()), Err)
    }
}

struct Told<'a> {
    to: std::fs::File,
    add: &'a dyn Fn(i64),
    count: &'a mut i64,
}
impl Write for Told<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = self.to.write(data)?;
        *self.count += n as i64;
        (self.add)(n as i64);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

pub(crate) fn open_bundle(path: &Path, bundle: &Bundle) -> Result<Vec<u8>, String> {
    let data = std::fs::read(path).map_err(|e| tell(path, e))?;
    unpacked(&data, bundle.raw as u64).filter(|d| d.len() == bundle.raw as usize).ok_or_else(|| tell(path, "damaged"))
}

/// Bundles that were just used, unpacked.
struct Shelf<'a> {
    work: &'a Path,
    bundles: &'a HashMap<Id, Bundle>,
    open: VecDeque<(Id, Arc<Vec<u8>>)>,
}

impl<'a> Shelf<'a> {
    fn new(work: &'a Path, bundles: &'a HashMap<Id, Bundle>) -> Self {
        Shelf { work, bundles, open: VecDeque::new() }
    }
    fn get(&mut self, p: Place) -> Result<Vec<u8>, String> {
        let damaged = "the list of files is damaged";
        let data = match self.open.iter().find(|o| o.0 == p.bundle) {
            Some(o) => o.1.clone(),
            None => {
                let d = Arc::new(open_bundle(&self.work.join(format!("{}.bundle", p.bundle)), self.bundles.get(&p.bundle).ok_or(damaged)?)?);
                self.open.push_front((p.bundle, d.clone()));
                self.open.truncate(8);
                d
            }
        };
        Ok(data.get(p.at as usize..p.at as usize + p.len as usize).ok_or(damaged)?.to_vec())
    }
}
