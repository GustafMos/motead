//! A tile set: which tiles there are, how they may be turned and which sides fit together.

use crate::net::Net;
use serde::Deserialize;
use std::collections::BTreeMap;

pub type At = [i32; 3];

/// Neighbours in the order of the sides: -z, +x, +z, -x, up, down.
pub const STEPS: [At; 6] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0], [0, 1, 0], [0, -1, 0]];
pub const fn opposite(side: usize) -> usize {
    match side {
        4 => 5,
        5 => 4,
        s => (s + 2) % 4,
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    /// Model or mesh file, scene file: whatever the game puts there. The solver does not look at them.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub scene: String,
    #[serde(default = "one")]
    pub weight: f64,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Sockets at -z, +x, +z and -x, as the tile stands at turn 0.
    pub sides: [String; 4],
    #[serde(default)]
    pub up: String,
    #[serde(default)]
    pub down: String,
    /// Quarter turns it may take. Left out: all that look different by their sides.
    #[serde(default)]
    pub turns: Option<Vec<u8>>,
}
fn one() -> f64 {
    1.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default = "metre")]
    cell: [f32; 3],
    #[serde(default)]
    border: Option<String>,
    #[serde(default)]
    fits: Vec<[String; 2]>,
    #[serde(default)]
    net: Option<Net>,
    tiles: BTreeMap<String, Tile>,
}
fn metre() -> [f32; 3] {
    [1.0; 3]
}

/// A tile in one of its turns. Numbers of variants are only valid for the set they come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Variant {
    pub tile: usize,
    pub turn: u8,
}

pub struct Set {
    /// Size of a cell in metres, for whoever places the tiles.
    pub cell: [f32; 3],
    /// By name, in alphabetical order.
    pub tiles: Vec<(String, Tile)>,
    /// Which side forms one net, see `Net`.
    pub net: Option<Net>,
    pub(crate) variants: Vec<Variant>,
    /// By variant. A tile does not become more frequent because it has more turns.
    pub(crate) weights: Vec<f64>,
    /// Words of 64 variants in a set of variants.
    pub(crate) words: usize,
    /// `[side][variant]`: variants that may stand on that side of it.
    pub(crate) beside: [Vec<Vec<u64>>; 6],
    /// `[side]`: variants that may have the border of the area on that side.
    pub(crate) edge: [Vec<u64>; 6],
}

/// `a>` fits `a<`, everything else fits its equal, and `*` fits all.
fn fit(a: &str, b: &str, pairs: &[[String; 2]]) -> bool {
    if a == "*" || b == "*" {
        return true;
    }
    let same = match (a.strip_suffix('>'), a.strip_suffix('<')) {
        (Some(stem), _) => b.strip_suffix('<') == Some(stem),
        (_, Some(stem)) => b.strip_suffix('>') == Some(stem),
        _ => a == b,
    };
    same || pairs.iter().any(|[x, y]| (x == a && y == b) || (x == b && y == a))
}

pub(crate) fn put(set: &mut [u64], i: usize) {
    set[i / 64] |= 1 << (i % 64);
}

