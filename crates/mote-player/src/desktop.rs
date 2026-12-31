//! Windows, macOS and Linux: window, devices and the loop.

use crate::gauge::{Gauge, Shown};
use crate::loading::{Loading, Recipes};
use crate::play::{Play, Session};
use crate::release::{data_dir, Release};
use crate::steam::{self, Found};
use crate::{crash, keys, pads::Pads, PlayOptions};
use mote_core::display::{Display, Screen};
use mote_core::input::{InputEvent, TouchPhase};
use mote_core::{AssetSource, Settings};
use mote_render::Renderer;
use mote_runtime::{Game, Options};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::monitor::MonitorHandle;
use winit::window::{CursorGrabMode, CursorIcon, Fullscreen, Icon, Window, WindowId};

/// Pixels that count as one step of a mouse wheel, for touchpads.
const WHEEL_STEP: f64 = 40.0;
const PINCH_STEP: f64 = 0.12;

/// The file of a picture, or why there is none.
type Kept = Result<PathBuf, String>;

/// Open a window and play until the game or the player ends it. `what` is a project folder, a
/// `.pack` file, or a program with a `game.pack` next to it. Must run on the main thread.
pub fn run(what: impl AsRef<Path>, options: PlayOptions) -> Result<(), String> {
    let what = what.as_ref();
    let mut o = Options { scene: options.scene.clone(), ..Default::default() };
    let scripted = options.scripted.is_some();
    // Before the window, because Steam's overlay looks for the graphics device that comes with it, and before
    // the game, so that its first scripts know the player.
    let facts = o.steam.clone();
    let mut found = Ok(Found::NotUsed);
    let mut connect = |s: &Settings| {
        if !scripted {
            found = steam::connect(&s.steam, what);
        }
        if let Ok(Found::On(c)) = &found {
            *facts.borrow_mut() = c.borrow().facts().clone();
        }
        !matches!(found, Ok(Found::Again))
    };
    type Open = Box<dyn FnOnce() -> Result<Game, String>>;
    type Files = Box<dyn FnOnce() -> Option<Rc<dyn AssetSource>> + Send>;
    let folder = what.to_path_buf();
    let (settings, open, files): (Settings, Open, Files) = if what.is_dir() {
        if scripted {
            // Snapshots cost time that a release does not spend.
            o.rewind_memory = 0;
        } else {
            o.snapshot_share = 0.005;
            o.store = match delivered(what) {
                // The same saved games as a release for players.
                Some(dir) => mote_runtime::Storage(Rc::new(mote_runtime::FileStore::new(dir.join("saves")))),
                None => mote_runtime::project_storage(what),
            };
        }
        match std::fs::read_to_string(what.join("mote.toml")).ok().and_then(|t| Settings::parse(&t).ok()) {
            Some(s) => (s, Box::new({
                let folder = folder.clone();
                move || Game::open(folder, o)
            }), Box::new(move || Some(Rc::new(mote_runtime::assets::DirAssets(folder)) as _))),
            // `Game::open` tells what is wrong with the file.
            None => return Game::open(what, o).map(drop),
        }
    } else {
        let r = if what.extension().is_some_and(|e| e == "pack") {
            Release::of_pack(what)
        } else {
            Release::beside(what).ok_or_else(|| format!("{} is missing next to {}. A game consists of all files that were delivered together.", crate::release::PACK, what.display()))?
        };
        let read = r.read()?;
        let pack = r.pack.clone();
        (read.1.clone(), Box::new(move || r.open(read, o, scripted)), Box::new(move || Some(Rc::new(mote_runtime::PackAssets::open_file(&pack).ok()?) as _)))
    };
    if !connect(&settings) {
        return Ok(());
    }
    let (steam, no_steam) = match found {
        Ok(Found::On(c)) => (Some(c), None),
        Ok(_) => (None, None),
        Err(e) => (None, Some(e)),
    };
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn DisableProcessWindowsGhosting();
        }
        // Windows would lay a white window over the loading screen after five seconds.
        // SAFETY: takes nothing and only changes how this process is treated.
        unsafe { DisableProcessWindowsGhosting() };
    }
    let events = EventLoop::new().map_err(|e| {
        let screen = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
        if cfg!(target_os = "linux") && !screen {
            return "no window can be opened, because there is no screen here (neither WAYLAND_DISPLAY nor DISPLAY is set). `mote do`, `mote shot` and `mote test` play the game without one".into();
        }
        format!("no window can be opened: {e}")
    })?;
    let mut app = App {
        root: what.is_dir().then(|| what.to_path_buf()),
        options,
        start: Some(Start { settings, open, files }),
        steam,
        no_steam,
        view: None,
        failed: None,
    };
    events.run_app(&mut app).map_err(|e| format!("the window system failed: {e}"))?;
    if let Some(mut v) = app.view.take() {
        drop(v.loading.take());
        if let Some(r) = &v.play.session.renderer {
            v.recipes.keep(r, f64::INFINITY);
        }
        v.play.finish();
    }
    app.failed.map_or(Ok(()), Err)
}

