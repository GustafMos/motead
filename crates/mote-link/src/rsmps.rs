//! RSMPS (<https://github.com/GustafMos/rsmps>): its command line renders a graph, and its links hold one.

use crate::mcp::Server;
use crate::{command, make::Job, output};
use base64::Engine;
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};

/// Address of the desktop app's server, when "Let AI assistants use RSMPS" is on.
const APP: &str = "http://127.0.0.1:47832/mcp";
/// More frames than this are a film, not a sprite.
const FRAMES: u64 = 256;
/// Texels of a sheet: 8192 x 8192.
const TEXELS: u64 = 1 << 26;

/// The command line: what `RSMPS` names, `rsmps` on PATH, or where its desktop app puts it. A PATH that
/// was read before the app came does not have it, nor that of a program started from the Mac's Dock.
pub fn find() -> Vec<String> {
    match std::env::var("RSMPS").ok().filter(|p| !p.is_empty()) {
        Some(p) if p.ends_with(".mjs") => vec!["node".into(), p],
        Some(p) => vec![p],
        None => crate::find(&["rsmps"], &places().iter().map(String::as_str).collect::<Vec<_>>()).map(|p| vec![p.to_string_lossy().into_owned()]).unwrap_or_default(),
    }
}

fn places() -> Vec<String> {
    let in_dir = |var: &str, file: &str| std::env::var(var).ok().filter(|d| !d.is_empty()).map(|d| format!("{d}/{file}"));
    if cfg!(windows) {
        return in_dir("LOCALAPPDATA", "Microsoft/WindowsApps/rsmps.cmd").into_iter().collect();
    }
    in_dir("HOME", ".local/bin/rsmps").into_iter().chain(cfg!(target_os = "macos").then(|| "/usr/local/bin/rsmps".into())).collect()
}

/// The app while it is open, otherwise the command line.
pub fn server(run: &[String]) -> Server {
    let run = if run.is_empty() { vec![] } else { run.iter().cloned().chain(["mcp".to_string()]).collect() };
    Server { url: Some(APP.into()), run }
}

