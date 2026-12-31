//! What test versions show about themselves: pictures a second, where the time goes, errors of scripts, and a report for
//! the developers. For people: `docs/MEASURING.md`.
//!
//! [`Gauge`] belongs to the player, not to the game: the state of the game never contains any of it, and it only reads. What
//! the game adds comes from its method `GetDebugText`. Nothing leaves the computer; files go into one folder ([`log`],
//! [`report`]).

mod compare;
mod log;
mod report;

use crate::play::Session;
use log::Log;
use mote_core::draw::DrawList;
use mote_core::glam::Vec4;
use mote_core::input::InputEvent;
use mote_core::world::{Level, Meter};
use mote_core::{Settings, World};
use mote_render::{CardTime, Renderer};
use mote_runtime::overlay::Overlay;
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

/// Steps through what is shown, writes a report, and compares ways of drawing. A game that binds one of them keeps it.
const VIEW: &str = "F7";
const REPORT: &str = "F8";
const COMPARE: &str = "F9";

const PAGE: &[(&str, &str)] = &[
    ("main.scene", "[Node] Overlay\n  [UILayer] Page\n    document = \"page.html\"\n"),
    ("page.html", include_str!("page.html")),
    ("page.css", include_str!("page.css")),
];

/// Seconds between new numbers.
const FRESH: f64 = 0.5;
/// The worst picture is that of so many seconds.
const LATELY: f64 = 5.0;
/// After the start or a pause times say nothing.
const SETTLE: f64 = 2.0;
/// Milliseconds from which a picture is felt as a stutter.
const STUTTER: f64 = 50.0;
/// Milliseconds below which nobody needs more speed.
const FINE: f64 = 21.0;
/// Pictures in the graph, and milliseconds at its upper edge.
const BARS: usize = 170;
const TALL: f64 = 50.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Off,
    Small,
    Full,
}

impl Shown {
    const ALL: [(Shown, &'static str); 3] = [(Shown::Off, "off"), (Shown::Small, "small"), (Shown::Full, "full")];
    fn next(self) -> Shown {
        match self {
            Shown::Off => Shown::Small,
            Shown::Small => Shown::Full,
            Shown::Full => Shown::Off,
        }
    }
    fn name(self) -> &'static str {
        Self::ALL.iter().find(|s| s.0 == self).map_or("", |s| s.1)
    }
}

/// Milliseconds that one picture took.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cost {
    /// From the start of this picture to the start of the next one.
    pub whole: f64,
    /// All ticks of the game that were due, and their parts by [`Meter`].
    pub game: f64,
    pub parts: BTreeMap<&'static str, f64>,
    /// The processor prepared the picture.
    pub picture: f64,
    /// The processor waited for the window.
    pub wait: f64,
    /// The tools of a test version, such as the recording of a test.
    pub tools: f64,
}

/// Sums of many pictures.
#[derive(Clone, Debug, Default)]
pub(crate) struct Sum {
    pub pictures: u32,
    pub cost: Cost,
    pub card: Option<CardTime>,
}

