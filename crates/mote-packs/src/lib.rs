#![forbid(unsafe_code)]
//! Animation packs from asset stores. A pack is a zip, a folder or a single glTF or FBX file in one of
//! the [`folders`]. [`sync`] turns each into `<name>.moves` once and puts them into `.mote/packs`
//! of the project, where the game finds them as `packs/<name>.moves`.

use mote_core::AssetSource;
use mote_model::human::Human;
use mote_model::moves::{self, Move};
use mote_model::{ModelNode, Pose, Trs};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Raise when packs must be read again because more is taken from them.
const VERSION: u32 = 2;
/// Larger files are no animations.
const LIMIT: u64 = 1 << 30;

const README: &str = "\
Animation packs for the Mote engine.

Put a pack here as you downloaded it: the .zip, or a folder with .glb, .gltf or .fbx files.
Every human character in your games can then use its moves. `mote packs` lists them.
";

pub struct Pack {
    pub name: String,
    /// The zip, folder or file.
    pub source: PathBuf,
    pub moves: Vec<Arc<Move>>,
    /// First lines of the licence file in the pack.
    pub license: String,
    pub notes: Vec<String>,
}

/// Where packs are looked for, with the most special first: in the project, in the engine's
/// folder of this user, and next to the program.
pub fn folders(root: Option<&Path>) -> Vec<PathBuf> {
    let own = root.map(|r| r.join("packs"));
    let user = user_folder();
    let program = std::env::current_exe().ok().and_then(|e| Some(e.canonicalize().ok()?.parent()?.join("packs")));
    own.into_iter().chain(user).chain(program.filter(|p| p.is_dir())).collect()
}

/// `~/.mote/packs`, or what `MOTE_PACKS` names.
pub fn user_folder() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MOTE_PACKS").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(|h| PathBuf::from(h).join(".mote/packs"))
}

/// Make the user's folder, with a note on what belongs there.
pub fn make_user_folder() -> Result<PathBuf, String> {
    let dir = user_folder().ok_or("no home folder; set MOTE_PACKS to a folder for packs")?;
    let fail = |e: std::io::Error| format!("{}: {e}", dir.display());
    std::fs::create_dir_all(&dir).map_err(fail)?;
    if !dir.join("README.txt").exists() {
        std::fs::write(dir.join("README.txt"), README).map_err(fail)?;
    }
    Ok(dir)
}

fn ext(p: &Path) -> String {
    p.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}
fn is_animation(name: &str) -> bool {
    matches!(ext(Path::new(name)).as_str(), "glb" | "gltf" | "fbx")
}

/// `Universal Animation Library[Standard].zip` → `universal-animation-library-standard`.
pub fn slug(file: &str) -> String {
    // Google Drive adds the time of the download, as in `Zombie-20261223T105104Z-1-001`.
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let drive = file.rfind("Z-").and_then(|z| {
        let (day, time) = file[..z].rsplit_once('-')?.1.split_once('T')?;
        (day.len() == 8 && digits(day) && time.len() == 6 && digits(time) && file[z + 2..].split('-').all(digits)).then_some(z - 16)
    });
    let file = &file[..drive.unwrap_or(file.len())];
    let words: Vec<String> = file.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    words.join("-")
}

