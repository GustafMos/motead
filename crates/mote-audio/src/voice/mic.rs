//! Microphones of the desktop systems, through cpal, and a file in place of one.

use super::live::Live;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A WAV file (16 bit) in this variable is heard over and over in place of a microphone: for tests, and for trying
/// voice chat with two games on one computer.
pub const FILE: &str = "MOTE_MICROPHONE";

/// Where samples of one channel come from. Lives on the thread of the voice chat.
pub struct Mic {
    live: Arc<Live>,
    read: u64,
    pub rate: u32,
    /// The chosen one is missing, and this is the system's.
    pub instead: bool,
    broken: Arc<AtomicBool>,
    source: Source,
}

enum Source {
    #[cfg(feature = "device")]
    Device(#[allow(dead_code)] cpal::Stream),
    File { samples: Vec<f32>, since: Instant, at: u64 },
}

impl Mic {
    /// Open a microphone by its name; empty is the one that the system uses.
    pub fn open(name: &str) -> Result<Mic, String> {
        if let Some(f) = std::env::var_os(FILE).filter(|f| !f.is_empty()) {
            let b = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.to_string_lossy()))?;
            let (rate, samples) = wav(&b).ok_or_else(|| format!("{}: no WAV file with 16 bits", f.to_string_lossy()))?;
            return Ok(Mic { live: Default::default(), read: 0, rate, instead: false, broken: Default::default(), source: Source::File { samples, since: Instant::now(), at: 0 } });
        }
        device(name)
    }

    /// Samples since the last call.
    pub fn take(&mut self, out: &mut Vec<f32>) {
        match &mut self.source {
            #[cfg(feature = "device")]
            Source::Device(_) => {}
            Source::File { samples, since, at } => {
                let to = (since.elapsed().as_secs_f64() * self.rate as f64) as u64;
                // After a long wait only the newest counts, as with a real one.
                *at = (*at).max(to.saturating_sub(4096));
                self.live.write((*at..to).map(|i| samples[i as usize % samples.len()]));
                *at = to;
            }
        }
        let end = self.live.written();
        let from = self.read.max(end.saturating_sub(super::live::ROOM as u64 / 2));
        let old = out.len();
        out.resize(old + (end - from) as usize, 0.0);
        self.live.copy(from as i64, &mut out[old..]);
        self.read = end;
    }

    /// It was unplugged or taken away.
    pub fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Relaxed)
    }
}

/// Rate and first channel of a WAV file.
fn wav(b: &[u8]) -> Option<(u32, Vec<f32>)> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut form) = (12, None);
    loop {
        let (id, len) = (b.get(at..at + 4)?, u32_at(at + 4)? as usize);
        let body = b.get(at + 8..(at + 8).saturating_add(len).min(b.len()))?;
        match id {
            b"fmt " => form = Some((u16::from_le_bytes([*body.get(2)?, *body.get(3)?]) as usize, u32_at(at + 12)?, u16::from_le_bytes([*body.get(14)?, *body.get(15)?]))),
            b"data" => {
                let (channels, rate, bits) = form?;
                let s: Vec<f32> = body.chunks_exact(2 * channels.max(1)).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).collect();
                return (bits == 16 && !s.is_empty() && (8000..=192_000).contains(&rate)).then_some((rate, s));
            }
            _ => {}
        }
        at = at + 8 + len + len % 2;
    }
}

struct Names {
    list: Vec<String>,
    asked: Option<Instant>,
    asking: bool,
}
static NAMES: OnceLock<Mutex<Names>> = OnceLock::new();

/// Names of all microphones. Some systems need a while to tell, so this never waits: it answers with what is known
/// and looks again in the background. The first answer is empty.
pub fn names() -> Vec<String> {
    let l = NAMES.get_or_init(|| Mutex::new(Names { list: vec![], asked: None, asking: false }));
    let mut n = l.lock().unwrap_or_else(|e| e.into_inner());
    if !n.asking && n.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
        n.asking = std::thread::Builder::new()
            .name("microphones".into())
            .spawn(move || {
                let list = look();
                let mut n = l.lock().unwrap_or_else(|e| e.into_inner());
                (n.list, n.asked, n.asking) = (list, Some(Instant::now()), false);
            })
            .is_ok();
    }
    n.list.clone()
}