impl Sum {
    fn add(&mut self, c: &Cost, card: Option<CardTime>) {
        self.pictures += 1;
        let s = &mut self.cost;
        (s.whole, s.game, s.picture, s.wait, s.tools) = (s.whole + c.whole, s.game + c.game, s.picture + c.picture, s.wait + c.wait, s.tools + c.tools);
        c.parts.iter().for_each(|(k, v)| *s.parts.entry(k).or_default() += v);
        if let Some(c) = card {
            let t = self.card.get_or_insert_with(CardTime::default);
            (t.shadows, t.world, t.effects, t.flat) = (t.shadows + c.shadows, t.world + c.world, t.effects + c.effects, t.flat + c.flat);
        }
    }
    /// Of one picture on average.
    fn mean(&self) -> Sum {
        let k = 1.0 / self.pictures.max(1) as f64;
        let c = &self.cost;
        let cost = Cost { whole: c.whole * k, game: c.game * k, parts: c.parts.iter().map(|(n, v)| (*n, v * k)).collect(), picture: c.picture * k, wait: c.wait * k, tools: c.tools * k };
        Sum { pictures: self.pictures, cost, card: self.card.map(|c| CardTime { shadows: c.shadows * k, world: c.world * k, effects: c.effects * k, flat: c.flat * k }) }
    }
    /// Who has the most to do, for people.
    fn limit(&self) -> &'static str {
        let c = &self.cost;
        if c.whole <= 0.0 {
            ""
        } else if c.whole < FINE {
            "nothing, it is fast enough"
        } else if self.card.is_some_and(|t| t.sum() > c.whole * 0.6) {
            // Then the processor may wait for it at many places, also while it prepares the picture.
            "the graphics card"
        } else if self.card.is_none() && c.wait > c.whole * 0.5 {
            // Its clock is not known, but the processor has nothing to do and waits.
            "the graphics card, as it seems"
        } else if c.tools > c.whole * 0.5 {
            "the tools of this test version"
        } else if c.game > c.picture {
            "the processor, with the game"
        } else {
            "the processor, with the picture"
        }
    }
}

struct Notice {
    kind: &'static str,
    from: String,
    text: String,
    hint: String,
    until: f64,
    /// The entry of the log that it tells of.
    entry: Option<u64>,
}

pub struct Gauge {
    dir: PathBuf,
    shown: Shown,
    ui: Option<Overlay>,
    log: Log,
    /// Seconds since the start.
    t: f64,
    /// Times count from then on.
    from: f64,
    /// Nobody saw the last picture.
    unseen: bool,
    cost: Cost,
    /// Lately: when, and milliseconds.
    times: VecDeque<(f64, f64)>,
    now: Sum,
    mean: Sum,
    fresh_at: f64,
    data: Json,
    /// `data` is not on screen yet.
    changed: bool,
    notices: Vec<Notice>,
    /// Entries of the log up to this one were looked at.
    seen: u64,
    errors: usize,
    /// The next picture is drawn without tools, then goes into a report.
    clean: bool,
    /// The next picture says that ways of drawing will be compared, and the one after it does so.
    compare: Option<bool>,
    keys_until: f64,
    /// Level that the picture has by itself, and how often the screen changes. The window knows them.
    pub level: usize,
    pub refresh: f64,
}

impl Gauge {
    /// `dir`: where files go. `first`: what is shown until the player chooses something else.
    pub fn new(dir: PathBuf, first: Shown) -> Gauge {
        let chosen = std::fs::read_to_string(dir.join("shown.txt")).ok().and_then(|t| Shown::ALL.iter().find(|s| s.1 == t.trim()).map(|s| s.0));
        Gauge {
            log: Log::new(dir.join("measured")),
            dir,
            shown: chosen.unwrap_or(first),
            ui: None,
            t: 0.0,
            from: SETTLE,
            unseen: false,
            cost: Cost::default(),
            times: VecDeque::new(),
            now: Sum::default(),
            mean: Sum::default(),
            fresh_at: 0.0,
            data: Json::Null,
            changed: false,
            notices: vec![],
            seen: 0,
            errors: 0,
            clean: false,
            compare: None,
            keys_until: 12.0,
            level: 0,
            refresh: 0.0,
        }
    }

    /// Input before anybody else gets it. True: it was for the gauge.
    pub fn event(&mut self, settings: &Settings, e: &InputEvent) -> bool {
        let InputEvent::Key { key, pressed } = e else { return false };
        if ![VIEW, REPORT, COMPARE].contains(&key.as_str()) || bound(settings, key) {
            return false;
        }
        match (key.as_str(), *pressed) {
            (VIEW, true) => {
                self.shown = self.shown.next();
                (self.fresh_at, self.keys_until) = (0.0, self.t + 5.0);
                let _ = std::fs::create_dir_all(&self.dir).and_then(|()| std::fs::write(self.dir.join("shown.txt"), self.shown.name()));
            }
            (REPORT, true) => self.clean = true,
            (COMPARE, true) => {
                self.tell("", "Comparing ways of drawing", "The game stands still for some seconds.".into(), 60.0);
                self.compare = Some(false);
            }
            _ => {}
        }
        true
    }

