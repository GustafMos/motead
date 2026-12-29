use mote_audio::analyze::{analyze_map, pitch_at, render_file, render_map};
use mote_audio::*;
use mote_core::world::Level;
use mote_core::*;
use serde_json::json;
use std::rc::Rc;

const RATE: u32 = 48_000;

fn sine(hz: f64, seconds: f64, gain: f64) -> Vec<f32> {
    (0..(seconds * RATE as f64).round() as usize).map(|i| (gain * (std::f64::consts::TAU * hz * i as f64 / RATE as f64).sin()) as f32).collect()
}

/// A world with the scene and with test sounds: `tone.*` 440 Hz 1.5 s at 44.1 kHz, `loop.wav`
/// 400 Hz for exactly 0.5 s, `short.wav` 0.1 s, `long.wav` 10 s.
fn world_with(scene: &str, settings: &str) -> World {
    let assets = MemoryAssets::new(&[("main.scene", scene)]);
    {
        let mut m = assets.0.borrow_mut();
        m.insert("tone.ogg".into(), include_bytes!("data/tone.ogg")[..].into());
        m.insert("tone.mp3".into(), include_bytes!("data/tone.mp3")[..].into());
        m.insert("tone.flac".into(), include_bytes!("data/tone.flac")[..].into());
        for (name, hz, len, gain) in [("loop.wav", 400.0, 0.5, 0.5), ("short.wav", 400.0, 0.1, 0.5), ("long.wav", 400.0, 10.0, 0.5), ("loud.wav", 400.0, 10.0, 1.0)] {
            let s = sine(hz, len, gain);
            m.insert(name.into(), wav(&s, &s, RATE).into());
        }
        m.insert("broken.ogg".into(), b"OggS not really"[..].into());
    }
    let mut w = World::new(Settings::parse(settings).unwrap(), Rc::new(assets));
    w.add_module(Box::new(Audio::new()));
    w.start().unwrap();
    w
}
fn world(scene: &str) -> World {
    world_with(scene, "")
}
fn audio<R>(w: &mut World, f: impl FnOnce(&mut Audio) -> R) -> R {
    w.with_module(|_, a: &mut Audio| f(a)).unwrap()
}
fn at(w: &World, p: &str) -> NodeId {
    w.find(w.scene_root(), p).unwrap_or_else(|| panic!("{p}"))
}
fn run(w: &mut World, ticks: usize) {
    (0..ticks).for_each(|_| w.step(vec![]));
}
fn get(w: &World, p: &str, name: &str) -> Value {
    w.get(at(w, p), name).unwrap()
}
fn finished(w: &World) -> Vec<(u64, String)> {
    w.events.iter().filter(|e| e.detail == "finished").map(|e| (e.tick, e.node.clone())).collect()
}
fn errors(w: &World) -> String {
    w.log.iter().filter(|l| l.level == Level::Error).map(|l| l.message.clone() + "\n").collect()
}
fn call(w: &mut World, p: &str, m: &str, a: &[Value]) {
    let id = at(w, p);
    w.call(id, m, a).unwrap();
}
/// What the monitor heard in the last ticks (left channel).
fn heard(w: &mut World, ticks: usize) -> Vec<f32> {
    audio(w, |a| a.recent_audio(ticks as f64 / 60.0)).0
}
fn peak(s: &[f32]) -> f32 {
    s.iter().fold(0.0, |m, x| m.max(x.abs()))
}
fn max_step(s: &[f32]) -> f32 {
    s.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
}
/// Largest second difference. For a sine it is small, for any click large.
fn roughness(s: &[f32]) -> f32 {
    s.windows(3).fold(0.0, |m, w| m.max((w[2] - 2.0 * w[1] + w[0]).abs()))
}
/// Amplitude of one frequency.
fn level_at(s: &[f32], hz: f64) -> f64 {
    let n = s.len() as f64;
    let (mut a, mut b, mut sum) = (0.0, 0.0, 0.0);
    for (i, x) in s.iter().enumerate() {
        let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
        let p = std::f64::consts::TAU * hz * i as f64 / RATE as f64;
        a += *x as f64 * hann * p.cos();
        b += *x as f64 * hann * p.sin();
        sum += hann;
    }
    2.0 * (a * a + b * b).sqrt() / sum
}

