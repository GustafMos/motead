//! Write a land's heights as a 16-bit picture for other programs, and a .json beside it with its metres:
//! `cargo run --release -p mote-land --example heights -- <recipe.json> <seed> <out.png> [cells] [x z metres]`.

use mote_core::glam::DVec2;
use mote_land::ground::{For, Land};
use mote_land::heights::HeightMap;
use mote_land::recipe::Recipe;
use std::path::Path;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [recipe, seed, out, rest @ ..] = &a[..] else { return Err("usage: heights <recipe.json> <seed> <out.png> [cells] [x z metres]".into()) };
    let number = |s: &String| s.parse::<f64>().map_err(|_| format!("`{s}` is no number"));
    let mut r = Recipe::parse(&std::fs::read_to_string(recipe).map_err(|e| format!("{recipe}: {e}"))?)?;
    let folder = Path::new(recipe).parent().unwrap_or(Path::new("")).to_path_buf();
    r.load(|f| std::fs::read(folder.join(f)).ok())?;
    let l = Land::new(r, number(seed)? as u64);
    let cells = rest.first().map(number).transpose()?.unwrap_or(2048.0).clamp(2.0, 8192.0) as usize;
    let (at, metres) = match rest {
        [_, x, z, m] => (DVec2::new(number(x)?, number(z)?), number(m)?),
        _ => (DVec2::ZERO, l.half() * 2.0),
    };
    let s = l.surface(at - metres / 2.0, metres / (cells - 1) as f64, cells, For::Sight);
    let (png, low, high) = HeightMap { wide: cells, high: cells, metres: s.height }.to_png()?;
    std::fs::write(out, png).map_err(|e| format!("{out}: {e}"))?;
    let about = serde_json::json!({ "metres": metres, "low": low, "high": high, "middle": [at.x, at.y] });
    std::fs::write(Path::new(out).with_extension("json"), format!("{about}\n")).map_err(|e| e.to_string())?;
    println!("{out}: {cells} x {cells} points for {metres} m, black is {low:.1} m, white {high:.1} m");
    Ok(())
}
