//! Messages between players over Steam's own network, which finds a way through routers and keeps
//! addresses hidden. A lobby is the meeting point: its id is the code that others join with, and
//! only its members are let in. Who somebody is, Steam has proved.
//!
//! A [`mote_net::Wire`] with two lanes for each player. A long
//! message on [`Lane::Bulk`] travels in pieces that wait whenever there is something on [`Lane::Now`].

use crate::client::{c, from_buffer, Client};
use crate::raw::{i32_at, identity, u32_at, u64_at, user_of, Bytes, WIDE};
use mote_net::{HostOptions, Lane, Peer, Wire, WireEvent};
use mote_net::wire::{MOST_BULK, MOST_LOOSE, MOST_NOW};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::c_char;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Pieces of a long message, and how much may lie in Steam's hands at once.
const PIECE: usize = 64 << 10;
const AHEAD: usize = 128 << 10;
/// What may wait at Steam before a connection counts as lost: a few of the largest messages.
const SEND_BUFFER: i32 = 4 << 20;
/// Steam may tell of a connection before it tells that its player entered the lobby.
const PATIENCE: Duration = Duration::from_secs(10);
/// How many can be in a lobby that is opened for hosting.
const PLAYERS: i32 = 8;

struct Link {
    user: u64,
    /// Since when it waits to be let in.
    waiting: Option<Instant>,
    joined: bool,
    /// Ends once everything has gone out.
    closing: bool,
    pieces: VecDeque<Vec<u8>>,
    /// Length of the long message that is arriving, and what is here of it.
    long: Option<(usize, Vec<u8>)>,
}

#[derive(Default)]
pub(crate) struct Net {
    host: bool,
    join: Option<u64>,
    listening: u32,
    ready: bool,
    links: BTreeMap<u32, Link>,
    events: Vec<WireEvent>,
}

/// Code of a lobby, for others to join with.
pub(crate) fn code(lobby: u64) -> String {
    format!("steam:{lobby}")
}

/// Joins games through Steam alone. A player is named by the 64 bit Steam id.
pub struct SteamWire(pub Rc<RefCell<Client>>);

impl Wire for SteamWire {
    fn key(&self) -> String {
        code(self.0.borrow().user_id())
    }
    /// Friends can come in. A lobby that the player owns already is used, or else one is opened.
    fn host(&mut self, _: &HostOptions) -> Result<(), String> {
        self.0.borrow_mut().net_host();
        Ok(())
    }
    fn join(&mut self, code: &str) -> Result<(), String> {
        let id = code.strip_prefix("steam:").and_then(|c| c.parse().ok()).ok_or_else(|| format!("`{code}` is no code of Steam"))?;
        self.0.borrow_mut().net_join(id);
        Ok(())
    }
    fn send(&mut self, peer: Peer, lane: Lane, data: Vec<u8>) {
        self.0.borrow_mut().net_send(peer, lane, data);
    }
    fn poll(&mut self) -> Vec<WireEvent> {
        self.0.borrow_mut().net_poll()
    }
    fn close(&mut self, peer: Peer) {
        self.0.borrow_mut().net_close(peer);
    }
    fn ping(&self, peer: Peer) -> Option<u32> {
        self.0.borrow().net_ping(peer)
    }
}
/// Ends all connections and leaves the lobby.
impl Drop for SteamWire {
    fn drop(&mut self) {
        if let Ok(mut c) = self.0.try_borrow_mut() {
            c.net_end();
            c.leave();
        }
    }
}

/// Hosts over Steam and another way at once: friends come through the lobby, everybody else with the code.
pub struct WithSteam {
    other: Box<dyn Wire>,
    steam: SteamWire,
    /// Who came through Steam.
    friends: BTreeSet<Peer>,
    /// The game is open to more than the local network.
    open: bool,
}
impl WithSteam {
    pub fn new(other: Box<dyn Wire>, client: Rc<RefCell<Client>>) -> WithSteam {
        WithSteam { other, steam: SteamWire(client), friends: BTreeSet::new(), open: false }
    }
    fn of(&mut self, peer: Peer) -> &mut dyn Wire {
        if self.friends.contains(&peer) { &mut self.steam } else { &mut *self.other }
    }
}
impl Wire for WithSteam {
    fn key(&self) -> String {
        self.other.key()
    }
    fn host(&mut self, options: &HostOptions) -> Result<(), String> {
        self.other.host(options)?;
        self.open = options.internet;
        if self.open { self.steam.host(options) } else { Ok(()) }
    }
    fn join(&mut self, code: &str) -> Result<(), String> {
        self.other.join(code)
    }
    fn send(&mut self, peer: Peer, lane: Lane, data: Vec<u8>) {
        self.of(peer).send(peer, lane, data);
    }
    fn poll(&mut self) -> Vec<WireEvent> {
        let mut all = self.other.poll();
        if self.open {
            for e in self.steam.poll() {
                match &e {
                    WireEvent::Joined { peer, .. } => _ = self.friends.insert(*peer),
                    WireEvent::Left { peer, .. } => _ = self.friends.remove(peer),
                    WireEvent::Message { .. } => {}
                    // The code of the other way is the one to read out, and without Steam that way still works.
                    WireEvent::Open { .. } | WireEvent::Failed { .. } => continue,
                }
                all.push(e);
            }
        }
        all
    }
    fn close(&mut self, peer: Peer) {
        self.of(peer).close(peer);
    }
    fn near(&self) -> Option<String> {
        self.other.near()
    }
    fn ping(&self, peer: Peer) -> Option<u32> {
        if self.friends.contains(&peer) { self.steam.ping(peer) } else { self.other.ping(peer) }
    }
}

