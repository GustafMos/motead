//! Ears for an agent: numbers and pictures that describe a sound. Compare them with the wanted
//! effect, change the synth map, measure again.

use crate::clip::{file_key, map_key, Clips};
use crate::gain_to_db;
use mote_core::{Value, World};
use serde_json::{json, Value as Json};

/// Measure a sound given as one or two channels of samples.
///
/// `peak_db`, `loudness_lufs` (as heard, -14 is loud), `duration`, `sound_starts`/`sound_ends`,
/// `attack`, `pitch` over time as `[seconds, hertz, note]`, share of energy in `bands`,
/// `brightness_hz`, `noisiness` 0..1, a loudness `envelope_db`, an ASCII `spectrogram` and
/// `notes` about likely problems.
pub fn analyze(channels: &[Vec<f32>], rate: u32) -> Json {
    let n = channels.iter().map(Vec::len).min().unwrap_or(0);
    let peak = channels.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
    if n == 0 || peak < 1e-5 {
        return json!({"duration": n as f64 / rate.max(1) as f64, "peak_db": -80, "notes": ["silent"]});
    }
    let r = rate as f64;
    let mono: Vec<f32> = (0..n).map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / channels.len() as f32).collect();
    let loudness = lufs(channels, rate);
    let round = |x: f64, d: i32| {
        let k = 10f64.powi(d);
        (x * k).round() / k
    };

    // Loudness curve in 5 ms steps.
    let hop = (rate as usize / 200).max(1);
    let level: Vec<f32> = mono.chunks(hop).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let top = level.iter().cloned().fold(0.0, f32::max).max(1e-9);
    let first = level.iter().position(|l| *l > top * 0.01).unwrap_or(0);
    let last = level.iter().rposition(|l| *l > top * 0.01).unwrap_or(0);
    let full = level.iter().position(|l| *l > top * 0.7).unwrap_or(0);
    let step = level.len().div_ceil(20);
    let envelope: Vec<f64> = level.chunks(step).map(|c| round(gain_to_db(c.iter().cloned().fold(0.0, f32::max) as f64), 0)).collect();

    let spec = Spectrogram::new(&mono, rate, 64.min(n / 64 + 1));
    let total: f64 = spec.average.iter().map(|x| *x as f64).sum::<f64>().max(1e-20);
    let hz = |bin: usize| bin as f64 * r / FFT as f64;
    let band = |lo: f64, hi: f64| round(spec.average.iter().enumerate().filter(|(b, _)| (lo..hi).contains(&hz(*b))).map(|(_, p)| *p as f64).sum::<f64>() / total, 3);
    let centroid = spec.average.iter().enumerate().map(|(b, p)| hz(b) * *p as f64).sum::<f64>() / total;
    let audible: Vec<f64> = spec.average.iter().enumerate().filter(|(b, _)| hz(*b) > 40.0).map(|(_, p)| *p as f64 + 1e-20).collect();
    // Geometric over arithmetic mean: 0 for pure tones, near 1 for white noise.
    let flat = (audible.iter().map(|p| p.ln()).sum::<f64>() / audible.len().max(1) as f64).exp() / (audible.iter().sum::<f64>() / audible.len().max(1) as f64);

    let count = ((n as f64 / r / 0.03) as usize).clamp(1, 16);
    let pitch: Vec<Json> = (0..count).filter_map(|i| {
        let at = i * n / count;
        let f = pitch_at(&mono, at, rate)?;
        Some(json!([round(at as f64 / r, 3), round(f, 1), note_name(f)]))
    }).collect();

    let jump = channels.iter().flat_map(|c| c.windows(2)).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let ends = channels.iter().map(|c| c[n - 1].abs().max(c[0].abs())).fold(0.0, f32::max);
    let offset = mono.iter().map(|x| *x as f64).sum::<f64>() / n as f64;
    let clipped = channels.iter().flatten().filter(|x| x.abs() >= 0.999).count();
    let mut notes: Vec<String> = vec![];
    let mut say = |on: bool, text: String| if on { notes.push(text) };
    say(clipped > 3, format!("clipped: {clipped} samples at full scale"));
    say(first * hop > rate as usize / 50, format!("starts late: {} s of silence first", round((first * hop) as f64 / r, 3)));
    say(ends > 0.05, "starts or ends away from zero, which clicks".into());
    say(offset.abs() > 0.02, format!("constant offset {}", round(offset, 3)));
    say((last + 1) * hop + rate as usize / 2 < n, format!("silent after {} s", round(((last + 1) * hop) as f64 / r, 2)));
    say(loudness > -9.0, "very loud next to usual game sounds (-24 to -14 LUFS)".into());
    say(loudness < -40.0, "very quiet next to usual game sounds (-24 to -14 LUFS)".into());

    json!({
        "duration": round(n as f64 / r, 4), "rate": rate, "channels": channels.len(),
        "peak_db": round(gain_to_db(peak as f64), 1), "loudness_lufs": round(loudness, 1),
        "sound_starts": round((first * hop) as f64 / r, 3), "sound_ends": round(((last + 1) * hop) as f64 / r, 3), "attack": round((full.saturating_sub(first) * hop) as f64 / r, 3),
        "envelope_db": envelope, "envelope_step": round((step * hop) as f64 / r, 3),
        "pitch": pitch,
        "bands": {"sub_0_80": band(0.0, 80.0), "bass_80_250": band(80.0, 250.0), "low_mid_250_1000": band(250.0, 1000.0), "mid_1000_4000": band(1000.0, 4000.0), "high_4000_10000": band(4000.0, 10_000.0), "air_10000": band(10_000.0, r)},
        "brightness_hz": round(centroid, 0), "noisiness": round(flat, 3), "max_step": round(jump as f64, 3),
        "spectrogram": spec.ascii(), "notes": notes,
    })
}

