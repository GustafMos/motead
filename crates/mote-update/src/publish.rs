//! Adding a release to a folder of updates.

use crate::table::{read_recipe, write_recipe, Bundle, File, Place, Table, LATEST};
use crate::{cut, files, packed, tell, Id, Latest};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Of contents before compression. One download each, so neither too small nor much that somebody does not need.
const BUNDLE: usize = 4 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Published {
    /// Files that were added to the folder, which are to be uploaded besides latest.json, which comes last.
    pub added: Vec<String>,
    /// Their bytes.
    pub bytes: u64,
    /// Files nobody needs any more, already deleted from the folder.
    pub removed: Vec<String>,
}

/// What an earlier version has left in the folder.
#[derive(Default)]
struct Shelf {
    places: HashMap<Id, Place>,
    bundles: HashMap<Id, Bundle>,
}

impl Shelf {
    /// Forget bundles that are mostly of no use any more, so that nobody downloads old things with new ones.
    fn tidy(&mut self, wanted: &HashSet<Id>) {
        let mut used: HashMap<Id, u64> = HashMap::new();
        for (id, p) in &self.places {
            if wanted.contains(id) {
                *used.entry(p.bundle).or_default() += p.len as u64;
            }
        }
        self.places.retain(|id, p| wanted.contains(id) && used[&p.bundle] * 2 >= self.bundles[&p.bundle].raw as u64);
    }
}

struct Writer<'a> {
    folder: &'a Path,
    data: Vec<u8>,
    ids: Vec<(Id, u32, u32)>,
    done: Published,
}

impl Writer<'_> {
    fn file(&mut self, name: String, data: &[u8]) -> Result<(), String> {
        let path = self.folder.join(&name);
        // Named by its content, so one that is there already is the same, unless its writing broke off.
        if std::fs::read(&path).is_ok_and(|d| d == data) {
            return Ok(());
        }
        std::fs::write(&path, data).map_err(|e| tell(&path, e))?;
        self.done.bytes += data.len() as u64;
        self.done.added.push(name);
        Ok(())
    }

    fn put(&mut self, shelf: &mut Shelf, id: Id, data: &[u8]) -> Result<(), String> {
        if !self.data.is_empty() && self.data.len() + data.len() > BUNDLE {
            self.close(shelf)?;
        }
        self.ids.push((id, self.data.len() as u32, u32::try_from(data.len()).map_err(|_| "a file is too large for updates")?));
        self.data.extend(data);
        Ok(())
    }

    fn close(&mut self, shelf: &mut Shelf) -> Result<(), String> {
        if self.ids.is_empty() {
            return Ok(());
        }
        let small = packed(&self.data);
        let bundle = Id::of(&small);
        self.file(format!("{bundle}.bundle"), &small)?;
        shelf.bundles.insert(bundle, Bundle { id: bundle, raw: self.data.len() as u32, size: small.len() as u32 });
        shelf.places.extend(self.ids.drain(..).map(|(id, at, len)| (id, Place { bundle, at, len })));
        self.data.clear();
        Ok(())
    }
}

