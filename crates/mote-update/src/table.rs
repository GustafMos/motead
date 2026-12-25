//! What lies in the folder of updates.
//!
//! ```text
//! latest.json      version, news, and the name of its table
//! <id>.table       every file of that version: name, size, id, and where to find it
//! <id>.bundle      pieces of files, up to 4 MB before compression
//! ```
//!
//! A file with one piece is found directly. Others have a recipe, the list of their pieces, which lies in a bundle too.
//! So the table stays small, and only recipes of changed files are fetched. Everything except latest.json is named by
//! its content and never changes.

use crate::{packed, unpacked, Id};
use serde_json::{json, Value};

/// The newest version that a folder of updates offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Latest {
    pub version: String,
    pub news: String,
    /// Bytes of the installed release.
    pub size: u64,
    pub table: Id,
    /// The version before stays in the folder, for those who are fetching it.
    pub(crate) before: Option<Id>,
}

pub const LATEST: &str = "latest.json";
/// Of this format; a newer one gets another number.
const FORMAT: u64 = 1;
/// More than one file of the folder can unpack to.
pub const MOST: u64 = 1 << 30;

impl Latest {
    pub fn read(text: &[u8]) -> Result<Latest, String> {
        let v: Value = serde_json::from_slice(text).map_err(|e| format!("{LATEST}: {e}"))?;
        if v["format"].as_u64().is_some_and(|f| f != FORMAT) {
            return Err(format!("{LATEST}: made for a newer program that updates"));
        }
        let id = |v: &Value| Id::parse(v.as_str()?);
        let read = || Some(Latest { version: v["version"].as_str()?.into(), news: v["news"].as_str()?.into(), size: v["size"].as_u64()?, table: id(&v["table"])?, before: id(&v["before"]) });
        read().ok_or_else(|| format!("{LATEST}: not a list of updates"))
    }
    pub fn write(&self) -> String {
        let v = json!({"format": FORMAT, "version": self.version, "news": self.news, "size": self.size, "table": self.table.to_string(), "before": self.before.map(|b| b.to_string())});
        serde_json::to_string_pretty(&v).expect("a small object") + "\n"
    }
}

/// A piece of data in a bundle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub bundle: Id,
    pub at: u32,
    pub len: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub size: u64,
    pub id: Id,
    /// A program, on systems where files say so.
    pub runs: bool,
    /// The file itself, or its recipe. Empty files have none.
    pub place: Option<Place>,
    pub recipe: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bundle {
    pub id: Id,
    /// Bytes before compression.
    pub raw: u32,
    /// Bytes to download.
    pub size: u32,
}

#[derive(Debug, Default, PartialEq)]
pub struct Table {
    pub files: Vec<File>,
    pub bundles: Vec<Bundle>,
}

impl Table {
    pub fn write(&self) -> Vec<u8> {
        let at = |p: &Option<Place>| match p {
            Some(p) => (self.bundles.iter().position(|b| b.id == p.bundle).expect("listed") as i64, p.at, p.len),
            None => (-1, 0, 0),
        };
        let files: Vec<Value> = self.files.iter().map(|f| { let (b, a, l) = at(&f.place); json!([f.name, f.size, f.id.to_string(), f.runs as u8, f.recipe as u8, b, a, l]) }).collect();
        let bundles: Vec<Value> = self.bundles.iter().map(|b| json!([b.id.to_string(), b.raw, b.size])).collect();
        packed(json!({"files": files, "bundles": bundles}).to_string().as_bytes())
    }

