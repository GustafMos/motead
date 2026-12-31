//! The speed of every session as a table that spreadsheets open: a line every ten seconds, what the computer is, and each
//! stutter with its cause.

use super::{Cost, Sum, STUTTER};
use mote_core::Settings;
use mote_render::{CardTime, Renderer};
use std::io::Write;
use std::path::PathBuf;

const EVERY: f64 = 10.0;
/// Files that stay; older ones are deleted.
const KEPT: usize = 60;
const STUTTERS: usize = 300;
const HEAD: &str = "seconds,pictures_a_second,typical_ms,slowest_5_percent_ms,slowest_1_percent_ms,worst_ms,stutters,game_ms,scripts_ms,preparing_ms,waiting_ms,card_ms,card_shadows_ms,card_world_ms,card_effects_ms,card_interface_ms,limited_by,picture_level,automatic,width,height,triangles,calls,memory_mb,card_memory_mb,game_says,pixels_3d,on_battery,tools_ms";

/// What a line says besides times.
pub struct Facts {
    pub level: usize,
    pub automatic: bool,
    pub size: (u32, u32),
    /// Of the 3D picture.
    pub pixels: u32,
    pub battery: bool,
    pub triangles: u64,
    pub calls: u32,
    pub card: Option<CardTime>,
    pub memory: f64,
    pub card_memory: Option<f64>,
    pub own: String,
}

pub struct Log {
    dir: PathBuf,
    file: Option<std::fs::File>,
    /// Something did not work once; then this session has no log.
    broken: bool,
    next: f64,
    times: Vec<f64>,
    sum: Sum,
    all: Vec<f32>,
    /// Milliseconds of the middle picture in the last line.
    typical: f64,
    stutters: usize,
    stutters_now: usize,
    notes: Vec<String>,
}

