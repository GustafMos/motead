//! Writes single plants, trees and stones as `.mesh` files, for scenes that place their own:
//! `cargo run --release -p mote-land --example plants -- <recipe.json> <folder>`

use mote_land::{plants::singles, recipe::Recipe};
use serde_json::json;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [recipe, out] = &a[..] else { return Err("usage: plants <recipe.json> <folder>".into()) };
    let folder = std::path::Path::new(recipe).parent().unwrap_or(std::path::Path::new("."));
    let mut recipe = Recipe::parse(&std::fs::read_to_string(recipe).map_err(|e| format!("{recipe}: {e}"))?)?;
    recipe.load(|f| std::fs::read(folder.join(f)).ok())?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let short = |v: f32| (v as f64 * 1000.0).round() / 1000.0;
    // Files hold colors as people write them.
    let bright = |c: u8| { let c = c as f32 / 255.0; if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } };
    for (name, m) in singles(&recipe) {
        let v = &m.vertices;
        // Modelled ones know how much light comes to each leaf.
        let modelled = v.iter().any(|v| v.uv[0] >= 1024.0);
        let mut file = json!({
            "positions": v.iter().map(|v| v.position.map(short)).collect::<Vec<_>>(),
            "normals": v.iter().map(|v| v.normal.map(short)).collect::<Vec<_>>(),
            "uvs": v.iter().map(|v| v.uv.map(short)).collect::<Vec<_>>(),
            "colors": v.iter().map(|v| [short(bright(v.color[0])), short(bright(v.color[1])), short(bright(v.color[2])), short(v.color[3] as f32 / 255.0)]).collect::<Vec<_>>(),
            "shades": v.iter().map(|v| [if modelled { short(v.shade[0] as f32 / 255.0) } else { 1.0 }, short(v.shade[1] as f32 / 255.0), short(v.shade[2] as f32 / 255.0), short(v.shade[3] as f32 / 255.0)]).collect::<Vec<_>>(),
            "indices": m.indices,
        });
        if !m.chunks.is_empty() {
            file["far"] = m.chunks[0].levels.iter().map(|l| json!({"indices": l.indices, "off": short(l.error)})).collect();
        }
        std::fs::write(format!("{out}/{name}.mesh"), file.to_string()).map_err(|e| e.to_string())?;
        println!("{name}: {} triangles", m.indices.len() / 3);
    }
    Ok(())
}
