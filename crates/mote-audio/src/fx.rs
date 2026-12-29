//! Effects of the mixer: bus low pass, the shared reverb and the master limiter. All work on
//! chunks of [`CHUNK`] frames and allocate only when created.

/// Frames processed at once.
pub const CHUNK: usize = 64;
pub type Stereo = [[f32; CHUNK]; 2];

/// Two-pole low pass whose frequency glides. 0 hertz turns it off.
pub struct LowPass {
    hz: f32,
    s: [[f32; 2]; 2],
}

const OPEN: f32 = 20_000.0;

impl LowPass {
    pub fn new() -> Self {
        LowPass { hz: OPEN, s: [[0.0; 2]; 2] }
    }
    pub fn run(&mut self, buf: &mut Stereo, hz: f32, rate: f32) {
        let target = if hz <= 0.0 { OPEN } else { hz.clamp(20.0, OPEN) };
        // Reaches a new frequency in about 30 ms.
        self.hz *= (target / self.hz).powf((CHUNK as f32 / rate / 0.01).min(1.0));
        if (self.hz / target - 1.0).abs() < 0.001 {
            self.hz = target;
        }
        if self.hz == OPEN {
            self.s = [[0.0; 2]; 2];
            return;
        }
        let g = (std::f32::consts::PI * (self.hz / rate).min(0.45)).tan();
        let k = std::f32::consts::SQRT_2;
        let a = 1.0 / (1.0 + g * (g + k));
        for (ch, s) in buf.iter_mut().zip(&mut self.s) {
            for x in ch.iter_mut() {
                let high = (*x - (g + k) * s[0] - s[1]) * a;
                let band = g * high + s[0];
                let low = g * band + s[1];
                *s = [g * high + band, g * band + low];
                *x = low;
            }
            s.iter_mut().filter(|s| s.abs() < 1e-15).for_each(|s| *s = 0.0);
        }
    }
}

/// What is wrong with the sound of a bus: out of tune, unsteady, catching now and then. Speed and length stay.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Wear {
    /// Out of tune by so many hundredths of a semitone.
    pub cents: f32,
    /// The pitch swings this far to both sides, `waver_hz` times a second.
    pub waver_cents: f32,
    pub waver_hz: f32,
    /// 0..1: how often the sound falters for a moment.
    pub stumble: f32,
}

const RING: usize = 4096;
/// Frames over which one reading place hands over to the other.
const HAND_OVER: u32 = 480;

/// A delay whose length drifts, which raises or lowers the pitch; when it runs out it jumps back.
pub struct Worn {
    ring: [[f32; RING]; 2],
    at: usize,
    delay: f32,
    old: f32,
    fading: u32,
    phase: f32,
    /// Frames until it is decided again whether to falter, and frames left of faltering.
    wait: u32,
    falter: u32,
    gain: f32,
    random: u32,
}

impl Default for Worn {
    fn default() -> Self {
        Worn { ring: [[0.0; RING]; 2], at: 0, delay: 1024.0, old: 1024.0, fading: 0, phase: 0.0, wait: 0, falter: 0, gain: 1.0, random: 0x2545_f491 }
    }
}