    // ------------------------------------------------------------ once per picture

    /// A picture begins, so many seconds after the last one.
    pub fn begin(&mut self, s: &mut Session, seconds: f64) {
        self.t += seconds;
        // However long that one took.
        if std::mem::take(&mut self.unseen) {
            self.from = self.t + 0.5;
        }
        let clock = s.game.options.clock;
        if let Some(r) = &mut s.renderer {
            r.clock = Some(clock);
        }
        s.game.world.meter.get_or_insert_with(|| Meter::new(clock));
        let mut cost = std::mem::take(&mut self.cost);
        cost.whole = seconds * 1000.0;
        if self.t < self.from || seconds <= 0.0 {
            return;
        }
        self.now.add(&cost, s.renderer.as_ref().and_then(|r| r.timing().card));
        self.times.push_back((self.t, cost.whole));
        while self.times.front().is_some_and(|f| f.0 < self.t - LATELY) {
            self.times.pop_front();
        }
        self.log.picture(&cost);
    }

    /// The picture is done. `game`, `tools` and `picture`: milliseconds of all ticks, of the tools after them, and of drawing with the wait. Without
    /// `drawn` nobody sees the game, and nothing counts until it is back.
    pub fn end(&mut self, s: &mut Session, game: f64, tools: f64, picture: f64, drawn: bool) {
        let wait = s.renderer.as_ref().map_or(0.0, |r| r.timing().wait);
        let parts = s.game.world.meter.as_mut().map(|m| std::mem::take(&mut m.parts)).unwrap_or_default();
        self.cost = Cost { whole: 0.0, game, parts, picture: (picture - wait).max(0.0), wait, tools };
        self.unseen = !drawn;
        self.watch(&s.game.world);
        if self.t >= self.fresh_at {
            self.fresh_at = self.t + FRESH;
            self.renew(s);
        }
        if drawn && std::mem::take(&mut self.clean) {
            self.report(s);
        }
        // The notice has to be on the screen before the game stands still.
        match self.compare {
            Some(true) if drawn => {
                self.compare = None;
                let (kind, from, text) = match compare::write(&self.dir.join("compared"), s) {
                    Ok((to, text)) => ("", format!("Compared, in {}", to.display()), text),
                    Err(e) => ("bad", "Not compared".into(), e),
                };
                self.tell(kind, &from, text, 40.0);
                self.unseen = true;
            }
            Some(false) if drawn => self.compare = Some(self.data.get("notices").is_some_and(|n| n.as_array().is_some_and(|n| !n.is_empty()))),
            _ => {}
        }
    }

    /// Say something about what was asked for, in place of what was said before.
    fn tell(&mut self, kind: &'static str, from: &str, text: String, seconds: f64) {
        self.notices.retain(|n| n.entry.is_some());
        self.notices.push(Notice { kind, from: from.into(), text, hint: String::new(), until: self.t + seconds, entry: None });
        self.fresh_at = 0.0;
    }

