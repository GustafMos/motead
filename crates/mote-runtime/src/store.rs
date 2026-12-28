//! Where saved games and user data are kept, and how the game uses them.

use crate::timeline::Edit;
use crate::Game;
use mote_core::saves::{read_info, SaveInfo, SaveRequest, User};
use mote_core::value::Reader;
use mote_core::world::Level;
use mote_core::{NodeId, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

pub trait Store {
    /// User data and the saved games that exist.
    fn user(&self) -> User;
    fn read(&self, slot: &str) -> Result<Vec<u8>, String>;
    /// May finish later; problems are told by [`Store::problems`].
    fn write(&self, slot: &str, data: Vec<u8>);
    fn delete(&self, slot: &str);
    fn write_data(&self, data: &BTreeMap<String, Value>);
    /// Wait until everything is written.
    fn finish(&self) {}
    fn problems(&self) -> Vec<String> {
        vec![]
    }
}

/// Keeps everything in memory, over another store that it only reads. For tests, and for trying
/// things without touching the files of the player.
#[derive(Default)]
pub struct MemoryStore {
    under: Option<Rc<dyn Store>>,
    saves: RefCell<BTreeMap<String, Option<Vec<u8>>>>,
    data: RefCell<Option<BTreeMap<String, Value>>>,
}

impl MemoryStore {
    pub fn over(under: Rc<dyn Store>) -> MemoryStore {
        MemoryStore { under: Some(under), ..Default::default() }
    }
}

impl Store for MemoryStore {
    fn user(&self) -> User {
        let mut u = self.under.as_ref().map(|s| s.user()).unwrap_or_default();
        for (slot, s) in self.saves.borrow().iter() {
            match s.as_deref().map(read_info) {
                Some(Ok(i)) => u.saves.insert(slot.clone(), i),
                _ => u.saves.remove(slot),
            };
        }
        if let Some(d) = &*self.data.borrow() {
            u.data = d.clone();
        }
        u
    }
    fn read(&self, slot: &str) -> Result<Vec<u8>, String> {
        match (self.saves.borrow().get(slot), &self.under) {
            (Some(Some(d)), _) => Ok(d.clone()),
            (None, Some(s)) => s.read(slot),
            _ => Err(format!("there is no saved game `{slot}`")),
        }
    }
    fn write(&self, slot: &str, data: Vec<u8>) {
        self.saves.borrow_mut().insert(slot.into(), Some(data));
    }
    fn delete(&self, slot: &str) {
        self.saves.borrow_mut().insert(slot.into(), None);
    }
    fn write_data(&self, data: &BTreeMap<String, Value>) {
        *self.data.borrow_mut() = Some(data.clone());
    }
}

/// User data as a file: an 8 byte fingerprint, then the values.
pub fn encode_data(data: &BTreeMap<String, Value>) -> Vec<u8> {
    let mut v = vec![];
    Value::from(data.clone()).encode(&mut v);
    [&mote_core::snapshot::fingerprint(&v).to_le_bytes()[..], &v].concat()
}
pub fn decode_data(b: &[u8]) -> Option<BTreeMap<String, Value>> {
    let (sum, v) = b.split_at_checked(8)?;
    let same = mote_core::snapshot::fingerprint(v).to_le_bytes() == *sum;
    same.then(|| Reader::new(v).value()?.as_map().cloned())?
}

#[cfg(not(target_arch = "wasm32"))]
pub use files::FileStore;

#[cfg(not(target_arch = "wasm32"))]
mod files {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Arc, Mutex};

    enum Job {
        Write(PathBuf, Vec<u8>),
        Delete(PathBuf),
        Tell(Sender<()>),
    }

    /// One file per saved game in a folder. A thread writes, so the game does not wait. A file is
    /// complete before it replaces the old one, and the old one stays as `.bak`, which is used
    /// when the new one turns out damaged.
    pub struct FileStore {
        dir: PathBuf,
        jobs: Option<Sender<Job>>,
        thread: Option<std::thread::JoinHandle<()>>,
        problems: Arc<Mutex<Vec<String>>>,
    }

    const DATA: &str = "user.data";

    impl FileStore {
        pub fn new(dir: impl Into<PathBuf>) -> FileStore {
            let (jobs, rx) = channel();
            let problems = Arc::new(Mutex::new(vec![]));
            let p = problems.clone();
            let thread = std::thread::spawn(move || {
                for j in rx {
                    let done = match j {
                        Job::Write(path, data) => write(&path, &data).map_err(|e| format!("{} was not saved: {e}", path.display())),
                        Job::Delete(path) => {
                            let _ = std::fs::remove_file(path.with_extension("save.bak"));
                            match std::fs::remove_file(&path) {
                                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{} was not deleted: {e}", path.display())),
                                _ => Ok(()),
                            }
                        }
                        Job::Tell(t) => {
                            let _ = t.send(());
                            Ok(())
                        }
                    };
                    if let (Err(e), Ok(mut p)) = (done, p.lock()) {
                        p.push(e);
                    }
                }
            });
            FileStore { dir: dir.into(), jobs: Some(jobs), thread: Some(thread), problems }
        }
        fn send(&self, j: Job) {
            let _ = self.jobs.as_ref().expect("until drop").send(j);
        }
        fn path(&self, slot: &str) -> PathBuf {
            self.dir.join(format!("{slot}.save"))
        }
        fn problem(&self, text: String) {
            self.problems.lock().unwrap_or_else(|e| e.into_inner()).push(text);
        }
    }

    fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        let end = path.extension().unwrap_or_default().to_string_lossy().to_string();
        let (new, bak) = (path.with_extension(format!("{end}.new")), path.with_extension(format!("{end}.bak")));
        let mut f = std::fs::File::create(&new)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        if path.exists() {
            std::fs::rename(path, &bak)?;
        }
        std::fs::rename(&new, path)
    }

    /// The file, or the one before it when it is missing or damaged.
    fn read<T>(path: &Path, check: impl Fn(Vec<u8>) -> Option<T>) -> Option<(T, bool)> {
        let get = |p: &Path| std::fs::read(p).ok().and_then(&check);
        let bak = PathBuf::from(format!("{}.bak", path.display()));
        get(path).map(|t| (t, false)).or_else(|| get(&bak).map(|t| (t, true)))
    }

    impl Store for FileStore {
        fn user(&self) -> User {
            self.finish();
            let mut u = User::default();
            let data = self.dir.join(DATA);
            match read(&data, |b| decode_data(&b)) {
                Some((d, _)) => u.data = d,
                None if data.exists() => self.problem(format!("{} is damaged, so options start again from their defaults", data.display())),
                None => {}
            }
            for f in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                let Some(slot) = name.strip_suffix(".save").or_else(|| name.strip_suffix(".save.bak")) else { continue };
                if u.saves.contains_key(slot) || mote_core::saves::check_slot(slot).is_err() {
                    continue;
                }
                match read(&self.path(slot), |b| read_info(&b).ok()) {
                    Some((i, _)) => {
                        u.saves.insert(slot.into(), i);
                    }
                    None => self.problem(format!("{} is damaged or from a newer version", f.path().display())),
                }
            }
            u
        }
        fn read(&self, slot: &str) -> Result<Vec<u8>, String> {
            self.finish();
            let path = self.path(slot);
            match read(&path, |b| read_info(&b).is_ok().then_some(b)) {
                Some((b, old)) => {
                    if old {
                        self.problem(format!("{} is damaged; the one saved before it was loaded", path.display()));
                    }
                    Ok(b)
                }
                None => Err(match std::fs::read(&path) {
                    Ok(b) => read_info(&b).err().unwrap_or_default(),
                    Err(_) => format!("there is no saved game `{slot}`"),
                }),
            }
        }
        fn write(&self, slot: &str, data: Vec<u8>) {
            self.send(Job::Write(self.path(slot), data));
        }
        fn delete(&self, slot: &str) {
            self.send(Job::Delete(self.path(slot)));
        }
        fn write_data(&self, data: &BTreeMap<String, Value>) {
            self.send(Job::Write(self.dir.join(DATA), encode_data(data)));
        }
        fn finish(&self) {
            let (tx, rx) = channel();
            self.send(Job::Tell(tx));
            let _ = rx.recv();
        }
        fn problems(&self) -> Vec<String> {
            std::mem::take(&mut *self.problems.lock().unwrap_or_else(|e| e.into_inner()))
        }
    }

    impl Drop for FileStore {
        fn drop(&mut self) {
            self.jobs = None;
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

/// Saved games of a project under development, apart from those of its releases.
#[cfg(not(target_arch = "wasm32"))]
pub fn project_storage(root: &std::path::Path) -> crate::Storage {
    crate::Storage(Rc::new(FileStore::new(root.join(".mote/saves"))))
}

/// Slot that the engine writes by itself.
pub const AUTO: &str = "auto";

impl Game {
    /// Do what scripts asked for during the tick.
    pub(crate) fn serve_saves(&mut self) {
        self.autosave();
        for r in std::mem::take(&mut self.world.requests) {
            let done = match r {
                SaveRequest::Write { slot, title, data } => self.save_as(&slot, title, data),
                SaveRequest::Delete { slot } => self.delete_save(&slot),
                // Whatever was asked after it belonged to the game that is gone.
                #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
                SaveRequest::Load { .. } if self.net.session.as_ref().is_some_and(|s| !s.hosting()) => Err("only the host can load a saved game while others play along".into()),
                SaveRequest::Load { slot } => match self.load(&slot) {
                    Ok(_) => {
                        #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
                        self.net_reloaded();
                        break;
                    }
                    e => e.map(|_| ()),
                },
            };
            if let Err(e) = done {
                self.world.save_problem.clone_from(&e);
                self.world.error("save", NodeId::NONE, e);
            }
        }
        if self.world.user_rev != self.user_written {
            self.user_written = self.world.user_rev;
            self.options.store.0.write_data(&self.world.user.data);
        }
        for p in self.options.store.0.problems() {
            self.world.save_problem.clone_from(&p);
            self.world.error("save", NodeId::NONE, p);
        }
    }

    fn autosave(&mut self) {
        let every = self.world.settings.save.autosave;
        if every <= 0.0 || self.world.paused {
            return;
        }
        self.unsaved += 1;
        if self.unsaved as f64 >= every * self.world.settings.tick_rate as f64 {
            self.save_auto();
        }
    }
    fn save_auto(&mut self) {
        self.unsaved = 0;
        if !self.world.settings.save.exclude.contains(&self.world.current_scene) {
            if let Err(e) = self.save_as(AUTO, String::new(), BTreeMap::new()) {
                self.world.error("save", NodeId::NONE, e);
            }
        }
    }

    /// Hosts call this when the player leaves. Waits until everything is written.
    pub fn close(&mut self) {
        if self.unsaved > 0 {
            self.save_auto();
        }
        self.serve_saves();
        self.options.store.0.finish();
        for p in self.options.store.0.problems() {
            self.world.error("save", NodeId::NONE, p);
        }
    }

    /// Save the running game as it is now.
    pub fn save_as(&mut self, slot: &str, title: String, data: BTreeMap<String, Value>) -> Result<(), String> {
        mote_core::saves::check_slot(slot)?;
        let mut info = SaveInfo { title, data, date: (self.options.date)(), ..Default::default() };
        let bytes = self.world.write_save(&mut info);
        self.options.store.0.write(slot, bytes);
        self.edit(Edit::Saved { slot: slot.into(), info: Some(pack(&info.to_value())) }).map(|_| ())
    }

    pub fn delete_save(&mut self, slot: &str) -> Result<(), String> {
        mote_core::saves::check_slot(slot)?;
        self.options.store.0.delete(slot);
        self.edit(Edit::Saved { slot: slot.into(), info: None }).map(|_| ())
    }

    /// Continue a saved game. The recording starts anew there; the course that was left is in
    /// [`Game::take_abandoned`]. Returns what was adapted to this version of the project.
    pub fn load(&mut self, slot: &str) -> Result<Vec<String>, String> {
        mote_core::saves::check_slot(slot)?;
        let data = self.options.store.0.read(slot)?;
        mote_core::busy::expect_load();
        let report = self.begin_with(&Begin { user: pack(&self.world.user.to_value()), save: base64(&data), ..Default::default() }).map_err(|e| format!("{slot}: {e}"))?;
        self.world.log(Level::Info, "save", NodeId::NONE, format!("loaded `{slot}`{}", if report.is_empty() { String::new() } else { format!(", adapted: {}", report.join("; ")) }));
        Ok(report)
    }

    pub(crate) fn begin_with(&mut self, b: &Begin) -> Result<Vec<String>, String> {
        let report = if b.moment.is_empty() {
            self.world.load_save(&unbase64(&b.save).ok_or("damaged text")?)?
        } else {
            self.world.load_shared(&b.moment)?;
            vec![]
        };
        self.time.begin_again(self.world.tick, b.clone());
        self.unsaved = 0;
        #[cfg(not(target_arch = "wasm32"))]
        self.base_is_now();
        self.snapshot();
        Ok(report)
    }
}

/// How a recording starts when it is not simply the start of the project.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Begin {
    /// User data and the list of saved games.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    /// The saved game that was loaded.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub save: String,
    /// State of the host's computer, when the game was joined.
    #[serde(default, with = "text", skip_serializing_if = "<[u8]>::is_empty")]
    pub moment: Arc<[u8]>,
    /// What was known of Steam.
    #[serde(default, skip_serializing_if = "mote_steam::Facts::is_empty")]
    pub steam: mote_steam::Facts,
}

/// Bytes as base64.
mod text {
    use super::*;
    pub fn serialize<S: serde::Serializer>(b: &Arc<[u8]>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&base64(b))
    }
    pub fn deserialize<'a, D: serde::Deserializer<'a>>(d: D) -> Result<Arc<[u8]>, D::Error> {
        let s = <String as serde::Deserialize>::deserialize(d)?;
        unbase64(&s).map(Into::into).ok_or_else(|| serde::de::Error::custom("damaged text"))
    }
}
impl Begin {
    pub fn is_plain(&self) -> bool {
        self.user.is_empty() && self.save.is_empty() && self.moment.is_empty() && self.steam.is_empty()
    }
}

/// A value as text that gives back exactly the same value, unlike JSON.
pub(crate) fn pack(v: &Value) -> String {
    let mut b = vec![];
    v.encode(&mut b);
    base64(&b)
}
pub(crate) fn unpack(s: &str) -> Option<Value> {
    Reader::new(&unbase64(s)?).value()
}
fn base64(b: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(b)
}
fn unbase64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}