impl Worn {
    fn roll(&mut self) -> f32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        (self.random >> 8) as f32 / (1 << 24) as f32
    }

    fn read(&self, channel: usize, delay: f32) -> f32 {
        let from = self.at as f32 + RING as f32 - delay;
        let (i, t) = (from as usize, from.fract());
        self.ring[channel][i % RING] * (1.0 - t) + self.ring[channel][(i + 1) % RING] * t
    }

    pub fn run(&mut self, buf: &mut Stereo, wear: Wear, rate: f32) {
        for i in 0..CHUNK {
            if self.wait == 0 {
                self.wait = (0.3 * rate) as u32;
                if self.roll() < wear.stumble * 0.4 {
                    self.falter = (rate * (0.06 + 0.14 * self.roll())) as u32;
                }
            }
            self.wait -= 1;
            self.falter = self.falter.saturating_sub(1);
            let aim = if self.falter > 0 { 0.2 } else { 1.0 };
            self.gain += (aim - self.gain) * 0.002;
            self.phase = (self.phase + wear.waver_hz / rate).fract();
            let slip = if self.falter > 0 { -40.0 } else { 0.0 };
            let cents = wear.cents + slip + wear.waver_cents * (std::f32::consts::TAU * self.phase).sin();
            let drift = 1.0 - (cents / 1200.0).exp2();
            self.delay += drift;
            self.old = (self.old + drift).clamp(1.0, RING as f32 - 2.0);
            if self.fading == 0 && !(64.0..=2048.0).contains(&self.delay) {
                self.old = self.delay.clamp(1.0, RING as f32 - 2.0);
                self.delay += if self.delay < 64.0 { 1900.0 } else { -1900.0 };
                self.fading = HAND_OVER;
            }
            let mix = self.fading as f32 / HAND_OVER as f32;
            self.fading = self.fading.saturating_sub(1);
            for c in 0..2 {
                self.ring[c][self.at] = buf[c][i];
                let now = self.read(c, self.delay.max(1.0));
                let before = if mix > 0.0 { self.read(c, self.old) } else { 0.0 };
                buf[c][i] = (now * (1.0 - mix) + before * mix) * self.gain;
            }
            self.at = (self.at + 1) % RING;
        }
    }
}

struct Line {
    buf: Vec<f32>,
    at: usize,
}
impl Line {
    fn new(seconds: f32, rate: f32) -> Self {
        Line { buf: vec![0.0; ((seconds * rate) as usize).max(1)], at: 0 }
    }
    fn get(&self) -> f32 {
        self.buf[self.at]
    }
    fn put(&mut self, x: f32) {
        self.buf[self.at] = x;
        self.at += 1;
        if self.at == self.buf.len() {
            self.at = 0;
        }
    }
}

/// What surrounds the listener: how long sound rings, how bright, and whether it comes back as an echo.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Room {
    /// Until the ringing is 60 dB down.
    pub seconds: f32,
    /// Higher tones than this die away quickly; soft things in a room lower it.
    pub tone_hz: f32,
    /// Time until the echo comes back, up to `MAX_ECHO`.
    pub echo_seconds: f32,
    /// How loud the echo is, and how much of it comes back again; 0 is none.
    pub echo_strength: f32,
}

impl Default for Room {
    fn default() -> Self {
        Room { seconds: DECAY_SECONDS, tone_hz: 5500.0, echo_seconds: 0.0, echo_strength: 0.0 }
    }
}

/// Longest delay of the echo.
pub const MAX_ECHO: f32 = 1.0;

/// Room reverb: diffusers into eight delay lines that feed each other, and one echo.
pub struct Reverb {
    rate: f32,
    room: Room,
    echo: [Line; 2],
    /// The echo loses its high tones with every return.
    echo_damp: [f32; 2],
    pre: [Line; 2],
    diffuse: [[Line; 3]; 2],
    lines: [Line; 8],
    times: [f32; 8],
    gain: [f32; 8],
    damp: [f32; 8],
    damping: f32,
    /// Chunks since anything was heard.
    quiet: u32,
}

const DECAY_SECONDS: f32 = 1.7;

impl Reverb {
    pub fn new(rate: f32) -> Self {
        let times = [0.0297, 0.0331, 0.0371, 0.0411, 0.0437, 0.0487, 0.0533, 0.0593];
        let room = Room::default();
        let mut r = Reverb {
            rate,
            room,
            echo: [Line::new(MAX_ECHO, rate), Line::new(MAX_ECHO, rate)],
            echo_damp: [0.0; 2],
            times,
            pre: [Line::new(0.012, rate), Line::new(0.015, rate)],
            diffuse: [[0.0021, 0.0053, 0.0113], [0.0023, 0.0049, 0.0121]].map(|c| c.map(|t| Line::new(t, rate))),
            lines: times.map(|t| Line::new(t, rate)),
            gain: [0.0; 8],
            damp: [0.0; 8],
            damping: 0.0,
            quiet: u32::MAX / 2,
        };
        r.tune(room);
        r
    }

