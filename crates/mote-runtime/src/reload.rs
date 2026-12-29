//! Changes on disk, applied to the running game.

use crate::assets::DirAssets;
use crate::files::{counts, ext, keep_build, Files, TEXT};
use crate::game::{Game, Source};
use crate::timeline::Edit;
use mote_core::scene::SceneDoc;
use mote_core::world::Level;
use mote_core::{NodeId, Settings};
use crate::Renderer;
use mote_script::{project, CSharpHost, CoreClr, Diagnostic};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

/// One applied file change.
#[derive(Clone, Debug, Serialize)]
pub struct Change {
    pub file: String,
    /// What it did to the running game, one line each.
    pub effects: Vec<String>,
    /// Text before and after, for text files that existed before.
    #[serde(skip)]
    pub before: Option<String>,
    #[serde(skip)]
    pub after: Option<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct ScriptState {
    /// `none`, `building`, `ok` or `failed`.
    pub state: &'static str,
    pub diagnostics: Vec<Diagnostic>,
    /// Result of the last build that worked.
    #[serde(skip)]
    pub assembly: Option<PathBuf>,
    /// Number of that build.
    #[serde(skip)]
    pub version: usize,
}

#[derive(Default)]
pub(crate) struct Live {
    files: BTreeMap<String, (u64, SystemTime)>,
    /// Last seen content of text files, for scene differences and playtest notes.
    texts: BTreeMap<String, String>,
    /// Text files as the game uses them now: scripts count from when their build runs.
    pub used: BTreeMap<String, String>,
    /// The copy of `used` that recordings hold, made again only when it changed.
    shared: Rc<BTreeMap<String, String>>,
    /// Code of the build that is under way.
    building: BTreeMap<String, String>,
    pub source: Option<Rc<Files>>,
    /// Script build that is loaded, and the last one that worked.
    pub version: usize,
    pub newest: usize,
    /// Files that the renderer has to read again.
    pub stale: Vec<String>,
    job: Option<project::BuildJob>,
    /// A script changed while a build was running.
    again: bool,
    pub scripts: ScriptState,
    /// Looks at the folder instead of the game's thread.
    pub watch: Option<Watch>,
}

/// A thread that lists the project's files again and again. A folder with thousands of them takes long enough to be
/// seen as a jerk in the picture, above all on Windows.
pub(crate) struct Watch(std::sync::mpsc::Receiver<BTreeMap<String, (u64, SystemTime)>>);

impl Watch {
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(250);

    fn start(root: PathBuf) -> Watch {
        // Room for one list: with nobody to take it, the thread waits, and it ends with the receiver.
        let (to, from) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let dir = DirAssets(root);
            while to.send(dir.scan()).is_ok() {
                std::thread::sleep(Self::PAUSE);
            }
        });
        Watch(from)
    }
}

impl Live {
    pub fn new(source: Option<Rc<Files>>) -> Live {
        Live { source, ..Default::default() }
    }
}

impl Game {
    /// From now on [`Game::poll_changes`] does not look at the folder itself, but takes what a thread has seen. For
    /// games in a window; elsewhere a change must be there with the next call.
    pub fn watch_files(&mut self) {
        self.live.watch = self.root().map(Watch::start);
    }

    pub fn root(&self) -> Option<PathBuf> {
        match &self.source {
            Source::Dir(r) => Some(r.clone()),
            _ => None,
        }
    }
    pub fn script_state(&self) -> &ScriptState {
        &self.live.scripts
    }

    fn remember(&mut self) {
        let Some(root) = self.root() else { return };
        let dir = DirAssets(root.clone());
        self.live.files = dir.scan();
        for f in self.live.files.keys().filter(|f| TEXT.contains(&ext(f))) {
            if let Ok(t) = std::fs::read_to_string(root.join(f)) {
                self.live.texts.insert(f.clone(), t);
            }
        }
    }

