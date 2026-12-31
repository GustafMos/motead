//! The last of a shoe: a foot without toes, as leather lies on it.

use glam::{Vec2, Vec3, vec2};

pub struct Last {
    /// The outline of the foot seen from above, round the way of the clock or against it, without hollows.
    outline: Vec<Vec2>,
    lo: Vec2,
    n: [usize; 2],
    cell: f32,
    /// How high the leather lies over every place.
    top: Vec<f32>,
    unit: f32,
}

impl Last {
    /// `foot`: the points of one foot below the ankle. `unit`: the size of the person.
    pub fn new(foot: &[Vec3], unit: f32) -> Last {
        let flat: Vec<Vec2> = foot.iter().map(|p| vec2(p.x, p.z)).collect();
        let outline = hull(flat.clone());
        let cell = 0.005 * unit;
        let (lo, hi) = flat.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        let (lo, hi) = (lo - 0.05 * unit, hi + 0.05 * unit);
        let n = [((hi.x - lo.x) / cell) as usize + 2, ((hi.y - lo.y) / cell) as usize + 2];
        // The highest point near by, so that the leather goes from toe to toe, and then smooth.
        let mut top: Vec<f32> = (0..n[0] * n[1]).map(|i| {
            let at = lo + vec2((i % n[0]) as f32, (i / n[0]) as f32) * cell;
            let near = |r: f32| foot.iter().filter(|p| vec2(p.x, p.z).distance(at) < r * unit).map(|p| p.y).fold(f32::MIN, f32::max);
            [0.014, 0.03, 0.05, 0.08].into_iter().map(near).find(|y| *y > f32::MIN).unwrap_or(0.0)
        }).collect();
        for _ in 0..8 {
            let old = top.clone();
            for z in 0..n[1] {
                for x in 0..n[0] {
                    let v = |x: usize, z: usize| old[z.min(n[1] - 1) * n[0] + x.min(n[0] - 1)];
                    top[z * n[0] + x] = v(x, z) * 0.4 + (v(x.saturating_sub(1), z) + v(x + 1, z) + v(x, z.saturating_sub(1)) + v(x, z + 1)) * 0.15;
                }
            }
        }
        Last { outline, lo, n, cell, top, unit }
    }

    /// How far a place lies outside the outline, seen from above.
    pub fn beside(&self, q: Vec3) -> f32 {
        let q = vec2(q.x, q.z);
        let (mut far, mut inside) = (f32::MAX, true);
        for (i, &a) in self.outline.iter().enumerate() {
            let way = self.outline[(i + 1) % self.outline.len()] - a;
            let to = q - a;
            far = far.min((to - way * (to.dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0)).length());
            inside &= way.perp_dot(to) >= 0.0;
        }
        if inside { -far } else { far }
    }

    /// How far a place lies outside leather that lies `off` over the foot, with a rounded edge.
    pub fn at(&self, q: Vec3, off: f32) -> f32 {
        let r = ((vec2(q.x, q.z) - self.lo) / self.cell).clamp(Vec2::ZERO, vec2(self.n[0] as f32 - 1.001, self.n[1] as f32 - 1.001));
        let (x, z, t) = (r.x as usize, r.y as usize, r.fract());
        let v = |x: usize, z: usize| self.top[z * self.n[0] + x];
        let row = |z: usize| v(x, z) * (1.0 - t.x) + v(x + 1, z) * t.x;
        let top = row(z) * (1.0 - t.y) + row(z + 1) * t.y;
        // Over the instep the leather is steep, so what lies above it is nearer than straight down.
        let (a, b, k) = (self.beside(q) - off, (q.y - top - off) * 0.8, 0.03 * self.unit);
        let h = (0.5 + 0.5 * (a - b) / k).clamp(0.0, 1.0);
        b * (1.0 - h) + a * h + k * h * (1.0 - h)
    }
}

/// The points round the outside, against the way of the clock.
fn hull(mut p: Vec<Vec2>) -> Vec<Vec2> {
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    let half = |points: &mut dyn Iterator<Item = Vec2>| {
        let mut out: Vec<Vec2> = vec![];
        for q in points {
            while out.len() > 1 && (out[out.len() - 1] - out[out.len() - 2]).perp_dot(q - out[out.len() - 1]) <= 0.0 { out.pop(); }
            out.push(q);
        }
        out.pop();
        out
    };
    let mut all = half(&mut p.iter().copied());
    all.extend(half(&mut p.iter().rev().copied()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    #[test]
    fn leather_goes_from_toe_to_toe() {
        // Two toes with a gap between them.
        let mut foot = vec![];
        for i in 0..=20 {
            for x in [-0.02, 0.02] {
                for (dx, y) in [(-0.008, 0.01), (0.0, 0.025), (0.008, 0.01)] { foot.push(vec3(x + dx, y, i as f32 * 0.005)); }
            }
        }
        let last = Last::new(&foot, 1.0);
        assert!((last.beside(vec3(0.028, 0.0, 0.05))).abs() < 1e-4);
        assert!(last.beside(vec3(0.0, 0.0, 0.05)) < -0.02 && last.beside(vec3(0.0, 0.0, 0.12)) > 0.015);
        // Between the toes the leather covers the gap at the height of the toes.
        assert!(last.at(vec3(0.0, 0.018, 0.05), 0.006) < 0.0);
        assert!(last.at(vec3(0.0, 0.05, 0.05), 0.006) > 0.0);
    }
}
