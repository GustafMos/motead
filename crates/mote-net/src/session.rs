//! One game that several computers play. The host decides in which beat each order runs and tells everybody;
//! nobody waits for a slow guest unless it falls far behind. A guest whose game parts from the host's, joins
//! late or lost the connection gets the whole state again.

use crate::message::{squeeze, unsqueeze, Message, Order, PROTOCOL};
use crate::wire::{HostOptions, Lane, Peer, Wire, WireEvent, MOST_LOOSE, MOST_NOW};
use mote_core::input::InputEvent;
use mote_core::net::{Link, NetRequest, Player};
use mote_core::world::Level;
use mote_core::{NodeId, World};
use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc;

/// Orders that one player may give in a second; more only come from a broken or changed game.
const MOST_ORDERS: f64 = 200.0;

/// Packets of voices that one player may send in a second, and how many at once after a hold-up.
const MOST_VOICE: (f64, f64) = (60.0, 120.0);
/// First byte of the packets that say something, and of those that only say that somebody listens. The second is the
/// seat of whoever sent it. The rest is up to `mote-audio`.
const SPEECH: u8 = 1;
const PRESENT: u8 = 2;

/// Which game this is: only equal ones can be played together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    pub game: String,
    pub version: String,
}

/// What is measured, for tools and tests.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    /// Ticks in which this computer had to wait for the host, or slowed down for a guest.
    pub waited: u64,
    /// Times a game was found to differ from the host's.
    pub parted: u64,
    /// States of the whole game that were sent or taken over, and the size of the last one.
    pub states: u64,
    pub state_bytes: usize,
    pub sent_bytes: u64,
    pub got_bytes: u64,
    /// What differed the last time.
    pub differed: Vec<String>,
}

struct Guest {
    peer: Peer,
    key: String,
    name: String,
    seat: u8,
    /// Gets turns. Before that it has no state to use them on.
    fed: bool,
    /// Has played at least one beat since it came.
    playing: bool,
    wants_state: bool,
    done: u64,
    /// Rises with each order and falls with time.
    eager: f64,
    /// Packets of their voice, less those that time allows, and when the last one came.
    chatty: (f64, f64),
    /// Until when they count as listening to the voices of others.
    listens: f64,
    last_check: u64,
    /// Whole states sent over this connection. Checks from before the last one arrived say nothing new.
    given: u32,
}

struct Hosting {
    options: HostOptions,
    most: u8,
    guests: Vec<Guest>,
    /// Connected, but have not said who they are.
    strangers: Vec<(Peer, String, f64)>,
    /// Keys that were sent away.
    banned: Vec<String>,
    /// To run in the next beat.
    pending: Vec<Order>,
    /// Run since the last turn went out.
    orders: Vec<(u64, Order)>,
    sent_to: u64,
    /// Fingerprints of recent checks.
    checks: VecDeque<(u64, BTreeMap<String, u64>)>,
    squeezing: Vec<(Vec<Peer>, u64, mpsc::Receiver<Vec<u8>>)>,
    /// How much of its speed the game gives up for a computer that cannot keep up, 0..1, and what is owed of it.
    drag: f64,
    owed: f64,
}

#[derive(Default)]
struct Turns {
    known: u64,
    orders: VecDeque<(u64, Order)>,
}

struct Joined {
    code: String,
    host: Option<Peer>,
    name: String,
    /// By epoch, because the turns after a loaded game may arrive before the state itself.
    turns: BTreeMap<u32, Turns>,
    /// The first state has been loaded.
    ready: bool,
    /// Whole states that came over this connection.
    got: u32,
    /// Smallest number of beats in hand lately, and since when it is measured.
    least: u64,
    since: f64,
    last_checks: VecDeque<(u64, BTreeMap<String, u64>)>,
    /// When to try to connect again, and how often it was tried.
    again: Option<(f64, u32)>,
    heard: f64,
}

enum Role {
    Host(Hosting),
    Guest(Joined),
}

pub struct Session {
    wire: Box<dyn Wire>,
    id: Identity,
    role: Role,
    link: Link,
    told: Link,
    told_at: f64,
    /// Shows the game to those who search the local network.
    beacon: Option<crate::lan::Beacon>,
    beacon_tried: bool,
    epoch: u32,
    now: f64,
    pub stats: Stats,
    /// Seconds between comparisons.
    pub check_every: f64,
    /// Voices of others that came, for whoever plays them. Empty it after each [`Session::poll`].
    pub voices: Vec<Vec<u8>>,
    over: bool,
}

