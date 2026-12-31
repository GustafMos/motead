//! Play a project without a window, from a list of commands:
//! `cargo run --release -p mote-runtime --example drive -- <project> [scene=x.scene] [size=1600x900] [saves=<folder>] < commands`
//!
//! One command per line; `#` starts a comment.
//!   step 60                      ticks
//!   key W down | key W up | tap Space
//!   mouse 800 450 | press left | release left | click 800 450 [right] | drag 10 10 200 200 [right] | wheel -1
//!   set Node prop 5 | call Node Method [args] | global crowd.count [args]     values are JSON
//!   state Node [Field ...]       properties and script fields
//!   shot out.png [scale]         draws at `size` times scale
//!   check                        save, restore and compare
//!   shaders list.json            add what was drawn so far to a list for `shaders.json`, see docs/PLATFORMS.md
//!   heavy 20                     which meshes the triangles of the last picture went into
//!   ways 1 2                     draw in patches (0 or 1), and `depth_error`, from here on
//!   perf | log | tree

use mote_core::input::InputEvent;
use mote_render::{encode_png, Renderer, View};
use mote_runtime::{Edit, Game, Options, Perf};
use serde_json::Value as Json;
use std::io::BufRead;
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| args.iter().find_map(|a| a.split_once('=').filter(|(n, _)| *n == k).map(|(_, v)| v.to_string()));
    let size = get("size").and_then(|s| s.split_once('x').map(|(w, h)| (w.parse::<u32>().unwrap(), h.parse::<u32>().unwrap()))).unwrap_or((1600, 900));
    let t = Instant::now();
    let mut options = Options { scene: get("scene"), ..Options::default() };
    if let Some(dir) = get("saves") {
        options.store = mote_runtime::Storage(std::rc::Rc::new(mote_runtime::FileStore::new(std::path::PathBuf::from(dir))));
    }
    let mut g = Game::open(args.first().ok_or("usage: drive <project>")?, options)?;
    println!("opened in {:.1} s", t.elapsed().as_secs_f32());
    let mut seen = 0;
    let mut logs = |g: &Game| {
        for l in g.world.log.iter().filter(|l| l.seq > seen) {
            println!("[{:?}] t{} {}", l.level, l.tick, l.message);
        }
        seen = g.world.log.back().map_or(seen, |l| l.seq);
    };
    logs(&g);
    let mut r: Option<(Renderer, (u32, u32))> = None;
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let line = line.trim();
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let w: Vec<&str> = rest.split_whitespace().collect();
        let num = |i: usize| w.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        let button = |i: usize| w.get(i).copied().unwrap_or("left").to_string();
        let to = |x: f32, y: f32| InputEvent::MouseMove { x, y, dx: 0.0, dy: 0.0 };
        let press = |button: String, pressed| InputEvent::MouseButton { button, pressed };
        let json = |skip: usize| {
            let mut s = rest;
            for _ in 0..skip {
                s = s.trim_start().split_once(' ').map_or("", |(_, r)| r);
            }
            if s.trim().is_empty() { Ok(vec![]) } else { serde_json::from_str::<Vec<Json>>(&format!("[{s}]")).map_err(|e| format!("{line}: {e}")) }
        };
        let edit = |g: &mut Game, e: Edit| println!("{line} -> {}", g.edit(e).map_or_else(|e| format!("ERROR {e}"), |v| v.to_string()));
        // A mistake in one line must not end a game that somebody has played for an hour.
        let done: Result<(), String> = (|| {
            match cmd {
                "" => {}
                c if c.starts_with('#') => {}
                "step" => {
                    let t = Instant::now();
                    for _ in 0..num(0) as u64 {
                        g.step(vec![]);
                    }
                    println!("tick {} ({:.1} s)", g.world.tick, t.elapsed().as_secs_f32());
                }
                "key" => g.step(vec![InputEvent::Key { key: w[0].into(), pressed: w[1] == "down" }]),
                "tap" => {
                    g.step(vec![InputEvent::Key { key: w[0].into(), pressed: true }]);
                    g.step(vec![InputEvent::Key { key: w[0].into(), pressed: false }]);
                }
                "mouse" => g.step(vec![to(num(0), num(1))]),
                "press" => g.step(vec![press(button(0), true)]),
                "release" => g.step(vec![press(button(0), false)]),
                "click" => {
                    g.step(vec![to(num(0), num(1))]);
                    g.step(vec![press(button(2), true)]);
                    g.step(vec![press(button(2), false)]);
                }
                "drag" => {
                    g.step(vec![to(num(0), num(1))]);
                    g.step(vec![press(button(4), true)]);
                    for i in 1..=8 {
                        let k = i as f32 / 8.0;
                        g.step(vec![to(num(0) + (num(2) - num(0)) * k, num(1) + (num(3) - num(1)) * k)]);
                    }
                    g.step(vec![press(button(4), false)]);
                }
                "wheel" => g.step(vec![InputEvent::Wheel { dx: 0.0, dy: num(0) }]),
                "set" => edit(&mut g, Edit::Set { node: w[0].into(), prop: w[1].into(), value: json(2)?.pop().unwrap_or(Json::Null) }),
                "call" => edit(&mut g, Edit::Call { node: w[0].into(), method: w[1].into(), args: json(2)? }),
                "global" => edit(&mut g, Edit::Global { func: w[0].into(), args: json(1)? }),
                "state" => {
                    let id = mote_runtime::resolve(&g.world, w[0])?;
                    let s = g.world.host().map(|h| h.state(&g.world, id)).unwrap_or_default();
                    for (k, v) in s.iter().filter(|(k, _)| w.len() == 1 || w[1..].contains(&k.as_str())) {
                        println!("  {k} = {}", v.to_json());
                    }
                    for k in &w[1..] {
                        if let Some(v) = g.world.get(id, k) {
                            println!("  {k} = {}", v.to_json());
                        }
                    }
                }
                "shot" => {
                    let k = if w.len() > 1 { num(1) } else { 1.0 };
                    let px = ((size.0 as f32 * k) as u32, (size.1 as f32 * k) as u32);
                    if r.as_ref().is_none_or(|(_, s)| *s != px) {
                        r = Some((Renderer::new_headless(px.0, px.1)?, px));
                    }
                    let r = &mut r.as_mut().unwrap().0;
                    r.after_tick(&g.world);
                    r.after_tick(&g.world);
                    let t = Instant::now();
                    g.draw(r, &View::default(), |_| vec![])?;
                    let cpu = t.elapsed().as_secs_f32() * 1000.0;
                    std::fs::write(w[0], encode_png(&r.capture()?)?).map_err(|e| e.to_string())?;
                    println!("{} ({cpu:.1} ms cpu, {:.0} ms with pixels, {:.0} MB) {:?}", w[0], t.elapsed().as_secs_f32() * 1000.0, r.memory().unwrap_or(0.0), r.stats());
                }
                "ways" => {
                    let Some((r, _)) = &mut r else { return Err("ways: use shot first".into()) };
                    r.ways = Some(mote_render::Ways { patches: num(0) != 0.0, depth_error: num(1).max(1.0) });
                }
                "compare" => {
                    let Some((r, _)) = &mut r else { return Err("compare: use shot first".into()) };
                    let ways = [(false, 1.0), (true, 1.0), (false, 2.0), (true, 2.0)].map(|(patches, depth_error)| mote_render::Ways { patches, depth_error });
                    for c in r.compare(&g.world, &mut g.text.borrow_mut(), &Default::default(), &ways, num(0) as f64)? {
                        println!("{:?}: {:.1} ms, {:.1} of them the processor, {} triangles, {} calls, {} pictures", c.ways, c.whole, c.prepared, c.stats.triangles, c.stats.draw_calls, c.pictures);
                    }
                }
                "check" => {
                    let (a, t) = (g.world.state_hash(), Instant::now());
                    let s = g.world.save_snapshot();
                    let saved = t.elapsed();
                    g.world.load_snapshot(&s)?;
                    println!("snapshot {} KB, saved in {:.1} ms, restored in {:.1} ms, equal: {}", s.len() / 1024, saved.as_secs_f32() * 1e3, (t.elapsed() - saved).as_secs_f32() * 1e3, g.world.state_hash() == a);
                }
                "shaders" => {
                    let Some((r, _)) = &r else { return Err("shaders: nothing was drawn yet, use shot first".into()) };
                    let old = std::fs::read(w.first().copied().unwrap_or("shaders.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
                    let mut all: Vec<mote_render::Recipe> = old.unwrap_or_default();
                    let had = all.len();
                    all.extend(r.recipes());
                    all.sort_unstable();
                    all.dedup();
                    let text = serde_json::to_string(&all).map_err(|e| e.to_string())?;
                    std::fs::write(w.first().copied().unwrap_or("shaders.json"), text).map_err(|e| e.to_string())?;
                    println!("{} shaders, {} new", all.len(), all.len() - had);
                }
                "perf" => println!("tick {} draw {} snapshot {}", Perf::summary(&g.perf.tick), Perf::summary(&g.perf.draw), Perf::summary(&g.perf.snapshot)),
                "heavy" => {
                    let Some((r, _)) = &r else { return Err("heavy: nothing was drawn yet, use shot first".into()) };
                    for h in r.heavy().iter().take(if w.is_empty() { 20 } else { num(0) as usize }) {
                        println!("{:>9} + {:>9} shadow, {:>5} copies of {:>7}  {}", h.triangles, h.shadow_triangles, h.copies, h.whole, g.world.path_of(h.node));
                    }
                }
                "tree" => {
                    for id in g.world.subtree(g.world.scene_root()) {
                        println!("{} {}", g.world.path_of(id), mote_core::registry::registry().get(g.world.node(id).ty).name());
                    }
                }
                "log" => {}
                _ => return Err("unknown command".into()),
            }
            Ok(())
        })();
        if let Err(e) = done {
            println!("ERROR {line}: {e}");
        }
        logs(&g);
    }
    Ok(())
}
