//! The voice chat of one computer. Started when a player turns it on, gone when they turn it off.

use super::live::{Live, RATE};
use super::mic::Mic;
use super::speech::{Ear, Mouth, Resampler, FRAME, MOST, PRESENT, SPEECH};
use mote_core::net::{Voice, SEATS};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// What one wants of it. Told as often as one likes; only changes do something.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    /// Others can be heard and hear this player when they talk.
    pub on: bool,
    /// The player wants to be heard now, and whether quiet moments are left out.
    pub open: bool,
    pub only_sound: bool,
    /// Others are there.
    pub together: bool,
    /// Try the microphone, without anybody else hearing it, and whether to hear oneself.
    pub trying: bool,
    pub hear_self: bool,
    pub microphone: String,
    pub mute: [bool; SEATS as usize],
    /// Factor for each player's voice.
    pub volume: [f32; SEATS as usize],
}

impl Default for Wish {
    fn default() -> Self {
        Wish { on: false, open: false, only_sound: false, together: false, trying: false, hear_self: false, microphone: String::new(), mute: Default::default(), volume: [1.0; SEATS as usize] }
    }
}

/// Sound that waits to be played, in samples: enough for a thread that wakes late now and then.
const AHEAD: usize = FRAME * 3 / 2;
/// Milliseconds between two signs of being there, and after how many somebody counts as gone.
const SIGN: f64 = 1000.0;
const GONE: f64 = 3500.0;
/// The place of one's own voice, after those of the seats.
const SELF: usize = SEATS as usize;

pub struct Talk {
    wish: Arc<Mutex<Wish>>,
    state: Arc<Mutex<Voice>>,
    to: mpsc::Sender<Vec<u8>>,
    from: mpsc::Receiver<Vec<u8>>,
    lives: Vec<Arc<Live>>,
    told: Wish,
}