impl Session {
    /// Open the running game to others.
    pub fn host(mut wire: Box<dyn Wire>, id: Identity, w: &World, name: &str, internet: bool, most: u8) -> Result<Session, String> {
        let options = HostOptions { name: name.into(), internet };
        wire.host(&options)?;
        let mut s = Session {
            link: Link { state: "opening".into(), ..Default::default() },
            told: Link::default(),
            told_at: 0.0,
            beacon: None,
            beacon_tried: false,
            role: Role::Host(Hosting { options, most, guests: vec![], strangers: vec![], banned: vec![], pending: vec![], orders: vec![], sent_to: w.beat(), checks: VecDeque::new(), squeezing: vec![], drag: 0.0, owed: 0.0 }),
            wire,
            id,
            epoch: 1,
            now: 0.0,
            stats: Stats::default(),
            check_every: 4.0,
            voices: vec![],
            over: false,
        };
        s.take_seats(&w.input.link);
        Ok(s)
    }

    pub fn join(mut wire: Box<dyn Wire>, id: Identity, code: &str, name: &str) -> Result<Session, String> {
        let asked;
        let code = match crate::lan::read_short(code) {
            Some(at) => {
                asked = crate::lan::ask(at, &id)?;
                &asked
            }
            None => code,
        };
        wire.join(code)?;
        Ok(Session {
            link: Link { state: "joining".into(), code: code.into(), ..Default::default() },
            told: Link::default(),
            told_at: 0.0,
            beacon: None,
            beacon_tried: false,
            role: Role::Guest(Joined { code: code.into(), host: None, name: name.into(), turns: BTreeMap::new(), ready: false, got: 0, least: u64::MAX, since: 0.0, last_checks: VecDeque::new(), again: None, heard: 0.0 }),
            wire,
            id,
            epoch: 0,
            now: 0.0,
            stats: Stats::default(),
            check_every: 4.0,
            voices: vec![],
            over: false,
        })
    }

    /// Games that a search found, to be shown with the rest.
    pub fn set_found(&mut self, l: Vec<mote_core::net::Found>) {
        self.link.found = l;
    }
    pub fn hosting(&self) -> bool {
        matches!(self.role, Role::Host(_))
    }
    pub fn link(&self) -> &Link {
        &self.link
    }
    /// Nothing more will happen; the game goes on alone.
    pub fn over(&self) -> bool {
        self.over
    }

    /// Seats as the game remembers them, with this computer on its own.
    fn take_seats(&mut self, old: &Link) {
        let Role::Host(h) = &self.role else { return };
        let me = self.wire.key();
        let mut players = old.players.clone();
        players.iter_mut().for_each(|p| (p.here, p.ping, p.behind) = (false, 0, 0));
        let seat = players.iter().find(|p| p.key == me).map_or(old.seat, |p| p.seat);
        players.retain(|p| p.seat != seat);
        players.push(Player { seat, name: h.options.name.clone(), here: true, key: me, ping: 0, behind: 0 });
        players.sort_by_key(|p| p.seat);
        (self.link.seat, self.link.players) = (seat, players);
    }

    // ------------------------------------------------------------ in

    /// Take in what arrived. Call before each tick; `now` in milliseconds. Returns the state of the whole game
    /// when it has to be replaced by the host's.
    pub fn poll(&mut self, w: &mut World, now: f64) -> Option<Vec<u8>> {
        self.now = now;
        let mut state = None;
        for e in self.wire.poll() {
            match e {
                WireEvent::Open { code } => {
                    if self.hosting() {
                        (self.link.state, self.link.code, self.link.text) = ("hosting".into(), code, String::new());
                    }
                }
                WireEvent::Failed { why } => {
                    if self.hosting() && self.link.state == "hosting" {
                        // Those who are connected play on.
                        self.link.text = why;
                    } else {
                        self.lost(why, false);
                    }
                }
                WireEvent::Joined { peer, key } => self.met(peer, key),
                WireEvent::Left { peer, why } => self.gone(peer, why, w),
                WireEvent::Message { peer, lane: Lane::Loose, data } => self.hear_voice(peer, data),
                WireEvent::Message { peer, data, .. } => {
                    self.stats.got_bytes += data.len() as u64;
                    match Message::read(&data) {
                        Some(m) => {
                            if let Some(d) = self.hear(peer, m, w) {
                                state = Some(d);
                            }
                        }
                        None => {
                            self.wire.close(peer);
                            self.gone(peer, "it sent something that makes no sense".into(), w);
                        }
                    }
                }
            }
        }
        self.keep_up(w);
        state
    }

