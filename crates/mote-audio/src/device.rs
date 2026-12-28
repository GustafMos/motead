//! Sound device of the desktop systems, through cpal. The game thread leaves the newest frame
//! in a slot; the sound callback picks it up without ever waiting for the game.

use crate::mixer::{Frame, Mixer, MAX_BUSES, MAX_LIVE, MAX_VOICES};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Link {
    /// The newest frame and whether the callback still has to read it.
    slot: Mutex<(Frame, bool)>,
    broken: AtomicBool,
}

pub struct Device {
    link: Arc<Link>,
    stream: Option<Stream>,
    /// Ticks until the next try, and the pause after that.
    retry: u32,
    pause: u32,
    /// The device somebody chose, by its id. Empty: the one the system uses.
    wanted: String,
    /// Plays through another one for as long as the chosen one is away.
    instead: bool,
    looked: Instant,
}

/// Which devices there are. Asking the system can take long, so a thread of its own does it.
#[derive(Default)]
struct Found {
    /// Id and name.
    list: Vec<(String, String)>,
    looking: bool,
}
static FOUND: Mutex<Found> = Mutex::new(Found { list: vec![], looking: false });

/// The devices as they were last seen, id and name, and look again.
pub fn devices() -> Vec<(String, String)> {
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if !found.looking {
        found.looking = std::thread::Builder::new()
            .name("sound devices".into())
            .spawn(|| {
                let list = look();
                let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
                (found.list, found.looking) = (list, false);
            })
            .is_ok();
    }
    found.list.clone()
}

fn look() -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = vec![];
    for d in cpal::default_host().output_devices().into_iter().flatten() {
        let (Ok(id), Ok(about)) = (d.id(), d.description()) else { continue };
        let id = id.to_string();
        if !list.iter().any(|l| l.0 == id) {
            list.push((id, about.name().trim().to_string()));
        }
    }
    list
}

impl Device {
    /// Open the wanted device, or the default one with an empty id. The `Device` is usable either way and keeps trying.
    pub fn open(wanted: &str) -> (Device, Result<String, String>) {
        let mut d = Device { link: Default::default(), stream: None, retry: 0, pause: 120, wanted: wanted.into(), instead: false, looked: Instant::now() };
        let r = d.connect();
        (d, r)
    }

    /// Change to another device; the sound goes on there.
    pub fn choose(&mut self, wanted: &str) {
        if self.wanted != wanted {
            self.wanted = wanted.into();
            (self.stream, self.retry, self.pause) = (None, 0, 120);
        }
    }

    /// The chosen device, or the system's while that one is away or takes nothing.
    fn connect(&mut self) -> Result<String, String> {
        self.instead = false;
        if !self.wanted.is_empty() {
            let chosen = self.wanted.parse().ok().and_then(|id| cpal::default_host().device_by_id(&id));
            if let Some(Ok(name)) = chosen.map(|d| self.connect_to(d)) {
                return Ok(name);
            }
            (self.instead, self.looked) = (true, Instant::now());
        }
        self.connect_to(cpal::default_host().default_output_device().ok_or("no sound device found")?)
    }

    /// Is the chosen device back?
    fn returns(&mut self) -> bool {
        if !self.instead || self.looked.elapsed() < Duration::from_secs(3) {
            return false;
        }
        self.looked = Instant::now();
        devices().iter().any(|d| d.0 == self.wanted)
    }