    /// Errors that are new, or go on.
    fn watch(&mut self, w: &World) {
        let last = w.log.back().map_or(0, |l| l.seq);
        if last < self.seen {
            // The game has started anew.
            self.seen = 0;
        }
        if last > self.seen {
            for l in w.log.iter().rev().take_while(|l| l.seq > self.seen).collect::<Vec<_>>().into_iter().rev().filter(|l| l.level == Level::Error) {
                self.errors += 1;
                self.log.note(&format!("error in tick {}: {} {}: {}", l.tick, l.source, l.node, first_line(&l.message)));
                self.notices.retain(|n| n.entry.is_none());
                let from = if l.node.is_empty() { format!("Error ({})", l.source) } else { format!("Error ({}) in {}", l.source, l.node) };
                self.notices.push(Notice { kind: "bad", from, text: shorten(&l.message, 260), hint: String::new(), until: self.t + 12.0, entry: Some(l.seq) });
            }
            self.seen = last;
            self.fresh_at = 0.0;
        }
        self.notices.retain(|n| n.until > self.t);
    }

    fn renew(&mut self, s: &mut Session) {
        let full = self.shown == Shown::Full;
        self.mean = std::mem::take(&mut self.now).mean();
        if self.log.due(self.t) {
            let line = self.facts(s);
            self.log.write(&s.game.world.settings, s.renderer.as_ref(), self.t, line);
        }
        let again = bound_not(&s.game.world.settings, REPORT);
        for n in &mut self.notices {
            let Some(l) = n.entry.and_then(|q| s.game.world.log.iter().rev().find(|l| l.seq == q)) else { continue };
            let times = if l.count > 1 { format!("{} times. ", l.count) } else { String::new() };
            n.hint = format!("{times}{}", if again { format!("{REPORT} writes a report") } else { String::new() });
        }
        if self.shown == Shown::Off && self.notices.is_empty() {
            return self.data = Json::Null;
        }
        let (fps, worst) = self.pace();
        let keys = [(VIEW, if full { "hides this" } else { "more" }), (REPORT, "report"), (COMPARE, "compare")].iter().filter(|k| bound_not(&s.game.world.settings, k.0)).map(|k| format!("{} {}", k.0, k.1)).collect::<Vec<_>>().join(" · ");
        #[cfg(feature = "tools")]
        let beside = s.playtest.as_ref().is_some_and(|p| p.wants_pointer());
        #[cfg(not(feature = "tools"))]
        let beside = false;
        self.changed = true;
        self.data = json!({
            "small": self.shown != Shown::Off,
            "full": full,
            "beside": beside,
            "fps": if fps > 0.0 { format!("{fps:.0}") } else { "–".into() },
            "slow": if fps <= 0.0 || fps >= 50.0 { "" } else if fps >= 30.0 { "fair" } else { "bad" },
            "worst": format!("{worst:.0}"),
            "rough": if worst < 34.0 { "" } else if worst < STUTTER { "fair" } else { "bad" },
            "errors": self.errors,
            "keys": if full || self.t < self.keys_until { keys } else { String::new() },
            "notices": self.notices.iter().map(|n| json!({"kind": n.kind, "from": n.from, "text": n.text, "hint": n.hint})).collect::<Vec<_>>(),
            "parts": if full { self.rows(s) } else { vec![] },
        });
    }

    /// Pictures a second, and the longest one lately in milliseconds.
    fn pace(&self) -> (f64, f64) {
        let last: Vec<f64> = self.times.iter().rev().take_while(|x| x.0 > self.t - 1.0).map(|x| x.1).collect();
        let sum: f64 = last.iter().sum();
        (if sum > 0.0 { last.len() as f64 * 1000.0 / sum } else { 0.0 }, self.times.iter().fold(0.0, |a, x| a.max(x.1)))
    }

    // ------------------------------------------------------------ numbers for people