    /// A packet of somebody's voice. The host passes it on, with the seat that it really came from, to those who listen.
    fn hear_voice(&mut self, peer: Peer, mut data: Vec<u8>) {
        if data.len() < 2 || data.len() > MOST_LOOSE || !matches!(data[0], SPEECH | PRESENT) {
            return;
        }
        let now = self.now;
        match &mut self.role {
            Role::Guest(g) => {
                if g.host != Some(peer) || data[1] == self.link.seat {
                    return;
                }
            }
            Role::Host(h) => {
                let Some(g) = h.guests.iter_mut().find(|g| g.peer == peer && g.playing) else { return };
                g.chatty = ((g.chatty.0 - (now - g.chatty.1) / 1000.0 * MOST_VOICE.0).max(0.0), now);
                if g.chatty.0 >= MOST_VOICE.1 {
                    return;
                }
                g.chatty.0 += 1.0;
                if data[0] == PRESENT {
                    g.listens = now + 3500.0;
                }
                data[1] = g.seat;
                self.pass_on(&data, Some(peer));
            }
        }
        self.voices.push(data);
    }
    fn pass_on(&mut self, data: &[u8], but: Option<Peer>) {
        let Role::Host(h) = &self.role else { return };
        for g in h.guests.iter().filter(|g| g.playing && g.listens > self.now && Some(g.peer) != but) {
            self.stats.sent_bytes += data.len() as u64;
            self.wire.send(g.peer, Lane::Loose, data.to_vec());
        }
    }
    /// Send a packet of this player's voice.
    pub fn say(&mut self, mut data: Vec<u8>) {
        if data.len() < 2 || data.len() > MOST_LOOSE {
            return;
        }
        data[1] = self.link.seat;
        match &self.role {
            Role::Host(_) => self.pass_on(&data, None),
            Role::Guest(Joined { host: Some(p), ready: true, .. }) => {
                self.stats.sent_bytes += data.len() as u64;
                self.wire.send(*p, Lane::Loose, data);
            }
            Role::Guest(_) => {}
        }
    }

    fn send(&mut self, peer: Peer, lane: Lane, m: &Message) {
        let b = m.write();
        self.stats.sent_bytes += b.len() as u64;
        self.wire.send(peer, lane, b);
    }

    fn met(&mut self, peer: Peer, key: String) {
        let id = self.id.clone();
        let now = self.now;
        match &mut self.role {
            Role::Host(h) if h.banned.contains(&key) => {
                self.send(peer, Lane::Now, &Message::Refused { why: "The host does not want you back.".into() });
                self.wire.close(peer);
            }
            Role::Host(h) => h.strangers.push((peer, key, now)),
            Role::Guest(g) => {
                (g.host, g.again, g.heard, g.got) = (Some(peer), None, now, 0);
                let hello = Message::Hello { protocol: PROTOCOL, game: id.game, version: id.version, name: g.name.clone() };
                self.link.state = "loading".into();
                self.send(peer, Lane::Now, &hello);
            }
        }
    }

    fn hear(&mut self, peer: Peer, m: Message, w: &mut World) -> Option<Vec<u8>> {
        if self.hosting() {
            self.hear_guest(peer, m, w);
            None
        } else {
            self.hear_host(peer, m, w)
        }
    }