    fn tune(&mut self, room: Room) {
        self.room = room;
        self.gain = self.times.map(|t| 10f32.powf(-3.0 * t / room.seconds.max(0.05)));
        self.damping = 1.0 - (-std::f32::consts::TAU * room.tone_hz / self.rate).exp();
    }

    /// Change the room. What still rings goes on ringing in the new one.
    pub fn set(&mut self, room: Room) {
        if room != self.room {
            self.tune(room);
        }
    }

    /// Add the reverb of `input` to `out`.
    pub fn run(&mut self, input: &Stereo, out: &mut Stereo) {
        // An echo may be silent in between for as long as it takes to come back.
        let rest = 400 + (MAX_ECHO * self.rate) as u32 / CHUNK as u32;
        if input.iter().flatten().any(|x| x.abs() > 1e-7) {
            self.quiet = 0;
        } else if self.quiet > rest {
            return;
        }
        let mut peak = 0.0f32;
        let strength = self.room.echo_strength.min(0.9);
        let length = self.echo[0].buf.len();
        let delay = ((self.room.echo_seconds * self.rate) as usize).clamp(1, length);
        for i in 0..CHUNK {
            let mut x = [0.0; 2];
            for c in 0..2 {
                if strength > 0.0 {
                    let line = &mut self.echo[c];
                    let back = line.buf[(line.at + length - delay) % length];
                    self.echo_damp[c] += self.damping * (back - self.echo_damp[c]);
                    let echo = self.echo_damp[c] * strength;
                    line.put(input[c][i] + echo);
                    out[c][i] += echo;
                    peak = peak.max(echo.abs());
                }
                let mut v = self.pre[c].get();
                self.pre[c].put(input[c][i]);
                for d in &mut self.diffuse[c] {
                    let y = d.get();
                    let w = v + 0.6 * y;
                    d.put(w);
                    v = y - 0.6 * w;
                }
                x[c] = v;
            }
            let mut y = [0.0; 8];
            for (k, y) in y.iter_mut().enumerate() {
                self.damp[k] += self.damping * (self.lines[k].get() - self.damp[k]);
                *y = self.damp[k] * self.gain[k];
            }
            let sum = y.iter().sum::<f32>() * 0.25;
            for (k, line) in self.lines.iter_mut().enumerate() {
                line.put(y[k] - sum + x[k & 1]);
            }
            let l = y[0] - y[2] + y[4] - y[6];
            let r = y[1] - y[3] + y[5] - y[7];
            out[0][i] += l * 0.42;
            out[1][i] += r * 0.42;
            peak = peak.max(l.abs()).max(r.abs());
        }
        if peak < 1e-5 {
            // Stopped before the numbers become slow denormals.
            self.quiet += 1;
            if self.quiet == rest {
                self.damp = [0.0; 8];
                self.echo_damp = [0.0; 2];
                self.lines.iter_mut().chain(&mut self.echo).for_each(|l| l.buf.fill(0.0));
            }
        } else {
            self.quiet = self.quiet.min(1);
        }
    }
}

/// Keeps peaks under the ceiling. It sees one chunk ahead and glides its gain linearly between
/// chunk borders, so the ceiling holds exactly and nothing clicks. Delays sound by one chunk.
pub struct Limiter {
    held: Stereo,
    held_need: f32,
    gain: f32,
}

/// -0.3 dB.
pub const CEILING: f32 = 0.966;

