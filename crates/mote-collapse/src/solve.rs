//! The solver: every cell starts with all tiles; whatever cannot fit its neighbours is crossed out until
//! one is left everywhere. A choice that leads nowhere is taken back.

use crate::set::{opposite, put, At, Set, STEPS};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub at: At,
    pub tile: String,
    pub turn: u8,
}

/// What to fill, and what is known before.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    /// The area, in any shape.
    pub cells: Vec<At>,
    /// Tiles that stay, inside the area or around it. They need not fit each other.
    pub given: Vec<Placed>,
    /// Only these tiles or tags in a cell. `name@1` is one turn of it, `!name` excludes.
    pub limits: Vec<(At, Vec<String>)>,
    /// A tile or tag with the least and the most times it may stand in the area.
    pub counts: Vec<(String, u32, u32)>,
    pub seed: u64,
}

/// There is no way to fill the area, or none was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Stuck {
    /// The cell that nothing fitted into most often.
    pub at: At,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub tile: String,
    pub turn: u8,
    pub weight: f64,
}

pub(crate) struct Rng(pub u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

const NONE: u32 = u32::MAX;
/// How often the whole area is begun again with other choices.
const STARTS: u64 = 12;
/// How many nets are tried before the area is filled without one.
const PLANS: u64 = 8;

struct Count {
    mask: Vec<u64>,
    least: u32,
    most: u32,
    name: String,
}

struct Run<'a> {
    set: &'a Set,
    at: Vec<At>,
    /// Neighbours by number of the cell, or NONE.
    near: Vec<[u32; 6]>,
    given: Vec<bool>,
    /// `words` numbers for each cell: the variants that are still possible.
    open: Vec<u64>,
    counts: Vec<Count>,
    /// What was changed, to take it back: number in `open`, value before.
    trail: Vec<(u32, u64)>,
    queue: Vec<u32>,
    queued: Vec<bool>,
    /// Cells by how few variants are left, some of them out of date.
    heap: BinaryHeap<Reverse<(u32, u32, u32)>>,
    rng: Rng,
    blame: Vec<u32>,
}

/// The number of the cell where nothing is possible any more.
type Dead = usize;

impl<'a> Run<'a> {
    /// `plan`: variants that a net needs in its cells.
    fn new(set: &'a Set, ask: &Ask, plan: &[(At, Vec<u64>)]) -> Result<Self, Stuck> {
        let wrong = |at: At, why: String| Stuck { at, why };
        let mut number: HashMap<At, u32> = HashMap::new();
        let mut at = Vec::new();
        for c in &ask.cells {
            number.entry(*c).or_insert_with(|| {
                at.push(*c);
                at.len() as u32 - 1
            });
        }
        let w = set.words;
        let mut all = vec![0; w];
        (0..set.variants.len()).filter(|i| set.tiles[set.variants[*i].tile].1.weight > 0.0).for_each(|i| put(&mut all, i));
        let mut open = all.repeat(at.len());
        let mut given = vec![false; at.len()];
        let near: Vec<[u32; 6]> = at.iter().map(|c| STEPS.map(|s| number.get(&[c[0] + s[0], c[1] + s[1], c[2] + s[2]]).copied().unwrap_or(NONE))).collect();
        let mut walled: Vec<[bool; 6]> = near.iter().map(|n| n.map(|n| n == NONE)).collect();
        // Limits first, so that a fixed tile may stand where a limit says otherwise.
        for (c, names) in &ask.limits {
            let Some(&i) = number.get(c) else { continue };
            let allowed = set.chosen(names).map_err(|e| wrong(*c, e))?;
            for (o, a) in open[i as usize * w..][..w].iter_mut().zip(allowed) {
                *o &= a;
            }
        }
        for (c, allowed) in plan {
            let Some(&i) = number.get(c) else { continue };
            for (o, a) in open[i as usize * w..][..w].iter_mut().zip(allowed) {
                *o &= a;
            }
        }
        for g in &ask.given {
            let one = set.variants.iter().position(|v| v.turn == g.turn && set.tiles[v.tile].0 == g.tile);
            // A turn that looks like another one, such as a round post turned once.
            let one = one.or_else(|| set.variants.iter().position(|v| v.turn == g.turn % 2 && set.tiles[v.tile].0 == g.tile)).or_else(|| set.variants.iter().position(|v| v.turn == 0 && set.tiles[v.tile].0 == g.tile));
            let one = one.ok_or_else(|| wrong(g.at, format!("no tile is called {:?} and may stand in turn {}", g.tile, g.turn)))?;
            let mut only = vec![0; w];
            put(&mut only, one);
            if let Some(&i) = number.get(&g.at) {
                open[i as usize * w..][..w].copy_from_slice(&only);
                given[i as usize] = true;
                continue;
            }
            for (side, s) in STEPS.iter().enumerate() {
                if let Some(&i) = number.get(&[g.at[0] + s[0], g.at[1] + s[1], g.at[2] + s[2]]) {
                    let i = i as usize;
                    walled[i][opposite(side)] = false;
                    for (o, a) in open[i * w..][..w].iter_mut().zip(&set.beside[side][one]) {
                        *o &= a;
                    }
                }
            }
        }
        for i in 0..at.len() {
            for side in 0..4 {
                if walled[i][side] && !given[i] {
                    for (o, a) in open[i * w..][..w].iter_mut().zip(&set.edge[side]) {
                        *o &= a;
                    }
                }
            }
        }
        let mut counts = Vec::new();
        for (name, least, most) in &ask.counts {
            counts.push(Count { mask: set.named(name).map_err(|e| wrong(at.first().copied().unwrap_or_default(), e))?, least: *least, most: *most, name: name.clone() });
        }
        let n = at.len();
        Ok(Run { set, at, near, given, open, counts, trail: Vec::new(), queue: Vec::new(), queued: vec![false; n], heap: BinaryHeap::new(), rng: Rng(ask.seed), blame: vec![0; n] })
    }