    fn hear_guest(&mut self, peer: Peer, m: Message, w: &mut World) {
        let (now, epoch) = (self.now, self.epoch);
        let Role::Host(h) = &mut self.role else { return };
        if let Message::Hello { protocol, game, version, name } = m {
            let Some(i) = h.strangers.iter().position(|s| s.0 == peer) else { return };
            let (_, key, _) = h.strangers.remove(i);
            let clean: String = name.chars().filter(|c| !c.is_control()).take(32).collect();
            let known = self.link.players.iter().find(|p| p.key == key && !key.is_empty()).map(|p| p.seat);
            let free = (0..h.most).find(|s| self.link.players.iter().all(|p| p.seat != *s));
            let why = if protocol != PROTOCOL || game != self.id.game || version != self.id.version {
                Some(other_version(&self.id.version, &version))
            } else if h.guests.len() + 1 >= h.most as usize || known.or(free).is_none() {
                Some("The game is full.".into())
            } else {
                None
            };
            if let Some(why) = why {
                self.send(peer, Lane::Now, &Message::Refused { why });
                return self.wire.close(peer);
            }
            // The same computer again, before the old connection was known to be dead.
            if let Some(old) = h.guests.iter().find(|g| g.key == key).map(|g| g.peer) {
                self.wire.close(old);
                self.gone(old, String::new(), w);
            }
            let Role::Host(h) = &mut self.role else { return };
            let seat = known.or(free).unwrap_or(0);
            h.guests.push(Guest { peer, key: key.clone(), name: clean.clone(), seat, fed: false, playing: false, wants_state: true, done: 0, eager: 0.0, chatty: (0.0, 0.0), listens: 0.0, last_check: 0, given: 0 });
            self.link.players.retain(|p| p.seat != seat);
            self.link.players.push(Player { seat, name: clean, here: false, key, ping: 0, behind: 0 });
            self.link.players.sort_by_key(|p| p.seat);
            self.send(peer, Lane::Now, &Message::Welcome { seat });
            return self.tell_players();
        }
        let Some(g) = h.guests.iter_mut().find(|g| g.peer == peer) else { return };
        match m {
            Message::Orders(l) => {
                let seat = g.seat;
                if !g.playing {
                    return;
                }
                for mut o in l {
                    g.eager += 1.0;
                    // Names with an underscore and orders to nobody in particular are the engine's.
                    if g.eager > MOST_ORDERS || o.node.is_empty() || o.method.starts_with('_') {
                        continue;
                    }
                    o.seat = seat;
                    h.pending.push(o);
                }
            }
            Message::Done { epoch: e, beat } if e == epoch => {
                g.done = g.done.max(beat.min(w.beat()));
                if !g.playing && g.fed {
                    g.playing = true;
                    let (seat, name) = (g.seat, g.name.clone());
                    h.pending.push(Order { seat, node: String::new(), method: "_PlayerJoined".into(), args: mote_core::net::pack(&[(seat as i64).into(), name.as_str().into()]) });
                    if let Some(p) = self.link.players.iter_mut().find(|p| p.seat == seat) {
                        p.here = true;
                    }
                    self.tell_players();
                }
            }
            Message::Check { epoch: e, beat, sum, states } if e == epoch && beat > g.last_check && states == g.given && !g.wants_state => {
                g.last_check = beat;
                if let Some((_, parts)) = h.checks.iter().find(|c| c.0 == beat) {
                    if total(parts) != sum {
                        g.wants_state = true;
                        self.stats.parted += 1;
                        let m = Message::Differs { beat, parts: parts.iter().map(|(k, v)| (k.clone(), *v)).collect() };
                        w.log(Level::Warning, "net", NodeId::NONE, format!("the game of {} differs at beat {beat}; sending it the whole state", g.name));
                        self.send(peer, Lane::Bulk, &m);
                    }
                }
            }
            Message::Bye { .. } => {
                self.wire.close(peer);
                self.gone(peer, String::new(), w);
            }
            _ => {}
        }
        let _ = now;
    }

    fn hear_host(&mut self, peer: Peer, m: Message, w: &mut World) -> Option<Vec<u8>> {
        let (now, rate) = (self.now, w.settings.tick_rate as u64);
        let Role::Guest(g) = &mut self.role else { return None };
        if g.host != Some(peer) {
            return None;
        }
        g.heard = now;
        match m {
            Message::Refused { why } => self.lost(why, false),
            Message::Bye { why } => self.lost(if why.is_empty() { "The host has ended the game.".into() } else { why }, false),
            Message::Welcome { seat } => self.link.seat = seat,
            Message::Players(p) => {
                // What comes from outside is never trusted to be sensible.
                self.link.players = p.into_iter().filter(|p| p.seat < mote_core::net::SEATS).take(mote_core::net::SEATS as usize).collect();
            }
            Message::Turn { epoch, to, orders } if epoch >= self.epoch => {
                let t = g.turns.entry(epoch).or_default();
                t.known = t.known.max(to);
                t.orders.extend(orders);
                // What a repair may need again.
                while t.orders.front().is_some_and(|o| o.0 + rate * 60 < t.known) {
                    t.orders.pop_front();
                }
            }
            Message::State { epoch, beat, data } if epoch >= self.epoch => {
                g.got += 1;
                let data = unsqueeze(&data)?;
                self.epoch = epoch;
                g.turns = g.turns.split_off(&epoch);
                let t = g.turns.entry(epoch).or_default();
                t.known = t.known.max(beat);
                (g.ready, g.least, g.since) = (true, u64::MAX, now);
                g.last_checks.clear();
                self.stats.states += 1;
                self.stats.state_bytes = data.len();
                self.link.state = "playing".into();
                self.link.text.clear();
                return Some(data);
            }
            Message::Differs { beat, parts } => {
                self.stats.parted += 1;
                if let Some((_, mine)) = g.last_checks.iter().find(|c| c.0 == beat) {
                    let host: BTreeMap<_, _> = parts.into_iter().collect();
                    let mut l: Vec<String> = host.iter().filter(|(k, v)| mine.get(*k) != Some(v)).map(|(k, _)| k.clone()).collect();
                    l.extend(mine.keys().filter(|k| !host.contains_key(*k)).cloned());
                    w.log(Level::Warning, "net", NodeId::NONE, format!("this game differs from the host's at beat {beat} in: {}", l.join(", ")));
                    self.stats.differed = l;
                }
            }
            _ => {}
        }
        None
    }

