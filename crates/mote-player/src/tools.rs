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
    #[cfg(not(target_arch = "wasm32"))]
    since_look: f64,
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
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Play {
    /// Let agents in, and start a playtest if one is wanted.
    pub fn start_tools(&mut self, root: &std::path::Path, options: Option<mote_agent::playtest::PlaytestOptions>) -> Result<(), String> {
        self.session.live = true;
        self.tools.server = Some(mote_agent::server::Server::start(root)?);
        if let Some(o) = options.as_ref().filter(|o| o.quiet) {
            self.session.chat = Some(o.clone());
        } else if let Some(o) = options {
            self.session.playtest = Some(Box::new(Playtest::new(&mut self.session, o)?));
        }
        Ok(())
    }
}