/// The folder for the player's files if this project came with a developer's release.
fn delivered(project: &Path) -> Option<PathBuf> {
    mote_script::project::Delivered::here().filter(|d| d.project == project)?;
    let settings = mote_core::Settings::parse(&std::fs::read_to_string(project.join("mote.toml")).ok()?).ok()?;
    Some(data_dir(&settings.id))
}

/// A game that waits for its window.
struct Start {
    settings: Settings,
    open: Box<dyn FnOnce() -> Result<Game, String>>,
    /// The project's files once more, for the thread of the loading screen.
    files: Box<dyn FnOnce() -> Option<Rc<dyn AssetSource>> + Send>,
}

struct App {
    root: Option<PathBuf>,
    options: PlayOptions,
    start: Option<Start>,
    steam: Option<steam::Shared>,
    /// Why a game that wants Steam has to do without.
    no_steam: Option<String>,
    view: Option<View>,
    failed: Option<String>,
}

/// Milliseconds of loading between two signs of life, while the loading screen hides the game.
const LOAD: u64 = 100;
/// Time between two looks at where the power comes from.
const BATTERY: Duration = Duration::from_secs(5);
/// On battery at least this level of `Detail::LEVELS`.
const SAVED_LEVEL: usize = 2;

/// Everything that exists while the window is open.
struct View {
    window: Arc<Window>,
    play: Play,
    pads: Pads,
    clipboard: Option<arboard::Clipboard>,
    modifiers: ModifiersState,
    last: Instant,
    display: Display,
    /// Pictures on their way into files.
    photos: (Sender<Kept>, Receiver<Kept>),
    /// The size as a window, and whether the full screen went to another screen, to which the window then has to follow.
    windowed: PhysicalSize<u32>,
    left: bool,
    /// See `least`.
    least: Duration,
    /// When somebody last looked whether the computer runs on its battery.
    battery_at: Instant,
    focused: bool,
    occluded: bool,
    captured: bool,
    /// The last scrolling came from a trackpad: the game reads it as the key `Trackpad`.
    trackpad: bool,
    /// How far two fingers have pinched since the last wheel step.
    pinch: f64,
    /// How to hold a captured mouse.
    recenter: bool,
    typing: bool,
    cursor: &'static str,
    title: String,
    problem: Option<String>,
    painter: crate::clock::Painter,
    /// Hides the game while it cannot draw.
    loading: Option<Loading>,
    /// Steps done and all of them, for the bar of the start. It goes on while crowd bodies are loaded.
    bar: (usize, usize),
    recipes: Recipes,
}

impl App {
    /// What test versions show: small from the start in those that were delivered, and behind its key in `mote play`.
    fn gauge(&self, play: &Play, refresh: u32) -> Option<Gauge> {
        let w = &play.session.game.world;
        let project = self.root.as_ref().filter(|r| delivered(r).is_none());
        let test = self.root.is_some() || w.assets.read(crate::release::TEST).is_some();
        (test && !play.is_scripted()).then(|| {
            let mut g = match project {
                Some(r) => Gauge::new(r.join(".mote"), Shown::Off),
                None => Gauge::new(crate::release::keep(&w.settings), Shown::Small),
            };
            g.refresh = refresh as f64 / 1000.0;
            g
        })
    }

