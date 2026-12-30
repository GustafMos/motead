//! Ready synth maps: sound effects first, then instruments for the `music` resource.
//! Tuned by `analyze`; effects peak near -9 dB so that several fit together.

use mote_core::resources::resource_def;
use mote_core::Value;

pub static PRESETS: &[(&str, &str)] = &[
    ("jump", r#"{"wave": "square", "duty": 0.3, "freq": 260, "freq_end": 680, "hold": 0.04, "decay": 0.16, "low_pass": 5000, "volume": 0.4}"#),
    ("double_jump", r#"{"wave": "square", "duty": 0.3, "freq": 380, "freq_end": 1050, "hold": 0.03, "decay": 0.15, "low_pass": 6500, "volume": 0.4}"#),
    ("coin", r#"{"wave": "square", "freq": 988, "arp": [1, 1.335], "arp_time": 0.07, "hold": 0.07, "decay": 0.38, "low_pass": 9000, "volume": 0.35}"#),
    ("hit", r#"{"wave": "square", "freq": 320, "freq_end": 70, "freq_time": 0.07, "attack": 0.001, "hold": 0.01, "decay": 0.12, "drive": 0.3, "low_pass": 3500, "volume": 0.36,
        "layers": [{"wave": "noise", "attack": 0.001, "hold": 0.01, "decay": 0.07, "low_pass": 5000, "high_pass": 300, "volume": 0.7}]}"#),
    ("hurt", r#"{"wave": "saw", "freq": 420, "freq_end": 110, "hold": 0.05, "decay": 0.22, "vibrato": [28, 0.08], "low_pass": 3200, "drive": 0.25, "noise": 0.12, "volume": 0.42}"#),
    ("explosion", r#"{"wave": "noise", "attack": 0.002, "hold": 0.06, "decay": 1.1, "low_pass": 4200, "low_pass_end": 160, "drive": 0.55, "volume": 0.32,
        "layers": [{"wave": "sine", "freq": 130, "freq_end": 34, "freq_time": 0.25, "attack": 0.001, "hold": 0.06, "decay": 0.6, "drive": 0.35, "volume": 0.8},
                   {"wave": "noise", "attack": 0.001, "hold": 0, "decay": 0.05, "high_pass": 1500, "volume": 0.5}]}"#),
    ("laser", r#"{"wave": "saw", "freq": 1900, "freq_end": 180, "freq_time": 0.2, "attack": 0.002, "hold": 0.03, "decay": 0.2, "detune": 14, "low_pass": 8000, "volume": 0.4}"#),
    ("footstep", r#"{"wave": "noise", "attack": 0.002, "hold": 0.004, "decay": 0.07, "low_pass": 1500, "low_pass_end": 500, "high_pass": 120, "volume": 0.45,
        "layers": [{"wave": "sine", "freq": 130, "freq_end": 62, "freq_time": 0.03, "attack": 0.001, "hold": 0, "decay": 0.06, "volume": 0.7}]}"#),
    ("power_up", r#"{"wave": "square", "duty": 0.35, "freq": 392, "arp": [1, 1.26, 1.498, 2, 2.52, 2.997, 4], "arp_time": 0.055, "hold": 0.36, "decay": 0.3, "low_pass": 7000, "echo": [0.11, 0.3], "volume": 0.36}"#),
    ("power_down", r#"{"wave": "square", "duty": 0.35, "freq": 784, "arp": [1, 0.84, 0.667, 0.5, 0.42, 0.333], "arp_time": 0.075, "hold": 0.4, "decay": 0.25, "low_pass": 4500, "volume": 0.38}"#),
    ("ui_click", r#"{"wave": "sine", "freq": 1500, "freq_end": 700, "freq_time": 0.015, "attack": 0.001, "hold": 0.003, "decay": 0.035, "volume": 0.4,
        "layers": [{"wave": "noise", "attack": 0.0005, "hold": 0, "decay": 0.006, "high_pass": 3000, "volume": 0.3}]}"#),
    ("ui_hover", r#"{"wave": "sine", "freq": 900, "attack": 0.003, "hold": 0.004, "decay": 0.04, "volume": 0.2}"#),
    ("ui_confirm", r#"{"wave": "triangle", "freq": 660, "arp": [1, 1.498], "arp_time": 0.07, "attack": 0.003, "hold": 0.08, "decay": 0.22, "fm": [2, 0.5], "volume": 0.4}"#),
    ("ui_back", r#"{"wave": "triangle", "freq": 660, "arp": [1, 0.667], "arp_time": 0.06, "attack": 0.003, "hold": 0.06, "decay": 0.14, "fm": [2, 0.4], "volume": 0.38}"#),
    ("ui_error", r#"{"wave": "square", "freq": 175, "arp": [1, 1, 0.89], "arp_time": 0.09, "attack": 0.003, "hold": 0.18, "decay": 0.12, "detune": 35, "low_pass": 1800, "volume": 0.42}"#),
    ("whoosh", r#"{"wave": "noise", "attack": 0.12, "hold": 0.02, "decay": 0.26, "low_pass": 900, "low_pass_end": 3200, "resonance": 0.55, "high_pass": 250, "volume": 0.8}"#),
    ("bounce", r#"{"wave": "sine", "freq": 210, "freq_end": 420, "freq_time": 0.1, "attack": 0.002, "hold": 0.02, "decay": 0.16, "fm": [1, 0.6], "volume": 0.42}"#),
    ("splash", r#"{"wave": "noise", "attack": 0.01, "hold": 0.05, "decay": 0.55, "low_pass": 6500, "low_pass_end": 700, "high_pass": 350, "volume": 0.55,
        "layers": [{"wave": "sine", "freq": 320, "freq_end": 900, "freq_time": 0.12, "delay": 0.08, "attack": 0.005, "hold": 0.02, "decay": 0.12, "volume": 0.4}]}"#),
    ("door", r#"{"wave": "saw", "freq": 70, "freq_end": 95, "attack": 0.05, "hold": 0.15, "decay": 0.25, "vibrato": [17, 0.25], "low_pass": 900, "resonance": 0.4, "noise": 0.2, "volume": 0.45,
        "layers": [{"wave": "sine", "freq": 120, "freq_end": 50, "freq_time": 0.05, "delay": 0.36, "attack": 0.001, "hold": 0.01, "decay": 0.16, "drive": 0.3, "volume": 0.9},
                   {"wave": "noise", "delay": 0.36, "attack": 0.001, "hold": 0, "decay": 0.06, "low_pass": 1500, "volume": 0.6}]}"#),
    ("engine", r#"{"wave": "saw", "freq": 60, "attack": 0.04, "hold": 1.975, "decay": 0.04, "overlap": 0.055, "detune": 20, "noise": 0.1, "low_pass": 700, "drive": 0.4, "volume": 0.25}"#),
    ("heartbeat", r#"{"wave": "sine", "freq": 72, "freq_end": 42, "freq_time": 0.08, "attack": 0.004, "hold": 0.02, "decay": 0.14, "drive": 0.3, "volume": 0.5,
        "layers": [{"wave": "sine", "freq": 62, "freq_end": 38, "freq_time": 0.08, "delay": 0.22, "attack": 0.004, "hold": 0.02, "decay": 0.16, "drive": 0.3, "volume": 0.7}]}"#),
    ("kick", r#"{"wave": "sine", "freq": 170, "freq_end": 48, "freq_time": 0.06, "attack": 0.001, "hold": 0.03, "decay": 0.26, "drive": 0.3, "volume": 0.52,
        "layers": [{"wave": "noise", "attack": 0.0005, "hold": 0, "decay": 0.008, "high_pass": 1000, "volume": 0.25}]}"#),
    ("snare", r#"{"wave": "noise", "attack": 0.001, "hold": 0.01, "decay": 0.17, "high_pass": 900, "low_pass": 9000, "volume": 0.36,
        "layers": [{"wave": "triangle", "freq": 240, "freq_end": 170, "freq_time": 0.04, "attack": 0.001, "hold": 0.01, "decay": 0.1, "volume": 0.9}]}"#),
    ("hihat", r#"{"wave": "noise", "attack": 0.0005, "hold": 0.002, "decay": 0.05, "high_pass": 7000, "volume": 0.3}"#),
    ("bass", r#"{"wave": "saw", "freq": 65.41, "attack": 0.004, "hold": 0.02, "decay": 0.25, "sustain": 0.55, "release": 0.06, "low_pass": 1400, "low_pass_end": 350, "resonance": 0.25, "drive": 0.2, "volume": 0.5}"#),
    ("lead", r#"{"wave": "square", "duty": 0.35, "freq": 261.63, "attack": 0.006, "hold": 0.03, "decay": 0.2, "sustain": 0.6, "release": 0.08, "detune": 6, "vibrato": [5.5, 0.004], "low_pass": 4500, "volume": 0.3}"#),
    ("pad", r#"{"wave": "saw", "freq": 261.63, "attack": 0.25, "hold": 0, "decay": 0.5, "sustain": 0.75, "release": 0.5, "detune": 11, "low_pass": 1600, "volume": 0.34}"#),
    ("pluck", r#"{"wave": "triangle", "freq": 261.63, "attack": 0.002, "hold": 0.005, "decay": 0.5, "fm": [3, 0.6], "volume": 0.4}"#),
    ("bell", r#"{"wave": "sine", "freq": 523.25, "attack": 0.002, "hold": 0, "decay": 1.4, "fm": [3.5, 1.4], "volume": 0.32}"#),
    ("organ", r#"{"wave": "sine", "freq": 261.63, "attack": 0.01, "hold": 0, "decay": 0.1, "sustain": 0.9, "release": 0.06, "volume": 0.25,
        "layers": [{"wave": "sine", "freq": 523.25, "attack": 0.01, "hold": 0, "decay": 0.1, "sustain": 0.9, "release": 0.06, "volume": 0.5},
                   {"wave": "sine", "freq": 784.88, "attack": 0.01, "hold": 0, "decay": 0.1, "sustain": 0.9, "release": 0.06, "volume": 0.3}]}"#),
    ("violin", r#"{"wave": "harmonics", "freq": 261.63, "partials": [1.0, 0.536, 0.372, 0.287, 0.235, 0.199, 0.174, 0.154, 0.138, 0.126, 0.116, 0.107, 0.099, 0.093, 0.087, 0.082, 0.078, 0.074, 0.071, 0.067], "formants": [[420, 1.8], [2800, 1.8]], "attack": 0.05, "hold": 0, "decay": 0.5, "sustain": 0.85, "release": 0.2, "vibrato": [5.8, 0.007], "vibrato_delay": 0.18, "low_pass": 9000, "high_pass": 180, "volume": 0.6,
        "layers": [{"wave": "noise", "attack": 0.05, "hold": 0, "decay": 0.5, "sustain": 0.85, "release": 0.2, "high_pass": 2000, "low_pass": 6000, "volume": 0.012}]}"#),
    ("clarinet", r#"{"wave": "harmonics", "freq": 261.63, "partials": [1.0, 0.025, 0.299, 0.013, 0.17, 0.008, 0.118, 0.006, 0.089, 0.005, 0.072, 0.004, 0.06, 0.004, 0.051], "attack": 0.035, "hold": 0, "decay": 0.4, "sustain": 0.9, "release": 0.12, "vibrato": [5.0, 0.002], "vibrato_delay": 0.4, "low_pass": 3200, "volume": 0.55,
        "layers": [{"wave": "noise", "attack": 0.035, "hold": 0, "decay": 0.4, "sustain": 0.9, "release": 0.12, "high_pass": 1500, "low_pass": 4000, "volume": 0.008}]}"#),
    ("harmonica", r#"{"wave": "harmonics", "freq": 261.63, "partials": [1, 0.7, 0.6, 0.45, 0.4, 0.3, 0.22, 0.18, 0.14, 0.1], "attack": 0.05, "hold": 0, "decay": 0.3, "sustain": 0.85, "release": 0.08, "vibrato": [4.6, 0.004], "vibrato_delay": 0.3, "low_pass": 4200, "high_pass": 300, "volume": 0.4,
        "layers": [{"wave": "harmonics", "freq": 263.2, "partials": [1, 0.7, 0.6, 0.45, 0.4, 0.3, 0.22, 0.18, 0.14, 0.1], "attack": 0.05, "hold": 0, "decay": 0.3, "sustain": 0.85, "release": 0.08, "seed": 2, "low_pass": 4200, "high_pass": 300, "volume": 0.9},
                   {"wave": "noise", "attack": 0.05, "hold": 0, "decay": 0.3, "sustain": 0.85, "release": 0.08, "high_pass": 900, "low_pass": 3000, "volume": 0.025}]}"#),
    ("accordion", r#"{"wave": "harmonics", "freq": 261.63, "partials": [1.0, 0.574, 0.415, 0.33, 0.276, 0.238, 0.211, 0.189, 0.172, 0.158, 0.147, 0.137, 0.128, 0.121, 0.115, 0.109, 0.104], "attack": 0.06, "hold": 0, "decay": 0.3, "sustain": 0.9, "release": 0.1, "low_pass": 3600, "high_pass": 150, "volume": 0.4,
        "layers": [{"wave": "harmonics", "freq": 260.6, "partials": [1.0, 0.574, 0.415, 0.33, 0.276, 0.238, 0.211, 0.189, 0.172, 0.158, 0.147, 0.137, 0.128, 0.121, 0.115, 0.109, 0.104], "attack": 0.06, "hold": 0, "decay": 0.3, "sustain": 0.9, "release": 0.1, "seed": 2, "low_pass": 3600, "high_pass": 150, "volume": 0.8},
                   {"wave": "harmonics", "freq": 262.8, "partials": [1.0, 0.574, 0.415, 0.33, 0.276, 0.238, 0.211, 0.189, 0.172, 0.158, 0.147, 0.137, 0.128, 0.121, 0.115, 0.109, 0.104], "attack": 0.06, "hold": 0, "decay": 0.3, "sustain": 0.9, "release": 0.1, "seed": 3, "low_pass": 3600, "high_pass": 150, "volume": 0.8}]}"#),
    ("tamburica", r#"{"wave": "string", "freq": 261.63, "attack": 0.002, "hold": 0, "decay": 1.2, "sustain": 0.4, "release": 0.08, "high_pass": 150, "volume": 0.6}"#),
];

/// One preset as a checked synth map.
pub fn preset(name: &str) -> Option<Value> {
    let text = PRESETS.iter().find(|p| p.0 == name)?.1;
    let json = serde_json::from_str(text).expect("preset JSON");
    Some(resource_def("synth").expect("synth schema").check(Value::from_json(&json)).expect("valid preset"))
}
