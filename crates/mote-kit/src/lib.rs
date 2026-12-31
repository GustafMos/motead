//! Houses, rubble, people and animals from a small text description.
//!
//! [`build`] takes the text of a `.kit.json` file and gives the bytes of a `.glb`. The same text always
//! gives the same bytes, on every system. The guide with all settings is `docs/KIT.md`.

mod animal;
mod body;
mod glb;
mod hair;
mod hand;
mod house;
mod last;
mod maths;
mod mesh;
mod near;
mod net;
mod paint;
mod person;
mod portrait;
mod roof;
mod rubble;
mod simplify;
mod surface;
mod weapon;
mod wear;
mod wrap;

use serde::Deserialize;

/// What is wrong with a description, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    /// Counted from 1.
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}
impl std::error::Error for Error {}

/// A setting out of range: its name and what it should be.
pub(crate) type Bad = (&'static str, String);

pub(crate) fn within(name: &'static str, v: f32, lo: f32, hi: f32) -> Result<(), Bad> {
    if (lo..=hi).contains(&v) { Ok(()) } else { Err((name, format!("`{name}` is {v}, but must be from {lo} to {hi}"))) }
}

#[derive(Deserialize)]
struct Kind {
    kind: Option<String>,
}

/// Turns a description into a binary glTF file.
pub fn build(text: &str) -> Result<Vec<u8>, Error> {
    let at = |e: serde_json::Error| {
        let all = e.to_string();
        let message = all.rsplit_once(" at line ").map_or(all.as_str(), |(m, _)| m).to_string();
        Error { line: e.line().max(1), message }
    };
    // A setting that parses but cannot be used: point at the first line that has it.
    let bad = |(name, message): Bad| Error { line: line_of(text, name), message };
    let kind: Kind = serde_json::from_str(text).map_err(at)?;
    let scene = match kind.kind.as_deref() {
        Some("house") => house::build(&house(text).map_err(at)?).map_err(bad)?,
        Some("rubble") => rubble::build(&serde_json::from_str(text).map_err(at)?).map_err(bad)?,
        Some("person") => {
            let own: person::Person = serde_json::from_str(text).map_err(at)?;
            person::build(&match own.outfit {
                Some(name) => dressed(text, person::outfit(&name).map_err(bad)?).map_err(at)?,
                None => own,
            }).map_err(bad)?
        }
        Some("weapon") => weapon::build(&serde_json::from_str(text).map_err(at)?).map_err(bad)?,
        Some("animal") => animal::build(&serde_json::from_str(text).map_err(at)?).map_err(bad)?,
        Some(other) => return Err(bad(("kind", format!("unknown kind `{other}`; known: house, rubble, person, animal, weapon")))),
        None => return Err(bad(("kind", "`kind` is missing: house, rubble, person, animal or weapon".into()))),
    };
    Ok(scene.finish())
}

/// A style stands below what the description says itself.
fn house(text: &str) -> serde_json::Result<house::House> {
    let own: house::House = serde_json::from_str(text)?;
    let Some(style) = own.style else { return Ok(own) };
    let mut all: serde_json::Value = serde_json::from_str(style.preset())?;
    merge(&mut all, serde_json::from_str(text)?);
    serde_json::from_value(all)
}
/// An outfit stands below what the description says itself.
fn dressed(text: &str, outfit: &str) -> serde_json::Result<person::Person> {
    let mut all: serde_json::Value = serde_json::from_str(outfit)?;
    merge(&mut all, serde_json::from_str(text)?);
    serde_json::from_value(all)
}
fn merge(under: &mut serde_json::Value, over: serde_json::Value) {
    match (under, over) {
        (serde_json::Value::Object(u), serde_json::Value::Object(o)) => o.into_iter().for_each(|(k, v)| merge(u.entry(k).or_insert(serde_json::Value::Null), v)),
        (u, o) => *u = o,
    }
}

fn line_of(text: &str, name: &str) -> usize {
    let key = format!("\"{name}\"");
    text.lines().position(|l| l.contains(&key)).map_or(1, |i| i + 1)
}