    fn cell(&self, i: usize) -> &[u64] {
        &self.open[i * self.set.words..][..self.set.words]
    }
    fn left(&self, i: usize) -> u32 {
        self.cell(i).iter().map(|w| w.count_ones()).sum()
    }
    fn offer(&mut self, i: usize) {
        let left = self.left(i);
        if left > 1 {
            let noise = self.rng.next() as u32;
            self.heap.push(Reverse((left, noise, i as u32)));
        }
    }
    /// Keep only what is in `mask`, or only what is not.
    fn keep(&mut self, i: usize, mask: &[u64], without: bool) -> Result<(), Dead> {
        let w = self.set.words;
        let (mut changed, mut any) = (false, 0);
        for k in 0..w {
            let old = self.open[i * w + k];
            let new = old & if without { !mask[k] } else { mask[k] };
            if new != old {
                self.trail.push(((i * w + k) as u32, old));
                self.open[i * w + k] = new;
                changed = true;
            }
            any |= new;
        }
        if any == 0 {
            return Err(i);
        }
        if changed {
            self.offer(i);
            if !self.queued[i] {
                self.queued[i] = true;
                self.queue.push(i as u32);
            }
        }
        Ok(())
    }
    /// Cross out whatever no longer fits, until nothing changes.
    fn settle(&mut self) -> Result<(), Dead> {
        let result = self.spread();
        for i in self.queue.drain(..) {
            self.queued[i as usize] = false;
        }
        result
    }
    fn spread(&mut self) -> Result<(), Dead> {
        let (set, w) = (self.set, self.set.words);
        loop {
            while let Some(i) = self.queue.pop() {
                let i = i as usize;
                self.queued[i] = false;
                for side in 0..6 {
                    let o = self.near[i][side];
                    if o == NONE || self.given[o as usize] {
                        continue;
                    }
                    let mut may = [0u64; 16];
                    let mut long = Vec::new();
                    let may: &mut [u64] = if w <= 16 {
                        &mut may[..w]
                    } else {
                        long.resize(w, 0);
                        &mut long
                    };
                    for k in 0..w {
                        let mut bits = self.open[i * w + k];
                        while bits != 0 {
                            let v = k * 64 + bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            for (m, b) in may.iter_mut().zip(&set.beside[side][v]) {
                                *m |= b;
                            }
                        }
                    }
                    self.keep(o as usize, may, false)?;
                }
            }
            if !self.tally()? {
                return Ok(());
            }
        }
    }
    /// Look after the numbers that were asked for. True when that crossed something out.
    fn tally(&mut self) -> Result<bool, Dead> {
        let before = self.trail.len();
        for c in 0..self.counts.len() {
            let mask = std::mem::take(&mut self.counts[c].mask);
            let result = self.tally_one(&mask, self.counts[c].least, self.counts[c].most);
            self.counts[c].mask = mask;
            result?;
        }
        Ok(self.trail.len() > before)
    }
    fn tally_one(&mut self, mask: &[u64], least: u32, most: u32) -> Result<(), Dead> {
        let (mut sure, mut maybe) = (0, Vec::new());
        for i in 0..self.at.len() {
            let own = self.cell(i);
            let inside = own.iter().zip(mask).any(|(a, m)| a & m != 0);
            let outside = own.iter().zip(mask).any(|(a, m)| a & !m != 0);
            match (inside, outside) {
                (true, false) => sure += 1,
                (true, true) => maybe.push(i),
                _ => {}
            }
        }
        if sure > most || sure + (maybe.len() as u32) < least {
            return Err(maybe.first().copied().unwrap_or(0));
        }
        if maybe.is_empty() || sure < most && sure + maybe.len() as u32 > least {
            return Ok(());
        }
        let full = sure == most;
        maybe.into_iter().try_for_each(|i| self.keep(i, mask, full))
    }
    fn back_to(&mut self, mark: usize) {
        while self.trail.len() > mark {
            let (k, old) = self.trail.pop().unwrap();
            self.open[k as usize] = old;
            self.offer(k as usize / self.set.words);
        }
    }
    /// The next cell to decide, and what to try there.
    fn choose(&mut self) -> Option<(usize, Vec<u64>)> {
        // What has to stand somewhere comes first, while there is still room for it.
        for c in 0..self.counts.len() {
            if self.counts[c].least == 0 {
                continue;
            }
            let mask = &self.counts[c].mask;
            let cells: Vec<(bool, usize)> = (0..self.at.len()).filter(|i| self.cell(*i).iter().zip(mask).any(|(a, m)| a & m != 0)).map(|i| (self.cell(i).iter().zip(mask).all(|(a, m)| a & !m == 0), i)).collect();
            let sure = cells.iter().filter(|c| c.0).count() as u32;
            if sure < self.counts[c].least {
                let free: Vec<usize> = cells.iter().filter(|c| !c.0).map(|c| c.1).collect();
                let i = free[(self.rng.next() % free.len() as u64) as usize];
                return Some((i, self.counts[c].mask.clone()));
            }
        }
        while let Some(Reverse((left, _, i))) = self.heap.pop() {
            let i = i as usize;
            if left < 2 || self.left(i) != left {
                continue;
            }
            let w = self.set.words;
            let weights: Vec<(usize, f64)> = (0..self.set.variants.len()).filter(|v| self.open[i * w + v / 64] >> (v % 64) & 1 == 1).map(|v| (v, self.set.weight(v))).collect();
            let mut pick = self.rng.unit() * weights.iter().map(|x| x.1).sum::<f64>();
            let v = weights.iter().find(|x| {
                pick -= x.1;
                pick < 0.0
            }).unwrap_or(&weights[weights.len() - 1]).0;
            let mut only = vec![0; w];
            put(&mut only, v);
            return Some((i, only));
        }
        None
    }
    fn begin(&mut self) -> Result<(), Dead> {
        for i in 0..self.at.len() {
            if self.cell(i).iter().all(|w| *w == 0) {
                return Err(i);
            }
            if !self.queued[i] {
                self.queued[i] = true;
                self.queue.push(i as u32);
            }
            self.offer(i);
        }
        self.settle()
    }
    /// Decide everything. `patience` is how many wrong choices may be taken back. False: it ran out.
    fn finish(&mut self, mut patience: usize) -> Result<bool, Dead> {
        let mut choices: Vec<(usize, Vec<u64>, usize)> = Vec::new();
        while let Some((i, mask)) = self.choose() {
            choices.push((i, mask.clone(), self.trail.len()));
            let mut result = self.keep(i, &mask, false).and_then(|_| self.settle());
            while let Err(dead) = result {
                self.blame[dead] += 1;
                let Some((i, mask, mark)) = choices.pop() else { return Err(dead) };
                self.back_to(mark);
                if patience == 0 {
                    return Ok(false);
                }
                patience -= 1;
                result = self.keep(i, &mask, true).and_then(|_| self.settle());
            }
        }
        Ok(true)
    }
    fn stuck(&self, dead: Dead) -> Stuck {
        let at = self.at.get(dead).copied().unwrap_or_default();
        let numbers: Vec<String> = self.counts.iter().map(|c| format!("{} {} to {}", c.name, c.least, c.most)).collect();
        let also = if numbers.is_empty() { String::new() } else { format!(", with the numbers asked for ({})", numbers.join(", ")) };
        Stuck { at, why: format!("no tile fits at {at:?}{also}") }
    }
}

