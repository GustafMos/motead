//! The part that makes sound. Once per tick the game hands over a [`Frame`]: every voice and bus
//! as it should be now. The mixer compares it with what it plays, starts what is new, fades what
//! is gone and glides the rest. So a rewound or reloaded game needs no special messages, and a
//! lost frame does no harm. Rendering allocates nothing and takes no locks.

use crate::clip::{Clip, BLOCK};
use crate::fx::{Limiter, LowPass, Reverb, Stereo, CHUNK, Room, Wear, Worn};
use crate::voice::live::Live;
use std::sync::{Arc, OnceLock};

pub const MAX_VOICES: usize = 256;
/// Buses including `Master`.
pub const MAX_BUSES: usize = 32;
/// Sounds that come in while they are played, such as other people talking.
pub const MAX_LIVE: usize = 20;

#[derive(Clone)]
pub struct VoiceState {
    /// Grows with every start, so the mixer can tell a new sound from one it already finished.
    pub id: u64,
    pub clip: Arc<Clip>,
    /// Where it started and where it is now, in frames of the clip.
    pub from: f64,
    pub pos: f64,
    /// Went through the loop point at least once.
    pub wrapped: bool,
    pub looping: bool,
    /// Paused: silent and not moving.
    pub held: bool,
    /// Over for the game; the mixer may still be playing its last moments.
    pub ended: bool,
    /// Frames of the clip per second.
    pub speed: f64,
    pub gains: [f32; 2],
    /// Low pass in hertz for sounds behind the listener; 0 is off.
    pub muffle: f32,
    pub bus: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BusState {
    pub gain: f32,
    /// Index of the bus it feeds; always a later one.
    pub send: usize,
    pub low_pass: f32,
    pub reverb: f32,
    pub wear: Wear,
}

/// Sound at [`crate::voice::live::RATE`] that is written while it is played. Neither pausing nor suspending holds it.
#[derive(Clone)]
pub struct LiveState {
    pub live: Arc<Live>,
    pub bus: usize,
}

#[derive(Clone, Default)]
pub struct Frame {
    /// Changes when the game jumped in time.
    pub epoch: u64,
    /// Seconds over which volumes glide: the length of a tick.
    pub ramp: f32,
    /// The game stands still; hold every voice.
    pub suspended: bool,
    pub voices: Vec<VoiceState>,
    pub lives: Vec<LiveState>,
    /// In processing order; the last one is `Master`.
    pub buses: Vec<BusState>,
    /// The one room that the reverb of all buses sounds in.
    pub room: Room,
}

/// A value that glides to its target in a straight line.
#[derive(Clone, Copy)]
struct Glide {
    now: f32,
    to: f32,
    step: f32,
}
impl Glide {
    fn at(x: f32) -> Self {
        Glide { now: x, to: x, step: 0.0 }
    }
    fn go(&mut self, to: f32, frames: f32) {
        if to != self.to {
            self.to = to;
            self.step = (to - self.now) / frames.max(1.0);
        }
    }
    fn next(&mut self) -> f32 {
        let x = self.now;
        if self.now != self.to {
            self.now += self.step;
            if (self.step > 0.0) == (self.now > self.to) {
                self.now = self.to;
            }
        }
        x
    }
}

struct Voice {
    s: VoiceState,
    pos: f64,
    speed: f64,
    gains: [Glide; 2],
    /// Samples until it starts. Chunks are made ahead, so every start waits the same 64 samples
    /// instead of 0 to 64, which keeps the distance between sounds exact.
    wait: usize,
    /// Fades for starting, pausing and stopping.
    fade: Glide,
    dying: bool,
    game_wrapped: bool,
    low: [f32; 2],
    seen: bool,
}

struct Living {
    s: LiveState,
    pos: f64,
    /// Fades in when sound comes, and out where it ends.
    level: f32,
}

struct Bus {
    state: BusState,
    gain: Glide,
    low_pass: LowPass,
    /// Made when a bus is first worn.
    worn: Option<Box<Worn>>,
    peak: f32,
    energy: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meters {
    pub frames: u64,
    /// Peak and mean square of each bus, after its volume.
    pub buses: Vec<(f32, f32)>,
    /// Master peak before the limiter; above 1 it would have clipped.
    pub raw_peak: f32,
    /// Lowest limiter gain; 1 means it had nothing to do.
    pub limiter: f32,
    /// Voices that waited for undecoded sound.
    pub underruns: u32,
}

pub struct Mixer {
    rate: f32,
    epoch: Option<u64>,
    last_id: u64,
    suspended: bool,
    voices: Vec<Voice>,
    lives: Vec<Living>,
    buses: Vec<Bus>,
    mix: Vec<Stereo>,
    reverb: Reverb,
    limiter: Limiter,
    /// Finished chunk and how much of it was handed out.
    out: Stereo,
    used: usize,
    scratch: Vec<f32>,
    frames: u64,
    raw_peak: f32,
    limited: f32,
    underruns: u32,
}

/// Fastest playback in clip frames per output frame.
const MAX_STEP: f64 = 120.0;

impl Mixer {
    pub fn new(rate: u32) -> Self {
        sinc();
        let rate = rate.clamp(4_000, 768_000) as f32;
        Mixer {
            rate,
            epoch: None,
            last_id: 0,
            suspended: false,
            voices: Vec::with_capacity(MAX_VOICES * 2),
            lives: Vec::with_capacity(MAX_LIVE),
            buses: (0..MAX_BUSES)
                .map(|_| Bus { state: BusState { gain: 1.0, send: 0, low_pass: 0.0, reverb: 0.0, wear: Wear::default() }, gain: Glide::at(1.0), low_pass: LowPass::new(), worn: None, peak: 0.0, energy: 0.0 })
                .collect(),
            mix: vec![[[0.0; CHUNK]; 2]; MAX_BUSES],
            reverb: Reverb::new(rate),
            limiter: Limiter::new(),
            out: [[0.0; CHUNK]; 2],
            used: CHUNK,
            scratch: vec![0.0; 2 * ((CHUNK as f64 * MAX_STEP) as usize + TAPS + 8)],
            frames: 0,
            raw_peak: 0.0,
            limited: 1.0,
            underruns: 0,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// Take over the state of the game.
    pub fn sync(&mut self, f: &Frame) {
        let jump = self.epoch != Some(f.epoch);
        let fresh = self.epoch.is_none();
        self.epoch = Some(f.epoch);
        self.suspended = f.suspended;
        let ramp = f.ramp * self.rate;
        self.reverb.set(f.room);
        let bus_count = f.buses.len().min(MAX_BUSES);
        for (b, s) in self.buses.iter_mut().zip(&f.buses) {
            b.state = *s;
            if fresh {
                b.gain = Glide::at(s.gain);
            } else {
                b.gain.go(s.gain, ramp);
            }
        }
        self.mix.truncate(bus_count.max(1));
        while self.mix.len() < bus_count {
            self.mix.push([[0.0; CHUNK]; 2]); // Within the capacity reserved by `new`.
        }

        self.lives.retain(|l| f.lives.iter().any(|s| Arc::ptr_eq(&s.live, &l.s.live)));
        for s in f.lives.iter().take(MAX_LIVE) {
            if let Some(l) = self.lives.iter_mut().find(|l| Arc::ptr_eq(&s.live, &l.s.live)) {
                l.s.bus = s.bus;
            } else if self.lives.len() < self.lives.capacity() {
                self.lives.push(Living { pos: s.live.written() as f64, level: 0.0, s: s.clone() });
            }
        }

        self.voices.iter_mut().for_each(|v| v.seen = v.dying);
        for s in f.voices.iter().take(MAX_VOICES) {
            if let Some(v) = self.voices.iter_mut().find(|v| v.s.id == s.id && !v.dying) {
                let clip_changed = !Arc::ptr_eq(&v.s.clip, &s.clip);
                let far = (v.pos - s.pos).abs() > 0.05 * s.clip.info.rate as f64 || v.s.wrapped != s.wrapped;
                if !(jump && far) && !clip_changed {
                    v.seen = true;
                    let wrapped = v.s.wrapped;
                    v.s.clone_from(s);
                    v.s.wrapped = wrapped;
                    v.game_wrapped = s.wrapped;
                    v.gains[0].go(s.gains[0], ramp);
                    v.gains[1].go(s.gains[1], ramp);
                    continue;
                }
            } else if !jump && s.id <= self.last_id {
                continue; // Played to its end already.
            }
            if (jump && s.ended) || self.voices.len() == self.voices.capacity() {
                continue;
            }
            let pos = if jump || s.id <= self.last_id { s.pos } else { s.from };
            let speed = s.speed.min(MAX_STEP * self.rate as f64);
            let mut s = s.clone();
            s.wrapped &= pos == s.pos;
            // Starting at zero needs only a touch of fade; starting inside a sound needs more.
            let frames = self.rate * if pos == 0.0 { 0.0005 } else { 0.005 };
            let mut fade = Glide::at(0.0);
            fade.go(1.0, frames);
            let wait = self.used;
            let pos = pos - wait as f64 * speed / self.rate as f64;
            self.voices.push(Voice { pos, wait, speed, gains: s.gains.map(Glide::at), fade, dying: false, game_wrapped: s.wrapped, low: [0.0; 2], seen: true, s });
        }
        self.last_id = f.voices.iter().map(|v| v.id).fold(if jump { 0 } else { self.last_id }, u64::max);
        for v in self.voices.iter_mut().filter(|v| !v.seen) {
            v.dying = true;
        }
    }

    /// Render stereo sound. Works for any length.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        let mut at = 0;
        while at < n {
            if self.used == CHUNK {
                self.chunk();
                self.used = 0;
            }
            let m = (CHUNK - self.used).min(n - at);
            left[at..at + m].copy_from_slice(&self.out[0][self.used..self.used + m]);
            right[at..at + m].copy_from_slice(&self.out[1][self.used..self.used + m]);
            self.used += m;
            at += m;
        }
    }

    fn chunk(&mut self) {
        self.mix.iter_mut().for_each(|b| *b = [[0.0; CHUNK]; 2]);
        let count = self.mix.len();
        for v in &mut self.voices {
            let bus = v.s.bus.min(count - 1);
            self.underruns += v.mix(&mut self.mix[bus], &mut self.scratch, self.rate, self.suspended);
        }
        self.voices.retain(|v| !v.finished());
        for l in &mut self.lives {
            l.mix(&mut self.mix[l.s.bus.min(count - 1)], self.rate);
        }

        let mut wet = [[0.0; CHUNK]; 2];
        let master = count - 1;
        // The reverb is fed past the buses in between, so their volumes are applied here.
        let mut onward = [1.0f32; MAX_BUSES];
        for i in (0..master).rev() {
            let to = self.buses[i].state.send.clamp(i + 1, master);
            if to < master {
                onward[i] = onward[to] * self.buses[to].gain.now;
            }
        }
        for i in 0..count {
            let (head, tail) = self.mix.split_at_mut(i + 1);
            let buf = &mut head[i];
            let b = &mut self.buses[i];
            if i == master {
                add(&mut wet, buf, b.state.reverb);
                self.reverb.run(&wet, buf);
            }
            if b.state.wear != Wear::default() {
                b.worn.get_or_insert_default().run(buf, b.state.wear, self.rate);
            }
            b.low_pass.run(buf, b.state.low_pass, self.rate);
            let mut level = [0.0; CHUNK];
            level.iter_mut().for_each(|g| *g = b.gain.next());
            for ch in buf.iter_mut() {
                ch.iter_mut().zip(&level).for_each(|(x, g)| *x *= g);
            }
            let (peak, sum) = buf.iter().flatten().fold((0.0f32, 0.0f32), |(p, s), x| (p.max(x.abs()), s + x * x));
            b.peak = b.peak.max(peak);
            b.energy += sum as f64 / 2.0;
            if i < master {
                add(&mut wet, buf, b.state.reverb * onward[i]);
                add(&mut tail[b.state.send.clamp(i + 1, master) - i - 1], buf, 1.0);
            }
        }
        self.out = self.mix[master];
        self.raw_peak = self.raw_peak.max(self.out.iter().flatten().fold(0.0, |m, x| m.max(x.abs())));
        self.limited = self.limited.min(self.limiter.run(&mut self.out, self.rate));
        self.frames += CHUNK as u64;
    }

    /// Levels since the last call.
    pub fn take_meters(&mut self) -> Meters {
        let n = self.frames.max(1) as f64;
        let m = Meters {
            frames: self.frames,
            buses: self.buses[..self.mix.len()].iter().map(|b| (b.peak, (b.energy / n) as f32)).collect(),
            raw_peak: self.raw_peak,
            limiter: self.limited,
            underruns: self.underruns,
        };
        self.buses.iter_mut().for_each(|b| (b.peak, b.energy) = (0.0, 0.0));
        (self.frames, self.raw_peak, self.limited, self.underruns) = (0, 0.0, 1.0, 0);
        m
    }

    /// Voices sounding now, including those fading out.
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }
}

fn add(to: &mut Stereo, from: &Stereo, gain: f32) {
    if gain != 0.0 {
        to.iter_mut().flatten().zip(from.iter().flatten()).for_each(|(a, b)| *a += b * gain);
    }
}

impl Living {
    fn mix(&mut self, bus: &mut Stereo, rate: f32) {
        let step = crate::voice::live::RATE as f64 / rate as f64;
        let end = self.s.live.written() as f64;
        if end - self.pos > crate::voice::live::ROOM as f64 / 2.0 {
            self.pos = end; // Nobody listened for long.
        }
        const MOST: usize = 256;
        let mut done = 0;
        while done < CHUNK {
            // Low rates need more samples than fit at once.
            let n = (((MOST - TAPS - 2) as f64 / step) as usize).clamp(1, CHUNK - done);
            let mut w = [0.0; MOST];
            let first = self.pos.floor();
            self.s.live.copy(first as i64 - (TAPS / 2 - 1) as i64, &mut w);
            for i in done..done + n {
                let more = self.pos < end;
                self.level = if more { (self.level + 0.01).min(1.0) } else { 0.0 };
                if more {
                    let x = if step == 1.0 { w[(self.pos - first) as usize + TAPS / 2 - 1] } else { between(&w, self.pos - first, step) } * self.level;
                    bus[0][i] += x;
                    bus[1][i] += x;
                    self.pos += step;
                }
            }
            done += n;
        }
        self.s.live.done(self.pos.min(end) as u64);
    }
}

impl Voice {
    fn over(&self) -> bool {
        !self.s.looping && self.pos >= self.s.clip.info.frames as f64
    }
    fn finished(&self) -> bool {
        self.over() || (self.dying && self.fade.now == 0.0)
    }

