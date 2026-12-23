//! An ordered skin: a net of rows and columns drawn onto a shape, with fewer triangles where less is going on.
//!
//! The columns run round and close, the rows run from a pole at the top downwards. Every point knows where it is in
//! the net, so a picture can be laid on it. Triangles fill whole fields of the net, of one to sixteen columns and
//! rows, and where a large field meets small ones it takes their corners along, so there are no gaps.

use crate::maths::*;

/// The direction in which `f` grows.
pub fn slope(f: &dyn Fn(Vec3) -> f32, p: Vec3, e: f32) -> Vec3 {
    vec3(f(p + Vec3::X * e) - f(p - Vec3::X * e), f(p + Vec3::Y * e) - f(p - Vec3::Y * e), f(p + Vec3::Z * e) - f(p - Vec3::Z * e)).normalize_or(Vec3::Y)
}

/// Moves `p` to where `f` is `to`, the shortest way.
pub fn settle(f: &dyn Fn(Vec3) -> f32, mut p: Vec3, e: f32, to: f32) -> Vec3 {
    for _ in 0..30 {
        let d = f(p) - to;
        if d.abs() < 2e-5 { break }
        p -= slope(f, p, e) * d.clamp(-0.02, 0.02) * 0.85;
    }
    p
}

pub struct Sheet {
    pub cols: usize,
    pub rows: usize,
    /// `(cols + 1) * (rows + 1)`: the last of a row is its first again, and the whole first row is the pole.
    pub p: Vec<Vec3>,
    pub n: Vec<Vec3>,
    /// Points added to the net afterwards: each says which point of the net it belongs to.
    more: Vec<usize>,
}

const TOP: usize = 16;

impl Sheet {
    /// `at` gets how far round and how far down, both 0..1. `cols` and `rows` are multiples of sixteen.
    pub fn new(cols: usize, rows: usize, at: impl Fn(f32, f32) -> Vec3) -> Sheet {
        let mut p = Vec::with_capacity((cols + 1) * (rows + 1));
        for r in 0..=rows {
            for c in 0..=cols {
                p.push(if c == cols { p[r * (cols + 1)] } else if r == 0 && c > 0 { p[0] } else { at(c as f32 / cols as f32, r as f32 / rows as f32) });
            }
        }
        Sheet { cols, rows, n: vec![Vec3::Y; p.len()], p, more: vec![] }
    }
    pub fn id(&self, c: usize, r: usize) -> usize { r * (self.cols + 1) + c }
    /// The one point of all that lie in the same place.
    pub fn first(&self, i: usize) -> usize {
        if i >= self.grid() { return i }
        let (c, r) = (i % (self.cols + 1), i / (self.cols + 1));
        if r == 0 { 0 } else if c == self.cols { self.id(0, r) } else { i }
    }
    /// Where a point is in the net: round and down, 0..1.
    pub fn uv(&self, i: usize) -> Vec2 { let i = self.like(i); vec2((i % (self.cols + 1)) as f32 / self.cols as f32, (i / (self.cols + 1)) as f32 / self.rows as f32) }
    fn grid(&self) -> usize { (self.cols + 1) * (self.rows + 1) }
    /// The point of the net that an added point belongs to; of the others, themselves.
    pub fn like(&self, i: usize) -> usize { if i >= self.grid() { self.more[i - self.grid()] } else { i } }
    /// A second point in the place of one, for an edge along which the skin is cut.
    pub fn twin(&mut self, i: usize) -> usize {
        self.p.push(self.p[i]);
        self.n.push(self.n[i]);
        self.more.push(self.like(i));
        self.p.len() - 1
    }
    fn same(&mut self) {
        for i in 0..self.grid() {
            let f = self.first(i);
            (self.p[i], self.n[i]) = (self.p[f], self.n[f]);
        }
    }
    /// Evens the net out, and lays every point back `onto` the shape.
    pub fn relax(&mut self, times: usize, much: f32, onto: &dyn Fn(Vec3) -> Vec3) {
        for _ in 0..times {
            let old = self.p.clone();
            for r in 1..=self.rows {
                for c in 0..self.cols {
                    let (l, rt) = (old[self.id((c + self.cols - 1) % self.cols, r)], old[self.id(c + 1, r)]);
                    let up = old[self.id(c, r - 1)];
                    let i = self.id(c, r);
                    // The lowest row stays at its height.
                    let to = if r == self.rows { (l + rt) * 0.5 } else { (l + rt + up + old[self.id(c, r + 1)]) * 0.25 };
                    self.p[i] = onto(old[i].lerp(to, much));
                }
            }
            self.same();
        }
    }
    pub fn normals(&mut self, of: &dyn Fn(Vec3) -> Vec3) {
        for i in 0..self.grid() { self.n[i] = of(self.p[i]); }
        self.same();
    }
    /// Directions from the net itself, evened out: for shapes whose own slope is rough.
    pub fn smooth_normals(&mut self, times: usize) {
        let (cols, rows) = (self.cols, self.rows);
        for r in 0..=rows {
            for c in 0..cols {
                let (l, rt) = (self.p[self.id((c + cols - 1) % cols, r)], self.p[self.id(c + 1, r)]);
                let (up, down) = (self.p[self.id(c, r.max(1) - 1)], self.p[self.id(c, (r + 1).min(rows))]);
                let i = self.id(c, r);
                self.n[i] = (down - up).cross(rt - l).normalize_or(self.n[i]);
            }
        }
        // The pole looks where the ring around it does.
        self.n[0] = (0..cols).map(|c| self.n[self.id(c, 1)]).sum::<Vec3>().normalize_or(Vec3::Y);
        self.same();
        for _ in 0..times {
            let old = self.n.clone();
            for r in 1..=rows {
                for c in 0..cols {
                    let near = [self.id((c + cols - 1) % cols, r), self.id(c + 1, r), self.id(c, r - 1), self.id(c, (r + 1).min(rows))];
                    let i = self.id(c, r);
                    self.n[i] = (old[i] + near.iter().map(|&v| old[v]).sum::<Vec3>() * 0.5).normalize_or(old[i]);
                }
            }
            self.same();
        }
    }

