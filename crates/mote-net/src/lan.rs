//! Finding games in the same network. Whoever searches asks everybody with a small packet; each open game
//! answers. Nothing is sent unless somebody searches.

use crate::session::Identity;
use mote_core::net::Found;
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

const PORT: u16 = 47_147;
const ASK: &[u8] = b"mote game?1";
const ANSWER: &[u8] = b"mote game!1";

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
    found: BTreeMap<String, (Found, f64)>,
    told: Vec<Found>,
}

impl Search {
    pub fn new() -> Result<Search, String> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| format!("cannot search this network: {e}"))?;
        socket.set_broadcast(true).and_then(|_| socket.set_nonblocking(true)).map_err(|e| e.to_string())?;
        Ok(Search { socket, asked: f64::MIN, found: BTreeMap::new(), told: vec![] })
    }
    /// The list, when it changed. `now` in milliseconds.
    pub fn poll(&mut self, now: f64, id: &Identity) -> Option<Vec<Found>> {
        if now - self.asked > 1000.0 {
            self.asked = now;
            for to in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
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
        assert_eq!(found, Some(vec![Found { name: "Test".into(), host: "Ada".into(), code: "code".into(), players: 2, fits: true }]));
        let other = Identity { game: "Test".into(), version: "2".into() };
        assert!(!read(&b.answer, &other).unwrap().0.fits);
        assert_eq!(read(&b.answer, &Identity::default()), None);
        assert_eq!(read(&b.answer[..20], &id), None);
    }
}
