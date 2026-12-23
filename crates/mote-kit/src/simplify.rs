//! Fewer triangles for the same shape: takes away the points that are missed least (Garland and Heckbert's quadrics).
//!
//! Points are never moved, so colors, bones and face shapes stay right.

use crate::maths::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Squared distance to a set of planes.
#[derive(Clone, Copy, Default)]
struct Planes([f64; 10]);

impl Planes {
    fn of(n: Vec3, p: Vec3, weight: f64) -> Planes {
        let (a, b, c) = (n.x as f64, n.y as f64, n.z as f64);
        let d = -(n.as_dvec3().dot(p.as_dvec3()));
        Planes([a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d].map(|v| v * weight))
    }
    fn add(&mut self, o: &Planes) { (0..10).for_each(|i| self.0[i] += o.0[i]) }
    fn at(&self, p: Vec3) -> f64 {
        let (x, y, z, q) = (p.x as f64, p.y as f64, p.z as f64, &self.0);
        q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x + q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y + q[7] * z * z + 2.0 * q[8] * z + q[9]
    }
}

/// Brings `tris` down to about `most`. `care` says how much each point matters, 1 = as usual.
pub fn simplify(p: &[Vec3], c: &[Vec3], care: &[f32], tris: &mut Vec<[u32; 3]>, most: usize) {
    if tris.len() <= most {
        return;
    }
    let area = |t: &[u32; 3]| { let [a, b, c] = t.map(|i| p[i as usize]); (b - a).cross(c - a) };
    let mut q = vec![Planes::default(); p.len()];
    let mut of: Vec<Vec<u32>> = vec![vec![]; p.len()];
    let mut edges = std::collections::HashMap::<(u32, u32), (u32, u32)>::new();
    for (i, t) in tris.iter().enumerate() {
        let a = area(t);
        let plane = Planes::of(a.normalize_or(Vec3::Y), p[t[0] as usize], a.length() as f64);
        for k in 0..3 {
            q[t[k] as usize].add(&plane);
            of[t[k] as usize].push(i as u32);
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_insert((0, i as u32)).0 += 1;
        }
    }
    let mut edges: Vec<_> = edges.into_iter().collect();
    edges.sort_unstable();
    // An open edge is held by a wall that stands on it.
    for ((a, b), (n, t)) in &edges {
        if *n == 1 {
            let along = p[*b as usize] - p[*a as usize];
            let wall = Planes::of(along.cross(area(&tris[*t as usize])).normalize_or(Vec3::Y), p[*a as usize], along.length_squared() as f64 * 4.0);
            q[*a as usize].add(&wall);
            q[*b as usize].add(&wall);
        }
    }
    let mut stamp = vec![0u32; p.len()];
    // What it costs to pull `a` onto `b`.
    let price = |q: &[Planes], a: usize, b: usize| {
        let mut s = q[a];
        s.add(&q[b]);
        let near = (p[a] - p[b]).length_squared() as f64;
        (s.at(p[b]).max(0.0) + near * near * 0.002 + near * (c[a] - c[b]).length_squared() as f64 * 0.12) * care[a] as f64
    };
    let key = |v: f64| (v * 1e18) as u64;
    let mut heap = BinaryHeap::new();
    let push = |heap: &mut BinaryHeap<_>, q: &[Planes], stamp: &[u32], a: u32, b: u32| {
        let (x, y) = (key(price(q, a as usize, b as usize)), key(price(q, b as usize, a as usize)));
        let (v, a, b) = if x <= y { (x, a, b) } else { (y, b, a) };
        heap.push(Reverse((v, a, b, stamp[a as usize], stamp[b as usize])));
    };
    for ((a, b), _) in &edges {
        push(&mut heap, &q, &stamp, *a, *b);
    }
    let mut live = vec![true; tris.len()];
    let mut left = tris.len();
    while left > most {
        let Some(Reverse((_, a, b, sa, sb))) = heap.pop() else { break };
        if stamp[a as usize] != sa || stamp[b as usize] != sb {
            continue;
        }
        let around = |of: &[Vec<u32>], live: &[bool], tris: &[[u32; 3]], v: u32| -> Vec<u32> { of[v as usize].iter().copied().filter(|&t| live[t as usize] && tris[t as usize].contains(&v)).collect() };
        let mine = around(&of, &live, tris, a);
        // No triangle may turn over, and the surface must not grow together.
        let bad = mine.iter().any(|&t| {
            let old = tris[t as usize];
            if old.contains(&b) { return false }
            let new = old.map(|i| if i == a { b } else { i });
            let (x, y) = (area(&old), area(&new));
            x.dot(y) < 0.25 * x.length() * y.length() || y.length_squared() < 1e-14
        });
        let ring = |v: u32| { let mut r: Vec<u32> = around(&of, &live, tris, v).iter().flat_map(|&t| tris[t as usize]).filter(|&i| i != v).collect(); r.sort_unstable(); r.dedup(); r };
        let (ra, rb) = (ring(a), ring(b));
        if bad || ra.iter().filter(|i| rb.binary_search(i).is_ok()).count() > 2 {
            continue;
        }
        for t in mine {
            if tris[t as usize].contains(&b) {
                live[t as usize] = false;
                left -= 1;
            } else {
                tris[t as usize].iter_mut().filter(|i| **i == a).for_each(|i| *i = b);
                of[b as usize].push(t);
            }
        }
        let moved = q[a as usize];
        q[b as usize].add(&moved);
        stamp[a as usize] += 1;
        stamp[b as usize] += 1;
        for i in ra.into_iter().chain(rb) {
            if i != a && i != b {
                push(&mut heap, &q, &stamp, i, b);
            }
        }
    }
    let mut i = 0;
    tris.retain(|_| { i += 1; live[i - 1] });
}
