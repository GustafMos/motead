//! The microphone into a file: 16 kHz, one channel, 16 bits, which speech recognition takes as it is.
//! A thread of its own holds the device and writes, so the game never waits for either.

use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Samples a second in the file.
pub const RATE: u32 = 16_000;
/// A WAV file (16 bit) in this variable is heard in place of a microphone, for tests.
pub const FILE: &str = "MOTE_MICROPHONE";

pub struct Recorder {
    stop: Option<Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Loudest sample of the last moments, as the bits of an `f32`.
    level: Arc<AtomicU32>,
    written: Arc<AtomicU64>,
}

impl Recorder {
    /// Open the system's microphone and write into `file` until this is dropped. The answer is
    /// there once the device is open, or says why it is not.
    pub fn start(file: PathBuf) -> Result<Recorder, String> {
        let (stop, stopped) = std::sync::mpsc::channel();
        let (opened, open) = std::sync::mpsc::channel();
        let level = Arc::new(AtomicU32::new(0));
        let written = Arc::new(AtomicU64::new(0));
        let (l, n) = (level.clone(), written.clone());
        let thread = std::thread::Builder::new().name("microphone".into()).spawn(move || run(&file, stopped, opened, l, n)).map_err(|e| e.to_string())?;
        // A system may ask its user first; the game goes on meanwhile.
        match open.recv_timeout(Duration::from_millis(1500)) {
            Ok(Err(e)) => Err(e),
            _ => Ok(Recorder { stop: Some(stop), thread: Some(thread), level, written }),
        }
    }

    /// 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
    pub fn seconds(&self) -> f64 {
        self.written.load(Ordering::Relaxed) as f64 / RATE as f64
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// From any rate and number of channels to [`RATE`] and one, by averaging.
struct Down {
    step: f64,
    left: f64,
    sum: f32,
    count: u32,
}

impl Down {
    fn new(rate: u32) -> Down {
        let step = rate as f64 / RATE as f64;
        Down { step, left: step, sum: 0.0, count: 0 }
    }
    fn push(&mut self, s: f32, out: &mut Vec<i16>) {
        self.sum += s;
        self.count += 1;
        self.left -= 1.0;
        while self.left <= 0.0 {
            out.push(((self.sum / self.count.max(1) as f32).clamp(-1.0, 1.0) * 32767.0) as i16);
            self.left += self.step;
            if self.left > 0.0 {
                (self.sum, self.count) = (0.0, 0);
            }
        }
    }
}

fn header(samples: u64) -> Vec<u8> {
    let data = (samples * 2).min(u32::MAX as u64 - 36) as u32;
    let mut h = b"RIFF".to_vec();
    h.extend((data + 36).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend(RATE.to_le_bytes());
    h.extend((RATE * 2).to_le_bytes());
    h.extend(2u16.to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(data.to_le_bytes());
    h
}

struct Out {
    file: std::fs::File,
    samples: u64,
}

impl Out {
    fn write(&mut self, s: &[i16]) -> std::io::Result<()> {
        let bytes: Vec<u8> = s.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.file.write_all(&bytes)?;
        self.samples += s.len() as u64;
        Ok(())
    }
    /// The length in the head, so that the file is whole also when the game ends badly.
    fn seal(&mut self) -> std::io::Result<()> {
        self.file.rewind()?;
        self.file.write_all(&header(self.samples))?;
        self.file.seek(std::io::SeekFrom::End(0)).map(drop)
    }
}

fn run(path: &Path, stopped: Receiver<()>, opened: Sender<Result<(), String>>, level: Arc<AtomicU32>, written: Arc<AtomicU64>) {
    let (to, from) = std::sync::mpsc::channel::<Vec<i16>>();
    let source = match source(to, level) {
        Ok(s) => s,
        Err(e) => {
            let _ = opened.send(Err(e));
            return;
        }
    };
    let out = std::fs::File::create(path).and_then(|mut file| file.write_all(&header(0)).map(|()| Out { file, samples: 0 }));
    let mut out = match out {
        Ok(o) => o,
        Err(e) => {
            let _ = opened.send(Err(format!("{}: {e}", path.display())));
            return;
        }
    };
    let _ = opened.send(Ok(()));
    let mut sealed = 0;
    loop {
        let end = !matches!(stopped.recv_timeout(Duration::from_millis(100)), Err(RecvTimeoutError::Timeout));
        source.tick();
        for block in from.try_iter() {
            if out.write(&block).is_err() {
                return;
            }
        }
        written.store(out.samples, Ordering::Relaxed);
        if end || out.samples - sealed >= RATE as u64 {
            sealed = out.samples;
            let _ = out.seal();
        }
        if end {
            return;
        }
    }
}

/// Rate, channels and samples of a WAV file.
fn wav(b: &[u8]) -> Option<(u32, usize, &[u8])> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut form) = (12usize, None);
    loop {
        let (id, len) = (b.get(at..at + 4)?, u32_at(at + 4)? as usize);
        let body = b.get(at + 8..(at + 8).saturating_add(len).min(b.len()))?;
        match id {
            b"fmt " => form = Some((u16_at(at + 10)? as usize, u32_at(at + 12)?, u16_at(at + 22)?)),
            b"data" => {
                let (channels, rate, bits) = form?;
                return (bits == 16 && channels > 0 && (8000..=192_000).contains(&rate)).then_some((rate, channels, body));
            }
            _ => {}
        }
        at = at + 8 + len + len % 2;
    }
}

enum Source {
    #[cfg(feature = "device")]
    Device(#[allow(dead_code)] cpal::Stream),
    File { samples: Vec<i16>, since: std::time::Instant, at: std::cell::Cell<usize>, to: Sender<Vec<i16>>, level: Arc<AtomicU32> },
}

impl Source {
    fn tick(&self) {
        #[allow(irrefutable_let_patterns)]
        if let Source::File { samples, since, at, to, level } = self {
            let due = ((since.elapsed().as_secs_f64() * RATE as f64) as usize).min(samples.len());
            let block = samples[at.replace(due)..due].to_vec();
            level.store((block.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / 32767.0).to_bits(), Ordering::Relaxed);
            let _ = to.send(block);
        }
    }
}

fn source(to: Sender<Vec<i16>>, level: Arc<AtomicU32>) -> Result<Source, String> {
    if let Some(f) = std::env::var_os(FILE).filter(|f| !f.is_empty()) {
        let bytes = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.to_string_lossy()))?;
        let (rate, channels, sound) = wav(&bytes).ok_or_else(|| format!("{}: no WAV file with 16 bits", f.to_string_lossy()))?;
        let (mut down, mut samples) = (Down::new(rate), vec![]);
        sound.chunks_exact(2 * channels).for_each(|c| down.push(i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0, &mut samples));
        return Ok(Source::File { samples, since: std::time::Instant::now(), at: Default::default(), to, level });
    }
    device(to, level)
}

#[cfg(not(feature = "device"))]
fn device(_: Sender<Vec<i16>>, _: Arc<AtomicU32>) -> Result<Source, String> {
    Err("this build cannot use a microphone".into())
}

#[cfg(feature = "device")]
fn device(to: Sender<Vec<i16>>, level: Arc<AtomicU32>) -> Result<Source, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat;
    let say = |e: cpal::Error| format!("the microphone cannot be used: {e}");
    let d = cpal::default_host().default_input_device().ok_or("no microphone was found")?;
    let config = d.default_input_config().map_err(say)?;
    let (format, rate) = (config.sample_format(), config.sample_rate());
    let config: cpal::StreamConfig = config.into();
    let stream = match format {
        SampleFormat::F32 => listen::<f32>(&d, config, rate, to, level),
        SampleFormat::F64 => listen::<f64>(&d, config, rate, to, level),
        SampleFormat::I8 => listen::<i8>(&d, config, rate, to, level),
        SampleFormat::I16 => listen::<i16>(&d, config, rate, to, level),
        SampleFormat::I24 => listen::<cpal::I24>(&d, config, rate, to, level),
        SampleFormat::I32 => listen::<i32>(&d, config, rate, to, level),
        SampleFormat::U8 => listen::<u8>(&d, config, rate, to, level),
        SampleFormat::U16 => listen::<u16>(&d, config, rate, to, level),
        SampleFormat::U32 => listen::<u32>(&d, config, rate, to, level),
        f => return Err(format!("the microphone gives samples as {f}, which is not supported")),
    }
    .map_err(say)?;
    stream.play().map_err(say)?;
    Ok(Source::Device(stream))
}

