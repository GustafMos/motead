# Audio

Three players, buses, sound effects and songs made from numbers, and measurements for agents who
cannot listen. Code: `crates/mote-audio`; properties: `mote-core/src/nodes.rs`; fields of `synth`
and `music`: `mote-core/src/resources.rs` (`mote api` prints both).

## Playing

```text
[AudioStreamPlayer] Music          # no position: music, UI, voice
  stream = "audio/theme.ogg"       # ogg (Vorbis), wav, mp3, flac
  looping = true
  autoplay = true
  bus = "Music"
[AudioStreamPlayer2D] Step         # panned and fading around the active Camera2D
  synth = {"preset": "footstep"}   # used when `stream` is empty
  max_polyphony = 3                # sounds of this player that may overlap
[AudioStreamPlayer3D] Engine       # around the active Camera3D
  synth = {"preset": "engine"}
  looping = true
  doppler = 1
```

- Methods `play(from)`, `stop(fade)`, `seek(position)`; property `stream_paused`; signal `finished`
  when the last sound of the player ends by itself, not after `stop`.
- Setting `playing` works too, so animations can start sounds.
- Pausing follows `process_mode`. Give the pause menu's sounds `process_mode = "always"`.
- When a node is freed, a one-shot with 3 seconds or less left rings out; anything else fades in 0.1 s.
- `time_scale` does not change pitch or speed of sound. Use `pitch_scale`.
- `finished` and `playback_position` come from ticks and file length only. They are the same
  without a sound device, on a replay and after a rewind.

Without a node, from any script or command:

```text
audio.play_once("coin")                                   preset name
audio.play_once("audio/hit.wav", -6, 1.1, "SFX")          file, volume_db, pitch, bus
audio.play_once({"preset": "laser", "freq": 900})         synth map
audio.fade_bus("Music", -80, 2)                           also set_bus_volume, get_bus_volume
audio.set_bus_low_pass("Music", 800)                      muffled behind a pause menu; 0 is off
audio.set_bus_mute("SFX", true)   audio.set_bus_reverb("SFX", 0.3)
audio.set_room(3.2, 4000, 0.24, 0.25)                     the room of that reverb: ring, brightness, echo
audio.set_room()                                          the usual room again
audio.set_bus_wear("Music", -18, 8, 0.7, 0.3)             a worn instrument: flat, wheezing, faltering
```

## The sound device

`audio.get_devices()` lists the devices with `id` and `name` for a settings page, `audio.set_device(id)` changes to one
in the middle of the game, and `""` stands for the one the system uses. Call `set_device` in `_Ready` with what was kept
in the user data. A device that is not there costs nothing: the system's plays, and the chosen one is taken again within
a few seconds after it is plugged in. All this differs between computers, so no rule of the game may depend on it.

## Buses (mote.toml)

```toml
[audio]
master_volume_db = -3
[audio.buses.Music]
volume_db = -8
[audio.buses.SFX]
reverb = 0.15          # 0..1, one room shared by all buses
[audio.buses.Steps]
send = "SFX"           # default Master
low_pass_hz = 4000
```

Up to 31 buses. Naming any bus replaces the default ones (Music, SFX, UI). A limiter on `Master`
keeps peaks below -0.3 dB; if it has to work hard, `describe_recent` says so.

## Sound effects: `synth`

Start from a preset and change it, or build your own. Pitch glides `freq` to `freq_end` in
`freq_time`; loudness follows `attack`, `hold`, `decay`; `layers` adds more synth maps.

```json
{"preset": "jump", "freq": 200, "freq_end": 500}
{"wave": "square", "freq": 988, "arp": [1, 1.335], "arp_time": 0.07, "decay": 0.4}
{"wave": "noise", "decay": 0.9, "low_pass": 3000, "low_pass_end": 200, "drive": 0.5,
 "layers": [{"wave": "sine", "freq": 120, "freq_end": 35, "freq_time": 0.2, "decay": 0.5, "volume": 0.8}]}
```