    /// Add one chunk to a bus. Returns 1 when samples were missing.
    fn mix(&mut self, bus: &mut Stereo, scratch: &mut [f32], rate: f32, suspended: bool) -> u32 {
        let on = !(self.dying || self.s.held || suspended);
        if on != (self.fade.to == 1.0) {
            self.fade.go(on as u32 as f32, rate * 0.008);
        }
        if !on && self.fade.now == 0.0 {
            // Back to where the game stopped it, or every pause would shift the sound a little.
            (self.pos, self.s.wrapped) = (self.s.pos, self.game_wrapped);
            return 0;
        }
        let info = self.s.clip.info;
        let target = self.s.speed.min(MAX_STEP * rate as f64);
        if self.speed != target {
            // Pitch follows within about one tick.
            self.speed += (target - self.speed) * (CHUNK as f64 / (0.006 * rate as f64)).min(1.0);
            if (self.speed / target - 1.0).abs() < 1e-5 {
                self.speed = target;
            }
        }
        let step = self.speed / rate as f64;
        let pos = self.pos;
        let mut missing = false;
        let audible = self.gains.iter().any(|g| g.now != 0.0 || g.to != 0.0);
        if audible {
            let mut level = [0.0; CHUNK];
            for x in &mut level {
                if self.wait > 0 {
                    self.wait -= 1;
                } else {
                    *x = self.fade.next();
                }
            }
            if !self.s.looping {
                // A file cut off in the middle of a wave must not click.
                let left = |i: usize| ((info.frames as f64 - pos - i as f64 * step) / (step * 48.0)) as f32;
                if left(CHUNK) < 1.0 {
                    level.iter_mut().enumerate().for_each(|(i, x)| *x *= left(i).clamp(0.0, 1.0));
                }
            }
            let channels = self.s.clip.channels;
            let mut wave = [[0.0; CHUNK]; 2];
            missing = !self.resample(pos, step, scratch, &mut wave[..channels]);
            if self.s.muffle > 0.0 {
                let k = 1.0 - (-std::f32::consts::TAU * self.s.muffle / rate).exp();
                for (ch, low) in wave.iter_mut().zip(&mut self.low).take(channels) {
                    for x in ch {
                        *low += k * (*x - *low);
                        *x = *low;
                    }
                }
            }
            for (c, g) in self.gains.iter_mut().enumerate() {
                let w = &wave[c.min(channels - 1)];
                if g.now == g.to {
                    let g = g.now;
                    (0..CHUNK).for_each(|i| bus[c][i] += w[i] * g * level[i]);
                } else {
                    (0..CHUNK).for_each(|i| bus[c][i] += w[i] * g.next() * level[i]);
                }
            }
        } else {
            (0..CHUNK).for_each(|_| {
                self.fade.next();
            });
        }
        self.pos += step * CHUNK as f64;
        if self.s.looping {
            let (start, end) = (info.loop_start as f64, info.loop_end as f64);
            if self.pos >= end {
                self.pos = start + (self.pos - end) % (end - start);
                self.s.wrapped = true;
            }
        }
        missing as u32
    }