    fn open(&mut self, el: &ActiveEventLoop) -> Result<View, String> {
        let Start { settings: s, open, files } = self.start.take().ok_or("the window was closed")?;
        // What the player chose last time, then what the project says.
        let mut display = Display { fullscreen: s.window.fullscreen, vsync: s.window.vsync, max_fps: s.window.max_fps, battery: crate::battery::now(), screens: screens(el.available_monitors(), el.primary_monitor()), ..Default::default() };
        if let Ok(kept) = std::fs::read_to_string(window_file(&s.id)) {
            display.read(&kept);
        }
        if let Some(on) = self.options.fullscreen {
            display.fullscreen = on;
        }
        let chosen = el.available_monitors().find(|m| m.name().is_some_and(|n| n == display.screen));
        let monitor = chosen.clone().or_else(|| el.primary_monitor()).or_else(|| el.available_monitors().next());
        let size = match self.options.size {
            Some((w, h)) => LogicalSize::new(w as f64, h as f64),
            None => {
                let m = monitor.as_ref().map(|m| m.size().to_logical::<f64>(m.scale_factor()));
                window_size((s.window.width, s.window.height), m.map(|m| (m.width, m.height)))
            }
        };
        let mut attributes = Window::default_attributes()
            .with_title(s.title())
            .with_resizable(s.window.resizable)
            .with_fullscreen(display.fullscreen.then(|| Fullscreen::Borderless(chosen.clone())))
            .with_inner_size(size);
        if let Some(m) = &chosen {
            attributes = attributes.with_position(middle(m, size.to_physical(m.scale_factor())));
        }
        let window = Arc::new(el.create_window(attributes).map_err(|e| format!("no window can be opened: {e}"))?);
        let (px, scale) = (window.inner_size(), window.scale_factor());
        let vsync = display.vsync && self.options.scripted.is_none();
        let mut renderer = block_on(Renderer::new_for_surface(window.clone(), px.width.max(1), px.height.max(1), vsync))?;
        renderer.fine = scale as f32;
        let loading = if self.options.scripted.is_some() { None } else { renderer.guest().map(|g| Loading::start(g, files)) };
        let mut game = open()?;
        // The same player in every game made with the engine on this computer would be more than anybody asked for.
        game.set_internet(data_dir(&s.id).join("net.key"));
        if let Some(c) = &self.steam {
            steam::connect_friends(&mut game, c);
        }
        if !s.window.icon.is_empty() {
            window.set_window_icon(game.world.assets.read(&s.window.icon).and_then(|png| load_icon(&png)));
        }
        let recipes = Recipes::new(&s, loading.is_some());
        let mut bar = (0, 0);
        if let Some(l) = &loading {
            let loads = renderer.loads_waiting(&game.world);
            bar = recipes.prepare(&game, &mut renderer, l, loads);
            // What the lists did not know is made beside the game, never in front of the player.
            renderer.set_background(true);
        }
        let dir = self.root.as_ref().filter(|r| delivered(r).is_none()).map_or_else(|| data_dir(&s.id).join("crashes"), |r| r.join(".mote/crashes"));
        crash::watch(&game, &renderer.adapter(), dir);
        let refresh = monitor.and_then(|m| m.refresh_rate_millihertz()).unwrap_or(60_000).max(20_000);
        let mut session = Session::new(game);
        session.renderer = Some(renderer);
        let mut play = Play::new(session, self.options.scripted.take());
        play.gauge = self.gauge(&play, refresh);
        play.mute = self.options.mute;
        play.steam = self.steam.take();
        if let Some(e) = self.no_steam.take() {
            play.warn("steam", format!("Steam is off: {e}"));
        }
        #[cfg(feature = "tools")]
        if let (Some(root), false) = (&self.root, play.is_scripted()) {
            play.start_tools(root, self.options.playtest.take())?;
        }
        let (pads, problem) = Pads::new();
        if let Some(p) = problem {
            play.warn("input", p);
        }
        window.request_redraw();
        Ok(View {
            window,
            play,
            pads,
            clipboard: None,
            modifiers: ModifiersState::empty(),
            last: Instant::now(),
            least: least(&display, refresh),
            battery_at: Instant::now(),
            display,
            photos: channel(),
            windowed: size.to_physical(scale),
            left: false,
            focused: true,
            occluded: false,
            captured: false,
            trackpad: false,
            pinch: 0.0,
            #[cfg(target_os = "linux")]
            recenter: winit::platform::x11::ActiveEventLoopExtX11::is_x11(el),
            #[cfg(not(target_os = "linux"))]
            recenter: false,
            typing: false,
            cursor: "default",
            title: s.title().to_string(),
            problem: None,
            painter: Default::default(),
            loading,
            bar,
            recipes,
        })
    }
}

