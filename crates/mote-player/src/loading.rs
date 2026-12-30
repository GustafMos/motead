//! The picture for the times in which the game cannot draw: while it starts, begins a new world or reads a saved one.
//!
//! It is a scene of its own, `loading.scene` in the project or a plain one of the engine, without scripts. It runs on a
//! thread of its own with a second renderer for the same window, so it keeps moving whatever the game does. It comes when
//! the game announced a load ([`mote_core::busy`]) and then gives no sign for [`SILENCE`], and goes when the game is
//! quick again. A slow picture in play, without an announcement, stays a slow picture.
//!
//! The `data` of its interfaces gets `doing` (what is done now, may be empty), `done` and `all` (how many steps, 0 where
//! nobody can tell), `part` (0 to 100), `seconds` since it came, and `note`, one text after the other from its own
//! list `notes`.

use mote_core::input::InputEvent;
use mote_core::nodes::UILayer;
use mote_core::{AssetSource, Value};
use mote_render::{Guest, Recipe, Renderer, View};
use mote_runtime::{Game, Options};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SCENE: &str = "loading.scene";
const PAGE: &str = "engine/loading.html";
const PLAIN: [(&str, &str); 2] = [(SCENE, include_str!("loading/loading.scene")), (PAGE, include_str!("loading/loading.html"))];

/// Milliseconds without a picture of the game until this one comes. Shorter pauses would only make it flicker.
const SILENCE: u64 = 600;
/// It stays at least so long once it came.
const LEAST: u64 = 700;
/// When the game draws again but stays slow, so long and so many of its frames are enough.
const MOST: u64 = 10_000;
const FRAMES: u64 = 8;
/// Frames in a row, each shorter than [`QUICK`], after which the game is seen again.
const CALM: u64 = 3;
const QUICK: f64 = 0.1;
/// So long after an announced load, silence belongs to it.
const EXPECTED: u64 = 10_000;
/// Seconds to read a note.
const NOTE: u64 = 9;

#[derive(Default)]
struct Told {
    doing: String,
    done: usize,
    all: usize,
}

struct Shared {
    start: Instant,
    /// When the game gave its last sign.
    beat: AtomicU64,
    beats: AtomicU64,
    calm: AtomicU64,
    /// Something is still being loaded.
    busy: AtomicBool,
    /// Milliseconds without a sign that mean something. More than [`SILENCE`] where every frame takes long.
    patience: AtomicU64,
    shown: AtomicBool,
    /// Nobody can see the window.
    hidden: AtomicBool,
    stop: AtomicBool,
    told: Mutex<Told>,
}

impl Shared {
    /// Milliseconds. The clock is past `SILENCE` from the start, because a game that starts has shown nothing yet.
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64 + 2 * SILENCE
    }
}

pub struct Loading {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Loading {
    /// `files` opens the project's files on the thread that draws.
    pub fn start(guest: Guest, files: impl FnOnce() -> Option<Rc<dyn AssetSource>> + Send + 'static) -> Loading {
        let shared = Arc::new(Shared { start: Instant::now(), beat: 0.into(), beats: 0.into(), calm: 0.into(), busy: false.into(), patience: SILENCE.into(), shown: true.into(), hidden: false.into(), stop: false.into(), told: Default::default() });
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("loading".into()).spawn(move || run(guest, files, &s)).ok();
        shared.shown.store(thread.is_some(), Relaxed);
        Loading { shared, thread }
    }

