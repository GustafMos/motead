//! Changes by hand, written into scene files at once. The running game follows its files, so undo is the
//! earlier text of a file, and nothing is ever only in the picture.

use crate::Session;
use mote_core::scene::SceneDoc;
use mote_runtime::Edit;
use serde_json::Value as Json;

pub struct FileText {
    file: String,
    before: String,
    after: String,
}

/// A value of a node that no file holds.
pub struct LiveValue {
    node: String,
    prop: String,
    before: Json,
    after: Json,
}

/// What one gesture changed.
#[derive(Default)]
pub struct Step {
    pub what: String,
    files: Vec<FileText>,
    live: Vec<LiveValue>,
    /// Paths of what was selected before and after.
    pub selected: (String, String),
}

#[derive(Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Further changes belong to the last step.
    pub open: bool,
    /// Something was changed or taken back, and the game's scripts have not heard of it yet.
    pub news: bool,
}

impl Step {
    fn apply(&self, s: &mut Session, back: bool) -> Result<(), String> {
        for f in &self.files {
            if read(s, &f.file)? != *(if back { &f.after } else { &f.before }) {
                return Err(format!("{} was changed by someone else since then, so this step stays as it is.", f.file));
            }
        }
        for f in &self.files {
            write(s, &f.file, if back { &f.before } else { &f.after })?;
        }
        s.poll_files();
        for l in &self.live {
            // The node may be gone, as things made by scripts come and go.
            let _ = s.game.edit(Edit::Set { node: l.node.clone(), prop: l.prop.clone(), value: if back { &l.before } else { &l.after }.clone() });
        }
        Ok(())
    }
}

const MOST: usize = 300;

impl History {
    fn step(&mut self, what: &str) -> &mut Step {
        if !self.open || self.undo.is_empty() {
            if self.undo.len() == MOST {
                self.undo.remove(0);
            }
            self.undo.push(Step { what: what.into(), ..Default::default() });
        }
        self.redo.clear();
        self.undo.last_mut().expect("just made")
    }

    /// Change a scene file and let the running game follow.
    pub fn change(&mut self, s: &mut Session, what: &str, scene: &str, f: impl FnOnce(&mut SceneDoc) -> Result<(), String>) -> Result<(), String> {
        let before = read(s, scene)?;
        let mut doc = SceneDoc::parse(&before).map_err(|e| format!("{scene}: {e}"))?;
        f(&mut doc)?;
        let after = doc.text();
        if after == before {
            return Ok(());
        }
        write(s, scene, &after)?;
        let step = self.step(what);
        match step.files.iter_mut().find(|x| x.file == scene) {
            Some(x) => x.after = after,
            None => step.files.push(FileText { file: scene.into(), before, after }),
        }
        s.poll_files();
        self.news = true;
        Ok(())
    }

    /// Remember a change of a node that no file holds. It lasts as long as the node.
    pub fn live(&mut self, what: &str, node: String, prop: &str, before: Json, after: Json) {
        self.step(what).live.push(LiveValue { node, prop: prop.into(), before, after });
    }

    pub fn select(&mut self, before: String, after: String) {
        if let Some(s) = self.undo.last_mut() {
            if s.selected.0.is_empty() {
                s.selected.0 = before;
            }
            s.selected.1 = after;
        }
    }

    pub fn can(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    /// Take the last step back, or do it again. What it was, and what to select now.
    pub fn go(&mut self, s: &mut Session, back: bool) -> Result<(String, String), String> {
        self.open = false;
        let Some(step) = (if back { &mut self.undo } else { &mut self.redo }).pop() else {
            return Err(if back { "Nothing to undo." } else { "Nothing to do again." }.into());
        };
        if let Err(e) = step.apply(s, back) {
            (if back { &mut self.undo } else { &mut self.redo }).push(step);
            return Err(e);
        }
        self.news = true;
        let told = (step.what.clone(), if back { step.selected.0.clone() } else { step.selected.1.clone() });
        (if back { &mut self.redo } else { &mut self.undo }).push(step);
        Ok(told)
    }
}

pub fn read(s: &Session, file: &str) -> Result<String, String> {
    let root = s.game.root().ok_or("A packed game cannot be edited.")?;
    if !mote_runtime::assets::is_inside(file) {
        return Err(format!("`{file}` is not a file of this project."));
    }
    std::fs::read_to_string(root.join(file)).map_err(|e| format!("{file}: {e}"))
}

fn write(s: &Session, file: &str, text: &str) -> Result<(), String> {
    let root = s.game.root().ok_or("A packed game cannot be edited.")?;
    let before = read(s, file).unwrap_or_default();
    std::fs::write(root.join(file), text).map_err(|e| format!("{file} cannot be written: {e}"))?;
    super::keep::changed(file, &before, text);
    Ok(())
}
