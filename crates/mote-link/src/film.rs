//! Writes pictures and sound as a film: with FFmpeg into one file, or as PNG and WAV into a folder.

use crate::{command, output, program, rsmps};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

pub struct Film {
    to: PathBuf,
    fps: u32,
    size: (u32, u32),
    count: usize,
    /// FFmpeg, taking pictures; none for a folder.
    encoder: Option<Child>,
}

impl Film {
    /// `to` ends in .mp4 (small, plays everywhere) or .mov (ProRes, for cutting); otherwise it is a folder.
    pub fn new(to: &Path, fps: u32, size: (u32, u32)) -> Result<Film, String> {
        let fail = |e: std::io::Error| format!("{}: {e}", to.display());
        let ext = to.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut f = Film { to: to.into(), fps, size, count: 0, encoder: None };
        let codec: &[&str] = match ext.as_str() {
            "mp4" => &["-c:v", "libx264", "-crf", "16", "-preset", "medium", "-pix_fmt", "yuv420p"],
            "mov" => &["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"],
            "" => {
                if to.is_dir() && std::fs::read_dir(to).map_err(fail)?.flatten().any(|e| !Self::own(&e.file_name().to_string_lossy())) {
                    return Err(format!("{} holds other files; name a new folder", to.display()));
                }
                std::fs::create_dir_all(to).map_err(fail)?;
                for e in std::fs::read_dir(to).map_err(fail)?.flatten() {
                    std::fs::remove_file(e.path()).map_err(fail)?;
                }
                return Ok(f);
            }
            e => return Err(format!("`.{e}` is no film; use .mp4, .mov or the name of a folder")),
        };
        if size.0 % 2 + size.1 % 2 > 0 {
            return Err(format!("a film needs an even size, not {}x{}", size.0, size.1));
        }
        if let Some(d) = to.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d).map_err(fail)?;
        }
        let mut c = command(&program("ffmpeg")?);
        c.args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", size.0, size.1), "-r", &fps.to_string(), "-i", "-"]);
        // Without these marks players guess the colors, and guess differently.
        c.args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]).args(codec).arg(f.part("video"));
        f.encoder = Some(c.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().map_err(|e| format!("ffmpeg: {e}"))?);
        Ok(f)
    }

    fn own(name: &str) -> bool {
        name == "sound.wav" || name.starts_with("frame_") && name.ends_with(".png")
    }

    /// A file beside the film that is gone at the end.
    fn part(&self, what: &str) -> PathBuf {
        let ext = if what == "sound" { "wav".into() } else { self.to.extension().unwrap_or_default().to_string_lossy().into_owned() };
        self.to.with_extension(format!("{what}.{}.{ext}", std::process::id()))
    }

    /// Straight RGBA, from the top; `png` is only asked for a folder.
    pub fn picture(&mut self, rgba: &[u8], png: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<(), String> {
        match &mut self.encoder {
            Some(c) => c.stdin.as_mut().expect("piped").write_all(rgba).map_err(|_| "ffmpeg has stopped; its message is above")?,
            None => {
                let f = self.to.join(format!("frame_{:05}.png", self.count));
                std::fs::write(&f, png()?).map_err(|e| format!("{}: {e}", f.display()))?;
            }
        }
        self.count += 1;
        Ok(())
    }

    /// Add the sound and, if there is one, send all of it through a graph of RSMPS.
    pub fn finish(mut self, wav: &[u8], look: Option<&Path>) -> Result<(), String> {
        let fail = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        let Some(mut c) = self.encoder.take() else {
            let f = self.to.join("sound.wav");
            std::fs::write(&f, wav).map_err(|e| fail(&f, e))?;
            return if look.is_some() { Err("a look needs a film: -o film.mp4 or film.mov".into()) } else { Ok(()) };
        };
        let (video, sound, both) = (self.part("video"), self.part("sound"), self.part("both"));
        let done = (|| {
            drop(c.stdin.take());
            if !c.wait().is_ok_and(|s| s.success()) {
                return Err("ffmpeg could not write the pictures; its message is above".to_string());
            }
            std::fs::write(&sound, wav).map_err(|e| fail(&sound, e))?;
            let mut c = command(&program("ffmpeg")?);
            c.args(["-y", "-loglevel", "error", "-i"]).arg(&video).arg("-i").arg(&sound).args(["-c:v", "copy"]);
            c.args(if self.to.extension().is_some_and(|e| e == "mov") { ["-c:a", "pcm_s16le"] } else { ["-c:a", "aac"] }).args(["-b:a", "256k", "-movflags", "+faststart"]).arg(&both);
            output(c, Path::new("."), 3600)?;
            match look {
                Some(l) => rsmps::look(&absolute(l)?, &absolute(&both)?, &absolute(&self.to)?, self.fps, self.size).or_else(|e| {
                    std::fs::rename(&both, &self.to).map_err(|e| fail(&self.to, e))?;
                    Err(format!("{e}\n{} is the film without the look", self.to.display()))
                }),
                None => std::fs::rename(&both, &self.to).map_err(|e| fail(&self.to, e)),
            }
        })();
        for f in [video, sound, both] {
            crate::remove(&f);
        }
        done
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        // Given up on the way.
        if let Some(mut c) = self.encoder.take() {
            let _ = c.kill();
            let _ = c.wait();
            crate::remove(&self.part("video"));
        }
    }
}

fn absolute(p: &Path) -> Result<PathBuf, String> {
    std::path::absolute(p).map_err(|e| format!("{}: {e}", p.display()))
}
