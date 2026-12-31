//! The same picture drawn in several ways, by turns and without a window, with the time that each way takes. The window
//! would wait for the screen, and one way after the other would measure how warm the graphics card is.

use crate::{CardTime, Image, Renderer, Stats, View, Ways};
use mote_core::World;
use mote_text::TextEngine;
use std::time::Instant;

/// Pictures of one way before the next has its turn. The first one counts for nothing: the card's own times come a picture late.
const TURN: usize = 4;
/// Pictures that have to have as many triangles as the one before, until everything is there.
const CALM: usize = 3;

/// What one way takes.
pub struct Compared {
    pub ways: Ways,
    /// Milliseconds from the first step until the graphics card was done, the middle one of all pictures.
    pub whole: f64,
    /// The processor's part of it.
    pub prepared: f64,
    /// The graphics card's own clock. `None` where it has none.
    pub card: Option<CardTime>,
    /// So many pictures were measured.
    pub pictures: usize,
    pub stats: Stats,
    pub picture: Image,
}

impl Renderer {
    /// Draw this moment in all of these ways, for about so many seconds. Nothing appears in the window meanwhile.
    pub fn compare(&mut self, w: &World, text: &mut TextEngine, view: &View, ways: &[Ways], seconds: f64) -> Result<Vec<Compared>, String> {
        let before = (self.window.take(), self.ways);
        let out = self.compare_all(w, text, view, ways, seconds);
        (self.window, self.ways) = before;
        out
    }

    fn compare_all(&mut self, w: &World, text: &mut TextEngine, view: &View, ways: &[Ways], seconds: f64) -> Result<Vec<Compared>, String> {
        let mut out = vec![];
        for way in ways {
            self.ways = Some(*way);
            let (mut stats, mut calm) = (self.render(w, &[], text, view)?, 0);
            for _ in 0..200 {
                self.wait();
                let next = self.render(w, &[], text, view)?;
                calm = if next.triangles == stats.triangles && self.pipelines_waiting() == 0 { calm + 1 } else { 0 };
                stats = next;
                if calm == CALM {
                    break;
                }
            }
            self.wait();
            out.push(Compared { ways: *way, whole: 0.0, prepared: 0.0, card: None, pictures: 0, stats, picture: self.capture()? });
        }
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let mut times: Vec<[Vec<f64>; 2]> = vec![Default::default(); ways.len()];
        let mut cards: Vec<Vec<CardTime>> = vec![vec![]; ways.len()];
        let begun = Instant::now();
        while begun.elapsed().as_secs_f64() < seconds {
            for (i, way) in ways.iter().enumerate() {
                self.ways = Some(*way);
                for n in 0..TURN {
                    let t = Instant::now();
                    self.render(w, &[], text, view)?;
                    let prepared = ms(t);
                    self.wait();
                    if n > 0 {
                        times[i][0].push(ms(t));
                        times[i][1].push(prepared);
                        cards[i].extend(self.timing.card);
                    }
                }
            }
        }
        for ((o, t), mut c) in out.iter_mut().zip(times).zip(cards) {
            o.pictures = t[0].len();
            [o.whole, o.prepared] = t.map(middle);
            c.sort_by(|a, b| a.sum().total_cmp(&b.sum()));
            o.card = c.get(c.len() / 2).copied();
        }
        Ok(out)
    }
}

fn middle(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or_default()
}
