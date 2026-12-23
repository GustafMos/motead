//! Films of a game: a recording is played again, picture by picture, so it is smooth and in time however
//! slow the computer is.

use crate::Session;
use mote_link::film::Film;
use mote_render::{encode_png, View};
use mote_runtime::{Game, Options, Replay};
use std::path::{Path, PathBuf};

const RATE: u32 = 48000;

pub struct Take {
    pub replay: Replay,
    pub to: PathBuf,
    pub fps: u32,
    /// Width of the picture; the height follows the game's window.
    pub width: u32,
    /// Seconds.
    pub from: f64,
    pub until: Option<f64>,
    /// A graph of RSMPS that the film goes through.
    pub look: Option<PathBuf>,
}

/// Record `input`, written as for `step`, from the start of a game or of `scene`.
pub fn play(root: &Path, input: &str, scene: Option<String>) -> Result<Replay, String> {
    let mut s = Session::new(Game::open(root, Options { rewind_memory: 64 << 20, ..Default::default() })?);
    if scene.is_some() {
        s.restart(scene, None)?;
    }
    s.handle("step", serde_json::json!({"input": input}))?;
    s.game.export_replay()
}

/// Returns how it went, in words. `progress` hears of pictures done and of all.
pub fn film(root: &Path, t: &Take, mut progress: impl FnMut(u64, u64)) -> Result<String, String> {
    let mut s = Session::new(Game::open(root, Options { rewind_memory: 64 << 20, ..Default::default() })?);
    s.game.load_replay(&t.replay)?;
    let rate = s.game.world.settings.tick_rate.max(1);
    let ticks = |s: f64| (s * rate as f64).round() as u64;
    let (begin, end) = (ticks(t.from), t.until.map_or(t.replay.ticks, ticks).min(t.replay.ticks));
    if begin >= end {
        return Err(format!("nothing to film: the recording has {:.2} s, --from is {:.2} s", t.replay.ticks as f64 / rate as f64, t.from));
    }
    if !(1..=240).contains(&t.fps) {
        return Err("--fps is 1 to 240".into());
    }
    let screen = crate::screen::size(&s.game.world);
    let even = |v: f32| ((v / 2.0).round() as u32).max(1) * 2;
    let size = (even(t.width as f32), even(t.width as f32 * screen.y / screen.x));
    let mut film = Film::new(&t.to, t.fps, size)?;
    s.game.audio(|_, a| a.attach_output(RATE));
    let all = (end - begin) * t.fps as u64 / rate as u64;
    let (mut left, mut right) = (vec![], vec![]);
    let mut heard = 0u64;
    let mut done = 0;
    for tick in 0..end {
        s.game.seek(tick + 1)?;
        if let Some(r) = &mut s.renderer {
            r.after_tick(&s.game.world);
        }
        // Whole samples, without drifting away from the pictures.
        let until = (tick + 1) * RATE as u64 / rate as u64;
        let n = (until - heard) as usize;
        heard = until;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        s.game.audio(|_, a| a.render(&mut l, &mut r));
        if tick < begin {
            continue;
        }
        left.extend(l);
        right.extend(r);
        // Every picture whose time has come.
        while done < all && begin * t.fps as u64 + done * rate as u64 <= tick * t.fps as u64 {
            let i = s.film_picture(size)?;
            film.picture(&i.rgba, || encode_png(&i))?;
            done += 1;
            progress(done, all);
        }
    }
    let wrong: Vec<String> = s.game.world.log.iter().filter(|l| l.level == mote_core::world::Level::Error).take(3).map(|l| l.message.clone()).collect();
    film.finish(&mote_audio::wav(&left, &right, RATE), t.look.as_deref())?;
    let mut out = format!("{}: {:.1} s, {done} pictures of {}x{} at {} per second, with sound", t.to.display(), (end - begin) as f64 / rate as f64, size.0, size.1, t.fps);
    if let Some(l) = &t.look {
        out += &format!("; then through {}, which decides its own size", l.display());
    }
    if !wrong.is_empty() {
        out += &format!("\nThe game reported errors meanwhile: {}", wrong.join("; "));
    }
    Ok(out)
}

impl Session {
    fn film_picture(&mut self, size: (u32, u32)) -> Result<mote_render::Image, String> {
        let i = self.picture(size.0, &View::default())?;
        if (i.width, i.height) == size {
            return Ok(i);
        }
        // An odd height loses or repeats its last row.
        let row = (i.width * 4) as usize;
        let mut rgba = i.rgba;
        let last = rgba[rgba.len() - row..].to_vec();
        rgba.truncate(row * size.1 as usize);
        while rgba.len() < row * size.1 as usize {
            rgba.extend_from_slice(&last);
        }
        Ok(mote_render::Image { width: size.0, height: size.1, rgba })
    }
}
