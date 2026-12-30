//! Turns `music` maps into sound: rows of note names, played by synth instruments.
//! Notes are rendered block by block, so a long song never stalls the game, and equal notes
//! are rendered once.

use crate::synth::{soft_clip, Patch, RATE};
use mote_core::resources::resource_def;
use mote_core::Value;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

const MAX_SECONDS: f64 = 1800.0;

#[derive(Clone, Debug)]
struct Note {
    start: usize,
    end: usize,
    instrument: usize,
    /// Frequency factor for the instrument; 1 plays its own pitch.
    pitch: f64,
    gain: f32,
}

/// A song with every note placed.
#[derive(Clone, Debug)]
pub struct Song {
    notes: Vec<Note>,
    instruments: Vec<Patch>,
    volume: f32,
    /// Frames where a loop returns to and where it wraps; what follows are ringing notes.
    pub loop_start: usize,
    pub loop_end: usize,
    pub frames: usize,
}

/// Frequency of a note name such as `C4`, `F#3` or `Eb5`; A4 is 440 Hz.
pub fn note_freq(name: &str) -> Option<f64> {
    let mut c = name.chars();
    let mut semi = match c.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let mut rest = c.as_str();
    if let Some(r) = rest.strip_prefix('#') {
        (semi, rest) = (semi + 1, r);
    } else if let Some(r) = rest.strip_prefix('b') {
        (semi, rest) = (semi - 1, r);
    }
    let octave: i32 = rest.parse().ok().filter(|o| (-1..=9).contains(o))?;
    Some(440.0 * libm::pow(2.0, (semi - 9 + (octave - 4) * 12) as f64 / 12.0))
}

enum Token {
    Rest,
    Hold,
    /// Frequencies; `None` is `x`.
    Play(Vec<Option<f64>>, f32),
}

fn token(t: &str) -> Result<Token, String> {
    match t {
        "." => return Ok(Token::Rest),
        "-" => return Ok(Token::Hold),
        _ => {}
    }
    let (body, gain) = if let Some(b) = t.strip_suffix('!') {
        (b, 1.4)
    } else if let Some(b) = t.strip_suffix('?') {
        (b, 0.5)
    } else {
        (t, 1.0)
    };
    let one = |n: &str| match n {
        "x" | "X" => Ok(None),
        n => note_freq(n).map(Some).ok_or_else(|| format!("`{n}` is not a note. Use C4, F#3, Eb5, x, - (hold), . (rest), C4+E4 (chord), C4! (loud), C4? (soft)")),
    };
    Ok(Token::Play(body.split('+').map(one).collect::<Result<_, _>>()?, gain))
}

