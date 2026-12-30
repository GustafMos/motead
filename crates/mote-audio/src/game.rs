//! What is playing, as the game knows it. Everything here follows ticks, sound lengths and
//! properties, and is saved in snapshots; no decision ever depends on a mixer.

use crate::clip::{file_key, label, map_key, Clips, Info, Key};
use crate::mixer::{pan_gains, BusState, Frame, Meters, Mixer, VoiceState, MAX_BUSES, MAX_VOICES};
use crate::{db_to_gain, gain_to_db};
use mote_core::glam::{Vec2, Vec3};
use mote_core::nodes::{AudioStreamPlayer as A, AudioStreamPlayer2D as A2, AudioStreamPlayer3D as A3, Camera2D as C2};
use mote_core::registry::suggest;
use mote_core::settings::{Bus, Settings};
use mote_core::sig;
use mote_core::value::Reader;
use mote_core::world::{Args, CallResult, GlobalDef, Phase};
use mote_core::{anim, Module, NodeId, Value, World};
use crate::fx::{Room, Wear, MAX_ECHO};
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

static GLOBALS: &[GlobalDef] = &[
    GlobalDef { name: "audio.play_once", sig: "(sound: Any, volume_db: Float = 0, pitch: Float = 1, bus: Str = \"Master\")", doc: "Play a sound without a node. `sound` is a sound file, a synth preset name such as \"coin\", a synth map, or a JSON file with one." },
    GlobalDef { name: "audio.set_bus_volume", sig: "(bus: Str, volume_db: Float)", doc: "Set the volume of a bus in decibels; -80 is silent." },
    GlobalDef { name: "audio.get_bus_volume", sig: "(bus: Str) -> Float", doc: "Volume of a bus in decibels, also in the middle of a fade." },
    GlobalDef { name: "audio.fade_bus", sig: "(bus: Str, volume_db: Float, seconds: Float)", doc: "Move the volume of a bus over time." },
    GlobalDef { name: "audio.set_bus_mute", sig: "(bus: Str, mute: Bool = true)", doc: "Silence a bus without changing its volume." },
    GlobalDef { name: "audio.set_bus_low_pass", sig: "(bus: Str, hertz: Float)", doc: "Muffle a bus, as under water or behind a pause menu; 0 is off, 800 is strong." },
    GlobalDef { name: "audio.set_bus_reverb", sig: "(bus: Str, amount: Float)", doc: "Room sound of a bus, 0..1." },
    GlobalDef { name: "audio.set_room", sig: "(seconds: Float = 1.7, tone_hz: Float = 5500, echo_seconds: Float = 0, echo_strength: Float = 0)", doc: "The room that the reverb of every bus sounds in: how long it rings, how bright, and an echo that comes back after `echo_seconds`. A cellar rings long, an open field hardly, a street between houses echoes. Without values, the usual room." },
    GlobalDef { name: "audio.set_bus_wear", sig: "(bus: Str, cents: Float = 0, waver_cents: Float = 0, waver_hz: Float = 1, stumble: Float = 0)", doc: "What is wrong with a bus, for a worn instrument or a tired radio: out of tune by `cents`, swinging `waver_cents` to both sides `waver_hz` times a second, faltering for a moment now and then with `stumble` 0..1. Without values it is sound again." },
    GlobalDef { name: "audio.get_devices", sig: "() -> List", doc: "The sound devices of this computer, each with id and name, for a settings page. It looks again in the background with every call, so the first list may be empty and what was plugged in shows a moment later. Empty when the game plays without a device." },
    GlobalDef { name: "audio.get_device", sig: "() -> Str", doc: "The id of the chosen sound device, also while it is unplugged. Empty: the one the system uses." },
    GlobalDef { name: "audio.set_device", sig: "(id: Str = \"\")", doc: "Play through a sound device from `audio.get_devices`; empty for the one the system uses. While it is unplugged the system's is heard, and it is taken again once it is back. The game keeps the choice, for example with `user_data.set`, and sets it at the start." },
    GlobalDef { name: "audio.get_microphones", sig: "() -> List", doc: "Names of the microphones, as far as known: asks the system in the background, so ask again a moment later. It differs between computers." },
    GlobalDef { name: "audio.get_microphone", sig: "() -> Str", doc: "The microphone that was chosen; empty is the one that the system uses." },
    GlobalDef { name: "audio.set_microphone", sig: "(name: Str = \"\")", doc: "Use the microphone of this name; empty is the one that the system uses. While the chosen one is missing, the system's is used." },
    GlobalDef { name: "voice_chat.set_on", sig: "(on: Bool, bus: Str = \"Master\")", doc: "Take part in the voice chat of a shared game, or not. Others are heard through `bus`. While it is off, the microphone stays closed and nobody is heard." },
    GlobalDef { name: "voice_chat.talk", sig: "(open: Bool, only_sound: Bool = false)", doc: "Let the others hear this player, for example while a key is down. With `only_sound` quiet moments are not sent, for a microphone that is always open." },
    GlobalDef { name: "voice_chat.set_mute", sig: "(seat: Int, mute: Bool = true)", doc: "Do not hear this player any more, on this computer." },
    GlobalDef { name: "voice_chat.set_volume", sig: "(seat: Int, volume_db: Float)", doc: "Volume of one player's voice on this computer." },
    GlobalDef { name: "voice_chat.try_microphone", sig: "(on: Bool, hear: Bool = false)", doc: "Listen to the microphone without anybody else hearing it, so that `level` in `voice_chat.state` shows whether it works. With `hear` the player hears how they sound to others." },
    GlobalDef { name: "voice_chat.state", sig: "() -> Map", doc: "State of the voice chat: on, talking (others can hear this player now), level (0..10), speaking (seats heard now), with (seats of the others who have it on), text (what is wrong with the microphone). It differs between computers." },
];

/// A one-shot sound keeps ringing after its node is gone if this many seconds or less are left.
const RING_OUT: f64 = 3.0;
/// Sound again when nothing is wrong, however often a second it would swing.
fn worn([cents, waver_cents, waver_hz, stumble]: [f64; 4]) -> Wear {
    if cents == 0.0 && waver_cents == 0.0 && stumble == 0.0 {
        return Wear::default();
    }
    Wear { cents: cents as f32, waver_cents: waver_cents as f32, waver_hz: waver_hz as f32, stumble: stumble as f32 }
}
/// Seconds an ended voice stays listed, so a mixer that runs a little late can finish it.
const LINGER: f64 = 0.3;
const HISTORY: usize = 1024;
const MONITOR_RATE: u32 = 48_000;