    fn tell_players(&mut self) {
        let Role::Host(h) = &self.role else { return };
        let to: Vec<Peer> = h.guests.iter().map(|g| g.peer).collect();
        let m = Message::Players(self.link.players.clone());
        to.into_iter().for_each(|p| self.send(p, Lane::Now, &m));
    }

    fn gone(&mut self, peer: Peer, why: String, _w: &mut World) {
        match &mut self.role {
            Role::Host(h) => {
                h.strangers.retain(|s| s.0 != peer);
                let Some(i) = h.guests.iter().position(|g| g.peer == peer) else { return };
                let g = h.guests.remove(i);
                if g.playing {
                    h.pending.push(Order { seat: g.seat, node: String::new(), method: "_PlayerLeft".into(), args: mote_core::net::pack(&[(g.seat as i64).into()]) });
                }
                if let Some(p) = self.link.players.iter_mut().find(|p| p.seat == g.seat) {
                    p.here = false;
                }
                // Somebody who never got to play leaves no seat behind.
                if !g.playing && g.done == 0 {
                    self.link.players.retain(|p| p.seat != g.seat || !p.name.is_empty() && p.key != g.key);
                }
                self.tell_players();
            }
            Role::Guest(g) if g.host == Some(peer) || g.host.is_none() => {
                let again = g.ready;
                self.lost(if why.is_empty() { "The connection to the host is lost.".into() } else { why }, again);
            }
            Role::Guest(_) => {}
        }
    }

    /// The connection of a guest, or the opening of a game, came to an end.
    fn lost(&mut self, why: String, again: bool) {
        if self.over {
            // The reason that was given counts, not the end of the connection that follows.
            return;
        }
        self.link.text = why;
        if let Role::Guest(g) = &mut self.role {
            if let Some(p) = g.host.take() {
                self.wire.close(p);
            }
            if again {
                let tried = g.again.map_or(0, |a| a.1);
                g.again = Some((self.now + (1000.0 * 1.5f64.powi(tried.min(6) as i32)).min(10_000.0), tried + 1));
                self.link.state = "waiting".into();
                return;
            }
        }
        self.link.state = "alone".into();
        self.over = true;
    }

    /// Things that time brings.
    fn keep_up(&mut self, w: &mut World) {
        let now = self.now;
        if self.beacon.is_none() && !self.beacon_tried && self.hosting() && self.wire.near().is_some() {
            self.beacon_tried = true;
            // Another game on this computer may have the place; then that one is found, and only the code works here.
            self.beacon = crate::lan::Beacon::new().map_err(|e| w.log(Level::Info, "net", NodeId::NONE, e)).ok();
        }
        if let (Some(b), Role::Host(h), Some(code)) = (&mut self.beacon, &self.role, self.wire.near()) {
            b.say(&self.id, &h.options.name, &code, h.guests.len() as u8 + 1);
            b.poll();
            // Who searches gets the whole code; who types gets the short one. Over the internet the long one is needed.
            if let Some(short) = crate::lan::short_code().filter(|_| !h.options.internet && self.link.state == "hosting") {
                self.link.code = short;
            }
        }
        match &mut self.role {
            Role::Host(h) => {
                let late: Vec<Peer> = h.strangers.iter().filter(|s| now - s.2 > 10_000.0).map(|s| s.0).collect();
                h.strangers.retain(|s| now - s.2 <= 10_000.0);
                late.into_iter().for_each(|p| self.wire.close(p));
            }
            Role::Guest(g) => {
                if let Some((at, n)) = g.again {
                    if now >= at {
                        g.again = Some((now + 15_000.0, n));
                        let code = g.code.clone();
                        if let Err(e) = self.wire.join(&code) {
                            self.link.text = e;
                        }
                    }
                } else if g.ready && self.link.state != "loading" {
                    self.link.state = if now - g.heard > 3000.0 { "waiting" } else { "playing" }.into();
                }
            }
        }
    }