    /// The place and direction between the points.
    pub fn at(&self, u: f32, v: f32) -> (Vec3, Vec3) {
        let (x, y) = ((u.rem_euclid(1.0) * self.cols as f32).min(self.cols as f32 - 0.001), (v.clamp(0.0, 1.0) * self.rows as f32).min(self.rows as f32 - 0.001));
        let (c, r, s, t) = (x as usize, y as usize, x.fract(), y.fract());
        let mix = |a: &[Vec3]| (a[self.id(c, r)] * (1.0 - s) + a[self.id(c + 1, r)] * s) * (1.0 - t) + (a[self.id(c, r + 1)] * (1.0 - s) + a[self.id(c + 1, r + 1)] * s) * t;
        (mix(&self.p), mix(&self.n).normalize_or(Vec3::Y))
    }

    /// A number that every point has, between the points.
    pub fn mix(&self, of: &[f32], u: f32, v: f32) -> f32 {
        let (x, y) = ((u.rem_euclid(1.0) * self.cols as f32).min(self.cols as f32 - 0.001), (v.clamp(0.0, 1.0) * self.rows as f32).min(self.rows as f32 - 0.001));
        let (c, r, s, t) = (x as usize, y as usize, x.fract(), y.fract());
        (of[self.id(c, r)] * (1.0 - s) + of[self.id(c + 1, r)] * s) * (1.0 - t) + (of[self.id(c, r + 1)] * (1.0 - s) + of[self.id(c + 1, r + 1)] * s) * t
    }