impl Set {
    pub(crate) fn weight(&self, v: usize) -> f64 {
        self.weights[v]
    }

    /// Fill the area. The same question with the same seed gives the same answer everywhere.
    pub fn solve(&self, ask: &Ask) -> Result<Vec<Placed>, Stuck> {
        if self.net.is_some() {
            for k in 0..PLANS {
                let plan = self.plan(&ask.cells, &ask.given, ask.seed.wrapping_add(k.wrapping_mul(0xA076_1D64_78BD_642F)));
                if let Ok(found) = self.solve_planned(ask, &plan, 3) {
                    return Ok(found);
                }
            }
        }
        self.solve_planned(ask, &[], STARTS)
    }

    fn solve_planned(&self, ask: &Ask, plan: &[(At, Vec<u64>)], starts: u64) -> Result<Vec<Placed>, Stuck> {
        let mut run = Run::new(self, ask, plan)?;
        if run.at.is_empty() {
            return Ok(Vec::new());
        }
        run.begin().map_err(|dead| run.stuck(dead))?;
        let mark = run.trail.len();
        for start in 0..starts {
            run.rng = Rng(ask.seed ^ start.wrapping_mul(0xD1B5_4A32_D192_ED03));
            match run.finish(200 + run.at.len() * 2) {
                Ok(true) => {
                    let one = |i: usize| run.cell(i).iter().enumerate().find(|w| *w.1 != 0).map(|(k, w)| k * 64 + w.trailing_zeros() as usize).unwrap();
                    return Ok(run.at.iter().enumerate().map(|(i, at)| {
                        let v = self.variants[one(i)];
                        Placed { at: *at, tile: self.tiles[v.tile].0.clone(), turn: v.turn }
                    }).collect());
                }
                Ok(false) => run.back_to(mark),
                Err(dead) => return Err(run.stuck(dead)),
            }
        }
        let worst = (0..run.at.len()).max_by_key(|i| (run.blame[*i], Reverse(*i))).unwrap_or(0);
        let Stuck { at, why } = run.stuck(worst);
        Err(Stuck { at, why: format!("gave up after {starts} starts; most often {why}") })
    }