    // ------------------------------------------------------------ the tick

    /// What the next tick gets besides the player's own input.
    pub fn next(&mut self, w: &World) -> Vec<InputEvent> {
        let mut out = vec![];
        if self.link != self.told && (self.now - self.told_at > 500.0 || quiet(&self.link) != quiet(&self.told)) {
            (self.told, self.told_at) = (self.link.clone(), self.now);
            out.push(InputEvent::Link(Box::new(self.link.clone())));
        }
        let beat = w.beat() + 1;
        match &mut self.role {
            Role::Host(h) => {
                let rate = w.settings.tick_rate as u64;
                // A guest that cannot keep up slows the game for all, to the speed that it can hold, so that it stays a
                // second behind and not many. What passes, such as a moment of loading, is over before much is felt.
                let far = |g: &Guest| w.beat().saturating_sub(g.done) as f64 / rate as f64 - self.wire.ping(g.peer).unwrap_or(0).min(1000) as f64 / 1000.0 * 1.5;
                let behind = h.guests.iter().filter(|g| g.playing).map(far).fold(0.0, f64::max);
                let wanted = ((behind - 0.8) / 0.7).clamp(0.0, 0.9);
                h.drag += (wanted - h.drag) / (rate as f64 * if wanted > h.drag { 1.0 } else { 0.2 });
                h.owed += if behind > 8.0 { 1.0 } else if h.drag > 0.02 { h.drag } else { 0.0 };
                if h.owed >= 1.0 {
                    h.owed -= 1.0;
                    self.stats.waited += 1;
                    out.push(InputEvent::Waiting);
                    return out;
                }
                for o in std::mem::take(&mut h.pending) {
                    out.push(InputEvent::Order(order(&o)));
                    h.orders.push((beat, o));
                }
            }
            Role::Guest(g) => {
                let t = g.turns.get(&self.epoch).filter(|t| g.ready && t.known >= beat);
                match t {
                    Some(t) => {
                        g.least = g.least.min(t.known - beat);
                        out.extend(t.orders.iter().filter(|o| o.0 == beat).map(|o| InputEvent::Order(order(&o.1))));
                    }
                    None if g.ready => {
                        (g.least, g.since) = (u64::MAX, self.now);
                        self.stats.waited += 1;
                        out.push(InputEvent::Waiting);
                    }
                    // Until the state is here, the game that was running goes on, such as a title picture.
                    None => {}
                }
            }
        }
        out
    }

    /// Whether to make another tick right away, because this computer is behind the host.
    pub fn hurry(&mut self, w: &World) -> bool {
        let Role::Guest(g) = &mut self.role else { return false };
        let Some(t) = g.turns.get(&self.epoch).filter(|_| g.ready) else { return false };
        let ahead = t.known.saturating_sub(w.beat());
        if ahead > w.settings.tick_rate as u64 / 2 {
            return true;
        }
        // Beats that stayed in hand for long were never needed: give one back. Slowly, because a connection that was
        // late once is late again, and standing still is worse than a tenth of a second more until an order runs.
        if self.now - g.since > 8000.0 {
            let spare = g.least != u64::MAX && g.least > 2;
            (g.least, g.since) = (u64::MAX, if spare { self.now - 7000.0 } else { self.now });
            return spare && ahead > 0;
        }
        false
    }

