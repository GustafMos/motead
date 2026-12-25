//! Connections over QUIC with iroh. Everything is encrypted, each computer is known by its key, and no router has
//! to be set up. In the local network computers talk directly and nothing else is contacted. Over the internet a
//! public relay helps them to find each other and carries the encrypted data when no direct way exists.

use crate::wire::{HostOptions, Lane, Peer, Wire, WireEvent, MOST_BULK, MOST_LOOSE, MOST_NOW};
use iroh::endpoint::{presets, Connection, QuicTransportConfig, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMap, RelayMode, RelayUrl, SecretKey, TransportAddr};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

const ALPN: &[u8] = b"mote/1";
/// More connections than any game has seats; the rest are turned away unheard.
const MOST_PEERS: usize = 48;

/// Where help for connections over the internet comes from.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Relay {
    /// The free public servers of the makers of iroh.
    #[default]
    Public,
    /// A server of one's own, by its address.
    Own(String),
}

enum Do {
    Send(Peer, Lane, Vec<u8>),
    Close(Peer),
    End,
}

pub struct InternetWire {
    key: SecretKey,
    relay: Relay,
    tx: Option<UnboundedSender<Do>>,
    rx: Option<mpsc::Receiver<WireEvent>>,
    pings: Arc<Mutex<HashMap<Peer, Arc<AtomicU32>>>>,
    next: Arc<AtomicU64>,
    near: Arc<Mutex<String>>,
    ended: Option<mpsc::Receiver<()>>,
}

/// The key that says who this computer is, made at the first use.
pub fn key_in(file: &Path) -> Result<SecretKey, String> {
    if let Some(b) = std::fs::read(file).ok().and_then(|b| <[u8; 32]>::try_from(b).ok()) {
        return Ok(SecretKey::from_bytes(&b));
    }
    let key = SecretKey::generate();
    let say = |e: std::io::Error| format!("{}: {e}", file.display());
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(say)?;
    }
    std::fs::write(file, key.to_bytes()).map_err(say)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
    }
    Ok(key)
}

impl InternetWire {
    pub fn new(key: SecretKey, relay: Relay) -> InternetWire {
        InternetWire { key, relay, tx: None, rx: None, pings: Default::default(), next: Arc::new(AtomicU64::new(1)), near: Default::default(), ended: None }
    }

    fn start(&mut self, internet: bool, to: Option<EndpointAddr>) -> Result<(), String> {
        self.stop();
        let (tx, orders) = unbounded_channel();
        let (events, rx) = mpsc::channel();
        let (end, ended) = mpsc::channel();
        let relay = match (&self.relay, internet) {
            (_, false) => None,
            (Relay::Public, _) => Some(None),
            (Relay::Own(u), _) => Some(Some(u.parse::<RelayUrl>().map_err(|e| format!("the relay's address {u}: {e}"))?)),
        };
        let hub = Hub { key: self.key.clone(), relay, events, pings: self.pings.clone(), next: self.next.clone(), near: self.near.clone() };
        std::thread::Builder::new()
            .name("net".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => {
                        rt.block_on(hub.run(orders, to));
                        rt.shutdown_timeout(Duration::from_millis(200));
                    }
                    Err(e) => {
                        let _ = hub.events.send(WireEvent::Failed { why: e.to_string() });
                    }
                }
                let _ = end.send(());
            })
            .map_err(|e| e.to_string())?;
        (self.tx, self.rx, self.ended) = (Some(tx), Some(rx), Some(ended));
        Ok(())
    }
    /// The thread says goodbye by itself; nothing here waits for it.
    fn stop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Do::End);
        }
        self.rx = None;
    }
}

impl Drop for InternetWire {
    fn drop(&mut self) {
        self.stop();
        // The program may be about to end; give the last words a moment to leave.
        if let Some(e) = self.ended.take() {
            let _ = e.recv_timeout(Duration::from_millis(400));
        }
    }
}

impl Wire for InternetWire {
    fn key(&self) -> String {
        self.key.public().to_string()
    }
    fn host(&mut self, options: &HostOptions) -> Result<(), String> {
        self.start(options.internet, None)
    }
    fn join(&mut self, code: &str) -> Result<(), String> {
        let (to, internet) = read_code(code).ok_or("This is not the code of a game. Copy it whole, from the first letter to the last.")?;
        if to.id == self.key.public() {
            return Err("This is the code of your own game; the other player has to enter it.".into());
        }
        self.start(internet, Some(to))
    }
    fn send(&mut self, peer: Peer, lane: Lane, data: Vec<u8>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Do::Send(peer, lane, data));
        }
    }
    fn poll(&mut self) -> Vec<WireEvent> {
        self.rx.iter().flat_map(|r| r.try_iter()).collect()
    }
    fn close(&mut self, peer: Peer) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Do::Close(peer));
        }
    }
    fn ping(&self, peer: Peer) -> Option<u32> {
        self.pings.lock().ok()?.get(&peer).map(|p| p.load(Ordering::Relaxed)).filter(|p| *p > 0)
    }
    fn near(&self) -> Option<String> {
        self.near.lock().ok().filter(|n| !n.is_empty()).map(|n| n.clone())
    }
}

