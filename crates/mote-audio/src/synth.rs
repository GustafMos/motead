//! Turns `synth` maps into samples. The oscillators run at four times the output rate with
//! smoothed edges, so squares and saws stay clean at any pitch. The same map always gives the
//! same samples on every platform.

use mote_core::registry::suggest;
use mote_core::resources::resource_def;
use mote_core::Value;
use std::collections::BTreeMap;

/// Sample rate of all synthesised sound.
pub const RATE: u32 = 48_000;
const OVER: usize = 4;
const TAPS: usize = 96;
/// Longest sound a synth map may describe, in seconds.
const MAX_SECONDS: f64 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wave {
    Sine,
    Square,
    Saw,
    Triangle,
    Noise,
    /// A sum of sines, one for each entry of `partials`.
    Harmonics,
    /// A plucked string.
    String,
}

/// A checked synth map with presets and defaults filled in.
#[derive(Clone, Debug)]
pub struct Patch {
    wave: Wave,
    pub freq: f64,
    freq_end: f64,
    freq_time: f64,
    arp: Vec<f64>,
    arp_time: f64,
    arp_loop: bool,
    attack: f64,
    hold: f64,
    decay: f64,
    sustain: f64,
    release: f64,
    duty: f64,
    vibrato: (f64, f64),
    vibrato_delay: f64,
    partials: Vec<f32>,
    /// Frequencies where the body of an instrument makes partials louder: (hertz, how much).
    formants: Vec<(f64, f32)>,
    detune: f64,
    fm: (f64, f64),
    noise: f32,
    low_pass: f64,
    low_pass_end: f64,
    resonance: f64,
    high_pass: f64,
    drive: f32,
    echo: (f64, f32),
    volume: f32,
    pan: f32,
    delay: f64,
    overlap: f64,
    layers: Vec<Patch>,
    seed: u64,
}