/// Property indices shared by the three player types.
struct Props {
    ty: u16,
    stream: usize,
    synth: usize,
    music: Option<usize>,
    volume_db: usize,
    pitch_scale: usize,
    looping: usize,
    bus: usize,
    max_polyphony: usize,
    stream_paused: usize,
    playing: usize,
    position: usize,
}
macro_rules! props {
    ($t:ident, $music:expr) => {
        Props {
            ty: $t::ID, stream: $t::stream, synth: $t::synth, music: $music, volume_db: $t::volume_db, pitch_scale: $t::pitch_scale,
            looping: $t::looping, bus: $t::bus, max_polyphony: $t::max_polyphony, stream_paused: $t::stream_paused,
            playing: $t::playing, position: $t::playback_position,
        }
    };
}
static PLAYERS: [Props; 3] = [props!(A, Some(A::music)), props!(A2, None), props!(A3, None)];

fn props_of(w: &World, id: NodeId) -> Option<&'static Props> {
    let n = w.get_node(id)?;
    PLAYERS.iter().find(|p| n.is(p.ty))
}

/// One sounding instance.
#[derive(Clone, Debug)]
struct Voice {
    id: u64,
    /// `NONE` for `play_once` and for sounds whose node is gone.
    node: NodeId,
    key: Key,
    info: Info,
    /// Start and current position in frames of the sound.
    from: f64,
    pos: f64,
    wrapped: bool,
    looping: bool,
    held: bool,
    /// Keeps going while the game is paused; only used without a node.
    through_pause: bool,
    volume_db: f64,
    pitch: f64,
    bus: Arc<str>,
    /// Left and right gain and low pass from the position in the world.
    place: [f32; 2],
    muffle: f32,
    /// Seconds left and total of a fade to silence.
    fade: Option<(f64, f64)>,
    /// Seconds to stay listed after the end.
    ended: Option<f64>,
    /// Started since the last tick, which therefore does not count.
    fresh: bool,
    /// Distance at the last tick, for doppler. Heard only, so not saved.
    distance: Option<f32>,
    doppler: f64,
}

impl Voice {
    fn active(&self) -> bool {
        self.fade.is_none() && self.ended.is_none()
    }
    fn save(&self) -> Value {
        let (fade, total) = self.fade.unwrap_or((-1.0, 0.0));
        let i = self.info;
        let list: Vec<Value> = vec![
            (self.id as i64).into(), self.node.into(), (&*self.key).into(),
            i.rate.into(), (i.frames as i64).into(), (i.loop_start as i64).into(), (i.loop_end as i64).into(),
            self.from.into(), self.pos.into(), self.wrapped.into(), self.looping.into(), self.held.into(), self.through_pause.into(),
            self.volume_db.into(), self.pitch.into(), (&*self.bus).into(), self.place[0].into(), self.place[1].into(), self.muffle.into(),
            fade.into(), total.into(), self.ended.unwrap_or(-1.0).into(), self.fresh.into(),
        ];
        list.into()
    }
    fn load(v: &Value) -> Option<Voice> {
        let [id, node, key, rate, frames, start, end, from, pos, wrapped, looping, held, through, db, pitch, bus, l, r, muffle, fade, total, ended, fresh] = v.as_list() else { return None };
        let info = Info { rate: rate.as_i64() as u32, frames: frames.as_i64() as u64, loop_start: start.as_i64() as u64, loop_end: end.as_i64() as u64 };
        if info.rate == 0 || info.loop_end <= info.loop_start || info.frames < info.loop_end {
            return None;
        }
        Some(Voice {
            id: id.as_i64() as u64, node: node.as_node(), key: key.as_str().into(), info,
            from: from.as_f64(), pos: pos.as_f64(), wrapped: wrapped.as_bool(), looping: looping.as_bool(), held: held.as_bool(), through_pause: through.as_bool(),
            volume_db: db.as_f64(), pitch: pitch.as_f64(), bus: bus.as_str().into(), place: [l.as_f32(), r.as_f32()], muffle: muffle.as_f32(),
            fade: (fade.as_f64() >= 0.0).then_some((fade.as_f64(), total.as_f64())), ended: (ended.as_f64() >= 0.0).then_some(ended.as_f64()), fresh: fresh.as_bool(),
            distance: None, doppler: 1.0,
        })
    }
}

/// Settings of a bus that change while playing.
#[derive(Clone, Debug, Default)]
struct BusLive {
    volume_db: f64,
    mute: bool,
    low_pass: f64,
    reverb: f64,
    wear: [f64; 4],
    /// From and to in decibels, seconds passed, seconds in total.
    fade: Option<[f64; 4]>,
}

#[derive(Clone, Debug)]
struct SoundEvent {
    tick: u64,
    what: &'static str,
    node: String,
    sound: String,
    bus: Arc<str>,
    note: String,
}

/// A mixer that listens along in step with the ticks, for `describe_recent` and `recent_audio`.
struct Monitor {
    mixer: Mixer,
    seconds: f64,
    owed: f64,
    sound: VecDeque<[f32; 2]>,
    levels: VecDeque<(u64, Meters)>,
}

/// The audio module. Add it to a world, then attach outputs as wanted: a device
/// (`open_device`), a page (`attach_output` and `render`) or a monitor (`set_monitor`).
#[derive(Default)]
pub struct Audio {
    voices: Vec<Voice>,
    next_id: u64,
    live: BTreeMap<String, BusLive>,
    room: Room,

    // Derived from settings; not saved.
    reported: Option<Rc<Settings>>,
    settings: Option<Rc<Settings>>,
    /// Buses in processing order with the index each one feeds. `Master` is last.
    order: Vec<(String, usize)>,

    // Output only; nothing below may influence the game.
    clips: Clips,
    checked: (u64, BTreeSet<Key>),
    warm: VecDeque<Key>,
    epoch: u64,
    suspended: bool,
    tick: u64,
    ramp: f32,
    frame: Frame,
    output: Option<Mixer>,
    monitor: Option<Monitor>,
    #[cfg(feature = "device")]
    device: Option<crate::device::Device>,
    /// The id of the device somebody chose. It belongs to this computer, not to the game.
    wanted: String,
    #[cfg(not(target_arch = "wasm32"))]
    talk: Option<crate::voice::talk::Talk>,
    #[cfg(not(target_arch = "wasm32"))]
    wish: crate::voice::talk::Wish,
    /// Bus of the other players' voices.
    #[cfg(not(target_arch = "wasm32"))]
    talk_bus: String,
    /// The voice chat ran at least once, so there is something to tell about it.
    #[cfg(not(target_arch = "wasm32"))]
    talked: bool,
    history: VecDeque<SoundEvent>,
}

impl Audio {
    pub fn new() -> Self {
        Self::default()
    }

    // ------------------------------------------------------------ outputs

