//! Cost of mixing 64 voices: `cargo run --release -p mote-audio --example mix_cost`.
use mote_audio::{presets, wav, Audio};
use mote_core::{MemoryAssets, Settings, World};
use std::rc::Rc;
use std::time::Instant;

fn main() {
    let assets = MemoryAssets::new(&[("main.scene", "[Node] A\n")]);
    let noise: Vec<f32> = (0..441_000).map(|i| ((i * 7919 % 1000) as f32 / 1000.0 - 0.5) * 0.05).collect();
    assets.0.borrow_mut().insert("a.wav".into(), wav(&noise, &noise, 44_100).into());
    let mut w = World::new(Settings::default(), Rc::new(assets));
    w.add_module(Box::new(Audio::new()));
    w.start().unwrap();
    for (name, v) in presets() {
        let t = Instant::now();
        let s = mote_audio::analyze::render_map(&v).unwrap().0;
        println!("render {name:12} {:5.2} s of sound in {:.2} ms", s[0].len() as f64 / 48e3, t.elapsed().as_secs_f64() * 1e3);
    }
    for (label, pitch) in [("44.1 kHz stereo resampled to 48 kHz", 1.0), ("the same at pitch 1.3", 1.3)] {
        for _ in 0..64 {
            w.call_global("audio.play_once", &["a.wav".into(), (-20).into(), pitch.into()]).unwrap();
        }
        (0..30).for_each(|_| w.step(vec![]));
        w.with_module(|w, a: &mut Audio| {
            a.render_offline(w, 0.1, 48_000);
            let t = Instant::now();
            a.render_offline(w, 5.0, 48_000);
            println!("64 voices, {label}: {:.2} % of one core", t.elapsed().as_secs_f64() / 5.0 * 100.0);
        });
        (0..700).for_each(|_| w.step(vec![]));
    }
    w.with_module(|_, a: &mut Audio| a.attach_output(48_000));
    for _ in 0..64 {
        w.call_global("audio.play_once", &["a.wav".into()]).unwrap();
    }
    let t = Instant::now();
    (0..120).for_each(|_| w.step(vec![]));
    println!("game side with 64 voices: {:.1} us per tick", t.elapsed().as_secs_f64() / 120.0 * 1e6);
}