/// Fill in `preset`: its fields first, then the map's own on top.
fn with_preset(v: Value) -> Result<Value, String> {
    let name = v.field("preset").as_str();
    if name.is_empty() {
        return Ok(v);
    }
    let names = || crate::presets::PRESETS.iter().map(|p| p.0);
    let base = crate::presets::preset(name).ok_or_else(|| {
        let hint = suggest(name, names()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
        format!("no synth preset `{name}`.{hint} Presets: {}", names().collect::<Vec<_>>().join(", "))
    })?;
    let mut m = base.as_map().cloned().unwrap_or_default();
    m.extend(v.as_map().into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
    m.remove("preset");
    Ok(m.into())
}

impl Patch {
    pub fn parse(v: &Value) -> Result<Patch, String> {
        Self::parse_at(v, 0)
    }

    fn parse_at(v: &Value, depth: u32) -> Result<Patch, String> {
        if depth > 4 {
            return Err("synth: layers are nested more than 4 deep".into());
        }
        let def = resource_def("synth").expect("synth schema");
        let v = with_preset(def.check(v.clone())?)?;
        let get = |k: &str| def.field(&v, k);
        let num = |k: &str, lo: f64, hi: f64| -> Result<f64, String> {
            let x = get(k).as_f64();
            if (lo..=hi).contains(&x) {
                Ok(x)
            } else {
                Err(format!("synth.{k} must be between {lo} and {hi}, got {x}"))
            }
        };
        let pair = |k: &str| {
            let p = get(k).as_vec2();
            (p.x as f64, p.y as f64)
        };
        let echo = pair("echo");
        if !(0.0..=2.0).contains(&echo.0) || !(0.0..=0.951).contains(&echo.1) {
            return Err(format!("synth.echo is [seconds 0..2, strength 0..0.95], got [{}, {}]", echo.0, echo.1));
        }
        let (vibrato, fm) = (pair("vibrato"), pair("fm"));
        if !(0.0..=1000.0).contains(&vibrato.0) || !(0.0..=1.0).contains(&vibrato.1) {
            return Err(format!("synth.vibrato is [hertz, depth 0..1], got [{}, {}]", vibrato.0, vibrato.1));
        }
        if !(0.0..=64.0).contains(&fm.0) || !(0.0..=64.0).contains(&fm.1) {
            return Err(format!("synth.fm is [frequency factor 0..64, strength 0..64], got [{}, {}]", fm.0, fm.1));
        }
        let arp = get("arp");
        let arp = arp.as_list().iter().map(|x| match x {
            Value::Int(_) | Value::Float(_) if (0.001..=100.0).contains(&x.as_f64()) => Ok(x.as_f64()),
            x => Err(format!("synth.arp holds frequency factors such as [1, 1.25, 1.5], got {}", x.to_json())),
        });
        let partials = get("partials");
        let partials = partials.as_list().iter().map(|x| match x {
            Value::Int(_) | Value::Float(_) if (0.0..=4.0).contains(&x.as_f64()) => Ok(x.as_f64() as f32),
            x => Err(format!("synth.partials holds the loudness of each harmonic, 0..4, such as [1, 0.5, 0.3], got {}", x.to_json())),
        });
        let formants = get("formants");
        let formants = formants.as_list().iter().map(|x| {
            let pair: Vec<f64> = x.as_list().iter().map(Value::as_f64).collect();
            match pair[..] {
                [hz, gain] if (20.0..=20_000.0).contains(&hz) && (0.0..=16.0).contains(&gain) => Ok((hz, gain as f32)),
                _ => Err(format!("synth.formants holds [hertz, strength] pairs such as [[500, 1], [2800, 0.7]], got {}", x.to_json())),
            }
        });
        let p = Patch {
            wave: match get("wave").as_str() {
                "sine" => Wave::Sine,
                "square" => Wave::Square,
                "saw" => Wave::Saw,
                "triangle" => Wave::Triangle,
                "noise" => Wave::Noise,
                "harmonics" => Wave::Harmonics,
                "string" => Wave::String,
                w => return Err(format!("synth.wave must be sine, square, saw, triangle, noise, harmonics or string, got `{w}`")),
            },
            freq: num("freq", 1.0, 20_000.0)?,
            freq_end: num("freq_end", 0.0, 20_000.0)?,
            freq_time: num("freq_time", 0.0, MAX_SECONDS)?,
            arp: arp.collect::<Result<_, _>>()?,
            arp_time: num("arp_time", 0.0, MAX_SECONDS)?,
            arp_loop: get("arp_loop").as_bool(),
            attack: num("attack", 0.0, MAX_SECONDS)?,
            hold: num("hold", 0.0, MAX_SECONDS)?,
            decay: num("decay", 0.0, MAX_SECONDS)?,
            sustain: num("sustain", 0.0, 1.0)?,
            release: num("release", 0.0, MAX_SECONDS)?,
            duty: num("duty", 0.0, 1.0)?.clamp(0.02, 0.98),
            vibrato,
            vibrato_delay: num("vibrato_delay", 0.0, MAX_SECONDS)?,
            partials: partials.take(64).collect::<Result<_, _>>()?,
            formants: formants.take(8).collect::<Result<_, _>>()?,
            detune: num("detune", -2400.0, 2400.0)?,
            fm,
            noise: num("noise", 0.0, 1.0)? as f32,
            low_pass: num("low_pass", 0.0, 30_000.0)?,
            low_pass_end: num("low_pass_end", 0.0, 30_000.0)?,
            resonance: num("resonance", 0.0, 1.0)?,
            high_pass: num("high_pass", 0.0, 30_000.0)?,
            drive: num("drive", 0.0, 1.0)? as f32,
            echo: (echo.0, echo.1 as f32),
            volume: num("volume", 0.0, 1.0)? as f32,
            pan: num("pan", -1.0, 1.0)? as f32,
            delay: num("delay", 0.0, MAX_SECONDS)?,
            overlap: num("overlap", 0.0, MAX_SECONDS)?,
            layers: get("layers").as_list().iter().enumerate().map(|(i, l)| Self::parse_at(l, depth + 1).map_err(|e| format!("layers[{i}]: {e}"))).collect::<Result<_, _>>()?,
            seed: get("seed").as_i64() as u64,
        };
        if p.seconds(None) > MAX_SECONDS {
            return Err(format!("synth: the sound lasts {:.0} s; the limit is {MAX_SECONDS} s. Use the `music` resource for longer pieces", p.seconds(None)));
        }
        Ok(p)
    }

    pub fn stereo(&self) -> bool {
        self.pan != 0.0 || self.layers.iter().any(Patch::stereo)
    }

    /// When the note ends: given for held notes, otherwise after the decay.
    fn gate(&self, gate: Option<f64>) -> f64 {
        let own = self.attack + self.hold + self.decay;
        if self.sustain > 0.0 { gate.unwrap_or(own) } else { own }
    }
    fn dry_seconds(&self, gate: Option<f64>) -> f64 {
        self.gate(gate) + if self.sustain > 0.0 { self.release.max(0.002) } else { 0.0 }
    }
    /// Length in seconds, with layers and echo. `gate` is the length of a music note.
    pub fn seconds(&self, gate: Option<f64>) -> f64 {
        let dry = self.layers.iter().map(|l| l.seconds(gate)).fold(self.dry_seconds(gate), f64::max);
        let (time, strength) = self.echo;
        // Until the echo is 50 dB down.
        let tail = if time > 0.0 && strength > 0.001 { (time * libm::ceil(-5.76 / libm::log(strength as f64))).min(6.0) } else { 0.0 };
        self.delay + dry + tail
    }
    pub fn frames(&self, gate: Option<f64>) -> usize {
        (libm::ceil(self.seconds(gate) * RATE as f64) as usize).max(1)
    }

    /// Where a loop wraps; at least half the sound is played before.
    pub fn loop_end(&self) -> usize {
        let n = self.frames(None);
        (n - ((self.overlap * RATE as f64) as usize).min(n / 2)).max(1)
    }

    /// Render to one or two channels. `pitch` scales every frequency; `gate` holds a sustained note.
    pub fn render(&self, pitch: f64, gate: Option<f64>) -> Vec<Vec<f32>> {
        let mut out = vec![vec![0.0; self.frames(gate)]; if self.stereo() { 2 } else { 1 }];
        self.mix_into(&mut out, pitch, gate, 0, 1.0, 0.0);
        for x in out.iter_mut().flatten() {
            *x = soft_clip(*x);
        }
        out
    }

    fn mix_into(&self, out: &mut [Vec<f32>], pitch: f64, gate: Option<f64>, start: usize, gain: f32, pan: f32) {
        let start = start + (self.delay * RATE as f64) as usize;
        let (gain, pan) = (gain * self.volume, (pan + self.pan).clamp(-1.0, 1.0));
        let echo = self.echo.0 > 0.0 && self.echo.1 > 0.001;
        if echo {
            let mut own = vec![vec![0.0; out[0].len() - start]; out.len()];
            self.mix_dry(&mut own, pitch, gate, 0, gain, pan);
            let d = ((self.echo.0 * RATE as f64) as usize).max(1);
            let fade = (RATE as usize / 100).min(own[0].len());
            for (o, w) in out.iter_mut().zip(&mut own) {
                for i in d..w.len() {
                    w[i] += w[i - d] * self.echo.1;
                }
                let n = w.len();
                for i in 0..fade {
                    w[n - 1 - i] *= i as f32 / fade as f32;
                }
                o[start..].iter_mut().zip(w).for_each(|(o, w)| *o += *w);
            }
        } else {
            self.mix_dry(out, pitch, gate, start, gain, pan);
        }
    }

    fn mix_dry(&self, out: &mut [Vec<f32>], pitch: f64, gate: Option<f64>, start: usize, gain: f32, pan: f32) {
        let mono = self.voice(pitch, gate);
        let gains = if out.len() == 1 { [gain, 0.0] } else { crate::mixer::pan_gains(pan).map(|g| g * gain) };
        for (o, g) in out.iter_mut().zip(gains) {
            let from = start.min(o.len());
            for (o, x) in o[from..].iter_mut().zip(&mono) {
                *o += x * g;
            }
        }
        for l in &self.layers {
            l.mix_into(out, pitch, gate, start, gain, pan);
        }
    }

    /// This patch alone, without layers and echo, at gain 1.
    fn voice(&self, pitch: f64, gate: Option<f64>) -> Vec<f32> {
        let n = libm::ceil(self.dry_seconds(gate) * RATE as f64) as usize;
        // Harmonics and strings are made once per output sample: they have no jumps to round, and long
        // chords of them are rendered while the game runs.
        let over = if matches!(self.wave, Wave::Harmonics | Wave::String) { 1 } else { OVER };
        let rate = (RATE as usize * over) as f64;
        let fir = decimator();
        // The filter looks half its length ahead, so the sound is not delayed.
        let lead = TAPS / OVER / 2;
        let mut line = vec![0.0f32; TAPS + (n + lead) * over];
        let mut env = Envelope::new(self, gate);
        let glide = if self.freq_time > 0.0 { self.freq_time } else { self.dry_seconds(gate) };
        let bend = if self.freq_end > 0.0 { libm::log(self.freq_end / self.freq) } else { 0.0 };
        let sweep = if self.low_pass_end > 0.0 && self.low_pass > 0.0 { libm::log(self.low_pass_end / self.low_pass) } else { 0.0 };
        let arp_time = if self.arp_time > 0.0 { self.arp_time } else { self.dry_seconds(gate) / self.arp.len().max(1) as f64 };
        let detune = libm::pow(2.0, self.detune / 1200.0);
        let level = match self.wave {
            Wave::Square => 0.6,
            Wave::Saw => 0.7,
            Wave::Noise => 1.2,
            _ => 1.0,
        } / if self.detune != 0.0 { 1.4 } else { 1.0 };
        let drive = 1.0 + self.drive * self.drive * 30.0;
        let undrive = 1.0 / saturate(drive);
        let (mut lp, mut hp) = (Svf::default(), Svf::default());
        if self.high_pass > 0.0 {
            hp.set(self.high_pass / rate, 0.0);
        }
        let mut rng = self.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x2545_f491_4f6c_dd1d;
        let (mut p1, mut p2, mut pm, mut noise) = (0.0f64, 0.0f64, 0.0f64, 0.0f32);
        let mut base = self.freq * pitch;
        let mut tone = Tone::new(self, base);
        for i in 0..n {
            let t = i as f64 / RATE as f64;
            if i % 16 == 0 {
                let mid = t + 8.0 / RATE as f64;
                base = self.freq * pitch * libm::exp(bend * (mid / glide).min(1.0));
                if self.vibrato.1 > 0.0 {
                    let grown = if self.vibrato_delay > 0.0 { ((mid - self.vibrato_delay) / 0.3).clamp(0.0, 1.0) } else { 1.0 };
                    base *= 1.0 + grown * self.vibrato.1 * libm::sin(std::f64::consts::TAU * self.vibrato.0 * mid);
                }
                if self.low_pass > 0.0 {
                    lp.set(self.low_pass * libm::exp(sweep * (mid / self.dry_seconds(gate)).min(1.0)) / rate, self.resonance);
                }
            }
            let mut f = base;
            if !self.arp.is_empty() {
                let k = (t / arp_time) as usize;
                f *= self.arp[if self.arp_loop { k % self.arp.len() } else { k.min(self.arp.len() - 1) }];
            }
            let step = f.clamp(0.1, 22_000.0) / rate;
            let e = env.next();
            for o in 0..over {
                let mut s1 = step;
                if self.fm.1 > 0.0 {
                    // Frequency modulation; its index follows the envelope, so bells mellow as they fade.
                    pm += step * self.fm.0;
                    pm -= pm.floor();
                    s1 *= 1.0 + self.fm.1 * self.fm.0 * e as f64 * sin_turn(pm + 0.25) as f64;
                    if matches!(self.wave, Wave::Square | Wave::Saw) {
                        s1 = s1.clamp(0.0, 0.4);
                    }
                }
                let mut x = 0.0;
                if let Some(t) = &mut tone {
                    x = t.next(step);
                } else if self.wave != Wave::Noise {
                    p1 += s1;
                    p1 -= p1.floor();
                    x = self.osc(p1, s1);
                    if self.detune != 0.0 {
                        p2 += s1 * detune;
                        p2 -= p2.floor();
                        x += self.osc(p2, s1 * detune);
                    }
                }
                if self.wave == Wave::Noise || self.noise > 0.0 {
                    if o % 2 == 0 {
                        rng ^= rng << 13;
                        rng ^= rng >> 7;
                        rng ^= rng << 17;
                        noise = (rng >> 40) as f32 / (1u32 << 23) as f32 - 1.0;
                    }
                    x = if self.wave == Wave::Noise { noise } else { x * (1.0 - self.noise) + noise * 1.7 * self.noise };
                }
                x *= level;
                if self.low_pass > 0.0 {
                    x = lp.low(x);
                }
                if self.high_pass > 0.0 {
                    x = hp.high(x);
                }
                x *= e;
                if self.drive > 0.0 {
                    x = saturate(x * drive) * undrive;
                }
                line[TAPS + i * over + o] = x;
            }
        }
        if over == 1 {
            return line[TAPS..TAPS + n].to_vec();
        }
        (0..n)
            .map(|i| {
                let at = (i + lead) * OVER + 1;
                line[at..at + TAPS].iter().zip(fir).map(|(x, c)| x * c).sum()
            })
            .collect()
    }

    fn osc(&self, p: f64, step: f64) -> f32 {
        match self.wave {
            Wave::Sine => sin_turn(p),
            Wave::Triangle => (4.0 * ((p + 0.25).fract() - 0.5).abs() - 1.0) as f32,
            Wave::Saw => (2.0 * p - 1.0) as f32 - blep(p, step),
            // Remove the constant part that comes with uneven duty.
            Wave::Square => (if p < self.duty { 1.0 } else { -1.0 }) + blep(p, step) - blep((p + 1.0 - self.duty).fract(), step) - (2.0 * self.duty - 1.0) as f32,
            Wave::Noise | Wave::Harmonics | Wave::String => 0.0,
        }
    }
}

/// The waves that keep a state of their own.
enum Tone {
    /// One round of the sum of all harmonics, made once, and the phase in it.
    Harmonics(Vec<f32>, f64),
    /// A delay line of one period that loses a little on the way round.
    String(Vec<f32>, usize),
}

impl Tone {
    fn new(p: &Patch, f: f64) -> Option<Tone> {
        let mut rng = p.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x1234_5678_9abc_def1;
        let mut roll = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng >> 40) as f32 / (1u32 << 24) as f32
        };
        match p.wave {
            Wave::Harmonics => {
                let mut h: Vec<(f32, f64)> = vec![];
                for (i, a) in p.partials.iter().enumerate() {
                    let at = f * (i + 1) as f64;
                    if at > RATE as f64 * 0.45 {
                        break;
                    }
                    let body: f32 = p.formants.iter().map(|(hz, gain)| {
                        let off = (libm::log2(at / hz) / 0.35) as f32;
                        gain * libm::expf(-off * off)
                    }).sum();
                    h.push((a * (1.0 + body), roll() as f64));
                }
                // As loud whatever the number of harmonics.
                let all = h.iter().map(|x| x.0 * x.0).sum::<f32>().sqrt().max(1e-6);
                h.iter_mut().for_each(|x| x.0 *= 0.6 / all);
                const ROUND: usize = 2048;
                let table = (0..=ROUND).map(|k| {
                    let at = k as f64 / ROUND as f64;
                    h.iter().enumerate().map(|(i, (a, start))| a * sin_turn(at * (i + 1) as f64 + start)).sum()
                });
                Some(Tone::Harmonics(table.collect(), 0.0))
            }
            Wave::String => {
                // Half a sample is added by the averaging on the way round.
                let size = ((RATE as f64 / f - 0.5).round() as usize).max(2);
                let mut last = 0.0;
                let line = (0..size).map(|_| {
                    last += (roll() * 2.0 - 1.0 - last) * 0.55;
                    last
                });
                Some(Tone::String(line.collect(), 0))
            }
            _ => None,
        }
    }

    fn next(&mut self, step: f64) -> f32 {
        match self {
            Tone::Harmonics(table, phase) => {
                *phase = (*phase + step).fract();
                let x = *phase * (table.len() - 1) as f64;
                let (i, t) = (x as usize, x.fract() as f32);
                table[i] + (table[i + 1] - table[i]) * t
            }
            Tone::String(line, at) => {
                let x = line[*at];
                line[*at] = 0.498 * (x + line[(*at + 1) % line.len()]);
                *at = (*at + 1) % line.len();
                x
            }
        }
    }
}