| Want | Turn |
|---|---|
| punch | short `attack` (0.001), fast `freq_time` (0.03..0.08), `drive` |
| retro | `square` with `duty` 0.2..0.4, `arp` |
| soft UI | `sine` or `triangle`, `decay` under 0.1 |
| metal, bells | `fm` with an uneven factor, as [3.5, 1.4] |
| weight | a `sine` layer under 150 Hz |
| an acoustic instrument | `harmonics` with `partials` and `formants`, or `string` when plucked |
| rumble, wind, water | `noise` with a moving `low_pass` |
| engines, hums | `overlap`, so a looping player crosses the fades |

Repeated sounds tire the ear: vary `pitch_scale` a little (0.95..1.05) with `random.float`.

## Songs: `music`

On `AudioStreamPlayer` only. One token per step: `C4` note, `-` hold, `.` rest, `x` the
instrument's own pitch (drums), `C4+E4+G4` chord, `C4!` loud, `C4?` soft, `|` ignored. Shorter rows
repeat until the longest ends. Looping keeps ringing notes, so there is no gap.

```json
{"tempo": 112, "steps": 4,
 "instruments": {"bass": {"preset": "bass"}, "lead": {"preset": "lead", "pan": 0.2},
                 "kick": {"preset": "kick"}, "hat": {"preset": "hihat"}},
 "patterns": {
   "beat":  {"kick": "x . . .", "hat": ". . x ."},
   "verse": {"bass": "A1 - . A1 . . C2 . | F1 - . F1 . . G1 .",
             "lead": "A4 - C5 . E5 - - . | F4 - A4 . G4 - - ."}},
 "order": ["beat", "beat+verse", "beat+verse"], "loop_from": 1}
```

Instrument presets: kick, snare, hihat, bass, lead, pad, pluck, bell, organ, violin, clarinet, harmonica,
accordion, tamburica. Files work too:
`music = "audio/theme.json"`.

## Players who talk to each other

`VoiceChat` and `Audio.Microphone`: [MULTIPLAYER.md](MULTIPLAYER.md#voice-chat).

## Ears for agents (Rust API)

```rust
world.with_module(|_, a: &mut Audio| a.set_monitor(10.0)); // needs no sound device
world.with_module(|_, a: &mut Audio| a.describe_recent(120));
```

`describe_recent(ticks)` lists starts, stops and ends, what plays now with loudness and balance,
levels per bus, and `warnings` such as sounds out of range, silent buses or an overworked limiter.
Without the monitor it leaves out measured levels.

`analyze::analyze_map(&synth_or_music)` and `analyze::render_file(world, path)` + `analyze(...)`
return length, peak, loudness, attack, pitch over time with note names, energy by band,
noisiness, an ASCII spectrogram and `notes` on problems. `spectrogram_png` draws the picture;
`recent_audio(seconds)` and `render_offline` give samples, `wav` packs them.

Good targets: effects peak between -12 and -4 dB, music around -20 LUFS with effects on top, no
`notes`. For a jump, `pitch` should rise; for a hit, fall within 0.1 s.

## Hosts

Add `Audio::new()` as a module, then choose outputs; they can be combined.

- Desktop, feature `device`: `open_device()`. Failure returns an error and the game goes on; a
  lost device is reopened. `tests/choose.rs` shows how to test with devices that are files. On Linux, building needs the ALSA headers.
- Web: `attach_output(context.sampleRate)`, then call `render(left, right)` from a
  ScriptProcessor, or render ahead and post the buffers to an AudioWorklet. Browsers start sound only after
  a click or key.
- `set_suspended(true)` while the host does not tick, `invalidate_asset(path)` after a sound file changed.

Decoded sound is kept as 16 bit samples (about 11 MB per minute of stereo at 48 kHz) and dropped, oldest
first, above 128 MB when unused. Long files decode a third of a second per tick, so nothing stalls.