#[test]
fn files_have_exact_lengths_and_the_right_sound() {
    let w = world("[Node] A\n");
    for f in ["tone.ogg", "tone.mp3", "tone.flac"] {
        let (s, rate) = render_file(&w, f).unwrap();
        assert_eq!((rate, s[0].len()), (44_100, 66_150), "{f}");
        let hz = pitch_at(&s[0], 30_000, rate).unwrap();
        assert!((hz - 440.0).abs() < 1.0, "{f}: {hz}");
        // Sound up to the very end, so nothing was cut or padded.
        assert!(peak(&s[0][66_000..]) > 0.15, "{f}: {}", peak(&s[0][66_000..]));
    }
    assert!(render_file(&w, "broken.ogg").unwrap_err().contains("broken.ogg"));
    assert!(render_file(&w, "tone.og").unwrap_err().contains("Did you mean `tone.ogg`?"));
}

#[test]
fn playing_follows_ticks() {
    let mut w = world("[Node] A\n  [AudioStreamPlayer] S\n    stream = \"short.wav\"\n  [AudioStreamPlayer] Auto\n    stream = \"loop.wav\"\n    pitch_scale = 2\n    autoplay = true\n");
    run(&mut w, 10);
    assert_eq!(get(&w, "Auto", "playing"), true.into());
    call(&mut w, "S", "play", &[]);
    assert_eq!(get(&w, "S", "playing"), true.into());
    // 0.1 s is 6 ticks; the first tick after `play` is the start.
    run(&mut w, 4);
    assert!((get(&w, "S", "playback_position").as_f64() - 0.05).abs() < 1e-6);
    run(&mut w, 2);
    assert_eq!(get(&w, "S", "playing"), true.into());
    run(&mut w, 1);
    assert_eq!(get(&w, "S", "playing"), false.into());
    run(&mut w, 10);
    let f = finished(&w);
    assert_eq!(f, vec![(16, "/root/A/Auto".into()), (17, "/root/A/S".into())], "0.5 s at double speed is 15 ticks");

    // Stopping emits nothing; a set property works like a call.
    call(&mut w, "S", "play", &[0.05.into()]);
    call(&mut w, "S", "stop", &[]);
    let s = at(&w, "S");
    w.set(s, "playing", true.into()).unwrap();
    run(&mut w, 1);
    assert_eq!(audio(&mut w, |a| a.playing_count()), 1);
    w.set(s, "playing", false.into()).unwrap();
    run(&mut w, 20);
    assert_eq!(finished(&w).len(), 2);
    call(&mut w, "S", "seek", &[0.05.into()]);
    run(&mut w, 4);
    assert_eq!(finished(&w).len(), 3);
    assert_eq!(errors(&w), "");
}

#[test]
fn polyphony_loop_pause_and_freeing() {
    let mut w = world("[Node] A\n  [AudioStreamPlayer] S\n    stream = \"loop.wav\"\n    max_polyphony = 2\n  [AudioStreamPlayer] L\n    stream = \"loop.wav\"\n    looping = true\n  [Node] Menu\n    process_mode = \"always\"\n    [AudioStreamPlayer] M\n      stream = \"loop.wav\"\n");
    for _ in 0..3 {
        call(&mut w, "S", "play", &[]);
        run(&mut w, 5);
    }
    assert_eq!(audio(&mut w, |a| a.playing_count()), 2);
    run(&mut w, 60);
    assert_eq!(finished(&w).len(), 1, "once, after the last of the overlapping sounds");

    call(&mut w, "L", "play", &[]);
    call(&mut w, "Menu/M", "play", &[]);
    run(&mut w, 16);
    w.paused = true;
    run(&mut w, 60);
    assert!((get(&w, "L", "playback_position").as_f64() - 0.25).abs() < 1e-6);
    assert_eq!(finished(&w).last().unwrap().1, "/root/A/Menu/M", "plays in a paused game");
    w.paused = false;
    run(&mut w, 60);
    assert!((get(&w, "L", "playback_position").as_f64() - 0.25).abs() < 1e-6, "two loops later");
    let l = at(&w, "L");
    w.set(l, "stream_paused", true.into()).unwrap();
    run(&mut w, 7);
    assert!((get(&w, "L", "playback_position").as_f64() - 0.25).abs() < 1e-6);
    w.set(l, "stream_paused", false.into()).unwrap();

    // A freed looping player goes quiet at once, a one-shot rings out.
    audio(&mut w, |a| a.set_monitor(1.0));
    call(&mut w, "S", "play", &[]);
    run(&mut w, 2);
    w.queue_free(at(&w, "S"));
    run(&mut w, 25);
    assert!(audio(&mut w, |a| a.playing_count()) == 2 && peak(&heard(&mut w, 1)) > 0.4);
    w.queue_free(l);
    run(&mut w, 20);
    assert_eq!(audio(&mut w, |a| a.playing_count()), 0);
    assert_eq!(peak(&heard(&mut w, 1)), 0.0);
}

