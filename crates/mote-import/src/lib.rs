#![forbid(unsafe_code)]
//! Works out for the models of a game what would take too long while it opens: simpler versions for far
//! away, and soft shade. The results are in `.mote/models` of the project and go into releases. A game
//! never waits for them, except when it is exported.

mod afresh;
mod shade;
mod simpler;
pub mod slim;

use mote_core::settings::Models;
use mote_core::snapshot::fingerprint;
use mote_core::{AssetSource, Settings};
use mote_model::{extra, Chunk, Extra, Mesh, Transparency};
use mote_runtime::assets::DirAssets;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

/// Raise when the same model would now give something else.
const VERSION: u32 = 1;

/// A model that something was worked out for.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub model: String,
    pub result: Result<String, String>,
}

/// `*` stands for anything, also for `/`.
pub fn matches(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(mut rest) = name.strip_prefix(parts.next().unwrap_or("")) else { return false };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else { return rest.is_empty() };
    for p in parts {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

fn is_model(f: &str) -> bool {
    let f = f.to_lowercase();
    f.ends_with(".glb") || f.ends_with(".gltf") || f.ends_with(".mesh")
}

fn settings(root: &Path) -> Models {
    std::fs::read_to_string(root.join("mote.toml")).ok().and_then(|t| Settings::parse(&t).ok()).unwrap_or_default().models
}

/// What decides about the result besides the model.
fn recipe(o: &Models, model: &str) -> u64 {
    let shade = o.shade.iter().any(|p| matches(p, model)).then_some(o.shade_distance);
    fingerprint(format!("{VERSION} {} {shade:?}", o.simpler).as_bytes())
}

/// Bring `.mote/models` up to date with this many threads. Tells only of what it made.
pub fn sync(root: &Path, threads: usize) -> Vec<Made> {
    let (o, assets) = (settings(root), DirAssets(root.into()));
    let models: Vec<String> = assets.list().into_iter().filter(|f| is_model(f)).collect();
    clean(&root.join(".mote/models"), "", &models);
    let mut out = vec![];
    for model in models {
        let recipe = recipe(&o, &model);
        // Those that cannot be read are told about by the game itself.
        let Some(key) = mote_model::file_key(&assets, &model) else { continue };
        let to = root.join(extra::file(&model));
        if std::fs::read(&to).ok().and_then(|d| extra::made_from(&d)) == Some((key, recipe)) {
            continue;
        }
        let shade = o.shade.iter().any(|p| matches(p, &model)).then_some(o.shade_distance);
        let result = work_out(&assets, &model, o.simpler, shade, threads).and_then(|(parts, told)| {
            // Whole or not at all, also when the program ends right now.
            let part = to.with_extension(format!("{}", std::process::id()));
            std::fs::create_dir_all(to.parent().expect("in a folder")).and_then(|_| std::fs::write(&part, extra::write(key, recipe, &parts))).and_then(|_| std::fs::rename(&part, &to)).map_err(|e| format!("{}: {e}", to.display()))?;
            Ok(told)
        });
        if result.as_ref().map_or(true, |t| !t.is_empty()) {
            out.push(Made { model, result });
        }
    }
    out
}

/// Remove what belongs to no model any more.
fn clean(dir: &Path, prefix: &str, models: &[String]) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        if e.path().is_dir() {
            clean(&e.path(), &format!("{name}/"), models);
        } else if name.strip_suffix(".extra").is_some_and(|m| !models.iter().any(|x| x == m)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// For every part of the file in its order; and what came of it, in words.
pub fn work_out(assets: &dyn AssetSource, model: &str, simpler: bool, shade: Option<f32>, threads: usize) -> Result<(Vec<Extra>, String), String> {
    let custom = model.ends_with(".mesh");
    let m = if custom { None } else { Some(mote_model::parse(assets, model)?) };
    let of: Vec<_> = m.iter().flat_map(|m| &m.meshes).flat_map(|m| &m.parts).collect();
    let parts: Vec<_> = if custom { vec![mote_model::written(assets, model)?.into()] } else { of.iter().map(|p| p.mesh.clone()).collect() };
    if custom && !parts[0].chunks.is_empty() {
        // Its own versions are better.
        return Ok((vec![], String::new()));
    }
    let mut out: Vec<Extra> = vec![Extra::default(); parts.len()];
    let mut told = vec![];
    if simpler {
        let mut cut: Vec<Vec<Vec<u32>>> = parts.iter().map(|p| simpler::cut(p)).collect();
        let jobs: Vec<(usize, usize)> = cut.iter().enumerate().flat_map(|(i, c)| (0..c.len()).map(move |k| (i, k))).collect();
        let shared: Vec<_> = each(threads, parts.len(), |i| simpler::shared(&parts[i], &cut[i]));
        let levels = each(threads, jobs.len(), |j| simpler::levels(&parts[jobs[j].0], &cut[jobs[j].0][jobs[j].1], &shared[jobs[j].0], if custom { simpler::Kind::Data } else if of[jobs[j].0].material.transparency == Transparency::Mask { simpler::Kind::Leaves } else { simpler::Kind::Usual }));
        for ((i, k), (mut levels, moved)) in jobs.iter().zip(levels) {
            // After those that other chunks have added.
            let (own, before) = (parts[*i].vertices.len() as u32, out[*i].moved.len() as u32);
            levels.iter_mut().flat_map(|l| &mut l.indices).filter(|i| **i >= own).for_each(|i| *i += before);
            out[*i].moved.extend(moved);
            let alone = cut[*i].len() == 1;
            if !alone || !levels.is_empty() {
                out[*i].chunks.push(Chunk { indices: if alone { vec![] } else { std::mem::take(&mut cut[*i][*k]) }, levels });
            }
        }
        let count = |f: &dyn Fn(usize) -> usize| (0..parts.len()).map(f).sum::<usize>() / 3;
        let full = count(&|i| parts[i].indices.len());
        let least = count(&|i| Mesh { chunks: out[i].chunks.clone(), ..(*parts[i]).clone() }.least());
        if least < full {
            told.push(format!("{full} triangles, down to {least} far away"));
        }
    }
    if let (Some(distance), Some(m)) = (shade, &m) {
        shade::shade(m, distance, threads, &mut out);
        told.push("soft shade".into());
    }
    Ok((out, told.join("; ")))
}

/// `f` of every number up to `n`, on several threads.
fn each<T: Send>(threads: usize, n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(n)));
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, n.max(1)) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    return;
                }
                let r = f(i);
                done.lock().expect("no panic").push((i, r));
            });
        }
    });
    let mut done = done.into_inner().expect("no panic");
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// What was made for a model, for a release.
pub fn made(root: &Path, model: &str) -> Option<(String, Vec<u8>)> {
    let f = extra::file(model);
    let data = std::fs::read(root.join(&f)).ok()?;
    Some((f, data))
}

