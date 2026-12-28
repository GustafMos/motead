//! Playing together: carries what the session of `mote-net` brings into the ticks of the game.

use crate::{Begin, Game};
use mote_core::input::InputEvent;
use mote_core::net::NetRequest;
use mote_core::{AssetSource, NodeId};
use mote_net::{Identity, Session, Wire};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Makes the connection when a script asks for one. A code is given when joining.
pub type MakeWire = Rc<dyn Fn(Option<&str>) -> Result<Box<dyn Wire>, String>>;

/// File in a release that stands for its scripts, whose source is not in the pack.
pub const SCRIPTS_ID: &str = "scripts.id";

/// Milliseconds that catching up may take in one tick, so that the picture goes on.
const CATCH_UP: f64 = 12.0;

#[derive(Default)]
pub(crate) struct Together {
    pub make: Option<MakeWire>,
    pub session: Option<Session>,
    /// Input that the connection has for the next tick.
    carry: Vec<InputEvent>,
    search: Option<mote_net::lan::Search>,
    id: Option<Identity>,
    /// Whether a script opens the game for others at all.
    shares: std::cell::OnceCell<bool>,
}

/// Fingerprint of all scripts, the same for line ends of any system.
pub fn scripts_id(files: &dyn AssetSource) -> String {
    let mut all = vec![];
    for f in files.list().iter().filter(|f| f.ends_with(".cs")) {
        all.extend(f.bytes());
        all.push(0);
        all.extend(files.read(f).unwrap_or_default().iter().copied().filter(|b| *b != b'\r'));
    }
    format!("{:016x}", mote_core::snapshot::fingerprint(&all))
}

fn decides(f: &str) -> bool {
    const NOT: &[&str] = &["cs", "csproj", "md", "test", "replay", "log", "sln", "slnx", "py", "sh", "id"];
    !NOT.contains(&f.rsplit('.').next().unwrap_or("")) && !f.starts_with('.') && f != "shelf.json"
}

/// What decides over the course of a game besides the engine: its files, each with a fingerprint. Not what only
/// developers have beside it, because a build for them and the one for players play together.
pub fn deciding_files(files: &dyn AssetSource) -> BTreeMap<String, u64> {
    files.list().into_iter().filter(|f| decides(f)).map(|f| (f.clone(), mote_core::snapshot::fingerprint(&files.read(&f).unwrap_or_default()))).collect()
}

/// The engine, the scripts and the files of a game in one short text. Computers with the same one can play together.
pub fn version_of(files: &dyn AssetSource) -> String {
    let text: String = deciding_files(files).iter().map(|(k, v)| format!("{k} {v:016x}\n")).collect();
    let scripts = files.read(SCRIPTS_ID).map_or_else(|| scripts_id(files), |b| String::from_utf8_lossy(&b).into_owned());
    format!("{}-{scripts}-{:016x}", env!("CARGO_PKG_VERSION"), mote_core::snapshot::fingerprint(text.as_bytes()))
}

impl Game {
    /// How this game reaches others. Without it, `Net.Host` and `Net.Join` only say that it is not possible.
    pub fn set_wires(&mut self, make: MakeWire) {
        self.net.make = Some(make);
    }
    pub fn wires(&self) -> Option<MakeWire> {
        self.net.make.clone()
    }
    /// Reach others over the local network and the internet. `key` is the file that says who this computer is;
    /// it is only made and read when somebody plays with others.
    #[cfg(feature = "internet")]
    pub fn set_internet(&mut self, key: std::path::PathBuf) {
        // Two games on one computer are two players only if they have two keys.
        let key = std::env::var_os("MOTE_NET_KEY").filter(|v| !v.is_empty()).map_or(key, Into::into);
        let relay = self.world.settings.net.relay.clone();
        self.set_wires(Rc::new(move |_| {
            let relay = if relay.is_empty() { mote_net::internet::Relay::Public } else { mote_net::internet::Relay::Own(relay.clone()) };
            Ok(Box::new(mote_net::internet::InternetWire::new(mote_net::internet::key_in(&key)?, relay)))
        }));
    }
    pub fn session(&self) -> Option<&Session> {
        self.net.session.as_ref()
    }
    pub fn session_mut(&mut self) -> Option<&mut Session> {
        self.net.session.as_mut()
    }

    /// Two computers can only play together when these are equal: everything that decides what happens.
    pub fn identity(&mut self) -> Identity {
        if let Some(i) = &self.net.id {
            return i.clone();
        }
        let version = format!("{} {}", self.world.settings.version, version_of(&*self.world.assets));
        let id = Identity { game: self.world.settings.name.clone(), version };
        self.net.id = Some(id.clone());
        id
    }

