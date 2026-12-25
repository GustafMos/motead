//! From the sound of a microphone to packets, and back to sound on another computer, however the packets come:
//! late, twice, in the wrong order or not at all. Nothing here knows of devices, threads or networks.
//!
//! A packet holds 20 ms: `kind, seat, number (2 bytes), flags, length of the piece before, that piece, this piece`.
//! Every packet repeats the piece before it, so that single losses are not heard. That costs little, because a piece
//! has about 60 bytes, no more than what the network itself adds to each packet.

use kodecs_opus::{Application, Decoder, Encoder, Error, Mapping, Signal};
use std::collections::{BTreeMap, VecDeque};

pub use super::live::RATE;
/// Samples of one piece: 20 ms.
pub const FRAME: usize = 960;
pub type Piece = [f32; FRAME];

/// First byte of a packet with speech.
pub const SPEECH: u8 = 1;
/// First byte of a sign that somebody has voice chat on.
pub const PRESENT: u8 = 2;
/// Nothing longer is sent or taken.
pub const MOST: usize = 1000;
const HEAD: usize = 6;

const FIRST: u8 = 1;
const LAST: u8 = 2;

const BITS_PER_SECOND: u32 = 24_000;
/// Speech goes on for this many pieces after the key was let go, since people let go too early.
const AFTER_KEY: u32 = 8;
/// ... and after it got quiet, when quiet moments are left out.
const AFTER_SOUND: u32 = 25;
/// Loudness that all voices are brought to, in decibels, and how far they are changed for it.
const WANTED: f32 = -20.0;
const GAIN: (f32, f32) = (-12.0, 20.0);

fn loudness(p: &[f32]) -> f32 {
    10.0 * (p.iter().map(|x| x * x).sum::<f32>() / p.len().max(1) as f32 + 1e-10).log10()
}

/// The speaking side.
pub struct Mouth {
    encoder: Encoder,
    /// Samples that do not fill a piece yet.
    rest: Vec<f32>,
    /// Counts pieces of time, also silent ones, so that the other side can tell a pause from a late packet.
    number: u16,
    before: Vec<u8>,
    /// Pieces that are still sent; 0 while nothing is.
    left: u32,
    /// The piece before the first word, so that its beginning is not cut off.
    early: Box<Piece>,
    low: [f32; 2],
    gain: f32,
    /// Loudness of the room when nobody speaks.
    floor: f32,
    /// Loudest recent piece as it came from the microphone, in decibels.
    pub loud: f32,
}

impl Mouth {
    pub fn new() -> Result<Mouth, Error> {
        let mut encoder = Encoder::new(RATE, 1, Application::Voip)?;
        encoder.set_bitrate(BITS_PER_SECOND)?;
        encoder.set_signal(Signal::Voice)?;
        Ok(Mouth { encoder, rest: vec![], number: 0, before: vec![], left: 0, early: Box::new([0.0; FRAME]), low: [0.0; 2], gain: 0.0, floor: -50.0, loud: -100.0 })
    }

    /// Whether anything is being sent.
    pub fn speaking(&self) -> bool {
        self.left > 0
    }

    /// Take in sound. `open`: the player wants to be heard; `only_sound`: and then only when there is something to hear.
    pub fn hear(&mut self, samples: &[f32], open: bool, only_sound: bool, out: &mut Vec<Vec<u8>>) {
        self.rest.extend_from_slice(samples);
        let mut at = 0;
        while self.rest.len() - at >= FRAME {
            let mut p: Piece = self.rest[at..at + FRAME].try_into().unwrap();
            at += FRAME;
            self.piece(&mut p, open, only_sound, out);
        }
        self.rest.drain(..at);
    }

