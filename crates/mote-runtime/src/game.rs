//! The `Game`: world, modules, scripts, and the timeline around them.

use crate::packs::PackAssets;
use crate::timeline::{Abandoned, Course, Edit, Replay, ReplayError, Snap, Timeline};
#[cfg(feature = "view")]
use mote_core::draw::DrawList;
use mote_core::input::InputEvent;
use mote_core::world::Level;
use mote_core::{AssetSource, NodeId, Settings, World};
#[cfg(feature = "view")]
use mote_render::{Renderer, View};
use mote_script::CSharpHost;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Options {
    /// Start here instead of `main_scene`.
    pub scene: Option<String>,
    /// Use this instead of the seed in mote.toml.
    pub seed: Option<u64>,
    /// Compile and run the C# scripts.
    pub scripts: bool,
    /// Memory for rewinding, in bytes; 0 switches recording off.
    pub rewind_memory: usize,
    /// Ticks between snapshots.
    pub snapshot_every: u64,
    /// Largest share of playing time that snapshots may take. A large world is then remembered less often, so
    /// that playing stays smooth, and going back computes more ticks again. 0 keeps to `snapshot_every`.
    pub snapshot_share: f64,
    /// Milliseconds from any fixed point, for measuring. The simulation never sees it.
    pub clock: fn() -> f64,
    /// Seconds since 1970, for the date of saved games. The simulation never sees it.
    pub date: fn() -> i64,
    /// Saved games and user data. In memory unless the host gives a folder.
    pub store: Storage,
    /// Start with this user data and saved game instead of those in the store.
    pub begin: Option<crate::Begin>,
    /// What is known of Steam when the game starts, so that `_Ready` can use it. The host keeps it up to date
    /// for a restart.
    pub steam: Rc<RefCell<mote_steam::Facts>>,
}

#[derive(Clone)]
pub struct Storage(pub Rc<dyn crate::Store>);
impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Storage")
    }
}
impl Default for Storage {
    fn default() -> Self {
        Storage(Rc::new(crate::MemoryStore::default()))
    }
}

impl Default for Options {
    fn default() -> Self {
        Options { scene: None, seed: None, scripts: true, rewind_memory: 256 << 20, snapshot_every: 60, snapshot_share: 0.0, clock: default_clock, date: default_date, store: Storage::default(), begin: None, steam: Rc::default() }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn default_clock() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}
#[cfg(target_arch = "wasm32")]
fn default_clock() -> f64 {
    0.0
}

#[cfg(not(target_arch = "wasm32"))]
fn default_date() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
#[cfg(target_arch = "wasm32")]
fn default_date() -> i64 {
    0
}

/// Recent durations in milliseconds.
#[derive(Default)]
pub struct Perf {
    pub tick: VecDeque<f64>,
    pub draw: VecDeque<f64>,
    pub snapshot: VecDeque<f64>,
}

impl Perf {
    fn push(v: &mut VecDeque<f64>, x: f64) {
        if v.len() == 600 {
            v.pop_front();
        }
        v.push_back(x);
    }
    pub fn summary(v: &VecDeque<f64>) -> serde_json::Value {
        let mut s: Vec<f64> = v.iter().copied().collect();
        if s.is_empty() {
            return serde_json::Value::Null;
        }
        s.sort_by(f64::total_cmp);
        let at = |q: f64| (s[((s.len() - 1) as f64 * q) as usize] * 100.0).round() / 100.0;
        serde_json::json!({"median_ms": at(0.5), "p95_ms": at(0.95), "max_ms": at(1.0), "samples": s.len()})
    }
}

/// One edit that was made, with what undoing it needs.
#[derive(Clone, Debug)]
pub struct Applied {
    pub tick: u64,
    pub edit: Edit,
    /// Value that a `Set` replaced.
    pub before: Option<serde_json::Value>,
    pub result: serde_json::Value,
}

pub struct Game {
    pub world: World,
    #[cfg(feature = "view")]
    pub text: Rc<RefCell<mote_text::TextEngine>>,
    pub options: Options,
    pub perf: Perf,
    pub(crate) applied: VecDeque<Applied>,
    pub(crate) host: Option<Rc<CSharpHost>>,
    pub(crate) time: Timeline,
    pub(crate) source: Source,
    /// `World::user_rev` of the user data in the store.
    pub(crate) user_written: u64,
    /// Ticks since the last automatic save.
    pub(crate) unsaved: u64,
    #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
    pub(crate) net: crate::net::Together,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) live: crate::reload::Live,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) type Compiled = crate::reload::ScriptState;