    /// A file of the game changed while it runs. From now on this is another version, and those who play along have the
    /// old one: they are told, and the shared game ends.
    pub(crate) fn became_another(&mut self, files: &[&str]) {
        if !files.iter().any(|f| f.ends_with(".cs") || decides(f)) || self.net.id.take().is_none() {
            return;
        }
        let id = self.identity();
        if let Some(s) = self.net.session.as_mut() {
            s.became(id);
        }
    }
    /// What somebody should know before they change the running game, if it is one that is played with others.
    pub fn before_a_change(&self) -> Option<&'static str> {
        let link = &self.world.input.link;
        if self.net.session.is_some() && link.players.iter().filter(|p| p.here).count() > 1 {
            return Some("Others are playing along. A change makes this another version of the game, and the game you share ends.");
        }
        let shares = *self.net.shares.get_or_init(|| {
            let a = &self.world.assets;
            a.list().iter().any(|f| f.ends_with(".cs") && a.read(f).is_some_and(|t| String::from_utf8_lossy(&t).contains("Net.Host(")))
        });
        shares.then_some("A change makes this another version of the game. To play together, the others need the same one.")
    }

    /// One tick with the others. More than one when this computer has to catch up.
    pub(crate) fn step_net(&mut self, mut events: Vec<InputEvent>) {
        let from = (self.options.clock)();
        events.append(&mut self.net.carry);
        loop {
            let mut again = false;
            if let Some(mut s) = self.net.session.take() {
                let now = (self.options.clock)();
                if let Some(data) = s.poll(&mut self.world, now) {
                    if let Err(e) = self.take_over(&data) {
                        self.world.error("net", NodeId::NONE, format!("the state of the host does not fit: {e}"));
                        s.leave("The game of the host does not fit this one.");
                    }
                }
                events.extend(s.next(&self.world));
                let waited = events.iter().any(|e| matches!(e, InputEvent::Waiting));
                self.advance(std::mem::take(&mut events), true);
                s.after(&mut self.world, waited);
                again = s.hurry(&self.world);
                if s.over() {
                    self.net.carry = s.farewell();
                    again = false;
                } else {
                    self.net.session = Some(s);
                }
            } else {
                self.advance(std::mem::take(&mut events), true);
            }
            #[cfg(feature = "view")]
            self.serve_voices();
            self.serve_saves();
            self.serve_net();
            if !again || (self.options.clock)() - from > CATCH_UP {
                break;
            }
        }
        if let Some(l) = self.net.search.as_mut() {
            let id = self.net.id.clone().unwrap_or_default();
            if let Some(found) = l.poll((self.options.clock)(), &id) {
                let mut link = self.net.session.as_ref().map_or_else(|| self.world.input.link.clone(), |s| s.link().clone());
                link.found = found;
                match self.net.session.as_mut() {
                    Some(s) => s.set_found(link.found),
                    None => self.net.carry.push(InputEvent::Link(Box::new(link))),
                }
            }
        }
    }

    /// Carry voices between the network and the voice chat, which has its own thread.
    #[cfg(feature = "view")]
    fn serve_voices(&mut self) {
        let mut s = self.net.session.take();
        let together = s.as_ref().is_some_and(|s| s.link().on() && s.link().players.iter().filter(|p| p.here).count() > 1);
        let state = self.audio(|_, a| {
            let state = a.serve_voice(together);
            if let Some(s) = &mut s {
                let came = std::mem::take(&mut s.voices);
                if let Some(t) = a.talk() {
                    came.into_iter().for_each(|p| t.take(p));
                    t.packets().into_iter().for_each(|p| s.say(p));
                }
            }
            state
        });
        self.net.session = s;
        if let Some(v) = state.filter(|v| *v != self.world.input.voice) {
            self.net.carry.push(InputEvent::Voice(Box::new(v)));
        }
    }

    /// Go on with the state of the host.
    fn take_over(&mut self, data: &[u8]) -> Result<(), String> {
        self.world.load_shared(data)?;
        self.time.taken_over(self.world.tick, Begin { user: crate::store::pack(&self.world.user.to_value()), moment: data.into(), ..Default::default() });
        self.unsaved = 0;
        self.snapshot();
        Ok(())
    }

    /// Do what scripts asked of the connection.
    fn serve_net(&mut self) {
        for r in std::mem::take(&mut self.world.net_requests) {
            match r {
                NetRequest::Host { name, internet, most } => self.connect(None, |g, wire, id| Session::host(wire, id, &g.world, &name, internet, most)),
                NetRequest::Join { code, name } => self.connect(Some(&code.clone()), |_, wire, id| Session::join(wire, id, &code, &name)),
                NetRequest::Leave => self.leave(),
                NetRequest::Search { on } => {
                    self.identity();
                    self.net.search = None;
                    if on {
                        match mote_net::lan::Search::new() {
                            Ok(l) => self.net.search = Some(l),
                            Err(e) => self.trouble(e),
                        }
                    }
                }
                NetRequest::Kick { seat } => {
                    if let Some(mut s) = self.net.session.take() {
                        s.kick(seat, &mut self.world);
                        self.net.session = Some(s);
                    }
                }
                // Given just before the connection ended.
                NetRequest::Order(o) => self.net.carry.push(InputEvent::Order(o)),
            }
        }
    }
    fn connect(&mut self, code: Option<&str>, open: impl FnOnce(&Game, Box<dyn Wire>, Identity) -> Result<Session, String>) {
        self.leave();
        let id = self.identity();
        let Some(make) = self.net.make.clone() else { return self.trouble("This version of the game cannot connect to others.".into()) };
        match make(code).and_then(|w| open(self, w, id)) {
            Ok(s) => {
                self.net.carry.push(InputEvent::Link(Box::new(s.link().clone())));
                self.net.session = Some(s);
            }
            Err(e) => self.trouble(e),
        }
    }
    /// End playing together; the game goes on alone.
    pub fn leave(&mut self) {
        if let Some(mut s) = self.net.session.take() {
            s.leave("");
            self.net.carry = s.farewell();
        }
    }
    fn trouble(&mut self, text: String) {
        let link = mote_core::net::Link { state: "alone".into(), text, ..self.world.input.link.clone() };
        self.net.carry.push(InputEvent::Link(Box::new(link)));
    }
    /// A saved game was loaded: the others get it too.
    pub(crate) fn net_reloaded(&mut self) {
        if let Some(mut s) = self.net.session.take() {
            s.reloaded(&self.world);
            if s.over() {
                self.net.carry = s.farewell();
            } else {
                self.net.session = Some(s);
            }
        }
    }
}