/// Measure a synth or music map as it would sound.
pub fn analyze_map(v: &Value) -> Result<Json, String> {
    let (s, rate) = render_map(v)?;
    Ok(analyze(&s, rate))
}

/// Samples (one or two channels) and rate of a synth or music map.
pub fn render_map(v: &Value) -> Result<(Vec<Vec<f32>>, u32), String> {
    if *v.field("patterns") == Value::Nil {
        return Ok((crate::synth::Patch::parse(v)?.render(1.0, None), crate::synth::RATE));
    }
    let song = crate::music::Song::parse(v)?;
    let mut out = vec![vec![0.0; song.frames]; 1 + song.stereo() as usize];
    crate::music::Player::new(song).fill(&mut out);
    Ok((out, crate::synth::RATE))
}

/// Samples and rate of a project's sound file, or of a JSON file with a synth or music map.
pub fn render_file(w: &World, path: &str) -> Result<(Vec<Vec<f32>>, u32), String> {
    let mut clips = Clips::default();
    let key = if path.ends_with(".json") {
        let v = w.load_resource(path, "synth").or_else(|e| w.load_resource(path, "music").map_err(|m| format!("not a synth ({e}) and not music ({m})")))?;
        map_key(if *v.field("patterns") == Value::Nil { "synth" } else { "music" }, &v)
    } else {
        file_key(path)
    };
    let info = clips.info(w, &key)?;
    let clip = clips.ready(&key, info.frames).ok_or("not loaded")?;
    Ok((clip.samples(), info.rate))
}

/// Spectrogram as a PNG image: time to the right, 40 Hz to 16 kHz upwards, brighter is louder
/// over a range of 80 dB. `width` columns by 256 rows.
pub fn spectrogram_png(channels: &[Vec<f32>], rate: u32, width: usize) -> Vec<u8> {
    let n = channels.iter().map(Vec::len).min().unwrap_or(0);
    let mono: Vec<f32> = (0..n).map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / channels.len() as f32).collect();
    let spec = Spectrogram::new(&mono, rate, width.clamp(16, 4096));
    let (w, h) = (spec.columns.len(), 256);
    let mut rows = Vec::with_capacity(h * (w + 1));
    for y in 0..h {
        rows.push(0);
        let (lo, hi) = (scale((h - 1 - y) as f64 / h as f64), scale((h - y) as f64 / h as f64));
        rows.extend(spec.columns.iter().map(|c| (spec.level(c, lo, hi) * 255.0) as u8));
    }
    png(w as u32, h as u32, &rows)
}

const FFT: usize = 4096;
const WINDOW: usize = 2048;

