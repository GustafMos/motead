//! How much shops send for an update.
//!
//! Valve's documentation says that SteamPipe cuts every file into pieces of about 1 MB, looks for the pieces of the build
//! before in the new one, and sends the rest compressed. What it does with content that moved is not described exactly,
//! so [`Update`] has both answers: pieces found anywhere, and only in places that are a multiple of 1 MB.

use crate::{packed, tell, Id};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

pub const PIECE: usize = 1 << 20;

/// Pieces of the build that players have.
#[derive(Default)]
pub struct Old {
    /// By a sum that can be moved along a file byte by byte, then by content.
    whole: HashMap<u64, Vec<Id>>,
    /// Ends of files, shorter than a piece, by their size and sum.
    ends: HashMap<(usize, u64), HashSet<Id>>,
}

/// What of one file is new to players.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    /// Places in the file, each at most one piece long.
    pub pieces: Vec<Range<usize>>,
    /// Bytes to download for them.
    pub download: u64,
    /// The same for a shop that finds pieces only where they were, or a multiple of a piece away.
    pub download_in_place: u64,
}

/// Any odd number that is not small.
const TURN: u64 = 0x5851_f42d_4c95_7f2d;

fn sum(data: &[u8]) -> u64 {
    data.iter().fold(0, |s, b| s.wrapping_mul(TURN).wrapping_add(*b as u64 + 1))
}

impl Old {
    pub fn add(&mut self, file: &Path) -> Result<(), String> {
        for p in read(file)?.chunks(PIECE) {
            if p.len() == PIECE {
                let ids = self.whole.entry(sum(p)).or_default();
                let id = Id::of(p);
                if !ids.contains(&id) {
                    ids.push(id);
                }
            } else {
                self.ends.entry((p.len(), sum(p))).or_default().insert(Id::of(p));
            }
        }
        Ok(())
    }

    fn knows(&self, piece: &[u8]) -> bool {
        match piece.len() {
            PIECE => self.found(sum(piece), piece),
            n => self.ends.get(&(n, sum(piece))).is_some_and(|e| e.contains(&Id::of(piece))),
        }
    }
    fn found(&self, sum: u64, piece: &[u8]) -> bool {
        self.whole.get(&sum).is_some_and(|ids| ids.contains(&Id::of(piece)))
    }

    /// Compare a file of the new build, whatever it is called.
    pub fn update(&self, file: &Path) -> Result<Update, String> {
        let data = read(file)?;
        let mut u = Update { pieces: self.new_in(&data), ..Default::default() };
        let mut sizes = HashMap::new();
        let mut size = |r: Range<usize>| *sizes.entry(r.clone()).or_insert_with(|| packed(&data[r]).len() as u64);
        u.download = u.pieces.iter().cloned().map(&mut size).sum();
        u.download_in_place = (0..data.len()).step_by(PIECE).map(|a| a..data.len().min(a + PIECE)).filter(|r| !self.knows(&data[r.clone()])).map(&mut size).sum();
        Ok(u)
    }

    fn new_in(&self, data: &[u8]) -> Vec<Range<usize>> {
        // What a byte adds to the sum when it leaves at the front.
        let last = (1..PIECE).fold(1u64, |p, _| p.wrapping_mul(TURN));
        let mut gaps: Vec<Range<usize>> = vec![];
        let (mut at, mut begin) = (0, 0);
        let mut now = None;
        while at + PIECE <= data.len() {
            let s = *now.get_or_insert_with(|| sum(&data[at..at + PIECE]));
            if self.found(s, &data[at..at + PIECE]) {
                gaps.push(begin..at);
                at += PIECE;
                begin = at;
                now = None;
                continue;
            }
            now = data.get(at + PIECE).map(|b| s.wrapping_sub(last.wrapping_mul(data[at] as u64 + 1)).wrapping_mul(TURN).wrapping_add(*b as u64 + 1));
            at += 1;
        }
        // The longest end of an old file that this one ends with too.
        let (mut s, mut turn, mut end) = (0u64, 1u64, 0);
        for (n, b) in data[begin..].iter().rev().take(PIECE - 1).enumerate() {
            s = s.wrapping_add(turn.wrapping_mul(*b as u64 + 1));
            turn = turn.wrapping_mul(TURN);
            if self.ends.get(&(n + 1, s)).is_some_and(|ids| ids.contains(&Id::of(&data[data.len() - n - 1..]))) {
                end = n + 1;
            }
        }
        gaps.push(begin..data.len() - end);
        gaps.into_iter().flat_map(|g| (g.start..g.end).step_by(PIECE).map(move |a| a..g.end.min(a + PIECE))).collect()
    }
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(file).map_err(|e| tell(file, e))
}

/// How much an installed copy of `old` fetches for `new` from a folder made by [`crate::publish`], roughly: without
/// the list of files.
pub fn own_download(old: &[PathBuf], new: &[PathBuf]) -> Result<u64, String> {
    let mut have = HashSet::new();
    for f in old {
        have.extend(crate::pieces(f)?.into_iter().map(|p| p.0));
    }
    let mut bytes = 0;
    for f in new {
        let from = std::fs::File::open(f).map_err(|e| tell(f, e))?;
        crate::cut(from, |_, data| {
            if have.insert(Id::of(data)) {
                bytes += packed(data).len() as u64;
            }
            Ok(())
        })?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::noise;

    #[test]
    fn moved_content_is_found() {
        let dir = std::env::temp_dir().join(format!("mote-shop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a");
        let a = noise(3, 5 * PIECE + 1000);
        std::fs::write(&file, &a).unwrap();
        let mut old = Old::default();
        old.add(&file).unwrap();
        assert_eq!(old.update(&file).unwrap(), Update::default());

        // One byte in the second piece.
        let mut b = a.clone();
        b[PIECE + 5] ^= 1;
        assert_eq!(old.new_in(&b), [PIECE..2 * PIECE]);
        // Ten bytes in front of everything: nothing else is new, but no piece is in its place.
        let c = [&[7; 10], &a[..]].concat();
        assert_eq!(old.new_in(&c), [0..10]);
        std::fs::write(&file, &c).unwrap();
        let u = old.update(&file).unwrap();
        assert!(u.download < 30 && u.download_in_place > 5 * PIECE as u64, "{u:?}");
        // Another order of the pieces.
        assert_eq!(old.new_in(&[&a[2 * PIECE..4 * PIECE], &a[..PIECE]].concat()), []);
        assert_eq!(old.new_in(&[]), []);
        assert_eq!(old.new_in(b"new"), [0..3]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