impl Limiter {
    pub fn new() -> Self {
        Limiter { held: [[0.0; CHUNK]; 2], held_need: 1.0, gain: 1.0 }
    }
    /// Swap in the previous chunk, limited. Returns the lowest gain used.
    pub fn run(&mut self, buf: &mut Stereo, rate: f32) -> f32 {
        let peak = buf.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        let need = if peak > CEILING { CEILING / peak } else { 1.0 };
        let recover = 1.0 - (-(CHUNK as f32) / (0.12 * rate)).exp();
        let mut next = self.gain + (1.0 - self.gain) * recover;
        if next > 0.9999 {
            next = 1.0;
        }
        let next = next.min(need).min(self.held_need);
        std::mem::swap(buf, &mut self.held);
        if self.gain < 1.0 || next < 1.0 {
            let step = (next - self.gain) / CHUNK as f32;
            for ch in buf.iter_mut() {
                for (i, x) in ch.iter_mut().enumerate() {
                    *x = (*x * (self.gain + step * i as f32)).clamp(-CEILING, CEILING);
                }
            }
        }
        let low = self.gain.min(next);
        (self.gain, self.held_need) = (next, need);
        low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Loudest sample between two times after one click in this room.
    fn after_click(room: Room, from: f32, to: f32) -> f32 {
        let rate = 48_000.0;
        let mut reverb = Reverb::new(rate);
        reverb.set(room);
        let mut peak = 0.0f32;
        for chunk in 0..(to * rate) as usize / CHUNK {
            let mut click = [[0.0; CHUNK]; 2];
            if chunk == 0 {
                (click[0][0], click[1][0]) = (1.0, 1.0);
            }
            let mut out = [[0.0; CHUNK]; 2];
            reverb.run(&click, &mut out);
            if (chunk * CHUNK) as f32 >= from * rate {
                peak = out.iter().flatten().fold(peak, |p, x| p.max(x.abs()));
            }
        }
        peak
    }

    #[test]
    fn a_long_room_rings_longer_and_an_echo_comes_back() {
        let small = Room { seconds: 0.4, ..Room::default() };
        let hall = Room { seconds: 4.0, ..Room::default() };
        assert!(after_click(hall, 1.0, 1.5) > 10.0 * after_click(small, 1.0, 1.5));
        // The echo returns after its time, again after twice that, and is weaker each time.
        let street = Room { seconds: 0.2, echo_seconds: 0.8, echo_strength: 0.5, ..Room::default() };
        let (first, second) = (after_click(street, 0.79, 0.85), after_click(street, 1.59, 1.66));
        assert!(first > 0.1 && second > 0.02 && second < first, "{first} {second}");
        assert!(after_click(small, 0.79, 0.85) < 0.01);
    }
}

#[cfg(test)]
mod wear_tests {
    use super::*;

    /// Upward zero crossings of a 440 Hz tone over one second, after the wear.
    fn crossings(wear: Wear) -> u32 {
        let rate = 48_000.0;
        let mut worn = Box::<Worn>::default();
        let (mut count, mut last) = (0, 0.0);
        for chunk in 0..(rate as usize * 2) / CHUNK {
            let mut buf = [[0.0; CHUNK]; 2];
            for i in 0..CHUNK {
                let x = (std::f32::consts::TAU * 440.0 * (chunk * CHUNK + i) as f32 / rate).sin();
                (buf[0][i], buf[1][i]) = (x, x);
            }
            worn.run(&mut buf, wear, rate);
            for x in buf[0] {
                if chunk * CHUNK >= rate as usize && last <= 0.0 && x > 0.0 {
                    count += 1;
                }
                last = x;
            }
        }
        count
    }

    #[test]
    fn a_sharp_bus_sounds_higher_and_a_flat_one_lower() {
        let cents = |cents| crossings(Wear { cents, ..Wear::default() });
        assert!(cents(0.0).abs_diff(440) <= 1);
        // A semitone is about 26 cycles a second there.
        assert!(cents(100.0).abs_diff(466) <= 6, "{}", cents(100.0));
        assert!(cents(-100.0).abs_diff(415) <= 6, "{}", cents(-100.0));
    }
}
