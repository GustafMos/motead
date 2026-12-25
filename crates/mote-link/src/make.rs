//! Files of other programs become files of the game, next to them: `art/fire.rsmps.json` makes
//! `art/fire.png` and `art/fire.frames`. They are ordinary files, so a project also works where the
//! program is missing. `made.json` remembers which were made from what.

use crate::{command, output, rsmps, sheet, tools, Tool};
use mote_core::{AssetSource, Settings};
use mote_runtime::assets::DirAssets;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const RECORD: &str = "made.json";

/// One file of another program, and what the project wants from it.
pub struct Job {
    /// In the project, with `/`.
    pub source: String,
    pub path: PathBuf,
    /// Files by node name.
    pub inputs: Vec<(String, Vec<PathBuf>)>,
    pub args: Vec<String>,
    /// Parts to take as 3D instead of pictures; an empty name is everything.
    pub solids: Vec<String>,
}

/// What happened to a source file.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub source: String,
    pub tool: String,
    /// Files that were written.
    pub files: Vec<String>,
    pub notes: Vec<String>,
    pub error: Option<String>,
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.error {
            Some(e) => write!(f, "{}: not made: {e}", self.source)?,
            None => write!(f, "{}: {} made {}", self.source, self.tool, self.files.join(", "))?,
        }
        self.notes.iter().try_for_each(|n| write!(f, "; {n}"))
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Made {
    tool: String,
    /// Mark of the source, its inputs and settings.
    from: String,
    /// Made files with their marks.
    files: BTreeMap<String, String>,
}
type Record = BTreeMap<String, Made>;

/// FNV-1a, twice. Finds changes; nothing depends on it being hard to forge.
struct Mark(u64, u64);
impl Mark {
    fn new() -> Mark {
        Mark(0xcbf2_9ce4_8422_2325, 0x6c62_272e_07bb_0142)
    }
    fn add(&mut self, data: &[u8]) {
        for b in data.iter().chain(&(data.len() as u64).to_le_bytes()) {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(0x100_0000_01b3);
            self.1 = (self.1 ^ (*b as u64).rotate_left(17)).wrapping_mul(0x100_0000_01b3).rotate_left(5);
        }
    }
    fn text(&self) -> String {
        format!("{:016x}{:016x}", self.0, self.1)
    }
}
/// The mark of a file. Text counts the same with either line ending, because git may change them.
fn mark(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    let mut m = Mark::new();
    if data.contains(&0) { m.add(&data) } else { m.add(&data.iter().copied().filter(|b| *b != b'\r').collect::<Vec<_>>()) }
    Some(m.text())
}

/// The tool whose project file this is.
pub fn tool_of<'a>(tools: &'a [Tool], file: &str) -> Option<&'a Tool> {
    let f = file.to_lowercase();
    tools.iter().flat_map(|t| t.files.iter().filter(|e| f.ends_with(*e)).map(move |e| (e.len(), t))).max_by_key(|x| x.0).map(|x| x.1)
}

/// A file that other programs read and the game does not.
pub fn is_source(tools: &[Tool], file: &str) -> bool {
    file == RECORD || tool_of(tools, file).is_some()
}

fn settings(root: &Path) -> Settings {
    // Mistakes in it are told when the game opens.
    std::fs::read_to_string(root.join("mote.toml")).ok().and_then(|t| Settings::parse(&t).ok()).unwrap_or_default()
}

/// Make everything that is missing or older than its source. Tells only of what was done or went wrong.
pub fn sync(root: &Path) -> Vec<Outcome> {
    tools().and_then(|t| sync_with(root, &t)).unwrap_or_else(failed)
}

fn failed(e: String) -> Vec<Outcome> {
    vec![Outcome { source: "other programs".into(), error: Some(e), ..Default::default() }]
}