/// Bring `.mote/packs` of a project up to date. `only` limits it to these packs. Packs that cannot
/// be read come back with a note and without moves.
pub fn sync(root: &Path, only: &[String]) -> Vec<Pack> {
    let to = root.join(".mote/packs");
    let mut packs = scan(Some(root));
    packs.retain(|p| only.is_empty() || only.contains(&p.0.name));
    once(&mut packs);
    let mut keep = vec![];
    let mut out = vec![];
    for (mut p, file) in packs {
        if let (Some(file), false) = (file, p.moves.is_empty()) {
            let target = to.join(format!("{}.moves", p.name));
            let same = std::fs::read(&target).ok() == std::fs::read(&file).ok();
            if !same {
                if let Err(e) = std::fs::create_dir_all(&to).and_then(|_| std::fs::copy(&file, &target)) {
                    p.notes.push(format!("{}: {e}", target.display()));
                }
            }
            keep.push(target);
        }
        out.push(p);
    }
    for e in std::fs::read_dir(&to).into_iter().flatten().flatten() {
        if e.path().is_file() && !keep.contains(&e.path()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    out
}

/// Packs that every project sees.
pub fn installed() -> Vec<Pack> {
    let mut packs = scan(None);
    once(&mut packs);
    packs.into_iter().map(|p| p.0).collect()
}

/// Editions of one library hold the same moves; the first is enough.
fn once(packs: &mut [(Pack, Option<PathBuf>)]) {
    for i in 1..packs.len() {
        let (before, rest) = packs.split_at_mut(i);
        let (p, file) = &mut rest[0];
        if let Some((o, _)) = before.iter().find(|(o, _)| !p.moves.is_empty() && p.moves.iter().all(|m| o.moves.contains(m))) {
            p.notes.push(format!("all of its {} moves are also in {}, so it is not used", p.moves.len(), o.name));
            (p.moves, *file) = (vec![], None);
        }
    }
}

/// All packs with the file of their moves.
fn scan(root: Option<&Path>) -> Vec<(Pack, Option<PathBuf>)> {
    let mut out: Vec<(Pack, Option<PathBuf>)> = vec![];
    for dir in folders(root) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for source in entries {
            let name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let stem = if source.is_dir() { name.clone() } else { source.file_stem().unwrap_or_default().to_string_lossy().into_owned() };
            let name = if name.starts_with('.') || !(source.is_dir() || ext(&source) == "zip" || is_animation(&name)) { continue } else { slug(&stem) };
            if out.iter().any(|(p, _)| p.name == name) {
                continue;
            }
            // Made files stay out of a project that may be shared.
            let made = match root {
                Some(r) if dir == r.join("packs") => r.join(".mote/packs/made"),
                _ => dir.join(".made"),
            };
            let mut p = Pack { name, source, moves: vec![], license: String::new(), notes: vec![] };
            let file = refresh(&mut p, &made).map_err(|e| p.notes.push(e)).ok();
            out.push((p, file));
        }
    }
    out
}

/// Read the moves that were made from this pack before, or make them.
fn refresh(p: &mut Pack, made: &Path) -> Result<PathBuf, String> {
    let print = fingerprint(&p.source);
    let to = made.join(format!("{}.moves", p.name));
    // Beside the moves and not in them, because it knows when the pack was put on this computer. The moves
    // are part of a game, and two computers that made them from the same pack have to have the same ones.
    let mark = made.join(format!("{}.print", p.name));
    let old = std::fs::read_to_string(&mark).ok().filter(|m| *m == print).and_then(|_| moves::read(&std::fs::read(&to).ok()?).ok());
    let (list, about) = match old {
        Some(o) => o,
        None => {
            let (list, about) = import(&p.source)?;
            let about = json!({"license": about.0, "notes": about.1, "source": p.source.file_name().unwrap_or_default().to_string_lossy()});
            let fail = |e: std::io::Error| format!("{}: {e}", to.display());
            std::fs::create_dir_all(made).map_err(fail)?;
            // Another process may be reading.
            let part = made.join(format!("{}.{}.part", p.name, std::process::id()));
            std::fs::write(&part, moves::write(&list, about.clone())).and_then(|_| std::fs::rename(&part, &to)).and_then(|_| std::fs::write(&mark, &print)).map_err(fail)?;
            (list, about)
        }
    };
    p.moves = list.into_iter().map(Arc::new).collect();
    p.license = about["license"].as_str().unwrap_or("").into();
    p.notes = about["notes"].as_array().into_iter().flatten().filter_map(Json::as_str).map(Into::into).collect();
    Ok(to)
}

/// Every file below, with `/` between folders.
fn walk(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = vec![];
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = stack.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let name = format!("{prefix}{}", e.file_name().to_string_lossy());
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // Links could lead around in circles.
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push((e.path(), format!("{name}/"))),
                Ok(t) if t.is_file() => out.push((name, e.path())),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// Changes when the pack does.
fn fingerprint(source: &Path) -> String {
    let files = if source.is_dir() { walk(source) } else { vec![(String::new(), source.to_path_buf())] };
    let mut text = format!("{VERSION}");
    for (n, p) in files {
        let m = std::fs::metadata(&p).ok();
        let time = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |t| t.as_millis());
        text += &format!("|{n}:{}:{time}", m.map_or(0, |m| m.len()));
    }
    // FNV-1a
    format!("{:016x}", text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)))
}

/// Files of a pack in memory, for models that name others.
struct Files(BTreeMap<String, Arc<[u8]>>);

impl AssetSource for Files {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        self.0.get(path).cloned()
    }
    fn list(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
}

fn wanted(name: &str) -> bool {
    let n = name.to_lowercase();
    is_animation(&n) || n.ends_with(".bin") || is_license(&n)
}
fn is_license(name: &str) -> bool {
    let n = name.rsplit('/').next().unwrap_or(name).to_lowercase();
    n.contains("licen") && matches!(ext(Path::new(&n)).as_str(), "txt" | "md" | "")
}

