//! This moment drawn in several ways, on this computer: what each takes, and its picture. For ways that are tried out and
//! not used yet.

use crate::play::Session;
use mote_render::{Compared, View, Ways};
use std::path::{Path, PathBuf};

const SECONDS: f64 = 8.0;
const WAYS: [(&str, Ways); 4] = [
    ("as usual", Ways { patches: false, depth_error: 1.0 }),
    ("patches", Ways { patches: true, depth_error: 1.0 }),
    ("light depths", Ways { patches: false, depth_error: 2.0 }),
    ("both", Ways { patches: true, depth_error: 2.0 }),
];

/// Where it is, and the result in a few lines.
pub fn write(dir: &Path, s: &mut Session) -> Result<(PathBuf, String), String> {
    let r = s.renderer.as_mut().ok_or("nothing is drawn")?;
    let text = s.game.text.clone();
    let all = r.compare(&s.game.world, &mut text.borrow_mut(), &View::default(), &WAYS.map(|w| w.1), SECONDS)?;
    let to = dir.join(super::report::stamp());
    let err = |e: std::io::Error| format!("{}: {e}", to.display());
    std::fs::create_dir_all(&to).map_err(err)?;
    let lines = table(&all);
    let set = &s.game.world.settings;
    let mut full = format!("{} {}, {}, {}\n{}\n\n{lines}\n\n", set.name, set.version, r.adapter(), r.driver(), chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    full += "One picture in milliseconds, from the first step until the graphics card was done: the middle of all that were measured.\n\n";
    full += "way\twhole\tprocessor\tcard's own clock\tof it shadows\tof it world\ttriangles\tfor shadows\tcalls\tpixels in 3D\tsamples\tpictures\n";
    for (c, (name, _)) in all.iter().zip(WAYS) {
        let own = c.card.map_or("-\t-\t-".into(), |t| format!("{:.2}\t{:.2}\t{:.2}", t.sum(), t.shadows, t.world));
        let st = &c.stats;
        full += &format!("{name}\t{:.2}\t{:.2}\t{own}\t{}\t{}\t{}\t{}\t{}\t{}\n", c.whole, c.prepared, st.triangles, st.shadow_triangles, st.draw_calls, st.pixels, st.samples, c.pictures);
    }
    std::fs::write(to.join("compared.txt"), full).map_err(err)?;
    let folder = to.clone();
    // Large pictures take a moment to pack.
    std::thread::spawn(move || {
        for (c, (name, _)) in all.iter().zip(WAYS) {
            let file = folder.join(format!("{}.png", name.replace(' ', "-")));
            if let Err(e) = mote_render::encode_png(&c.picture).and_then(|png| std::fs::write(&file, png).map_err(|e| e.to_string())) {
                eprintln!("{}: {e}", file.display());
            }
        }
    });
    Ok((to, lines))
}

fn table(all: &[Compared]) -> String {
    let first = all[0].whole.max(0.001);
    let line = |(c, (name, _)): (&Compared, (&str, Ways))| format!("{name}: {:.1} ms ({:+.0} %), {:.2} million triangles", c.whole, (c.whole / first - 1.0) * 100.0, c.stats.triangles as f64 / 1e6);
    all.iter().zip(WAYS).map(line).collect::<Vec<_>>().join("\n")
}