impl Client {
    fn net_ready(&mut self) {
        if !std::mem::replace(&mut self.net.ready, true) {
            // SAFETY: as in `client.rs`: objects live until `shutdown`. 9 is SendBufferSize.
            unsafe {
                (self.raw.init_relay)(self.on.net_utils);
                (self.raw.set_net_option)(self.on.net_utils, 9, SEND_BUFFER);
            }
        }
    }

    fn net_host(&mut self) {
        self.net_ready();
        self.net_end();
        self.net.host = true;
        match self.lobby {
            Some(l) if self.owner(l) == self.user_id() => self.net_entered(),
            _ => self.open_lobby(1, PLAYERS),
        }
    }

    fn net_join(&mut self, lobby: u64) {
        self.net_ready();
        self.net_end();
        self.net.join = Some(lobby);
        self.join_lobby(lobby);
    }

    /// The player is in a lobby now.
    pub(crate) fn net_entered(&mut self) {
        let Some(lobby) = self.lobby else { return };
        if self.net.host && self.net.listening == 0 {
            // SAFETY: as above.
            self.net.listening = unsafe { (self.raw.listen)(self.on.sockets, 0, 0, std::ptr::null()) };
            if self.net.listening == 0 {
                return self.net_failed("Steam's network is not available");
            }
            self.net.events.push(WireEvent::Open { code: code(lobby) });
        } else if self.net.join == Some(lobby) {
            self.net.join = None;
            let host = self.owner(lobby);
            if host == 0 || host == self.user_id() {
                return self.net.events.push(WireEvent::Failed { why: "the host has left the lobby".into() });
            }
            // SAFETY: as above; the identity is copied.
            let conn = unsafe { (self.raw.connect)(self.on.sockets, &identity(host), 0, 0, std::ptr::null()) };
            if conn == 0 {
                return self.net.events.push(WireEvent::Failed { why: "Steam's network is not available".into() });
            }
            self.net_link(conn, host, None);
            self.net_lanes(conn);
        }
    }

    pub(crate) fn net_failed(&mut self, why: &str) {
        if self.net.host || self.net.join.is_some() {
            (self.net.host, self.net.join) = (false, None);
            self.net.events.push(WireEvent::Failed { why: why.into() });
        }
    }

    fn net_link(&mut self, conn: u32, user: u64, waiting: Option<Instant>) {
        self.net.links.insert(conn, Link { user, waiting, joined: false, closing: false, pieces: VecDeque::new(), long: None });
    }

    /// Lane 0 goes first: lower numbers do, also in Valve's open source of this, although one page of the
    /// documentation says otherwise.
    fn net_lanes(&mut self, conn: u32) {
        // SAFETY: three numbers for three lanes.
        unsafe { (self.raw.lanes)(self.on.sockets, conn, 3, [0, 1, 0].as_ptr(), [1, 1, 1].as_ptr()) };
    }

    fn net_accept(&mut self, conn: u32) {
        // SAFETY: as above.
        let ok = unsafe { (self.raw.accept)(self.on.sockets, conn) } == 1;
        if let Some(l) = self.net.links.get_mut(&conn).filter(|_| ok) {
            l.waiting = None;
            self.net_lanes(conn);
        } else {
            self.net_drop(conn, "the connection could not be accepted", false);
        }
    }

    /// Let in who has arrived in the lobby.
    pub(crate) fn net_members(&mut self, members: &[u64]) {
        let come: Vec<u32> = self.net.links.iter().filter(|(_, l)| l.waiting.is_some() && members.contains(&l.user)).map(|(c, _)| *c).collect();
        come.into_iter().for_each(|c| self.net_accept(c));
    }