const BUSY: &str = r#"
[Node2D] A
  [Camera2D] Cam
  [AudioStreamPlayer] Music
    music = {"tempo": 140, "instruments": {"b": {"preset": "bass"}, "k": {"preset": "kick"}}, "patterns": {"a": {"b": "C2 - . E2 G2 - C3? .", "k": "x . . ."}}}
    looping = true
    autoplay = true
    bus = "Music"
  [AudioStreamPlayer2D] Fx
    position = [200, 0]
    synth = {"preset": "coin"}
    max_polyphony = 3
    bus = "SFX"
  [Timer] T
    wait_time = 0.2
    autostart = true
    on timeout -> ../Fx.play
"#;

#[test]
fn state_is_the_same_with_and_without_a_mixer_and_after_a_rewind() {
    let mut silent = world(BUSY);
    let mut loud = world(BUSY);
    audio(&mut loud, |a| {
        a.set_monitor(5.0);
        a.attach_output(44_100);
    });
    let drive = |w: &mut World, from: usize, to: usize| -> Vec<u64> {
        (from..to)
            .map(|i| {
                if i == 70 {
                    w.call_global("audio.play_once", &["laser".into(), (-6).into()]).unwrap();
                    w.call_global("audio.fade_bus", &["Music".into(), (-20).into(), 0.5.into()]).unwrap();
                }
                if i == 90 {
                    w.queue_free(at(w, "Fx"));
                }
                w.step(vec![]);
                w.state_hash()
            })
            .collect()
    };
    let a = drive(&mut silent, 0, 160);
    let mut b = drive(&mut loud, 0, 80);
    let snap = loud.save_snapshot();
    b.extend(drive(&mut loud, 80, 160));
    assert_eq!(a, b);
    let first = heard(&mut loud, 80);
    loud.load_snapshot(&snap).unwrap();
    assert_eq!(drive(&mut loud, 80, 160), a[80..]);
    // The mixer follows: the same sound again, apart from the crossing right after the jump.
    let again = heard(&mut loud, 80);
    let diff = first[1600..].iter().zip(&again[1600..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(peak(&again) > 0.1 && diff < 0.002, "{diff}");
    assert_eq!(errors(&loud), "");

    // A world that never ran takes over the snapshot, sounds included.
    let mut other = world(BUSY);
    audio(&mut other, |a| a.set_monitor(5.0));
    other.load_snapshot(&snap).unwrap();
    assert_eq!(drive(&mut other, 80, 160), a[80..]);
    let other = heard(&mut other, 80);
    let diff = first[1600..].iter().zip(&other[1600..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(diff < 0.002, "{diff}");
}

#[test]
fn loops_are_sample_accurate_and_nothing_clicks() {
    let mut w = world("[Node] A\n  [AudioStreamPlayer] S\n    stream = \"loop.wav\"\n    looping = true\n");
    audio(&mut w, |a| a.set_monitor(10.0));
    call(&mut w, "S", "play", &[]);
    run(&mut w, 240);
    let s = heard(&mut w, 240);
    // 400 Hz for 0.5 s is 200 whole periods, so a perfect loop is one endless sine.
    let begin = s.iter().position(|x| x.abs() > 1e-4).unwrap();
    let ideal = sine(400.0, 4.0, 0.5);
    let shift = (0..240).min_by_key(|k| (s[begin + 1000..begin + 3000].iter().zip(&ideal[*k..]).map(|(a, b)| (a - b).abs()).sum::<f32>() * 1e3) as i64).unwrap();
    let error = s[begin + 1000..190_000].iter().zip(&ideal[shift..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(error < 1e-3, "{error}");

    let calm = roughness(&sine(520.0, 0.1, 0.5));
    let quiet = |w: &mut World, what: &str| {
        run(w, 20);
        let r = roughness(&heard(w, 22));
        assert!(r < calm * 2.5, "{what}: {r} against {calm}");
    };
    let id = at(&w, "S");
    w.set(id, "volume_db", (-30).into()).unwrap();
    quiet(&mut w, "volume down");
    w.set(id, "volume_db", 0.into()).unwrap();
    quiet(&mut w, "volume up");
    w.set(id, "pitch_scale", 1.3.into()).unwrap();
    quiet(&mut w, "pitch");
    w.paused = true;
    quiet(&mut w, "pause");
    assert_eq!(peak(&heard(&mut w, 2)), 0.0);
    w.paused = false;
    quiet(&mut w, "resume");
    call(&mut w, "S", "seek", &[0.123.into()]);
    quiet(&mut w, "seek");
    call(&mut w, "S", "play", &[0.3112.into()]);
    quiet(&mut w, "restart");
    w.call_global("audio.set_bus_mute", &["Master".into()]).unwrap();
    quiet(&mut w, "mute");
    w.call_global("audio.set_bus_mute", &["Master".into(), false.into()]).unwrap();
    quiet(&mut w, "unmute");
    call(&mut w, "S", "stop", &[]);
    quiet(&mut w, "stop");
    assert_eq!(peak(&heard(&mut w, 2)), 0.0);
    call(&mut w, "S", "play", &[]);
    run(&mut w, 10);
    call(&mut w, "S", "stop", &[0.5.into()]);
    run(&mut w, 15);
    let half = peak(&heard(&mut w, 2));
    assert!(half > 0.15 && half < 0.35, "half way through the fade: {half}");
    run(&mut w, 20);
    assert_eq!(peak(&heard(&mut w, 2)), 0.0);
}

#[test]
fn pitch_and_sample_rates_give_the_right_frequency() {
    let mut w = world("[Node] A\n  [AudioStreamPlayer] S\n    stream = \"tone.flac\"\n");
    for (pitch, hz) in [(1.0, 440.0), (1.5, 660.0), (0.5, 220.0), (3.7, 1628.0)] {
        let id = at(&w, "S");
        w.set(id, "pitch_scale", pitch.into()).unwrap();
        call(&mut w, "S", "play", &[]);
        let (s, _) = audio_offline(&mut w, 0.35, 48_000);
        let s = &s[2000..16_000];
        let main = level_at(s, hz);
        assert!((main - level_at(s, hz + 0.5)).abs() < main * 0.1 && main > 0.2, "{pitch}: {main}");
        // Everything else together stays 60 dB below.
        let p = |i: usize| std::f64::consts::TAU * hz * i as f64 / RATE as f64;
        let (a, b) = s.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, x)| (a + *x as f64 * p(i).cos(), b + *x as f64 * p(i).sin()));
        let (a, b) = (a * 2.0 / s.len() as f64, b * 2.0 / s.len() as f64);
        let rest = s.iter().enumerate().map(|(i, x)| (*x as f64 - a * p(i).cos() - b * p(i).sin()).powi(2)).sum::<f64>() / s.len() as f64;
        assert!(rest.sqrt() < main * 0.003, "{pitch}: {}", rest.sqrt() / main);
    }
}
fn audio_offline(w: &mut World, seconds: f64, rate: u32) -> (Vec<f32>, Vec<f32>) {
    w.with_module(|w, a: &mut Audio| a.render_offline(w, seconds, rate)).unwrap()
}

#[test]
fn buses_route_and_filter() {
    let toml = "[audio.buses.SFX]\nsend = \"World\"\nvolume_db = -6\n[audio.buses.World]\nvolume_db = -6\n[audio.buses.Bad]\nsend = \"Wrld\"\n[audio.buses.P]\nsend = \"Q\"\n[audio.buses.Q]\nsend = \"P\"\n";
    let mut w = world_with("[Node] A\n  [AudioStreamPlayer] S\n    stream = \"loop.wav\"\n    looping = true\n    autoplay = true\n    bus = \"SFX\"\n", toml);
    audio(&mut w, |a| a.set_monitor(2.0));
    let level = |w: &mut World, ticks: usize| {
        run(w, ticks);
        peak(&heard(w, 3))
    };
    #[track_caller]
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "{a} should be {b}");
    }
    near(level(&mut w, 10), 0.5 * 0.2512);
    let e = errors(&w);
    assert!(e.contains("Did you mean `World`?") && e.contains("loop of sends"), "{e}");
    let set = |w: &mut World, f: &str, a: &[Value]| w.call_global(f, a).unwrap();
    set(&mut w, "audio.set_bus_volume", &["World".into(), 0.into()]);
    near(level(&mut w, 10), 0.5 * 0.5012);
    set(&mut w, "audio.set_bus_low_pass", &["World".into(), 100.into()]);
    // Two poles, two octaves above the corner: about -24 dB.
    near(level(&mut w, 20), 0.5 * 0.5012 / 16.0);
    set(&mut w, "audio.set_bus_low_pass", &["World".into(), 0.into()]);
    set(&mut w, "audio.fade_bus", &["Master".into(), (-80).into(), 1.into()]);
    near(level(&mut w, 30), 0.5 * 0.5012 * 0.52);
    assert!((set(&mut w, "audio.get_bus_volume", &["Master".into()]).as_f64() + 6.02).abs() < 0.1);
    near(level(&mut w, 40), 0.0);
    set(&mut w, "audio.set_bus_volume", &["Master".into(), 0.into()]);
    set(&mut w, "audio.set_bus_reverb", &["SFX".into(), 0.5.into()]);
    let e = w.call_global("audio.set_room", &[100.into(), 5500.into(), 0.into(), 0.into()]).unwrap_err();
    assert!(e.contains("between"), "{e}");
    run(&mut w, 60);
    call(&mut w, "S", "stop", &[]);
    let tail = level(&mut w, 10);
    assert!(tail > 0.01 && tail < 0.3, "{tail}");
    assert_eq!(level(&mut w, 300), 0.0);
    let e = w.call_global("audio.set_bus_volume", &["Sfx".into(), 0.into()]).unwrap_err();
    assert!(e.contains("Did you mean `SFX`?"), "{e}");
}

#[test]
fn limiter_holds_the_ceiling() {
    let mut w = world("[Node] A\n  [AudioStreamPlayer] S\n    stream = \"loud.wav\"\n    max_polyphony = 8\n    volume_db = 6\n");
    audio(&mut w, |a| a.set_monitor(5.0));
    for _ in 0..8 {
        call(&mut w, "S", "play", &[]);
        run(&mut w, 3); // 20 periods, so the waves add up.
    }
    let s = heard(&mut w, 40);
    assert!(peak(&s) <= 0.9661 && peak(&s) > 0.9, "{}", peak(&s));
    let d = audio(&mut w, |a| a.describe_recent(60));
    assert!(d["output"]["peak_before_limiter_db"].as_f64().unwrap() > 12.0, "{d}");
    assert!(d["warnings"][0].as_str().unwrap().contains("too loud"), "{d}");
}

#[test]
fn positions_pan_and_fade() {
    let mut w = world("[Node2D] A\n  [Camera2D] Cam\n    position = [1000, 0]\n  [AudioStreamPlayer2D] S\n    stream = \"loop.wav\"\n    looping = true\n    autoplay = true\n    max_distance = 1000\n");
    audio(&mut w, |a| a.set_monitor(1.0));
    let hear = |w: &mut World, prop: &str, v: Value| {
        let id = at(w, "S");
        w.set(id, prop, v).unwrap();
        run(w, 6);
        let (l, r) = audio(w, |a| a.recent_audio(0.04));
        (peak(&l), peak(&r))
    };
    let (l, r) = hear(&mut w, "position", glam::Vec2::new(1000.0, 0.0).into());
    assert!((l - 0.5).abs() < 0.01 && (r - 0.5).abs() < 0.01, "{l} {r}");
    let (l, r) = hear(&mut w, "position", glam::Vec2::new(1500.0, 0.0).into());
    assert!(r > l * 2.0 && l > 0.0, "{l} {r}");
    let (l, r) = hear(&mut w, "position", glam::Vec2::new(600.0, 0.0).into());
    assert!(l > r * 1.8 && r > 0.0, "{l} {r}");
    assert_eq!(hear(&mut w, "position", glam::Vec2::new(-10.0, 0.0).into()), (0.0, 0.0));

    // Looking along +x, so +z is on the right.
    let mut w = world("[Node3D] A\n  [Camera3D] Cam\n    rotation_degrees = [0, -90, 0]\n    position = [0, 2, 0]\n  [AudioStreamPlayer3D] S\n    stream = \"loop.wav\"\n    looping = true\n    autoplay = true\n");
    audio(&mut w, |a| a.set_monitor(1.0));
    let v = |x: f32, y: f32, z: f32| Value::from(glam::Vec3::new(x, y, z));
    let (l, r) = hear(&mut w, "position", v(4.0, 2.0, 0.0));
    assert!((l - 0.5).abs() < 0.01 && (l - r).abs() < 0.01, "{l} {r}");
    let (l, r) = hear(&mut w, "position", v(0.0, 2.0, 5.0));
    assert!(r > l * 3.0, "{l} {r}");
    let far = hear(&mut w, "position", v(10.0, 2.0, 0.0));
    assert!((far.0 - 0.25).abs() < 0.01, "half at twice the unit size: {far:?}");
    let back = hear(&mut w, "position", v(-10.0, 2.0, 0.0));
    assert!(back.0 < far.0 * 0.9, "{back:?}");
    assert_eq!(hear(&mut w, "position", v(61.0, 2.0, 0.0)), (0.0, 0.0));

    // Coming closer at 34.3 m/s raises the pitch by a ninth.
    let id = at(&w, "S");
    w.set(id, "doppler", 1.into()).unwrap();
    for i in 0..60 {
        w.set(id, "position", v(50.0 - i as f32 * 34.3 / 60.0, 2.0, 0.0)).unwrap();
        run(&mut w, 1);
    }
    let hz = pitch_at(&heard(&mut w, 20), 4000, RATE).unwrap();
    assert!((hz - 400.0 / 0.9).abs() < 2.0, "{hz}");
}

#[test]
fn a_steady_synth_loops_without_a_gap() {
    let mut w = world("[Node] A\n  [AudioStreamPlayer] S\n    synth = {\"preset\": \"engine\"}\n    looping = true\n    autoplay = true\n");
    audio(&mut w, |a| a.set_monitor(10.0));
    run(&mut w, 300);
    let s = &heard(&mut w, 300)[9600..];
    let rms: Vec<f32> = s.chunks(2400).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let mean = rms.iter().sum::<f32>() / rms.len() as f32;
    assert!(rms.iter().all(|r| *r > mean * 0.6), "{rms:?}");
}

fn map(j: serde_json::Value) -> Value {
    Value::from_json(&j)
}

#[test]
fn synth_is_in_tune_and_clean() {
    for wave in ["sine", "square", "saw", "triangle"] {
        for hz in [110.0, 987.0, 3111.0] {
            let (s, _) = render_map(&map(json!({"wave": wave, "freq": hz, "hold": 0.5, "decay": 0.01}))).unwrap();
            let s = &s[0][2000..22_000];
            let got = pitch_at(s, 5000, RATE).unwrap();
            assert!((got / hz - 1.0).abs() < 0.004, "{wave} {hz}: {got}");
            // Folded overtones would lie between the true ones.
            let main = level_at(s, hz);
            let worst = (1..40).map(|k| hz * (k as f64 + 0.5)).filter(|f| *f < 20_000.0).map(|f| level_at(s, f)).fold(0.0, f64::max);
            let spurious = 20.0 * (worst / main).log10();
            assert!(spurious < -60.0, "{wave} {hz}: {spurious} dB");
        }
    }
    let kick = analyze_map(&map(json!({"wave": "sine", "freq": 400, "freq_end": 100, "freq_time": 0.2, "hold": 0.5}))).unwrap();
    let p = kick["pitch"].as_array().unwrap();
    assert!((p.last().unwrap()[1].as_f64().unwrap() - 100.0).abs() < 2.0, "{kick}");
    let arp = analyze_map(&map(json!({"wave": "square", "freq": 440, "arp": [1, 2], "arp_time": 0.2, "hold": 0.4, "decay": 0.02}))).unwrap();
    let p = arp["pitch"].as_array().unwrap();
    assert!(p[0][2] == "A4" && p[p.len() - 2][2] == "A5", "{arp}");
    assert_eq!(arp["duration"], 0.425);
    let e = |j| render_map(&map(j)).unwrap_err();
    assert!(e(json!({"preset": "coim"})).contains("Did you mean `coin`?"));
    assert!(e(json!({"wave": "sinus"})).contains("sine, square"));
    assert!(e(json!({"layers": [{"freqq": 1}]})).contains("layers[0]"));
    assert!(e(json!({"decay": 100})).contains("between"));
}

#[test]
fn presets_are_listed_and_balanced() {
    let doc = resources::resource_def("synth").unwrap().fields[0].doc;
    for (name, v) in presets() {
        assert!(doc.contains(&format!(" {name}")), "{name} is missing in the schema text");
        let a = analyze_map(&v).unwrap();
        let (peak, loud) = (a["peak_db"].as_f64().unwrap(), a["loudness_lufs"].as_f64().unwrap());
        println!("{name:12} {:6} s  peak {peak:6}  loud {loud:6}  bright {:6} noisy {} {}", a["duration"], a["brightness_hz"], a["noisiness"], a["notes"]);
        assert!((-20.0..=-2.0).contains(&peak), "{name}: peak {peak}");
        assert!((-36.0..=-9.0).contains(&loud), "{name}: loudness {loud}");
        assert!(a["notes"].as_array().unwrap().iter().all(|n| !n.as_str().unwrap().contains("click") && !n.as_str().unwrap().contains("late")), "{name}: {}", a["notes"]);
    }
}

#[test]
fn songs_have_exact_length_and_loop_with_ringing_notes() {
    let song = json!({"tempo": 120, "steps": 2, "volume": 0.8, "instruments": {"p": {"preset": "bell", "decay": 0.9, "volume": 0.5}, "b": {"preset": "bass"}},
        "patterns": {"intro": {"p": "C5 . . ."}, "a": {"p": "A4+E5 . . C5!", "b": "A2 - | - ."}}, "order": ["intro", "a", "a"], "loop_from": 1});
    let mut w = world("[Node] A\n  [AudioStreamPlayer] S\n    looping = true\n    volume_db = -6\n");
    let id = at(&w, "S");
    w.set(id, "music", map(song.clone())).unwrap();
    audio(&mut w, |a| a.set_monitor(20.0));
    call(&mut w, "S", "play", &[]);
    // Intro 1 s, loop part 2 s.
    run(&mut w, 181);
    assert!((get(&w, "S", "playback_position").as_f64() - 1.0).abs() < 1e-6);
    run(&mut w, 239);
    let s = heard(&mut w, 420);
    assert!(peak(&s) > 0.1);
    // The second and third time through are equal, and the ringing C5 crosses the border.
    let (a, b) = (&s[3 * 48_000 + 100..5 * 48_000], &s[5 * 48_000 + 100..7 * 48_000 - 100]);
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4));
    let border = 3 * 48_000;
    let attack = max_step(&s[48_000 - 200..48_000 + 200]);
    assert!(max_step(&s[border - 200..border + 200]) < attack * 1.3);
    let first = level_at(&s[48_000 + 2000..48_000 + 12_000], 523.25);
    let second = level_at(&s[border + 2000..border + 12_000], 523.25);
    assert!(second > first * 1.2, "louder C5 still rings: {first} {second}");
    let e = |f: &str, v: serde_json::Value| {
        let mut s = song.clone();
        s[f] = v;
        render_map(&map(s)).unwrap_err()
    };
    assert!(e("order", json!(["a", "b"])).contains("no pattern `b`"));
    assert!(e("patterns", json!({"a": {"p": "C4 H2"}})).contains("music.patterns.a.p: step 2: `H2` is not a note"));
    assert!(e("patterns", json!({"a": {"q": "C4"}})).contains("no instrument `q`"));
}