pub fn sync_with(root: &Path, tools: &[Tool]) -> Result<Vec<Outcome>, String> {
    let s = settings(root);
    let files = DirAssets(root.into()).list();
    let sources: Vec<(&String, &Tool)> = files.iter().filter(|f| !s.make.get(*f).is_some_and(|m| m.off)).filter_map(|f| Some((f, tool_of(tools, f)?))).collect();
    let record_file = root.join(RECORD);
    if sources.is_empty() && !record_file.exists() {
        return Ok(vec![]);
    }
    let read = || -> Result<Record, String> {
        match std::fs::read_to_string(&record_file) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{RECORD}: {e}. Restore it, or delete it together with the files it names")),
            Err(_) => Ok(Record::new()),
        }
    };
    let mut record = read()?;
    let before = record.clone();
    // What was made from a file that is gone stays, but is an ordinary file from now on.
    record.retain(|f, _| files.contains(f));
    let mut out = vec![];
    for (source, tool) in sources {
        let want = s.make.get(source).cloned().unwrap_or_default();
        let mut inputs: Vec<(String, Vec<PathBuf>)> = want.input.iter().map(|(n, f)| (n.clone(), f.iter().map(|f| root.join(f)).collect())).collect();
        if tool.name == "rsmps" {
            inputs.extend(rsmps::named_inputs(root, source, &inputs));
        }
        let job = Job { source: source.clone(), path: root.join(source), inputs, args: want.args.clone(), solids: want.solids() };
        let mut m = Mark::new();
        m.add(mark(&job.path).unwrap_or_default().as_bytes());
        // As older versions wrote it, so that a new one does not make everything again.
        m.add(format!("{:?} {:?} Make {{ input: {:?}, args: {:?}, off: {:?} }}", tool.name, tool.make, want.input, want.args, want.off).as_bytes());
        job.solids.iter().for_each(|p| m.add(p.as_bytes()));
        job.inputs.iter().flat_map(|(_, f)| f).for_each(|f| m.add(mark(f).unwrap_or_default().as_bytes()));
        let from = m.text();
        let old = record.get(source).cloned().unwrap_or_default();
        if old.from == from && old.files.keys().all(|f| root.join(f).exists()) {
            continue;
        }
        let mut o = Outcome { source: source.clone(), tool: tool.name.clone(), ..Default::default() };
        match one(root, tool, &job, &old, &mut o) {
            Ok(files) => {
                record.insert(source.clone(), Made { tool: tool.name.clone(), from, files });
            }
            Err(e) => o.error = Some(e),
        }
        out.push(o);
    }
    if record != before {
        let text = serde_json::to_string_pretty(&record).expect("strings") + "\n";
        write(&record_file, text.as_bytes())?;
    }
    Ok(out)
}

/// Readers never see half a file.
fn write(to: &Path, data: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", to.display());
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(fail)?;
    }
    let part = to.with_file_name(format!(".{}.{}.part", to.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    std::fs::write(&part, data).and_then(|_| std::fs::rename(&part, to)).map_err(fail)
}

fn one(root: &Path, tool: &Tool, job: &Job, old: &Made, o: &mut Outcome) -> Result<BTreeMap<String, String>, String> {
    if let Some(f) = job.inputs.iter().flat_map(|(_, f)| f).find(|f| !f.exists()) {
        return Err(format!("mote.toml: [make.\"{}\"] input {} does not exist", job.source, f.display()));
    }
    if tool.run.is_empty() {
        return Err(format!("{} was not found; {}", tool.name, if tool.hint.is_empty() { "tools.toml has no `run` for it" } else { &tool.hint }));
    }
    let end = tool.files.iter().filter(|e| job.source.to_lowercase().ends_with(*e)).map(|e| e.len()).max().unwrap_or(0);
    let stem = &job.source[..job.source.len() - end];
    let name = stem.rsplit('/').next().unwrap_or(stem);
    let work = Temp::new(root)?;
    if tool.name == "rsmps" && tool.make.is_empty() {
        o.notes = rsmps::make(&tool.run, job, &work.0)?;
    } else {
        let mut c = command(&tool.run);
        for a in &tool.make {
            c.arg(a.replace("{in}", &job.path.to_string_lossy()).replace("{out}", &work.0.to_string_lossy()).replace("{name}", name));
        }
        c.args(&job.args);
        output(c, &work.0, 600)?;
    }
    let mut made: Vec<(String, PathBuf)> = vec![];
    list(&work.0, "", &mut made);
    made.sort();
    if made.is_empty() {
        return Err(format!("{} finished without making a file", tool.name));
    }
    let ext = |f: &str| f.rsplit_once('.').map_or("", |x| x.1).to_lowercase();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    made.iter().for_each(|(f, _)| *kinds.entry(ext(f)).or_default() += 1);
    let place = |f: &str| if kinds[&ext(f)] == 1 { format!("{stem}.{}", ext(f)) } else { format!("{stem}/{f}") };
    let mut ready: Vec<(String, Vec<u8>)> = vec![];
    for (f, path) in &made {
        let data = std::fs::read(path).map_err(|e| format!("{f}: {e}"))?;
        let j = (ext(f) == "json").then(|| serde_json::from_slice::<Json>(&data).ok()).flatten();
        let image = |j: &Json| {
            let named = j["image"].as_str().or(j["meta"]["image"].as_str()).unwrap_or("").replace('\\', "/");
            made.iter().find(|(m, _)| *m == named || m.rsplit('/').next() == named.rsplit('/').next()).map(|(m, _)| place(m)).unwrap_or_default()
        };
        match j.as_ref().and_then(|j| sheet::frames(j, &image(j))) {
            Some(r) => {
                let r = r.map_err(|e| format!("{f}: {e}"))?;
                let to = place(f);
                ready.push((format!("{}.frames", to.trim_end_matches(".json")), (serde_json::to_string_pretty(&r).expect("numbers") + "\n").into_bytes()));
            }
            None => ready.push((place(f), data)),
        }
    }
    // What somebody else made or changed is not ours to replace.
    for (f, _) in &ready {
        let there = root.join(f);
        match old.files.get(f) {
            _ if !there.exists() => {}
            None if ready.iter().any(|(r, d)| r == f && std::fs::read(&there).is_ok_and(|t| t == *d)) => {}
            None => return Err(format!("{f} is already there and was not made from it. Delete or rename one of them, or write `off = true` under [make.\"{}\"] in mote.toml", job.source)),
            Some(m) if mark(&there).as_ref() != Some(m) => return Err(format!("{f} was changed by hand since it was made. Delete it to have it made again, or write `off = true` under [make.\"{}\"] in mote.toml", job.source)),
            _ => {}
        }
    }
    let mut files = BTreeMap::new();
    // Pictures first, so that a description never names one that is missing.
    ready.sort_by_key(|(f, _)| ext(f) == "frames");
    for (f, data) in ready {
        let to = root.join(&f);
        if !std::fs::read(&to).is_ok_and(|t| t == data) {
            write(&to, &data)?;
        }
        files.insert(f.clone(), mark(&to).unwrap_or_default());
        o.files.push(f);
    }
    for (f, m) in &old.files {
        let gone = root.join(f);
        if !files.contains_key(f) && mark(&gone).as_ref() == Some(m) {
            let _ = std::fs::remove_file(gone);
        }
    }
    Ok(files)
}

pub(crate) fn list(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        match e.file_type() {
            Ok(t) if t.is_dir() => list(&e.path(), &format!("{name}/"), out),
            Ok(t) if t.is_file() => out.push((name, e.path())),
            _ => {}
        }
    }
}