/// Frequency for a height of 0..1, logarithmic as hearing is.
fn scale(y: f64) -> f64 {
    40.0 * 400f64.powf(y)
}

struct Spectrogram {
    rate: f64,
    /// Power by frequency bin, for each moment.
    columns: Vec<Vec<f32>>,
    average: Vec<f32>,
    top: f32,
}

impl Spectrogram {
    fn new(mono: &[f32], rate: u32, columns: usize) -> Self {
        let mut out = vec![];
        for i in 0..columns {
            let mid = (i * 2 + 1) * mono.len() / (columns * 2);
            let mut re = vec![0.0f32; FFT];
            let mut im = vec![0.0f32; FFT];
            for (k, x) in re.iter_mut().enumerate().take(WINDOW) {
                let at = (mid + k).wrapping_sub(WINDOW / 2);
                let hann = 0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / WINDOW as f32).cos();
                *x = mono.get(at).copied().unwrap_or(0.0) * hann;
            }
            fft(&mut re, &mut im);
            out.push(re.iter().zip(&im).take(FFT / 2).map(|(a, b)| (a * a + b * b) / (WINDOW * WINDOW / 16) as f32).collect::<Vec<f32>>());
        }
        let average = (0..FFT / 2).map(|b| out.iter().map(|c| c[b]).sum::<f32>() / out.len().max(1) as f32).collect();
        let top = out.iter().flatten().cloned().fold(1e-12, f32::max);
        Spectrogram { rate: rate as f64, columns: out, average, top }
    }
    /// Loudest bin of a frequency range, 0..1 over the top 80 dB.
    fn level(&self, column: &[f32], lo: f64, hi: f64) -> f32 {
        let bin = |f: f64| (f * FFT as f64 / self.rate) as usize;
        let (a, b) = (bin(lo), bin(hi).max(bin(lo) + 1));
        let p = column.get(a.min(column.len())..b.min(column.len())).unwrap_or(&[]).iter().cloned().fold(0.0, f32::max);
        (1.0 + 10.0 * (p / self.top).max(1e-12).log10() / 80.0).clamp(0.0, 1.0)
    }
    fn ascii(&self) -> Vec<String> {
        const SHADES: &[u8] = b" .:-=+*#%@";
        const ROWS: usize = 14;
        let mut out: Vec<String> = (0..ROWS).rev().map(|y| {
            let (lo, hi) = (scale(y as f64 / ROWS as f64), scale((y + 1) as f64 / ROWS as f64));
            let line: String = self.columns.iter().map(|c| {
                // Only the top 50 dB, or everything would look filled.
                let l = ((self.level(c, lo, hi) - 0.375) / 0.625).max(0.0);
                SHADES[((l * 9.99) as usize).min(9)] as char
            }).collect();
            format!("{:>6.0} |{line}", lo)
        }).collect();
        out.push("   Hz  time ->".into());
        out
    }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let turn: Vec<(f32, f32)> = (0..len / 2).map(|k| { let a = -std::f64::consts::TAU * k as f64 / len as f64; (a.cos() as f32, a.sin() as f32) }).collect();
        for start in (0..n).step_by(len) {
            for (k, (c, s)) in turn.iter().enumerate() {
                let (a, b) = (start + k, start + k + len / 2);
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        len *= 2;
    }
}

/// Pitch around a moment by the YIN method, or `None` for noise and silence.
pub fn pitch_at(mono: &[f32], at: usize, rate: u32) -> Option<f64> {
    let longest = (rate as usize / 35).max(2);
    // The shortest window that shows the pitch follows fast slides best.
    [rate as usize / 100, longest].into_iter().find_map(|size| {
        let max_lag = size.min(longest);
        let from = at.min(mono.len().saturating_sub(size + max_lag));
        let x = mono.get(from..from + size + max_lag)?;
        let power = x[..size].iter().map(|v| v * v).sum::<f32>() / size as f32;
        if power < 1e-6 {
            return None;
        }
        let mut sum = 0.0;
        let d: Vec<f32> = (0..max_lag).map(|lag| {
            let diff: f32 = x[..size].iter().zip(&x[lag..]).map(|(a, b)| (a - b) * (a - b)).sum();
            sum += diff;
            if lag == 0 { 1.0 } else { diff * lag as f32 / sum.max(1e-12) }
        }).collect();
        let mut lag = (2..max_lag - 1).find(|l| d[*l] < 0.12)?;
        while lag + 1 < max_lag - 1 && d[lag + 1] < d[lag] {
            lag += 1;
        }
        let (a, b, c) = (d[lag - 1] as f64, d[lag] as f64, d[lag + 1] as f64);
        let bend = a - 2.0 * b + c;
        let shift = if bend.abs() > 1e-9 { ((a - c) / (2.0 * bend)).clamp(-0.5, 0.5) } else { 0.0 };
        Some(rate as f64 / (lag as f64 + shift))
    })
}