#[test]
fn mistakes_are_reported_once_and_the_ears_describe() {
    let mut w = world("[Node2D] A\n  [AudioStreamPlayer] Gone\n    stream = \"tone.og.ogg\"\n    autoplay = true\n  [AudioStreamPlayer] Empty\n  [AudioStreamPlayer] Bus\n    synth = {\"preset\": \"coin\"}\n    bus = \"Musik\"\n  [AudioStreamPlayer2D] Far\n    position = [9999, 0]\n    synth = {\"preset\": \"coin\"}\n");
    run(&mut w, 3);
    let e = errors(&w);
    assert!(e.contains("not found") && e.contains("Did you mean `tone.ogg`?"), "{e}");
    let id = at(&w, "Empty");
    assert!(w.call(id, "play", &[]).unwrap_err().contains("nothing to play"));
    let id = at(&w, "Bus");
    assert!(w.call(id, "play", &[]).unwrap_err().contains("Did you mean `Music`?"));
    assert!(w.call_global("audio.play_once", &["bom".into()]).unwrap_err().contains("no synth preset"));

    audio(&mut w, |a| a.set_monitor(3.0));
    w.call_global("audio.play_once", &["explosion".into(), (-3).into(), 1.into(), "SFX".into()]).unwrap();
    w.call_global("audio.play_once", &["short.wav".into()]).unwrap();
    call(&mut w, "Far", "play", &[]);
    run(&mut w, 12);
    let d = audio(&mut w, |a| a.describe_recent(30));
    println!("{d:#}");
    assert_eq!(d["events"].as_array().unwrap().len(), 4, "{d}");
    assert_eq!(d["events"][3]["event"], "finish");
    assert_eq!(d["playing"][0]["sound"], "synth:explosion");
    assert!(d["buses"]["SFX"]["peak_db"].as_f64().unwrap() > -20.0);
    assert!(d["warnings"][0].as_str().unwrap().contains("out of hearing range"));
}