    fn connect_to(&mut self, device: cpal::Device) -> Result<String, String> {
        // A new link, so that a dying callback of the old stream cannot take our frames.
        self.stream = None;
        self.link = Default::default();
        let fail = |e: cpal::Error| format!("no sound device: {e}");
        let config = device.default_output_config().map_err(fail)?;
        let format = config.sample_format();
        let config: StreamConfig = config.into();
        let link = self.link.clone();
        let stream = match format {
            SampleFormat::F32 => run::<f32>(&device, config, link),
            SampleFormat::F64 => run::<f64>(&device, config, link),
            SampleFormat::I8 => run::<i8>(&device, config, link),
            SampleFormat::I16 => run::<i16>(&device, config, link),
            SampleFormat::I24 => run::<cpal::I24>(&device, config, link),
            SampleFormat::I32 => run::<i32>(&device, config, link),
            SampleFormat::U8 => run::<u8>(&device, config, link),
            SampleFormat::U16 => run::<u16>(&device, config, link),
            SampleFormat::U32 => run::<u32>(&device, config, link),
            f => return Err(format!("the sound device wants samples as {f}, which is not supported")),
        }
        .map_err(fail)?;
        stream.play().map_err(fail)?;
        self.stream = Some(stream);
        Ok(device.id().map(|i| i.to_string()).unwrap_or_else(|_| "default".into()))
    }

    /// Leave a new frame, and reconnect after the device was lost.
    pub fn publish(&mut self, frame: &Frame, ticks: u32) {
        if self.returns() {
            // Tried once for each time it shows up: one that is there and does not open costs a gap in the sound.
            let back = self.connect();
            if self.instead {
                self.looked += Duration::from_secs(60);
            }
            if back.is_err() {
                self.stream = None;
            }
        }
        if self.stream.is_none() || self.link.broken.load(Ordering::Relaxed) {
            self.retry = self.retry.saturating_sub(ticks);
            if self.retry == 0 {
                match self.connect() {
                    Ok(_) => self.pause = 120,
                    Err(_) => {
                        self.retry = self.pause;
                        self.pause = (self.pause * 2).min(3600);
                    }
                }
            }
            if self.stream.is_none() {
                return;
            }
        }
        let mut slot = self.link.slot.lock().unwrap_or_else(|e| e.into_inner());
        // The old frame came back from the callback, so its memory is freed on this thread.
        slot.0.clone_from_frame(frame);
        slot.1 = true;
    }
}

impl Frame {
    /// Copy without giving up the room already reserved.
    fn clone_from_frame(&mut self, f: &Frame) {
        (self.epoch, self.ramp, self.suspended) = (f.epoch, f.ramp, f.suspended);
        self.voices.clear();
        self.voices.extend_from_slice(&f.voices);
        self.lives.clear();
        self.lives.extend_from_slice(&f.lives);
        self.buses.clear();
        self.buses.extend_from_slice(&f.buses);
    }
}

fn run<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: StreamConfig, link: Arc<Link>) -> Result<Stream, cpal::Error> {
    let channels = config.channels.max(1) as usize;
    let mut mixer = Mixer::new(config.sample_rate);
    let mut mine = Frame { voices: Vec::with_capacity(MAX_VOICES), lives: Vec::with_capacity(MAX_LIVE), buses: Vec::with_capacity(MAX_BUSES), ..Default::default() };
    let status = link.clone();
    device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            // If the game is writing right now, its frame is read next time.
            let new = link.slot.try_lock().ok().filter(|s| s.1).map(|mut s| {
                std::mem::swap(&mut s.0, &mut mine);
                s.1 = false;
            });
            if new.is_some() {
                mixer.sync(&mine);
            }
            let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
            for part in data.chunks_mut(256 * channels) {
                let n = part.len() / channels;
                mixer.render(&mut l[..n], &mut r[..n]);
                for (i, frame) in part.chunks_exact_mut(channels).enumerate() {
                    if channels == 1 {
                        frame[0] = T::from_sample((l[i] + r[i]) * 0.5);
                        continue;
                    }
                    for (c, s) in frame.iter_mut().enumerate() {
                        *s = T::from_sample(match c {
                            0 => l[i],
                            1 => r[i],
                            _ => 0.0,
                        });
                    }
                }
            }
        },
        move |e| {
            if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied) {
                status.broken.store(true, Ordering::Relaxed);
            }
        },
        None,
    )
}
