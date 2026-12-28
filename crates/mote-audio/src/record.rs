//! The microphone into a file: 16 kHz, one channel, 16 bits, which speech recognition takes as it is.
//! A thread of its own holds the device and writes, so the game never waits for either. The microphone is
//! opened as for voice chat.

use crate::voice::mic::Mic;
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Samples a second in the file.
pub const RATE: u32 = 16_000;
/// A WAV file (16 bit) in this variable is heard over and over in place of a microphone, for tests.
pub use crate::voice::mic::FILE;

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
    let mut mic = match Mic::open("") {
        Ok(m) => m,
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
    let mut down = Down::new(mic.rate);
    let (mut heard, mut block, mut sealed) = (vec![], vec![], 0);
    loop {
        // Often enough that the microphone never has more waiting than it keeps.
        let end = !matches!(stopped.recv_timeout(Duration::from_millis(20)), Err(RecvTimeoutError::Timeout));
        heard.clear();
        mic.take(&mut heard);
        if !heard.is_empty() {
            level.store(heard.iter().fold(0.0f32, |m, s| m.max(s.abs())).to_bits(), Ordering::Relaxed);
        }
        block.clear();
        heard.iter().for_each(|s| down.push(*s, &mut block));
        if out.write(&block).is_err() {
            return;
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
        assert_eq!(&heard[..44], &header((heard.len() as u64 - 44) / 2)[..]);
        // The file in place of the microphone is heard over and over, from its start.
        assert!(heard.len() - 44 >= said.len(), "{}", heard.len());
        assert!(heard[44..].iter().zip(said.iter().cycle()).skip(1).step_by(2).all(|(a, b)| a == b));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
