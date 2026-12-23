//! Finds what lies near a place without looking at everything.

use mote_core::glam::DVec2;
use std::collections::HashMap;

const SIZE: f64 = 256.0;

/// Numbers sorted into squares by the box that each covers.
#[derive(Default)]
pub struct Bins {
    squares: HashMap<(i32, i32), Vec<u32>>,
}

fn square(p: DVec2) -> (i32, i32) {
    ((p.x / SIZE).floor() as i32, (p.y / SIZE).floor() as i32)
}

impl Bins {
    pub fn add(&mut self, lo: DVec2, hi: DVec2, id: usize) {
        let (a, b) = (square(lo), square(hi));
        for z in a.1..=b.1 {
            for x in a.0..=b.0 {
                self.squares.entry((x, z)).or_default().push(id as u32);
            }
        }
    }
    pub fn add_line(&mut self, a: DVec2, b: DVec2, margin: f64, id: usize) {
        self.add(a.min(b) - margin, a.max(b) + margin, id);
    }
    /// Everything whose squares a box touches, in rising order.
    pub fn within(&self, lo: DVec2, hi: DVec2) -> Vec<u32> {
        let (a, b) = (square(lo), square(hi));
        let mut out = vec![];
        for z in a.1..=b.1 {
            for x in a.0..=b.0 {
                out.extend(self.squares.get(&(x, z)).into_iter().flatten());
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    pub fn at(&self, p: DVec2) -> &[u32] {
        self.squares.get(&square(p)).map_or(&[], |v| v)
    }
}

/// How far a point is from a line, and how far along it (0 to 1) the nearest place is.
pub fn to_line(p: DVec2, a: DVec2, b: DVec2) -> (f32, f32) {
    let (d, e) = (p - a, b - a);
    let t = (d.dot(e) / e.length_squared().max(1e-9)).clamp(0.0, 1.0);
    ((d - e * t).length() as f32, t as f32)
}