/// Add the release in `build` to `folder` as its newest version. The folder is made when it does not exist; what earlier
/// versions left there makes the next upload small, so keep it.
pub fn publish(build: &Path, folder: &Path, version: &str, news: &str) -> Result<Published, String> {
    std::fs::create_dir_all(folder).map_err(|e| tell(folder, e))?;
    let strange = |e: String| format!("{}: {e}. Restore this folder, or begin a new one", folder.display());
    let latest = match std::fs::read(folder.join(LATEST)) {
        Ok(t) => Some(Latest::read(&t).map_err(strange)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Files of others are never deleted, nor published by accident.
            if std::fs::read_dir(folder).map_err(|e| tell(folder, e))?.flatten().any(|e| !ours(&e.path())) {
                return Err(format!("{} holds other files; choose an empty folder for the updates", folder.display()));
            }
            None
        }
        Err(e) => return Err(tell(&folder.join(LATEST), e)),
    };
    // Contents and recipes, apart, because everybody who updates needs recipes.
    let (mut contents, mut recipes) = (Shelf::default(), Shelf::default());
    if let Some(l) = &latest {
        read_shelf(folder, l.table, &mut contents, &mut recipes).map_err(strange)?;
    }

    // First only the names of all pieces, to see what the folder has.
    let mut whole = vec![];
    let (mut wanted, mut sources) = (HashSet::new(), HashMap::new());
    for (i, (name, size)) in files(build)?.into_iter().enumerate() {
        let path = build.join(&name);
        let (mut pieces, mut all) = (vec![], <sha2::Sha256 as sha2::Digest>::new());
        let from = std::fs::File::open(&path).map_err(|e| tell(&path, e))?;
        cut(from, |at, data| {
            sha2::Digest::update(&mut all, data);
            let id = Id::of(data);
            wanted.insert(id);
            sources.entry(id).or_insert((i, at, data.len()));
            pieces.push(id);
            Ok(())
        })
        .map_err(|e| tell(&path, e))?;
        whole.push((name, size, path, Id::end(all), pieces));
    }
    contents.tidy(&wanted);

    let mut w = Writer { folder, data: vec![], ids: vec![], done: Published::default() };
    let mut fresh: Vec<(&Id, &(usize, u64, usize))> = sources.iter().filter(|(id, _)| !contents.places.contains_key(id)).collect();
    // As they lie in the release: neighbours compress well, and the same release gives the same bundles.
    fresh.sort_by_key(|(_, s)| (s.0, s.1));
    let mut open: Option<(usize, std::fs::File)> = None;
    for (id, (i, at, len)) in fresh {
        use std::io::{Read, Seek, SeekFrom};
        let path: &PathBuf = &whole[*i].2;
        if open.as_ref().is_none_or(|o| o.0 != *i) {
            open = Some((*i, std::fs::File::open(path).map_err(|e| tell(path, e))?));
        }
        let f = &mut open.as_mut().expect("just opened").1;
        let mut data = vec![0; *len];
        f.seek(SeekFrom::Start(*at)).and_then(|_| f.read_exact(&mut data)).map_err(|e| tell(path, e))?;
        if Id::of(&data) != *id {
            return Err(tell(path, "it changed while it was read"));
        }
        w.put(&mut contents, *id, &data)?;
    }
    w.close(&mut contents)?;

    let lists: Vec<Option<(Id, Vec<u8>)>> = whole
        .iter()
        .map(|f| {
            let list: Vec<(Id, Place)> = f.4.iter().map(|id| (*id, contents.places[id])).collect();
            (list.len() > 1).then(|| write_recipe(&list)).map(|r| (Id::of(&r), r))
        })
        .collect();
    recipes.tidy(&lists.iter().flatten().map(|l| l.0).collect());
    let mut there: HashSet<Id> = recipes.places.keys().copied().collect();
    for (id, list) in lists.iter().flatten() {
        if there.insert(*id) {
            w.put(&mut recipes, *id, list)?;
        }
    }
    w.close(&mut recipes)?;

    let mut table = Table::default();
    let mut used = BTreeSet::new();
    for ((name, size, path, id, pieces), list) in whole.iter().zip(&lists) {
        let place = match list {
            Some((id, _)) => Some(recipes.places[id]),
            None => pieces.first().map(|p| contents.places[p]),
        };
        used.extend(place.map(|p| p.bundle));
        used.extend(pieces.iter().map(|p| contents.places[p].bundle));
        table.files.push(File { name: name.clone(), size: *size, id: *id, runs: runs(path), place, recipe: list.is_some() });
    }
    table.bundles = used.iter().map(|b| contents.bundles.get(b).or(recipes.bundles.get(b)).copied().expect("written or read")).collect();
    let data = table.write();
    let id = Id::of(&data);
    w.file(format!("{id}.table"), &data)?;

    // Publishing the same again must not push out the version before.
    let before = latest.as_ref().and_then(|l| if l.table == id { l.before } else { Some(l.table) });
    let mut keep: HashSet<String> = used.iter().map(|b| format!("{b}.bundle")).collect();
    keep.insert(format!("{id}.table"));
    if let Some(b) = before {
        if let Ok(t) = read_table(folder, b) {
            keep.insert(format!("{b}.table"));
            keep.extend(t.bundles.iter().map(|b| format!("{}.bundle", b.id)));
        }
    }
    let new = Latest { version: version.into(), news: news.into(), size: whole.iter().map(|f| f.1).sum(), table: id, before };
    // Last and in one step: whoever reads it finds everything else.
    let aside = folder.join("latest.json.new");
    std::fs::write(&aside, new.write()).and_then(|()| std::fs::rename(&aside, folder.join(LATEST))).map_err(|e| tell(&aside, e))?;
    for e in std::fs::read_dir(folder).map_err(|e| tell(folder, e))?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name != LATEST && ours(&e.path()) && !keep.contains(&name) {
            std::fs::remove_file(e.path()).map_err(|x| tell(&e.path(), x))?;
            w.done.removed.push(name);
        }
    }
    w.done.removed.sort();
    Ok(w.done)
}

/// A file that this module writes.
fn ours(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name == LATEST || name == "latest.json.new" || name.split_once('.').is_some_and(|(id, end)| Id::parse(id).is_some() && (end == "table" || end == "bundle"))
}

fn read_table(folder: &Path, id: Id) -> Result<Table, String> {
    let name = format!("{id}.table");
    let data = std::fs::read(folder.join(&name)).map_err(|e| format!("{name}: {e}"))?;
    if Id::of(&data) != id {
        return Err(format!("{name} is damaged"));
    }
    Table::read(&data)
}

fn read_shelf(folder: &Path, table: Id, contents: &mut Shelf, recipes: &mut Shelf) -> Result<(), String> {
    let t = read_table(folder, table)?;
    let raw: HashMap<Id, Bundle> = t.bundles.iter().map(|b| (b.id, *b)).collect();
    for b in raw.keys() {
        if !folder.join(format!("{b}.bundle")).is_file() {
            return Err(format!("{b}.bundle is missing"));
        }
    }
    (contents.bundles, recipes.bundles) = (raw.clone(), raw.clone());
    let mut bundles: HashMap<Id, Vec<u8>> = HashMap::new();
    for f in &t.files {
        let Some(p) = f.place else { continue };
        if !f.recipe {
            contents.places.insert(f.id, p);
            continue;
        }
        let data = match bundles.entry(p.bundle) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => v.insert(crate::fetch::open_bundle(&folder.join(format!("{}.bundle", p.bundle)), raw.get(&p.bundle).ok_or("a bundle is not listed")?)?),
        };
        let recipe = data.get(p.at as usize..p.at as usize + p.len as usize).ok_or("a recipe is damaged")?;
        recipes.places.insert(Id::of(recipe), p);
        contents.places.extend(read_recipe(recipe).ok_or("a recipe is damaged")?);
    }
    if contents.places.values().any(|p| !raw.contains_key(&p.bundle)) {
        return Err("a bundle is not listed".into());
    }
    Ok(())
}

fn runs(path: &Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::PermissionsExt::mode(&path.metadata().map(|m| m.permissions()).unwrap_or(std::os::unix::fs::PermissionsExt::from_mode(0))) & 0o100 != 0;
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}
