//! Whether two builds of a game can play together, and which files stand in the way:
//! `cargo run -p mote-runtime --example same_game -- <game.pack or project folder> <the other>`

use mote_core::AssetSource;
use mote_runtime::net::{deciding_files, version_of};
use mote_runtime::assets::{DirAssets, PackAssets};

fn open(path: &str) -> Box<dyn AssetSource> {
    if std::path::Path::new(path).is_dir() {
        Box::new(DirAssets(path.into()))
    } else {
        Box::new(PackAssets::open(std::fs::read(path).expect(path).into()).expect(path))
    }
}

fn main() {
    let both: Vec<String> = std::env::args().skip(1).collect();
    let [a, b] = &both[..] else { panic!("two builds, please") };
    let (one, two) = (open(a), open(b));
    println!("{}  {a}\n{}  {b}", version_of(&*one), version_of(&*two));
    let (l, r) = (deciding_files(&*one), deciding_files(&*two));
    for f in l.keys().chain(r.keys().filter(|f| !l.contains_key(*f))) {
        match (l.get(f), r.get(f)) {
            (Some(x), Some(y)) if x == y => {}
            (Some(_), Some(_)) => println!("differs: {f}"),
            (Some(_), None) => println!("only in the first: {f}"),
            _ => println!("only in the second: {f}"),
        }
    }
}
