//! Resource schemas: the structured maps that properties such as `material` and `animations`
//! accept, either inline or as a JSON file (comments allowed).

use crate::registry::suggest;
use crate::value::{Ty, Value};

pub struct FieldDef {
    pub name: &'static str,
    pub ty: Ty,
    /// Default as JSON text.
    pub default: &'static str,
    pub doc: &'static str,
}

pub struct ResourceDef {
    pub name: &'static str,
    pub doc: &'static str,
    /// Known fields. Empty when keys are free names, as in an animation library.
    pub fields: &'static [FieldDef],
    /// Schema of each value when keys are free names.
    pub items: Option<&'static str>,
    pub example: &'static str,
}

/// Names of `film` in a `lens`.
pub const FILMS: [&str; 14] = ["portrait", "vivid", "gold", "green", "tungsten", "daylight", "slide_vivid", "slide", "bleach", "expired", "mono", "mono_fine", "mono_hard", "mono_red"];

macro_rules! fields {
    ($($doc:literal $n:ident : $t:ident = $d:literal;)*) => { &[$(FieldDef { name: stringify!($n), ty: Ty::$t, default: $d, doc: $doc }),*] };
}

pub static RESOURCES: &[ResourceDef] = &[
    ResourceDef {
        name: "animation_library",
        doc: "Animations by name.",
        fields: &[],
        items: Some("animation"),
        example: r#"{"walk": {"length": 0.5, "loop": true, "tracks": [{"path": "Body:rotation_degrees", "keys": [[0, -5], [0.25, 5, "inout_sine"], [0.5, -5]]}]}}"#,
    },
    ResourceDef {
        name: "animation",
        doc: "Keyframed properties and method calls.",
        fields: fields! {
            "Length in seconds; 0 uses the last key." length: Float = "0";
            "true, false or \"pingpong\"." r#loop: Any = "false";
            "Tracks. Property track: {path: \"Node/Path:property\", keys: [[time, value, easing?], ...], step?: true}. Call track: {path: \"Node/Path\", calls: [[time, \"method\", [args]], ...]}." tracks: List = "[]";
        },
        items: None,
        example: r#"{"length": 1, "tracks": [{"path": ".:position", "keys": [[0, [0, 0]], [1, [100, 0], "out_back"]]}, {"path": "Sfx", "calls": [[0.5, "play", []]]}]}"#,
    },
    ResourceDef {
        name: "sprite_frames",
        doc: "Frame animations by name.",
        fields: &[],
        items: Some("sprite_animation"),
        example: r#"{"run": {"texture": "art/hero.png", "hframes": 8, "vframes": 4, "frames": [8, 9, 10, 11], "fps": 12, "loop": true}}"#,
    },
    ResourceDef {
        name: "sprite_animation",
        doc: "One frame animation, cut from a sheet or made of separate images.",
        fields: fields! {
            "Sprite sheet." texture: Asset = "\"\"";
            "Columns of the sheet." hframes: Int = "1";
            "Rows of the sheet." vframes: Int = "1";
            "Cells to show in order; empty shows all." frames: List = "[]";
            "Separate image files, instead of a sheet." images: List = "[]";
            "Frames per second." fps: Float = "10";
            "Repeat." r#loop: Bool = "true";
        },
        items: None,
        example: r#"{"images": ["a.png", "b.png"], "fps": 4}"#,
    },
    ResourceDef {
        name: "tile_set",
        doc: "Tiles for a TileMapLayer.",
        fields: fields! {
            "Tile sheet. Tiles without one are drawn in their `color`." texture: Asset = "\"\"";
            "Cell size in pixels." tile_size: Vec2 = "[16, 16]";
            "Gap between tiles in the sheet." separation: Int = "0";
            "Border of the sheet." margin: Int = "0";
            "Tiles by name: {atlas: [column, row], color, solid: bool, one_way: bool, slope: \"up_right\"|\"up_left\", layer: mask, occluder: bool, frames: count, fps, data: {...}}. Solid tiles and slopes block 2D light unless `occluder` is false." tiles: Map = "{}";
            "How far light shines into tiles that block it, in pixels." light_depth: Float = "24";
            "Bit mask of light layers of the tiles that block light; compared with the `shadow_item_cull_mask` of lights." occluder_light_mask: Int = "1";
            "Character used in `rows` for each tile name, as {\"#\": \"wall\"}." legend: Map = "{}";
        },
        items: None,
        example: r##"{"tile_size": [16, 16], "tiles": {"wall": {"color": "#445", "solid": true}}, "legend": {"#": "wall"}}"##,
    },
    ResourceDef {
        name: "material",
        doc: "Physically based 3D material.",
        fields: fields! {
            "Color. With an alpha below 1 and no `transparency`, the material is `blend`." albedo: Color = "\"#ffffff\"";
            "Color image." albedo_texture: Asset = "\"\"";
            "0 plastic, 1 metal." metallic: Float = "0";
            "0 mirror, 1 matte." roughness: Float = "0.8";
            "Image with roughness in green and metallic in blue." metallic_roughness_texture: Asset = "\"\"";
            "Tangent space normal map." normal_texture: Asset = "\"\"";
            "Strength of the normal map." normal_scale: Float = "1";
            "Glow color." emission: Color = "\"#000000\"";
            "Glow strength." emission_energy: Float = "1";
            "Glow image." emission_texture: Asset = "\"\"";
            "opaque, mask, blend or add." transparency: Str = "\"opaque\"";
            "Pixels less opaque than this are cut in `mask`." alpha_cutoff: Float = "0.5";
            "Ignore lights." unshaded: Bool = "false";
            "Most light that lamps together give it, 0 for no limit. Up to half of it nothing changes, above that it levels off, so that light skin keeps its features beside a fire. Sun and ambient light are not limited. 2 to 4 suits people." lamp_limit: Float = "0";
            "Draw both sides." double_sided: Bool = "false";
            "Repeat of the images." uv_scale: Vec2 = "[1, 1]";
            "Shift of the images." uv_offset: Vec2 = "[0, 0]";
            "Map images by world position instead of UVs." triplanar: Bool = "false";
            "Sampling: linear or nearest." filter: Str = "\"linear\"";
            "WGSL file with `fn surface(in: SurfaceIn, base: Surface) -> Surface`, and optionally `displace` to move vertices. See docs/RENDERING.md." shader: Asset = "\"\"";
            "Up to 16 numbers, vectors or colors for the shader, by name in alphabetical order." params: Map = "{}";
            "On a model of a file: keep the colors and images of the file, and only add `shader`, `params` and `lamp_limit`." keep: Bool = "false";
        },
        items: None,
        example: r##"{"albedo": "#c84", "roughness": 0.6}"##,
    },
    ResourceDef {
        name: "shader2d",
        doc: "Custom 2D shading.",
        fields: fields! {
            "WGSL file with `fn fragment(in: FragmentIn, color: vec4<f32>) -> vec4<f32>`. See docs/RENDERING.md." shader: Asset = "\"\"";
            "Up to 16 values, by name in alphabetical order." params: Map = "{}";
        },
        items: None,
        example: r#"{"shader": "shaders/water.wgsl", "params": {"speed": 2}}"#,
    },
    ResourceDef {
        name: "environment",
        doc: "Look of a 3D scene.",
        fields: fields! {
            "color, gradient or physical (a sky with a sun disc)." background: Str = "\"gradient\"";
            "Background of `color`." background_color: Color = "\"#4d4d4d\"";
            "Sky above." sky_top: Color = "\"#4a7dbf\"";
            "Sky at the horizon." sky_horizon: Color = "\"#b8cde0\"";
            "Clouds in a `gradient` sky, 0..1: 0 none, 0.3 a fine day, 1 no gap. They move with the wind." sky_clouds: Float = "0";
            "Disc and glow of the first sun in a `gradient` sky, 0..1. With a weak pale sun it is a moon." sky_sun: Float = "0";
            "Stars in a `gradient` sky, 0..1." sky_stars: Float = "0";
            "Below the horizon." ground_color: Color = "\"#5a5248\"";
            "Ambient light color; black uses the sky." ambient_color: Color = "\"#000000\"";
            "Ambient light strength." ambient_energy: Float = "0.8";
            "Fog." fog_enabled: Bool = "false";
            "Fog color." fog_color: Color = "\"#b8cde0\"";
            "Fog thickness per metre." fog_density: Float = "0.01";
            "Fog takes the color of the sky behind it instead of `fog_color`, 0..1, and far things get bluer before they get pale: the haze of a wide country." fog_sky: Float = "0";
            "Fog that settles below this height; 0 thickness is off." fog_height: Float = "0";
            "Thickness of the settled fog." fog_height_density: Float = "0";
            "What is drawn: light, color (of the surfaces, without light) or normals (of the world, 0.5 for 0). For making pictures of models." show: Str = "\"light\"";
            "none, reinhard, aces or agx." tonemap: Str = "\"aces\"";
            "Brightness." exposure: Float = "1";
            "Glow strength around bright parts." bloom_intensity: Float = "0";
            "Brightness where glow starts. 2D colors end at 1, so use less than 1 there." bloom_threshold: Float = "1";
            "Darker corners, 0..1." vignette: Float = "0";
            "Contact shadows, 0..1." ssao_intensity: Float = "0";
            "1 is unchanged." contrast: Float = "1";
            "1 is unchanged." saturation: Float = "1";
            "Color of the shadows of the finished picture; white leaves them. Pale colors are enough." shadow_tint: Color = "\"#ffffff\"";
            "Color of its bright parts, the same way." light_tint: Color = "\"#ffffff\"";
            "Makes fine lines clearer without bright rims, 0..1." sharpness: Float = "0";
            "Fine grain of film, strongest in the middle tones, 0..1." grain: Float = "0";
            "Where the wind blows, in degrees: 0 is -z, 90 is +x. For `wind` in shaders and for clouds." wind_direction: Float = "60";
            "Speed of gusts and clouds in metres per second." wind_speed: Float = "6";
            "How much sun passing clouds take away, 0..1. 0 is a clear sky." cloud_shadows: Float = "0";
            "How wet rain has made the world, 0..1. Only shaders that ask for `g.wind.w` show it." wetness: Float = "0";
        },
        items: None,
        example: r##"{"sky_top": "#1b2a4a", "fog_enabled": true, "bloom_intensity": 0.3}"##,
    },
    ResourceDef {
        name: "lens",
        doc: "What a real camera does to the picture: glass and film. An empty map is a perfect eye and costs nothing. See docs/RENDERING.md.",
        fields: fields! {
            "How far the lens is closed: 1.4 leaves only a thin layer sharp, 16 nearly everything. 0 is sharp everywhere." f_stop: Float = "0";
            "Metres from the camera to what is sharp." focus: Float = "10";
            "Height of the picture on the film in millimetres. With the camera's `fov` it gives the focal length, `film_height / 2 / tan(fov / 2)`, and a larger film blurs more: 24 is 35 mm film, 56 a roll film, 7.5 cine film of 16 mm." film_height: Float = "24";
            "Width by height of the picture on the film: the middle of the window has it, and around it is black. 0 fills the window." aspect: Float = "0";
            "Straight blades of the opening, which lights out of focus show; below 3 it is round." blades: Int = "0";
            "Anamorphic glass: lights out of focus are this many times higher than wide." squeeze: Float = "1";
            "Stops brighter, or darker below 0." exposure: Float = "0";
            "Bends straight lines, -1..1: above 0 outwards as wide lenses do, below 0 inwards." bend: Float = "0";
            "Red and blue edges towards the corners, 1 as of old glass." fringes: Float = "0";
            "Blur of the whole picture in percent of its width." softness: Float = "0";
            "Darker corners, 0..1." corners: Float = "0";
            "Glow around lights that comes back from the back of the film: 0.3 on film of the present, 1 on old film without a backing." halation: Float = "0";
            "Its size in percent of the width: 0.6 on 35 mm film, 1.2 on 16 mm." halation_size: Float = "0.6";
            "Its color." halation_color: Color = "[1, 0.22, 0.04, 1]";
            "How colors and contrast come out; empty is no film. portrait, vivid, gold, green, tungsten, daylight, slide_vivid, slide, bleach, expired, or black and white: mono, mono_fine, mono_hard, mono_red (through a red filter)." film: Str = "\"\"";
            "Mixes the film with the picture without it, 0..1." film_strength: Float = "1";
            "Grain of the film, 0..1.5." grain: Float = "0";
            "Size of a grain in percent of the width: 0.1 on 35 mm film, 0.25 on 16 mm." grain_size: Float = "0.11";
        },
        items: None,
        example: r##"{"f_stop": 2.8, "focus": 6, "film": "mono", "grain": 0.2}"##,
    },
    ResourceDef {
        name: "synth",
        doc: "Sound effect made from numbers, so games have audio without files. See docs/AUDIO.md.",
        fields: fields! {
            "Ready sound to start from; the other fields then change it. Names: jump, double_jump, coin, hit, hurt, explosion, laser, footstep, power_up, power_down, ui_click, ui_hover, ui_confirm, ui_back, ui_error, whoosh, bounce, splash, door, engine, heartbeat, kick, snare, hihat, bass, lead, pad, pluck, bell, organ, violin, clarinet, harmonica, accordion, tamburica." preset: Str = "\"\"";
            "sine, square, saw, triangle, noise, harmonics (the sines of `partials`) or string (plucked)." wave: Str = "\"square\"";
            "Start pitch in hertz." freq: Float = "440";
            "End pitch in hertz; 0 keeps the pitch." freq_end: Float = "0";
            "Seconds the pitch takes from `freq` to `freq_end`; 0 uses the whole sound. Short times make kicks and punches." freq_time: Float = "0";
            "Notes to step through as frequency factors, for arpeggios." arp: List = "[]";
            "Seconds per `arp` note; 0 spreads them over the sound." arp_time: Float = "0";
            "Start the `arp` again after its last note instead of staying on it." arp_loop: Bool = "false";
            "Seconds to full volume." attack: Float = "0.005";
            "Seconds at full volume." hold: Float = "0.05";
            "Seconds from full volume down to `sustain`." decay: Float = "0.2";
            "Volume after the decay, 0..1. Above 0 a music note sounds until it ends." sustain: Float = "0";
            "Seconds to silence after the note ends, when `sustain` is above 0." release: Float = "0.05";
            "Pulse width of `square`, 0..1." duty: Float = "0.5";
            "Vibrato as [hertz, depth 0..1]." vibrato: Vec2 = "[0, 0]";
            "Seconds before the vibrato sets in, as a player does on a long note; 0 is at once." vibrato_delay: Float = "0";
            "For `harmonics`: the loudness of the 1st, 2nd, 3rd... harmonic." partials: List = "[]";
            "For `harmonics`: where the body of an instrument rings, as [[hertz, strength], ...]." formants: List = "[]";
            "Second oscillator this many cents higher, for a wide sound; 0 is off." detune: Float = "0";
            "Frequency modulation as [frequency factor, strength]: whole factors sound like brass, others like bells." fm: Vec2 = "[0, 0]";
            "Share of noise mixed in, 0..1." noise: Float = "0";
            "Low pass in hertz; 0 is off." low_pass: Float = "0";
            "Low pass at the end of the sound; 0 keeps it." low_pass_end: Float = "0";
            "Emphasis at the low pass frequency, 0..1." resonance: Float = "0";
            "High pass in hertz; 0 is off." high_pass: Float = "0";
            "Distortion, 0..1." drive: Float = "0";
            "Echo as [seconds, strength 0..0.95]." echo: Vec2 = "[0, 0]";
            "Gain of the whole sound with its layers, 0..1." volume: Float = "0.5";
            "For steady sounds such as engines: a looping player starts the next round this many seconds before the end, so the fades cross." overlap: Float = "0";
            "Stereo place, -1 left to 1 right." pan: Float = "0";
            "Seconds of silence before it starts, mostly for `layers`." delay: Float = "0";
            "More synth maps played together with this one, such as the boom under the noise of an explosion." layers: List = "[]";
            "Different seeds give different noise." seed: Int = "0";
        },
        items: None,
        example: r#"{"wave": "square", "freq": 600, "freq_end": 1200, "decay": 0.15}"#,
    },
    ResourceDef {
        name: "music",
        doc: "Song written as rows of notes. See docs/AUDIO.md.",
        fields: fields! {
            "Beats per minute." tempo: Float = "120";
            "Steps per beat; 4 makes each step a sixteenth note." steps: Int = "4";
            "Delay of every second step, 0..0.5 of a step." swing: Float = "0";
            "Synth maps by name. `{\"preset\": \"kick\"}` is enough." instruments: Map = "{}";
            "Patterns by name: {instrument: \"C4 - E4 . G4+B4! x\"}. `-` holds the note, `.` rests, `+` joins a chord, `!` is louder, `?` softer, `x` plays the instrument at its own pitch, `|` is only for reading. Shorter rows repeat until the longest row ends." patterns: Map = "{}";
            "Pattern names in playing order; several at once as \"drums+tune\". Empty plays each pattern once, by name." order: List = "[]";
            "Entry of `order` that a looping player returns to, so the entries before it are an intro." loop_from: Int = "0";
            "Semitones added to every note." transpose: Int = "0";
            "Gain, 0..1." volume: Float = "0.5";
        },
        items: None,
        example: r#"{"tempo": 110, "instruments": {"bass": {"preset": "bass"}, "drum": {"preset": "kick"}}, "patterns": {"a": {"bass": "C2 - . C2 G1 - . .", "drum": "x . . ."}}, "order": ["a", "a"]}"#,
    },
    ResourceDef {
        name: "mesh",
        doc: "Vertices of a custom mesh.",
        fields: fields! {
            "[[x, y, z], ...]" positions: List = "[]";
            "[[x, y, z], ...]; computed when empty." normals: List = "[]";
            "[[u, v], ...]" uvs: List = "[]";
            "One color per vertex." colors: List = "[]";
            "Four numbers from 0 to 1 per vertex: how much light from all around arrives, and three for the project's shader: of low plants the height / 4 m, and how the ground under them rises along x and along z, / 4 + 0.5; see `bent` in RENDERING.md." shades: List = "[]";
            "Three per triangle, counter-clockwise from the front; empty uses the positions in order." indices: List = "[]";
            "[{\"count\", \"off\"}, ...], from fine to coarse: only the first `count` indices are drawn where `off` metres are too small to see, such as a roof without its single tiles. `{\"indices\", \"off\"}` draws triangles of its own there instead, such as a plant with fewer and larger leaves." far: List = "[]";
        },
        items: None,
        example: r#"{"positions": [[0, 0, 0], [1, 0, 0], [0, 1, 0]]}"#,
    },
];

