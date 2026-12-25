//! Project files as part of the recording. The game remembers what every text file said at each
//! tick, so going back restores the old rules too, and a replay stays exact after the project
//! has moved on.

use crate::assets::{is_inside, DirAssets};
use crate::game::{Compiled, Game};
use crate::timeline::{Edit, Replay};
use mote_core::world::Level;
use mote_core::{AssetSource, NodeId, Settings};
use mote_script::{project, CSharpHost, CoreClr};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub(crate) const TEXT: &[&str] = &["scene", "html", "css", "cs", "toml", "json", "anim", "frames", "tileset", "mat", "env", "loot", "wgsl", "md", "test", "csproj"];

pub(crate) fn ext(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |p| p.1)
}
/// Text files that the game itself reads.
pub(crate) fn counts(path: &str) -> bool {
    TEXT.contains(&ext(path)) && !matches!(ext(path), "md" | "test")
}
fn is_code(path: &str) -> bool {
    matches!(ext(path), "cs" | "csproj")
}

/// The project folder, with some text files as they were at another time.
pub(crate) struct Files {
    pub dir: DirAssets,
    pub then: RefCell<BTreeMap<String, Option<String>>>,
    /// Text files that are not in `then` do not exist: a replay with files of its own.
    pub closed: Cell<bool>,
}

impl Files {
    pub fn new(root: PathBuf) -> Files {
        Files { dir: DirAssets(root), then: Default::default(), closed: Cell::new(false) }
    }
}

impl AssetSource for Files {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        if !is_inside(path) {
            return None;
        }
        match self.then.borrow().get(path) {
            Some(t) => t.as_ref().map(|t| t.as_bytes().into()),
            None if self.closed.get() && counts(path) => None,
            None => self.dir.read(path),
        }
    }
    fn list(&self) -> Vec<String> {
        let then = self.then.borrow();
        let mut all: BTreeSet<String> = self.dir.list().into_iter().filter(|f| !(self.closed.get() && counts(f))).collect();
        for (f, t) in then.iter() {
            if t.is_some() { all.insert(f.clone()); } else { all.remove(f); }
        }
        all.into_iter().collect()
    }
}

/// Script builds of this process are numbered; each keeps its own copy, because every build
/// writes to the same place. 0 means no scripts.
static BUILDS: AtomicUsize = AtomicUsize::new(1);

fn build_dir(root: &Path, version: usize) -> PathBuf {
    root.join(format!(".mote/bin/past-{}/{version}", std::process::id()))
}

/// Copy a fresh build aside. Returns its number and the copied assembly.
pub(crate) fn keep_build(root: &Path, assembly: &Path) -> Result<(usize, PathBuf), String> {
    let version = BUILDS.fetch_add(1, Ordering::Relaxed);
    if version == 1 {
        // Left behind by processes that are long gone.
        for e in std::fs::read_dir(root.join(".mote/bin")).into_iter().flatten().flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 86_400);
            if old && e.file_name().to_string_lossy().starts_with("past-") {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let to = build_dir(root, version);
    let fail = |e: std::io::Error| format!("{}: {e}", to.display());
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).map_err(fail)?;
    for e in std::fs::read_dir(assembly.parent().unwrap_or(root)).map_err(fail)?.flatten().filter(|e| e.path().is_file()) {
        std::fs::copy(e.path(), to.join(e.file_name())).map_err(fail)?;
    }
    Ok((version, to.join(assembly.file_name().unwrap_or_default())))
}

impl Game {
    /// What a text file says at the present tick.
    fn text_now(&self, file: &str) -> Option<String> {
        if let Some(t) = self.live.source.as_ref().and_then(|s| s.then.borrow().get(file).cloned()) {
            return t;
        }
        if self.replaying() { None } else { self.live.used.get(file).cloned() }
    }

    /// A replay with files of its own is loaded; changes on disk do not reach it.
    pub fn replaying(&self) -> bool {
        self.live.source.as_ref().is_some_and(|s| s.closed.get())
    }

    fn put_text(&mut self, file: &str, text: Option<String>) {
        let Some(s) = &self.live.source else { return };
        if !s.closed.get() && self.live.used.get(file) == text.as_ref() {
            s.then.borrow_mut().remove(file);
        } else {
            s.then.borrow_mut().insert(file.into(), text);
        }
    }

    /// Before the snapshot of `tick` is loaded: files and scripts as they were then.
    pub(crate) fn files_back_to(&mut self, tick: u64) -> Result<(), String> {
        if self.live.source.is_none() {
            return Ok(());
        }
        let (then, scripts) = self.time.files_at(tick);
        let mut names: BTreeSet<String> = self.time.base.keys().chain(then.keys()).cloned().collect();
        names.extend(self.live.used.keys().filter(|_| !self.replaying()).cloned());
        for f in names {
            let want = then.get(&f).cloned().unwrap_or_else(|| self.time.base.get(&f).cloned());
            if self.text_now(&f) == want {
                continue;
            }
            self.put_text(&f, want.clone());
            self.forget_file(&f);
            if f == "mote.toml" {
                self.use_settings(want.as_deref().unwrap_or_default());
            }
        }
        self.use_scripts(scripts)
    }