    /// The clip's channels at a new speed. False when some samples were not decoded yet.
    fn resample(&self, pos: f64, step: f64, scratch: &mut [f32], out: &mut [[f32; CHUNK]]) -> bool {
        let first = pos.floor();
        let frac = pos - first;
        let mut complete = true;
        if step == 1.0 && frac == 0.0 {
            for (c, o) in out.iter_mut().enumerate() {
                complete &= self.gather(c, first as i64, o);
            }
            return complete;
        }
        const BEFORE: usize = TAPS / 2 - 1;
        let need = (frac + step * CHUNK as f64) as usize + TAPS + 1;
        let (one, two) = scratch.split_at_mut(need);
        let mut windows = [one, &mut two[..need]];
        for (c, w) in windows.iter_mut().enumerate().take(out.len()) {
            complete &= self.gather(c, first as i64 - BEFORE as i64, w);
        }
        let table = &sinc()[CUTOFFS.iter().position(|c| *c * step <= 1.0).unwrap_or(CUTOFFS.len() - 1)];
        for i in 0..CHUNK {
            let p = frac + step * i as f64;
            let at = p as usize;
            let phase = (p - at as f64) * PHASES as f64;
            let (a, t) = (phase as usize, (phase - phase as usize as f64) as f32);
            let (c0, c1) = (&table[a], &table[a + 1]);
            let mut taps = [0.0f32; TAPS];
            for k in 0..TAPS {
                taps[k] = c0[k] + (c1[k] - c0[k]) * t;
            }
            for (w, o) in windows.iter().zip(out.iter_mut()) {
                let w: &[f32; TAPS] = w[at..at + TAPS].try_into().unwrap();
                let mut sum = [0.0f32; 4];
                for k in 0..TAPS / 4 {
                    for j in 0..4 {
                        sum[j] += w[k * 4 + j] * taps[k * 4 + j];
                    }
                }
                o[i] = sum[0] + sum[1] + sum[2] + sum[3];
            }
        }
        complete
    }