/// The value below which the share `q` of a sorted list lies.
fn at<T: Copy + Default>(sorted: &[T], q: f64) -> T {
    sorted.get(((sorted.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or_default()
}

impl Log {
    pub fn new(dir: PathBuf) -> Log {
        Log { dir, file: None, broken: false, next: EVERY, times: vec![], sum: Sum::default(), all: vec![], typical: 0.0, stutters: 0, stutters_now: 0, notes: vec![] }
    }

    pub fn picture(&mut self, c: &Cost) {
        self.times.push(c.whole);
        self.sum.add(c, None);
        // Ten hours at 60 a second.
        if self.all.len() < 2_200_000 {
            self.all.push(c.whole as f32);
        }
        // Where every picture takes long, only much longer ones are worth a line.
        if c.whole >= STUTTER.max(self.typical * 2.0) {
            self.stutters += 1;
            self.stutters_now += 1;
            if self.stutters <= STUTTERS {
                let most = c.parts.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|(n, v)| format!(", most of it {n} {v:.0}")).unwrap_or_default();
                self.note(&format!("stutter of {:.0} ms: game {:.0}{most}; preparing the picture {:.0}; waiting {:.0}; tools {:.0}", c.whole, c.game, c.picture, c.wait, c.tools));
            }
        }
    }

    /// A remark for the next time something is written.
    pub fn note(&mut self, t: &str) {
        if self.notes.len() < 100 {
            self.notes.push(t.into());
        }
    }

    pub fn due(&self, t: f64) -> bool {
        !self.broken && t >= self.next && !self.times.is_empty()
    }

    pub fn write(&mut self, s: &Settings, r: Option<&Renderer>, t: f64, f: Facts) {
        self.next = t + EVERY;
        let mut out = String::new();
        if self.file.is_none() {
            let done = std::fs::create_dir_all(&self.dir).and_then(|()| std::fs::File::create(self.dir.join(format!("{}.csv", super::report::stamp()))));
            let Ok(file) = done else { return self.broken = true };
            self.file = Some(file);
            self.tidy();
            let card = r.map(|r| format!("{}, driver {}", r.adapter(), r.driver())).unwrap_or_default();
            let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
            out += &format!("# {} {}, engine {}, {} {}, {cores} threads, {card}\n{HEAD}\n", s.name, s.version, env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
        }
        self.times.sort_by(f64::total_cmp);
        let times = std::mem::take(&mut self.times);
        self.typical = at(&times, 0.5);
        let mut sum = std::mem::take(&mut self.sum).mean();
        sum.card = f.card;
        let c = &sum.cost;
        let card = f.card.map_or(",,,,".into(), |t| format!("{:.2},{:.2},{:.2},{:.2},{:.2}", t.sum(), t.shadows, t.world, t.effects, t.flat));
        for n in std::mem::take(&mut self.notes) {
            out += &format!("# {n}\n");
        }
        out += &format!(
            "{t:.0},{:.1},{:.1},{:.1},{:.1},{:.1},{},{:.2},{:.2},{:.2},{:.2},{card},{},{},{},{},{},{},{},{:.0},{},\"{}\",{},{},{:.2}\n",
            1000.0 / c.whole.max(1e-6), at(&times, 0.5), at(&times, 0.95), at(&times, 0.99), at(&times, 1.0), std::mem::take(&mut self.stutters_now),
            c.game, c.parts.get("scripts").copied().unwrap_or(0.0), c.picture, c.wait,
            sum.limit().replace(',', ""), f.level, f.automatic, f.size.0, f.size.1, f.triangles, f.calls, f.memory,
            f.card_memory.map_or(String::new(), |m| format!("{m:.0}")), f.own.replace('"', "'").replace('\n', " "), f.pixels, f.battery, c.tools,
        );
        self.put(&out);
    }

    fn put(&mut self, text: &str) {
        if self.file.as_mut().is_some_and(|f| f.write_all(text.as_bytes()).is_err()) {
            (self.file, self.broken) = (None, true);
        }
    }

    fn tidy(&self) {
        let mut all: Vec<PathBuf> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "csv")).collect();
        // Their names are dates.
        all.sort();
        for old in &all[..all.len().saturating_sub(KEPT)] {
            let _ = std::fs::remove_file(old);
        }
    }

    pub fn finish(&mut self) {
        if self.file.is_none() || self.all.is_empty() {
            return;
        }
        let mut all = std::mem::take(&mut self.all);
        all.sort_by(f32::total_cmp);
        let sum: f64 = all.iter().map(|v| *v as f64).sum();
        let mut out: String = std::mem::take(&mut self.notes).iter().map(|n| format!("# {n}\n")).collect();
        out += &format!(
            "# whole session: {:.0} s, {:.1} pictures a second, typical {:.1} ms, slowest 1 percent {:.1} ms, worst {:.0} ms, {} stutters\n",
            sum / 1000.0, all.len() as f64 * 1000.0 / sum.max(1e-6), at(&all, 0.5), at(&all, 0.99), at(&all, 1.0), self.stutters,
        );
        self.put(&out);
        self.file = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_becomes_a_table() {
        let dir = std::env::temp_dir().join(format!("mote-measured-{}", std::process::id()));
        let mut l = Log::new(dir.clone());
        let ordinary = Cost { whole: 10.0, game: 2.0, picture: 3.0, wait: 5.0, tools: 0.0, parts: [("scripts", 1.5)].into() };
        (0..990).for_each(|_| l.picture(&ordinary));
        l.picture(&Cost { whole: 100.0, game: 90.0, parts: [("land", 80.0), ("scripts", 5.0)].into(), ..Default::default() });
        assert!(!l.due(9.0) && l.due(10.0));
        let facts = || Facts { level: 2, automatic: true, size: (1920, 1080), pixels: 2_000_000, battery: false, triangles: 1_000_000, calls: 500, card: None, memory: 900.0, card_memory: None, own: "Place: \"home\", 3".into() };
        l.write(&Settings::default(), None, 10.0, facts());
        assert!(!l.due(15.0));
        l.finish();
        let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        let text = std::fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert!(lines[2].contains("stutter of 100 ms: game 90, most of it land 80"), "{text}");
        assert!(lines[3].starts_with("10,99.1,10.0,10.0,10.0,100.0,1,"), "{text}");
        // The text at the end is one field with a comma in it.
        assert_eq!(lines[3].split(',').count(), HEAD.split(',').count() + 1, "{text}");
        assert!(lines[4].contains("typical 10.0 ms") && lines[4].ends_with("1 stutters"), "{text}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
