//! Voices on their way through a shared game: who gets them, from whom they say to be, and what they may not do.

use mote_core::{MemoryAssets, Settings, World};
use mote_net::local::{LocalNet, LocalWire, Weather};
use mote_net::{Identity, Lane, Session, Wire};
use std::rc::Rc;

struct Player {
    world: World,
    session: Session,
    heard: Vec<Vec<u8>>,
}

struct Table {
    net: LocalNet,
    players: Vec<Player>,
}

fn world() -> World {
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node] A\n")])));
    w.start().unwrap();
    w
}

impl Table {
    fn new(n: usize) -> Table {
        let net = LocalNet::default();
        let wire = |i: usize| Box::new(net.wire(&format!("key{i}"))) as Box<dyn Wire>;
        let id = Identity::default();
        let w = world();
        let mut players = vec![Player { session: Session::host(wire(0), id.clone(), &w, "Ada", false, 8).unwrap(), world: w, heard: vec![] }];
        for i in 1..n {
            players.push(Player { session: Session::join(wire(i), id.clone(), "local:key0", "Ben").unwrap(), world: world(), heard: vec![] });
        }
        let mut t = Table { net, players };
        t.run(120);
        assert_eq!(t.players[0].session.link().players.iter().filter(|p| p.here).count(), n);
        t
    }
    fn run(&mut self, ticks: usize) {
        for _ in 0..ticks {
            self.net.pass(1000.0 / 60.0);
            for p in &mut self.players {
                if let Some(d) = p.session.poll(&mut p.world, self.net.now()) {
                    p.world.load_shared(&d).unwrap();
                }
                p.heard.append(&mut p.session.voices);
                let e = p.session.next(&p.world);
                let waited = e.iter().any(|e| matches!(e, mote_core::input::InputEvent::Waiting));
                p.world.step(e);
                p.session.after(&mut p.world, waited);
                p.session.settle();
            }
        }
    }
    fn heard(&mut self, i: usize) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.players[i].heard)
    }
}

const SPEECH: u8 = 1;
const PRESENT: u8 = 2;

#[test]
fn the_host_passes_voices_on_to_those_who_listen() {
    let mut t = Table::new(4);
    // The host, 1 and 2 have it on, 3 does not.
    for i in 0..3 {
        t.players[i].session.say(vec![PRESENT, 0]);
    }
    t.run(3);
    (0..4).for_each(|i| _ = t.heard(i));
    // Whatever seat somebody claims, the real one arrives.
    t.players[1].session.say(vec![SPEECH, 2, 42]);
    t.run(3);
    let seat = t.players[1].session.link().seat;
    assert_eq!(t.heard(0), [vec![SPEECH, seat, 42]]);
    assert_eq!(t.heard(2), [vec![SPEECH, seat, 42]]);
    assert!(t.heard(1).is_empty() && t.heard(3).is_empty());
    t.players[0].session.say(vec![SPEECH, 9, 7]);
    t.run(3);
    assert_eq!((t.heard(1), t.heard(2), t.heard(3).len()), (vec![vec![SPEECH, 0, 7]], vec![vec![SPEECH, 0, 7]], 0));
    // Somebody who says nothing any more for some seconds has turned it off.
    t.run(60 * 5);
    t.players[0].session.say(vec![SPEECH, 0, 7]);
    t.run(3);
    assert!(t.heard(1).is_empty());
}

#[test]
fn voices_change_nothing_in_the_game_and_cannot_flood_it() {
    let mut t = Table::new(2);
    t.net.weather(Weather { delay: 40.0, jitter: 30.0, lost: 0.1, spike: 100.0, ..Default::default() });
    let mut all = 0;
    for n in 0..600 {
        t.players[1].session.say(vec![PRESENT, 0]);
        // Twenty times what a voice needs.
        (0..20).for_each(|i| t.players[1].session.say(vec![SPEECH, 0, i]));
        t.players[1].session.say(vec![77, 0, 1]);
        t.players[1].session.say(vec![SPEECH; 5000]);
        t.players[0].session.say(vec![SPEECH, 0, n as u8]);
        t.run(1);
        all += t.heard(0).len();
    }
    assert!((300..=10 * 60 + 121).contains(&all), "{all} packets in ten seconds");
    assert!(t.heard(1).len() > 450);
    t.net.weather(Weather::default());
    t.run(120);
    let (a, b) = (&t.players[0], &t.players[1]);
    assert_eq!((a.session.stats.parted, b.session.stats.parted), (0, 0));
    assert_eq!(b.session.link().state, "playing");
}

#[test]
fn whoever_does_not_play_along_is_not_heard() {
    let mut t = Table::new(2);
    let mut stranger: LocalWire = t.net.wire("nobody");
    stranger.join("local:key0").unwrap();
    let peer = match &stranger.poll()[..] {
        [mote_net::WireEvent::Joined { peer, .. }] => *peer,
        e => panic!("{e:?}"),
    };
    t.run(2);
    stranger.send(peer, Lane::Loose, vec![SPEECH, 0, 1]);
    t.run(3);
    assert!(t.heard(0).is_empty() && t.heard(1).is_empty());
}
