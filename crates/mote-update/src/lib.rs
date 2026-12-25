//! Updates that hold only what changed. Knows nothing about games: a release is a folder with files.
//!
//! - [`publish`] adds a release to a folder that any web host can serve. Only new files are to be uploaded.
//! - [`install`] makes a release from that folder, an older one that is already there, and as few downloads as possible.
//! - [`shop`] tells how large an update is for shops that compare pieces of 1 MB, as Steam does.
//!
//! Files are cut where their content says so ([`cut`]), so an insertion moves the cuts along with it, and the pieces
//! behind it stay the same. docs/UPDATES.md describes the folder.

#![forbid(unsafe_code)]

mod fetch;
mod publish;
pub mod shop;
mod table;

pub use fetch::{install, newest, Done, Folder, Progress, Source, Web};
pub use publish::{publish, Published};
pub use table::Latest;

use sha2::{Digest, Sha256};
use std::path::Path;

/// Names a piece of data by its content: the first half of its SHA-256.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub [u8; 16]);

impl Id {
    pub fn of(data: &[u8]) -> Id {
        Id::end(Sha256::new_with_prefix(data))
    }
    fn end(h: Sha256) -> Id {
        Id(h.finalize()[..16].try_into().expect("SHA-256 has 32 bytes"))
    }
    fn parse(text: &str) -> Option<Id> {
        if text.len() != 32 || !text.is_ascii() {
            return None;
        }
        let mut out = [0; 16];
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Id(out))
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}
impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

const SMALLEST: usize = 16 << 10;
const LARGEST: usize = 256 << 10;

/// Where the first piece of `data` ends: 80 KB on average. The same bytes are cut the same way wherever they stand.
/// `data` must hold [`LARGEST`] bytes, or everything up to the end of the file.
fn first(data: &[u8]) -> usize {
    const fn random() -> [u64; 256] {
        let (mut t, mut i) = ([0u64; 256], 0);
        while i < 256 {
            // SplitMix64. Never change this: all games would be downloaded as a whole once.
            let mut z = (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            t[i] = z ^ (z >> 31);
            i += 1;
        }
        t
    }
    static RANDOM: [u64; 256] = random();
    let end = data.len().min(LARGEST);
    let mut hash = 0u64;
    // The last 64 bytes decide, because older ones have left the number.
    for (i, b) in data[..end].iter().enumerate().skip(SMALLEST - 64) {
        hash = (hash << 1).wrapping_add(RANDOM[*b as usize]);
        if i >= SMALLEST && hash >> 48 == 0 {
            return i + 1;
        }
    }
    end
}

/// Cut everything that `from` gives into pieces, each passed to `each` with its place.
fn cut(mut from: impl std::io::Read, mut each: impl FnMut(u64, &[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut buffer = vec![0; 4 << 20];
    let (mut begin, mut end, mut place, mut over) = (0, 0, 0, false);
    loop {
        if !over && end - begin < LARGEST {
            buffer.copy_within(begin..end, 0);
            (begin, end) = (0, end - begin);
            while end < buffer.len() {
                match from.read(&mut buffer[end..]).map_err(|e| e.to_string())? {
                    0 => {
                        over = true;
                        break;
                    }
                    n => end += n,
                }
            }
        }
        if begin == end {
            return Ok(());
        }
        let n = first(&buffer[begin..end]);
        each(place, &buffer[begin..begin + n])?;
        begin += n;
        place += n as u64;
    }
}

/// All pieces of a file, with their places and sizes.
pub fn pieces(file: &Path) -> Result<Vec<(Id, u64, u32)>, String> {
    let mut out = vec![];
    let from = std::fs::File::open(file).map_err(|e| tell(file, e))?;
    cut(from, |place, data| {
        out.push((Id::of(data), place, data.len() as u32));
        Ok(())
    })
    .map_err(|e| tell(file, e))?;
    Ok(out)
}

fn tell(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// Every file below a folder with its size, sorted, with `/` between the parts of a name.
pub fn files(dir: &Path) -> Result<Vec<(String, u64)>, String> {
    let (mut out, mut dirs) = (vec![], vec![(dir.to_path_buf(), String::new())]);
    while let Some((d, prefix)) = dirs.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| tell(&d, e))? {
            let e = e.map_err(|e| tell(&d, e))?;
            let name = e.file_name().into_string().map_err(|n| tell(&d, format!("the name {n:?} is not Unicode")))?;
            let meta = std::fs::metadata(e.path()).map_err(|x| tell(&e.path(), x))?;
            if meta.is_dir() {
                dirs.push((e.path(), format!("{prefix}{name}/")));
            } else {
                out.push((format!("{prefix}{name}"), meta.len()));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// How much is left of `data` in a download.
pub fn packed(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::new(7));
    e.write_all(data).and_then(|()| e.finish()).expect("memory can be written")
}

/// `None` when it is damaged or larger than `most`.
fn unpacked(data: &[u8], most: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut out = vec![];
    flate2::read::DeflateDecoder::new(data).take(most + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= most).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn noise(seed: u64, n: usize) -> Vec<u8> {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    fn all(data: &[u8]) -> Vec<Id> {
        let mut out = vec![];
        let mut next = 0;
        cut(data, |place, d| {
            assert_eq!((place, d), (next, &data[place as usize..place as usize + d.len()]));
            assert!(d.len() <= LARGEST);
            next += d.len() as u64;
            out.push(Id::of(d));
            Ok(())
        })
        .unwrap();
        assert_eq!(next, data.len() as u64);
        out
    }

    #[test]
    fn an_insertion_changes_only_the_pieces_around_it() {
        let a = noise(5, 9 << 20);
        let old = all(&a);
        assert!((80..180).contains(&old.len()), "{} pieces of 9 MB", old.len());
        let mut b = a.clone();
        b.splice(4_000_000..4_000_000, *b"some words");
        let new = all(&b);
        let fresh = new.iter().filter(|n| !old.contains(n)).count();
        assert!((1..=3).contains(&fresh), "{fresh} new pieces");
    }

    #[test]
    fn cuts_never_move_between_versions_of_the_engine() {
        // Nothing but the cut decides about these numbers.
        let (d, mut ends) = (noise(1, 700_000), vec![0]);
        while ends[ends.len() - 1] < d.len() {
            ends.push(ends[ends.len() - 1] + first(&d[ends[ends.len() - 1]..]));
        }
        assert_eq!(ends, [0, 75617, 109412, 162924, 217766, 294211, 400111, 488574, 529572, 634755, 695046, 700000]);
        assert!(all(&[]).is_empty());
        assert_eq!(all(&[0; 600_000]).len(), 3);
    }

    #[test]
    fn names_of_pieces() {
        let i = Id::of(b"abc");
        assert_eq!(i.to_string(), "ba7816bf8f01cfea414140de5dae2223");
        assert_eq!(Id::parse(&i.to_string()), Some(i));
        assert_eq!(Id::parse("../../../../../../etc/passwd...."), None);
        assert_eq!(Id::parse("+a7816bf8f01cfea414140de5dae222"), None);
    }
}
