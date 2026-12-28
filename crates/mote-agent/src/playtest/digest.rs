//! A recorded test for an agent to read, cheapest first: `summary.md` says what happened in a page,
//! a window of time shows every line of those seconds, and `replay.json` has the exact state of any tick.
//! Everything here is worked out from the files of the session's folder.

use super::notes::clock;
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::Path;

const SAID: usize = 2500;
const EVENTS: usize = 30;
const PICTURES: usize = 24;
pub const WINDOW: usize = 16_000;

fn lines(path: &Path) -> Vec<Json> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}
fn file(path: &Path) -> Json {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Json::Null)
}
fn text(j: &Json) -> &str {
    j.as_str().unwrap_or("")
}

/// The voice files with the second at which each began.
pub fn voice(dir: &Path) -> Vec<(String, f64)> {
    file(&dir.join("voice.json")).as_array().into_iter().flatten().map(|v| (text(&v["file"]).to_string(), v["start"].as_f64().unwrap_or(0.0))).collect()
}

/// What was said, on the clock of the session.
pub fn said(dir: &Path) -> Vec<(f64, String)> {
    let mut out = vec![];
    for (f, start) in voice(dir) {
        // Not through `file`: whisper may cut a letter in two at the edge of a part.
        let bytes = std::fs::read(dir.join(&f).with_extension("json")).unwrap_or_default();
        let j: Json = serde_json::from_str(&String::from_utf8_lossy(&bytes)).unwrap_or(Json::Null);
        for part in j["transcription"].as_array().into_iter().flatten() {
            let words = text(&part["text"]).trim();
            // Silence and noise come back in brackets.
            if !words.is_empty() && !(words.starts_with(['[', '(']) && words.ends_with([']', ')'])) {
                out.push((start + part["offsets"]["from"].as_f64().unwrap_or(0.0) / 1000.0, words.to_string()));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// One moment of the timeline: second, tick, and the line.
struct Moment {
    t: f64,
    tick: Option<u64>,
    kind: String,
    text: String,
}

fn timeline(dir: &Path) -> Vec<Moment> {
    let mut out = vec![];
    for j in lines(&dir.join("actions.jsonl")) {
        let (t, tick, kind) = (j["t"].as_f64().unwrap_or(0.0), j["tick"].as_u64(), text(&j["k"]).to_string());
        let body = match kind.as_str() {
            "do" => match j["held"].as_f64() {
                Some(h) => format!("{} for {h} s", text(&j["v"])),
                None => text(&j["v"]).to_string(),
            },
            "picture" => format!("{} | {}", text(&j["file"]), text(&j["v"])),
            _ => text(&j["v"]).to_string(),
        };
        out.push(Moment { t, tick, kind, text: body });
    }
    for j in lines(&dir.join("session.jsonl")) {
        let kind = text(&j["kind"]);
        if !kind.is_empty() && kind != "end" {
            out.push(Moment { t: j["t"].as_f64().unwrap_or(0.0), tick: j["tick"].as_u64(), kind: kind.into(), text: text(&j["text"]).into() });
        }
    }
    out.extend(said(dir).into_iter().map(|(t, words)| Moment { t, tick: None, kind: "said".into(), text: words }));
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

fn line(m: &Moment) -> String {
    format!("{} {} {}", clock(m.t), m.kind, m.text.replace('\n', " "))
}

/// Cut a list to its first lines and say how many are left out.
fn some(list: Vec<String>, most: usize, rest: &str) -> String {
    let n = list.len();
    let mut out: String = list.into_iter().take(most).map(|l| format!("- {l}\n")).collect();
    if n > most {
        out += &format!("- … {} more; {rest}\n", n - most);
    }
    out
}

/// The page that an agent reads first.
pub fn summary(dir: &Path) -> String {
    let all = timeline(dir);
    let session = lines(&dir.join("session.jsonl"));
    let head = session.first().cloned().unwrap_or(Json::Null);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let back = file(&dir.join("feedback.json"));
    let length = all.last().map_or(0.0, |m| m.t).max(back["t"].as_f64().unwrap_or(0.0));
    let mut o = format!("# Test of {} {}\n\n{name} · {}\n", text(&head["game"]), text(&head["version"]), clock(length));
    o += &format!("\nTimes are seconds since the start. More: `playtest_report session={name} from=1:00 to=1:30` shows every line of those seconds, `at=1:12` how to open the game exactly as it was then. Do not load `replay.json` or `actions.jsonl` whole.\n");

    o += "\n## What the player answered at the end\n\n";
    let empty = back["rating"].is_null() && back["answers"].as_array().into_iter().flatten().all(|a| text(&a["a"]).is_empty());
    if empty {
        o += "Nothing.\n";
    } else {
        if let Some(r) = back["rating"].as_u64() {
            o += &format!("- How good was it, 1 to 5: {r}\n");
        }
        for a in back["answers"].as_array().into_iter().flatten().filter(|a| !text(&a["a"]).is_empty()) {
            o += &format!("- {} {}\n", text(&a["q"]), text(&a["a"]).replace('\n', " "));
        }
    }

    o += "\n## What they said\n\n";
    let words: Vec<String> = all.iter().filter(|m| matches!(m.kind.as_str(), "said" | "player")).map(|m| format!("{} {}", clock(m.t), m.text)).collect();
    if words.is_empty() {
        o += match voice(dir).as_slice() {
            [] => "The microphone was not recorded.\n",
            v if v.iter().all(|(f, _)| dir.join(f).with_extension("json").is_file()) => "Nothing.\n",
            _ => "The voice is recorded and not yet written down: `mote transcribe`.\n",
        };
    } else {
        let mut used = 0;
        let shown = words.iter().take_while(|w| {
            used += w.len();
            used < SAID
        });
        let shown = shown.count();
        o += &some(words, shown, "read them with from/to");
    }

    let events: Vec<String> = all.iter().filter(|m| matches!(m.kind.as_str(), "death" | "error" | "goal" | "scene" | "mark" | "bug" | "wish" | "odd" | "mic" | "rewind")).map(line).collect();
    // A slow computer stutters all the time, so these are one line.
    let stutters: Vec<&Moment> = all.iter().filter(|m| m.kind == "stutter").collect();
    if !events.is_empty() || !stutters.is_empty() {
        o += &format!("\n## What happened\n\n{}", some(events, EVENTS, "read them with from/to"));
        if let (Some(a), Some(b)) = (stutters.first(), stutters.last()) {
            o += &format!("- {} between {} and {}; read them with from/to\n", super::notes::count(stutters.len(), "stutter"), clock(a.t), clock(b.t));
        }
    }

    let mut done: BTreeMap<String, u32> = BTreeMap::new();
    for m in all.iter().filter(|m| m.kind == "do") {
        // Without how long it was held and where it went.
        let what = m.text.split(" for ").next().unwrap_or("").split(" at ").next().unwrap_or("");
        *done.entry(what.to_string()).or_default() += 1;
    }
    if !done.is_empty() {
        let mut done: Vec<(String, u32)> = done.into_iter().collect();
        done.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        o += &format!("\n## What they did\n\n{}", some(done.into_iter().map(|(w, n)| format!("{n}× {w}")).collect(), 16, "rarer ones"));
    }

    // A picture that was due while the game closed has no file.
    let pictures: Vec<&Moment> = all.iter().filter(|m| m.kind == "picture" && m.text.split(" | ").next().is_some_and(|f| dir.join(f).is_file())).collect();
    if !pictures.is_empty() {
        o += &format!("\n## Pictures at random moments ({})\n\nLook through them for what seems unintended, also what the player did not notice. Write what you find into `findings.md` in this folder, each with picture, time and your guess, and show it to the developer. Change nothing because of it before they have seen it.\n\n", pictures.len());
        let step = pictures.len().div_ceil(PICTURES).max(1);
        for m in pictures.iter().step_by(step) {
            let mut l = format!("{} {}", clock(m.t), m.text);
            l.truncate(l.floor_char_boundary(220));
            o += &format!("- {l}\n");
        }
        if step > 1 {
            o += &format!("- … {} more in `shots/`\n", pictures.len() - pictures.len().div_ceil(step));
        }
    }
    o
}

/// Write `summary.md` anew and give it.
pub fn write(dir: &Path) -> String {
    let s = summary(dir);
    let _ = std::fs::write(dir.join("summary.md"), &s);
    s
}

/// `1:23`, `1:02:03` or seconds.
pub fn seconds(t: &str) -> Result<f64, String> {
    t.trim().split(':').try_fold(0.0, |sum, part| part.parse::<f64>().map(|n| sum * 60.0 + n)).map_err(|_| format!("`{t}` is no time; write `83`, `1:23` or `1:02:03`"))
}

/// Every line between two moments.
pub fn window(dir: &Path, from: f64, to: f64) -> String {
    let mut o = String::new();
    for m in timeline(dir).iter().filter(|m| m.t >= from && m.t <= to) {
        let l = line(m);
        if o.len() + l.len() > WINDOW {
            o += &format!("… cut here; go on with from={}\n", clock(m.t));
            break;
        }
        o += &l;
        o += "\n";
    }
    if o.is_empty() { "nothing was noted in this time\n".into() } else { o }
}

/// The tick of a moment, and how to see the game there.
pub fn at(dir: &Path, t: f64) -> String {
    let all = timeline(dir);
    let Some(m) = all.iter().rev().find(|m| m.tick.is_some() && m.t <= t).or_else(|| all.iter().find(|m| m.tick.is_some())) else {
        return "nothing was noted".into();
    };
    let rate = lines(&dir.join("session.jsonl")).first().and_then(|h| h["rate"].as_f64()).unwrap_or(60.0);
    // The game may have stood still since the last line, so this is an estimate from before.
    let tick = m.tick.unwrap_or(0) + ((t - m.t).clamp(0.0, 2.0) * rate) as u64;
    let near = |k: &str| all.iter().rev().find(|x| x.kind == k && x.t <= t).map(line);
    let mut o = format!("{} is about tick {tick}.\n", clock(t));
    for k in ["state", "picture", "said", "do"] {
        if let Some(l) = near(k) {
            o += &format!("last {k} before it: {l}\n");
        }
    }
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    o += &format!("The exact game then, in the project: `mote do replay action=load file=playtests/{name}/replay.json`, then `mote do rewind to={tick}`, then `status`, `tree`, `inspect`, `eval` or `screenshot` as with a running game. A folder from another computer goes into `playtests/` first.\n");
    o
}
