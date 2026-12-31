//! From irregular frames to regular ticks.

/// Longest frame that is made up for. After a longer pause the game goes on where it was.
const LONGEST: f64 = 0.25;

#[derive(Clone, Debug)]
pub struct Pacer {
    pub tick: f64,
    owed: f64,
}

impl Pacer {
    pub fn new(tick_rate: u32) -> Pacer {
        Pacer { tick: 1.0 / tick_rate.max(1) as f64, owed: 0.0 }
    }
    /// Time passed: how many ticks are due now.
    pub fn advance(&mut self, seconds: f64, speed: f64) -> u32 {
        self.owed += seconds.clamp(0.0, LONGEST) * speed.max(0.0);
        // Rounding must not turn sixteen exact sixtieths into fifteen ticks.
        let n = (self.owed / self.tick + 1e-6).floor();
        self.owed = (self.owed - n * self.tick).max(0.0);
        n as u32
    }
    /// Ticks take longer than they last. Slow the game down instead of falling further behind.
    pub fn give_up(&mut self) {
        self.owed = 0.0;
    }
    /// Position between the last two ticks for drawing, 0..1.
    pub fn alpha(&self) -> f32 {
        (self.owed / self.tick).clamp(0.0, 1.0) as f32
    }
}

/// Chooses how much is drawn, a level of `mote_render::Detail::LEVELS`, from how long frames take, so that there are
/// about 50 a second or more. Less only stays when it made frames shorter: where the processor is what takes the time,
/// coarser pixels do not help.
#[derive(Clone, Debug)]
pub struct Painter {
    pub level: usize,
    times: Vec<f64>,
    /// Frame time before stepping down, the level then, and how often it was tried without gain.
    before: Option<(f64, usize, u32)>,
    /// Frames in a row that took so long that nobody can play, and the shortest of them.
    stuck: (u32, f64),
    /// After such frames everything went at once; it comes back quickly up to this level.
    fell: Option<usize>,
    /// Rounds until stepping down is tried again, and how many times it was in vain.
    rest: u32,
    vain: u32,
    /// Frame time when it was. A view that takes much longer than that is worth another try at once.
    gave_up: f64,
    easy: u32,
    patience: u32,
    raised: bool,
}

impl Default for Painter {
    fn default() -> Self {
        Painter { level: 0, times: vec![], before: None, stuck: (0, 0.0), fell: None, rest: 0, vain: 0, gave_up: 0.0, easy: 0, patience: 6, raised: false }
    }
}

