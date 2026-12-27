//! Finding games in the same network. Whoever searches asks everybody with a small packet; each open game
//! answers. Nothing is sent unless somebody searches. Where the network does not pass on what is sent to
//! everybody, the search also asks each address next to its own, and a short code names the host's address.

use crate::session::Identity;
use mote_core::net::Found;
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

const PORT: u16 = 47_147;
const ASK: &[u8] = b"mote game?1";
const ANSWER: &[u8] = b"mote game!1";
/// Without the letters and digits that look alike: l and o, 0 and 1.
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// The address by which this computer reaches others. Nothing is sent to find it out.
fn own_address() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(a) if !a.is_loopback() && !a.is_unspecified() => Some(a),
        _ => None,
    }
}

/// A code of seven letters for a game in the same network: the host's address.
pub fn short_code() -> Option<String> {
    own_address().map(write_short)
}

fn write_short(a: Ipv4Addr) -> String {
    let n = u64::from(u32::from(a)) << 3;
    let mut s: String = (0..7).map(|i| LETTERS[(n >> (30 - 5 * i) & 31) as usize] as char).collect();
    s.insert(4, '-');
    s
}

/// The address that a short code names, or None if this is not one. Spaces, dashes and capitals do not matter.
pub fn read_short(code: &str) -> Option<Ipv4Addr> {
    let mut n = 0u64;
    let mut count = 0;
    for c in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        n = n << 5 | LETTERS.iter().position(|l| *l as char == c.to_ascii_lowercase())? as u64;
        count += 1;
    }
    (count == 7 && n & 7 == 0).then(|| Ipv4Addr::from((n >> 3) as u32))
}

/// Ask the computer at this address for the whole code of its game. Waits a little for the answer.
pub fn ask(at: Ipv4Addr, id: &Identity) -> Result<String, String> {
    const NONE: &str = "No game answers to this code. Is it still open, and are both computers in the same network? If they are, try Over the internet on the host.";
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| format!("cannot search this network: {e}"))?;
    socket.set_read_timeout(Some(std::time::Duration::from_millis(400))).map_err(|e| e.to_string())?;
    let mut b = [0; 2048];
    for _ in 0..4 {
        socket.send_to(ASK, SocketAddr::from((at, PORT))).map_err(|e| format!("{NONE} ({e})"))?;
        if let Ok((n, _)) = socket.recv_from(&mut b) {
            if let Some((_, code)) = read(&b[..n], id) {
                return Ok(code);
            }
        }
    }
    Err(NONE.into())
}

/// Answers those who search, while a game is open.
pub struct Beacon {
    socket: UdpSocket,
    answer: Vec<u8>,
}

fn put(o: &mut Vec<u8>, s: &str) {
    let mut n = s.len().min(400);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    o.extend((n as u16).to_le_bytes());
    o.extend(&s.as_bytes()[..n]);
}
fn get<'a>(b: &mut &'a [u8]) -> Option<&'a str> {
    let n = u16::from_le_bytes([*b.first()?, *b.get(1)?]) as usize;
    let s = b.get(2..2 + n)?;
    *b = &b[2 + n..];
    std::str::from_utf8(s).ok()
}

impl Beacon {
    pub fn new() -> Result<Beacon, String> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).map_err(|e| format!("games in the same network cannot find this one: {e}"))?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Beacon { socket, answer: vec![] })
    }
    pub fn say(&mut self, id: &Identity, host: &str, code: &str, players: u8) {
        self.answer = ANSWER.to_vec();
        self.answer.push(players);
        for s in [&id.game, &id.version, host, code] {
            put(&mut self.answer, s);
        }
    }
    /// Answer whoever asked since the last call.
    pub fn poll(&mut self) {
        let mut b = [0; 64];
        for _ in 0..32 {
            let Ok((n, from)) = self.socket.recv_from(&mut b) else { return };
            if &b[..n] == ASK && !self.answer.is_empty() {
                let _ = self.socket.send_to(&self.answer, from);
            }
        }
    }
}

/// Asks every second or so and remembers who answered.
pub struct Search {
    socket: UdpSocket,
    asked: f64,
    times: u32,
    found: BTreeMap<String, (Found, f64)>,
    told: Vec<Found>,
}