fn files(source: &Path) -> Result<Files, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", source.display());
    let mut out = BTreeMap::new();
    let read = |p: &Path| -> Result<Arc<[u8]>, String> { std::fs::read(p).map(Into::into).map_err(|e| format!("{}: {e}", p.display())) };
    if source.is_dir() {
        for (n, p) in walk(source).into_iter().filter(|(n, _)| wanted(n)) {
            out.insert(n, read(&p)?);
        }
    } else if ext(source) == "zip" {
        let mut z = zip::ZipArchive::new(std::fs::File::open(source).map_err(|e| fail(&e))?).map_err(|e| fail(&e))?;
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|e| fail(&e))?;
            let name = f.name().map_err(|e| fail(&e))?.replace('\\', "/");
            // Apple's zips hold a shadow of every file.
            if !f.is_file() || !wanted(&name) || name.starts_with("__MACOSX/") || f.size() > LIMIT {
                continue;
            }
            let mut data = vec![];
            f.by_ref().take(LIMIT).read_to_end(&mut data).map_err(|e| fail(&e))?;
            out.insert(name, data.into());
        }
    } else {
        out.insert(source.file_name().unwrap_or_default().to_string_lossy().into_owned(), read(source)?);
    }
    Ok(Files(out))
}

/// One clip out of a file.
struct Clip {
    file: String,
    /// The only one in its file.
    single: bool,
    m: Move,
}