    /// Copy clip frames from `start` on, following the loop. Notes that ring past the loop end
    /// are added to the start of the next round.
    fn gather(&self, channel: usize, start: i64, out: &mut [f32]) -> bool {
        let (clip, looping) = (&*self.s.clip, self.s.looping);
        let (frames, from, to) = (clip.info.frames as i64, clip.info.loop_start as i64, clip.info.loop_end as i64);
        let round = to - from;
        let ring = (frames - to).min(round);
        let mut complete = true;
        let mut at = 0;
        while at < out.len() {
            let (mut i, mut wrapped) = (start + at as i64, self.s.wrapped);
            if looping && i >= to {
                (i, wrapped) = (from + (i - from) % round, true);
            } else if looping && wrapped && i < from {
                i += round;
            }
            let left = out.len() - at;
            if i < 0 {
                let n = left.min(-i as usize);
                out[at..at + n].fill(0.0);
                at += n;
                continue;
            }
            let end = if looping { to } else { frames };
            if i >= end {
                out[at..].fill(0.0);
                break;
            }
            let n = left.min((end - i) as usize);
            let part = &mut out[at..at + n];
            complete &= copy(clip, channel, i as usize, part, false);
            if wrapped && i >= from && i - from < ring {
                let m = n.min((ring - (i - from)) as usize);
                complete &= copy(clip, channel, (to + i - from) as usize, &mut part[..m], true);
            }
            at += n;
        }
        complete
    }
}

fn copy(clip: &Clip, channel: usize, mut from: usize, mut out: &mut [f32], add: bool) -> bool {
    let mut complete = true;
    while !out.is_empty() {
        let (block, at) = (from / BLOCK, from % BLOCK);
        let n = out.len().min(BLOCK - at);
        let (now, later) = out.split_at_mut(n);
        match clip.block(block, channel) {
            Some(b) if add => now.iter_mut().zip(&b[at..at + n]).for_each(|(o, s)| *o += *s as f32 * (1.0 / 32768.0)),
            Some(b) => now.iter_mut().zip(&b[at..at + n]).for_each(|(o, s)| *o = *s as f32 * (1.0 / 32768.0)),
            None => {
                complete = false;
                if !add {
                    now.fill(0.0);
                }
            }
        }
        from += n;
        out = later;
    }
    complete
}

/// Left and right gain for a place from -1 to 1, with equal power and 1 in the middle.
pub fn pan_gains(pan: f32) -> [f32; 2] {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    if pan == 0.0 {
        return [1.0; 2];
    }
    [libm::cosf(a) * std::f32::consts::SQRT_2, libm::sinf(a) * std::f32::consts::SQRT_2]
}

pub(crate) const TAPS: usize = 16;
const PHASES: usize = 128;

/// One sample between those of `w`, 8 samples after `at`. `step` is how far apart such samples are taken.
pub(crate) fn between(w: &[f32], at: f64, step: f64) -> f32 {
    let table = &sinc()[CUTOFFS.iter().position(|c| *c * step <= 1.0).unwrap_or(CUTOFFS.len() - 1)];
    let phase = at.fract() * PHASES as f64;
    let (a, t) = (phase as usize, phase.fract() as f32);
    let w = &w[at as usize..];
    (0..TAPS).map(|k| w[k] * (table[a][k] + (table[a + 1][k] - table[a][k]) * t)).sum()
}
/// Bandwidths of the resampling filters; faster playback needs a narrower one.
const CUTOFFS: [f64; 7] = [1.0, 0.8, 0.63, 0.5, 0.35, 0.25, 0.12];
type SincTable = Vec<[f32; TAPS]>;

/// Windowed sinc filters by bandwidth and sub-sample position.
fn sinc() -> &'static [SincTable; 7] {
    static TABLES: OnceLock<[SincTable; 7]> = OnceLock::new();
    TABLES.get_or_init(|| {
        CUTOFFS.map(|c| {
            (0..=PHASES)
                .map(|p| {
                    let mut row = [0.0f64; TAPS];
                    for (k, r) in row.iter_mut().enumerate() {
                        let x = k as f64 - (TAPS / 2 - 1) as f64 - p as f64 / PHASES as f64;
                        // At full bandwidth, whole positions return the original samples.
                        let y = std::f64::consts::PI * c * x;
                        *r = if x.abs() < 1e-9 { 1.0 } else { libm::sin(y) / y } * kaiser(x / (TAPS / 2) as f64, 7.0);
                    }
                    let sum: f64 = row.iter().sum();
                    row.map(|r| (r / sum) as f32)
                })
                .collect()
        })
    })
}

/// Kaiser window at `x` from -1 to 1.
pub(crate) fn kaiser(x: f64, beta: f64) -> f64 {
    let i0 = |x: f64| (1..32).fold((1.0, 1.0), |(s, t), k| { let t = t * (x / 2.0 / k as f64) * (x / 2.0 / k as f64); (s + t, t) }).0;
    if x.abs() >= 1.0 { 0.0 } else { i0(beta * (1.0 - x * x).sqrt()) / i0(beta) }
}
