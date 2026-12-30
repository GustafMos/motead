//! Two voice chats talk to each other in real time: file in place of a microphone, packets, mixer.
//! One test, because the file is named by a variable of the whole process.

use mote_audio::voice::speech::{PRESENT, SPEECH};
use mote_audio::voice::talk::{Talk, Wish};
use mote_audio::mixer::{BusState, Frame, LiveState};
use mote_audio::Mixer;
use std::time::{Duration, Instant};

struct Side {
    talk: Talk,
    wish: Wish,
    mixer: Mixer,
    frame: Frame,
    heard: Vec<f32>,
    kinds: [usize; 3],
}

impl Side {
    fn new(rate: u32) -> Side {
        let talk = Talk::start().unwrap();
        let lives = talk.lives().iter().map(|l| LiveState { live: l.clone(), bus: 0 }).collect();
        let frame = Frame { epoch: 1, ramp: 0.01, lives, buses: vec![BusState { gain: 1.0, send: 0, low_pass: 0.0, reverb: 0.0, wear: Default::default() }], ..Default::default() };
        let mut mixer = Mixer::new(rate);
        mixer.sync(&frame);
        Side { talk, wish: Wish { on: true, together: true, ..Default::default() }, mixer, frame, heard: vec![], kinds: [0; 3] }
    }
    fn level(&mut self) -> f32 {
        let h = std::mem::take(&mut self.heard);
        10.0 * (h.iter().map(|x| x * x).sum::<f32>() / h.len() as f32 + 1e-10).log10()
    }
}

/// Let time pass; both play what they hear at the speed of a sound card.
fn run(seconds: f32, s: &mut [Side; 2]) {
    let (begin, mut played) = (Instant::now(), [0usize; 2]);
    while begin.elapsed().as_secs_f32() < seconds {
        for i in 0..2 {
            let w = s[i].wish.clone();
            s[i].talk.wish(&w);
            for mut p in s[i].talk.packets() {
                s[i].kinds[p[0] as usize] += 1;
                p[1] = i as u8;
                s[1 - i].talk.take(p);
            }
            let x = &mut s[i];
            let n = (begin.elapsed().as_secs_f32() * x.mixer.rate() as f32) as usize - played[i];
            played[i] += n;
            let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
            x.mixer.sync(&x.frame);
            x.mixer.render(&mut l, &mut r);
            assert_eq!(l, r);
            x.heard.extend(l);
        }
        std::thread::sleep(Duration::from_millis(16));
    }
}

#[test]
fn two_people_talk() {
    let tone: Vec<f32> = (0..44_100).map(|i| (1..6).map(|k| (i as f32 / 44_100.0 * 150.0 * k as f32 * std::f32::consts::TAU).sin() / k as f32 * 0.15).sum()).collect();
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("voice.wav");
    std::fs::write(&file, mote_audio::wav(&tone, &tone, 44_100)).unwrap();
    std::env::set_var(mote_audio::voice::mic::FILE, &file);
    let mut s = [Side::new(48_000), Side::new(44_100)];

    // On, but nobody presses the key: no speech leaves, only the sign of being there.
    run(1.0, &mut s);
    assert_eq!((s[0].kinds[SPEECH as usize], s[1].kinds[SPEECH as usize]), (0, 0));
    assert!(s[0].kinds[PRESENT as usize] >= 1);
    assert_eq!(s[1].talk.state().with, [0]);
    assert!(!s[0].talk.state().talking);
    assert_eq!((s[0].level(), s[1].level()), (-100.0, -100.0));

    s[0].wish.open = true;
    run(1.0, &mut s);
    s[1].heard.clear();
    run(1.5, &mut s);
    let (a, b) = (s[0].talk.state(), s[1].talk.state());
    assert!(a.talking && a.level > 5 && !b.talking && b.level == 0, "{a:?} {b:?}");
    assert_eq!((b.speaking, a.speaking), (vec![0], vec![]));
    let gaps = s[1].heard.chunks(441).filter(|c| c.iter().all(|x| x.abs() < 1e-4)).count();
    assert!(gaps <= 2, "{gaps} holes of 10 ms in {}", s[1].heard.len() / 441);
    let loud = s[1].level();
    assert!((-26.0..-10.0).contains(&loud), "{loud}");
    assert_eq!(s[0].level(), -100.0, "one's own voice comes back");

    // Quieter for the listener alone, then not at all.
    s[1].wish.volume[0] = 0.1;
    run(0.4, &mut s);
    s[1].heard.clear();
    run(0.5, &mut s);
    let quiet = s[1].level();
    assert!((loud - quiet - 20.0).abs() < 3.0, "{loud} {quiet}");
    s[1].wish.mute[0] = true;
    run(0.5, &mut s);
    s[1].heard.clear();
    run(0.3, &mut s);
    assert_eq!(s[1].level(), -100.0);
    assert!(s[1].talk.state().speaking.is_empty());

    // The key is let go: a moment later nothing leaves any more.
    s[0].wish.open = false;
    run(0.4, &mut s);
    s[0].kinds = [0; 3];
    run(0.4, &mut s);
    assert_eq!(s[0].kinds[SPEECH as usize], 0);
    assert!(!s[0].talk.state().talking);

    // Trying the microphone lets nobody else hear anything.
    (s[0].wish.trying, s[0].wish.hear_self, s[0].wish.open) = (true, true, true);
    run(1.0, &mut s);
    assert_eq!(s[0].kinds[SPEECH as usize], 0);
    assert!(s[0].level() > -30.0 && s[0].talk.state().level > 5 && !s[0].talk.state().talking);
    // Off is off.
    s[0].wish = Wish::default();
    run(0.5, &mut s);
    s[0].kinds = [0; 3];
    run(1.2, &mut s);
    assert_eq!(s[0].kinds, [0; 3]);
}
