#![cfg(feature = "device")]
//! With or without a sound device the game runs. To hear what a device gets on a machine that
//! has none, point ALSA at a file:
//! `pcm.!default { type file; slave.pcm "null"; file "/tmp/out.wav"; format "wav" }`
//! in a file named by `ALSA_CONFIG_PATH`, and set `EXPECT_DEVICE=1`.
use mote_audio::Audio;
use mote_core::{MemoryAssets, Settings, World};
use std::rc::Rc;

#[test]
fn a_missing_device_does_not_stop_the_game() {
    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node] A\n  [AudioStreamPlayer] S\n    synth = {\"preset\": \"coin\"}\n    looping = true\n    autoplay = true\n")])));
    w.add_module(Box::new(Audio::new()));
    w.start().unwrap();
    let opened = w.with_module(|_, a: &mut Audio| a.open_device()).unwrap();
    println!("{opened:?}");
    if std::env::var("EXPECT_DEVICE").is_ok() {
        opened.unwrap();
    }
    for _ in 0..150 {
        w.step(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(w.with_module(|_, a: &mut Audio| a.playing_count()), Some(1));
}