#[cfg(target_arch = "wasm32")]
pub(crate) type Compiled = ();

#[derive(Clone)]
pub(crate) enum Source {
    #[cfg(not(target_arch = "wasm32"))]
    Dir(std::path::PathBuf),
    Assets(Rc<dyn AssetSource>, Option<Rc<CSharpHost>>),
}

impl Game {
    /// Open a project folder for development: hot reload works, scripts run on CoreCLR.
    /// Mistakes in scripts or scenes are in the log; only an unusable project is an error.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(root: impl AsRef<std::path::Path>, options: Options) -> Result<Game, String> {
        let root = root.as_ref();
        let root = mote_script::project::real_path(root).map_err(|e| format!("{}: {e}", root.display()))?;
        if !root.join("mote.toml").is_file() {
            return Err(format!("{} is not a Mote project: it has no mote.toml", root.display()));
        }
        Self::build(Source::Dir(root), options, None)
    }

    /// Run a release pack, with scripts already loaded by the platform's host.
    pub fn from_pack(data: Arc<[u8]>, host: Option<Rc<CSharpHost>>, options: Options) -> Result<Game, String> {
        Self::from_assets(Rc::new(PackAssets::open(data)?), host, options)
    }

    pub fn from_assets(assets: Rc<dyn AssetSource>, host: Option<Rc<CSharpHost>>, options: Options) -> Result<Game, String> {
        Self::build(Source::Assets(assets, host), options, None)
    }

    fn build(source: Source, options: Options, compiled: Option<Compiled>) -> Result<Game, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Source::Dir(root) = &source {
            let files = Rc::new(crate::files::Files::new(root.clone()));
            return Self::build_with(source, options, compiled, Some(files));
        }
        Self::build_with(source, options, compiled, None)
    }

    /// `compiled` is a script assembly that is known to be up to date.
    pub(crate) fn build_with(source: Source, options: Options, compiled: Option<Compiled>, #[cfg(not(target_arch = "wasm32"))] files: Option<Rc<crate::files::Files>>, #[cfg(target_arch = "wasm32")] _: Option<()>) -> Result<Game, String> {
        let assets: Rc<dyn AssetSource> = match &source {
            #[cfg(not(target_arch = "wasm32"))]
            Source::Dir(_) => files.clone().expect("folders have files"),
            Source::Assets(a, _) => a.clone(),
        };
        let toml = assets.read("mote.toml").ok_or("the project has no mote.toml")?;
        let mut settings = Settings::parse(std::str::from_utf8(&toml).map_err(|_| "mote.toml is not UTF-8 text")?)?;
        if let Some(s) = &options.scene {
            settings.main_scene = s.clone();
        }
        settings.seed = options.seed.unwrap_or(settings.seed);
        #[cfg(feature = "view")]
        let text = Rc::new(RefCell::new(mote_text::TextEngine::new()));
        let mut world = World::new(settings, assets);
        let physics = mote_physics::Physics::new(&world.settings);
        world.add_module(Box::new(physics));
        // The land gives the crowd its ground, so it comes first.
        world.add_module(Box::new(mote_land::Lands::new()));
        world.add_module(Box::new(mote_crowd::Crowd::new()));
        world.add_module(Box::new(mote_shroud::Shroud::new()));
        world.add_module(Box::new(mote_collapse::Collapse::new()));
        world.add_module(Box::new(mote_model::Models));
        let steam = options.begin.as_ref().map_or_else(|| options.steam.borrow().clone(), |b| b.steam.clone());
        world.add_module(Box::new(mote_steam::Steam::knowing(steam.clone())));
        #[cfg(feature = "view")]
        {
            world.add_module(Box::new(mote_ui::Ui::new(text.clone())));
            world.add_module(Box::new(mote_audio::Audio::new()));
        }
        world.unseen = cfg!(not(feature = "view"));
        world.user = match options.begin.as_ref() {
            Some(b) => mote_core::saves::User::from_value(&crate::store::unpack(&b.user).unwrap_or_default()),
            None => options.store.0.user(),
        };
        world.input.bindings = world.bindings();
        world.mesh_loader = Some(mote_model::mesh_loader);
        #[cfg(target_arch = "wasm32")]
        let _ = compiled;
        let mut game = Game {
            world,
            #[cfg(feature = "view")]
            text,
            options,
            perf: Perf::default(),
            applied: VecDeque::new(),
            host: None,
            time: Timeline::default(),
            source,
            user_written: 0,
            unsaved: 0,
            #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
            net: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            live: crate::reload::Live::new(files),
        };
        game.host = match &game.source {
            #[cfg(not(target_arch = "wasm32"))]
            Source::Dir(_) => game.first_script_build(compiled),
            Source::Assets(_, h) => h.clone(),
        };
        let host = game.host.clone();
        game.world.set_host(host.map(|h| h as Rc<dyn mote_core::ScriptHost>));
        #[cfg(feature = "view")]
        // Buses exist from the start, so the first snapshot equals a restored one.
        game.audio(|w, a| a.configure(w));
        game.world.start()?;
        #[cfg(feature = "view")]
        // The interface is there before the first tick, for pictures and clicks.
        game.ui(|w, u| mote_core::Module::tick(u, w, mote_core::world::Phase::Late, 0.0));
        if game.world.user != Default::default() {
            game.time.begin.user = crate::store::pack(&game.world.user.to_value());
        }
        game.time.begin.steam = steam;
        game.world.requests.clear();
        game.snapshot();
        if let Some(b) = game.options.begin.take().filter(|b| !b.save.is_empty() || !b.moment.is_empty()) {
            game.begin_with(&b)?;
        }
        Ok(game)
    }

    /// Start the whole project again from its files. Scripts are compiled only when they changed.
    pub fn restart(&mut self) -> Result<(), String> {
        self.restart_with(self.options.clone())
    }

    pub fn restart_with(&mut self, options: Options) -> Result<(), String> {
        mote_core::busy::expect_load();
        #[cfg(not(target_arch = "wasm32"))]
        let compiled = self.compiled().filter(|_| options.scripts);
        #[cfg(target_arch = "wasm32")]
        let compiled = None;
        let mut fresh = Self::build(self.source.clone(), options, compiled)?;
        #[cfg(not(target_arch = "wasm32"))]
        if self.live.watch.is_some() {
            fresh.watch_files();
        }
        // Snapshots of an old world would alias nodes of the new one, so the two share nothing.
        #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
        {
            self.leave();
            fresh.net.make = self.net.make.clone();
        }
        std::mem::swap(self, &mut fresh);
        Ok(())
    }

    /// Advance one tick. Stepping after a rewind drops the old future.
    pub fn step(&mut self, events: Vec<InputEvent>) {
        if self.world.tick < self.time.end {
            self.time.fork(self.world.tick);
        }
        #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
        self.step_net(events);
        #[cfg(not(all(feature = "net", not(target_arch = "wasm32"))))]
        {
            self.advance(events, true);
            self.serve_saves();
            self.world.net_requests.clear();
        }
    }

    pub(crate) fn advance(&mut self, events: Vec<InputEvent>, record: bool) {
        let t = (self.options.clock)();
        if record && !events.is_empty() && self.options.rewind_memory > 0 {
            self.time.inputs.insert(self.world.tick + 1, events.clone());
        }
        self.world.step(events);
        self.time.kept = None;
        self.time.end = self.time.end.max(self.world.tick);
        let now = (self.options.clock)();
        Perf::push(&mut self.perf.tick, now - t);
        if self.world.tick % self.options.snapshot_every.max(1) == 0 && !self.time.snaps.contains_key(&self.world.tick) && self.may_snapshot() {
            self.snapshot();
            Perf::push(&mut self.perf.snapshot, (self.options.clock)() - now);
        }
    }

    /// Whether enough was played since the last snapshot for what one costs.
    fn may_snapshot(&self) -> bool {
        let share = self.options.snapshot_share;
        let Some((last, _)) = self.time.snaps.range(..self.world.tick).next_back().filter(|_| share > 0.0) else { return true };
        // The quickest of the last few: a single slow one says more about the computer than about the world.
        let cost = self.perf.snapshot.iter().rev().take(3).copied().fold(f64::INFINITY, |a, b| a.min(b));
        let played = (self.world.tick - last) as f64 * 1000.0 / self.world.settings.tick_rate as f64;
        !cost.is_finite() || cost <= played * share
    }

    pub(crate) fn snapshot(&mut self) {
        if self.options.rewind_memory == 0 {
            return;
        }
        let exact = self.host.as_ref().is_none_or(|h| h.waiting(&self.world).is_empty());
        let data = self.world.save_snapshot();
        self.time.hashes.insert(self.world.tick, mote_core::snapshot::fingerprint(&data));
        self.time.snaps.insert(self.world.tick, Snap { data: data.into(), exact });
        self.time.trim(self.options.rewind_memory);
    }

    /// Change the running game. Recorded, so replays and rewinds repeat it.
    pub fn edit(&mut self, e: Edit) -> Result<serde_json::Value, String> {
        let before = match &e {
            Edit::Set { node, prop, .. } => crate::timeline::resolve(&self.world, node).ok().and_then(|id| self.world.get(id, prop)).map(|v| v.to_json()),
            _ => None,
        };
        if self.world.tick < self.time.end {
            self.time.fork(self.world.tick);
        }
        let result = e.apply(&mut self.world)?;
        self.time.record(self.world.tick, e.clone());
        if self.applied.len() == 1000 {
            self.applied.pop_front();
        }
        self.applied.push_back(Applied { tick: self.world.tick, edit: e, before, result: result.clone() });
        Ok(result)
    }

    /// Edits made since the last call, for undo and notes.
    pub fn take_applied(&mut self) -> Vec<Applied> {
        self.applied.drain(..).collect()
    }

    /// Inputs and edits so far, for crash reports. The number changes when recorded ticks were
    /// replaced; otherwise only the last tick and later ones can differ from an earlier look.
    pub fn recorded(&self) -> (&BTreeMap<u64, Vec<InputEvent>>, &BTreeMap<u64, Vec<Edit>>, u64) {
        (&self.time.inputs, &self.time.edits, self.time.forks)
    }

    /// How the recording starts, and a number that changes when a saved game is loaded.
    pub fn began(&self) -> (&crate::Begin, u64) {
        (&self.time.begin, self.time.begun)
    }

    /// Run something whose saved games and options are thrown away afterwards.
    pub fn apart<R>(&mut self, f: impl FnOnce(&mut Game) -> R) -> R {
        let store = self.options.store.clone();
        self.options.store = Storage(Rc::new(crate::MemoryStore::over(store.0.clone())));
        let r = f(self);
        self.options.store = store;
        r
    }

    /// What somebody should know before they change the running game. In a browser nobody plays along.
    #[cfg(any(not(feature = "net"), target_arch = "wasm32"))]
    pub fn before_a_change(&self) -> Option<&'static str> {
        None
    }

    /// First and last tick that [`Game::seek`] can reach.
    pub fn range(&self) -> (u64, u64) {
        (self.time.first, self.time.end)
    }

    /// Go to a recorded tick, backwards or forwards. Going back restores the moment exactly, then
    /// takes over the files that changed since, so a fix can be tried on the moment that showed
    /// the problem; seeking forward again plays the recorded input with the new files.
    pub fn seek(&mut self, tick: u64) -> Result<(), String> {
        let (first, end) = self.range();
        if !(first..=end).contains(&tick) {
            return Err(format!("tick {tick} is not recorded; the recording covers {first} to {end}"));
        }
        #[cfg(all(feature = "net", not(target_arch = "wasm32")))]
        if self.net.session.is_some() {
            return Err("others are playing along, and their time cannot be turned back; end the shared game first".into());
        }
        if self.world.tick <= tick && self.time.before(tick).is_none_or(|(t, _)| t <= self.world.tick) {
            self.play_to(tick);
            return Ok(());
        }
        self.go_back(tick)
    }

    pub(crate) fn go_back(&mut self, tick: u64) -> Result<(), String> {
        let (at, data) = self.time.before(tick).map(|(t, s)| (t, s.data.clone())).ok_or("nothing is recorded")?;
        #[cfg(not(target_arch = "wasm32"))]
        self.files_back_to(at)?;
        self.world.load_snapshot(&data)?;
        self.repeat_edits(at);
        self.play_to(tick);
        #[cfg(not(target_arch = "wasm32"))]
        self.files_to_present();
        Ok(())
    }

    fn play_to(&mut self, tick: u64) {
        while self.world.tick < tick {
            let next = self.world.tick + 1;
            let events = self.time.inputs.get(&next).cloned().unwrap_or_default();
            self.advance(events, false);
            // What they did is in the edits.
            self.world.requests.clear();
            self.world.net_requests.clear();
            self.steam(|s| s.take_orders());
            self.repeat_edits(next);
        }
    }

    /// What the game knows of Steam, and what it wants from it.
    pub fn steam<R>(&mut self, f: impl FnOnce(&mut mote_steam::Steam) -> R) -> R {
        self.world.with_module(|_, s| f(s)).expect("steam module")
    }

    fn repeat_edits(&mut self, tick: u64) {
        for e in self.time.edits.get(&tick).cloned().unwrap_or_default() {
            #[cfg(not(target_arch = "wasm32"))]
            if matches!(e, Edit::File { .. } | Edit::Scripts { .. }) {
                self.repeat(&e);
                continue;
            }
            if let Err(m) = e.apply(&mut self.world) {
                self.world.log(Level::Warning, "replay", NodeId::NONE, format!("edit no longer applies: {m}"));
            }
        }
    }

    /// The session from its start, for playing again with the project as it will be then. Contains
    /// the project's files only if they changed during the session, because it could not be
    /// repeated without them.
    pub fn export_replay(&mut self) -> Result<Replay, String> {
        if !self.time.snaps.contains_key(&self.time.first) {
            return Err("the start is not recorded".into());
        }
        let now = self.world.tick;
        if !self.time.edits.contains_key(&now) {
            self.time.hashes.insert(now, self.world.state_hash());
        }
        let mut r = self.recording();
        if !r.edits.values().flatten().any(|e| matches!(e, Edit::File { .. } | Edit::Scripts { .. })) {
            r.files.clear();
        }
        Ok(r)
    }

    /// The course of the game up to now, exactly as it was: input, edits, file changes and the
    /// files at the start.
    pub fn recording(&self) -> Replay {
        self.named(self.time.replay(self.world.tick))
    }
    fn named(&self, mut r: Replay) -> Replay {
        let s = &self.world.settings;
        (r.game, r.version, r.seed, r.scene) = (s.name.clone(), s.version.clone(), s.seed, s.main_scene.clone());
        r
    }

    /// Courses that were left by going back and playing on, since the last call.
    pub fn take_abandoned(&mut self) -> Vec<Abandoned> {
        let all = std::mem::take(&mut self.time.abandoned);
        all.into_iter().map(crate::timeline::Left::into_abandoned).map(|a| Abandoned { from: a.from, replay: self.named(a.replay) }).collect()
    }

    /// Remember this moment, so that [`Game::resume`] returns to it even after the game was
    /// played on differently or restarted.
    pub fn course(&mut self) -> Course {
        let tick = self.world.tick;
        if !self.time.snaps.contains_key(&tick) && !self.time.edits.contains_key(&tick) {
            self.snapshot();
        }
        Course { time: self.time.short(tick), tick }
    }

    /// Go to a remembered moment. Files are used as they are now, as with [`Game::seek`].
    pub fn resume(&mut self, c: &Course) -> Result<(), String> {
        let shared = self.time.shared_with(&c.time);
        if shared >= c.tick && self.time.end >= c.tick {
            for (t, s) in &c.time.snaps {
                self.time.snaps.entry(*t).or_insert_with(|| s.clone());
            }
            return self.seek(c.tick);
        }
        self.time.keep(shared);
        let old = std::mem::replace(&mut self.time, c.time.clone());
        self.time.abandoned = old.abandoned;
        self.time.forks = old.forks + 1;
        self.go_back(c.tick)
    }

    /// Prepare a freshly opened game to play a recording: afterwards `seek` reaches every tick.
    pub fn load_replay(&mut self, r: &Replay) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        if !r.files.is_empty() {
            let mut g = self.open_replay(r)?;
            std::mem::swap(self, &mut g);
            return Ok(());
        }
        let s = &self.world.settings;
        // Recordings outlive the names of scenes.
        let scene = (!r.scene.is_empty() && r.scene != s.main_scene && self.world.assets.read(&r.scene).is_some()).then(|| r.scene.clone());
        if self.world.tick != 0 || !r.begin.is_plain() || !self.time.begin.is_plain() || scene.is_some() || r.seed != s.seed {
            let o = self.options.clone();
            self.restart_with(Options { begin: Some(r.begin.clone()), scene: scene.or(o.scene.clone()), seed: Some(r.seed), ..o })?;
        }
        self.start_replay(r);
        Ok(())
    }

    pub(crate) fn start_replay(&mut self, r: &Replay) {
        self.time.forks += 1;
        self.time.inputs = r.inputs.clone();
        self.time.edits = r.edits.clone();
        self.time.end = r.ticks;
        // Playing on from a recording must not touch the files of the player.
        self.options.store = Storage(Rc::new(crate::MemoryStore::over(self.options.store.0.clone())));
        self.repeat_edits(self.time.first);
    }

    /// Play a recording to its end and compare with the recorded fingerprints.
    pub fn verify_replay(&mut self, r: &Replay) -> Result<Result<(), ReplayError>, String> {
        self.load_replay(r)?;
        let mut same_until = 0;
        for (tick, hash) in &r.hashes {
            self.seek(*tick)?;
            if format!("{:016x}", self.world.state_hash()) != *hash {
                return Ok(Err(ReplayError { same_until, different_at: *tick }));
            }
            same_until = *tick;
        }
        Ok(Ok(()))
    }

    /// A file of the picture, interface or sound changed.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn view_reload(&mut self, _file: &str) {
        #[cfg(feature = "view")]
        {
            self.ui(|_, u| u.reload(_file));
            self.audio(|_, a| a.invalidate_asset(_file));
        }
    }
}