impl Talk {
    pub fn start() -> Result<Talk, String> {
        let (to, come) = mpsc::channel();
        let (go, from) = mpsc::channel();
        let lives: Vec<Arc<Live>> = (0..=SELF).map(|_| Default::default()).collect();
        let (wish, state) = (Arc::new(Mutex::new(Wish::default())), Arc::new(Mutex::new(Voice::default())));
        let t = Talk { wish: wish.clone(), state: state.clone(), to, from, lives: lives.clone(), told: Wish::default() };
        let mut r = Running::new(go, lives)?;
        std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || {
                let begin = Instant::now();
                let mut said = Voice::default();
                loop {
                    let w = wish.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    loop {
                        match come.try_recv() {
                            Ok(p) => r.take(&w, p, begin.elapsed().as_secs_f64() * 1000.0),
                            Err(mpsc::TryRecvError::Empty) => break,
                            Err(mpsc::TryRecvError::Disconnected) => return,
                        }
                    }
                    let v = r.turn(&w, begin.elapsed().as_secs_f64() * 1000.0);
                    if v != said {
                        said = v.clone();
                        *state.lock().unwrap_or_else(|e| e.into_inner()) = v;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(t)
    }

    pub fn wish(&mut self, w: &Wish) {
        if *w != self.told {
            self.told = w.clone();
            *self.wish.lock().unwrap_or_else(|e| e.into_inner()) = w.clone();
        }
    }
    pub fn state(&self) -> Voice {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// A packet from the network, whose second byte is the seat of the sender.
    pub fn take(&self, packet: Vec<u8>) {
        let _ = self.to.send(packet);
    }
    /// Packets for the network. When nobody came for them for long, as while a game loads, only the last ones: old
    /// words help nobody.
    pub fn packets(&self) -> Vec<Vec<u8>> {
        let mut l: Vec<_> = self.from.try_iter().collect();
        l.drain(..l.len().saturating_sub(12));
        l
    }
    pub fn lives(&self) -> &[Arc<Live>] {
        &self.lives
    }
}

struct Person {
    ear: Ear,
    sign: f64,
    /// Volume that glides.
    gain: f32,
    /// Until when they count as speaking, so that a sign does not flicker.
    speaking: f64,
}

struct Running {
    go: mpsc::Sender<Vec<u8>>,
    lives: Vec<Arc<Live>>,
    people: Vec<Person>,
    mouth: Mouth,
    mic: Option<(Mic, Resampler)>,
    /// Which microphone is meant to be open.
    named: String,
    again: f64,
    trouble: String,
    /// Since when the microphone gives nothing but zeros.
    dead: f64,
    raw: Vec<f32>,
    sound: Vec<f32>,
    signed: f64,
}

impl Running {
    fn new(go: mpsc::Sender<Vec<u8>>, lives: Vec<Arc<Live>>) -> Result<Running, String> {
        let say = |e| format!("voice chat: {e}");
        let people = lives.iter().map(|_| Ok(Person { ear: Ear::new()?, sign: f64::MIN, gain: 0.0, speaking: f64::MIN })).collect::<Result<_, _>>().map_err(say)?;
        Ok(Running { go, lives, people, mouth: Mouth::new().map_err(say)?, mic: None, named: String::new(), again: 0.0, trouble: String::new(), dead: 0.0, raw: vec![], sound: vec![], signed: f64::MIN })
    }

    fn take(&mut self, w: &Wish, packet: Vec<u8>, now: f64) {
        let (Some(kind), Some(p)) = (packet.first(), packet.get(1).and_then(|s| self.people.get_mut(*s as usize))) else { return };
        if !w.on || packet[1] as usize >= SELF || packet.len() > MOST {
            return;
        }
        p.sign = now;
        if *kind == SPEECH && !w.mute[packet[1] as usize] {
            p.ear.take(&packet, now);
        }
    }

    fn turn(&mut self, w: &Wish, now: f64) -> Voice {
        self.microphone(w, now);
        let open = w.on && w.open && w.together || w.trying;
        let mut out = vec![];
        self.sound.clear();
        if let Some((m, r)) = &mut self.mic {
            self.raw.clear();
            m.take(&mut self.raw);
            r.run(&self.raw, &mut self.sound);
        }
        self.mouth.hear(&self.sound, open, w.only_sound && !w.trying, &mut out);
        let sending = w.on && w.together && !w.trying;
        for p in out {
            if w.trying {
                if w.hear_self {
                    self.people[SELF].ear.take(&p, now);
                }
            } else if sending {
                let _ = self.go.send(p);
            }
        }
        if w.on && w.together && now - self.signed > SIGN {
            self.signed = now;
            let _ = self.go.send(vec![PRESENT, 0]);
        }

        for (i, p) in self.people.iter_mut().enumerate() {
            let volume = if i == SELF { 1.0 } else if w.mute[i] || !w.on { 0.0 } else { w.volume[i] };
            while self.lives[i].waiting() < AHEAD {
                let mut piece = [0.0; FRAME];
                if !p.ear.next(now, &mut piece) {
                    break;
                }
                let step = (volume - p.gain) / FRAME as f32;
                self.lives[i].write(piece.iter().map(|x| {
                    p.gain += step;
                    x * p.gain
                }));
                p.speaking = now + 150.0;
            }
        }
        let on = |i: &usize, t: f64| t > now && !w.mute[*i];
        Voice {
            on: w.on,
            talking: sending && self.mouth.speaking() && self.mic.is_some(),
            level: if self.mic.is_some() && (open || w.trying) { ((self.mouth.loud + 60.0) / 5.0).clamp(0.0, 10.0) as u8 } else { 0 },
            speaking: (0..SELF).filter(|i| on(i, self.people[*i].speaking)).map(|i| i as u8).collect(),
            with: (0..SELF).filter(|i| w.on && now - self.people[*i].sign < GONE).map(|i| i as u8).collect(),
            text: self.trouble.clone(),
        }
    }

    /// Have the right microphone open, and none when none is needed.
    fn microphone(&mut self, w: &Wish, now: f64) {
        if !(w.on && w.together || w.trying) {
            self.mic = None;
            self.trouble.clear();
            self.again = 0.0;
            return;
        }
        let lost = self.mic.as_ref().is_some_and(|m| m.0.is_broken());
        // The chosen one may have been plugged in again.
        let better = self.mic.as_ref().is_some_and(|m| m.0.instead) && now >= self.again && super::mic::names().contains(&w.microphone);
        if lost || better || self.named != w.microphone {
            self.mic = None;
            self.again = 0.0;
        }
        if self.mic.is_none() && now >= self.again {
            self.named = w.microphone.clone();
            self.again = now + 2000.0;
            match Mic::open(&w.microphone) {
                Ok(m) => {
                    self.trouble.clear();
                    self.dead = now;
                    self.mic = Some((Resampler::new(m.rate), m)).map(|(r, m)| (m, r));
                }
                Err(e) => self.trouble = e,
            }
        }
        if self.mic.is_some() {
            if self.raw.iter().any(|x| *x != 0.0) {
                self.dead = now;
                self.trouble.clear();
            } else if now - self.dead > 3000.0 {
                // What systems do that forbid it without saying so.
                self.trouble = "The microphone gives no sound at all. It may be switched off, or the computer's settings for privacy may keep the game from using it.".into();
            }
        }
    }
}

#[allow(dead_code)]
const _: () = assert!(RATE == 48_000 && SEATS as usize + 1 <= crate::mixer::MAX_LIVE);