    /// After each tick: send what it brought. `waited` tells that the shared game stood still in it.
    pub fn after(&mut self, w: &mut World, waited: bool) {
        let beat = w.beat();
        let mut mine = vec![];
        w.net_requests.retain(|r| match r {
            NetRequest::Order(o) => {
                mine.push(Order { seat: o.seat, node: o.node.clone(), method: o.method.clone(), args: o.packed.clone() });
                false
            }
            _ => true,
        });
        let every = ((self.check_every * w.settings.tick_rate as f64) as u64).max(1);
        let check = !waited && beat % every == 0;
        let (epoch, seat, rate) = (self.epoch, self.link.seat, w.settings.tick_rate as f64);
        let mut out: Vec<(Peer, Lane, Message)> = vec![];
        match &mut self.role {
            Role::Host(h) => {
                for mut o in mine {
                    o.seat = seat;
                    h.pending.push(o);
                }
                for g in &mut h.guests {
                    g.eager = (g.eager - MOST_ORDERS / rate).max(0.0);
                }
                if check && !h.guests.is_empty() {
                    h.checks.push_back((beat, w.shared_parts()));
                    if h.checks.len() > 16 {
                        h.checks.pop_front();
                    }
                }
                if !h.orders.is_empty() || beat >= h.sent_to + 2 || waited && beat > h.sent_to {
                    let m = Message::Turn { epoch, to: beat, orders: std::mem::take(&mut h.orders) };
                    out.extend(h.guests.iter().filter(|g| g.fed).map(|g| (g.peer, Lane::Now, m.clone())));
                    h.sent_to = beat;
                }
                if h.guests.iter().any(|g| g.wants_state) && h.squeezing.is_empty() {
                    // Turns go out up to this beat above, so the state fits exactly before the next one.
                    if h.sent_to < beat {
                        let m = Message::Turn { epoch, to: beat, orders: vec![] };
                        out.extend(h.guests.iter().filter(|g| g.fed).map(|g| (g.peer, Lane::Now, m.clone())));
                        h.sent_to = beat;
                    }
                    let data = w.save_snapshot();
                    self.stats.states += 1;
                    self.stats.state_bytes = data.len();
                    let mut to = vec![];
                    for g in h.guests.iter_mut().filter(|g| g.wants_state) {
                        (g.wants_state, g.fed, g.given) = (false, true, g.given + 1);
                        to.push(g.peer);
                    }
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || tx.send(squeeze(&data)));
                    h.squeezing.push((to, beat, rx));
                }
                h.squeezing.retain(|(to, beat, rx)| match rx.try_recv() {
                    Ok(data) => {
                        let m = Message::State { epoch, beat: *beat, data };
                        out.extend(to.iter().map(|p| (*p, Lane::Bulk, m.clone())));
                        false
                    }
                    Err(e) => e == mpsc::TryRecvError::Empty,
                });
                for g in &h.guests {
                    let (ping, behind) = (self.wire.ping(g.peer).unwrap_or(0), if g.playing { (beat.saturating_sub(g.done) as f64 / rate * 1000.0) as u32 } else { 0 });
                    if let Some(p) = self.link.players.iter_mut().find(|p| p.seat == g.seat) {
                        (p.ping, p.behind) = (ping, behind);
                    }
                }
            }
            Role::Guest(g) => {
                let Some(host) = g.host.filter(|_| g.ready) else { return };
                if !mine.is_empty() {
                    out.push((host, Lane::Now, Message::Orders(mine)));
                }
                if !waited && beat % 8 == 0 {
                    out.push((host, Lane::Now, Message::Done { epoch, beat }));
                }
                if check {
                    let parts = w.shared_parts();
                    out.push((host, Lane::Now, Message::Check { epoch, beat, sum: total(&parts), states: g.got }));
                    g.last_checks.push_back((beat, parts));
                    if g.last_checks.len() > 4 {
                        g.last_checks.pop_front();
                    }
                }
            }
        }
        for (p, l, m) in out {
            if let Message::Orders(o) = &m {
                if m.write().len() > MOST_NOW {
                    w.log(Level::Error, "net", NodeId::NONE, format!("{} orders in one tick are too much to send; they are dropped", o.len()));
                    continue;
                }
            }
            self.send(p, l, &m);
        }
    }

    /// Wait until states that are being packed are ready to go out. For tests, whose clock would run ahead of it.
    pub fn settle(&mut self) {
        let Role::Host(h) = &mut self.role else { return };
        for (_, _, rx) in &mut h.squeezing {
            if let Ok(data) = rx.recv() {
                let (tx, ready) = mpsc::channel();
                let _ = tx.send(data);
                *rx = ready;
            }
        }
    }

    /// The host has loaded another state, such as a saved game: everybody gets it.
    pub fn reloaded(&mut self, w: &World) {
        if !self.hosting() {
            return self.leave("");
        }
        self.epoch += 1;
        self.told = Link::default();
        self.take_seats(&w.input.link);
        let Role::Host(h) = &mut self.role else { return };
        h.pending.clear();
        h.orders.clear();
        h.checks.clear();
        h.squeezing.clear();
        h.sent_to = w.beat();
        let mut again = vec![];
        for g in &mut h.guests {
            // Everybody keeps the seat they had in that game; whoever is new there gets a free one.
            let players = &mut self.link.players;
            let seat = players.iter().find(|p| p.key == g.key).map(|p| p.seat).or_else(|| (0..mote_core::net::SEATS).find(|s| players.iter().all(|p| p.seat != *s))).unwrap_or(g.seat);
            players.retain(|p| p.seat != seat);
            players.push(Player { seat, name: g.name.clone(), here: false, key: g.key.clone(), ping: 0, behind: 0 });
            players.sort_by_key(|p| p.seat);
            (g.seat, g.playing, g.wants_state, g.fed, g.done, g.last_check) = (seat, false, true, false, 0, 0);
            again.push((g.peer, seat));
        }
        for (p, seat) in again {
            self.send(p, Lane::Now, &Message::Welcome { seat });
        }
        self.tell_players();
    }

    /// Send a player away for good.
    pub fn kick(&mut self, seat: u8, w: &mut World) {
        let Role::Host(h) = &mut self.role else { return };
        let Some(g) = h.guests.iter().find(|g| g.seat == seat) else { return };
        let peer = g.peer;
        h.banned.push(g.key.clone());
        self.send(peer, Lane::Now, &Message::Bye { why: "The host has sent you away.".into() });
        self.wire.close(peer);
        self.gone(peer, String::new(), w);
    }

    /// End it for this computer. What remains to be told to the game is in [`Session::farewell`].
    /// This computer's game was changed while it runs. Those who play along cannot follow.
    pub fn became(&mut self, id: Identity) {
        if self.id == id {
            return;
        }
        self.id = id;
        match &self.role {
            // Nobody is there yet; whoever comes is compared with what the game is now.
            Role::Host(h) if h.guests.is_empty() => {}
            Role::Host(_) => self.end("You changed the game, so it is another version now, and the shared game ended.", "The host changed the game while playing, so it is another version now. Both need the same one."),
            Role::Guest(_) => self.leave("You changed the game, so it is another version now, and you left the shared game."),
        }
    }
    pub fn leave(&mut self, why: &str) {
        self.end(why, "");
    }
    fn end(&mut self, why: &str, others: &str) {
        let to: Vec<Peer> = match &self.role {
            Role::Host(h) => h.guests.iter().map(|g| g.peer).chain(h.strangers.iter().map(|s| s.0)).collect(),
            Role::Guest(g) => g.host.into_iter().collect(),
        };
        for p in to {
            self.send(p, Lane::Now, &Message::Bye { why: others.into() });
            self.wire.close(p);
        }
        (self.link.state, self.link.text) = ("alone".into(), why.into());
        self.over = true;
    }

    /// Input for the first tick alone: the others have left, and the seats stay for when they come back.
    pub fn farewell(&mut self) -> Vec<InputEvent> {
        self.link.state = "alone".into();
        self.link.code.clear();
        let played = match &self.role {
            Role::Host(_) => true,
            Role::Guest(g) => g.ready,
        };
        let mut out = vec![];
        for p in &mut self.link.players {
            (p.ping, p.behind) = (0, 0);
            if std::mem::take(&mut p.here) && p.seat != self.link.seat && played {
                out.push(InputEvent::Order(mote_core::net::Order { seat: p.seat, method: "_PlayerLeft".into(), packed: mote_core::net::pack(&[(p.seat as i64).into()]), ..Default::default() }));
            }
        }
        if !played {
            self.link.players.clear();
            self.link.seat = 0;
        }
        out.insert(0, InputEvent::Link(Box::new(self.link.clone())));
        out
    }
}