#[cfg(feature = "view")]
impl Game {
    /// Interface of this frame, back to front, in the scale of the renderer's viewport.
    pub fn ui_lists(&mut self, r: &Renderer) -> Vec<DrawList> {
        // Not `r.viewport()`, which may still be the one of another world.
        let (w, h) = r.size();
        let vp = mote_render::Viewport::new(&self.world.settings.window, w, h, r.density);
        self.world
            .with_module(|w, u: &mut mote_ui::Ui| {
                u.set_scale(vp.scale);
                u.draw_lists(w)
            })
            .unwrap_or_default()
    }

    /// Draw one frame. `overlay` is drawn over everything, for tools.
    pub fn draw(&mut self, r: &mut Renderer, view: &View, overlay: impl FnOnce(&Renderer) -> Vec<DrawList>) -> Result<(), String> {
        let t = (self.options.clock)();
        #[cfg(not(target_arch = "wasm32"))]
        self.live.stale.drain(..).for_each(|f| r.invalidate(&f));
        self.text.borrow_mut().begin_frame();
        let mut lists = if view.hide_ui { vec![] } else { self.ui_lists(r) };
        lists.extend(overlay(r));
        let res = r.render(&self.world, &lists, &mut self.text.borrow_mut(), view);
        for (id, p) in r.take_problems() {
            self.world.error("render", id, p);
        }
        Perf::push(&mut self.perf.draw, (self.options.clock)() - t);
        res.map(|_| ())
    }

    /// Pieces of the land that the picture still waits for.
    pub fn land_to_make(&mut self) -> usize {
        self.world.with_module(|_, l: &mut mote_land::Lands| l.making()).unwrap_or(0)
    }

    pub fn audio<R>(&mut self, f: impl FnOnce(&mut World, &mut mote_audio::Audio) -> R) -> R {
        self.world.with_module(f).expect("audio module")
    }
    pub fn ui<R>(&mut self, f: impl FnOnce(&mut World, &mut mote_ui::Ui) -> R) -> R {
        self.world.with_module(f).expect("ui module")
    }
}
