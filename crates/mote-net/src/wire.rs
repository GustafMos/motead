//! What carries messages between computers. The session above it needs nothing else, so a new way to reach a
//! friend is one more implementation of [`Wire`].

/// Another computer, numbered by the wire for as long as the connection lasts. Never used again for another.
pub type Peer = u64;

/// Ways to each peer that do not wait for each other. The first two deliver everything, whole and in order, or the
/// connection ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Orders and turns: small (mostly below 1 KB, at most [`MOST_NOW`]), many per second, sent without delay.
    Now,
    /// The state of a whole game: a few of up to [`MOST_BULK`]. It must not hold up `Now`.
    Bulk,
    /// Voices: at most [`MOST_LOOSE`]. Sent once, at once, and may come late, twice, out of order or never.
    Loose,
}

pub const MOST_NOW: usize = 256 << 10;
/// Fits into one packet on any network.
pub const MOST_LOOSE: usize = 1000;
pub const MOST_BULK: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum WireEvent {
    /// Others can reach this computer now, with this code. Only after [`Wire::host`].
    Open { code: String },
    /// Somebody is connected: a guest when hosting, the host after [`Wire::join`]. `key` is who they are, proved by
    /// the wire and the same at every connection, so that they get their seat back.
    Joined { peer: Peer, key: String },
    Message { peer: Peer, lane: Lane, data: Vec<u8> },
    /// The connection ended, also when it could not be made.
    Left { peer: Peer, why: String },
    /// Nothing can be reached this way: no permission, no network, a wrong code.
    Failed { why: String },
}

/// All calls return at once; work goes on elsewhere and shows up in [`Wire::poll`]. Called on the game thread
/// about once per tick.
pub trait Wire {
    /// Who this computer is, as others see it in [`WireEvent::Joined`].
    fn key(&self) -> String;
    /// Let others connect.
    fn host(&mut self, options: &HostOptions) -> Result<(), String>;
    /// Connect to the host that a code names; `Err` when the code is not one of this wire.
    fn join(&mut self, code: &str) -> Result<(), String>;
    fn send(&mut self, peer: Peer, lane: Lane, data: Vec<u8>);
    /// What happened since the last call, in order.
    fn poll(&mut self) -> Vec<WireEvent>;
    /// End the connection to one peer after what was sent has gone out.
    fn close(&mut self, peer: Peer);
    /// A code by which computers in the same network reach this one, to be shown to those who search there.
    fn near(&self) -> Option<String> {
        None
    }
    /// Milliseconds there and back, when known.
    fn ping(&self, peer: Peer) -> Option<u32>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostOptions {
    /// Name of the game's host, for lists of games.
    pub name: String,
    /// Also reachable from outside the local network.
    pub internet: bool,
}