    pub fn read(data: &[u8]) -> Result<Table, String> {
        let read = || -> Option<Table> {
            let v: Value = serde_json::from_slice(&unpacked(data, MOST)?).ok()?;
            let small = |v: &Value| u32::try_from(v.as_u64()?).ok();
            let bundles = v["bundles"].as_array()?.iter().map(|b| Some(Bundle { id: Id::parse(b[0].as_str()?)?, raw: small(&b[1])?, size: small(&b[2])? })).collect::<Option<Vec<_>>>()?;
            let file = |f: &Value| {
                let place = match f[5].as_i64()? {
                    -1 => None,
                    b => Some(Place { bundle: bundles.get(usize::try_from(b).ok()?)?.id, at: small(&f[6])?, len: small(&f[7])? }),
                };
                Some(File { name: f[0].as_str()?.into(), size: f[1].as_u64()?, id: Id::parse(f[2].as_str()?)?, runs: f[3] == 1, recipe: f[4] == 1, place })
            };
            let files = v["files"].as_array()?.iter().map(file).collect::<Option<Vec<_>>>()?;
            Some(Table { files, bundles })
        };
        let table = read().ok_or("the list of files is damaged")?;
        // It comes from the internet and must not write anywhere else.
        match table.files.iter().find(|f| !inside(&f.name)) {
            Some(f) => Err(format!("the list of files names `{}`, which is outside of the game", f.name)),
            None => Ok(table),
        }
    }
}

fn inside(name: &str) -> bool {
    !name.contains(['\\', ':', '\0']) && name.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}

/// The pieces of one file in their order. Bundles stand in front, because many pieces share one.
pub fn write_recipe(pieces: &[(Id, Place)]) -> Vec<u8> {
    let mut bundles: Vec<Id> = vec![];
    let mut list = vec![];
    for (id, p) in pieces {
        let b = bundles.iter().rposition(|b| *b == p.bundle).unwrap_or_else(|| {
            bundles.push(p.bundle);
            bundles.len() - 1
        });
        list.extend(id.0);
        [b as u32, p.at, p.len].iter().for_each(|n| list.extend(n.to_le_bytes()));
    }
    let mut out = (bundles.len() as u32).to_le_bytes().to_vec();
    bundles.iter().for_each(|b| out.extend(b.0));
    out.extend(list);
    out
}

pub fn read_recipe(data: &[u8]) -> Option<Vec<(Id, Place)>> {
    let id = |d: &[u8]| Some(Id(d.get(..16)?.try_into().ok()?));
    let number = |d: &[u8], i: usize| Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?));
    let count = number(data, 0)? as usize;
    let list = data.get(count.checked_mul(16)?.checked_add(4)?..)?;
    let bundle = |i: u32| (i as usize) < count;
    if list.len() % 28 != 0 {
        return None;
    }
    list.chunks(28)
        .map(|p| {
            let b = number(p, 16).filter(|b| bundle(*b))? as usize;
            Some((id(p)?, Place { bundle: id(&data[4 + b * 16..])?, at: number(p, 20)?, len: number(p, 24)? }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_comes_back_and_stays_inside() {
        let b = Id::of(b"b");
        let place = Place { bundle: b, at: 7, len: 9 };
        let file = |name: &str| File { name: name.into(), size: 9, id: Id::of(b"x"), runs: true, place: Some(place), recipe: false };
        let empty = File { place: None, size: 0, runs: false, ..file("empty") };
        let t = Table { files: vec![file("a/b.txt"), empty], bundles: vec![Bundle { id: b, raw: 20, size: 10 }] };
        assert_eq!(Table::read(&t.write()).unwrap(), t);
        for bad in ["../a", "/etc/x", "a//b", "c:\\x", "a/./b", "", "a\\b"] {
            let t = Table { files: vec![file(bad)], bundles: t.bundles.clone() };
            assert!(Table::read(&t.write()).unwrap_err().contains("outside"), "{bad}");
        }
        assert!(Table::read(&t.write()[..20]).is_err());
        let r = write_recipe(&[(Id::of(b"1"), place), (Id::of(b"2"), Place { at: 1, ..place })]);
        assert_eq!(read_recipe(&r).unwrap()[1], (Id::of(b"2"), Place { at: 1, ..place }));
        assert_eq!(read_recipe(&r[..r.len() - 1]), None);
        assert_eq!(read_recipe(&u32::MAX.to_le_bytes()), None);
    }

    #[test]
    fn latest_comes_back() {
        let l = Latest { version: "1.2".into(), news: "\"new\"".into(), size: 5, table: Id::of(b"t"), before: None };
        assert_eq!(Latest::read(l.write().as_bytes()).unwrap(), l);
        assert!(Latest::read(b"{\"format\": 2}").unwrap_err().contains("newer"));
        assert!(Latest::read(b"<html>").is_err());
    }
}