    fn piece(&mut self, p: &mut Piece, open: bool, only_sound: bool, out: &mut Vec<Vec<u8>>) {
        self.number = self.number.wrapping_add(1);
        // Hum of the mains and blows against the table are below 80 Hz.
        let k = 1.0 - (-std::f32::consts::TAU * 80.0 / RATE as f32).exp();
        for x in p.iter_mut() {
            let mut y = if x.is_finite() { x.clamp(-4.0, 4.0) } else { 0.0 };
            for l in &mut self.low {
                *l += k * (y - *l);
                y -= *l;
            }
            *x = y;
        }
        let loud = loudness(p);
        self.loud = loud.max(self.loud - 1.5);
        self.floor = if loud < self.floor { loud.max(-75.0) } else { (self.floor + 0.02).min(-35.0) };
        let sound = loud > (self.floor + 10.0).max(-55.0);
        if sound {
            let to = (WANTED - loud).clamp(GAIN.0, GAIN.1);
            // Down quickly, up slowly, and never up for the breath between words.
            self.gain += (to - self.gain).clamp(-0.6, 0.08);
        }
        let g = 10f32.powf(self.gain / 20.0);
        for x in p.iter_mut() {
            let y = *x * g;
            // Bends towards 1 instead of being cut off there.
            *x = if y.abs() > 0.7 { y.signum() * (0.7 + 0.3 * ((y.abs() - 0.7) / 0.3).tanh()) } else { y };
        }

        let was = self.left;
        if open && (sound || !only_sound) {
            self.left = if only_sound { AFTER_SOUND } else { AFTER_KEY };
        } else if !open {
            self.left = self.left.min(AFTER_KEY).saturating_sub(1);
        } else {
            self.left = self.left.saturating_sub(1);
        }
        if was == 0 && self.left > 0 {
            let _ = self.encoder.reset();
            self.before.clear();
            if only_sound {
                let early = *self.early;
                self.number = self.number.wrapping_add(1);
                self.send(&early, FIRST, self.number.wrapping_sub(1), out);
                self.send(p, 0, self.number, out);
            } else {
                self.send(p, FIRST, self.number, out);
            }
        } else if was > 0 {
            let last = self.left == 0;
            if last {
                p.iter_mut().enumerate().for_each(|(i, x)| *x *= 1.0 - i as f32 / FRAME as f32);
            }
            self.send(p, if last { LAST } else { 0 }, self.number, out);
        }
        *self.early = *p;
    }

    fn send(&mut self, p: &Piece, flags: u8, number: u16, out: &mut Vec<Vec<u8>>) {
        let mut b = [0; 1276];
        let Ok(n) = self.encoder.encode_float(p, &mut b) else { return };
        let before = if self.before.len() <= 255 { &self.before[..] } else { &[] };
        let mut packet = vec![SPEECH, 0, number as u8, (number >> 8) as u8, flags, before.len() as u8];
        packet.extend(before);
        packet.extend(&b[..n]);
        self.before = b[..n].to_vec();
        if packet.len() <= MOST {
            out.push(packet);
        }
    }
}

struct Come {
    data: Vec<u8>,
    first: bool,
    last: bool,
}

/// Longest wait before somebody is heard, in pieces: 300 ms.
const LONGEST: usize = 15;
/// More than this many pieces in store are old news.
const STORE: u64 = 60;

/// The hearing side of one other player.
pub struct Ear {
    decoder: Decoder,
    store: BTreeMap<u64, Come>,
    /// The piece to be played next, and the newest that came.
    next: u64,
    newest: u64,
    playing: bool,
    /// When the first piece came of what is waiting to be played.
    since: f64,
    heard: f64,
    /// When each recent piece came, and how late that was by the clock of the speaker.
    late: VecDeque<(f64, f64)>,
    /// Pieces that are made up in a row, because nothing came.
    made_up: usize,
    /// Pieces in a row with more in store than needed.
    ample: u32,
    pub lost: u64,
}

