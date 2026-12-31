//! The window and the screens of this computer, as far as a settings page needs them. Whoever owns the window fills this
//! in and does what a game asked for. It belongs to the computer and not to the game: no snapshot or replay holds it.

use crate::value::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    /// What the system calls it. The choice is kept by this name.
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Pictures a second, 0 when the system does not say.
    pub hertz: u32,
    pub main: bool,
}

/// A picture without the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    /// Width by height, cut from the middle; 0 is all that the window shows.
    pub aspect: f32,
    /// Pixels before it is cut.
    pub height: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    /// Finished ones since the start, also those that failed.
    pub count: u32,
    /// The last one.
    pub file: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// From left to right. Empty without a window.
    pub screens: Vec<Screen>,
    /// The chosen screen, also while it is unplugged. Empty: wherever the system puts the window.
    pub screen: String,
    pub fullscreen: bool,
    pub vsync: bool,
    /// The most pictures a second, 0 without a limit.
    pub max_fps: u32,
    /// Draw less while the computer runs on its battery.
    pub saver: bool,
    /// It does now. False where nobody can tell.
    pub battery: bool,
    /// A page lies over the game, so while it is paused the 3D picture behind may stay as it is. Not kept by the player.
    pub still: bool,
    /// The game wants a picture of itself in a file.
    pub picture: Option<Wanted>,
    /// What became of those it asked for.
    pub taken: Taken,
    /// The game changed something above that the window does not follow yet.
    pub asked: bool,
    /// The game wants to know which screens there are now.
    pub look: bool,
}

impl Default for Display {
    fn default() -> Self {
        Display { screens: vec![], screen: String::new(), fullscreen: false, vsync: true, max_fps: 0, saver: true, battery: false, still: false, picture: None, taken: Taken::default(), asked: false, look: false }
    }
}

impl Display {
    pub(crate) fn list(&self) -> Value {
        let one = |s: &Screen| {
            Value::from_json(&serde_json::json!({"name": s.name, "width": s.width, "height": s.height, "hertz": s.hertz, "main": s.main}))
        };
        self.screens.iter().map(one).collect::<Vec<_>>().into()
    }

    /// The lines of the file in which the player keeps this. The first one alone is what older versions wrote.
    pub fn write(&self) -> String {
        let mut out = String::from(if self.fullscreen { "fullscreen\n" } else { "window\n" });
        if !self.screen.is_empty() {
            out += &format!("screen={}\n", self.screen);
        }
        if !self.vsync {
            out += "vsync=off\n";
        }
        // Also 0, because the game may have a limit of its own that somebody took away.
        out += &format!("max_fps={}\n", self.max_fps);
        if !self.saver {
            out += "battery_saver=off\n";
        }
        out
    }

    /// Take over what was kept; lines that make no sense are passed over.
    pub fn read(&mut self, text: &str) {
        for line in text.lines().map(str::trim) {
            match line.split_once('=') {
                None if line == "fullscreen" => self.fullscreen = true,
                None if line == "window" => self.fullscreen = false,
                Some(("screen", name)) => self.screen = name.into(),
                Some(("vsync", v)) => self.vsync = v != "off",
                Some(("max_fps", n)) => self.max_fps = n.parse().map_or(0, limit),
                Some(("battery_saver", v)) => self.saver = v != "off",
                _ => {}
            }
        }
    }

    /// Is less drawn now, because of the battery?
    pub fn saves(&self) -> bool {
        self.saver && self.battery
    }
    /// The most pictures a second at this moment, 0 without a limit.
    pub fn most(&self) -> u32 {
        match (self.saves(), self.max_fps) {
            (false, n) => n,
            (true, 0) => Self::SAVED_FPS,
            (true, n) => n.min(Self::SAVED_FPS),
        }
    }
    const SAVED_FPS: u32 = 30;
}

/// Below 20 pictures a second nobody could reach the settings again.
pub(crate) fn limit(n: u32) -> u32 {
    if n == 0 { 0 } else { n.clamp(20, 1000) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen_is_read_again() {
        let d = Display { screen: r"\\.\DISPLAY2".into(), fullscreen: true, vsync: false, max_fps: 60, saver: false, ..Default::default() };
        let mut back = Display::default();
        back.read(&d.write());
        assert_eq!(back, d);
        // A file of an older version, and one that somebody broke.
        let mut old = Display::default();
        old.read("fullscreen");
        assert!(old.fullscreen && old.vsync && old.screen.is_empty());
        old.read("window\nmax_fps=many\n\0\nmax_fps=1");
        assert!(!old.fullscreen && old.max_fps == 20);
        // Somebody took away the limit that a game has by itself.
        let mut free = Display { max_fps: 60, ..Default::default() };
        free.read(&Display::default().write());
        assert_eq!(free.max_fps, 0);
    }

    #[test]
    fn a_battery_gets_fewer_pictures() {
        let mut d = Display { max_fps: 60, ..Default::default() };
        assert_eq!((d.saves(), d.most()), (false, 60));
        d.battery = true;
        assert_eq!((d.saves(), d.most()), (true, 30));
        d.max_fps = 0;
        assert_eq!(d.most(), 30);
        d.saver = false;
        assert_eq!((d.saves(), d.most()), (false, 0));
    }
}
