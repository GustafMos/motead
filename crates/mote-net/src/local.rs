//! A wire inside one process, with the troubles of a real one: for tests.

use crate::wire::{HostOptions, Lane, Peer, Wire, WireEvent};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// How bad the connection is. Lost packets show up as `spike`: a reliable stream delivers them later.
#[derive(Clone, Debug, Default)]
pub struct Weather {
    /// Milliseconds one way, and by how much it varies.
    pub delay: f64,
    pub jitter: f64,
    /// Share of messages that are lost at first, and how long until they are sent again.
    pub lost: f64,
    pub spike: f64,
    /// Bytes per millisecond on the bulk lane; 0 has no limit.
    pub speed: f64,
    /// Nothing gets through, though nobody knows it yet.
    pub cut: bool,
}

struct Pipe {
    to: usize,
    lane: Lane,
    queue: VecDeque<(f64, WireEvent)>,
}

#[derive(Default)]
struct Net {
    now: f64,
    rng: u64,
    weather: Weather,
    hosts: HashMap<String, usize>,
    pipes: HashMap<(Peer, usize, Lane), Pipe>,
    /// Both ends of each connection.
    links: HashMap<Peer, (usize, usize)>,
    events: Vec<VecDeque<WireEvent>>,
    next: Peer,
}

impl Net {
    fn chance(&mut self) -> f64 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.rng >> 33) as f64 / (1u64 << 31) as f64
    }
}

#[derive(Clone, Default)]
pub struct LocalNet(Rc<RefCell<Net>>);

impl LocalNet {
    pub fn wire(&self, key: &str) -> LocalWire {
        let mut n = self.0.borrow_mut();
        n.events.push(VecDeque::new());
        LocalWire { net: self.clone(), me: n.events.len() - 1, key: key.into() }
    }
    pub fn weather(&self, w: Weather) {
        self.0.borrow_mut().weather = w;
    }
    pub fn pass(&self, ms: f64) {
        self.0.borrow_mut().now += ms;
    }
    pub fn now(&self) -> f64 {
        self.0.borrow().now
    }
    /// End all connections, as when a cable is pulled for long.
    pub fn drop_all(&self) {
        let mut n = self.0.borrow_mut();
        for (p, (a, b)) in std::mem::take(&mut n.links) {
            for x in [a, b] {
                n.events[x].push_back(WireEvent::Left { peer: p, why: "timed out".into() });
            }
        }
        n.pipes.clear();
    }
}

pub struct LocalWire {
    net: LocalNet,
    me: usize,
    key: String,
}

impl LocalWire {
    fn put(&self, peer: Peer, lane: Lane, e: WireEvent, len: usize) {
        let n = &mut *self.net.0.borrow_mut();
        let Some((a, b)) = n.links.get(&peer).copied() else { return };
        let to = if a == self.me { b } else { a };
        let w = n.weather.clone();
        let lost = n.chance() < w.lost;
        if lane == Lane::Loose && lost {
            return;
        }
        let mut at = n.now + w.delay + w.jitter * n.chance();
        if lost {
            at += w.spike;
        }
        let pipe = n.pipes.entry((peer, to, lane)).or_insert(Pipe { to, lane, queue: VecDeque::new() });
        // In order: nothing overtakes what was sent before.
        if lane != Lane::Loose {
            at = at.max(pipe.queue.back().map_or(0.0, |x| x.0));
        }
        if lane == Lane::Bulk && w.speed > 0.0 {
            at += len as f64 / w.speed;
        }
        pipe.queue.push_back((at, e));
    }
}

impl Wire for LocalWire {
    fn key(&self) -> String {
        self.key.clone()
    }
    fn host(&mut self, _: &HostOptions) -> Result<(), String> {
        let n = &mut *self.net.0.borrow_mut();
        let code = format!("local:{}", self.key);
        n.hosts.insert(code.clone(), self.me);
        n.events[self.me].push_back(WireEvent::Open { code });
        Ok(())
    }
    fn join(&mut self, code: &str) -> Result<(), String> {
        let (peer, host) = {
            let n = &mut *self.net.0.borrow_mut();
            let host = n.hosts.get(code).copied().ok_or("nobody hosts with this code")?;
            if n.weather.cut {
                n.events[self.me].push_back(WireEvent::Left { peer: 0, why: "no answer".into() });
                return Ok(());
            }
            n.next += 1;
            n.links.insert(n.next, (self.me, host));
            (n.next, code.trim_start_matches("local:").to_string())
        };
        self.put(peer, Lane::Now, WireEvent::Joined { peer, key: self.key.clone() }, 0);
        self.net.0.borrow_mut().events[self.me].push_back(WireEvent::Joined { peer, key: host });
        Ok(())
    }
    fn send(&mut self, peer: Peer, lane: Lane, data: Vec<u8>) {
        let len = data.len();
        self.put(peer, lane, WireEvent::Message { peer, lane, data }, len);
    }
    fn poll(&mut self) -> Vec<WireEvent> {
        let n = &mut *self.net.0.borrow_mut();
        let mut out: Vec<_> = n.events[self.me].drain(..).collect();
        if n.weather.cut {
            return out;
        }
        let now = n.now;
        let mut mine: Vec<_> = n.pipes.values_mut().filter(|p| p.to == self.me).collect();
        mine.sort_by_key(|p| p.lane == Lane::Bulk);
        let mut ready = vec![];
        for p in mine {
            if p.lane == Lane::Loose {
                p.queue.make_contiguous().sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            while p.queue.front().is_some_and(|x| x.0 <= now) {
                ready.extend(p.queue.pop_front());
            }
        }
        ready.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.extend(ready.into_iter().map(|x| x.1));
        out
    }
    fn close(&mut self, peer: Peer) {
        self.put(peer, Lane::Now, WireEvent::Left { peer, why: String::new() }, 0);
        // What is on its way still arrives; new messages do not.
        self.net.0.borrow_mut().links.remove(&peer);
    }
    fn ping(&self, _: Peer) -> Option<u32> {
        Some((self.net.0.borrow().weather.delay * 2.0) as u32)
    }
}
