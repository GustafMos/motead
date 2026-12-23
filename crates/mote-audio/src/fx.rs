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

/// Room reverb: diffusers into eight delay lines that feed each other.
pub struct Reverb {
    pre: [Line; 2],
    diffuse: [[Line; 3]; 2],
    lines: [Line; 8],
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
        Reverb {
            pre: [Line::new(0.012, rate), Line::new(0.015, rate)],
            diffuse: [[0.0021, 0.0053, 0.0113], [0.0023, 0.0049, 0.0121]].map(|c| c.map(|t| Line::new(t, rate))),
            lines: times.map(|t| Line::new(t, rate)),
            gain: times.map(|t| 10f32.powf(-3.0 * t / DECAY_SECONDS)),
            damp: [0.0; 8],
            damping: 1.0 - (-std::f32::consts::TAU * 5500.0 / rate).exp(),
            quiet: u32::MAX / 2,
        }
    }

    /// Add the reverb of `input` to `out`.
    pub fn run(&mut self, input: &Stereo, out: &mut Stereo) {
        if input.iter().flatten().any(|x| x.abs() > 1e-7) {
            self.quiet = 0;
        } else if self.quiet > 400 {
            return;
        }
        let mut peak = 0.0f32;
        for i in 0..CHUNK {
            let mut x = [0.0; 2];
            for c in 0..2 {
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
            if self.quiet == 400 {
                self.damp = [0.0; 8];
                self.lines.iter_mut().for_each(|l| l.buf.fill(0.0));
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