    /// Triangles over the points. `fine` says how long the sides of a field may be at a place with a direction.
    pub fn net(&self, fine: &dyn Fn(Vec3, Vec3) -> f32) -> Vec<[u32; 3]> {
        let (cols, rows) = (self.cols, self.rows);
        let far = |a: usize, b: usize| self.p[a].distance(self.p[b]);
        // How long a field is across and down, each measured against what the shape allows there.
        let sizes = |c: usize, r: usize, sx: usize, sy: usize| {
            let (mc, mr) = (c + sx / 2, r + sy / 2);
            let m = if sx > 1 && sy > 1 { self.id(mc, mr) } else { self.id(c, r) };
            let want = fine(self.p[m], self.n[m]);
            let turn = |a: usize, b: usize| 1.0 + 2.5 * (1.0 - self.n[a].dot(self.n[b])).clamp(0.0, 0.6);
            let across = [r, mr, r + sy].map(|y| far(self.id(c, y), self.id(c + sx, y)) * turn(self.id(c, y), self.id(c + sx, y))).into_iter().fold(0.0, f32::max);
            let down = [c, mc, c + sx].map(|x| far(self.id(x, r), self.id(x, r + sy)) * turn(self.id(x, r), self.id(x, r + sy))).into_iter().fold(0.0, f32::max);
            (across / want, down / want)
        };
        // Fields are halved across or down until they are small enough.
        let mut fields: Vec<[usize; 4]> = vec![];
        let mut todo: Vec<[usize; 4]> = (0..rows).step_by(TOP).flat_map(|r| (0..cols).step_by(TOP).map(move |c| [c, r, TOP, TOP])).collect();
        todo.reverse();
        while let Some([c, r, sx, sy]) = todo.pop() {
            let (across, down) = sizes(c, r, sx, sy);
            if sx > 1 && across > 1.0 && (across >= down || sy == 1) {
                todo.extend([[c + sx / 2, r, sx / 2, sy], [c, r, sx / 2, sy]]);
            } else if sy > 1 && down > 1.0 {
                todo.extend([[c, r + sy / 2, sx, sy / 2], [c, r, sx, sy / 2]]);
            } else {
                fields.push([c, r, sx, sy]);
            }
        }
        // The corners of all fields: where a field has corners of others on its sides, it takes them along.
        let seam = |i: usize| if i % (cols + 1) == cols { i - cols } else { i };
        let mut used = vec![false; self.p.len()];
        let mark = |used: &mut Vec<bool>, f: &[usize; 4]| for (x, y) in [(f[0], f[1]), (f[0] + f[2], f[1]), (f[0], f[1] + f[3]), (f[0] + f[2], f[1] + f[3])] { used[seam(self.id(x, y))] = true; };
        fields.iter().for_each(|f| mark(&mut used, f));
        // A field with many small neighbours on one side is halved as well, or it would be a fan of slivers.
        loop {
            let mut next = Vec::with_capacity(fields.len());
            let mut again = false;
            for f in &fields {
                let [c, r, sx, sy] = *f;
                let on_x = (1..sx).filter(|i| used[seam(self.id(c + i, r))] || used[seam(self.id(c + i, r + sy))]).count();
                let on_y = (1..sy).filter(|i| used[seam(self.id(c, r + i))] || used[seam(self.id(c + sx, r + i))]).count();
                if on_x > 2 && sx > 1 && on_x >= on_y {
                    next.extend([[c, r, sx / 2, sy], [c + sx / 2, r, sx / 2, sy]]);
                } else if on_y > 2 && sy > 1 {
                    next.extend([[c, r, sx, sy / 2], [c, r + sy / 2, sx, sy / 2]]);
                } else {
                    next.push(*f);
                    continue;
                }
                again = true;
            }
            fields = next;
            if !again { break }
            fields.iter().for_each(|f| mark(&mut used, f));
        }
        let mut tris = vec![];
        for [c, r, sx, sy] in fields {
            // Round the field: down its left side, along the bottom, up the right side and back along the top.
            let mut round: Vec<(usize, usize)> = vec![];
            round.extend((0..sy).map(|i| (c, r + i)));
            round.extend((0..sx).map(|i| (c + i, r + sy)));
            round.extend((0..sy).map(|i| (c + sx, r + sy - i)));
            round.extend((0..sx).map(|i| (c + sx - i, r)));
            round.retain(|&(x, y)| (x - c) % sx == 0 && (y - r) % sy == 0 || used[seam(self.id(x, y))]);
            // Cut off corners, the shortest cut first, until three are left.
            while round.len() > 3 {
                let n = round.len();
                let cut = (0..n).filter(|&i| {
                    let (a, b, d) = (round[(i + n - 1) % n], round[i], round[(i + 1) % n]);
                    (b.0 as i64 - a.0 as i64) * (d.1 as i64 - a.1 as i64) != (b.1 as i64 - a.1 as i64) * (d.0 as i64 - a.0 as i64)
                }).min_by(|&i, &j| {
                    let long = |i: usize| far(self.id(round[(i + n - 1) % n].0, round[(i + n - 1) % n].1), self.id(round[(i + 1) % n].0, round[(i + 1) % n].1));
                    long(i).total_cmp(&long(j)).then(i.cmp(&j))
                });
                let Some(i) = cut else { break };
                tris.push([round[(i + n - 1) % n], round[i], round[(i + 1) % n]].map(|(x, y)| self.id(x, y) as u32));
                round.remove(i);
            }
            if round.len() == 3 { tris.push([round[0], round[1], round[2]].map(|(x, y)| self.id(x, y) as u32)); }
        }
        tris.retain(|t| { let [a, b, c] = t.map(|i| self.p[i as usize]); (b - a).cross(c - a).length_squared() > 1e-16 });
        tris
    }