    /// Build and load the scripts of a project that is being opened.
    pub(crate) fn first_script_build(&mut self, compiled: Option<ScriptState>) -> Option<Rc<CSharpHost>> {
        self.remember();
        let host = self.first_scripts(compiled);
        self.live.used = self.live.texts.iter().filter(|(f, _)| counts(f)).map(|(k, v)| (k.clone(), v.clone())).collect();
        self.live.newest = self.live.scripts.version;
        self.live.version = self.live.newest;
        self.base_is_now();
        host
    }

    fn first_scripts(&mut self, compiled: Option<ScriptState>) -> Option<Rc<CSharpHost>> {
        let dll = match compiled {
            Some(c) => {
                self.live.scripts = c;
                self.live.scripts.assembly.clone()
            }
            None => {
                let root = self.root()?;
                self.live.scripts.state = "none";
                if !self.options.scripts || !self.live.files.keys().any(|f| ext(f) == "cs") {
                    return None;
                }
                let r = project::build(&root);
                // The build may have written a missing Game.csproj.
                self.remember();
                self.take_build(r)
            }
        }?;
        CoreClr::load(&dll).and_then(CSharpHost::new).map_err(|e| self.world.error("script", NodeId::NONE, e)).ok().map(Rc::new)
    }

    /// The scripts as they run now, if they are what the files say.
    pub(crate) fn compiled(&self) -> Option<ScriptState> {
        let code = |f: &BTreeMap<String, (u64, SystemTime)>| f.iter().filter(|(k, _)| matches!(ext(k), "cs" | "csproj")).map(|(k, v)| (k.clone(), *v)).collect::<Vec<_>>();
        let same = !self.is_building() && self.live.scripts.state == "ok" && code(&DirAssets(self.root()?).scan()) == code(&self.live.files);
        same.then(|| self.live.scripts.clone())
    }

    fn take_build(&mut self, r: Result<project::BuildResult, String>) -> Option<PathBuf> {
        // The next build writes to the same place, and going back needs this one again.
        let kept = r.and_then(|b| Ok((if b.ok { Some(keep_build(&self.root().unwrap_or_default(), &b.assembly)?) } else { None }, b)));
        match kept {
            Err(e) => {
                self.live.scripts.state = "failed";
                self.live.scripts.diagnostics.clear();
                self.world.error("build", NodeId::NONE, e);
                None
            }
            Ok((kept, b)) => {
                for d in &b.diagnostics {
                    let level = if d.error { Level::Error } else { Level::Warning };
                    self.world.log(level, "build", NodeId::NONE, format!("{}:{}:{}: {} {}", d.file, d.line, d.column, d.code, d.message));
                }
                self.live.scripts.state = if b.ok { "ok" } else { "failed" };
                self.live.scripts.diagnostics = b.diagnostics;
                let (version, dll) = kept?;
                self.live.scripts.version = version;
                self.live.scripts.assembly = Some(dll.clone());
                Some(dll)
            }
        }
    }