/// An empty folder that goes away again.
struct Temp(PathBuf);
impl Temp {
    fn new(root: &Path) -> Result<Temp, String> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let d = root.join(".mote/make").join(format!("{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        Ok(Temp(d))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        crate::remove(&self.0);
    }
}

type Stamp = BTreeMap<String, (u64, SystemTime)>;

/// Makes files again while a game runs, in the background.
#[derive(Default)]
pub struct Maker {
    tools: Vec<Tool>,
    seen: Stamp,
    busy: Option<std::thread::JoinHandle<Vec<Outcome>>>,
    told: BTreeSet<String>,
}

impl Maker {
    /// Everything is up to date now; only later changes count.
    pub fn new(root: &Path) -> Maker {
        Maker::with(tools().unwrap_or_default(), root)
    }
    pub fn with(tools: Vec<Tool>, root: &Path) -> Maker {
        let mut m = Maker { tools, ..Default::default() };
        m.seen = m.stamp(root);
        m
    }
    fn stamp(&self, root: &Path) -> Stamp {
        let s = settings(root);
        let inputs: BTreeSet<&String> = s.make.values().flat_map(|m| m.input.values().flatten()).collect();
        let files = DirAssets(root.into()).scan();
        let named: BTreeSet<PathBuf> = files.keys().filter(|f| tool_of(&self.tools, f).is_some_and(|t| t.name == "rsmps")).flat_map(|f| rsmps::named_inputs(root, f, &[])).flat_map(|(_, f)| f).collect();
        files.into_iter().filter(|(f, _)| f == "mote.toml" || inputs.contains(f) || tool_of(&self.tools, f).is_some() || named.contains(&root.join(f))).collect()
    }
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }
    /// Files are being made.
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }
    /// Call this some times per second. What was made is in the project when it is told here.
    pub fn poll(&mut self, root: &Path) -> Vec<Outcome> {
        let mut out = vec![];
        if self.busy.as_ref().is_some_and(|b| b.is_finished()) {
            out = self.busy.take().and_then(|b| b.join().ok()).unwrap_or_default();
            // The same complaint is told once.
            let told = std::mem::take(&mut self.told);
            self.told = out.iter().filter(|o| o.error.is_some()).map(ToString::to_string).collect();
            out.retain(|o| o.error.is_none() || !told.contains(&o.to_string()));
        }
        if self.busy.is_none() {
            let now = self.stamp(root);
            if now != self.seen {
                self.seen = now;
                let (root, tools) = (root.to_path_buf(), self.tools.clone());
                self.busy = Some(std::thread::spawn(move || sync_with(&root, &tools).unwrap_or_else(failed)));
            }
        }
        out
    }
}