// ---------------------------------------------------------------- codes

/// Codes with addresses in the local network; the others are found over the internet.
const NEAR: &str = "near-";
const FAR: &str = "game-";
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

fn letters(b: &[u8]) -> String {
    let (mut out, mut bits, mut n) = (String::new(), 0u32, 0);
    for x in b {
        bits = bits << 8 | *x as u32;
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(LETTERS[(bits >> n & 31) as usize] as char);
        }
    }
    if n > 0 {
        out.push(LETTERS[(bits << (5 - n) & 31) as usize] as char);
    }
    out
}
fn from_letters(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
    for c in s.bytes() {
        bits = bits << 5 | LETTERS.iter().position(|l| *l == c.to_ascii_lowercase())? as u32;
        n += 5;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

fn write_code(id: PublicKey, near: &[SocketAddr]) -> String {
    let mut b = id.as_bytes().to_vec();
    if near.is_empty() {
        // Two bytes against typing mistakes.
        let sum = mote_core::snapshot::fingerprint(&b);
        b.extend(&sum.to_le_bytes()[..2]);
        return format!("{FAR}{}", letters(&b));
    }
    for a in near {
        match a {
            SocketAddr::V4(a) => {
                b.push(4);
                b.extend(a.ip().octets());
            }
            SocketAddr::V6(a) => {
                b.push(6);
                b.extend(a.ip().octets());
            }
        }
        b.extend(a.port().to_le_bytes());
    }
    format!("{NEAR}{}", letters(&b))
}

/// Who a code means, and whether to look on the internet.
fn read_code(code: &str) -> Option<(EndpointAddr, bool)> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let (far, text) = match code.strip_prefix(FAR) {
        Some(t) => (true, t),
        None => (false, code.strip_prefix(NEAR)?),
    };
    let b = from_letters(text)?;
    let id = PublicKey::from_bytes(b.get(..32)?.try_into().ok()?).ok()?;
    if far {
        let sum = mote_core::snapshot::fingerprint(&b[..32]).to_le_bytes();
        return (b.get(32..34)? == &sum[..2]).then(|| (EndpointAddr::new(id), true));
    }
    let (mut r, mut addrs) = (&b[32..], vec![]);
    while let Some(kind) = r.first() {
        let n = match kind {
            4 => 4,
            6 => 16,
            _ => break,
        };
        let (Some(ip), Some(port)) = (r.get(1..1 + n), r.get(1 + n..3 + n)) else { break };
        let port = u16::from_le_bytes([port[0], port[1]]);
        let ip = if n == 4 { std::net::IpAddr::from(<[u8; 4]>::try_from(ip).ok()?) } else { std::net::IpAddr::from(<[u8; 16]>::try_from(ip).ok()?) };
        addrs.push(TransportAddr::Ip(SocketAddr::new(ip, port)));
        r = &r[3 + n..];
    }
    (!addrs.is_empty()).then(|| (EndpointAddr::from_parts(id, addrs), false))
}

// ---------------------------------------------------------------- the thread

struct Hub {
    key: SecretKey,
    /// None: only the local network. Some(None): the public relays.
    relay: Option<Option<RelayUrl>>,
    events: mpsc::Sender<WireEvent>,
    pings: Arc<Mutex<HashMap<Peer, Arc<AtomicU32>>>>,
    next: Arc<AtomicU64>,
    /// Code for the local network.
    near: Arc<Mutex<String>>,
}

enum Out {
    Data(Vec<u8>),
}

struct Line {
    now: UnboundedSender<Out>,
    bulk: UnboundedSender<Out>,
    conn: Connection,
}

impl Hub {
    async fn endpoint(&self) -> Result<Endpoint, String> {
        let quic = QuicTransportConfig::builder()
            .keep_alive_interval(Duration::from_secs(1))
            .max_idle_timeout(Some(Duration::from_secs(12).try_into().map_err(|_| "time")?))
            // A third of a second of eight voices.
            .datagram_send_buffer_size(16 << 10)
            .max_concurrent_bidi_streams(0u32.into())
            .max_concurrent_uni_streams(2u32.into())
            .build();
        let b = match &self.relay {
            None => Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled),
            Some(None) => Endpoint::builder(presets::N0),
            // The own server also tells the addresses, so both have to use the same one.
            Some(Some(u)) => Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Custom(RelayMap::from(u.clone()))),
        };
        b.secret_key(self.key.clone()).alpns(vec![ALPN.to_vec()]).transport_config(quic).bind().await.map_err(|e| format!("This computer cannot open a connection: {e}"))
    }

    async fn run(&self, mut orders: UnboundedReceiver<Do>, to: Option<EndpointAddr>) {
        let ep = match self.endpoint().await {
            Ok(e) => e,
            Err(why) => {
                let _ = self.events.send(WireEvent::Failed { why });
                return;
            }
        };
        let mut lines: HashMap<Peer, Line> = HashMap::new();
        let (met, mut news) = unbounded_channel::<Result<Connection, String>>();
        let (gone, mut lost) = unbounded_channel::<Peer>();
        let tasks = Arc::new(tokio::sync::Semaphore::new(MOST_PEERS));
        if let Some(mut to) = to {
            if let Some(Some(u)) = &self.relay {
                to.addrs.insert(TransportAddr::Relay(u.clone()));
            }
            let (ep, met) = (ep.clone(), met.clone());
            tokio::spawn(async move {
                let r = match tokio::time::timeout(Duration::from_secs(20), ep.connect(to, ALPN)).await {
                    Ok(Ok(c)) => Ok(c),
                    Ok(Err(e)) => Err(format!("The host does not answer. Is the game still open? ({e})")),
                    Err(_) => Err("The host does not answer. Is the game still open?".to_string()),
                };
                let _ = met.send(r);
            });
        } else {
            self.codes(&ep);
            let (ep, met) = (ep.clone(), met.clone());
            tokio::spawn(async move {
                while let Some(i) = ep.accept().await {
                    let (met, permit) = (met.clone(), tasks.clone().try_acquire_owned());
                    let Ok(permit) = permit else {
                        i.refuse();
                        continue;
                    };
                    tokio::spawn(async move {
                        if let Ok(Ok(c)) = tokio::time::timeout(Duration::from_secs(10), async { i.accept()?.await }).await {
                            let _ = met.send(Ok(c.clone()));
                            c.closed().await;
                        }
                        drop(permit);
                    });
                }
            });
        }
        loop {
            tokio::select! {
                o = orders.recv() => match o {
                    Some(Do::Send(p, lane, data)) => {
                        if let Some(l) = lines.get(&p) {
                            match lane {
                                Lane::Now => _ = l.now.send(Out::Data(data)),
                                Lane::Bulk => _ = l.bulk.send(Out::Data(data)),
                                // When it cannot go now, it is not worth sending any more.
                                Lane::Loose => _ = l.conn.send_datagram(data.into()),
                            }
                        }
                    }
                    // Without senders the writers finish what they have and end the connection.
                    Some(Do::Close(p)) => { lines.remove(&p); }
                    Some(Do::End) | None => break,
                },
                Some(p) = lost.recv() => { lines.remove(&p); }
                Some(n) = news.recv() => match n {
                    Ok(c) => {
                        let peer = self.next.fetch_add(1, Ordering::Relaxed);
                        lines.insert(peer, self.serve(peer, c, gone.clone()));
                    }
                    Err(why) => { let _ = self.events.send(WireEvent::Left { peer: 0, why }); }
                },
            }
        }
        lines.clear();
        // Let the writers finish; closing the endpoint would cut them off.
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            while tokio::runtime::Handle::current().metrics().num_alive_tasks() > 0 && !self.pings.lock().map_or(true, |p| p.is_empty()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        ep.close().await;
    }

    /// Tell the code once the way in is known, and again when the addresses change.
    fn codes(&self, ep: &Endpoint) {
        let (ep, events, far, shown) = (ep.clone(), self.events.clone(), self.relay.is_some(), self.near.clone());
        tokio::spawn(async move {
            let mut last = String::new();
            let mut online = false;
            for n in 0u32.. {
                let mut near: Vec<SocketAddr> = ep.addr().ip_addrs().copied().filter(|a| !a.ip().is_loopback() && !matches!(a.ip(), std::net::IpAddr::V6(v) if v.is_unicast_link_local())).collect();
                if near.is_empty() {
                    near = ep.bound_sockets().iter().filter(|a| a.is_ipv4()).map(|a| SocketAddr::from(([127, 0, 0, 1], a.port()))).collect();
                }
                near.sort_by_key(|a| (a.is_ipv6(), *a));
                near.truncate(6);
                if !near.is_empty() {
                    let code = write_code(ep.id(), &near);
                    if code != last {
                        last = code.clone();
                        if let Ok(mut s) = shown.lock() {
                            *s = code.clone();
                        }
                        if !far && events.send(WireEvent::Open { code }).is_err() {
                            return;
                        }
                    }
                }
                if far && !online {
                    online = tokio::time::timeout(Duration::from_secs(10), ep.online()).await.is_ok();
                    let e = if online { WireEvent::Open { code: write_code(ep.id(), &[]) } } else { WireEvent::Failed { why: "The internet cannot be reached. Players in the same network can still join.".into() } };
                    if events.send(e).is_err() {
                        return;
                    }
                }
                tokio::time::sleep(Duration::from_secs(if n < 5 { 1 } else { 10 })).await;
            }
        });
    }

    fn serve(&self, peer: Peer, c: Connection, gone: UnboundedSender<Peer>) -> Line {
        let _ = self.events.send(WireEvent::Joined { peer, key: c.remote_id().to_string() });
        let ping = Arc::new(AtomicU32::new(0));
        if let Ok(mut p) = self.pings.lock() {
            p.insert(peer, ping.clone());
        }
        let ((now, a), (bulk, b)) = (unbounded_channel(), unbounded_channel());
        let conn = c.clone();
        tokio::spawn(async move {
            let (x, y) = tokio::join!(write(conn.clone(), Lane::Now, a), write(conn.clone(), Lane::Bulk, b));
            if x.is_ok() && y.is_ok() {
                conn.close(0u32.into(), b"");
            }
        });
        let (conn, events) = (c.clone(), self.events.clone());
        tokio::spawn(async move {
            for _ in 0..2 {
                let Ok(s) = conn.accept_uni().await else { return };
                let (conn, events) = (conn.clone(), events.clone());
                tokio::spawn(async move {
                    if read(s, peer, events).await.is_none() {
                        conn.close(1u32.into(), b"it sent something that makes no sense");
                    }
                });
            }
        });
        let (conn, events) = (c.clone(), self.events.clone());
        tokio::spawn(async move {
            while let Ok(d) = conn.read_datagram().await {
                if d.len() <= MOST_LOOSE && events.send(WireEvent::Message { peer, lane: Lane::Loose, data: d.to_vec() }).is_err() {
                    return;
                }
            }
        });
        let line = Line { now, bulk, conn: c.clone() };
        let (events, pings) = (self.events.clone(), self.pings.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    e = c.closed() => {
                        let why = match e {
                            iroh::endpoint::ConnectionError::ApplicationClosed(a) => String::from_utf8_lossy(&a.reason).into_owned(),
                            iroh::endpoint::ConnectionError::LocallyClosed => String::new(),
                            iroh::endpoint::ConnectionError::TimedOut => "Nothing was heard for too long.".into(),
                            e => format!("The connection broke: {e}"),
                        };
                        // Messages that came just before are still being read.
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        if let Ok(mut p) = pings.lock() {
                            p.remove(&peer);
                        }
                        let _ = events.send(WireEvent::Left { peer, why });
                        let _ = gone.send(peer);
                        return;
                    }
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {
                        let rtt = c.paths().iter().filter(|p| p.is_selected()).map(|p| p.rtt()).min();
                        if let Some(r) = rtt {
                            ping.store((r.as_millis() as u32).max(1), Ordering::Relaxed);
                        }
                    }
                }
            }
        });
        line
    }
}