/// Render every output of the graph into `out`. Notes come back.
pub fn make(run: &[String], job: &Job, out: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(&job.path).map_err(|e| e.to_string())?;
    let graph: Json = serde_json::from_str(&text).map_err(|e| format!("is no graph of RSMPS: {e}"))?;
    let nodes = graph["nodes"].as_array().ok_or("is no graph of RSMPS: it has no `nodes`")?;
    let of = |kind: &str| nodes.iter().filter(|n| n["type"] == kind).map(|n| n["id"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    if !job.solids.is_empty() {
        return solids(run, job, out);
    }
    let mut notes = vec![];
    let given = |id: &str| job.inputs.iter().any(|(n, f)| !f.is_empty() && (n.is_empty() || n == id || nodes.iter().any(|x| x["id"] == id && x["label"] == n.as_str())));
    let empty: Vec<String> = of("media-in").into_iter().filter(|id| !given(id)).collect();
    if !empty.is_empty() {
        notes.push(format!("has no picture for {}; RSMPS files do not hold media, so name the node after a file of the project, or write in mote.toml: [make.\"{}\"] input = {{ \"\" = [\"art/src/photo.png\"] }}", empty.join(", "), job.source));
    }
    let base = |json: bool, extra: &[&str]| {
        let mut c = command(run);
        c.arg("render").arg(&job.path);
        job.inputs.iter().filter(|(n, _)| n.is_empty()).flat_map(|(_, f)| f).for_each(|f| { c.arg(f); });
        for (n, f) in job.inputs.iter().filter(|(n, _)| !n.is_empty()) {
            for f in f {
                c.arg("--input").arg(format!("{n}={}", f.display()));
            }
        }
        c.arg("--out").arg(out).args(json.then_some("--json")).args(extra).args(&job.args);
        c
    };
    let go = |c| output(c, out, 600).map_err(said);
    // The command line of RSMPS up to December 2026 leaves out 3D files without a word.
    let solid = |f: &PathBuf| f.extension().is_some_and(|e| ["glb", "gltf", "vrm", "obj"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    if let Some(f) = job.inputs.iter().flat_map(|(_, f)| f).find(|f| solid(f)) {
        if go(base(false, &["--dry-run"]))?.lines().any(|l| l.trim_start().starts_with("0 input(s)")) {
            return Err(format!("this version of RSMPS takes no 3D files on its command line; its app does: open the graph there and drop {} on the node of that name", f.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    let mut any = false;
    if !of("image-out").is_empty() {
        any = true;
        // What would be a film becomes a sheet.
        let plan = go(base(true, &["--dry-run"]))?;
        let plan = plan.lines().filter_map(|l| serde_json::from_str::<Json>(l).ok()).find(|l| l["event"] == "plan").ok_or("RSMPS told no plan")?;
        let mut sets = vec![];
        for p in plan["plan"].as_array().into_iter().flatten().filter(|p| p["kind"].as_str().is_some_and(|k| k.starts_with("video"))) {
            let n = |k: &str| p[k].as_u64().unwrap_or(0);
            let (label, frames) = (p["output"].as_str().unwrap_or("").to_string(), n("frames"));
            if frames > FRAMES || frames * n("width") * n("height") > TEXELS {
                return Err(format!("its output `{label}` is a film of {frames} frames at {}x{}, too much for a sprite sheet, and Mote plays no films. Make it shorter or smaller, or set the output to a picture{}", n("width"), n("height"), if of("scene-3d").is_empty() { String::new() } else { format!(". For its 3D as a .glb write in mote.toml: [make.\"{}\"] model = true", job.source) }));
            }
            sets.push(format!("{label}.kind=\"spritesheet\""));
        }
        let mut extra = vec!["--for", "godot", "--bleed"];
        sets.iter().for_each(|s| extra.extend(["--set", s]));
        go(base(true, &extra))?;
    }
    if !of("audio-out").is_empty() {
        any = true;
        go(base(true, &["--format", "flac"]))?;
    }
    if any { Ok(notes) } else { Err(format!("has no Output node. For its 3D as a .glb write in mote.toml: [make.\"{}\"] model = true", job.source)) }
}

/// The 3D of the graph as .glb files.
fn solids(run: &[String], job: &Job, out: &Path) -> Result<Vec<String>, String> {
    let file = job.source.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("");
    let mut notes = vec![];
    for part in &job.solids {
        let name: String = if part.is_empty() { file } else { part }.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
        let mut c = command(run);
        c.args(["model", "save"]).arg(&job.path).arg("--out").arg(out.join(format!("{name}.glb"))).args(&job.args);
        if !part.is_empty() {
            c.args(["--node", part]);
        }
        for (n, f) in job.inputs.iter().filter(|(n, _)| !n.is_empty()) {
            f.iter().for_each(|f| { c.arg("--input").arg(format!("{n}={}", f.display())); });
        }
        let said = output(c, out, 600).map_err(|e| if e.contains("--input") { "this version of RSMPS puts no files into nodes when it saves 3D; save it as .glb in its app".into() } else if e.contains("model check") { "this version of RSMPS cannot save 3D; it needs one from December 23, 2026 or later".into() } else { e })?;
        // What the file cannot hold.
        let lost = said.lines().filter_map(|l| l.strip_prefix("- ").or_else(|| l.starts_with("The size is").then_some(l)));
        for l in lost.map(|l| if part.is_empty() { l.to_string() } else { format!("{part}: {l}") }) {
            if !notes.contains(&l) {
                notes.push(l);
            }
        }
    }
    Ok(notes)
}

/// With --json its reasons are lines of JSON among many others.
fn said(text: String) -> String {
    let errors: Vec<String> = text.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok()).filter(|v| v["event"] == "error").filter_map(|v| Some(v["message"].as_str()?.to_string())).collect();
    if errors.is_empty() { text } else { format!("RSMPS: {}", errors.join("; ")) }
}

/// Send a film through a graph with a Media In node. `to` is .mp4 or .mov.
pub(crate) fn look(graph: &Path, film: &Path, to: &Path, fps: u32, size: (u32, u32)) -> Result<(), String> {
    let run = crate::program("rsmps")?;
    let out = to.with_extension("look");
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut c = command(&run);
    c.arg("render").arg(graph).arg(film).arg("--out").arg(&out).args(["--json", "--duration", "auto", "--no-loop", "--kind", "video"]);
    c.args(["--fps", &fps.to_string(), "--size", &format!("{}x{}", size.0, size.1), "--codec", if to.extension().is_some_and(|e| e == "mov") { "prores" } else { "h264-crf" }]);
    let made = output(c, &out, 4 * 3600).map_err(said).and_then(|_| {
        let mut files = vec![];
        crate::make::list(&out, "", &mut files);
        let f = files.iter().find(|(n, _)| n.ends_with(".mp4") || n.ends_with(".mov")).ok_or("RSMPS made no film; the graph needs a Media In and an Output node")?;
        std::fs::rename(&f.1, to).map_err(|e| format!("{}: {e}", to.display()))
    });
    crate::remove(&out);
    made
}

/// A graph that shows a rigged character and plays its first animation.
pub fn character_graph(glb: &str, seconds: f32) -> String {
    let file = glb.rsplit('/').next().unwrap_or(glb);
    let seconds = (seconds.max(0.1) as f64 * 1000.0).round() / 1000.0;
    let graph = json!({
        "schema": "rsmps/graph", "version": 2, "name": file.trim_end_matches(".glb"),
        "project": {"width": 512, "height": 512, "fps": 24, "duration": seconds, "loop": true, "lengthMode": "relative", "referenceSide": 512},
        "nodes": [
            {"id": "character", "type": "character-3d", "label": file, "x": 0, "y": 0, "params": {"clip": 1}},
            {"id": "out", "type": "image-out", "label": "Out", "x": 320, "y": 0, "params": {"name": file.trim_end_matches(".glb")}},
        ],
        "edges": [{"id": "e1", "from": {"node": "character", "port": "image"}, "to": {"node": "out", "port": "image"}}],
        "frames": [],
    });
    serde_json::to_string_pretty(&graph).expect("text") + "\n"
}

/// Nodes that are named after a file of the project get that file: `hero.glb` next to the graph, or
/// `models/hero.glb`. So a graph tells by itself what goes into it, also to a person.
pub fn named_inputs(root: &Path, source: &str, given: &[(String, Vec<PathBuf>)]) -> Vec<(String, Vec<PathBuf>)> {
    let Some(graph) = std::fs::read(root.join(source)).ok().and_then(|t| serde_json::from_slice::<Json>(&t).ok()) else { return vec![] };
    let beside = root.join(source).with_file_name("");
    let mut out = vec![];
    for n in graph["nodes"].as_array().into_iter().flatten() {
        let (Some(id), Some(label)) = (n["id"].as_str(), n["label"].as_str()) else { continue };
        let plain = label.contains('.') && !label.contains(['\\', ':']) && !label.split('/').any(|p| p.is_empty() || p.starts_with('.'));
        let first = n["type"] == "media-in" && given.iter().any(|(g, _)| g.is_empty());
        if !plain || first || given.iter().any(|(g, _)| g == id || g == label) {
            continue;
        }
        if let Some(f) = [beside.join(label), root.join(label)].into_iter().find(|f| f.is_file()) {
            out.push((id.to_string(), vec![f]));
        }
    }
    out
}

/// The graph inside of a link that RSMPS made (`...#g=`), as text for a `.rsmps.json` file.
pub fn graph_of_link(text: &str) -> Option<String> {
    let start = text.find("#g=")? + 3;
    let code: String = text[start..].chars().take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).collect();
    let packed = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(code).ok()?;
    let data = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, 16 << 20).ok()?;
    serde_json::from_slice(&data).ok().filter(|g: &Json| g["nodes"].is_array())?;
    Some(lines(&String::from_utf8(data).ok()?))
}

/// JSON with a line for each node and setting. Everything stays in its order: RSMPS knows a shape that
/// nobody has touched by its text, and would show a cube instead of what the recipe says.
fn lines(json: &str) -> String {
    let (mut out, mut depth, mut text, mut escaped) = (String::with_capacity(json.len() * 2), 0usize, false, false);
    for c in json.chars() {
        if text {
            out.push(c);
            text = escaped || c != '"';
            escaped = c == '\\' && !escaped;
            continue;
        }
        // Deeper lists are points and faces.
        let line = |out: &mut String, depth: usize| if depth <= 4 { out.push('\n'); out.extend(std::iter::repeat_n("  ", depth)) };
        match c {
            '{' | '[' => { depth += 1; out.push(c); line(&mut out, depth) }
            '}' | ']' => { if depth <= 4 { line(&mut out, depth.saturating_sub(1)) } depth = depth.saturating_sub(1); out.push(c) }
            ',' => { out.push(c); line(&mut out, depth) }
            ':' => out.push_str(": "),
            '"' => { text = true; out.push(c) }
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out + "\n"
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_graph_keeps_its_order() {
        let flat = r#"{"z":[{"b":"a, {\"x\": [1]}\\","a":{"v":[[1,2],[3,4]],"f":[]}}],"a":-1.5e3}"#;
        let made = super::lines(flat);
        assert!(made.lines().count() > 6 && made.lines().any(|l| l == "  \"a\": -1.5e3"), "{made}");
        let words = |s: &str| s.replace([' ', '\n'], "");
        assert_eq!(words(&made), words(flat));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&made).unwrap(), serde_json::from_str::<serde_json::Value>(flat).unwrap());
    }
}
