//! Sounds in memory. A clip knows its exact length at once and gets its samples in blocks: the
//! first when it is played, the rest a block per tick, so long music never stalls a tick, even
//! on the web where everything shares one thread. The mixer reads finished blocks without locks.

use crate::music::{Player, Song};
use crate::synth::{key_of, Patch, RATE};
use mote_core::registry::suggest;
use mote_core::{Value, World};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, OnceLock};
use symphonia::core::audio::{AudioBufferRef, SampleBuffer, SignalSpec};
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Frames per block; about a third of a second.
pub const BLOCK: usize = 16_384;
/// Decoded sound kept for replaying before the oldest unused clips are dropped.
const BUDGET_BYTES: usize = 128 << 20;

/// All that game state depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub rate: u32,
    /// Whole length in frames, including notes that ring after `loop_end`.
    pub frames: u64,
    pub loop_start: u64,
    pub loop_end: u64,
}

impl Info {
    fn whole(rate: u32, frames: usize) -> Self {
        Info { rate, frames: frames as u64, loop_start: 0, loop_end: frames as u64 }
    }
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / self.rate as f64
    }
}

pub struct Clip {
    pub info: Info,
    pub channels: usize,
    /// Samples of a block, channel after channel.
    blocks: Box<[OnceLock<Box<[i16]>>]>,
}

impl Clip {
    fn new(info: Info, channels: usize) -> Self {
        Clip { info, channels, blocks: (0..(info.frames as usize).div_ceil(BLOCK)).map(|_| OnceLock::new()).collect() }
    }
    /// One channel of a block, or `None` while it is not decoded yet.
    pub fn block(&self, i: usize, channel: usize) -> Option<&[i16]> {
        let b = self.blocks.get(i)?.get()?;
        let n = b.len() / self.channels;
        Some(&b[channel * n..(channel + 1) * n])
    }
    fn bytes(&self) -> usize {
        self.blocks.iter().filter_map(|b| b.get()).map(|b| b.len() * 2).sum()
    }
    /// All samples as f32 per channel; what is not decoded yet is silent.
    pub fn samples(&self) -> Vec<Vec<f32>> {
        (0..self.channels)
            .map(|c| {
                let mut v = Vec::with_capacity(self.info.frames as usize);
                for i in 0..self.blocks.len() {
                    let end = (self.info.frames as usize).min((i + 1) * BLOCK);
                    if let Some(b) = self.block(i, c) {
                        v.extend(b.iter().map(|s| *s as f32 / 32768.0));
                    }
                    v.resize(end, 0.0);
                }
                v
            })
            .collect()
    }
}

enum Source {
    File(Arc<[u8]>, String),
    Synth(Box<Patch>),
    Song(Box<Song>),
}

enum Filler {
    File(Box<FileDecoder>),
    /// Rendered whole; effects are short.
    Synth(Vec<Vec<f32>>, usize),
    Song(Box<Player>),
}

struct Entry {
    clip: Arc<Clip>,
    source: Source,
    filler: Option<Filler>,
    filled: usize,
    used: u64,
}

impl Entry {
    fn open(source: Source) -> Result<Entry, String> {
        let (info, channels) = match &source {
            Source::File(bytes, path) => FileDecoder::probe(bytes, path)?,
            Source::Synth(p) => (Info { loop_end: p.loop_end() as u64, ..Info::whole(RATE, p.frames(None)) }, 1 + p.stereo() as usize),
            Source::Song(s) => {
                (Info { rate: RATE, frames: s.frames as u64, loop_start: s.loop_start as u64, loop_end: s.loop_end as u64 }, 1 + s.stereo() as usize)
            }
        };
        Ok(Entry { clip: Arc::new(Clip::new(info, channels)), source, filler: None, filled: 0, used: 0 })
    }
    fn done(&self) -> bool {
        self.filled >= self.clip.blocks.len()
    }
    /// Produce the next block.
    fn fill(&mut self) {
        if self.done() {
            return;
        }
        let filler = self.filler.get_or_insert_with(|| match &self.source {
            Source::File(b, path) => Filler::File(Box::new(FileDecoder::open(b, path).expect("probed before"))),
            Source::Synth(p) => Filler::Synth(p.render(1.0, None), 0),
            Source::Song(s) => Filler::Song(Box::new(Player::new((**s).clone()))),
        });
        let n = BLOCK.min(self.clip.info.frames as usize - self.filled * BLOCK);
        let mut out = vec![vec![0.0f32; n]; self.clip.channels];
        match filler {
            Filler::File(d) => d.fill(&mut out),
            Filler::Song(p) => p.fill(&mut out),
            Filler::Synth(all, at) => {
                out.iter_mut().zip(all).for_each(|(o, a)| o.copy_from_slice(&a[*at..*at + n]));
                *at += n;
            }
        }
        let data = out.iter().flatten().map(|x| (x * 32768.0).round().clamp(-32768.0, 32767.0) as i16).collect();
        let _ = self.clip.blocks[self.filled].set(data);
        self.filled += 1;
        if self.done() {
            self.filler = None;
        }
    }
}