/// Holds what the player chose for the window, see `Display::write`.
fn window_file(id: &str) -> PathBuf {
    data_dir(id).join("window.txt")
}

fn screens(all: impl Iterator<Item = MonitorHandle>, main: Option<MonitorHandle>) -> Vec<Screen> {
    let mut all: Vec<MonitorHandle> = all.collect();
    all.sort_by_key(|m| (m.position().x, m.position().y));
    let one = |m: &MonitorHandle| {
        let PhysicalSize { width, height } = m.size();
        Some(Screen { name: m.name()?, width, height, hertz: m.refresh_rate_millihertz().map_or(0, |r| (r + 500) / 1000), main: main.as_ref() == Some(m) })
    };
    all.iter().filter_map(one).collect()
}

/// Where a window of this size stands in the middle of a screen.
fn middle(m: &MonitorHandle, window: PhysicalSize<u32>) -> PhysicalPosition<i32> {
    let (at, size) = (m.position(), m.size());
    PhysicalPosition::new(at.x + (size.width as i32 - window.width as i32).max(0) / 2, at.y + (size.height as i32 - window.height as i32).max(0) / 2)
}

/// Shortest time between pictures. A little less than one of the screen, for systems on which vsync does not hold us back.
fn least(d: &Display, refresh: u32) -> Duration {
    let screen = if d.vsync { 850.0 / refresh.max(20_000) as f64 } else { 0.0 };
    Duration::from_secs_f64(if d.most() > 0 { screen.max(1.0 / d.most() as f64) } else { screen })
}

/// The design size, enlarged by whole steps for small pixel art and reduced for small screens.
fn window_size(design: (u32, u32), monitor: Option<(f64, f64)>) -> LogicalSize<f64> {
    let (w, h) = (design.0 as f64, design.1 as f64);
    let Some((mw, mh)) = monitor.filter(|m| m.0 > 1.0 && m.1 > 1.0) else { return LogicalSize::new(w, h) };
    let room = (mw * 0.9 / w).min(mh * 0.85 / h);
    let k = if room < 1.0 { room } else { room.floor().min((960.0 / w).ceil().max(1.0)) };
    LogicalSize::new((w * k).round(), (h * k).round())
}

fn load_icon(png: &[u8]) -> Option<Icon> {
    let i = image::load_from_memory(png).ok()?;
    let i = if i.width() > 256 || i.height() > 256 { i.resize(256, 256, image::imageops::FilterType::Triangle) } else { i }.into_rgba8();
    let (w, h) = i.dimensions();
    Icon::from_rgba(i.into_raw(), w, h).ok()
}

