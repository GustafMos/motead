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

#[cfg(test)]
mod tests {
    use super::*;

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