    /// What may stand in one cell so that the rest of `ask.cells` can still be filled, likeliest first.
    pub fn options(&self, at: At, ask: &Ask) -> Result<Vec<Choice>, Stuck> {
        let mut ask = ask.clone();
        ask.given.retain(|g| g.at != at);
        if !ask.cells.contains(&at) {
            ask.cells.push(at);
        }
        let mut run = Run::new(self, &ask, &[])?;
        if run.begin().is_err() {
            return Ok(Vec::new());
        }
        let i = run.at.iter().position(|c| *c == at).unwrap();
        let mark = run.trail.len();
        let may = run.cell(i).to_vec();
        let mut found = Vec::new();
        for (v, variant) in self.variants.iter().enumerate() {
            if may[v / 64] >> (v % 64) & 1 == 0 {
                continue;
            }
            let mut only = vec![0; self.words];
            put(&mut only, v);
            run.rng = Rng(ask.seed);
            let fits = run.keep(i, &only, false).and_then(|_| run.settle()).and_then(|_| run.finish(60 + run.at.len())) == Ok(true);
            run.back_to(mark);
            if fits {
                found.push(Choice { tile: self.tiles[variant.tile].0.clone(), turn: variant.turn, weight: self.weight(v) });
            }
        }
        found.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        Ok(found)
    }
}