    /// Look for changed files and apply them. Call a few times per second, between ticks.
    /// Changed scripts are compiled in the background and swapped in by a later call.
    pub fn poll_changes(&mut self, mut renderer: Option<&mut Renderer>) -> Vec<Change> {
        let Some(root) = self.root().filter(|_| !self.replaying()) else { return vec![] };
        let mut out = Vec::new();
        if let Some(r) = self.live.job.as_ref().and_then(|j| j.poll()) {
            self.live.job = None;
            out.push(self.finish_build(r));
        }
        let seen = match &self.live.watch {
            Some(w) => w.0.try_iter().last(),
            None => Some(DirAssets(root.clone()).scan()),
        };
        let now = seen.unwrap_or_else(|| self.live.files.clone());
        let old = std::mem::take(&mut self.live.files);
        let mut changed: Vec<String> = now.iter().filter(|(k, v)| old.get(*k) != Some(v)).map(|(k, _)| k.clone()).collect();
        changed.extend(old.keys().filter(|k| !now.contains_key(*k)).cloned());
        self.live.files = now;
        // Files that others refer to come first, so a scene finds its new parts.
        changed.sort_by_key(|f| (matches!(ext(f), "scene"), f.clone()));
        let mut scripts = std::mem::take(&mut self.live.again) && self.live.job.is_none();
        for f in changed {
            let text = TEXT.contains(&ext(&f)).then(|| std::fs::read_to_string(root.join(&f)).ok()).flatten();
            let before = match &text {
                Some(t) => self.live.texts.insert(f.clone(), t.clone()),
                None => self.live.texts.remove(&f),
            };
            if text.is_some() && before == text {
                continue;
            }
            if matches!(ext(&f), "cs" | "csproj") {
                scripts = true;
                out.push(Change { file: f, effects: vec!["compiling".into()], before, after: text });
                continue;
            }
            let effects = self.apply_file(&f, before.as_deref(), text.as_deref(), renderer.as_deref_mut());
            if counts(&f) {
                self.took_over(&f, before.clone(), text.clone(), false);
            }
            out.push(Change { file: f, effects, before, after: text });
        }
        if scripts && self.options.scripts {
            if self.live.job.is_some() {
                self.live.again = true;
            } else {
                self.live.scripts.state = "building";
                self.live.building = self.live.texts.iter().filter(|(f, _)| matches!(ext(f), "cs" | "csproj")).map(|(k, v)| (k.clone(), v.clone())).collect();
                self.live.job = Some(project::start_build(&root));
            }
        }
        #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
        self.became_another(&out.iter().map(|c| c.file.as_str()).collect::<Vec<_>>());
        out
    }

    /// A script build is running.
    pub fn is_building(&self) -> bool {
        self.live.job.is_some() || self.live.again
    }

    fn finish_build(&mut self, r: Result<project::BuildResult, String>) -> Change {
        let mut effects = vec![];
        if self.take_build(r).is_some() {
            let version = self.live.scripts.version;
            let res = self.use_scripts(version);
            if res.is_ok() {
                self.live.newest = version;
                let new = std::mem::take(&mut self.live.building);
                let mut names: Vec<String> = self.live.used.keys().filter(|f| matches!(ext(f), "cs" | "csproj")).chain(new.keys()).cloned().collect();
                names.sort();
                names.dedup();
                for f in names.into_iter().filter(|f| self.live.used.get(f) != new.get(f)).collect::<Vec<_>>() {
                    let before = self.live.used.get(&f).cloned();
                    self.took_over(&f, before, new.get(&f).cloned(), false);
                }
                self.record_file(Edit::Scripts { version });
            }
            match res {
                Ok(()) => effects.push("scripts replaced, fields kept".into()),
                Err(e) => {
                    self.live.scripts.state = "failed";
                    self.world.error("script", NodeId::NONE, &e);
                    effects.push(format!("not replaced: {e}"));
                }
            }
        } else {
            effects.push("does not compile; the previous version keeps running".into());
            effects.extend(self.live.scripts.diagnostics.iter().filter(|d| d.error).map(|d| format!("{}:{}: {} {}", d.file, d.line, d.code, d.message)));
        }
        Change { file: "(scripts)".into(), effects, before: None, after: None }
    }

    fn took_over(&mut self, file: &str, before: Option<String>, after: Option<String>, quiet: bool) {
        match &after {
            Some(t) => self.live.used.insert(file.into(), t.clone()),
            None => self.live.used.remove(file),
        };
        let edit = Edit::File { file: file.into(), before, after, quiet };
        if quiet {
            // `poll_changes` will not report this one.
            self.applied.push_back(crate::Applied { tick: self.world.tick, edit: edit.clone(), before: None, result: serde_json::Value::Null });
        }
        self.record_file(edit);
    }