impl Ear {
    pub fn new() -> Result<Ear, Error> {
        Ok(Ear { decoder: Decoder::new(RATE, &Mapping::family0(1)?)?, store: BTreeMap::new(), next: 0, newest: 0, playing: false, since: 0.0, heard: f64::MIN, late: VecDeque::new(), made_up: 0, ample: 0, lost: 0 })
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Take a packet of speech. False when it is damaged. `now` in milliseconds.
    pub fn take(&mut self, b: &[u8], now: f64) -> bool {
        if b.len() <= HEAD || b.len() > MOST || b[0] != SPEECH || b.len() <= HEAD + b[5] as usize {
            return false;
        }
        let (short, flags, cut) = (u16::from_le_bytes([b[2], b[3]]), b[4], HEAD + b[5] as usize);
        let near = short.wrapping_sub(self.newest as u16) as i16 as i64;
        let number = if self.heard == f64::MIN || now - self.heard > 5000.0 || near.abs() > 500 {
            // Somebody new, or after a long pause: the numbers say nothing about what was before.
            self.store.clear();
            self.late.clear();
            self.playing = false;
            self.next = 0;
            self.newest = 0;
            65536 * 2 + short as u64
        } else {
            (self.newest as i64 + near) as u64
        };
        self.heard = now;
        self.late.push_back((now, now - number as f64 * 20.0));
        while self.late.front().is_some_and(|l| now - l.0 > 4000.0) {
            self.late.pop_front();
        }
        if self.store.is_empty() && !self.playing {
            self.since = now;
        }
        self.newest = self.newest.max(number);
        if number >= self.next {
            self.store.entry(number).or_insert(Come { data: b[cut..].to_vec(), first: flags & FIRST != 0, last: flags & LAST != 0 });
        }
        if cut > HEAD && number > self.next {
            self.store.entry(number - 1).or_insert(Come { data: b[HEAD..cut].to_vec(), first: false, last: false });
        }
        // After a long hold-up everything comes at once. What is seconds old would only be in the way.
        while self.store.len() as u64 > STORE {
            self.store.pop_first();
            self.next = self.store.first_key_value().map_or(self.next, |f| *f.0);
        }
        true
    }

    /// How many pieces to keep in store, by how unevenly they came lately.
    pub fn wanted(&self) -> usize {
        let mut l: Vec<f64> = self.late.iter().map(|l| l.1).collect();
        l.sort_by(f64::total_cmp);
        let Some(best) = l.first() else { return 2 };
        let most = l[((l.len() - 1) as f64 * 0.97) as usize];
        (((most - best) / 20.0).ceil() as usize + 1).clamp(2, LONGEST)
    }

    /// The next 20 ms; false when there is nothing to hear.
    pub fn next(&mut self, now: f64, out: &mut Piece) -> bool {
        let Some(first) = self.store.first_key_value().map(|f| *f.0) else {
            if !self.playing {
                return false;
            }
            // It may only be late: the same piece is waited for, which gives the next ones more time.
            self.made_up += 1;
            if self.made_up > 3 {
                (self.playing, self.made_up) = (false, 0);
                return false;
            }
            self.decode(&[], out);
            if self.made_up == 3 {
                fade(out);
            }
            return true;
        };
        let wanted = self.wanted();
        let ready = (self.newest + 1).saturating_sub(first) as usize;
        if !self.playing {
            let whole = self.store.values().any(|c| c.last);
            if ready < wanted && now - self.since < wanted as f64 * 20.0 && !whole {
                return false;
            }
            (self.playing, self.next, self.ample) = (true, first, 0);
        }
        self.made_up = 0;
        let ready = (self.newest + 1).saturating_sub(self.next) as usize;
        self.ample = if ready > wanted + 2 { self.ample + 1 } else { 0 };
        if self.ample > 25 || ready > wanted + 10 {
            // Too far behind: two pieces are played in the time of one, one turning into the other.
            self.ample = self.ample.saturating_sub(5);
            let mut second = [0.0; FRAME];
            self.piece(out);
            if self.playing {
                self.piece(&mut second);
                for (i, (a, b)) in out.iter_mut().zip(&second).enumerate() {
                    let t = i as f32 / FRAME as f32;
                    *a = *a * (1.0 - t) + b * t;
                }
            }
            return true;
        }
        self.piece(out);
        true
    }

    fn piece(&mut self, out: &mut Piece) {
        let come = self.store.remove(&self.next);
        self.next += 1;
        match come {
            Some(c) => {
                if c.first {
                    let _ = self.decoder.reset();
                }
                self.decode(&c.data, out);
                if c.last {
                    self.playing = false;
                }
            }
            None => {
                self.lost += 1;
                self.decode(&[], out);
            }
        }
    }

    fn decode(&mut self, data: &[u8], out: &mut Piece) {
        // Whoever sends pieces of another length sends nothing that this engine made.
        if self.decoder.decode_float(data, out) != Ok(FRAME) {
            out.fill(0.0);
        }
        out.iter_mut().for_each(|x| *x = if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 });
    }
}