/// Everything there is, with all processors, for a release.
pub fn sync_now(root: &Path) -> Vec<Made> {
    sync(root, std::thread::available_parallelism().map_or(4, |n| n.get()))
}

type Stamp = BTreeMap<String, (u64, SystemTime)>;

/// Does the work beside a running game, on half of the processors.
#[derive(Default)]
pub struct Maker {
    seen: Option<Stamp>,
    busy: Option<std::thread::JoinHandle<Vec<Made>>>,
}

impl Maker {
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }
    /// Call this some times per second. The models that come back have something new.
    pub fn poll(&mut self, root: &Path) -> Vec<Made> {
        if let Some(b) = self.busy.take_if(|b| b.is_finished()) {
            return b.join().unwrap_or_else(|_| vec![Made { model: "models".into(), result: Err("a mistake in the engine; it is on the terminal".into()) }]);
        }
        if self.busy.is_none() {
            let now: Stamp = DirAssets(root.into()).scan().into_iter().filter(|(f, _)| f == "mote.toml" || is_model(f) || f.ends_with(".bin")).collect();
            if self.seen.as_ref() != Some(&now) {
                self.seen = Some(now);
                let root = root.to_path_buf();
                self.busy = Some(std::thread::spawn(move || sync(&root, std::thread::available_parallelism().map_or(2, |n| n.get() / 2).max(1))));
            }
        }
        vec![]
    }
}