#[cfg(not(feature = "device"))]
fn look() -> Vec<String> {
    vec![]
}
#[cfg(not(feature = "device"))]
fn device(_: &str) -> Result<Mic, String> {
    Err("This version of the game cannot use a microphone.".into())
}

#[cfg(feature = "device")]
fn look() -> Vec<String> {
    use cpal::traits::HostTrait;
    let mut l: Vec<String> = cpal::default_host().input_devices().into_iter().flatten().filter_map(|d| name_of(&d)).collect();
    l.sort();
    l.dedup();
    l
}
#[cfg(feature = "device")]
fn name_of(d: &cpal::Device) -> Option<String> {
    use cpal::traits::DeviceTrait;
    Some(d.description().ok()?.name().to_string())
}

#[cfg(feature = "device")]
fn device(name: &str) -> Result<Mic, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{ErrorKind, SampleFormat};
    let host = cpal::default_host();
    let chosen = if name.is_empty() { None } else { host.input_devices().into_iter().flatten().find(|d| name_of(d).as_deref() == Some(name)) };
    let instead = !name.is_empty() && chosen.is_none();
    let d = chosen.or_else(|| host.default_input_device()).ok_or("No microphone was found.")?;
    let say = |e: cpal::Error| match e.kind() {
        ErrorKind::PermissionDenied => "This computer does not let the game use the microphone. Its settings for privacy can allow it.".to_string(),
        ErrorKind::DeviceBusy => "Another program keeps the microphone to itself.".to_string(),
        _ => format!("The microphone cannot be used: {e}"),
    };
    let config = d.default_input_config().map_err(say)?;
    let (format, rate) = (config.sample_format(), config.sample_rate());
    let (live, broken) = (Arc::new(Live::default()), Arc::new(AtomicBool::new(false)));
    let (to, status) = (live.clone(), broken.clone());
    let config: cpal::StreamConfig = config.into();
    let stream = match format {
        SampleFormat::F32 => listen::<f32>(&d, config, to, status),
        SampleFormat::F64 => listen::<f64>(&d, config, to, status),
        SampleFormat::I8 => listen::<i8>(&d, config, to, status),
        SampleFormat::I16 => listen::<i16>(&d, config, to, status),
        SampleFormat::I24 => listen::<cpal::I24>(&d, config, to, status),
        SampleFormat::I32 => listen::<i32>(&d, config, to, status),
        SampleFormat::U8 => listen::<u8>(&d, config, to, status),
        SampleFormat::U16 => listen::<u16>(&d, config, to, status),
        SampleFormat::U32 => listen::<u32>(&d, config, to, status),
        f => return Err(format!("The microphone gives samples as {f}, which is not supported.")),
    }
    .map_err(say)?;
    stream.play().map_err(say)?;
    Ok(Mic { live, read: 0, rate, instead, broken, source: Source::Device(stream) })
}

#[cfg(feature = "device")]
fn listen<T: cpal::SizedSample>(d: &cpal::Device, config: cpal::StreamConfig, to: Arc<Live>, status: Arc<AtomicBool>) -> Result<cpal::Stream, cpal::Error>
where
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    use cpal::{ErrorKind, Sample};
    let channels = config.channels.max(1) as usize;
    d.build_input_stream(
        config,
        // The first two channels together: some devices have the voice in only one of them.
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            to.write(data.chunks_exact(channels).map(|f| if channels == 1 { f32::from_sample(f[0]) } else { (f32::from_sample(f[0]) + f32::from_sample(f[1])) * 0.5 }));
        },
        move |e| {
            if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied) {
                status.store(true, Ordering::Relaxed);
            }
        },
        None,
    )
}