fn note_name(f: f64) -> String {
    let n = (69.0 + 12.0 * (f / 440.0).log2()).round() as i32;
    format!("{}{}", ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][n.rem_euclid(12) as usize], n.div_euclid(12) - 1)
}

/// Loudness as in ITU BS.1770: weighted for hearing, quiet parts left out.
fn lufs(channels: &[Vec<f32>], rate: u32) -> f64 {
    let r = rate as f64;
    let n = channels[0].len();
    let block = ((0.4 * r) as usize).min(n).max(1);
    let mut power = vec![0.0f64; (n - block) / (block / 4).max(1) + 1];
    // One channel plays on both speakers.
    let weight = if channels.len() == 1 { 2.0 } else { 1.0 };
    for c in channels {
        let mut y: Vec<f64> = c.iter().map(|x| *x as f64).collect();
        let k = (std::f64::consts::PI * (1681.97 / r).min(0.45)).tan();
        let (vh, q) = (10f64.powf(3.99984 / 20.0), 0.707_175);
        let vb = vh.powf(0.499_667);
        let a0 = 1.0 + k / q + k * k;
        biquad(&mut y, [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0]);
        let (k, q) = ((std::f64::consts::PI * 38.1355 / r).tan(), 0.500_327);
        let a0 = 1.0 + k / q + k * k;
        biquad(&mut y, [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0]);
        for (i, p) in power.iter_mut().enumerate() {
            let from = i * (block / 4).max(1);
            *p += weight * y[from..from + block].iter().map(|x| x * x).sum::<f64>() / block as f64;
        }
    }
    let db = |p: f64| -0.691 + 10.0 * p.max(1e-12).log10();
    let mean = |min: f64| {
        let v: Vec<f64> = power.iter().copied().filter(|p| db(*p) > min).collect();
        v.iter().sum::<f64>() / v.len().max(1) as f64
    };
    db(mean(db(mean(-70.0)) - 10.0))
}

fn biquad(x: &mut [f64], [b0, b1, b2, a1, a2]: [f64; 5]) {
    let (mut s1, mut s2) = (0.0, 0.0);
    for x in x {
        let y = b0 * *x + s1;
        s1 = b1 * *x - a1 * y + s2;
        s2 = b2 * *x - a2 * y;
        *x = y;
    }
}

/// Image with 256 colors, black over purple and orange to white, stored without compression.
fn png(width: u32, height: u32, rows: &[u8]) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(data);
        let crc = out[from..].iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }));
        out.extend((!crc).to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = vec![];
    head.extend(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    head.extend([8, 3, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);
    let palette: Vec<u8> = (0..256).flat_map(|i| {
        let t = i as f32 / 255.0;
        [t * 1.6, (t - 0.45) * 1.9, if t < 0.4 { t * 1.5 } else if t < 0.75 { 0.6 - (t - 0.4) * 1.5 } else { (t - 0.72) * 3.6 }].map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8)
    }).collect();
    chunk(&mut out, b"PLTE", &palette);
    let mut z = vec![0x78, 0x01];
    let parts = rows.chunks(65_535).count();
    for (i, p) in rows.chunks(65_535).enumerate() {
        z.push((i + 1 == parts) as u8);
        z.extend((p.len() as u16).to_le_bytes());
        z.extend((!(p.len() as u16)).to_le_bytes());
        z.extend(p);
    }
    let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), x| ((a + *x as u32) % 65_521, (b + (a + *x as u32) % 65_521) % 65_521));
    z.extend((b << 16 | a).to_be_bytes());
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}