pub fn resource_def(name: &str) -> Option<&'static ResourceDef> {
    RESOURCES.iter().find(|r| r.name == name)
}

impl ResourceDef {
    /// Check field names and types and apply declared types. Defaults are not filled in.
    pub fn check(&self, v: Value) -> Result<Value, String> {
        let Some(m) = v.as_map() else {
            return Err(format!("{} must be a map such as {}", self.name, self.example));
        };
        let mut out = std::collections::BTreeMap::new();
        for (k, item) in m {
            let item = item.clone();
            let checked = if let Some(items) = self.items {
                resource_def(items).unwrap().check(item).map_err(|e| format!("{k}: {e}"))?
            } else {
                match self.fields.iter().find(|f| f.name.trim_start_matches("r#") == k) {
                    Some(f) => item.coerce(f.ty).map_err(|e| format!("{k}: {e}"))?,
                    None => {
                        let names: Vec<_> = self.fields.iter().map(|f| f.name.trim_start_matches("r#")).collect();
                        let hint = suggest(k, names.iter().copied()).map(|s| format!(" Did you mean `{s}`?")).unwrap_or_default();
                        return Err(format!("{} has no field `{k}`.{hint} Fields: {}", self.name, names.join(", ")));
                    }
                }
            };
            out.insert(k.clone(), checked);
        }
        Ok(out.into())
    }

    /// Field of a checked resource, or its default.
    pub fn field(&self, v: &Value, name: &str) -> Value {
        match v.field(name) {
            Value::Nil => self
                .fields
                .iter()
                .find(|f| f.name.trim_start_matches("r#") == name)
                .map(|f| Value::from_json(&serde_json::from_str(f.default).unwrap()).coerce(f.ty).unwrap())
                .unwrap_or_default(),
            x => x.clone(),
        }
    }
}

/// Remove `//` and `/* */` comments outside strings, keeping line numbers.
pub fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_str = false;
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'/') {
            while chars.peek().is_some_and(|c| *c != '\n') {
                chars.next();
            }
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut prev = ' ';
            for c in chars.by_ref() {
                if c == '\n' {
                    out.push('\n');
                }
                if prev == '*' && c == '/' {
                    break;
                }
                prev = c;
            }
        } else {
            out.push(c);
        }
    }
    out
}