impl Painter {
    const ROUGHEST: usize = mote_render::Detail::LEVELS.len() - 1;
    const STUCK: f64 = 0.1;
    /// Longer frames than this are too long, and shorter ones than that leave time for more. A display with 60
    /// pictures a second shows one every 0.0167 s at best.
    const LONG: f64 = 0.0215;
    const SHORT: f64 = 0.0178;
    /// A frame was shown `seconds` after the last one, at the level the player chose or with `None` as found here.
    /// Gives the level to draw at. While one is chosen nothing is tried, so it starts afresh with the next `None`.
    /// `least`: shortest time between frames that is allowed now, which is no reason to draw less.
    pub fn draws(&mut self, seconds: f64, chosen: Option<u8>, least: f64) -> usize {
        match chosen {
            Some(level) => {
                *self = Painter::default();
                usize::from(level)
            }
            None => {
                self.frame(seconds, least);
                self.level
            }
        }
    }
    fn frame(&mut self, seconds: f64, least: f64) {
        let (long, short) = (Self::LONG.max(least * 1.25), Self::SHORT.max(least * 1.07));
        self.stuck = if seconds > Self::STUCK { (self.stuck.0 + 1, if self.stuck.0 == 0 { seconds } else { self.stuck.1.min(seconds) }) } else { (0, 0.0) };
        if self.stuck.0 >= 3 && self.stuck.1 > self.gave_up * 1.5 {
            self.rest = 0;
        }
        // Another view may take ten times as long. Waiting for a dozen such frames would look like a crash.
        if self.stuck.0 >= 3 && self.level < Self::ROUGHEST && self.rest == 0 {
            // All the way down, so there is no second try.
            (self.before, self.fell) = (Some((self.stuck.1, self.level, 1)), Some(self.level));
            (self.level, self.easy) = (Self::ROUGHEST, 0);
            self.stuck = (0, 0.0);
            return self.times.clear();
        }
        if seconds > 3.0 {
            return self.times.clear();
        }
        self.times.push(seconds);
        // A second and a half, but at least a few frames.
        if self.times.len() < 12 || self.times.iter().sum::<f64>() < 1.5 {
            return;
        }
        // The mean without the longest tenth, those in which something was loaded. Not the middle one: a display makes 16
        // and 33 ms by turns out of frames that take 20.
        self.times.sort_by(f64::total_cmp);
        let most = &self.times[..self.times.len() * 9 / 10];
        let mean = most.iter().sum::<f64>() / most.len() as f64;
        self.times.clear();
        self.rest = if mean > self.gave_up * 1.5 { 0 } else { self.rest.saturating_sub(1) };
        if let Some((was, from, tries)) = self.before.take().filter(|b| mean > long && mean > b.0 * 0.93) {
            // A display may round both up to the same time, so one more step before giving up.
            if tries == 0 && self.level < Self::ROUGHEST {
                self.before = Some((was, from, 1));
                self.level += 1;
                return;
            }
            (self.level, self.fell) = (from, None);
            self.vain += 1;
            self.gave_up = mean.max(was);
            self.rest = 60 * self.vain.min(10);
        } else if mean > long {
            (self.easy, self.fell) = (0, None);
            if self.level < Self::ROUGHEST && self.rest == 0 {
                self.before = Some((mean, self.level, 0));
                // Far too slow: half the way at once.
                self.level = (self.level + if mean > 2.0 * long { 2 } else { 1 }).min(Self::ROUGHEST);
                if std::mem::take(&mut self.raised) {
                    self.patience = (self.patience * 4).min(400);
                }
            }
        } else if let Some(to) = self.fell {
            // More again, a step at a time, until it is as before or just fast enough.
            self.level = self.level.saturating_sub(1).max(to);
            self.fell = (self.level > to).then_some(to);
        } else if mean < short && self.level > 0 {
            self.easy += 1;
            if self.easy >= self.patience {
                (self.easy, self.raised) = (0, true);
                self.level -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frame times of a computer that needs `picture` seconds for everything and `game` seconds besides.
    fn plays(p: &mut Painter, seconds: f64, picture: f64, game: f64) -> usize {
        shows(p, seconds, picture, game, false)
    }
    /// `whole`: a display that shows each frame for whole sixtieths of a second. Gives how often the level changed.
    fn shows(p: &mut Painter, seconds: f64, picture: f64, game: f64, whole: bool) -> usize {
        let (mut t, mut changes, mut level) = (0.0, 0, p.level);
        while t < seconds {
            let k = [1.0, 0.8, 0.55, 0.4, 0.25][p.level];
            let needs = picture * k + game;
            let took = if whole { (needs * 60.0).ceil() / 60.0 } else { needs.max(1.0 / 60.0) };
            p.frame(took, 0.0);
            t += took;
            changes += (p.level != level) as usize;
            level = p.level;
        }
        changes
    }

    #[test]
    fn slow_graphics_get_less_and_a_slow_game_keeps_its_picture() {
        let mut p = Painter::default();
        plays(&mut p, 60.0, 0.012, 0.002);
        assert_eq!(p.level, 0, "a fast computer draws everything");
        plays(&mut p, 60.0, 0.045, 0.002);
        assert_eq!(p.level, 3, "the first level with 50 frames");
        plays(&mut p, 600.0, 0.012, 0.002);
        assert_eq!(p.level, 0, "better again when there is time");
        let mut p = Painter::default();
        plays(&mut p, 20.0, 0.002, 0.06);
        assert_eq!(p.level, 0, "coarser pixels would not help");
    }

    #[test]
    fn an_old_card_gets_there_in_seconds_and_stays() {
        // 20 pictures a second with everything, on a display that rounds up.
        let mut p = Painter::default();
        shows(&mut p, 6.0, 0.048, 0.002, true);
        assert!(p.level >= 3, "level {}", p.level);
        // Over half an hour it looks a few times whether there is time for more, and not all the time.
        let n = shows(&mut p, 1800.0, 0.048, 0.002, true);
        assert!(n <= 16, "{n} changes");
        // A little too slow: 24 and 29 ms are both shown as 33.
        let mut p = Painter::default();
        shows(&mut p, 10.0, 0.028, 0.001, true);
        assert_eq!(p.level, 2, "not back to where it was too slow");
        // Where the processor is the limit it looks less and less often.
        let mut p = Painter::default();
        assert!(shows(&mut p, 1800.0, 0.002, 0.03, true) <= 20);
        assert_eq!(p.level, 0);
    }

    #[test]
    fn a_view_that_is_far_too_much_gets_less_at_once() {
        let mut p = Painter::default();
        plays(&mut p, 20.0, 0.012, 0.002);
        // Three pictures, and not a dozen.
        plays(&mut p, 1.5, 0.5, 0.002);
        assert_eq!(p.level, 4);
        // It stays so while one looks at it, and nothing jumps to and fro.
        plays(&mut p, 60.0, 0.5, 0.002);
        assert_eq!(p.level, 4);
        plays(&mut p, 60.0, 0.012, 0.002);
        assert_eq!(p.level, 0, "and comes back");
        // A few slow pictures, as while something loads, cost it only for seconds.
        (0..4).for_each(|_| p.frame(0.4, 0.0));
        assert_eq!(p.level, 4);
        plays(&mut p, 9.0, 0.014, 0.002);
        assert_eq!(p.level, 0);
        // Where the game itself is slow the picture stays whole.
        let mut p = Painter::default();
        plays(&mut p, 30.0, 0.002, 0.3);
        assert_eq!(p.level, 0);
    }

    #[test]
    fn automatic_starts_afresh_after_a_chosen_level() {
        // A game that is slow by itself: after some vain tries it looks again only after many minutes.
        let mut p = Painter::default();
        plays(&mut p, 600.0, 0.002, 0.03);
        assert!(p.rest > 0, "not trying for a while");
        for _ in 0..600 {
            assert_eq!(p.draws(0.045, Some(0), 0.0), 0, "the chosen level is drawn");
        }
        plays(&mut p, 6.0, 0.045, 0.002);
        assert!(p.level > 0, "Automatic does something at once");
    }

    #[test]
    fn a_limit_is_no_reason_to_draw_less() {
        let mut p = Painter::default();
        for _ in 0..900 {
            p.frame(0.0335, 1.0 / 30.0);
        }
        assert_eq!(p.level, 0);
        // Two seconds of a view that is too slow for that limit too.
        (0..35).for_each(|_| p.frame(0.06, 1.0 / 30.0));
        assert!(p.level > 0);
    }

    #[test]
    fn a_much_slower_view_is_tried_again_at_once() {
        // The game itself was slow, so it gave up for minutes.
        let mut p = Painter::default();
        plays(&mut p, 600.0, 0.002, 0.03);
        assert!(p.rest > 0 && p.level == 0);
        plays(&mut p, 6.0, 0.08, 0.002);
        assert!(p.level >= 2, "level {}", p.level);
    }

    #[test]
    fn ticks_follow_time_on_any_display() {
        for fps in [24.0, 60.0, 59.94, 144.0, 240.0] {
            let mut p = Pacer::new(60);
            let n: u32 = (0..(fps * 10.0) as u32).map(|_| p.advance(1.0 / fps, 1.0)).sum();
            assert!((599..=600).contains(&n), "{fps} fps gave {n} ticks in ten seconds");
            assert!((0.0..=1.0).contains(&p.alpha()));
        }
    }

    #[test]
    fn long_pauses_and_speeds() {
        let mut p = Pacer::new(60);
        assert_eq!(p.advance(3600.0, 1.0), 15, "an hour asleep is not simulated");
        assert_eq!(p.advance(0.1, 0.0), 0);
        assert_eq!(p.advance(0.1, 2.0), 12);
        assert_eq!(p.advance(-1.0, 1.0), 0);
        p.advance(0.01, 1.0);
        p.give_up();
        assert_eq!(p.alpha(), 0.0);
    }
}