    /// All that is known, in groups of names and values.
    fn rows(&self, s: &mut Session) -> Vec<Vec<(String, String)>> {
        let ms = |v: f64| format!("{v:.1} ms");
        let list = |mut all: Vec<(&str, f64)>| {
            all.sort_by(|a, b| b.1.total_cmp(&a.1));
            all.iter().filter(|p| p.1 >= 0.05).take(4).map(|p| format!("{} {:.1}", p.0, p.1)).collect::<Vec<_>>().join(", ")
        };
        let with = |sum: String, parts: String| if parts.is_empty() { sum } else { format!("{sum} ({parts})") };
        let c = &self.mean.cost;
        let mut time = vec![
            ("One picture".to_string(), ms(c.whole)),
            ("Game".into(), with(ms(c.game), list(c.parts.iter().map(|(n, v)| (part_name(n), *v)).collect()))),
            ("Preparing it".into(), ms(c.picture)),
            ("Waiting".into(), ms(c.wait)),
            ("Test tools".into(), ms(c.tools)),
            ("Graphics card".into(), self.mean.card.map_or("does not tell".into(), |t| with(ms(t.sum()), list(vec![("shadows", t.shadows), ("world", t.world), ("effects", t.effects), ("interface", t.flat)])))),
        ];
        if !self.mean.limit().is_empty() {
            time.push(("Limited by".into(), self.mean.limit().into()));
        }
        let mut picture = vec![];
        if let Some(r) = &s.renderer {
            let (st, (w, h)) = (r.stats(), r.size());
            let chosen = s.game.world.detail;
            picture.push(("Picture".to_string(), format!("{} {} (0 finest, 4 fastest)", if chosen.is_some() { "chosen: level" } else { "automatic: level" }, self.level)));
            let inner = if st.pixels > 0 { format!(", 3D at {:.0} %, {} samples", (st.pixels as f64 / (w as f64 * h as f64)).sqrt() * 100.0, st.samples) } else { String::new() };
            picture.push(("Size".into(), format!("{w} × {h}{inner}{}", if self.refresh > 0.0 { format!(", screen {:.0} Hz", self.refresh) } else { String::new() })));
            picture.push(("Triangles".into(), format!("{} ({} for shadows), {} calls", many(st.triangles), many(st.shadow_triangles), st.draw_calls)));
        }
        let land = s.game.land_to_make();
        if land > 0 {
            picture.push(("Land".into(), format!("{land} pieces still to make")));
        }
        let card_memory = s.renderer.as_ref().and_then(|r| r.memory());
        let memory = [(memory_mb(), "game"), (card_memory.unwrap_or(0.0), "graphics")];
        picture.push(("Memory".into(), memory.iter().filter(|m| m.0 > 0.0).map(|m| format!("{} {:.2} GB", m.1, m.0 / 1000.0)).collect::<Vec<_>>().join(", ")));
        let mut about = vec![];
        if let Some(r) = &s.renderer {
            about.push(("Card".to_string(), r.adapter()));
            about.push(("Driver".into(), r.driver()));
        }
        let w = &s.game.world;
        about.push(("Version".into(), format!("{}, engine {}, {}", w.settings.version, env!("CARGO_PKG_VERSION"), std::env::consts::OS)));
        about.push(("Tick".into(), format!("{}, seed {}", w.tick, w.settings.seed)));
        let mut out = vec![time, picture, about];
        let link = &w.input.link;
        if link.on() {
            let mut net = vec![("Together".to_string(), format!("{}, {} players", link.state, link.players.iter().filter(|p| p.here).count()))];
            net.extend(link.players.iter().filter(|p| p.here && p.seat != link.seat && p.ping + p.behind > 0).map(|p| (p.name.clone(), format!("{} ms there and back, {} ms behind", p.ping, p.behind))));
            if let Some(n) = s.game.session() {
                let st = &n.stats;
                net.push(("Same game".into(), if st.parted == 0 { "yes, always so far".into() } else { format!("parted {} times, last by {}", st.parted, st.differed.iter().take(3).cloned().collect::<Vec<_>>().join(", ")) }));
                net.push(("Waited".into(), format!("{} ticks", st.waited)));
            }
            out.push(net);
        }
        let own = own_text(s);
        if !own.is_empty() {
            out.push(own);
        }
        out.retain(|p| !p.is_empty());
        out
    }