/// Names a sound: `file:<path>`, `synth:<json>` or `music:<json>`.
pub type Key = Arc<str>;

pub fn file_key(path: &str) -> Key {
    format!("file:{path}").into()
}
pub fn map_key(kind: &str, v: &Value) -> Key {
    format!("{kind}:{}", key_of(v)).into()
}
/// Short form for logs and listings.
pub fn label(key: &str) -> String {
    let (kind, rest) = key.split_once(':').unwrap_or(("", key));
    if kind == "file" {
        return rest.into();
    }
    match serde_json::from_str::<serde_json::Value>(rest).ok().and_then(|j| j["preset"].as_str().map(String::from)) {
        Some(p) => format!("{kind}:{p}"),
        None if rest.chars().count() > 60 => format!("{kind}:{}...", rest.chars().take(60).collect::<String>()),
        None => key.into(),
    }
}

/// Loaded sounds by key.
#[derive(Default)]
pub struct Clips {
    map: BTreeMap<Key, Entry>,
    clock: u64,
}

impl Clips {
    /// Length and loop points, loading the sound if needed.
    pub fn info(&mut self, w: &World, key: &Key) -> Result<Info, String> {
        if !self.map.contains_key(key) {
            let (kind, rest) = key.split_once(':').unwrap_or(("", key));
            let map = || serde_json::from_str(rest).map(|j| Value::from_json(&j)).map_err(|e| format!("{kind}: {e}"));
            let source = match kind {
                "file" => {
                    let bytes = w.assets.read(rest).ok_or_else(|| {
                        let files = w.assets.list();
                        let sounds = files.iter().map(String::as_str).filter(|f| [".ogg", ".wav", ".mp3", ".flac"].iter().any(|e| f.to_ascii_lowercase().ends_with(e)));
                        let hint = suggest(rest, sounds).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                        format!("sound file `{rest}` not found.{hint}")
                    })?;
                    Source::File(bytes, rest.into())
                }
                "synth" => Source::Synth(Box::new(Patch::parse(&map()?)?)),
                _ => Source::Song(Box::new(Song::parse(&map()?)?)),
            };
            self.map.insert(key.clone(), Entry::open(source)?);
        }
        Ok(self.map[key].clip.info)
    }

    /// The clip of a key that `info` accepted, decoded up to `frame` at least.
    pub fn ready(&mut self, key: &Key, frame: u64) -> Option<Arc<Clip>> {
        self.clock += 1;
        let e = self.map.get_mut(key)?;
        e.used = self.clock;
        let want = (frame as usize / BLOCK + 1).min(e.clip.blocks.len());
        while e.filled < want {
            e.fill();
        }
        Some(e.clip.clone())
    }

    /// Clip as it is, without decoding.
    pub fn get(&mut self, key: &Key) -> Option<Arc<Clip>> {
        self.clock += 1;
        let clock = self.clock;
        self.map.get_mut(key).map(|e| {
            e.used = clock;
            e.clip.clone()
        })
    }

    /// Decode a little of a clip in use: one block, or a few while playback is ahead of it.
    pub fn catch_up(&mut self, key: &Key, frame: u64) {
        let Some(e) = self.map.get_mut(key) else { return };
        let want = (frame as usize / BLOCK + 1).min(e.clip.blocks.len());
        for _ in 0..want.saturating_sub(e.filled).clamp(1, 4) {
            e.fill();
        }
    }

    /// Drop the samples of sounds not used for longest while there are too many.
    pub fn trim(&mut self) {
        self.trim_to(BUDGET_BYTES);
    }

