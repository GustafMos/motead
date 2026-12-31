//! Project settings, read from `mote.toml` in the project root.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Name of the game: the window title unless `window.title` is set, and the name of the exported program.
    pub name: String,
    /// Version of the game, for exports.
    pub version: String,
    /// Reverse domain identifier for packages, such as `com.example.mygame`.
    pub id: String,
    /// One paragraph for whoever works on the project next.
    pub description: String,
    /// Scene that opens first.
    pub main_scene: String,
    /// Scenes that stay loaded across scene changes, by node name: `Music = "scenes/music.scene"` is `/root/Music`.
    pub autoload: BTreeMap<String, String>,
    /// Start of the random numbers. The same seed and input give the same game.
    pub seed: u64,
    /// Simulation ticks per second.
    pub tick_rate: u32,
    /// The window and how the game fits into it.
    pub window: Window,
    /// Gravity and layer names.
    pub physics: Physics,
    /// Quality and defaults of the picture.
    pub render: Render,
    /// Volume and mixer.
    pub audio: Audio,
    /// The C# project.
    pub script: Script,
    /// What a release contains.
    pub export: Export,
    /// Animation packs.
    pub packs: Packs,
    pub models: Models,
    /// How files of other programs become files of the game: `[make."art/fire.rsmps.json"]`. Only needed for special wishes.
    pub make: BTreeMap<String, Make>,
    /// Saving by itself.
    pub save: Save,
    /// Playing together.
    pub net: Net,
    /// Steam: achievements, leaderboards, friends. Off without an `app_id`.
    pub steam: Steam,
    /// Bindings by action: `jump = ["key:Space", "pad:south", "mouse:right", "axis:left_y-"]`. `api topic=input` lists
    /// all names. The `ui_*` actions have built-in defaults.
    pub input: BTreeMap<String, Vec<String>>,
    /// Sticks closer to the middle than this count as released, 0..1.
    pub deadzone: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Window {
    /// What people read on the window and on the exported program, such as `My Game 2`, to tell builds apart. Empty:
    /// `name`, which saved games and playing together keep using.
    pub title: String,
    /// Design size. The UI and 2D view use these pixels whatever the real window size is.
    pub width: u32,
    /// Design height.
    pub height: u32,
    /// The player may change the size of the window.
    pub resizable: bool,
    /// Start in full screen.
    pub fullscreen: bool,
    /// Wait for the screen, which avoids torn pictures.
    pub vsync: bool,
    /// The most pictures a second until the player chooses, 0 without a limit. On a screen with 120 a second, 60 take half the power.
    pub max_fps: u32,
    /// When the window has another shape: `keep` adds bars, `expand` shows more of the world, `integer` scales pixel
    /// art by whole steps.
    pub stretch: String,
    /// With `expand`: smallest size of a design pixel, in the pixels a web page counts in. 0.85 keeps text readable and
    /// buttons large enough for a finger on a phone, which then shows a smaller part of the design; lay the interface
    /// out for that with `@media`. 0 always fits the whole design.
    pub min_scale: f32,
    /// PNG picture for the window, the program file and the browser tab; square, 256 or more pixels.
    pub icon: String,
}

/// Saved games. Scripts can always save; this makes the engine do it by itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Save {
    /// Seconds of play between saves into the slot `auto`; also when the game is closed. 0 is off.
    pub autosave: f64,
    /// Scenes that are not saved by themselves, such as the main menu.
    pub exclude: Vec<String>,
}

/// Playing together, see MULTIPLAYER.md.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Net {
    /// Address of an own server that helps players to find each other over the internet, such as
    /// `https://relay.example.com`. Empty uses the free public ones of the makers of iroh.
    pub relay: String,
}

/// The game on Steam; `docs/STEAM.md`. Needs Valve's library, which every developer gets from Valve.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Steam {
    /// Number of the game on Steam; 0 leaves Steam out. Valve's example has 480, for trying things.
    pub app_id: u32,
    /// Stats of the partner site that scripts use, by their API names.
    pub stats: Vec<String>,
    /// A release that was not started by Steam lets Steam start it.
    pub relaunch: bool,
}
impl Default for Steam {
    fn default() -> Steam {
        Steam { app_id: 0, stats: vec![], relaunch: true }
    }
}