    /// Takes away what `keep` does not want (it is above 0 where the skin stays) and draws the edge exactly where it
    /// turns 0. `onto` lays a moved point back on the shape.
    pub fn trim(&mut self, tris: &mut Vec<[u32; 3]>, keep: &dyn Fn(Vec3) -> f32, onto: &dyn Fn(Vec3) -> Vec3) {
        let mut value = vec![f32::NAN; self.p.len()];
        for &i in tris.iter().flatten() {
            let f = self.first(i as usize);
            if value[f].is_nan() { value[f] = keep(self.p[f]); }
        }
        tris.retain(|t| t.iter().any(|&i| value[self.first(i as usize)] > 0.0));
        let mut to: Vec<(Vec3, f32)> = vec![(Vec3::ZERO, 0.0); self.p.len()];
        for t in tris.iter() {
            for k in 0..3 {
                let (a, b) = (self.first(t[k] as usize), self.first(t[(k + 1) % 3] as usize));
                for (a, b) in [(a, b), (b, a)] {
                    if value[a] > 0.0 || value[b] <= 0.0 { continue }
                    // `a` is outside and `b` inside: the edge lies between them.
                    let (mut lo, mut hi) = (0.0f32, 1.0f32);
                    for _ in 0..7 {
                        let m = (lo + hi) * 0.5;
                        if keep(self.p[a].lerp(self.p[b], m)) > 0.0 { hi = m } else { lo = m }
                    }
                    to[a].0 += self.p[a].lerp(self.p[b], hi);
                    to[a].1 += 1.0;
                }
            }
        }
        for (i, (sum, n)) in to.into_iter().enumerate() {
            if n > 0.0 { self.p[i] = onto(sum / n); }
        }
        self.same();
        // No triangle reaches across a gap between its corners.
        tris.retain(|t| { let [a, b, c] = t.map(|i| self.p[i as usize]); (b - a).cross(c - a).length_squared() > 1e-16 && keep((a + b + c) / 3.0) > -0.0015 });
    }

    /// Closes the open edge: from every point of it for which `down` gives a place, a strip runs there.
    pub fn hem(&mut self, tris: &mut Vec<[u32; 3]>, down: &dyn Fn(Vec3) -> Option<Vec3>) {
        let mut sides = std::collections::BTreeMap::<(usize, usize), (u32, [u32; 2])>::new();
        for t in tris.iter() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let (x, y) = (self.first(a as usize), self.first(b as usize));
                let e = sides.entry((x.min(y), x.max(y))).or_insert((0, [a, b]));
                (e.0, e.1) = (e.0 + 1, [a, b]);
            }
        }
        let mut below = std::collections::BTreeMap::<usize, Option<u32>>::new();
        for (_, (n, [a, b])) in sides {
            if n != 1 { continue }
            let [x, y] = [a, b].map(|v| {
                let f = self.first(v as usize);
                *below.entry(f).or_insert_with(|| down(self.p[f]).map(|p| {
                    self.p.push(p);
                    self.n.push(self.n[f]);
                    self.more.push(v as usize);
                    self.p.len() as u32 - 1
                }))
            });
            match (x, y) {
                (Some(x), Some(y)) => tris.extend([[b, a, x], [b, x, y]]),
                (Some(x), None) => tris.push([b, a, x]),
                (None, Some(y)) => tris.push([b, a, y]),
                _ => {}
            }
        }
        tris.retain(|t| { let [a, b, c] = t.map(|i| self.p[i as usize]); (b - a).cross(c - a).length_squared() > 1e-16 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A ball that is open below, as a head is at the neck, finer on one side: where fine and coarse fields meet there must be no point of one in the middle of an
    /// edge of the other, and no triangle without area.
    #[test]
    fn a_net_of_mixed_sizes_is_closed_and_has_no_empty_triangles() {
        let ball = |a: f32, b: f32| { let (t, d) = (a * std::f32::consts::TAU, b * std::f32::consts::PI * 0.8); vec3(libm::sinf(d) * libm::sinf(t), libm::cosf(d), libm::sinf(d) * libm::cosf(t)) };
        let sheet = Sheet::new(64, 32, ball);
        for much in [0.05f32, 0.2, 0.6] {
            let tris = sheet.net(&|p, _| much * (0.3 + 0.7 * (p.x + 1.0)));
            assert!(tris.len() > 20);
            let key = |i: u32| sheet.p[i as usize].to_array().map(|v| (v * 1e4).round() as i32);
            let mut edges: HashMap<([i32; 3], [i32; 3]), u32> = HashMap::new();
            for t in &tris {
                let [a, b, c] = t.map(|i| sheet.p[i as usize]);
                assert!((b - a).cross(c - a).length() > 1e-9, "a triangle without area");
                for k in 0..3 {
                    let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                    if a != b { *edges.entry((a.min(b), a.max(b))).or_default() += 1; }
                }
            }
            let low = (libm::cosf(std::f32::consts::PI * 0.8) * 1e4).round() as i32;
            let open: Vec<_> = edges.iter().filter(|((a, b), n)| **n != 2 && !(**n == 1 && a[1] == low && b[1] == low)).collect();
            assert!(open.is_empty(), "open edges at {much}: {open:?}");
        }
    }
}