    /// SteamNetConnectionStatusChangedCallback_t: the connection, then SteamNetConnectionInfo_t.
    pub(crate) fn net_changed(&mut self, data: &[u8]) {
        let conn = u32_at(data, 0);
        let Some(info) = data.get(WIDE..WIDE + 696) else { return };
        let (user, socket, state) = (user_of(info), u32_at(info, 144), i32_at(info, 176));
        match state {
            // Connecting
            1 if socket != 0 && socket == self.net.listening && !self.net.links.contains_key(&conn) => {
                self.net_link(conn, user, Some(Instant::now()));
                if user != 0 && self.lobby.is_some_and(|l| self.members(l).contains(&user)) {
                    self.net_accept(conn);
                }
            }
            // Connected
            3 => {
                // Somebody whose old connection has not timed out yet comes again.
                let old: Vec<u32> = self.net.links.iter().filter(|(c, l)| **c != conn && l.user == user && l.joined).map(|(c, _)| *c).collect();
                old.into_iter().for_each(|c| self.net_drop(c, "connected again", false));
                if let Some(l) = self.net.links.get_mut(&conn).filter(|l| !l.joined) {
                    l.joined = true;
                    let peer = l.user;
                    self.net.events.push(WireEvent::Joined { peer, key: code(peer) });
                }
            }
            // Closed by the other side; a problem on the way
            4 | 5 => {
                self.net_receive(conn);
                let why: Vec<c_char> = info[184..312].iter().map(|b| *b as c_char).collect();
                let why = from_buffer(&why);
                self.net_drop(conn, if state == 4 && why.is_empty() { "the other side left" } else if why.is_empty() { "the connection was lost" } else { &why }, false);
            }
            _ => {}
        }
    }

    /// End a connection. Tells the game only about those it can know of: all that joined, and the way to a host.
    fn net_drop(&mut self, conn: u32, why: &str, linger: bool) {
        // SAFETY: as above. 1000 is the first reason that is free for games.
        unsafe { (self.raw.close)(self.on.sockets, conn, 1000, c("").as_ptr(), linger) };
        if let Some(l) = self.net.links.remove(&conn).filter(|l| l.joined || self.net.listening == 0) {
            self.net.events.push(WireEvent::Left { peer: l.user, why: why.into() });
        }
    }

    fn net_of(&self, peer: u64) -> Option<u32> {
        self.net.links.iter().find(|(_, l)| l.user == peer && l.joined && !l.closing).map(|(c, _)| *c)
    }

    fn net_send(&mut self, peer: u64, lane: Lane, data: Vec<u8>) {
        let Some(conn) = self.net_of(peer) else { return };
        match lane {
            Lane::Now if data.len() <= MOST_NOW => {
                if !self.net_out(conn, 0, &data) {
                    self.net_drop(conn, "the connection is too slow", false);
                }
            }
            Lane::Bulk if data.len() <= MOST_BULK => {
                let whole = [&(data.len() as u64).to_le_bytes()[..], &data].concat();
                self.net.links.get_mut(&conn).unwrap().pieces.extend(whole.chunks(PIECE).map(<[u8]>::to_vec));
                self.net_pump(conn);
            }
            // Losing one is no trouble.
            Lane::Loose if data.len() <= MOST_LOOSE => _ = self.net_out(conn, 2, &data),
            _ => self.problem(format!("a message of {} bytes is too long for {lane:?}", data.len())),
        }
    }