type Trouble = Box<dyn std::error::Error + Send + Sync>;

/// One lane out: its number, then messages with their length in front.
async fn write(c: Connection, lane: Lane, mut from: UnboundedReceiver<Out>) -> Result<(), Trouble> {
    let mut s: SendStream = c.open_uni().await?;
    let _ = s.set_priority(if lane == Lane::Now { 1 } else { 0 });
    s.write_all(&[lane as u8]).await?;
    while let Some(Out::Data(d)) = from.recv().await {
        let mut b = (d.len() as u32).to_le_bytes().to_vec();
        b.extend(d);
        s.write_all(&b).await?;
    }
    s.finish()?;
    // Until the other side has it all, or two seconds.
    let _ = tokio::time::timeout(Duration::from_secs(2), s.stopped()).await;
    Ok(())
}

/// None when the other side does not keep to the format.
async fn read(mut s: RecvStream, peer: Peer, events: mpsc::Sender<WireEvent>) -> Option<()> {
    let mut b = [0; 1];
    if s.read_exact(&mut b).await.is_err() {
        return Some(());
    }
    let (lane, most) = match b[0] {
        0 => (Lane::Now, MOST_NOW),
        1 => (Lane::Bulk, MOST_BULK),
        _ => return None,
    };
    loop {
        let mut n = [0; 4];
        if s.read_exact(&mut n).await.is_err() {
            return Some(());
        }
        let n = u32::from_le_bytes(n) as usize;
        if n > most {
            return None;
        }
        // Grows with what really comes, not with what is promised.
        let mut data = Vec::with_capacity(n.min(64 << 10));
        while data.len() < n {
            match s.read_chunk((n - data.len()).min(256 << 10)).await {
                Ok(Some(c)) => data.extend_from_slice(&c),
                _ => return Some(()),
            }
        }
        events.send(WireEvent::Message { peer, lane, data }).ok()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_say_who_and_where() {
        let id = SecretKey::from_bytes(&[7; 32]).public();
        let far = write_code(id, &[]);
        assert_eq!(far.len(), 60);
        assert_eq!(read_code(&format!(" {} \n", far.to_uppercase())), Some((EndpointAddr::new(id), true)));
        let near: Vec<SocketAddr> = vec!["192.168.1.7:4000".parse().unwrap(), "[2001:db8::1]:5000".parse().unwrap()];
        assert_eq!(read_code(&write_code(id, &near)), Some((EndpointAddr::from_parts(id, near.iter().copied().map(TransportAddr::Ip)), false)));
        for bad in ["", "game-", "hello", &far[..40], &far.replacen('a', "b", 1), &format!("near-{}", &far[5..])] {
            assert!(read_code(bad).is_none() || *bad == *far, "{bad}");
        }
    }

    fn until(what: &str, w: &mut [&mut InternetWire], mut f: impl FnMut(usize, WireEvent) -> bool) {
        for _ in 0..1000 {
            for (i, x) in w.iter_mut().enumerate() {
                for e in x.poll() {
                    if f(i, e) {
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never came: {what}");
    }

    #[test]
    fn two_computers_talk() {
        let wire = |n: u8| InternetWire::new(SecretKey::from_bytes(&[n; 32]), Relay::Public);
        let (mut a, mut b) = (wire(1), wire(2));
        a.host(&HostOptions::default()).unwrap();
        let mut code = String::new();
        until("the code", &mut [&mut a], |_, e| matches!(e, WireEvent::Open { code: c } if { code = c.clone(); true }));
        assert!(a.join(&code).unwrap_err().contains("own game"));
        a.host(&HostOptions::default()).unwrap();
        until("the code", &mut [&mut a], |_, e| matches!(e, WireEvent::Open { code: c } if { code = c.clone(); true }));
        b.join(&code).unwrap();
        let (mut to_a, mut to_b) = (0, 0);
        let keys = [a.key(), b.key()];
        until("both", &mut [&mut a, &mut b], |i, e| {
            if let WireEvent::Joined { peer, key } = e {
                assert_eq!(key, keys[1 - i]);
                if i == 0 { to_b = peer } else { to_a = peer }
            }
            to_a != 0 && to_b != 0
        });
        // A large state does not hold up what is urgent, and small things stay in order.
        a.send(to_b, Lane::Bulk, vec![9; 20 << 20]);
        (0..100u8).for_each(|i| a.send(to_b, Lane::Now, vec![i; 10]));
        a.send(to_b, Lane::Loose, vec![7; MOST_LOOSE]);
        let (mut got, mut bulk, mut loose) = (vec![], 0, 0);
        until("all", &mut [&mut a, &mut b], |_, e| {
            if let WireEvent::Message { lane, data, .. } = e {
                match lane {
                    Lane::Now => got.push(data[0]),
                    Lane::Bulk => bulk = data.len(),
                    Lane::Loose => loose = data[0],
                }
            }
            got.len() == 100 && bulk == 20 << 20 && loose == 7
        });
        assert_eq!(got, (0..100).collect::<Vec<u8>>());
        // The last word still arrives.
        b.send(to_a, Lane::Now, b"bye".to_vec());
        b.close(to_a);
        let mut last = vec![];
        until("the end", &mut [&mut a, &mut b], |i, e| match e {
            WireEvent::Message { data, .. } if i == 0 => { last = data; false }
            WireEvent::Left { .. } if i == 0 => true,
            _ => false,
        });
        assert_eq!(last, b"bye");
    }
}