    /// For a line of the log.
    fn facts(&self, s: &mut Session) -> log::Facts {
        let own = own_text(s).iter().map(|(a, b)| format!("{a}: {b}")).collect::<Vec<_>>().join("; ");
        let stats = s.renderer.as_ref().map(|r| r.stats()).unwrap_or_default();
        log::Facts {
            level: self.level,
            pixels: stats.pixels,
            battery: s.game.world.display.battery,
            automatic: s.game.world.detail.is_none(),
            size: s.renderer.as_ref().map(|r| r.size()).unwrap_or_default(),
            triangles: stats.triangles,
            calls: stats.draw_calls,
            card: s.renderer.as_ref().and_then(|r| r.timing().card),
            memory: memory_mb(),
            card_memory: s.renderer.as_ref().and_then(|r| r.memory()),
            own,
        }
    }

    fn report(&mut self, s: &mut Session) {
        let (fps, worst) = self.pace();
        let mut rows = vec![vec![("Pictures a second".to_string(), format!("{fps:.0}, worst {worst:.0} ms in {LATELY:.0} seconds"))]];
        rows.extend(self.rows(s));
        let done = report::write(&self.dir.join("reports"), s, &rows);
        let (kind, from, text) = match done {
            Ok(p) => ("", "Report written", p.display().to_string()),
            Err(e) => ("bad", "No report", e),
        };
        self.tell(kind, from, text, 10.0);
        // Writing it took a while.
        self.from = self.t + 1.0;
    }

    // ------------------------------------------------------------ on screen

    /// The next picture is for a report: no tool may be in it.
    pub fn wants_clean(&self) -> bool {
        self.clean
    }

    pub fn overlay(&mut self, r: &Renderer, text: &std::rc::Rc<std::cell::RefCell<mote_text::TextEngine>>) -> Vec<DrawList> {
        if self.data.is_null() {
            return vec![];
        }
        if self.ui.as_ref().is_none_or(|u| !u.same_text(text)) {
            self.ui = Overlay::new(text.clone(), PAGE).ok();
        }
        let Some(ui) = &mut self.ui else { return vec![] };
        ui.show(self.data.clone());
        if ui.fit(r) || std::mem::take(&mut self.changed) {
            ui.update(0.0, true);
        }
        let mut bars = vec![];
        if self.shown == Shown::Full {
            let g = ui.place("#graph").unwrap_or_default();
            let wide = g.z / BARS as f32;
            for (i, (_, ms)) in self.times.iter().rev().take(BARS).enumerate() {
                let high = (ms / TALL).min(1.0) as f32 * g.w;
                let color = if *ms < FINE { Vec4::new(0.61, 0.81, 0.62, 0.9) } else if *ms < STUTTER { Vec4::new(0.94, 0.81, 0.49, 0.9) } else { Vec4::new(1.0, 0.61, 0.48, 1.0) };
                bars.push((Vec4::new(g.x + g.z - (i + 1) as f32 * wide, g.y + g.w - high, wide, high), color));
            }
            // 60 and 30 a second.
            bars.extend([1000.0 / 60.0, 1000.0 / 30.0].map(|ms| (Vec4::new(g.x, g.y + g.w * (1.0 - (ms / TALL) as f32), g.z, 1.0), Vec4::new(1.0, 1.0, 1.0, 0.35))));
        }
        ui.draw_with(&bars)
    }

    /// The player leaves.
    pub fn finish(&mut self) {
        self.log.finish();
    }
}

fn bound(s: &Settings, key: &str) -> bool {
    s.input.values().flatten().any(|b| b.strip_prefix("key:") == Some(key))
}
fn bound_not(s: &Settings, key: &str) -> bool {
    !bound(s, key)
}