fn fade(p: &mut Piece) {
    p.iter_mut().enumerate().for_each(|(i, x)| *x *= 1.0 - i as f32 / FRAME as f32);
}

/// Brings samples of any rate to [`RATE`], piece by piece.
pub struct Resampler {
    step: f64,
    pos: f64,
    rest: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32) -> Self {
        Resampler { step: from.max(1) as f64 / RATE as f64, pos: 0.0, rest: vec![0.0; crate::mixer::TAPS] }
    }
    pub fn run(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        if self.step == 1.0 {
            return out.extend_from_slice(samples);
        }
        self.rest.extend_from_slice(samples);
        while self.pos as usize + crate::mixer::TAPS <= self.rest.len() {
            out.push(crate::mixer::between(&self.rest, self.pos, self.step));
            self.pos += self.step;
        }
        let used = (self.pos as usize).min(self.rest.len());
        self.rest.drain(..used);
        self.pos -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like a voice: a tone with overtones that comes in words.
    fn voice(i: usize, level: f32) -> f32 {
        let t = i as f32 / RATE as f32;
        let word = ((t * 4.0).sin() * 3.0).clamp(0.0, 1.0);
        (1..8).map(|k| (t * 170.0 * k as f32 * std::f32::consts::TAU).sin() / k as f32).sum::<f32>() * word * level
    }
    fn packets(seconds: f32, level: f32, only_sound: bool) -> Vec<Vec<u8>> {
        let mut m = Mouth::new().unwrap();
        let sound: Vec<f32> = (0..(seconds * RATE as f32) as usize).map(|i| voice(i, level)).collect();
        let mut out = vec![];
        for c in sound.chunks(441) {
            m.hear(c, true, only_sound, &mut out);
        }
        m.hear(&[0.0; FRAME * 40], false, only_sound, &mut out);
        assert!(!m.speaking());
        out
    }
    /// Play packets that arrive at the given times; returns what is heard, and in how many pieces of it something was.
    fn play(mut arrive: Vec<(f64, Vec<u8>)>, e: &mut Ear) -> (Vec<f32>, usize) {
        arrive.sort_by(|a, b| a.0.total_cmp(&b.0));
        let end = arrive.last().unwrap().0 + 600.0;
        let (mut heard, mut n, mut i, mut t) = (vec![], 0, 0, 0.0);
        while t < end {
            while i < arrive.len() && arrive[i].0 <= t {
                assert!(e.take(&arrive[i].1, arrive[i].0));
                i += 1;
            }
            let mut p = [0.0; FRAME];
            n += e.next(t, &mut p) as usize;
            heard.extend(p);
            t += 20.0;
        }
        (heard, n)
    }

    #[test]
    fn a_voice_arrives_and_is_small() {
        let p = packets(5.0, 0.2, false);
        assert!((250..262).contains(&p.len()), "{}", p.len());
        let bytes: usize = p.iter().map(Vec::len).sum();
        println!("{} bytes in a second", bytes / 5);
        assert!(bytes / 5 < 9_000, "{} bytes in a second", bytes / 5);
        let (heard, n) = play(p.iter().enumerate().map(|(i, p)| (i as f64 * 20.0, p.clone())).collect(), &mut Ear::new().unwrap());
        assert_eq!(n, p.len());
        let level = loudness(&heard[..RATE as usize * 5]);
        assert!((-30.0..-14.0).contains(&level), "{level}");
    }

    #[test]
    fn quiet_and_loud_people_become_alike() {
        let level = |l: f32| {
            let p = packets(12.0, l, false);
            let (h, _) = play(p.into_iter().enumerate().map(|(i, p)| (i as f64 * 20.0, p)).collect(), &mut Ear::new().unwrap());
            loudness(&h[RATE as usize * 8..RATE as usize * 12])
        };
        let (quiet, loud) = (level(0.03), level(0.6));
        assert!((quiet - loud).abs() < 7.0, "{quiet} and {loud}, 26 apart before");
    }

    #[test]
    fn silence_is_not_sent_when_the_microphone_is_always_open() {
        let mut m = Mouth::new().unwrap();
        let mut out = vec![];
        let mut x = 1u32;
        let noise: Vec<f32> = (0..RATE * 4).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 16) as f32 / 65536.0 * 0.004 - 0.002 }).collect();
        m.hear(&noise, true, true, &mut out);
        out.clear();
        m.hear(&noise, true, true, &mut out);
        assert_eq!(out.len(), 0, "the noise of the room is sent");
        let words: Vec<f32> = (0..RATE as usize).map(|i| voice(i, 0.1)).collect();
        m.hear(&words, true, true, &mut out);
        assert!(out.len() > 30 && out[0][4] & FIRST != 0);
        // Nothing at all without the wish to speak.
        m.hear(&noise, false, true, &mut out);
        out.clear();
        m.hear(&words, false, false, &mut out);
        assert_eq!(out.len(), 0);
    }

    #[test]
    fn bad_connections_are_borne() {
        let p = packets(20.0, 0.2, false);
        let mut x = 7u32;
        let mut chance = || { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 16) as f64 / 65536.0 };
        // A tenth is lost, some come twice, all come unevenly and out of order.
        let mut arrive = vec![];
        for (i, p) in p.iter().enumerate() {
            if chance() > 0.1 {
                arrive.push((i as f64 * 20.0 + 40.0 + chance() * 60.0, p.clone()));
            }
            if chance() > 0.95 {
                arrive.push((i as f64 * 20.0 + 120.0, p.clone()));
            }
        }
        let mut e = Ear::new().unwrap();
        let (_, n) = play(arrive, &mut e);
        assert!(n > 960, "{n} of {}", p.len());
        assert!(e.lost < 25, "{} of {} lost for good", e.lost, p.len());
    }

    #[test]
    fn after_a_hold_up_it_catches_up() {
        let p = packets(16.0, 0.2, false);
        // Nothing for a second, then all at once: a game that was loading.
        let arrive: Vec<_> = p.iter().enumerate().map(|(i, p)| (i as f64 * 20.0, p.clone())).map(|(t, p)| (if (4000.0..5000.0).contains(&t) { 5000.0 } else { t }, p)).collect();
        let mut e = Ear::new().unwrap();
        for (t, p) in arrive.iter().take(780) {
            e.take(p, *t);
            e.next(*t, &mut [0.0; FRAME]);
        }
        let behind = e.newest + 1 - e.next;
        assert!(behind <= 5, "{behind} pieces behind ten seconds later");
    }

    #[test]
    fn hostile_packets_do_no_harm() {
        let mut e = Ear::new().unwrap();
        let mut x = 3u32;
        let mut byte = || { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 16) as u8 };
        let good = packets(1.0, 0.2, false);
        for n in 0..20_000usize {
            let mut b: Vec<u8> = if n % 2 == 0 { good[n % good.len()].clone() } else { (0..byte() as usize * 4).map(|_| byte()).collect() };
            if !b.is_empty() {
                b[0] = SPEECH;
                let i = (byte() as usize * 7) % b.len();
                b[i] = byte();
            }
            e.take(&b, n as f64);
            let mut p = [0.0; FRAME];
            e.next(n as f64, &mut p);
            assert!(p.iter().all(|x| x.abs() <= 1.0));
            assert!(e.store.len() as u64 <= STORE);
        }
        // And somebody who speaks properly is heard again.
        let (_, n) = play(good.iter().enumerate().map(|(i, p)| (30_000.0 + i as f64 * 20.0, p.clone())).collect(), &mut e);
        assert!(n >= good.len() - 1);
    }

    #[test]
    fn other_rates_become_ours() {
        for from in [16_000u32, 44_100, 96_000] {
            let mut r = Resampler::new(from);
            let mut out = vec![];
            let tone: Vec<f32> = (0..from).map(|i| (i as f32 / from as f32 * 440.0 * std::f32::consts::TAU).sin()).collect();
            tone.chunks(333).for_each(|c| r.run(c, &mut out));
            assert!((out.len() as i32 - RATE as i32).abs() < 60, "{from}: {}", out.len());
            // Not the first moment, where the tone begins out of nothing.
            let crossings = out[480..].windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!((434..=437).contains(&crossings), "{from}: {crossings}");
            assert!((loudness(&out[1000..40_000]) + 3.0).abs() < 0.2);
        }
    }
}
