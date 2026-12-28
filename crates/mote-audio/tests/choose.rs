#![cfg(all(feature = "device", target_os = "linux"))]
//! Choosing a sound device, and losing it. ALSA's own file devices stand in for a headset. Alone in
//! its file, because the configuration of ALSA holds for a whole process.
use mote_audio::Audio;
use mote_core::{MemoryAssets, Settings, Value, World};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

const DEVICES: &str = r#"
pcm.null { type null }
pcm.speakers { type file; slave.pcm "null"; file "DIR/speakers.raw"; format "raw"; hint { show on; description "Speakers" } }
pcm.headset { type file; slave.pcm "null"; file "DIR/headset.raw"; format "raw"; hint { show on; description "Headset" } }
pcm.!default speakers
"#;

struct Play(World);
impl Play {
    fn call(&mut self, func: &str, args: Vec<Value>) -> Value {
        self.0.call_global(func, &args).unwrap()
    }
    fn run(&mut self, seconds: f64) {
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < end {
            self.0.step(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
/// Has more than silence reached a device since `from`?
fn heard(file: &Path, from: usize) -> bool {
    std::fs::read(file).is_ok_and(|b| b.len() > from && b[from..].iter().any(|x| *x != 0))
}
fn size(file: &Path) -> usize {
    std::fs::metadata(file).map_or(0, |m| m.len() as usize)
}

#[test]
fn a_chosen_device_is_used_and_does_not_have_to_be_there() {
    let dir = std::env::temp_dir().join(format!("mote-devices-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("asound.conf"), DEVICES.replace("DIR", dir.to_str().unwrap())).unwrap();
    std::env::set_var("ALSA_CONFIG_PATH", dir.join("asound.conf"));
    let (speakers, headset) = (dir.join("speakers.raw"), dir.join("headset.raw"));

    let mut w = World::new(Settings::default(), Rc::new(MemoryAssets::new(&[("main.scene", "[Node] A\n  [AudioStreamPlayer] S\n    synth = {\"preset\": \"coin\"}\n    looping = true\n    autoplay = true\n")])));
    w.add_module(Box::new(Audio::new()));
    w.start().unwrap();
    let mut p = Play(w);

    // Chosen before the first sound, as a game does that keeps the choice, and not there.
    p.call("audio.set_device", vec!["alsa:unplugged".into()]);
    p.0.with_module(|_, a: &mut Audio| a.open_device()).unwrap().unwrap();
    p.run(0.6);
    assert!(heard(&speakers, 0), "without the chosen device the system's plays");
    assert_eq!(p.call("audio.get_device", vec![]).as_str(), "alsa:unplugged", "the choice stays");

    // The list comes from the background.
    let start = Instant::now();
    let id = loop {
        let list = p.call("audio.get_devices", vec![]);
        let found = list.as_list().iter().map(|d| d.to_json()).find(|d| d["id"].as_str().unwrap().contains("headset"));
        if let Some(d) = found {
            break d["id"].as_str().unwrap().to_string();
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no headset in {}", list.to_json());
        p.run(0.05);
    };
    p.call("audio.set_device", vec![id.into()]);
    p.run(0.6);
    assert!(heard(&headset, 0), "the chosen device plays");
    let before = size(&speakers);
    p.run(0.3);
    assert_eq!(size(&speakers), before, "and only that one");

    let before = size(&headset);
    p.call("audio.set_device", vec![]);
    p.run(0.6);
    assert!(size(&speakers) > 0 && size(&headset) <= before + 200_000, "back to the system's");

    // Plugged in while the game runs: it is taken by itself.
    p.call("audio.set_device", vec!["alsa:late".into()]);
    p.run(0.3);
    let late = dir.join("late.raw");
    let more = "pcm.late { type file; slave.pcm \"null\"; file \"DIR/late.raw\"; format \"raw\"; hint { show on; description \"Late\" } }\n";
    std::fs::write(dir.join("asound.conf"), (DEVICES.to_string() + more).replace("DIR", dir.to_str().unwrap())).unwrap();
    p.run(8.0);
    assert!(heard(&late, 0), "the chosen device is back and not used");
    let _ = std::fs::remove_dir_all(&dir);
}
