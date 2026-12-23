//! Descriptions of sprite sheets, as RSMPS and Aseprite write them, turned into sprite frames.

use serde_json::{json, Map, Value as Json};

struct Frame {
    cell: usize,
    /// Milliseconds.
    time: u64,
}

/// Content of a `.frames` file. `None`: not a description of a sheet.
pub fn frames(j: &Json, texture: &str) -> Option<Result<Json, String>> {
    let own = j["format"] == "rsmps-spritesheet";
    let ase = j["meta"]["app"].as_str().is_some_and(|a| a.contains("aseprite"));
    (own || ase).then(|| convert(j, texture, own))
}

fn convert(j: &Json, texture: &str, own: bool) -> Result<Json, String> {
    let list = j["frames"].as_array().filter(|f| !f.is_empty()).ok_or("the sheet has no frames")?;
    let num = |v: &Json| v.as_u64().unwrap_or(0) as usize;
    let rect = |f: &Json| if own { [&f["x"], &f["y"], &f["w"], &f["h"]].map(num) } else { [&f["frame"]["x"], &f["frame"]["y"], &f["frame"]["w"], &f["frame"]["h"]].map(num) };
    let [_, _, w, h] = rect(&list[0]);
    let (width, height) = if own { (num(&j["width"]), num(&j["height"])) } else { (num(&j["meta"]["size"]["w"]), num(&j["meta"]["size"]["h"])) };
    let even = w > 0 && h > 0 && width % w == 0 && height % h == 0 && list.iter().all(|f| { let [x, y, fw, fh] = rect(f); fw == w && fh == h && x % w == 0 && y % h == 0 && num(&f["page"]) == 0 });
    if !even {
        return Err("the sheet is no even grid; turn off trimming, padding and packing".into());
    }
    let columns = width / w;
    let frames: Vec<Frame> = list.iter().map(|f| {
        let [x, y, ..] = rect(f);
        let time = if own { (f["duration"].as_f64().unwrap_or(0.1) * 1000.0).round() as u64 } else { f["duration"].as_u64().unwrap_or(100) };
        Frame { cell: y / h * columns + x / w, time: time.max(1) }
    }).collect();
    let tags = if own { &j["tags"] } else { &j["meta"]["frameTags"] };
    let mut out = Map::new();
    for t in tags.as_array().into_iter().flatten() {
        let (from, to) = (num(&t["from"]), num(&t["to"]).min(frames.len() - 1));
        if from > to {
            continue;
        }
        let mut order: Vec<usize> = (from..=to).collect();
        match t["direction"].as_str() {
            Some("reverse") => order.reverse(),
            Some("pingpong") => order.extend((from + 1..to).rev()),
            Some("pingpong_reverse") => {
                order.reverse();
                order.extend(from + 1..to);
            }
            _ => {}
        }
        out.insert(t["name"].as_str().unwrap_or("default").into(), animation(&frames, &order, texture, columns, height / h, j["loop"].as_bool().unwrap_or(true)));
    }
    // One tag that is only the file's name says nothing.
    if out.len() <= 1 && tags.as_array().is_none_or(|t| t.iter().all(|t| num(&t["from"]) == 0 && num(&t["to"]) + 1 == frames.len() && own)) {
        out.clear();
        let order: Vec<usize> = (0..frames.len()).collect();
        out.insert("default".into(), animation(&frames, &order, texture, columns, height / h, j["loop"].as_bool().unwrap_or(true)));
    }
    Ok(out.into())
}

/// Frames that are shown longer are repeated.
fn animation(frames: &[Frame], order: &[usize], texture: &str, columns: usize, rows: usize, again: bool) -> Json {
    fn gcd(a: u64, b: u64) -> u64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    // Rounded milliseconds have no useful common step; a little off is not seen.
    let shortest = order.iter().map(|i| frames[*i].time).min().unwrap_or(100);
    let mut step = order.iter().fold(0, |g, i| gcd(g, frames[*i].time));
    if step * 8 < shortest {
        step = shortest;
    }
    let cells: Vec<usize> = order.iter().flat_map(|i| vec![frames[*i].cell; ((frames[*i].time as f64 / step as f64).round() as usize).clamp(1, 1000)]).collect();
    let fps = (100_000.0 / step as f64).round() / 100.0;
    json!({"texture": texture, "hframes": columns, "vframes": rows, "frames": cells, "fps": fps, "loop": again})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aseprite_tags_directions_and_times() {
        let f = |x: usize, ms: usize| json!({"filename": "a", "frame": {"x": x * 16, "y": 0, "w": 16, "h": 16}, "duration": ms});
        let j = json!({"frames": [f(0, 100), f(1, 300), f(2, 100)], "meta": {"app": "https://www.aseprite.org/", "size": {"w": 48, "h": 16},
            "frameTags": [{"name": "walk", "from": 0, "to": 2, "direction": "pingpong"}, {"name": "back", "from": 0, "to": 1, "direction": "reverse"}]}});
        let r = frames(&j, "a.png").unwrap().unwrap();
        assert_eq!(r["walk"], json!({"texture": "a.png", "hframes": 3, "vframes": 1, "frames": [0, 1, 1, 1, 2, 1, 1, 1], "fps": 10.0, "loop": true}));
        assert_eq!(r["back"]["frames"], json!([1, 1, 1, 0]));
        assert!(frames(&json!({"frames": []}), "a.png").is_none());
    }

    #[test]
    fn uneven_sheets_are_refused() {
        let j = json!({"format": "rsmps-spritesheet", "width": 30, "height": 10, "frames": [{"x": 0, "y": 0, "w": 10, "h": 10, "duration": 0.1}, {"x": 12, "y": 0, "w": 9, "h": 10, "duration": 0.1}]});
        assert!(frames(&j, "a.png").unwrap().unwrap_err().contains("even grid"));
    }
}