/// Animation packs in the engine's folder; `mote packs` lists them.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Packs {
    /// Use only these packs, by name, and put them into releases. Empty: all there are, and a release holds those
    /// whose moves are named in scenes or scripts.
    pub only: Vec<String>,
}

/// Special wishes for one file of another program, such as RSMPS, Blender or Aseprite; `api topic=programs`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Make {
    /// Files that it works on, by the name of the node that takes them; `""` is the first.
    pub input: BTreeMap<String, Vec<String>>,
    /// More arguments for the program, such as `["--size", "64x64"]`.
    pub args: Vec<String>,
    /// Leave this file alone.
    pub off: bool,
    /// Take the 3D of an RSMPS graph as `.glb` instead of its pictures: `true` for all of it, or the names of parts, each for a file of its own.
    pub model: Option<Solids>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Solids {
    All(bool),
    Parts(Vec<String>),
}

impl Make {
    /// The parts to take as 3D; an empty name is everything.
    pub fn solids(&self) -> Vec<String> {
        match &self.model {
            None | Some(Solids::All(false)) => vec![],
            Some(Solids::All(true)) => vec![String::new()],
            Some(Solids::Parts(p)) => p.clone(),
        }
    }
}

/// What `mote export` puts into a release.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Export {
    /// Files to leave out, such as `art/sources/*` or `*.psd`. `*` also matches `/`.
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Physics {
    /// Pixels per second squared; y points down.
    pub gravity_2d: [f32; 2],
    /// Metres per second squared; y points up.
    pub gravity_3d: [f32; 3],
    /// Pixels per metre used inside the 2D solver.
    pub pixels_per_meter: f32,
    /// Names of layers 1, 2, 3, ... Masks may then be written as lists of names.
    pub layers: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Render {
    /// Color behind everything.
    pub clear_color: String,
    /// Default 2D sampling: `nearest` for pixel art or `linear`.
    pub texture_filter: String,
    /// Samples per pixel for smooth 3D edges: 1 (off) or 4.
    pub msaa: u32,
    /// Scale of the 3D resolution. Above 1, up to 2, lines and textures get finer; not on slow computers or above 4K.
    pub scale_3d: f32,
    /// Texels along one side of a shadow map.
    pub shadow_resolution: u32,
    /// Pixels by which a model far away may be off, so that a simpler version of it is drawn; 0 draws all of it.
    pub model_error: f32,
    /// A trial: draw large models in patches, without those that face away or lie outside the picture. Costs the processor
    /// a little and spares triangles.
    pub patches: bool,
    /// A trial: how many times `model_error` shapes may be off where only depths and normals are drawn, for
    /// `ssao_intensity` and for shaders that ask what is behind them. 1 draws there what the picture has.
    pub depth_error: f32,
}

/// What is worked out for the models of the game when it opens and when they change; kept in `.mote/models`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Models {
    /// Make simpler versions of large models for far away.
    pub simpler: bool,
    /// Models that get soft shade in corners and under ledges, such as `models/house*.glb`; `*` also matches `/`.
    pub shade: Vec<String>,
    /// Metres; what is further away gives no shade.
    pub shade_distance: f32,
}
impl Default for Models {
    fn default() -> Models {
        Models { simpler: true, shade: vec![], shade_distance: 1.5 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Audio {
    /// Volume of everything in decibels.
    pub master_volume_db: f32,
    /// Mixer channels by name, each a table: `[audio.buses.Voice]`. `Music`, `SFX` and `UI` exist unless this is given.
    pub buses: BTreeMap<String, Bus>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bus {
    /// Decibels; -80 is silent.
    pub volume_db: f32,
    /// Bus this one feeds; empty means `Master`.
    pub send: String,
    /// Muffles everything above this frequency; 0 is off.
    pub low_pass_hz: f32,
    /// Room sound, 0..1.
    pub reverb: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Script {
    /// C# project; empty means the only `.csproj` in the project root.
    pub project: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            name: "Untitled".into(),
            version: "0.1.0".into(),
            id: "com.example.untitled".into(),
            description: String::new(),
            main_scene: "main.scene".into(),
            autoload: BTreeMap::new(),
            seed: 1,
            tick_rate: 60,
            window: Window::default(),
            physics: Physics::default(),
            render: Render::default(),
            audio: Audio::default(),
            script: Script::default(),
            export: Export::default(),
            packs: Packs::default(),
            models: Models::default(),
            make: BTreeMap::new(),
            save: Save::default(),
            net: Net::default(),
            steam: Steam::default(),
            input: BTreeMap::new(),
            deadzone: 0.2,
        }
    }
}
impl Settings {
    /// The name people read: `window.title`, or else `name`.
    pub fn title(&self) -> &str {
        if self.window.title.is_empty() { &self.name } else { &self.window.title }
    }
}

impl Default for Window {
    fn default() -> Self {
        Window { title: String::new(), width: 1280, height: 720, resizable: true, fullscreen: false, vsync: true, max_fps: 0, stretch: "keep".into(), min_scale: 0.0, icon: String::new() }
    }
}
impl Default for Physics {
    fn default() -> Self {
        Physics { gravity_2d: [0.0, 980.0], gravity_3d: [0.0, -9.8, 0.0], pixels_per_meter: 100.0, layers: Vec::new() }
    }
}
impl Default for Render {
    fn default() -> Self {
        Render { clear_color: "#4d4d4d".into(), texture_filter: "linear".into(), msaa: 4, scale_3d: 1.0, shadow_resolution: 2048, model_error: 1.0, patches: false, depth_error: 1.0 }
    }
}
impl Default for Audio {
    fn default() -> Self {
        Audio { master_volume_db: 0.0, buses: ["Music", "SFX", "UI"].into_iter().map(|b| (b.to_string(), Bus::default())).collect() }
    }
}
impl Default for Script {
    fn default() -> Self {
        Script { project: String::new() }
    }
}

/// Values of `window.stretch` and `render.texture_filter`.
const STRETCH: &[&str] = &["keep", "expand", "integer"];
const FILTERS: &[&str] = &["linear", "nearest"];

impl Settings {
    pub fn parse(text: &str) -> Result<Settings, String> {
        let s: Settings = toml::from_str(text).map_err(|e| format!("mote.toml: {e}"))?;
        if !(1..=1000).contains(&s.tick_rate) {
            return Err("mote.toml: tick_rate must be 1..=1000".into());
        }
        if s.window.width == 0 || s.window.height == 0 {
            return Err("mote.toml: window width and height must be positive".into());
        }
        if !(0.0..=8.0).contains(&s.window.min_scale) {
            return Err("mote.toml: window.min_scale must be 0..=8".into());
        }
        for (key, v, list) in [("window.stretch", &s.window.stretch, STRETCH), ("render.texture_filter", &s.render.texture_filter, FILTERS)] {
            if !list.contains(&v.as_str()) {
                let hint = crate::registry::suggest(v, list.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                return Err(format!("mote.toml: {key} must be one of {}, got `{v}`.{hint}", list.join(", ")));
            }
        }
        for (action, binds) in &s.input {
            for b in binds {
                // With its line, which the parser no longer knows.
                crate::input::check_binding(b).map_err(|e| {
                    let line = text.lines().position(|l| l.contains(&format!("\"{b}\"")) || l.contains(&format!("'{b}'"))).map_or(String::new(), |l| format!("line {}: ", l + 1));
                    format!("mote.toml: {line}input.{action}: {e}")
                })?;
            }
        }
        Ok(s)
    }

    /// Project bindings plus the built-in `ui_*` actions that are not overridden.
    pub fn bindings(&self) -> BTreeMap<String, Vec<String>> {
        let mut m: BTreeMap<String, Vec<String>> = [
            ("ui_accept", &["key:Enter", "key:Space", "pad:south"][..]),
            ("ui_cancel", &["key:Escape", "pad:east"]),
            ("ui_left", &["key:ArrowLeft", "pad:left", "axis:left_x-"]),
            ("ui_right", &["key:ArrowRight", "pad:right", "axis:left_x+"]),
            ("ui_up", &["key:ArrowUp", "pad:up", "axis:left_y-"]),
            ("ui_down", &["key:ArrowDown", "pad:down", "axis:left_y+"]),
            ("ui_focus_next", &["key:Tab"]),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect()))
        .collect();
        m.extend(self.input.clone());
        m
    }
}

#[cfg(test)]
mod title {
    use super::Settings;

    #[test]
    fn a_window_title_leaves_the_name_alone() {
        let s = Settings::parse("name = \"Game\"\n[window]\ntitle = \"Game v2\"").unwrap();
        assert_eq!((s.title(), s.name.as_str()), ("Game v2", "Game"));
        assert_eq!(Settings::parse("name = \"Game\"").unwrap().title(), "Game");
    }
}