#[test]
fn a_late_mixer_still_plays_short_sounds_and_suspending_holds() {
    let mut w = world("[Node] A\n");
    audio(&mut w, |a| a.attach_output(RATE));
    run(&mut w, 1);
    w.call_global("audio.play_once", &["short.wav".into()]).unwrap();
    run(&mut w, 14);
    // The first callback comes after the sound ended for the game.
    let mut buf = (vec![0.0; 9600], vec![0.0; 9600]);
    audio(&mut w, |a| a.render(&mut buf.0, &mut buf.1));
    let n = buf.0.iter().filter(|x| x.abs() > 0.01).count();
    assert!(n > 4500 && n < 4900, "{n}");
    w.call_global("audio.play_once", &["loop.wav".into()]).unwrap();
    run(&mut w, 1);
    audio(&mut w, |a| {
        a.set_suspended(true);
        a.render(&mut buf.0, &mut buf.1);
        assert_eq!(peak(&buf.0[2000..]), 0.0);
        a.set_suspended(false);
        a.render(&mut buf.0, &mut buf.1);
        assert!(peak(&buf.0) > 0.45);
    });
}

/// Writes sounds and spectrograms to look at: `AUDIO_OUT=/tmp/x cargo test -p mote-audio pictures`.
#[test]
fn pictures() {
    let Ok(dir) = std::env::var("AUDIO_OUT") else { return };
    for (name, v) in presets() {
        let (s, rate) = render_map(&v).unwrap();
        std::fs::write(format!("{dir}/{name}.wav"), wav(&s[0], &s[s.len() - 1], rate)).unwrap();
        std::fs::write(format!("{dir}/{name}.png"), analyze::spectrogram_png(&s, rate, 300)).unwrap();
    }
}

#[test]
fn documented_examples_work() {
    let doc = include_str!("../../../docs/AUDIO.md");
    let mut count = 0;
    for block in doc.split("```json\n").skip(1) {
        let text = block.split("```").next().unwrap();
        for j in serde_json::Deserializer::from_str(text).into_iter::<serde_json::Value>() {
            let a = analyze_map(&map(j.unwrap())).unwrap();
            assert_eq!(a["notes"], json!([]), "{a:#}");
            count += 1;
        }
    }
    assert_eq!(count, 4);
    for r in ["synth", "music"] {
        analyze_map(&map(serde_json::from_str(resources::resource_def(r).unwrap().example).unwrap())).unwrap();
    }
}
