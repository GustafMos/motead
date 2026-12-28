#![forbid(unsafe_code)]
//! Sound for Mote. [`Audio`] is the module that the game sees: it decides what is playing from
//! ticks alone, so the game behaves the same with or without sound. Each tick it describes the
//! wanted sound as a [`mixer::Frame`]; a [`Mixer`] in a sound device, a web page or a test turns
//! that into samples. Usage and formats: docs/AUDIO.md.
//!
//! `game.rs` rules of playing · `mixer.rs` + `fx.rs` sound · `clip.rs` files and decoding ·
//! `synth.rs`, `presets.rs`, `music.rs` sound from numbers · `analyze.rs` ears for agents ·
//! `device.rs` desktop output · `voice/` players who talk to each other.

pub mod analyze;
pub mod clip;
#[cfg(feature = "device")]
mod device;
mod fx;
mod game;
pub mod mixer;
pub mod music;
mod presets;
#[cfg(not(target_arch = "wasm32"))]
pub mod record;
pub mod synth;
pub mod voice;

pub use analyze::analyze;
pub use game::Audio;
pub use mixer::Mixer;
pub use synth::presets;

/// Decibels to a factor. -80 and below is silence.
pub fn db_to_gain(db: f64) -> f64 {
    if db <= -80.0 { 0.0 } else { libm::pow(10.0, db / 20.0) }
}
/// Factor to decibels, not below -80.
pub fn gain_to_db(gain: f64) -> f64 {
    if gain <= 1e-4 { -80.0 } else { 20.0 * libm::log10(gain) }
}

/// Stereo sound as a 16 bit WAV file.
pub fn wav(left: &[f32], right: &[f32], rate: u32) -> Vec<u8> {
    let size = left.len() as u32 * 4;
    let mut o = Vec::with_capacity(44 + size as usize);
    o.extend(b"RIFF");
    o.extend((36 + size).to_le_bytes());
    o.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    o.extend(rate.to_le_bytes());
    o.extend((rate * 4).to_le_bytes());
    o.extend(b"\x04\0\x10\0data");
    o.extend(size.to_le_bytes());
    for (l, r) in left.iter().zip(right) {
        for x in [l, r] {
            o.extend(((x * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
        }
    }
    o
}
