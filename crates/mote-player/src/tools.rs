//! The development side of a running game: agent server, hot reload and playtest.

use crate::play::{Play, Session};
use mote_agent::playtest::Playtest;
use mote_core::input::InputEvent;

/// Seconds between looks at the project's files.
#[cfg(not(target_arch = "wasm32"))]
const LOOK: f64 = 0.25;

#[derive(Default)]
pub struct Tools {
    #[cfg(not(target_arch = "wasm32"))]
    server: Option<mote_agent::server::Server>,
    #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
    keeper: Option<Keeper>,
    #[cfg(not(target_arch = "wasm32"))]
    since_look: f64,
}

/// Copies every project file that changes, so that work done in a developer's release outlives the release: an update
/// replaces its folder. A thread of its own, because it reads and writes files all the time.
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub struct Keeper {
    thread: Option<std::thread::JoinHandle<()>>,
    stop: std::sync::mpsc::Sender<()>,
}

#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
impl Keeper {
    fn start(project: &std::path::Path, to: std::path::PathBuf) -> Keeper {
        let files = mote_runtime::assets::DirAssets(project.into());
        let (stop, stopped) = std::sync::mpsc::channel();
        let mut seen = files.scan();
        let thread = std::thread::spawn(move || loop {
            let last = !matches!(stopped.recv_timeout(std::time::Duration::from_secs(2)), Err(std::sync::mpsc::RecvTimeoutError::Timeout));
            let now = files.scan();
            let mut missed = vec![];
            for (f, _) in now.iter().filter(|(f, stamp)| seen.get(*f) != Some(stamp) && !f.starts_with("packs/")) {
                let copy = to.join(f);
                let done = std::fs::create_dir_all(copy.parent().unwrap_or(&to)).and_then(|()| std::fs::copy(files.0.join(f), &copy));
                if let Err(e) = done {
                    eprintln!("{}: {e}", copy.display());
                    missed.push(f.clone());
                }
            }
            // Those are tried again.
            seen = now;
            missed.iter().for_each(|f| { seen.remove(f); });
            if last {
                return;
            }
        });
        Keeper { thread: Some(thread), stop }
    }
}

#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
impl Drop for Keeper {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The chat of a developer's release. It is there without the `claude` program too, and then says what is missing.
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub fn delivered(project: &std::path::Path) -> Option<mote_agent::playtest::PlaytestOptions> {
    let settings = mote_core::Settings::parse(&std::fs::read_to_string(project.join("mote.toml")).ok()?).ok()?;
    mote_agent::playtest::keep_in(crate::release::keep(&settings).join("playtests"));
    let edited = mote_agent::scene_edit::carry_on(project, crate::release::keep(&settings).join("scenes"));
    if !edited.is_empty() {
        println!("edited before this release: {}", edited.join(", "));
    }
    let record = project.join(".mote/recorded").is_file();
    Some(mote_agent::playtest::PlaytestOptions { quiet: true, record, ..Default::default() })
}

/// The program was started to fetch speech recognition and write down the voices of the recorded tests.
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub fn speech() -> std::process::ExitCode {
    use mote_agent::playtest::speech;
    let done = speech::get().and_then(|said| {
        println!("{said}");
        let project = &mote_script::project::Delivered::here().ok_or("this is no developer's release")?.project;
        let settings = mote_core::Settings::parse(&std::fs::read_to_string(project.join("mote.toml")).map_err(|e| e.to_string())?)?;
        let tests = crate::release::keep(&settings).join("playtests");
        for t in std::fs::read_dir(&tests).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("voice.json").is_file()) {
            println!("{}", t.display());
            speech::transcribe(&t)?;
        }
        Ok(())
    });
    match done {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// The program was started to be the C# compiler.
#[cfg(all(feature = "window", not(target_arch = "wasm32")))]
pub fn compile(args: &[String]) -> std::process::ExitCode {
    match mote_script::project::compile(args) {
        Ok(code) => std::process::ExitCode::from(code.clamp(0, 255) as u8),
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Lend the session to its playtest.
pub(crate) fn playtest<R>(s: &mut Session, f: impl FnOnce(&mut Playtest, &mut Session) -> R) -> Option<R> {
    let mut p = s.playtest.take()?;
    let r = f(&mut p, s);
    s.playtest = Some(p);
    Some(r)
}

impl Tools {
    pub fn event(&mut self, s: &mut Session, e: &InputEvent) -> bool {
        if s.chat.is_some() && matches!(e, InputEvent::Key { key, pressed: true } if key == "F1") {
            if let Err(e) = mote_agent::playtest::begin(s) {
                s.game.world.log(mote_core::world::Level::Warning, "chat", mote_core::NodeId::NONE, e);
            }
        }
        playtest(s, |p, s| p.event(s, e)).unwrap_or(false)
    }

    /// Before the ticks of a frame.
    pub fn before(&mut self, s: &mut Session, seconds: f64) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(server) = &mut self.server {
                server.poll(s);
            }
            self.since_look += seconds;
            if self.since_look >= LOOK {
                self.since_look = 0.0;
                s.poll_files();
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (s, seconds);
    }

    pub fn after(&mut self, s: &mut Session, seconds: f64) {
        playtest(s, |p, s| p.update(s, seconds));
    }

    pub fn finish(&mut self, s: &mut Session) {
        playtest(s, |p, s| p.finish(s));
        (s.playtest, s.chat) = (None, None);
        #[cfg(all(feature = "window", not(target_arch = "wasm32")))]
        drop(self.keeper.take());
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Play {
    /// Let agents in, and start a playtest if one is wanted.
    pub fn start_tools(&mut self, root: &std::path::Path, options: Option<mote_agent::playtest::PlaytestOptions>) -> Result<(), String> {
        self.session.live = true;
        self.session.game.watch_files();
        self.tools.server = Some(mote_agent::server::Server::start(root)?);
        #[cfg(feature = "window")]
        if mote_script::project::Delivered::here().is_some_and(|d| d.project == root) {
            let settings = &self.session.game.world.settings;
            // By version, because a changed file is a change of the one it came from.
            self.tools.keeper = Some(Keeper::start(root, crate::release::keep(settings).join("changed").join(&settings.version)));
        }
        if let Some(o) = options.as_ref().filter(|o| o.quiet && !o.record) {
            self.session.chat = Some(o.clone());
        } else if let Some(o) = options {
            self.session.playtest = Some(Box::new(Playtest::new(&mut self.session, o)?));
        }
        Ok(())
    }
}