#[cfg(feature = "device")]
fn listen<T: cpal::SizedSample>(d: &cpal::Device, config: cpal::StreamConfig, rate: u32, to: Sender<Vec<i16>>, level: Arc<AtomicU32>) -> Result<cpal::Stream, cpal::Error>
where
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    use cpal::Sample;
    let channels = config.channels.max(1) as usize;
    let mut down = Down::new(rate);
    d.build_input_stream(
        config,
        // The first two channels together: some devices have the voice in only one of them.
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let (mut out, mut loud) = (vec![], 0.0f32);
            for f in data.chunks_exact(channels) {
                let s = if channels == 1 { f32::from_sample(f[0]) } else { (f32::from_sample(f[0]) + f32::from_sample(f[1])) * 0.5 };
                loud = loud.max(s.abs());
                down.push(s, &mut out);
            }
            level.store(loud.to_bits(), Ordering::Relaxed);
            let _ = to.send(out);
        },
        |_| {},
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_rate_becomes_sixteen_thousand() {
        for rate in [8_000, 16_000, 44_100, 48_000, 96_000] {
            let (mut d, mut out) = (Down::new(rate), vec![]);
            (0..rate).for_each(|_| d.push(0.5, &mut out));
            assert!((out.len() as i64 - RATE as i64).abs() <= 1, "{rate}: {}", out.len());
            assert!(out.iter().all(|s| (s - 16383).abs() <= 1), "{rate}");
        }
    }

    #[test]
    fn what_is_heard_is_in_the_file() {
        let dir = std::env::temp_dir().join(format!("mote-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let said: Vec<u8> = (0..RATE).flat_map(|i| ((i % 100) as i16).to_le_bytes()).collect();
        let mut b = header(RATE as u64);
        b.extend(&said);
        std::fs::write(dir.join("said.wav"), b).unwrap();
        std::env::set_var(FILE, dir.join("said.wav"));
        let r = Recorder::start(dir.join("heard.wav")).unwrap();
        std::thread::sleep(Duration::from_millis(1400));
        drop(r);
        std::env::remove_var(FILE);
        let heard = std::fs::read(dir.join("heard.wav")).unwrap();
        let (rate, channels, sound) = wav(&heard).unwrap();
        assert_eq!((rate, channels, sound.len()), (RATE, 1, said.len()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