/// The moves of a pack; text of its licence; notes.
pub fn import(source: &Path) -> Result<(Vec<Move>, (String, Vec<String>)), String> {
    let files = files(source)?;
    let mut names: Vec<&String> = files.0.keys().filter(|f| is_animation(f)).collect();
    if names.is_empty() {
        return Err("no .glb, .gltf or .fbx file in it".into());
    }
    // Packs hold the same moves for several engines, and once more with the whole body walking away.
    // The first is kept, so the best comes first.
    let away = |f: &str| {
        let l = f.to_lowercase().replace([' ', '-', '_'], "");
        l.contains("rootmotion") && !l.contains("norootmotion") || l.contains("withroot") || stem(f).to_lowercase().ends_with("_rm")
    };
    names.sort_by_key(|f| (away(f), ["glb", "gltf", "fbx"].iter().position(|e| *e == ext(Path::new(f))), f.len(), f.to_string()));
    let (mut out, mut notes, mut without): (Vec<Clip>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    for f in names {
        let clips = if ext(Path::new(f)) == "fbx" { fbx(f, &files.0[f]) } else { gltf(f, &files) };
        match clips {
            Ok(c) => c.into_iter().for_each(|c| add(&mut out, c)),
            Err(e) => without.push(format!("{f}: {e}")),
        }
    }
    if !without.is_empty() {
        notes.push(format!("{} files without moves of a person, such as {}", without.len(), without[0]));
    }
    if out.is_empty() {
        return Err(notes.pop().unwrap_or_else(|| "no animation in it".into()));
    }
    out.sort_by(|a, b| a.m.name.cmp(&b.m.name));
    // Where the names tell which moves go round, they know better than the poses: a bite ends as it begins too.
    let round = |c: &Clip| c.m.name.to_lowercase().split(['_', ' ', '-']).any(|w| w == "loop");
    if out.iter().filter(|c| round(c)).count() * 5 > out.len() {
        out.iter_mut().for_each(|c| c.m.loops = round(c));
    }
    let license = files.0.iter().find(|(n, _)| is_license(n)).map(|(_, d)| String::from_utf8_lossy(d).trim().chars().take(4000).collect()).unwrap_or_default();
    Ok((out.into_iter().map(|c| c.m).collect(), (license, notes)))
}

fn stem(file: &str) -> String {
    Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn add(all: &mut Vec<Clip>, mut c: Clip) {
    if let Some(old) = all.iter_mut().find(|o| o.m.name == c.m.name) {
        let other_format = ext(Path::new(&old.file)) != ext(Path::new(&c.file));
        if c.single && !other_format && stem(&c.file) != c.m.name && stem(&c.file) != stem(&old.file) {
            // One file for each move, and the clips inside all have the same name.
            c.m.name = stem(&c.file);
            if !all.iter().any(|o| o.m.name == c.m.name) {
                all.push(c);
            }
        } else if old.m.travel.length() < 0.1 && c.m.travel.length() > 0.1 && (old.m.seconds - c.m.seconds).abs() < 0.1 {
            // The same move, and this one knows how far it goes.
            (old.m.travel, old.m.pace) = (c.m.travel, c.m.pace);
        }
        return;
    }
    all.push(c);
}

/// A clip's name without the skeleton in front, or the file's when it says nothing.
fn clip_name(name: &str, file: &str, single: bool) -> String {
    let n = name.rsplit('|').next().unwrap_or(name).trim();
    let l = n.to_lowercase();
    let empty = l.is_empty() || l == "mixamo.com" || ["take", "animation", "armature", "scene", "unreal take", "base layer", "baselayer", "layer0", "anim"].iter().any(|g| l.strip_prefix(g).is_some_and(|r| r.chars().all(|c| !c.is_alphabetic())));
    if empty && single { stem(file) } else if empty { format!("{}_{n}", stem(file)) } else { n.into() }
}

fn gltf(file: &str, files: &Files) -> Result<Vec<Clip>, String> {
    let m = mote_model::parse(files, file)?;
    if m.animations.is_empty() {
        return Err("no animation".into());
    }
    let h = m.human.as_ref().map_err(|e| format!("not a person; bones not found: {e}"))?;
    let single = m.animations.len() == 1;
    Ok(m.animations.iter().filter(|a| fits(a.length)).map(|a| Clip { file: file.into(), single, m: Move::record(&clip_name(&a.name, file, single), a.length, &m.nodes, &m.order, h, |t| m.sample(&a.name, t)) }).collect())
}

/// How a bone is when the skin fits. The node itself often stands as in the first picture of a move.
fn resting(n: &ufbx::Node) -> ufbx::Transform {
    let bound = n.bind_pose.as_ref().filter(|_| !n.is_root && n.parent.as_ref().is_some_and(|p| p.bind_pose.is_some()));
    match bound.and_then(|p| p.bone_poses.iter().find(|b| b.bone_node.element.typed_id == n.element.typed_id)) {
        Some(b) => ufbx::matrix_to_transform(&b.bone_to_parent),
        None => n.local_transform,
    }
}

/// Some files keep an hour of silence.
fn fits(seconds: f32) -> bool {
    (0.0..=600.0).contains(&seconds)
}

fn fbx(file: &str, data: &[u8]) -> Result<Vec<Clip>, String> {
    let opts = ufbx::LoadOpts { target_axes: ufbx::CoordinateAxes::right_handed_y_up(), target_unit_meters: 1.0, ignore_geometry: true, ignore_embedded: true, ignore_missing_external_files: true, ..Default::default() };
    let s = ufbx::load_memory(data, opts).map_err(|e| format!("cannot be read: {}", e.description))?;
    let trs = |t: ufbx::Transform| {
        let r = mote_core::glam::Quat::from_xyzw(t.rotation.x as f32, t.rotation.y as f32, t.rotation.z as f32, t.rotation.w as f32);
        let v = |v: ufbx::Vec3| mote_core::glam::Vec3::new(v.x as f32, v.y as f32, v.z as f32);
        Trs { t: v(t.translation), r: r.normalize(), s: v(t.scale) }
    };
    let nodes: Vec<ModelNode> = s.nodes.iter().map(|n| ModelNode { name: n.element.name.to_string(), parent: n.parent.as_ref().map(|p| p.element.typed_id as usize), rest: trs(resting(n)), spread: 0.0, casts: true, mesh: None, skin: None }).collect();
    // Parents come first in ufbx.
    let order: Vec<usize> = (0..nodes.len()).collect();
    let mut rest = vec![mote_core::glam::Mat4::IDENTITY; nodes.len()];
    for i in 0..nodes.len() {
        let l = nodes[i].rest.matrix();
        rest[i] = nodes[i].parent.map_or(l, |p| rest[p] * l);
    }
    if s.anim_stacks.is_empty() {
        return Err("no animation".into());
    }
    let mut h = Human::find(&nodes, &order, &rest).map_err(|e| format!("not a person; bones not found: {e}"))?;
    let single = s.anim_stacks.len() == 1;
    let pose = |a: &ufbx::AnimStack, t: f64| Pose { locals: s.nodes.iter().map(|n| if n.is_root { trs(n.local_transform) } else { trs(ufbx::evaluate_transform(&a.anim, n, a.time_begin + t)) }).collect(), weights: vec![] };
    h.face(&nodes, &order, &rest, s.anim_stacks.iter().map(|a| pose(a, (a.time_end - a.time_begin) / 2.0)));
    let mut out = vec![];
    for a in s.anim_stacks.iter().filter(|a| fits((a.time_end - a.time_begin) as f32)) {
        out.push(Clip { file: file.into(), single, m: Move::record(&clip_name(&a.element.name, file, single), (a.time_end - a.time_begin) as f32, &nodes, &order, &h, |t| pose(a, t as f64)) });
    }
    Ok(out)
}