    /// The game begins a frame, `seconds` after the last. `ready`: nothing waits to be loaded.
    pub fn beat(&self, seconds: f64, ready: bool, hidden: bool) {
        let s = &self.shared;
        s.beat.store(s.now(), Relaxed);
        s.beats.fetch_add(1, Relaxed);
        // Slowly towards what is usual here, so that one long frame changes little.
        let usual = s.patience.load(Relaxed) as f64 * 0.9 + (seconds * 1000.0).min(5000.0) * 5.0 * 0.1;
        s.patience.store((usual as u64).max(SILENCE), Relaxed);
        s.hidden.store(hidden, Relaxed);
        s.busy.store(!ready, Relaxed);
        s.calm.store(if ready && seconds < QUICK { s.calm.load(Relaxed) + 1 } else { 0 }, Relaxed);
    }
    /// Whether it hides the game now.
    pub fn is_shown(&self) -> bool {
        self.shared.shown.load(Relaxed) && self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
    /// What the player waits for.
    pub fn tell(&self, doing: &str, done: usize, all: usize) {
        *self.shared.told.lock().unwrap_or_else(|e| e.into_inner()) = Told { doing: doing.into(), done, all };
    }
}

impl Drop for Loading {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        // The window must not go away while the other thread draws in it.
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The project's files, with a plain scene for those that have none.
struct Files {
    own: Rc<dyn AssetSource>,
    plain: bool,
}

impl AssetSource for Files {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        let plain = || PLAIN.iter().find(|p| p.0 == path).map(|p| p.1.as_bytes().into());
        if self.plain { plain().or_else(|| self.own.read(path)) } else { self.own.read(path).or_else(plain) }
    }
    fn list(&self) -> Vec<String> {
        self.own.list()
    }
}

fn open(own: Rc<dyn AssetSource>, plain: bool) -> Result<Game, String> {
    let options = Options { scene: Some(SCENE.into()), scripts: false, rewind_memory: 0, snapshot_every: u64::MAX, ..Default::default() };
    let g = Game::from_assets(Rc::new(Files { own, plain }), None, options)?;
    match g.world.log.iter().find(|l| l.level == mote_core::world::Level::Error) {
        Some(e) if !plain => Err(e.message.clone()),
        _ => Ok(g),
    }
}

/// The interfaces of the scene, and the notes that each has.
fn pages(g: &Game) -> Vec<(mote_core::NodeId, Vec<Value>)> {
    g.world.of_type(UILayer::ID).into_iter().map(|id| {
        let notes = match g.world.node(id).v(UILayer::data) {
            Value::Map(m) => m.get("notes").and_then(|n| if let Value::List(l) = n { Some(l.to_vec()) } else { None }),
            _ => None,
        };
        (id, notes.unwrap_or_default())
    }).collect()
}

fn run(guest: Guest, files: impl FnOnce() -> Option<Rc<dyn AssetSource>>, s: &Shared) {
    let Some(own) = files() else { return s.shown.store(false, Relaxed) };
    let game = open(own.clone(), false).or_else(|e| {
        eprintln!("{SCENE}: {e}");
        open(own, true)
    });
    let Ok(mut game) = game else { return s.shown.store(false, Relaxed) };
    let mut renderer = guest.renderer();
    let pages = pages(&game);
    let first = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut pacer = crate::Pacer::new(game.world.settings.tick_rate);
    // Since when it is seen, the game's frames until then, and since when it draws again.
    let mut since = Some((s.now(), 0, None));
    let mut last = Instant::now();
    // The last announcement, and until when it counts.
    let (mut loads, mut until) = (mote_core::busy::loads(), 0);
    while !s.stop.load(Relaxed) {
        let (now, beat) = (s.now(), s.beat.load(Relaxed));
        let quiet = now.saturating_sub(beat) > s.patience.load(Relaxed);
        let beats = s.beats.load(Relaxed);
        let hidden = s.hidden.load(Relaxed);
        let announced = mote_core::busy::loads();
        if announced != loads {
            (loads, until) = (announced, now + EXPECTED);
        }
        let Some((came, before, behind)) = &mut since else {
            if quiet && !hidden && now < until {
                since = Some((now, beats, None));
                s.calm.store(0, Relaxed);
                s.shown.store(true, Relaxed);
                last = Instant::now();
            } else {
                std::thread::sleep(Duration::from_millis(40));
            }
            continue;
        };
        if s.busy.load(Relaxed) {
            // It goes on, however long: a game that is shown half loaded would stop again and again.
            (*before, *behind) = (beats, None);
        } else if beats > *before {
            behind.get_or_insert(now);
        }
        let slow = behind.is_some_and(|b| now - b > MOST) && beats >= *before + FRAMES;
        if hidden || slow || s.calm.load(Relaxed) >= CALM && now - *came >= LEAST && !quiet {
            since = None;
            renderer.cover(false);
            s.shown.store(false, Relaxed);
            *s.told.lock().unwrap_or_else(|e| e.into_inner()) = Told::default();
            continue;
        }
        let seconds = (now - *came) / 1000;
        tell(&mut game, &pages, s, seconds, first / 1000 + seconds / NOTE);
        for _ in 0..pacer.advance(last.elapsed().as_secs_f64(), 1.0) {
            let size = renderer.viewport().size.round();
            let new = (size != game.world.screen_size()).then_some(InputEvent::Screen { width: size.x, height: size.y });
            game.step(new.into_iter().collect());
            renderer.after_tick(&game.world);
        }
        let begun = Instant::now();
        last = begun;
        renderer.cover(true);
        if draw(&mut game, &mut renderer, pacer.alpha()).is_err() {
            break;
        }
        // Also where nothing waits for the display.
        std::thread::sleep(Duration::from_millis(15).saturating_sub(begun.elapsed()));
    }
    renderer.cover(false);
    s.shown.store(false, Relaxed);
}

fn draw(game: &mut Game, r: &mut Renderer, alpha: f32) -> Result<(), String> {
    game.draw(r, &View { alpha, ..Default::default() }, |_| vec![])
}

fn tell(g: &mut Game, pages: &[(mote_core::NodeId, Vec<Value>)], s: &Shared, seconds: u64, turn: u64) {
    let (doing, done, all) = {
        let t = s.told.lock().unwrap_or_else(|e| e.into_inner());
        (t.doing.clone(), t.done, t.all)
    };
    for (id, notes) in pages {
        let Value::Map(mut m) = g.world.node(*id).v(UILayer::data).clone() else { continue };
        let own = Arc::make_mut(&mut m);
        let note = notes.get(turn as usize % notes.len().max(1)).cloned().unwrap_or(Value::Str("".into()));
        let facts = [("doing", Value::Str(doing.as_str().into())), ("done", Value::Int(done as i64)), ("all", Value::Int(all as i64)), ("part", Value::Int((done * 100 / all.max(1)).min(100) as i64)), ("seconds", Value::Int(seconds as i64)), ("note", note)];
        own.extend(facts.map(|(k, v)| (k.into(), v)));
        let new = Value::Map(m);
        if *g.world.node(*id).v(UILayer::data) != new {
            let _ = g.world.set(*id, "data", new);
        }
    }
}

/// The project's list of pipelines, from a computer on which it was played.
pub const RECIPES: &str = "shaders.json";

/// Which shaders and pipelines the game needed, so that they are ready before the next time. A list comes with the game,
/// and the player's own grows with what was seen.
pub struct Recipes {
    file: Option<std::path::PathBuf>,
    /// How many are in the file.
    kept: usize,
    wait: f64,
}

impl Recipes {
    pub fn new(s: &mote_core::Settings, on: bool) -> Recipes {
        Recipes { file: on.then(|| crate::release::data_dir(&s.id).join(RECIPES)), kept: 0, wait: 0.0 }
    }
    /// Make all of both lists on several threads.
    ///
    /// The one bar of the start counts these and the `after` steps that follow. Gives back where it stands.
    pub fn prepare(&self, g: &Game, r: &mut Renderer, l: &Loading, after: usize) -> (usize, usize) {
        let shipped = g.world.assets.read(RECIPES).map(|b| b.to_vec());
        let own = self.file.as_ref().and_then(|f| std::fs::read(f).ok());
        // A list from another version of the engine is no use, and no harm.
        let mut all: Vec<Recipe> = [shipped, own].into_iter().flatten().filter_map(|b| serde_json::from_slice::<Vec<Recipe>>(&b).ok()).flatten().collect();
        all.sort_unstable();
        all.dedup();
        l.tell("", 0, all.len() + after);
        let steps = std::sync::atomic::AtomicUsize::new(0);
        r.prepare(&g.world, &all, &|done, all| {
            steps.fetch_max(done, Relaxed);
            l.tell("", done, all + after);
        });
        let done = steps.into_inner();
        (done, done + after)
    }
    /// Write down what is new, every few seconds.
    pub fn keep(&mut self, r: &Renderer, seconds: f64) {
        self.wait += seconds;
        let Some(f) = self.file.as_ref().filter(|_| self.wait > 5.0 && r.recipe_count() != self.kept) else { return };
        (self.wait, self.kept) = (0.0, r.recipe_count());
        let _ = f.parent().map(std::fs::create_dir_all);
        // A game that is closed in between must not leave half a list.
        let new = f.with_extension("new");
        if serde_json::to_vec(&r.recipes()).is_ok_and(|b| std::fs::write(&new, b).is_ok()) {
            let _ = std::fs::rename(new, f);
        }
    }
}