    /// After going back: files that changed later count as changed now, at this tick.
    pub(crate) fn files_to_present(&mut self) {
        if self.live.source.is_none() || self.replaying() {
            return;
        }
        let then: Vec<String> = self.live.source.as_ref().unwrap().then.borrow().keys().cloned().collect();
        if then.is_empty() && self.live.version == self.live.newest {
            return;
        }
        let tick = self.world.tick;
        self.replace_future();
        for list in self.time.edits.range_mut(tick + 1..).map(|e| e.1) {
            list.retain(|e| !matches!(e, Edit::File { .. } | Edit::Scripts { .. }));
        }
        self.time.edits.retain(|_, l| !l.is_empty());
        let mut changes: Vec<Edit> = then.into_iter().map(|file| Edit::File { before: self.text_now(&file), after: self.live.used.get(&file).cloned(), file, quiet: false }).collect();
        // Scenes last, so that they find their new parts.
        changes.sort_by_key(|e| matches!(e, Edit::File { file, .. } if ext(file) == "scene"));
        if self.live.version != self.live.newest {
            changes.push(Edit::Scripts { version: self.live.newest });
        }
        for e in changes {
            self.repeat(&e);
            self.time.record(tick, e);
        }
        self.time.kept = Some(tick);
    }

    /// What was recorded after this tick no longer follows from it, but its input can be used
    /// again.
    fn replace_future(&mut self) {
        let tick = self.world.tick;
        if tick < self.time.end {
            self.time.keep(tick);
            self.time.forks += 1;
            self.time.snaps.split_off(&(tick + 1));
            self.time.hashes.split_off(&(tick + 1));
        }
    }

    /// A file change that the running game has just taken over.
    pub(crate) fn record_file(&mut self, e: Edit) {
        self.replace_future();
        self.time.record(self.world.tick, e);
    }

    /// Do a recorded `File` or `Scripts` edit again.
    pub(crate) fn repeat(&mut self, e: &Edit) {
        match e {
            Edit::File { file, before, after, quiet } => {
                self.put_text(file, after.clone());
                if *quiet {
                    self.world.invalidate_asset(file);
                } else if !is_code(file) {
                    self.live.stale.push(file.clone());
                    self.apply_file(file, before.as_deref(), after.as_deref(), None);
                }
            }
            Edit::Scripts { version } => {
                if let Err(m) = self.use_scripts(*version) {
                    self.world.log(Level::Warning, "replay", NodeId::NONE, m);
                }
            }
            _ => {}
        }
    }

    fn forget_file(&mut self, f: &str) {
        self.world.invalidate_asset(f);
        self.view_reload(f);
        mote_model::invalidate(f);
        self.live.stale.push(f.into());
    }

    fn use_settings(&mut self, text: &str) {
        if let Ok(s) = Settings::parse(text) {
            self.world.settings = Rc::new(s);
        }
    }

    pub(crate) fn use_scripts(&mut self, version: usize) -> Result<(), String> {
        if version == self.live.version || version == 0 {
            return Ok(());
        }
        let root = self.root().ok_or("packed games have one version of their scripts")?;
        let dir = build_dir(&root, version);
        let dll = std::fs::read_dir(&dir).ok().into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".deps.json"));
        let dll = dll.map(|p| PathBuf::from(p.to_string_lossy().replace(".deps.json", ".dll"))).ok_or_else(|| format!("{} is missing", dir.display()))?;
        match self.host.clone() {
            Some(h) => h.reload(&mut self.world, &dll)?,
            None => {
                let h = Rc::new(CoreClr::load(&dll).and_then(CSharpHost::new)?);
                self.host = Some(h.clone());
                self.world.set_host(Some(h));
                self.world.start_scripts();
            }
        }
        self.live.version = version;
        Ok(())
    }

    /// A game that plays `r` with the files in it.
    pub(crate) fn open_replay(&self, r: &Replay) -> Result<Game, String> {
        let root = self.root().ok_or("this replay has project files of its own and needs a project folder")?;
        let mut r = r.clone();
        let mut code: BTreeMap<String, String> = r.files.iter().filter(|f| is_code(f.0)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let compiled = |code: &BTreeMap<String, String>| -> Result<Compiled, String> {
            if !self.options.scripts || !code.keys().any(|f| ext(f) == "cs") {
                return Ok(Compiled { state: "none", ..Default::default() });
            }
            let dir = root.join(".mote/replay");
            let _ = std::fs::remove_dir_all(&dir);
            for (f, t) in code {
                let p = dir.join(f);
                std::fs::create_dir_all(p.parent().unwrap_or(&dir)).and_then(|_| std::fs::write(&p, t)).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            let b = project::build(&dir)?;
            if !b.ok {
                return Ok(Compiled { state: "failed", diagnostics: b.diagnostics, ..Default::default() });
            }
            let (version, dll) = keep_build(&root, &b.assembly)?;
            Ok(Compiled { state: "ok", diagnostics: vec![], assembly: Some(dll), version })
        };
        let first = compiled(&code)?;
        for e in r.edits.values_mut().flatten() {
            match e {
                Edit::File { file, after, .. } if is_code(file) => {
                    match after {
                        Some(t) => code.insert(file.clone(), t.clone()),
                        None => code.remove(file),
                    };
                }
                Edit::Scripts { version } => *version = compiled(&code)?.version,
                _ => {}
            }
        }
        let mut options = self.options.clone();
        options.scene = Some(r.scene.clone()).filter(|s| !s.is_empty()).or(options.scene);
        options.seed = Some(r.seed);
        options.begin = Some(r.begin.clone());
        let source = Files::new(root);
        source.closed.set(true);
        *source.then.borrow_mut() = r.files.iter().map(|(k, v)| (k.clone(), Some(v.clone()))).collect();
        let mut g = Game::build_with(self.source.clone(), options, Some(first), Some(Rc::new(source)))?;
        g.time.base = Rc::new(std::mem::take(&mut r.files));
        g.start_replay(&r);
        Ok(g)
    }
}