    fn trim_to(&mut self, budget: usize) {
        let mut total: usize = self.map.values().map(|e| e.clip.bytes()).sum();
        while total > budget {
            // Clips held by a mixer have more than one owner; freeing them there could block it.
            let oldest = self.map.values_mut().filter(|e| e.filled > 0 && Arc::strong_count(&e.clip) == 1).min_by_key(|e| e.used);
            let Some(e) = oldest else { return };
            total -= e.clip.bytes();
            e.clip = Arc::new(Clip::new(e.clip.info, e.clip.channels));
            e.filler = None;
            e.filled = 0;
        }
    }

    /// Forget a changed file, or everything when `path` is empty.
    pub fn forget(&mut self, path: &str) {
        self.map.retain(|k, _| !path.is_empty() && **k != *file_key(path));
    }
}

/// Decodes a sound file from start to end to one or two channels.
struct FileDecoder {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    /// Decoded frames not handed out yet, per channel.
    rest: Vec<Vec<f32>>,
    buf: Option<(SampleBuffer<f32>, SignalSpec, u64)>,
}

impl FileDecoder {
    fn open(bytes: &Arc<[u8]>, path: &str) -> Result<Self, String> {
        let fail = |e: Error| format!("{path}: cannot read this sound: {e}. Use ogg (Vorbis), wav (PCM), mp3 or flac");
        let mut hint = Hint::new();
        if let Some((_, ext)) = path.rsplit_once('.') {
            hint.with_extension(&ext.to_ascii_lowercase());
        }
        let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes.clone())), Default::default());
        let options = FormatOptions { enable_gapless: true, ..Default::default() };
        let reader = symphonia::default::get_probe().format(&hint, stream, &options, &MetadataOptions::default()).map_err(fail)?.format;
        let track = reader.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or_else(|| format!("{path}: no sound in this file"))?;
        let decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(fail)?;
        Ok(FileDecoder { track: track.id, reader, decoder, rest: vec![], buf: None })
    }

    /// Exact length, by walking the packets without decoding them.
    fn probe(bytes: &Arc<[u8]>, path: &str) -> Result<(Info, usize), String> {
        let mut d = Self::open(bytes, path)?;
        let params = d.decoder.codec_params().clone();
        let mut frames = 0u64;
        while let Ok(p) = d.reader.next_packet() {
            if p.track_id() == d.track {
                frames += p.dur;
            }
        }
        let rate = params.sample_rate.unwrap_or(0);
        if frames == 0 || !(1000..=768_000).contains(&rate) {
            return Err(format!("{path}: the file is damaged or empty (length {frames} frames, {rate} Hz)"));
        }
        // The header may not say how many channels there are; the first packets do.
        let channels = match params.channels {
            Some(c) => c.count(),
            None => {
                let mut d = Self::open(bytes, path)?;
                d.decode();
                d.rest.len()
            }
        };
        Ok((Info::whole(rate, frames as usize), channels.clamp(1, 2)))
    }

    /// Append one packet to `rest`; false at the end.
    fn decode(&mut self) -> bool {
        loop {
            let Ok(packet) = self.reader.next_packet() else { return false };
            if packet.track_id() != self.track {
                continue;
            }
            let decoded: AudioBufferRef = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
                Err(_) => return false,
            };
            let (spec, capacity) = (*decoded.spec(), decoded.capacity() as u64);
            if self.buf.as_ref().is_none_or(|b| b.1 != spec || b.2 < capacity) {
                self.buf = Some((SampleBuffer::new(capacity, spec), spec, capacity));
            }
            let buf = &mut self.buf.as_mut().unwrap().0;
            buf.copy_interleaved_ref(decoded);
            let n = spec.channels.count().max(1);
            self.rest.resize(n.min(2), vec![]);
            for frame in buf.samples().chunks_exact(n) {
                // More than two channels: the others go to both sides.
                let extra = frame.iter().skip(2).sum::<f32>() * 0.5;
                for (c, r) in self.rest.iter_mut().enumerate() {
                    r.push(frame[c] + extra);
                }
            }
            return true;
        }
    }

    /// Fill `out`, with silence after the end of the file.
    fn fill(&mut self, out: &mut [Vec<f32>]) {
        let n = out[0].len();
        while self.rest.first().is_none_or(|r| r.len() < n) && self.decode() {}
        for (c, o) in out.iter_mut().enumerate() {
            if let Some(r) = self.rest.get(c.min(self.rest.len().saturating_sub(1))) {
                let m = n.min(r.len());
                o[..m].copy_from_slice(&r[..m]);
            }
        }
        for r in &mut self.rest {
            r.drain(..n.min(r.len()));
        }
    }
}