    /// The recording starts with the files as they are.
    pub(crate) fn base_is_now(&mut self) {
        if *self.live.shared != self.live.used {
            self.live.shared = Rc::new(self.live.used.clone());
        }
        self.time.base = self.live.shared.clone();
        self.time.base_scripts = self.live.version;
    }

    pub(crate) fn apply_file(&mut self, f: &str, before: Option<&str>, after: Option<&str>, renderer: Option<&mut Renderer>) -> Vec<String> {
        self.world.invalidate_asset(f);
        match ext(f) {
            "scene" => {
                let Some(new) = after else { return vec!["deleted; live nodes stay".into()] };
                let old = before.and_then(|t| SceneDoc::parse(t).ok());
                return match (old, SceneDoc::parse(new)) {
                    (_, Err(e)) => {
                        let m = format!("{f}: {e}");
                        self.world.error("scene", NodeId::NONE, &m);
                        vec![m]
                    }
                    (Some(old), Ok(new)) => self.world.sync_scene(f, &old, &new),
                    // The text before was broken or missing, so there is nothing to compare with.
                    (None, Ok(_)) => vec!["used the next time it is loaded".into()],
                };
            }
            "toml" if f == "mote.toml" => {
                return match Settings::parse(after.unwrap_or_default()) {
                    Ok(s) => {
                        self.world.input.deadzone = s.deadzone;
                        self.world.settings = Rc::new(s);
                        self.world.input.bindings = self.world.bindings();
                        vec!["input and display settings applied; tick rate, seed, autoloads, buses and gravity need a restart".into()]
                    }
                    Err(e) => {
                        self.world.error("settings", NodeId::NONE, &e);
                        vec![e]
                    }
                };
            }
            "md" | "test" => return vec![],
            _ => {}
        }
        self.view_reload(f);
        if let Some(r) = renderer {
            r.invalidate(f);
        }
        mote_model::invalidate(f);
        let users = self.world.touch_users(f);
        vec![format!("reloaded; {users} nodes name it directly")]
    }

    /// Write one property into the scene file that a live node came from. Returns `file:line`.
    pub fn save_prop(&mut self, id: NodeId, prop: &str, value: Option<&serde_json::Value>) -> Result<String, String> {
        let n = self.world.get_node(id).ok_or("the node no longer exists")?;
        let o = n.origins.last().cloned().ok_or_else(|| format!("{} was made at run time and is in no scene file", self.world.path_of(id)))?;
        self.edit_scene(&o.scene, |d| d.set_prop(&o.path, prop, value))?;
        let doc = self.world.load_scene(&o.scene)?;
        let node = &doc.nodes[doc.find(&o.path).ok_or("node not found in its scene")?];
        let line = node.props.iter().find(|p| p.key == prop).map_or(node.line, |p| p.line);
        Ok(format!("{}:{}", o.scene, line + 1))
    }

    /// Change a scene file without applying the change to live nodes a second time.
    pub fn edit_scene(&mut self, scene: &str, f: impl FnOnce(&mut SceneDoc) -> Result<(), String>) -> Result<(), String> {
        let root = self.root().ok_or("a packed game cannot be edited")?;
        if self.replaying() {
            return Err("a replay with its own files is loaded; restart to work on the project".into());
        }
        if !crate::assets::is_inside(scene) {
            return Err(format!("`{scene}` is not a path inside the project"));
        }
        let path = root.join(scene);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{scene}: {e}"))?;
        // An edit made by someone else must not get lost as "already applied".
        if self.live.texts.get(scene).is_some_and(|t| *t != text) {
            self.poll_changes(None);
        }
        let mut doc = SceneDoc::parse(&text).map_err(|e| format!("{scene}: {e}"))?;
        f(&mut doc)?;
        let new = doc.text();
        std::fs::write(&path, &new).map_err(|e| format!("{scene}: {e}"))?;
        self.live.texts.insert(scene.into(), new.clone());
        self.world.invalidate_asset(scene);
        self.took_over(scene, Some(text), Some(new), true);
        Ok(())
    }
}