    /// Play through the system's sound device. A failure leaves the game running silently, and
    /// the device is tried again from time to time. Returns the device name.
    #[cfg(feature = "device")]
    pub fn open_device(&mut self) -> Result<String, String> {
        let (device, result) = crate::device::Device::open(&self.wanted);
        self.device = Some(device);
        result
    }

    /// The host has given this game a way to be heard; a restarted game starts without.
    pub fn is_attached(&self) -> bool {
        #[cfg(feature = "device")]
        if self.device.is_some() {
            return true;
        }
        self.output.is_some()
    }

    /// Prepare for `render` calls from the host, as in a web page.
    pub fn attach_output(&mut self, rate: u32) {
        self.output = Some(Mixer::new(rate));
    }

    /// Fill the buffers of a sound callback on the game's thread. Silent before `attach_output`.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        match &mut self.output {
            Some(m) => m.render(left, right),
            None => {
                left.fill(0.0);
                right.fill(0.0);
            }
        }
    }

    /// Listen along and keep the last seconds, for `describe_recent` levels and `recent_audio`.
    /// Works without a sound device. 0 turns it off.
    pub fn set_monitor(&mut self, seconds: f64) {
        self.monitor = (seconds > 0.0).then(|| Monitor { mixer: Mixer::new(MONITOR_RATE), seconds, owed: 0.0, sound: VecDeque::new(), levels: VecDeque::new() });
    }

    /// Hold all sound while the host does not tick, as at an agent's breakpoint.
    pub fn set_suspended(&mut self, on: bool) {
        self.suspended = on;
        self.publish_frame(0);
    }

    /// Forget a changed sound file; empty forgets all.
    pub fn invalidate_asset(&mut self, path: &str) {
        self.clips.forget(path);
        self.checked = Default::default();
    }

    /// Last seconds of sound (left, right) at 48 kHz, as heard by the monitor.
    pub fn recent_audio(&self, seconds: f64) -> (Vec<f32>, Vec<f32>) {
        let Some(m) = &self.monitor else { return Default::default() };
        let skip = m.sound.len().saturating_sub((seconds * MONITOR_RATE as f64) as usize);
        m.sound.iter().skip(skip).map(|s| (s[0], s[1])).unzip()
    }

    /// What would be heard from now on if nothing changed: every current voice at its position.
    pub fn render_offline(&mut self, w: &World, seconds: f64, rate: u32) -> (Vec<f32>, Vec<f32>) {
        self.configure(w);
        for v in &self.voices {
            if self.clips.info(w, &v.key).is_ok() {
                let last = v.pos + seconds * v.pitch * v.info.rate as f64;
                self.clips.ready(&v.key, if v.looping { v.info.frames } else { last as u64 });
            }
        }
        let mut frame = Frame::default();
        self.build_frame(&mut frame);
        frame.suspended = false;
        let mut m = Mixer::new(rate);
        m.sync(&frame);
        let n = (seconds * rate as f64).max(0.0) as usize;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        m.render(&mut l, &mut r);
        (l, r)
    }

    // ------------------------------------------------------------ voice chat

    /// Start or end the voice chat as the game wants it. `together`: others play along. Returns its state when there
    /// is anything to tell. Only for a computer that somebody sits at: recordings and tests open no microphone.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn serve_voice(&mut self, together: bool) -> Option<mote_core::net::Voice> {
        let real = {
            #[cfg(feature = "device")]
            { self.device.is_some() }
            #[cfg(not(feature = "device"))]
            { false }
        } || std::env::var_os(crate::voice::mic::FILE).is_some();
        self.wish.together = together;
        if !(real && (self.wish.on || self.wish.trying)) {
            self.talk = None;
        } else if self.talk.is_none() {
            match crate::voice::talk::Talk::start() {
                Ok(t) => (self.talk, self.talked) = (Some(t), true),
                Err(e) => return Some(mote_core::net::Voice { text: e, ..Default::default() }),
            }
        }
        if let Some(t) = &mut self.talk {
            t.wish(&self.wish);
        }
        self.talked.then(|| self.talk.as_ref().map(|t| t.state()).unwrap_or_default())
    }
    /// The voice chat while it runs, to carry its packets.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn talk(&self) -> Option<&crate::voice::talk::Talk> {
        self.talk.as_ref()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn voice_global(&mut self, w: &World, func: &str, a: &[Value]) -> CallResult {
        let seat = || usize::try_from(a[0].as_i64()).ok().filter(|s| *s < mote_core::net::SEATS as usize).ok_or(format!("{func}: there is no seat {}", a[0].as_i64()));
        let v = &mut self.wish;
        match func {
            "audio.get_microphones" => return Ok(crate::voice::mic::names().iter().map(|n| Value::from(n.as_str())).collect::<Vec<_>>().into()),
            "audio.get_microphone" => return Ok(v.microphone.as_str().into()),
            "audio.set_microphone" => v.microphone = a[0].as_str().into(),
            "voice_chat.set_on" => {
                v.on = a[0].as_bool();
                let name = a[1].as_str().to_string();
                self.bus(w, &name)?;
                self.talk_bus = name;
            }
            "voice_chat.talk" => (v.open, v.only_sound) = (a[0].as_bool(), a[1].as_bool()),
            "voice_chat.set_mute" => v.mute[seat()?] = a[1].as_bool(),
            "voice_chat.set_volume" => v.volume[seat()?] = db_to_gain(a[1].as_f64().min(24.0)) as f32,
            "voice_chat.try_microphone" => (v.trying, v.hear_self) = (a[0].as_bool(), a[1].as_bool()),
            _ => unreachable!("declared in GLOBALS"),
        }
        Ok(Value::Nil)
    }
    /// Browsers have no way to play together, and so nobody to talk to.
    #[cfg(target_arch = "wasm32")]
    fn voice_global(&mut self, _: &World, func: &str, _: &[Value]) -> CallResult {
        Ok(match func {
            "audio.get_microphones" => Vec::<Value>::new().into(),
            "audio.get_microphone" => "".into(),
            _ => Value::Nil,
        })
    }

    fn has_output(&self) -> bool {
        #[cfg(feature = "device")]
        if self.device.is_some() {
            return true;
        }
        self.output.is_some() || self.monitor.is_some()
    }

    /// Voices the game counts as playing.
    pub fn playing_count(&self) -> usize {
        self.voices.iter().filter(|v| v.active()).count()
    }

    // ------------------------------------------------------------ buses

    /// Follow `[audio]` in mote.toml, also after a reload.
    pub fn configure(&mut self, w: &World) {
        let old = match &self.settings {
            Some(s) if Rc::ptr_eq(s, &w.settings) => return,
            old => old.clone(),
        };
        let cfg = |s: &Settings, name: &str| -> Bus {
            let mut b = s.audio.buses.get(name).cloned().unwrap_or_default();
            if name == "Master" {
                b.volume_db += s.audio.master_volume_db;
            }
            b
        };
        let mut names: Vec<String> = w.settings.audio.buses.keys().filter(|n| *n != "Master").take(MAX_BUSES - 1).cloned().collect();
        names.push("Master".into());
        self.live.retain(|n, _| names.contains(n));
        for n in &names {
            let b = cfg(&w.settings, n);
            let same = old.as_ref().is_some_and(|o| {
                let o = cfg(o, n);
                (o.volume_db, o.low_pass_hz, o.reverb) == (b.volume_db, b.low_pass_hz, b.reverb)
            });
            if !same || !self.live.contains_key(n) {
                self.live.insert(n.clone(), BusLive { volume_db: b.volume_db as f64, low_pass: b.low_pass_hz as f64, reverb: b.reverb as f64, ..Default::default() });
            }
        }
        // Every bus after all buses that feed it. What is left over feeds itself in a loop.
        let buses: BTreeSet<String> = names.iter().cloned().collect();
        let send = |n: &str| -> String {
            let s = &w.settings.audio.buses.get(n).cloned().unwrap_or_default().send;
            if s != n && buses.contains(s) { s.clone() } else { "Master".into() }
        };
        names.pop();
        let mut order: Vec<String> = vec![];
        while !names.is_empty() {
            let i = names.iter().position(|n| !names.iter().any(|m| m != n && send(m) == *n)).unwrap_or(0);
            order.push(names.remove(i));
        }
        order.push("Master".into());
        self.order = order.iter().enumerate().map(|(i, n)| {
            let to = send(n);
            (n.clone(), order.iter().position(|o| *o == to).filter(|t| *t > i).unwrap_or(order.len() - 1))
        }).collect();
        self.settings = Some(w.settings.clone());
    }

    /// Report mistakes in the bus settings.
    fn check_buses(w: &mut World) {
        let settings = w.settings.clone();
        let buses = &settings.audio.buses;
        if buses.len() >= MAX_BUSES {
            w.error("audio", NodeId::NONE, format!("mote.toml: {} audio buses; only the first {} are used", buses.len(), MAX_BUSES - 1));
        }
        for (name, b) in buses {
            let problem = if !b.send.is_empty() && b.send != "Master" && !buses.contains_key(&b.send) {
                let hint = suggest(&b.send, buses.keys().map(String::as_str)).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                Some(format!("sends to `{}`, which is not a bus.{hint} It feeds Master instead", b.send))
            } else {
                let mut at = name;
                let mut steps = 0;
                while let Some(next) = buses.get(at).map(|b| &b.send).filter(|s| !s.is_empty() && steps <= buses.len()) {
                    at = next;
                    steps += 1;
                }
                (steps > buses.len()).then(|| "is part of a loop of sends, which is cut at Master".to_string())
            };
            if let Some(p) = problem {
                w.error("audio", NodeId::NONE, format!("mote.toml: audio.buses.{name} {p}"));
            }
        }
    }

    fn bus(&mut self, w: &World, name: &str) -> Result<&mut BusLive, String> {
        self.configure(w);
        let known = || self.live.keys().map(String::as_str);
        if !self.live.contains_key(name) {
            let hint = suggest(name, known()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
            return Err(format!("no audio bus `{name}`.{hint} Buses: {}", known().collect::<Vec<_>>().join(", ")));
        }
        Ok(self.live.get_mut(name).unwrap())
    }

    // ------------------------------------------------------------ playing

    /// The sound a node would play now.
    fn key_for(w: &World, id: NodeId) -> Result<Option<Key>, String> {
        let p = props_of(w, id).ok_or("not an audio player")?;
        let stream = w.node(id).str(p.stream);
        if !stream.is_empty() {
            return Ok(Some(file_key(stream)));
        }
        for (kind, prop) in [("synth", Some(p.synth)), ("music", p.music)] {
            if let Some(prop) = prop {
                let v = w.resource(id, prop)?;
                if v.as_map().is_some_and(|m| !m.is_empty()) {
                    return Ok(Some(map_key(kind, &v)));
                }
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn start(&mut self, w: &World, node: NodeId, key: Key, from: f64, volume_db: f64, pitch: f64, bus: &str) -> Result<usize, String> {
        self.bus(w, bus)?;
        let info = self.clips.info(w, &key)?;
        while self.voices.len() >= MAX_VOICES {
            // The oldest sound without a node goes first.
            let i = self.voices.iter().position(|v| v.node.is_none()).unwrap_or(0);
            self.voices.remove(i);
        }
        self.next_id += 1;
        let pos = (from.max(0.0) * info.rate as f64).min(info.frames as f64);
        self.voices.push(Voice {
            id: self.next_id, node, key, info, from: pos, pos, wrapped: false, looping: false, held: false, through_pause: w.paused,
            volume_db, pitch, bus: bus.into(), place: [1.0; 2], muffle: 0.0, fade: None, ended: None, fresh: true, distance: None, doppler: 1.0,
        });
        Ok(self.voices.len() - 1)
    }

    fn play(&mut self, w: &mut World, id: NodeId, from: f64) -> Result<(), String> {
        let p = props_of(w, id).ok_or("not an audio player")?;
        let key = Self::key_for(w, id)?.ok_or_else(|| {
            format!("nothing to play: set `stream` to a sound file or `synth` to a map such as {{\"preset\": \"coin\"}}{}", if p.music.is_some() { ", or `music` to a song" } else { "" })
        })?;
        let n = w.node(id);
        let (db, pitch, bus, looping) = (n.f64(p.volume_db), n.f64(p.pitch_scale), n.str(p.bus).to_string(), n.bool(p.looping));
        let limit = n.i64(p.max_polyphony).max(1) as usize;
        self.clips.info(w, &key)?;
        self.bus(w, &bus)?;
        while self.voices.iter().filter(|v| v.node == id && v.active()).count() >= limit {
            let i = self.voices.iter().position(|v| v.node == id && v.active()).unwrap();
            self.voices.remove(i);
        }
        let i = self.start(w, id, key, from, db, pitch, &bus)?;
        self.voices[i].looping = looping;
        self.place(w, i, &Listener::new(w));
        let v = &self.voices[i];
        let position = v.pos / v.info.rate as f64;
        self.note(w, "start", i, "");
        w.put(id, p.playing, true);
        w.put(id, p.position, position);
        Ok(())
    }

    fn stop(&mut self, w: &mut World, id: NodeId, fade: f64) {
        for i in 0..self.voices.len() {
            if self.voices[i].node == id && self.voices[i].active() {
                self.note(w, "stop", i, if fade > 0.0 { "fading" } else { "" });
                self.voices[i].fade = Some((fade.max(0.0), fade.max(1e-9)));
            }
        }
        self.voices.retain(|v| v.node != id || v.fade.is_none_or(|f| f.0 > 0.0));
        if let Some(p) = props_of(w, id) {
            w.put(id, p.playing, false);
            w.put(id, p.position, 0.0);
        }
    }

    fn seek(&mut self, w: &mut World, id: NodeId, to: f64) -> Result<(), String> {
        let Some(i) = self.voices.iter().rposition(|v| v.node == id && v.active()) else { return self.play(w, id, to) };
        // A new number makes mixers cross over to the new place.
        self.next_id += 1;
        let mut v = self.voices.remove(i);
        let end = if v.looping { v.info.loop_end } else { v.info.frames };
        v.id = self.next_id;
        v.pos = (to.max(0.0) * v.info.rate as f64).min(end as f64);
        (v.from, v.wrapped, v.fresh) = (v.pos, false, true);
        let position = v.pos / v.info.rate as f64;
        self.voices.push(v);
        w.put(id, props_of(w, id).unwrap().position, position);
        Ok(())
    }

    fn play_once(&mut self, w: &World, sound: &Value, db: f64, pitch: f64, bus: &str) -> Result<(), String> {
        if !(0.01..=16.0).contains(&pitch) {
            return Err(format!("audio.play_once: pitch must be between 0.01 and 16, got {pitch}"));
        }
        let from_map = |v: &Value| map_key(if *v.field("patterns") == Value::Nil { "synth" } else { "music" }, v);
        let key = match sound {
            Value::Map(_) => from_map(sound),
            Value::Str(s) if s.ends_with(".json") || s.ends_with(".synth") => map_key("synth", &w.load_resource(s, "synth")?),
            Value::Str(s) if s.contains('.') => file_key(s),
            Value::Str(s) => map_key("synth", &Value::Map(Arc::new([("preset".to_string(), Value::Str(s.clone()))].into()))),
            v => return Err(format!("audio.play_once: `sound` is a sound file, a preset name such as \"coin\" or a synth map, got {}", v.to_json())),
        };
        let i = self.start(w, NodeId::NONE, key, 0.0, db.clamp(-80.0, 24.0), pitch, bus)?;
        self.note(w, "start", i, "play_once");
        Ok(())
    }

    fn note(&mut self, w: &World, what: &'static str, i: usize, note: &str) {
        let v = &self.voices[i];
        let node = if v.node.is_none() { String::new() } else { w.path_of(v.node) };
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(SoundEvent { tick: w.tick, what, node, sound: label(&v.key), bus: v.bus.clone(), note: note.into() });
    }

    // ------------------------------------------------------------ position in the world

    fn place(&mut self, w: &World, i: usize, ear: &Listener) {
        let v = &mut self.voices[i];
        let Some(n) = w.get_node(v.node) else { return };
        if n.is(A2::ID) {
            let d = w.xform2(v.node).translation - ear.center;
            let level = (1.0 - d.length() / n.f32(A2::max_distance)).max(0.0);
            // At the edge of the view a sound is mostly, never fully, on its side.
            let pan = (d.dot(ear.right2) / ear.half_width * 0.7).clamp(-0.85, 0.85);
            v.place = pan_gains(pan).map(|g| g * level);
        } else if n.is(A3::ID) {
            let d = w.xform3(v.node).w_axis.truncate() - ear.position;
            let distance = d.length();
            let (full, max) = (n.f32(A3::unit_size), n.f32(A3::max_distance));
            // Halves with each doubling of the distance and reaches zero at the maximum.
            let edge = if distance <= full { 1.0 } else { (1.0 - (distance - full) / (max - full).max(1e-3)).clamp(0.0, 1.0) };
            let level = if distance >= max { 0.0 } else { full / distance.max(full) * edge.min(0.25) * 4.0 };
            // Very near sounds are around the head rather than on one side of it.
            let toward = d / distance.max(1.0);
            let behind = (-toward.dot(ear.forward)).max(0.0);
            v.place = pan_gains(toward.dot(ear.right) * 0.85).map(|g| g * level * (1.0 - 0.2 * behind));
            v.muffle = if behind > 0.0 { 16_000.0 - 11_000.0 * behind } else { 0.0 };
            let strength = n.f64(A3::doppler);
            let speed = v.distance.map_or(0.0, |last| (distance - last) as f64 * w.settings.tick_rate as f64);
            v.distance = Some(distance);
            v.doppler = if strength > 0.0 { (343.0 / (343.0 + speed * strength).max(1.0)).clamp(0.5, 2.0) } else { 1.0 };
        }
    }

    // ------------------------------------------------------------ tick

    fn advance(&mut self, w: &mut World) {
        let dt = 1.0 / w.settings.tick_rate as f64;
        let players: Vec<(NodeId, &'static Props)> = PLAYERS.iter().flat_map(|p| w.of_type(p.ty).into_iter().map(move |id| (id, p))).collect();
        // `playing` may be set like any property, also by an animation.
        for (id, p) in &players {
            let wanted = w.node(*id).bool(p.playing);
            if wanted != self.voices.iter().any(|v| v.node == *id && v.active()) {
                if !wanted {
                    self.stop(w, *id, 0.0);
                } else if let Err(e) = self.play(w, *id, w.node(*id).f64(p.position)) {
                    w.put(*id, p.playing, false);
                    w.error("audio", *id, e);
                }
            }
        }

        let ear = Listener::new(w);
        let mut done: Vec<NodeId> = vec![];
        for i in 0..self.voices.len() {
            self.follow_node(w, i);
            self.place(w, i, &ear);
            let v = &mut self.voices[i];
            if let Some(left) = &mut v.ended {
                *left -= dt;
                continue;
            }
            if v.held {
                continue;
            }
            if std::mem::take(&mut v.fresh) {
                continue;
            }
            if let Some((left, _)) = &mut v.fade {
                *left -= dt;
            }
            v.pos += v.pitch * v.info.rate as f64 * dt;
            let (start, end) = (v.info.loop_start as f64, v.info.loop_end as f64);
            // A little less than a frame of slack, against rounding of many small steps.
            if v.looping && v.pos >= end - 1e-3 {
                v.pos = start + (v.pos - end).max(0.0) % (end - start);
                v.wrapped = true;
            } else if !v.looping && v.pos >= v.info.frames as f64 - 1e-3 {
                let counted = v.active();
                v.ended = Some(LINGER);
                if counted {
                    done.push(v.node);
                    self.note(w, "finish", i, "");
                }
            }
        }
        self.voices.retain(|v| v.ended.is_none_or(|t| t > 0.0) && v.fade.is_none_or(|f| f.0 > 0.0));

        for (id, p) in players {
            let newest = self.voices.iter().rev().find(|v| v.node == id && v.active());
            w.put(id, p.playing, newest.is_some());
            w.put(id, p.position, newest.map_or(0.0, |v| v.pos / v.info.rate as f64));
            if newest.is_none() && done.contains(&id) {
                w.defer_emit(id, "finished", vec![]);
            }
        }

        for b in self.live.values_mut() {
            if let Some([from, to, t, total]) = &mut b.fade {
                *t += dt;
                if *t >= *total - 1e-9 {
                    b.volume_db = *to;
                    b.fade = None;
                } else {
                    // Even steps in loudness factor, so a fade in is heard from the start.
                    let (a, z) = (db_to_gain(*from), db_to_gain(*to));
                    b.volume_db = gain_to_db(a + (z - a) * *t / *total);
                }
            }
        }
    }

    /// Take over properties, or let go of a node that is gone.
    fn follow_node(&mut self, w: &mut World, i: usize) {
        let v = &mut self.voices[i];
        if v.node.is_none() {
            v.held = w.paused && !v.through_pause;
            return;
        }
        let Some(p) = props_of(w, v.node) else {
            v.node = NodeId::NONE;
            v.through_pause = w.paused && !v.held;
            let left = (v.info.frames as f64 - v.pos) / (v.info.rate as f64 * v.pitch);
            if v.active() && (v.looping || v.held || left > RING_OUT) {
                v.fade = Some((0.1, 0.1));
            }
            return;
        };
        let n = w.node(v.node);
        v.held = n.bool(p.stream_paused) || !w.can_process(v.node);
        v.volume_db = n.f64(p.volume_db);
        v.pitch = n.f64(p.pitch_scale);
        v.looping = n.bool(p.looping);
        if n.str(p.bus) != &*v.bus {
            v.bus = n.str(p.bus).into();
            if !self.live.contains_key(&*v.bus) {
                let (node, name) = (v.node, v.bus.to_string());
                if let Err(e) = self.bus(w, &name) {
                    w.error("audio", node, format!("{e}. The sound goes to Master"));
                }
            }
        }
    }

    /// Load the sounds of new nodes ahead of time, which also reports missing files early.
    fn check_nodes(&mut self, w: &mut World) {
        if self.checked.0 == w.tree_rev {
            return;
        }
        self.checked.0 = w.tree_rev;
        for p in &PLAYERS {
            for id in w.of_type(p.ty) {
                let result = Self::key_for(w, id).and_then(|k| match k {
                    Some(k) if self.checked.1.insert(k.clone()) => self.clips.info(w, &k).map(|_| self.warm.push_back(k)),
                    _ => Ok(()),
                });
                if let Err(e) = result {
                    w.error("audio", id, e);
                }
            }
        }
    }

    // ------------------------------------------------------------ to the mixers

    fn build_frame(&mut self, f: &mut Frame) {
        f.epoch = self.epoch;
        f.ramp = self.ramp;
        f.suspended = self.suspended;
        f.voices.clear();
        f.lives.clear();
        f.buses.clear();
        for v in &self.voices {
            let Some(clip) = self.clips.get(&v.key).filter(|c| c.info == v.info) else { continue };
            let level = db_to_gain(v.volume_db) as f32 * v.fade.map_or(1.0, |(left, total)| (left / total) as f32);
            f.voices.push(VoiceState {
                id: v.id, clip, from: v.from, pos: v.pos, wrapped: v.wrapped, looping: v.looping, held: v.held, ended: v.ended.is_some(),
                speed: v.info.rate as f64 * v.pitch * v.doppler, gains: v.place.map(|g| g * level), muffle: v.muffle,
                bus: self.order.iter().position(|b| b.0 == *v.bus).unwrap_or(self.order.len().saturating_sub(1)),
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(t) = &self.talk {
            let bus = self.order.iter().position(|b| b.0 == self.talk_bus).unwrap_or(self.order.len().saturating_sub(1));
            f.lives.extend(t.lives().iter().map(|l| crate::mixer::LiveState { live: l.clone(), bus }));
        }
        for (name, send) in &self.order {
            let b = &self.live[name];
            f.buses.push(BusState { gain: if b.mute { 0.0 } else { db_to_gain(b.volume_db) as f32 }, send: *send, low_pass: b.low_pass as f32, reverb: b.reverb as f32, wear: worn(b.wear) });
        }
        f.room = self.room;
    }

    /// Hand the state to all outputs, then let the monitor hear `ticks` ticks of it.
    fn publish_frame(&mut self, ticks: u32) {
        if !self.has_output() || self.order.is_empty() {
            return;
        }
        let mut frame = std::mem::take(&mut self.frame);
        self.build_frame(&mut frame);
        if let Some(m) = &mut self.output {
            m.sync(&frame);
        }
        #[cfg(feature = "device")]
        if let Some(d) = &mut self.device {
            d.publish(&frame, ticks);
        }
        if let Some(m) = &mut self.monitor {
            // It keeps what it hears for a while, and nobody agreed to have their voice kept.
            frame.lives.clear();
            m.mixer.sync(&frame);
            m.listen(self.tick, self.ramp as f64 * ticks as f64);
        }
        self.frame = frame;
    }

    fn decode(&mut self, w: &World) {
        if let Some(k) = self.warm.pop_front() {
            self.clips.ready(&k, 0);
        }
        for v in &self.voices {
            // After a restore, sounds of the snapshot may not be loaded yet.
            if self.clips.info(w, &v.key).is_ok() {
                self.clips.catch_up(&v.key, v.pos as u64);
            }
        }
        self.clips.trim();
    }

    // ------------------------------------------------------------ ears

    /// What happened to sound in the last `ticks` ticks: starts and stops, what plays now, bus
    /// volumes and, with a monitor, measured levels. `warnings` names likely mistakes.
    pub fn describe_recent(&self, ticks: u64) -> Json {
        let since = self.tick.saturating_sub(ticks);
        let round = |x: f64| (x * 10.0).round() / 10.0;
        let db = |g: f32| round(gain_to_db(g as f64));
        let mut warnings: Vec<String> = vec![];
        let events: Vec<Json> = self.history.iter().filter(|e| e.tick > since || ticks == 0).map(|e| {
            let mut j = json!({"tick": e.tick, "event": e.what, "sound": e.sound, "bus": &*e.bus});
            for (k, v) in [("node", &e.node), ("note", &e.note)] {
                if !v.is_empty() {
                    j[k] = json!(v);
                }
            }
            j
        }).collect();
        let playing: Vec<Json> = self.voices.iter().filter(|v| v.ended.is_none()).map(|v| {
            let level = v.place[0].max(v.place[1]) as f64 * db_to_gain(v.volume_db);
            if level == 0.0 && !v.held {
                warnings.push(format!("{} plays but is out of hearing range or at -80 dB", label(&v.key)));
            }
            let mut j = json!({
                "sound": label(&v.key), "bus": &*v.bus, "position": (v.pos / v.info.rate as f64 * 100.0).round() / 100.0, "length": (v.info.seconds() * 100.0).round() / 100.0,
                "loudness_db": round(gain_to_db(level)), "balance": round(((v.place[1] - v.place[0]) / (v.place[0] + v.place[1]).max(1e-6)) as f64),
            });
            for (k, on) in [("looping", v.looping), ("paused", v.held), ("fading_out", v.fade.is_some())] {
                if on {
                    j[k] = json!(true);
                }
            }
            j
        }).collect();
        for b in self.voices.iter().filter(|v| v.active()).map(|v| &*v.bus).collect::<BTreeSet<_>>() {
            if self.live.get(b).is_some_and(|l| l.mute || l.volume_db <= -80.0) {
                warnings.push(format!("sounds play on bus {b}, which is silent"));
            }
        }

        let mut buses = serde_json::Map::new();
        let levels: Vec<&Meters> = self.monitor.iter().flat_map(|m| &m.levels).filter(|l| l.0 > since || ticks == 0).map(|l| &l.1).collect();
        for (i, (name, send)) in self.order.iter().enumerate() {
            let b = &self.live[name];
            let mut j = json!({"volume_db": round(b.volume_db)});
            if b.mute {
                j["mute"] = json!(true);
            }
            if b.low_pass > 0.0 {
                j["low_pass_hz"] = json!(b.low_pass);
            }
            if b.reverb > 0.0 {
                j["reverb"] = json!(b.reverb);
            }
            if *send + 1 != self.order.len() {
                j["send"] = json!(self.order[*send].0);
            }
            if !levels.is_empty() {
                let at = |m: &&Meters| m.buses.get(i).copied().unwrap_or_default();
                let peak = levels.iter().map(|m| at(m).0).fold(0.0, f32::max);
                let mean = levels.iter().map(|m| at(m).1 as f64).sum::<f64>() / levels.len() as f64;
                j["peak_db"] = json!(db(peak));
                j["rms_db"] = json!(round(gain_to_db(mean.sqrt())));
            }
            buses.insert(name.clone(), j);
        }
        let mut out = json!({"tick": self.tick, "since_tick": since, "events": events, "playing": playing, "buses": buses});
        if levels.is_empty() {
            out["levels"] = json!("not measured; turn on the monitor");
        } else {
            let raw = levels.iter().map(|m| m.raw_peak).fold(0.0, f32::max);
            let limiter = levels.iter().map(|m| m.limiter).fold(1.0, f32::min);
            out["output"] = json!({"peak_before_limiter_db": round(20.0 * (raw.max(1e-4) as f64).log10()), "limiter_db": db(limiter)});
            if limiter < 0.7 {
                warnings.push(format!("too loud: the limiter takes away up to {:.1} dB; lower some volumes", -db(limiter)));
            }
            if levels.iter().any(|m| m.underruns > 0) {
                warnings.push("some sound was not decoded in time and was silent; normal for a moment after a rewind".into());
            }
        }
        warnings.dedup();
        out["warnings"] = json!(warnings);
        out
    }
}

impl Monitor {
    fn listen(&mut self, tick: u64, seconds: f64) {
        self.owed += seconds * MONITOR_RATE as f64;
        // Rounded, so a sixtieth of a second is 800 samples and never 799.
        let n = (self.owed + 1e-6).max(0.0) as usize;
        self.owed -= n as f64;
        if n == 0 {
            return;
        }
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        self.mixer.render(&mut l, &mut r);
        self.sound.extend(l.into_iter().zip(r).map(|(l, r)| [l, r]));
        let extra = self.sound.len().saturating_sub((self.seconds * MONITOR_RATE as f64) as usize);
        self.sound.drain(..extra);
        self.levels.push_back((tick, self.mixer.take_meters()));
        let oldest = tick.saturating_sub((self.seconds / seconds.max(1e-6)) as u64);
        while self.levels.front().is_some_and(|l| l.0 <= oldest) {
            self.levels.pop_front();
        }
    }
}

/// Where the player hears from: the active cameras, or the middle of the window and the origin.
struct Listener {
    center: Vec2,
    right2: Vec2,
    half_width: f32,
    position: Vec3,
    right: Vec3,
    forward: Vec3,
}

impl Listener {
    fn new(w: &World) -> Self {
        let window = w.screen_size();
        let mut l = Listener { center: window / 2.0, right2: Vec2::X, half_width: window.x / 2.0, position: Vec3::ZERO, right: Vec3::X, forward: Vec3::NEG_Z };
        if let Some(c) = anim::active_camera2(w) {
            let n = w.node(c);
            l.center = n.vec2(C2::screen_center) + n.vec2(C2::offset);
            l.half_width = window.x / 2.0 / n.vec2(C2::zoom).x.abs().max(1e-3);
            if n.bool(C2::rotating) {
                l.right2 = w.xform2(c).matrix2.x_axis.normalize_or(Vec2::X);
            }
        }
        if let Some(c) = anim::active_camera3(w) {
            let m = w.xform3(c);
            l.position = m.w_axis.truncate();
            l.right = m.x_axis.truncate().normalize_or(Vec3::X);
            l.forward = -m.z_axis.truncate().normalize_or(Vec3::Z);
        }
        l
    }
}

impl Module for Audio {
    fn name(&self) -> &'static str {
        "audio"
    }

    fn tick(&mut self, w: &mut World, phase: Phase, _dt: f64) {
        // Sound runs in real time: `time_scale` changes the game, not the pitch of music.
        if phase != Phase::Late {
            return;
        }
        self.configure(w);
        if self.reported.as_ref().is_none_or(|s| !Rc::ptr_eq(s, &w.settings)) {
            Self::check_buses(w);
            self.reported = Some(w.settings.clone());
        }
        self.tick = w.tick;
        self.ramp = 1.0 / w.settings.tick_rate as f32;
        self.check_nodes(w);
        self.advance(w);
        if self.has_output() {
            self.decode(w);
            self.publish_frame(1);
        } else {
            self.warm.clear();
        }
    }

    fn method(&mut self, w: &mut World, node: NodeId, method: &str, args: Args) -> Option<CallResult> {
        props_of(w, node)?;
        let def = w.node(node).node_type().methods.iter().rev().find(|m| m.name == method)?;
        let a = match sig::bind(method, def.sig, args) {
            Ok(a) => a,
            Err(e) => return Some(Err(e)),
        };
        let r = match method {
            "play" => self.play(w, node, a[0].as_f64()),
            "stop" => {
                self.stop(w, node, a[0].as_f64());
                Ok(())
            }
            "seek" => self.seek(w, node, a[0].as_f64()),
            _ => return None,
        };
        Some(r.map(|_| Value::Nil))
    }

    fn globals(&self) -> &'static [GlobalDef] {
        GLOBALS
    }

    fn global(&mut self, w: &mut World, func: &str, args: Args) -> CallResult {
        let def = GLOBALS.iter().find(|g| g.name == func).ok_or("unknown global")?;
        let a = sig::bind(func, def.sig, args)?;
        match func {
            "audio.get_devices" => {
                #[cfg(feature = "device")]
                if self.device.is_some() {
                    let one = |(id, name): (String, String)| Value::from_json(&serde_json::json!({"id": id, "name": name}));
                    return Ok(crate::device::devices().into_iter().map(one).collect::<Vec<_>>().into());
                }
                return Ok(Vec::<Value>::new().into());
            }
            "audio.get_device" => return Ok(self.wanted.as_str().into()),
            "audio.set_device" => {
                self.wanted = a[0].as_str().into();
                #[cfg(feature = "device")]
                if let Some(d) = &mut self.device {
                    d.choose(&self.wanted);
                }
                return Ok(Value::Nil);
            }
            _ => {}
        }
        if func == "audio.play_once" {
            self.play_once(w, &a[0], a[1].as_f64(), a[2].as_f64(), a[3].as_str())?;
            return Ok(Value::Nil);
        }
        if func == "voice_chat.state" {
            return Ok(w.input.voice.to_value());
        }
        if func.starts_with("voice_chat.") || func.contains("_microphone") {
            return self.voice_global(w, func, &a);
        }
        if func == "audio.set_room" {
            let number = |i: usize, lo: f64, hi: f64| -> Result<f32, String> {
                let x = a[i].as_f64();
                if (lo..=hi).contains(&x) { Ok(x as f32) } else { Err(format!("{func}: use a value between {lo} and {hi}, got {x}")) }
            };
            self.room = Room { seconds: number(0, 0.05, 12.0)?, tone_hz: number(1, 200.0, 20_000.0)?, echo_seconds: number(2, 0.0, MAX_ECHO as f64)?, echo_strength: number(3, 0.0, 0.9)? };
            return Ok(Value::Nil);
        }
        let bus = self.bus(w, a[0].as_str())?;
        let number = |i: usize, lo: f64, hi: f64| -> Result<f64, String> {
            let x = a[i].as_f64();
            if (lo..=hi).contains(&x) { Ok(x) } else { Err(format!("{func}: use a value between {lo} and {hi}, got {x}")) }
        };
        match func {
            "audio.get_bus_volume" => return Ok(bus.volume_db.into()),
            "audio.set_bus_volume" => (bus.volume_db, bus.fade) = (number(1, -80.0, 24.0)?, None),
            "audio.fade_bus" => bus.fade = Some([bus.volume_db, number(1, -80.0, 24.0)?, 0.0, number(2, 0.0, 3600.0)?]),
            "audio.set_bus_mute" => bus.mute = a[1].as_bool(),
            "audio.set_bus_low_pass" => bus.low_pass = number(1, 0.0, 24_000.0)?,
            "audio.set_bus_reverb" => bus.reverb = number(1, 0.0, 1.0)?,
            "audio.set_bus_wear" => bus.wear = [number(1, -200.0, 200.0)?, number(2, 0.0, 100.0)?, number(3, 0.0, 20.0)?, number(4, 0.0, 1.0)?],
            _ => unreachable!("declared in GLOBALS"),
        }
        Ok(Value::Nil)
    }

    fn save(&self) -> Vec<u8> {
        let buses: BTreeMap<String, Value> = self.live.iter().map(|(n, b)| {
            let mut v: Vec<Value> = vec![b.volume_db.into(), b.mute.into(), b.low_pass.into(), b.reverb.into()];
            v.extend(b.wear.map(Value::from));
            v.extend(b.fade.into_iter().flatten().map(Value::from));
            (n.clone(), v.into())
        }).collect();
        let voices: Vec<Value> = self.voices.iter().map(Voice::save).collect();
        let mut out = vec![];
        let r = self.room;
        let room: Vec<Value> = [r.seconds, r.tone_hz, r.echo_seconds, r.echo_strength].map(|x| (x as f64).into()).into();
        Value::from(vec![(self.next_id as i64).into(), voices.into(), buses.into(), room.into()]).encode(&mut out);
        out
    }

    fn reset(&mut self, w: &World) {
        (self.voices, self.live, self.room) = Default::default();
        self.configure(w);
        self.epoch += 1;
        self.tick = w.tick;
    }

    fn load(&mut self, w: &World, data: &[u8]) -> Result<(), String> {
        let v = Reader::new(data).value().ok_or("damaged audio state")?;
        let [next, voices, buses, room] = v.as_list() else { return Err("damaged audio state".into()) };
        let voices = voices.as_list().iter().map(Voice::load).collect::<Option<Vec<_>>>().ok_or("damaged audio state")?;
        self.configure(w);
        self.next_id = next.as_i64() as u64;
        self.voices = voices;
        if let [seconds, tone_hz, echo_seconds, echo_strength] = room.as_list() {
            let n = |v: &Value| v.as_f64() as f32;
            self.room = Room { seconds: n(seconds), tone_hz: n(tone_hz), echo_seconds: n(echo_seconds), echo_strength: n(echo_strength) };
        }
        for (name, b) in buses.as_map().into_iter().flatten() {
            if let (Some(live), [db, mute, low, reverb, cents, waver, hz, stumble, fade @ ..]) = (self.live.get_mut(name), b.as_list()) {
                let fade = if let [a, b, c, d] = fade { Some([a, b, c, d].map(Value::as_f64)) } else { None };
                *live = BusLive { volume_db: db.as_f64(), mute: mute.as_bool(), low_pass: low.as_f64(), reverb: reverb.as_f64(), wear: [cents, waver, hz, stumble].map(Value::as_f64), fade };
            }
        }
        // At the next tick mixers compare positions and move only the sounds that differ.
        self.epoch += 1;
        self.tick = w.tick;
        self.history.retain(|e| e.tick <= w.tick);
        if let Some(m) = &mut self.monitor {
            m.levels.retain(|l| l.0 <= w.tick);
        }
        self.checked.0 = u64::MAX;
        Ok(())
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