impl Search {
    pub fn new() -> Result<Search, String> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| format!("cannot search this network: {e}"))?;
        socket.set_broadcast(true).and_then(|_| socket.set_nonblocking(true)).map_err(|e| e.to_string())?;
        Ok(Search { socket, asked: f64::MIN, times: 0, found: BTreeMap::new(), told: vec![] })
    }
    /// The list, when it changed. `now` in milliseconds.
    pub fn poll(&mut self, now: f64, id: &Identity) -> Option<Vec<Found>> {
        if now - self.asked > 1000.0 {
            self.asked = now;
            let mut to = vec![Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST];
            if let Some(own) = own_address().filter(|a| a.is_private()) {
                let [a, b, c, _] = own.octets();
                to.push(Ipv4Addr::new(a, b, c, 255));
                // Many routers do not pass on what is meant for everybody, so now and then each neighbour is asked.
                if self.times % 3 == 1 {
                    to.extend((1..255).map(|d| Ipv4Addr::new(a, b, c, d)).filter(|x| *x != own));
                }
            }
            self.times = self.times.wrapping_add(1);
            for to in to {
                let _ = self.socket.send_to(ASK, SocketAddr::from((to, PORT)));
            }
        }
        let mut b = [0; 2048];
        for _ in 0..64 {
            let Ok((n, _)) = self.socket.recv_from(&mut b) else { break };
            if let Some((f, code)) = read(&b[..n], id) {
                if self.found.len() < 64 || self.found.contains_key(&code) {
                    self.found.insert(code, (f, now));
                }
            }
        }
        self.found.retain(|_, (_, at)| now - *at < 4000.0);
        let list: Vec<Found> = self.found.values().map(|x| x.0.clone()).collect();
        (list != self.told).then(|| {
            self.told = list.clone();
            list
        })
    }
}

fn read(b: &[u8], id: &Identity) -> Option<(Found, String)> {
    let mut r = b.strip_prefix(ANSWER)?;
    let players = *r.first()?;
    r = &r[1..];
    let (game, version, host, code) = (get(&mut r)?, get(&mut r)?, get(&mut r)?, get(&mut r)?);
    // Other games made with the engine are none of the player's business here.
    (game == id.game).then(|| (Found { name: game.into(), host: host.chars().filter(|c| !c.is_control()).take(32).collect(), code: code.into(), players, fits: version == id.version }, code.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_code_names_the_address() {
        for a in ["192.168.1.7", "10.0.0.1", "255.255.255.255", "172.16.254.3"] {
            let a: Ipv4Addr = a.parse().unwrap();
            let c = write_short(a);
            assert_eq!(c.len(), 8, "{c}");
            assert_eq!(read_short(&format!(" {} ", c.to_uppercase())), Some(a));
            assert_eq!(read_short(&c.replace('-', "")), Some(a));
        }
        for bad in ["", "hello", "game-abcd", "near-abcdefg", "abcdefgh", "abc0-efg"] {
            assert_eq!(read_short(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_open_game_is_found() {
        let id = Identity { game: "Test".into(), version: "1".into() };
        let mut b = Beacon::new().unwrap();
        b.say(&id, "Ada", "code", 2);
        let mut s = Search::new().unwrap();
        let mut found = None;
        for i in 0..200 {
            found = found.or(s.poll(i as f64 * 10.0, &id));
            b.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let asked = std::thread::spawn({
            let id = id.clone();
            move || ask(Ipv4Addr::LOCALHOST, &id)
        });
        while !asked.is_finished() {
            b.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(asked.join().unwrap(), Ok("code".to_string()));
        assert_eq!(found, Some(vec![Found { name: "Test".into(), host: "Ada".into(), code: "code".into(), players: 2, fits: true }]));
        let other = Identity { game: "Test".into(), version: "2".into() };
        assert!(!read(&b.answer, &other).unwrap().0.fits);
        assert_eq!(read(&b.answer, &Identity::default()), None);
        assert_eq!(read(&b.answer[..20], &id), None);
    }
}
