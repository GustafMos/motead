//! `mote compare`, `mote publish` and `mote update`.

use super::compare::{amount, compare};
use mote_core::{AssetSource, Settings};
use mote_runtime::packs::{PackAssets, MAIN};
use std::path::{Path, PathBuf};

/// Values without a name, and those after `--name`.
fn split<const N: usize>(args: &[String], names: [&str; N], usage: &str) -> Result<(Vec<String>, [Option<String>; N]), String> {
    let (mut plain, mut named) = (vec![], [const { None }; N]);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match names.iter().position(|n| n == a) {
            Some(i) => named[i] = Some(it.next().ok_or_else(|| format!("{a} needs a value"))?.clone()),
            None if a.starts_with("--") => return Err(format!("unknown option `{a}`\n{usage}")),
            None => plain.push(a.clone()),
        }
    }
    Ok((plain, named))
}

pub fn compare_command(args: &[String]) -> Result<String, String> {
    const USAGE: &str = "mote compare <old release> <new release>    folders that `mote export` made";
    let (a, []) = split(args, [], USAGE)?;
    let [old, new] = &a[..] else { return Err(USAGE.into()) };
    Ok(compare(old.as_ref(), new.as_ref())?.to_string())
}

/// The version in mote.toml, from a release for players or for developers.
fn version(release: &Path) -> Option<String> {
    let files = mote_update::files(release).ok()?;
    let toml = match files.iter().find(|f| f.0.rsplit('/').next() == Some(MAIN)) {
        Some(m) => PackAssets::open_file(&release.join(&m.0)).ok()?.read("mote.toml")?.to_vec(),
        None => std::fs::read(release.join("project/mote.toml")).ok()?,
    };
    Settings::parse(&String::from_utf8_lossy(&toml)).ok().map(|s| s.version)
}

pub fn publish_command(args: &[String]) -> Result<String, String> {
    const USAGE: &str = "mote publish <release> <folder> [--version v] [--news text]";
    let (a, [v, news]) = split(args, ["--version", "--news"], USAGE)?;
    let [release, folder] = &a[..] else { return Err(USAGE.into()) };
    let (release, folder) = (Path::new(release), Path::new(folder));
    let version = v.or_else(|| version(release)).ok_or("this release does not say which version it is; name it with --version")?;
    let done = mote_update::publish(release, folder, &version, &news.unwrap_or_default())?;
    if done.added.is_empty() {
        return Ok(format!("version {version} is in {} already", folder.display()));
    }
    Ok(format!("version {version} is in {}: {} new files, {}, to upload; latest.json comes last. {} old files were removed", folder.display(), done.added.len(), amount(done.bytes), done.removed.len()))
}

pub fn update_command(args: &[String]) -> Result<String, String> {
    const USAGE: &str = "mote update <folder or web address> <installed release>";
    let (a, []) = split(args, [], USAGE)?;
    let [from, to] = &a[..] else { return Err(USAGE.into()) };
    if from.starts_with("https://") || from.starts_with("http://") { update(&mote_update::Web(from.clone()), to.into()) } else { update(&mote_update::Folder(from.into()), to.into()) }
}

fn update(source: &impl mote_update::Source, to: PathBuf) -> Result<String, String> {
    // It is replaced, so it has to be a release or nothing.
    if to.is_dir() && version(&to).is_none() && std::fs::read_dir(&to).map_err(|e| e.to_string())?.next().is_some() {
        return Err(format!("{} is not a release of a game; name a new folder, or the one to update", to.display()));
    }
    let latest = mote_update::newest(source)?;
    let name = to.file_name().ok_or("name the folder of the game")?.to_string_lossy();
    let work = to.with_file_name(format!(".{name}.update"));
    let done = mote_update::install(source, &latest, &[&to], &work, &to, &|_| ())?;
    Ok(format!("{} is version {} now: {} downloaded, {} were here already", to.display(), latest.version, amount(done.downloaded), amount(done.reused)))
}