/// Gain over time, stepped once per output sample.
struct Envelope {
    i: usize,
    attack: usize,
    hold: usize,
    decay: usize,
    sustain: f32,
    gate: usize,
    release: usize,
    fall: f32,
    k: f32,
    level: f32,
    cut: f32,
}

impl Envelope {
    fn new(p: &Patch, gate: Option<f64>) -> Self {
        let n = |s: f64| (s * RATE as f64) as usize;
        let decay = n(p.decay);
        Envelope {
            i: 0,
            // Never quite instant, or it would click.
            attack: n(p.attack).max(8),
            hold: n(p.hold),
            decay,
            sustain: p.sustain as f32,
            gate: if p.sustain > 0.0 { n(p.gate(gate)) } else { usize::MAX },
            release: n(p.release.max(0.002)),
            fall: 1.0,
            k: libm::exp(-5.0 / decay.max(1) as f64) as f32,
            level: 0.0,
            cut: 0.0,
        }
    }
    fn next(&mut self) -> f32 {
        const FLOOR: f32 = 0.006_737_947;
        let i = self.i;
        self.i += 1;
        if i >= self.gate {
            if i == self.gate {
                self.cut = self.level;
            }
            let left = 1.0 - (i - self.gate) as f32 / self.release as f32;
            return self.cut * left.max(0.0) * left.max(0.0);
        }
        self.level = if i < self.attack {
            i as f32 / self.attack as f32
        } else if i < self.attack + self.hold {
            1.0
        } else {
            let t = i - self.attack - self.hold;
            self.fall *= self.k;
            let x = if t < self.decay { ((self.fall - FLOOR) / (1.0 - FLOOR)).max(0.0) } else { 0.0 };
            self.sustain + (1.0 - self.sustain) * x
        };
        self.level
    }
}