/// Waiting for the graphics card is the only thing awaited here, and it needs no executor.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(std::thread::current())).into();
    let mut cx = std::task::Context::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(r) => return r,
            std::task::Poll::Pending => std::thread::park_timeout(Duration::from_millis(5)),
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(el) {
            Ok(v) => self.view = Some(v),
            Err(e) => {
                self.failed = Some(e);
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let Some(v) = &mut self.view else { return };
        match e {
            WindowEvent::CloseRequested if !v.play.may_leave() => {}
            WindowEvent::CloseRequested | WindowEvent::Destroyed => el.exit(),
            WindowEvent::RedrawRequested => v.frame(el),
            e => v.event(e),
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, e: DeviceEvent) {
        if let (Some(v), DeviceEvent::MouseMotion { delta }) = (&mut self.view, e) {
            if v.captured && v.focused {
                v.play.mouse_pushed(delta.0, delta.1);
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(v) = &mut self.view else { return };
        if v.hidden() {
            // The system sends no redraws now, but the game goes on.
            let next = v.last + Duration::from_secs_f64(1.0 / 60.0);
            if Instant::now() >= next {
                v.frame(el);
            }
            el.set_control_flow(ControlFlow::WaitUntil(v.last + Duration::from_secs_f64(1.0 / 60.0)));
            return;
        }
        let next = v.last + v.least;
        if Instant::now() >= next {
            el.set_control_flow(ControlFlow::Poll);
            v.window.request_redraw();
        } else {
            el.set_control_flow(ControlFlow::WaitUntil(next));
        }
    }
}

impl View {
    fn hidden(&self) -> bool {
        let s = self.window.inner_size();
        self.occluded || s.width == 0 || s.height == 0 || self.window.is_minimized() == Some(true)
    }

    fn event(&mut self, e: WindowEvent) {
        match e {
            WindowEvent::Resized(PhysicalSize { width, height }) if width > 0 && height > 0 => {
                // Also when the system's own button did it.
                self.display.fullscreen = self.window.fullscreen().is_some();
                if let Some(r) = &mut self.play.session.renderer {
                    r.resize(width, height);
                }
            }
            WindowEvent::Moved(_) => self.pace(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(r) = &mut self.play.session.renderer {
                    r.fine = scale_factor as f32;
                }
            }
            WindowEvent::Occluded(o) => self.occluded = o,
            WindowEvent::Focused(on) => {
                self.focused = on;
                self.captured = false;
                if !on {
                    self.modifiers = ModifiersState::empty();
                    self.trackpad = false;
                    self.play.input(InputEvent::ReleaseAll);
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            // X11 repeats presses for keys held when the window gets the focus, for its own shortcuts.
            WindowEvent::KeyboardInput { event, is_synthetic, .. } if !(is_synthetic && event.state.is_pressed()) => self.key(event),
            WindowEvent::Ime(Ime::Commit(text)) => self.play.input(InputEvent::Text { text }),
            WindowEvent::CursorMoved { position: PhysicalPosition { x, y }, .. } => self.play.mouse_at(x, y),
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => "left",
                    MouseButton::Right => "right",
                    MouseButton::Middle => "middle",
                    _ => return,
                };
                self.play.input(InputEvent::MouseButton { button: button.into(), pressed: state == ElementState::Pressed });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => ((p.x / WHEEL_STEP) as f32, (p.y / WHEEL_STEP) as f32),
                };
                if (dx, dy) != (0.0, 0.0) {
                    self.trackpad(cfg!(target_os = "macos") && matches!(delta, MouseScrollDelta::PixelDelta(_)));
                    self.play.input(InputEvent::Wheel { dx, dy });
                }
            }
            // Spreading two fingers on a trackpad zooms in, as turning the wheel up does.
            WindowEvent::PinchGesture { delta, .. } if delta.is_finite() => {
                self.pinch += delta;
                while self.pinch.abs() >= PINCH_STEP {
                    let step = self.pinch.signum();
                    self.pinch -= step * PINCH_STEP;
                    self.trackpad(false);
                    self.play.input(InputEvent::Wheel { dx: 0.0, dy: step as f32 });
                }
            }
            WindowEvent::Touch(t) => {
                let phase = match t.phase {
                    winit::event::TouchPhase::Started => TouchPhase::Start,
                    winit::event::TouchPhase::Moved => TouchPhase::Move,
                    _ => TouchPhase::End,
                };
                let (x, y) = self.play.at(t.location.x, t.location.y);
                self.play.input(InputEvent::Touch { id: t.id, x, y, phase });
            }
            _ => {}
        }
    }

    fn trackpad(&mut self, on: bool) {
        if self.trackpad != on {
            self.trackpad = on;
            self.play.input(InputEvent::Key { key: "Trackpad".into(), pressed: on });
        }
    }

    fn switch_fullscreen(&mut self) {
        let d = &mut self.play.session.game.world.display;
        (d.fullscreen, d.asked) = (!d.fullscreen, true);
    }

    /// Do what the game asked of the window, and tell it how things are. A restarted game knows nothing yet.
    fn display(&mut self) {
        let d = &mut self.play.session.game.world.display;
        let (asked, look) = (std::mem::take(&mut d.asked), std::mem::take(&mut d.look));
        let new = if asked { d.clone() } else { self.display.clone() };
        if self.battery_at.elapsed() > BATTERY {
            self.battery_at = Instant::now();
            let on = crate::battery::now();
            if on != self.display.battery {
                self.display.battery = on;
                self.pace();
            }
        }
        if look {
            self.display.screens = screens(self.window.available_monitors(), self.window.primary_monitor());
        }
        if asked && !self.play.is_scripted() {
            self.follow(new);
        }
        let d = &mut self.play.session.game.world.display;
        if *d != self.display {
            d.clone_from(&self.display);
        }
    }

    /// Take the picture that the game asked for, and tell it of those that are in their files by now.
    fn photograph(&mut self) {
        let scripted = self.play.is_scripted();
        let s = &mut self.play.session;
        if let Some(want) = s.game.world.display.picture.take().filter(|_| !scripted) {
            let done = match &mut s.renderer {
                Some(r) => {
                    let view = mote_render::View { hide_ui: true, ..Default::default() };
                    r.photograph(want.height, |r| s.game.draw(r, &view, |_| vec![]))
                }
                None => Err("there is no picture".into()),
            };
            let (to, title) = (self.photos.0.clone(), s.game.world.settings.title().to_string());
            // Packing millions of pixels takes a while.
            std::thread::spawn(move || {
                let _ = to.send(done.and_then(|i| crate::photos::keep(i, want.aspect, &title)));
            });
        }
        for done in self.photos.1.try_iter() {
            let t = &mut self.display.taken;
            t.count += 1;
            (t.file, t.error) = match done {
                Ok(p) => (p.display().to_string(), String::new()),
                Err(e) => (String::new(), e),
            };
        }
    }

    fn follow(&mut self, new: Display) {
        let old = self.display.clone();
        self.display = Display { screens: old.screens.clone(), battery: old.battery, taken: old.taken.clone(), picture: None, ..new };
        let chosen = self.window.available_monitors().find(|m| m.name().is_some_and(|n| n == self.display.screen));
        let moves = self.display.screen != old.screen;
        if moves || self.display.fullscreen != old.fullscreen {
            // From one full screen to another without a stop in between: not every system does that.
            if !self.display.fullscreen || (moves && old.fullscreen) {
                self.window.set_fullscreen(None);
            }
            if self.display.fullscreen && !old.fullscreen {
                self.windowed = self.window.inner_size();
            }
            // The chosen one may be unplugged: then the window comes back on one that is there.
            let away = chosen.is_none() && !self.display.screen.is_empty();
            let follows = moves || ((self.left || away) && !self.display.fullscreen);
            let target = chosen.clone().or_else(|| self.window.primary_monitor()).or_else(|| self.window.available_monitors().next());
            self.left = moves && self.display.fullscreen;
            if let (Some(m), true) = (&target, follows) {
                self.window.set_outer_position(middle(m, self.windowed));
            }
            if self.display.fullscreen {
                // A window that somebody dragged elsewhere fills the screen it is on.
                let here = self.window.current_monitor();
                self.window.set_fullscreen(Some(Fullscreen::Borderless(if moves { chosen } else { here })));
            }
        }
        if self.display.vsync != old.vsync {
            if let Some(r) = &mut self.play.session.renderer {
                r.set_vsync(self.display.vsync);
            }
        }
        self.pace();
        let file = window_file(&self.play.session.game.world.settings.id);
        // A disk that takes nothing only means that it is not remembered.
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(file, self.display.write());
    }

    /// The screen under the window may be another one now.
    fn pace(&mut self) {
        let refresh = self.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).unwrap_or(60_000);
        self.least = least(&self.display, refresh);
        if let Some(g) = &mut self.play.gauge {
            g.refresh = refresh.max(20_000) as f64 / 1000.0;
        }
    }

    fn key(&mut self, e: KeyEvent) {
        let pressed = e.state == ElementState::Pressed;
        let PhysicalKey::Code(code) = e.physical_key else { return };
        let command = if cfg!(target_os = "macos") { self.modifiers.super_key() } else { self.modifiers.control_key() };
        let full = code == KeyCode::F11 || (code == KeyCode::Enter && self.modifiers.alt_key()) || (cfg!(target_os = "macos") && code == KeyCode::KeyF && self.modifiers.control_key() && self.modifiers.super_key());
        if full {
            if pressed && !e.repeat {
                self.switch_fullscreen();
            }
            return;
        }
        // The engine makes its own repeats, on ticks.
        if !e.repeat {
            self.play.input(InputEvent::Key { key: keys::from_winit(code), pressed });
        }
        if !pressed {
            return;
        }
        if command && code == KeyCode::KeyV {
            let text = self.clipboard().and_then(|c| c.get_text().ok());
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                self.play.input(InputEvent::Text { text });
            }
        } else if let Some(t) = e.text.filter(|_| !command) {
            let text: String = t.chars().filter(|c| !c.is_control()).collect();
            if !text.is_empty() {
                self.play.input(InputEvent::Text { text });
            }
        }
    }

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }

    fn frame(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        let seconds = (now - self.last).as_secs_f64();
        self.last = now;
        let mut found = vec![];
        self.pads.poll(self.focused, &mut found);
        found.into_iter().for_each(|e| self.play.input(e));
        self.sound();
        let hidden = self.hidden();
        let (covered, more) = self.wait(seconds, hidden);
        self.play.covered = covered;
        if !hidden && !covered && !self.play.is_scripted() {
            let chosen = self.play.session.game.world.detail;
            let saved = if self.display.saves() { SAVED_LEVEL } else { 0 };
            // A kept picture says nothing about how much the computer can draw.
            let kept = chosen.is_none() && self.play.session.renderer.as_ref().is_some_and(|r| r.kept_still());
            let level = if kept { self.painter.level } else { self.painter.draws(seconds, chosen, self.least.as_secs_f64()) }.max(saved);
            if let Some(g) = &mut self.play.gauge {
                g.level = level;
            }
            if let Some(r) = &mut self.play.session.renderer {
                (r.detail, r.at_least) = (mote_render::Detail::LEVELS[level], saved);
            }
        }
        match self.play.frame(seconds, !hidden && !more) {
            Ok(()) => self.problem = None,
            Err(e) => {
                // The system may take a surface away at any time; a new one usually works.
                let again = self.play.session.renderer.as_mut().map(|r| r.set_surface(self.window.clone()));
                if self.problem.as_ref() != Some(&e) {
                    self.play.warn("render", format!("{e}{}", again.and_then(Result::err).map(|e| format!("; {e}")).unwrap_or_default()));
                    self.problem = Some(e);
                }
            }
        }
        self.dress();
        self.photograph();
        self.display();
        if self.play.has_left() || self.play.quit() && (self.play.is_scripted() || self.play.may_leave()) {
            self.save_report();
            el.exit();
        }
    }

    /// Sign of life for the loading screen. While it hides the game, that loads what nobody saw yet. Whether it
    /// does, and whether there is more to load: until then no picture is needed.
    fn wait(&mut self, seconds: f64, hidden: bool) -> (bool, bool) {
        let Some(l) = &self.loading else { return (false, false) };
        let covered = l.is_shown();
        let s = &mut self.play.session;
        let left = s.renderer.as_mut().filter(|_| covered).map_or(0, |r| r.load(&s.game.world, LOAD));
        let more = left > 0;
        if !covered {
            self.bar = (0, 0);
        } else if more || self.bar.1 > 0 {
            // The world may ask for more on the way; the bar never goes back.
            self.bar = (self.bar.1.saturating_sub(left).max(self.bar.0), self.bar.1.max(left));
            l.tell("", self.bar.0, self.bar.1);
        }
        l.beat(seconds, !more, hidden);
        if let Some(r) = &s.renderer {
            self.recipes.keep(r, seconds);
        }
        (covered, more)
    }

    /// Also after a restart, which makes a new, silent game.
    fn sound(&mut self) {
        if self.play.mute || self.play.session.game.audio(|_, a| a.is_attached()) {
            return;
        }
        if let Err(e) = self.play.session.game.audio(|_, a| a.open_device()) {
            self.play.warn("audio", e);
        }
    }

    /// Bring mouse, title and keyboard in line with what the game wants.
    fn dress(&mut self) {
        let capture = self.play.captured() && self.focused;
        if self.recenter {
            // X servers report every raw motion twice to a program that grabs the mouse, so
            // there the hidden mouse is put back to the middle all the time instead.
            self.captured = capture;
            if capture {
                let s = self.window.inner_size();
                let _ = self.window.set_cursor_position(PhysicalPosition::new(s.width / 2, s.height / 2));
            }
        } else if capture != self.captured {
            let grab = |m| self.window.set_cursor_grab(m).is_ok();
            // Not every system can hold the mouse in place, but each can keep it inside.
            self.captured = if capture { grab(CursorGrabMode::Locked) || grab(CursorGrabMode::Confined) } else { !grab(CursorGrabMode::None) };
            self.cursor = "";
        }
        let cursor = if self.captured { "none" } else { self.play.cursor() };
        if cursor != self.cursor {
            self.cursor = cursor;
            self.window.set_cursor_visible(cursor != "none");
            if let Ok(c) = cursor.parse::<CursorIcon>() {
                self.window.set_cursor(c);
            }
        }
        let typing = self.play.wants_text();
        if typing != self.typing {
            self.typing = typing;
            self.window.set_ime_allowed(typing);
            if typing {
                let s = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
                self.window.set_ime_cursor_area(LogicalPosition::new(s.width * 0.3, s.height * 0.5), LogicalSize::new(200.0, 20.0));
            }
        }
        if let Some(text) = self.play.take_copied() {
            if let Some(c) = self.clipboard() {
                let _ = c.set_text(text);
            }
        }
        let title = self.play.session.game.world.settings.title();
        if title != self.title {
            self.title = title.to_string();
            self.window.set_title(&self.title);
        }
    }

    fn save_report(&mut self) {
        let picture = self.play.session.renderer.as_ref().and_then(|r| r.capture().ok());
        let pixels = picture.as_ref().map_or(&[][..], |i| &i.rgba);
        let Some((s, r)) = self.play.scripted_report(pixels) else { return };
        if s.report.is_empty() {
            return;
        }
        if let Some(png) = picture.and_then(|i| mote_render::encode_png(&i).ok()) {
            let _ = std::fs::write(Path::new(&s.report).with_extension("png"), png);
        }
        if let Err(e) = std::fs::write(&s.report, serde_json::to_string_pretty(&r).unwrap_or_default()) {
            eprintln!("{}: {e}", s.report);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_fit_the_screen() {
        let size = |d, m| {
            let s = window_size(d, m);
            (s.width, s.height)
        };
        assert_eq!(size((1280, 720), Some((1920.0, 1080.0))), (1280.0, 720.0));
        assert_eq!(size((320, 180), Some((1920.0, 1080.0))), (960.0, 540.0), "pixel art grows by whole steps");
        let (w, h) = size((1920, 1080), Some((1366.0, 768.0)));
        assert!(w < 1366.0 && h < 768.0 && (w / h - 16.0 / 9.0).abs() < 0.01);
        assert_eq!(size((800, 600), None), (800.0, 600.0));
    }
}
