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

/// Chooses how much is drawn, a level of `mote_render::Detail::LEVELS`, from how long frames take. Less only
/// stays when it made frames shorter: where the processor is what takes the time, coarser pixels do not help.
#[derive(Clone, Debug)]
pub struct Painter {
    pub level: usize,
    times: Vec<f64>,
    /// Frame time before the last step down.
    before: Option<f64>,
    /// Rounds until stepping down is tried again.
    rest: u32,
    easy: u32,
    patience: u32,
    raised: bool,
}

impl Default for Painter {
    fn default() -> Self {
        Painter { level: 0, times: vec![], before: None, rest: 0, easy: 0, patience: 4, raised: false }
    }
}

impl Painter {
    const ROUGHEST: usize = 3;
    /// A frame was shown `seconds` after the last one.
    pub fn frame(&mut self, seconds: f64) {
        if seconds > 3.0 {
            return self.times.clear();
        }
        self.times.push(seconds);
        // A second and a half, but at least a few frames.
        if self.times.len() < 12 || self.times.iter().sum::<f64>() < 1.5 {
            return;
        }
        self.times.sort_by(f64::total_cmp);
        let middle = self.times[self.times.len() / 2];
        self.times.clear();
        self.rest = self.rest.saturating_sub(1);
        if self.before.take().is_some_and(|b| middle > 0.034 && middle > b * 0.93) {
            self.level -= 1;
            self.rest = 60;
        } else if middle > 0.034 {
            self.easy = 0;
            if self.level < Self::ROUGHEST && self.rest == 0 {
                self.before = Some(middle);
                self.level += 1;
                if std::mem::take(&mut self.raised) {
                    self.patience = (self.patience * 3).min(200);
                }
            }
        } else if middle < 0.022 && self.level > 0 {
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
    fn plays(p: &mut Painter, seconds: f64, picture: f64, game: f64) {
        let mut t = 0.0;
        while t < seconds {
            let k = [1.0, 0.8, 0.55, 0.4, 0.25][p.level];
            let took = (picture * k + game).max(1.0 / 60.0);
            p.frame(took);
            t += took;
        }
    }

    #[test]
    fn slow_graphics_get_less_and_a_slow_game_keeps_its_picture() {
        let mut p = Painter::default();
        plays(&mut p, 60.0, 0.012, 0.002);
        assert_eq!(p.level, 0, "a fast computer draws everything");
        plays(&mut p, 60.0, 0.05, 0.002);
        assert_eq!(p.level, 2, "the first level with 30 frames");
        plays(&mut p, 600.0, 0.012, 0.002);
        assert_eq!(p.level, 0, "better again when there is time");
        let mut p = Painter::default();
        plays(&mut p, 20.0, 0.002, 0.06);
        assert_eq!(p.level, 0, "coarser pixels would not help");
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