/// State variable filter; stays stable while its frequency moves.
#[derive(Default)]
struct Svf {
    g: f32,
    k: f32,
    a: f32,
    s1: f32,
    s2: f32,
}
impl Svf {
    /// `f` is the frequency as a share of the sample rate.
    fn set(&mut self, f: f64, resonance: f64) {
        self.g = libm::tan(std::f64::consts::PI * f.clamp(1e-6, 0.45)) as f32;
        self.k = (1.414 - 1.36 * resonance) as f32;
        self.a = 1.0 / (1.0 + self.g * (self.g + self.k));
    }
    fn run(&mut self, x: f32) -> (f32, f32) {
        let high = (x - (self.g + self.k) * self.s1 - self.s2) * self.a;
        let band = self.g * high + self.s1;
        let low = self.g * band + self.s2;
        self.s1 = self.g * high + band;
        self.s2 = self.g * band + low;
        (low, high)
    }
    fn low(&mut self, x: f32) -> f32 {
        self.run(x).0
    }
    fn high(&mut self, x: f32) -> f32 {
        self.run(x).1
    }
}

/// Correction that rounds a jump of the waveform at phase 0 to the sample rate.
fn blep(p: f64, step: f64) -> f32 {
    if step <= 0.0 {
        0.0
    } else if p < step {
        let t = p / step;
        (2.0 * t - t * t - 1.0) as f32
    } else if p > 1.0 - step {
        let t = (p - 1.0) / step;
        (t * t + 2.0 * t + 1.0) as f32
    } else {
        0.0
    }
}