impl Set {
    pub fn parse(json: &str) -> Result<Set, String> {
        let file: File = serde_json::from_str(json).map_err(|e| format!("tile set: {e}"))?;
        if file.tiles.is_empty() {
            return Err("tile set: `tiles` is empty".into());
        }
        let known: std::collections::BTreeSet<&str> = file.tiles.values().flat_map(|t| t.sides.iter().chain([&t.up, &t.down])).map(String::as_str).collect();
        // Only the border may have a name of its own, for `fits`.
        for name in file.fits.iter().flatten().chain(&file.border).chain(file.net.as_ref().map(|n| &n.side)) {
            let edge = file.border.as_ref() == Some(name) && file.fits.iter().flatten().any(|f| f == name);
            if !known.contains(name.as_str()) && !edge {
                return Err(format!("tile set: no tile has a side {name:?}; there are {known:?}"));
            }
        }
        let tiles: Vec<(String, Tile)> = file.tiles.into_iter().collect();
        let mut variants = Vec::new();
        for (tile, (name, t)) in tiles.iter().enumerate() {
            if name.contains(['@', '!']) {
                return Err(format!("tile {name:?}: names may not contain @ or !"));
            }
            if !(t.weight >= 0.0 && t.weight.is_finite()) {
                return Err(format!("tile {name:?}: weight must be 0 or more"));
            }
            let [a, b, c, d] = &t.sides;
            let turned = t.up.ends_with('^') || t.down.ends_with('^');
            let turns = match &t.turns {
                Some(turns) if turns.is_empty() || turns.iter().any(|t| *t > 3) => return Err(format!("tile {name:?}: turns are 0, 1, 2 and 3")),
                Some(turns) => turns.clone(),
                None if a == b && b == c && c == d && !turned => vec![0],
                None if a == c && b == d && !turned => vec![0, 1],
                None => vec![0, 1, 2, 3],
            };
            variants.extend(turns.into_iter().map(|turn| Variant { tile, turn }));
        }
        let words = variants.len().div_ceil(64);
        // One turn takes -z to -x, so what is on a side now came from `turn` sides further on.
        let socket = |v: &Variant, side: usize| -> &str {
            let t = &tiles[v.tile].1;
            match side {
                4 => &t.up,
                5 => &t.down,
                s => &t.sides[(s + v.turn as usize) % 4],
            }
        };
        let beside = std::array::from_fn(|side| {
            variants.iter().map(|v| {
                let mut set = vec![0; words];
                let own = socket(v, side);
                for (i, o) in variants.iter().enumerate() {
                    if fit(own, socket(o, opposite(side)), &file.fits) && !(own.ends_with('^') && v.turn != o.turn) {
                        put(&mut set, i);
                    }
                }
                set
            }).collect()
        });
        let edge = std::array::from_fn(|side| {
            let mut set = vec![0; words];
            for (i, v) in variants.iter().enumerate() {
                if side > 3 || file.border.as_ref().is_none_or(|b| fit(b, socket(v, side), &file.fits) || file.net.as_ref().is_some_and(|n| n.side == socket(v, side))) {
                    put(&mut set, i);
                }
            }
            set
        });
        let weights = variants.iter().map(|v| tiles[v.tile].1.weight / variants.iter().filter(|o| o.tile == v.tile).count() as f64).collect();
        Ok(Set { cell: file.cell, net: file.net, tiles, variants, weights, words, beside, edge })
    }

    /// The turns that a tile may take, by its place in `tiles`.
    pub fn turns(&self, tile: usize) -> impl Iterator<Item = u8> + '_ {
        self.variants.iter().filter(move |v| v.tile == tile).map(|v| v.turn)
    }

    /// Variants named by a tile or a tag. `name@1` means only that turn.
    pub(crate) fn named(&self, name: &str) -> Result<Vec<u64>, String> {
        let (name, turn) = match name.split_once('@') {
            Some((n, t)) => (n, Some(t.parse::<u8>().map_err(|_| format!("{name:?}: after @ comes a turn, 0 to 3"))?)),
            None => (name, None),
        };
        let mut set = vec![0; self.words];
        let mut known = false;
        for (i, v) in self.variants.iter().enumerate() {
            let (own, t) = &self.tiles[v.tile];
            if own == name || t.tags.iter().any(|t| t == name) {
                known = true;
                if turn.is_none_or(|t| t == v.turn) {
                    put(&mut set, i);
                }
            }
        }
        if known { Ok(set) } else { Err(format!("no tile and no tag is called {name:?}; tiles: {}", self.tiles.iter().map(|t| t.0.as_str()).collect::<Vec<_>>().join(", "))) }
    }
    /// All that one of `names` means, without what stands there with a `!`.
    pub(crate) fn chosen(&self, names: &[String]) -> Result<Vec<u64>, String> {
        let only = names.iter().all(|n| n.starts_with('!'));
        let mut set = vec![if only { u64::MAX } else { 0 }; self.words];
        for n in names.iter().filter(|n| !n.starts_with('!')) {
            for (a, b) in set.iter_mut().zip(self.named(n)?) {
                *a |= b;
            }
        }
        for n in names {
            if let Some(n) = n.strip_prefix('!') {
                for (a, b) in set.iter_mut().zip(self.named(n)?) {
                    *a &= !b;
                }
            }
        }
        Ok(set)
    }
}