    /// Hand one message to Steam. False when it is not taken.
    fn net_out(&mut self, conn: u32, lane: u16, data: &[u8]) -> bool {
        // SAFETY: Steam makes a SteamNetworkingMessage_t with room for the data. Its fields stand at the same
        // places on all systems with 64 bits: data 0, connection 12, flags 196, lane 208.
        // `send` takes it over.
        unsafe {
            let m = (self.raw.new_message)(self.on.net_utils, data.len() as i32);
            if m.is_null() {
                return false;
            }
            let to = (m as *const *mut u8).read();
            if !data.is_empty() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            }
            (m.add(12) as *mut u32).write(conn);
            // Reliable is 8. 1 does not wait for more to send along, and 4 drops what cannot go out at once.
            (m.add(196) as *mut i32).write([9, 8, 5][lane as usize]);
            (m.add(208) as *mut u16).write(lane);
            let mut result = 0i64;
            (self.raw.send)(self.on.sockets, 1, &m, &mut result);
            result >= 0
        }
    }

    fn net_status(&self, conn: u32) -> Option<Bytes<120>> {
        let mut s = Bytes::ZERO;
        // SAFETY: SteamNetConnectionRealTimeStatus_t has 120 bytes; no lanes are asked for.
        (unsafe { (self.raw.status)(self.on.sockets, conn, &mut s, 0, std::ptr::null_mut()) } == 1).then_some(s)
    }

    /// Pass on pieces while little is waiting, so that `Now` never stands behind much.
    fn net_pump(&mut self, conn: u32) {
        let Some(mut waiting) = self.net_status(conn).map(|s| u32_at(&s.0, 40) as usize) else { return };
        while waiting < AHEAD {
            let Some(piece) = self.net.links.get_mut(&conn).and_then(|l| l.pieces.pop_front()) else { break };
            waiting += piece.len();
            if !self.net_out(conn, 1, &piece) {
                self.net.links.get_mut(&conn).unwrap().pieces.push_front(piece);
                break;
            }
        }
        if self.net.links.get(&conn).is_some_and(|l| l.closing && l.pieces.is_empty()) {
            self.net_drop(conn, "closed", true);
        }
    }

    fn net_receive(&mut self, conn: u32) {
        loop {
            let mut found = [std::ptr::null_mut::<u8>(); 32];
            // SAFETY: Steam fills in up to 32 messages, which are ours until released.
            let n = unsafe { (self.raw.receive)(self.on.sockets, conn, found.as_mut_ptr(), found.len() as i32) };
            for m in found.iter().take(n.max(0) as usize) {
                // SAFETY: fields as in `net_out`, size 8.
                let (lane, data) = unsafe {
                    let (at, len) = ((*m as *const *const u8).read(), (m.add(8) as *const i32).read());
                    let data = if at.is_null() || len <= 0 { vec![] } else { std::slice::from_raw_parts(at, len as usize).to_vec() };
                    let lane = (m.add(208) as *const u16).read();
                    (self.raw.release_message)(*m);
                    (lane, data)
                };
                if !self.net_arrived(conn, lane, data) {
                    return self.net_drop(conn, "the other side sent something wrong", false);
                }
            }
            if n < found.len() as i32 {
                return;
            }
        }
    }

    /// False when it is not what this engine sends.
    fn net_arrived(&mut self, conn: u32, lane: u16, data: Vec<u8>) -> bool {
        let Some(l) = self.net.links.get_mut(&conn) else { return true };
        let peer = l.user;
        if lane == 0 {
            let ok = data.len() <= MOST_NOW;
            self.net.events.push(WireEvent::Message { peer, lane: Lane::Now, data });
            return ok;
        }
        if lane == 2 {
            if data.len() <= MOST_LOOSE {
                self.net.events.push(WireEvent::Message { peer, lane: Lane::Loose, data });
            }
            return true;
        }
        let (len, mut have) = match l.long.take() {
            Some((len, mut have)) => {
                have.extend(data);
                (len, have)
            }
            None if data.len() >= 8 => (u64_at_le(&data), data[8..].to_vec()),
            None => return false,
        };
        if len > MOST_BULK || have.len() > len {
            return false;
        }
        if have.len() < len {
            l.long = Some((len, have));
        } else {
            have.shrink_to_fit();
            self.net.events.push(WireEvent::Message { peer, lane: Lane::Bulk, data: have });
        }
        true
    }

    fn net_poll(&mut self) -> Vec<WireEvent> {
        for conn in self.net.links.keys().copied().collect::<Vec<_>>() {
            if self.net.links[&conn].waiting.is_some_and(|t| t.elapsed() > PATIENCE) {
                self.net_drop(conn, "not in the lobby", false);
                continue;
            }
            if self.net.links[&conn].joined {
                self.net_receive(conn);
                if self.net.links.contains_key(&conn) {
                    self.net_pump(conn);
                }
            }
        }
        std::mem::take(&mut self.net.events)
    }

    fn net_close(&mut self, peer: u64) {
        if let Some(conn) = self.net_of(peer) {
            self.net.links.get_mut(&conn).unwrap().closing = true;
            self.net_pump(conn);
        }
    }

    fn net_ping(&self, peer: u64) -> Option<u32> {
        u32::try_from(i32_at(&self.net_status(self.net_of(peer)?)?.0, 4)).ok()
    }

    pub(crate) fn net_end(&mut self) {
        for conn in std::mem::take(&mut self.net.links).into_keys() {
            // SAFETY: as in `net_drop`. What was handed over still goes out.
            unsafe { (self.raw.close)(self.on.sockets, conn, 1000, c("").as_ptr(), true) };
        }
        if self.net.listening != 0 {
            // SAFETY: as above.
            unsafe { (self.raw.stop_listening)(self.on.sockets, self.net.listening) };
        }
        (self.net.host, self.net.join, self.net.listening) = (false, None, 0);
        self.net.events.clear();
    }
}

/// The length at the start of a long message is little-endian on every system.
fn u64_at_le(b: &[u8]) -> usize {
    usize::try_from(u64::from_le(u64_at(b, 0))).unwrap_or(usize::MAX)
}