/// Sine of a phase in turns.
fn sin_turn(p: f64) -> f32 {
    let p = (p - p.floor()) as f32;
    // Fold to a quarter turn around zero, then a polynomial.
    let x = if p < 0.25 { p } else if p < 0.75 { 0.5 - p } else { p - 1.0 };
    let x2 = x * x;
    x * (std::f32::consts::TAU + x2 * (-41.341_7 + x2 * (81.605_2 + x2 * (-76.705_9 + x2 * (42.058_7 - x2 * 15.094_6)))))
}

fn saturate(x: f32) -> f32 {
    x / (1.0 + x * x).sqrt()
}

/// Unchanged up to 0.8, then bends towards 1.
pub(crate) fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        let over = (a - 0.8) / 0.2;
        x.signum() * (0.8 + 0.2 * over / (1.0 + over))
    }
}

/// Low pass at 22 kHz for going from four times the rate down to it.
fn decimator() -> &'static [f32; TAPS] {
    static FIR: std::sync::OnceLock<[f32; TAPS]> = std::sync::OnceLock::new();
    FIR.get_or_init(|| {
        let mut h = [0.0f64; TAPS];
        for (i, h) in h.iter_mut().enumerate() {
            let x = i as f64 - (TAPS - 1) as f64 / 2.0;
            let c = 2.0 * 22_000.0 / (RATE as f64 * OVER as f64);
            let sinc = libm::sin(std::f64::consts::PI * c * x) / (std::f64::consts::PI * x);
            *h = sinc * crate::mixer::kaiser(x / (TAPS as f64 / 2.0), 7.0);
        }
        let sum: f64 = h.iter().sum();
        h.map(|x| (x / sum) as f32)
    })
}

/// Canonical text of a synth or music map, used as its identity.
pub fn key_of(v: &Value) -> String {
    v.to_json().to_string()
}

/// Every preset as a full synth map.
pub fn presets() -> BTreeMap<String, Value> {
    crate::presets::PRESETS.iter().map(|(n, _)| (n.to_string(), crate::presets::preset(n).expect("listed"))).collect()
}