impl Song {
    pub fn parse(v: &Value) -> Result<Song, String> {
        let def = resource_def("music").expect("music schema");
        let v = def.check(v.clone())?;
        let get = |k: &str| def.field(&v, k);
        let (tempo, steps) = (get("tempo").as_f64(), get("steps").as_i64());
        if !(10.0..=1000.0).contains(&tempo) || !(1..=64).contains(&steps) {
            return Err(format!("music: tempo must be 10..1000 and steps 1..64, got {tempo} and {steps}"));
        }
        let swing = get("swing").as_f64();
        if !(0.0..=0.5).contains(&swing) {
            return Err(format!("music.swing must be between 0 and 0.5, got {swing}"));
        }
        let volume = get("volume").as_f64();
        if !(0.0..=1.0).contains(&volume) {
            return Err(format!("music.volume must be between 0 and 1, got {volume}"));
        }
        let transpose = libm::pow(2.0, get("transpose").as_f64() / 12.0);
        let step_len = 60.0 / tempo / steps as f64 * RATE as f64;
        let at = |s: usize| {
            let late = if s % 2 == 1 { swing } else { 0.0 };
            libm::round((s as f64 + late) * step_len) as usize
        };

        let map = |k: &str| get(k).as_map().cloned().unwrap_or_default();
        let mut names = BTreeMap::new();
        let mut instruments = vec![];
        for (name, synth) in map("instruments") {
            names.insert(name.clone(), instruments.len());
            instruments.push(Patch::parse(&synth).map_err(|e| format!("music.instruments.{name}: {e}"))?);
        }
        let mut patterns: BTreeMap<String, Vec<(usize, Vec<Token>)>> = BTreeMap::new();
        for (name, rows) in map("patterns") {
            let rows = rows.as_map().ok_or_else(|| format!("music.patterns.{name} must be a map of rows such as {{\"bass\": \"C2 - . C2\"}}"))?;
            let mut out = vec![];
            for (inst, row) in rows {
                let i = *names.get(inst).ok_or_else(|| format!("music.patterns.{name}: no instrument `{inst}`. Instruments: {}", names.keys().cloned().collect::<Vec<_>>().join(", ")))?;
                let tokens = row.as_str().split_whitespace().filter(|t| *t != "|").enumerate();
                let tokens = tokens.map(|(s, t)| token(t).map_err(|e| format!("music.patterns.{name}.{inst}: step {}: {e}", s + 1))).collect::<Result<Vec<_>, _>>()?;
                if tokens.is_empty() {
                    return Err(format!("music.patterns.{name}.{inst} must be a text of steps such as \"C2 - . C2\""));
                }
                out.push((i, tokens));
            }
            patterns.insert(name, out);
        }
        let mut order: Vec<String> = get("order").as_list().iter().map(|v| v.as_str().to_string()).collect();
        if order.is_empty() {
            order = patterns.keys().cloned().collect();
        }

        let mut notes: Vec<Note> = vec![];
        // Notes per instrument that may still be held, and the step where they end.
        let mut open: Vec<(usize, Vec<usize>)> = vec![(0, vec![]); instruments.len()];
        let (mut step, mut loop_step) = (0usize, 0usize);
        let loop_from = get("loop_from").as_i64();
        if loop_from < 0 || (loop_from > 0 && loop_from as usize >= order.len()) {
            return Err(format!("music.loop_from is {loop_from}, but `order` has entries 0..{}", order.len().saturating_sub(1)));
        }
        for (entry, text) in order.iter().enumerate() {
            if entry == loop_from as usize {
                loop_step = step;
            }
            let mut rows = vec![];
            for name in text.split('+').map(str::trim) {
                rows.extend(patterns.get(name).ok_or_else(|| format!("music.order[{entry}]: no pattern `{name}`. Patterns: {}", patterns.keys().cloned().collect::<Vec<_>>().join(", ")))?);
            }
            let len = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
            if at(step + len) as f64 > MAX_SECONDS * RATE as f64 {
                return Err(format!("music: longer than {MAX_SECONDS} s"));
            }
            for (inst, tokens) in rows {
                for s in 0..len {
                    let now = step + s;
                    match &tokens[s % tokens.len()] {
                        Token::Rest => {}
                        Token::Hold => {
                            let (end, held) = &mut open[*inst];
                            if *end == now {
                                *end = now + 1;
                                held.iter().for_each(|n| notes[*n].end = at(now + 1));
                            }
                        }
                        Token::Play(freqs, gain) => {
                            open[*inst] = (now + 1, (notes.len()..notes.len() + freqs.len()).collect());
                            for f in freqs {
                                let pitch = f.map_or(1.0, |f| f * transpose / instruments[*inst].freq);
                                notes.push(Note { start: at(now), end: at(now + 1), instrument: *inst, pitch, gain: *gain });
                            }
                        }
                    }
                }
            }
            step += len;
        }
        if step == loop_step {
            return Err("music: nothing to play; `patterns` needs at least one row".into());
        }
        notes.sort_by_key(|n| n.start);
        let (loop_start, loop_end) = (libm::round(loop_step as f64 * step_len) as usize, libm::round(step as f64 * step_len) as usize);
        let ring = notes.iter().map(|n| n.start + instruments[n.instrument].frames(Some(n.gate()))).max().unwrap_or(0);
        Ok(Song { notes, instruments, volume: volume as f32, loop_start, loop_end, frames: ring.max(loop_end) })
    }

    pub fn stereo(&self) -> bool {
        self.instruments.iter().any(Patch::stereo)
    }
}

impl Note {
    fn gate(&self) -> f64 {
        self.end.saturating_sub(self.start) as f64 / RATE as f64
    }
}

/// A rendered note, one or two channels.
type Sound = Rc<Vec<Vec<f32>>>;

/// Renders a song from start to end in pieces of any size.
pub struct Player {
    song: Song,
    at: usize,
    next: usize,
    ringing: Vec<(usize, f32, Sound)>,
    cache: HashMap<(usize, u64, usize), Sound>,
}

impl Player {
    pub fn new(song: Song) -> Self {
        Player { song, at: 0, next: 0, ringing: vec![], cache: HashMap::new() }
    }
    /// Fill `out` (one or two channels) with the next frames.
    pub fn fill(&mut self, out: &mut [Vec<f32>]) {
        let (from, to) = (self.at, self.at + out[0].len());
        out.iter_mut().flatten().for_each(|x| *x = 0.0);
        while let Some(n) = self.song.notes.get(self.next).filter(|n| n.start < to) {
            let patch = &self.song.instruments[n.instrument];
            // Decaying instruments ignore the length of the note, so one rendering serves all.
            let gate = if patch.frames(Some(0.0)) == patch.frames(Some(9.0)) { 0 } else {
                // To the millisecond: steps fall a sample apart, which nobody hears.
                (n.end - n.start) / (RATE as usize / 1000)
            };
            let sound = self.cache.entry((n.instrument, n.pitch.to_bits(), gate)).or_insert_with(|| Rc::new(patch.render(n.pitch, Some(n.gate()))));
            self.ringing.push((n.start, n.gain * self.song.volume, sound.clone()));
            self.next += 1;
        }
        for (start, gain, sound) in &self.ringing {
            let (a, b) = (from.max(*start), to.min(start + sound[0].len()));
            for (c, o) in out.iter_mut().enumerate() {
                let s = &sound[c.min(sound.len() - 1)];
                for t in a..b.max(a) {
                    o[t - from] += s[t - start] * gain;
                }
            }
        }
        self.ringing.retain(|(start, _, s)| start + s[0].len() > to);
        out.iter_mut().flatten().for_each(|x| *x = soft_clip(*x));
        self.at = to;
    }
}
