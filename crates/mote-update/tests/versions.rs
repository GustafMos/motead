//! A game goes through several versions, and copies of any age follow.

use mote_update::{files, install, newest, publish, Folder, Progress, Source};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

type Build = BTreeMap<&'static str, Vec<u8>>;

fn put(dir: &Path, build: &Build) {
    let _ = std::fs::remove_dir_all(dir);
    for (n, d) in build {
        std::fs::create_dir_all(dir.join(n).parent().unwrap()).unwrap();
        std::fs::write(dir.join(n), d).unwrap();
    }
}
fn seen(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    files(dir).unwrap().into_iter().map(|(n, _)| (n.clone(), std::fs::read(dir.join(n)).unwrap())).collect()
}
fn is(dir: &Path, build: &Build) {
    assert!(seen(dir).iter().map(|(n, d)| (n.as_str(), d)).eq(build.iter().map(|(n, d)| (*n, d))), "{} is not what was published", dir.display());
}

/// A connection that counts, and breaks off when `left` is used up.
struct Web {
    folder: Folder,
    bytes: AtomicU64,
    left: AtomicUsize,
    /// The next so many files arrive with one wrong byte.
    wrong: AtomicUsize,
}
struct Line<'a>(&'a Web, &'a mut dyn Write, bool);
impl Write for Line<'_> {
    fn write(&mut self, d: &[u8]) -> std::io::Result<usize> {
        if self.0.left.try_update(Relaxed, Relaxed, |l| l.checked_sub(d.len())).is_err() {
            return Err(std::io::Error::other("no connection"));
        }
        self.0.bytes.fetch_add(d.len() as u64, Relaxed);
        let mut d = d.to_vec();
        if self.2 {
            d[0] ^= 1;
        }
        self.1.write_all(&d).map(|()| d.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Source for Web {
    fn get(&self, name: &str, to: &mut dyn Write) -> Result<(), String> {
        let wrong = name.ends_with(".bundle") && self.wrong.try_update(Relaxed, Relaxed, |w| w.checked_sub(1)).is_ok();
        self.folder.get(name, &mut Line(self, to, wrong))
    }
}

struct Place {
    dir: PathBuf,
    web: Web,
}
impl Place {
    fn new(name: &str) -> Place {
        let dir = std::env::temp_dir().join(format!("mote-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let web = Web { folder: Folder(dir.join("web")), bytes: 0.into(), left: usize::MAX.into(), wrong: 0.into() };
        Place { dir, web }
    }
    fn publish(&self, build: &Build, version: &str) -> mote_update::Published {
        put(&self.dir.join("build"), build);
        publish(&self.dir.join("build"), &self.dir.join("web"), version, "").unwrap()
    }
    /// Bytes that were downloaded for it.
    fn update(&self, from: &[&str], to: &str) -> Result<u64, String> {
        self.web.bytes.store(0, Relaxed);
        let have: Vec<PathBuf> = from.iter().map(|f| self.dir.join(f)).collect();
        let have: Vec<&Path> = have.iter().map(|p| p.as_path()).collect();
        install(&self.web, &newest(&self.web)?, &have, &self.dir.join("work"), &self.dir.join(to), &|p| {
            let (Progress::Downloading { done, all } | Progress::Reading { done, all } | Progress::Writing { done, all }) = p;
            assert!(done <= all, "{p:?}");
        })?;
        Ok(self.web.bytes.load(Relaxed))
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn game() -> Build {
    BTreeMap::from([("game.pack", noise(1, 9_000_000)), ("Game.exe", noise(2, 700_000)), ("scripts/Game.dll", noise(3, 100_000)), ("empty", vec![]), ("licenses.txt", b"MIT".to_vec())])
}

#[test]
fn copies_of_any_age_follow_with_little() {
    let p = Place::new("ages");
    let one = game();
    let first = p.publish(&one, "1");
    assert!(first.bytes > 9_000_000 && first.removed.is_empty());
    assert!(p.update(&[], "one").unwrap() > 9_000_000);
    is(&p.dir.join("one"), &one);

    let mut two = one.clone();
    two.get_mut("game.pack").unwrap().splice(5_000_000..5_000_000, *b"a word");
    let second = p.publish(&two, "2");
    assert!(second.bytes < 700_000, "{second:?}");
    assert_eq!(second.added.len(), 3, "contents, recipe, table: {second:?}");
    let small = p.update(&["one"], "two").unwrap();
    assert!(small < 700_000, "{small}");
    is(&p.dir.join("two"), &two);

    // Files go, come, move and change places.
    let mut three = two.clone();
    let dll = three.remove("scripts/Game.dll").unwrap();
    three.insert("lib/Game.dll", dll);
    three.insert("new/file.txt", noise(9, 50_000));
    three.get_mut("game.pack").unwrap()[100] ^= 1;
    three.remove("empty");
    p.publish(&three, "3");
    // Two versions behind.
    let late = p.update(&["one"], "three").unwrap();
    assert!(late < 1_300_000, "{late}");
    is(&p.dir.join("three"), &three);
    is(&p.dir.join("one"), &one);
    assert_eq!(newest(&p.web).unwrap().version, "3");
    assert!(!p.dir.join("work").exists());

    // Published again: nothing to upload.
    let again = p.publish(&three, "3");
    assert!(again.added.is_empty() && again.removed.is_empty(), "{again:?}");
}

#[test]
fn an_interrupted_update_goes_on_where_it_was() {
    let p = Place::new("broken");
    let one = game();
    p.publish(&one, "1");
    p.update(&[], "one").unwrap();
    let mut two = one.clone();
    two.insert("more.bin", noise(20, 40_000_000));
    p.publish(&two, "2");
    // Four downloads at once may be lost, 16 MB.
    p.web.left.store(24_000_000, Relaxed);
    let e = p.update(&["one"], "two").unwrap_err();
    assert!(e.contains("no connection"), "{e}");
    assert!(!p.dir.join("two").exists());
    is(&p.dir.join("one"), &one);
    // Then the power goes too, and damages one that was whole.
    let kept: Vec<PathBuf> = std::fs::read_dir(p.dir.join("work")).unwrap().flatten().map(|e| e.path()).filter(|f| f.metadata().unwrap().len() > 3_000_000 && f.extension().is_some_and(|e| e == "bundle")).collect();
    assert!(kept.len() >= 2, "{kept:?}");
    std::fs::write(&kept[0], [0; 3000]).unwrap();
    p.web.left.store(usize::MAX, Relaxed);
    let rest = p.update(&["one"], "two").unwrap();
    assert!(rest < 37_000_000, "{rest} bytes for the rest");
    is(&p.dir.join("two"), &two);
}

#[test]
fn damage_is_found() {
    let p = Place::new("damage");
    let one = game();
    p.publish(&one, "1");
    p.update(&[], "one").unwrap();
    let mut two = one.clone();
    two.get_mut("game.pack").unwrap()[5_000_000] ^= 1;
    p.publish(&two, "2");
    // The installed copy was changed by somebody, and a download comes wrong twice.
    let mut bad = one.clone();
    bad.get_mut("game.pack").unwrap()[1_000_000] ^= 1;
    bad.get_mut("Game.exe").unwrap().truncate(1000);
    put(&p.dir.join("one"), &bad);
    p.web.wrong.store(2, Relaxed);
    p.update(&["one"], "two").unwrap();
    is(&p.dir.join("two"), &two);
    // It never comes right.
    p.web.wrong.store(1000, Relaxed);
    assert!(p.update(&[], "three").unwrap_err().contains("damaged"));
    assert!(!p.dir.join("three").exists());
    p.web.wrong.store(0, Relaxed);
    // A copy that is lost altogether.
    p.update(&["nowhere"], "three").unwrap();
    is(&p.dir.join("three"), &two);
}

#[test]
fn the_folder_stays_small_and_keeps_the_version_before() {
    let p = Place::new("folder");
    let mut build = game();
    p.publish(&build, "0");
    p.update(&[], "copy0").unwrap();
    let whole: u64 = build.values().map(|d| d.len() as u64).sum();
    let web = p.dir.join("web");
    let mut before = None;
    for v in 1..=12u64 {
        // Another megabyte changes each time, until nothing of the first version is left.
        let pack = build.get_mut("game.pack").unwrap();
        let at = (v as usize - 1) * 750_000;
        pack[at..at + 750_000].copy_from_slice(&noise(100 + v, 750_000));
        let done = p.publish(&build, &v.to_string());
        assert!(done.bytes < 6_000_000, "version {v}: {}", done.bytes);
        let size: u64 = files(&web).unwrap().iter().map(|f| f.1).sum();
        assert!(size < whole * 3, "version {v}: {size}");
        // Somebody who began just before the new version came.
        if let Some(l) = before {
            install(&p.web, &l, &[], &p.dir.join("work"), &p.dir.join("late"), &|_| ()).unwrap();
        }
        before = Some(newest(&p.web).unwrap());
    }
    p.update(&["copy0"], "copy12").unwrap();
    is(&p.dir.join("copy12"), &build);
    p.update(&[], "fresh").unwrap();
    is(&p.dir.join("fresh"), &build);
}

#[test]
fn folders_of_others_are_left_alone() {
    let p = Place::new("others");
    put(&p.dir.join("build"), &game());
    put(&p.dir.join("web"), &BTreeMap::from([("thesis.txt", vec![1])]));
    let e = publish(&p.dir.join("build"), &p.dir.join("web"), "1", "").unwrap_err();
    assert!(e.contains("other files"), "{e}");
    std::fs::remove_file(p.dir.join("web/thesis.txt")).unwrap();
    p.publish(&game(), "1");
    // Something is lost: better a clear word than a version nobody can fetch.
    let lost = files(&p.dir.join("web")).unwrap().into_iter().find(|f| f.0.ends_with(".bundle")).unwrap();
    std::fs::remove_file(p.dir.join("web").join(lost.0)).unwrap();
    let e = publish(&p.dir.join("build"), &p.dir.join("web"), "2", "").unwrap_err();
    assert!(e.contains("missing"), "{e}");
}

#[cfg(unix)]
#[test]
fn programs_stay_programs() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("runs");
    put(&p.dir.join("build"), &game());
    std::fs::set_permissions(p.dir.join("build/Game.exe"), std::fs::Permissions::from_mode(0o755)).unwrap();
    publish(&p.dir.join("build"), &p.dir.join("web"), "1", "").unwrap();
    p.update(&[], "one").unwrap();
    let mode = |f: &str| p.dir.join("one").join(f).metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!((mode("Game.exe"), mode("licenses.txt") & 0o100), (0o755, 0));
}