/// The link without what changes all the time.
fn quiet(l: &Link) -> Link {
    let mut l = l.clone();
    l.players.iter_mut().for_each(|p| (p.ping, p.behind) = (0, 0));
    l
}

fn order(o: &Order) -> mote_core::net::Order {
    mote_core::net::Order { seat: o.seat, node: o.node.clone(), method: o.method.clone(), packed: o.args.clone(), args: vec![] }
}

/// One number for all parts.
fn total(parts: &BTreeMap<String, u64>) -> u64 {
    parts.iter().fold(0xcbf2_9ce4_8422_2325, |h, (k, v)| {
        let h = k.bytes().fold(h, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
        (h.rotate_left(23) ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    })
}

/// What a guest is told whose game is not the host's. A version begins with the number that players know.
fn other_version(host: &str, guest: &str) -> String {
    let number = |v: &str| v.split_whitespace().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(24).collect::<String>();
    match (number(host), number(guest)) {
        (h, g) if h == g => format!("Both have version {h} of the game, but one of them was changed while playing or editing. Both need the same one, without changes."),
        (h, g) => format!("The host has version {h} of the game, and this is version {g}. Both need the same one."),
    }
}

/// Who closes the window has left on purpose, and the others need not wait for them.
impl Drop for Session {
    fn drop(&mut self) {
        if !self.over {
            self.leave("");
        }
    }
}