fn first_line(t: &str) -> &str {
    t.lines().next().unwrap_or("")
}
fn shorten(t: &str, most: usize) -> String {
    match t.char_indices().nth(most) {
        Some((i, _)) => format!("{} …", &t[..i]),
        None => t.into(),
    }
}
fn many(n: u64) -> String {
    match n {
        0..=9_999 => n.to_string(),
        10_000..=999_999 => format!("{} thousand", n / 1000),
        _ => format!("{:.2} million", n as f64 / 1e6),
    }
}
fn part_name(module: &str) -> &str {
    match module {
        "ui" => "interface",
        "audio" => "sound",
        m => m,
    }
}

/// What the game says about itself: the method `GetDebugText` of the main scene's first node and of nodes that stay loaded.
/// Lines are `name: value`.
fn own_text(s: &mut Session) -> Vec<(String, String)> {
    let w = &mut s.game.world;
    let mut out = vec![];
    for id in w.node(w.root).children.clone() {
        let Some(host) = w.host() else { break };
        if !w.get_node(id).is_some_and(|n| n.script_attached) || !host.has_method(w, id, "GetDebugText") {
            continue;
        }
        match w.call(id, "GetDebugText", &[]) {
            Ok(v) => out.extend(v.as_str().lines().map(|l| l.split_once(": ").map_or((String::new(), l.to_string()), |(a, b)| (a.to_string(), b.to_string())))),
            Err(e) => out.push(("GetDebugText".into(), shorten(first_line(&e), 160))),
        }
    }
    out
}

/// Megabytes that this process has in memory now; 0 where it cannot be asked.
fn memory_mb() -> f64 {
    #[cfg(target_os = "linux")]
    if let Some(kb) = std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().strip_suffix("kB")?.trim().parse::<f64>().ok())) {
        return kb / 1000.0;
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct Counters {
            size: u32,
            faults: u32,
            peak: usize,
            now: usize,
            others: [usize; 6],
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn K32GetProcessMemoryInfo(process: *mut std::ffi::c_void, to: *mut Counters, size: u32) -> i32;
        }
        let mut c = Counters { size: size_of::<Counters>() as u32, ..Default::default() };
        // SAFETY: the system fills a structure of the size that it is told.
        if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.size) } != 0 {
            return c.now as f64 / 1e6;
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cost(whole: f64, game: f64, picture: f64) -> Cost {
        Cost { whole, game, picture, ..Default::default() }
    }

    #[test]
    fn who_is_the_limit() {
        let of = |c: Cost, card: Option<f64>| {
            let mut s = Sum::default();
            (0..5).for_each(|_| s.add(&c, card.map(|world| CardTime { world, ..Default::default() })));
            s.mean().limit()
        };
        assert_eq!(of(cost(30.0, 3.0, 2.0), Some(29.0)), "the graphics card");
        assert_eq!(of(cost(30.0, 25.0, 4.0), Some(9.0)), "the processor, with the game");
        assert_eq!(of(cost(30.0, 5.0, 24.0), None), "the processor, with the picture");
        assert_eq!(of(cost(16.7, 5.0, 4.0), Some(6.0)), "nothing, it is fast enough");
    }

    #[test]
    fn keys_step_through_and_are_remembered() {
        let dir = std::env::temp_dir().join(format!("mote-gauge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let key = |key: &str| InputEvent::Key { key: key.into(), pressed: true };
        let mut s = Settings::default();
        let mut g = Gauge::new(dir.clone(), Shown::Small);
        assert!(g.event(&s, &key(VIEW)) && !g.event(&s, &key("F5")));
        assert_eq!((g.shown, Gauge::new(dir.clone(), Shown::Off).shown), (Shown::Full, Shown::Full));
        assert!(g.event(&s, &key(VIEW)));
        assert_eq!(g.shown, Shown::Off);
        assert!(!g.wants_clean() && g.event(&s, &key(REPORT)) && g.wants_clean());
        // The game's own keys stay its own.
        s.input.insert("map".into(), vec!["key:F7".into()]);
        assert!(!g.event(&s, &key(VIEW)));
        assert_eq!(g.shown, Shown::Off);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
