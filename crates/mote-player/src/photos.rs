//! Pictures that a player keeps: in the folder that the system has for them, under the title of the game.

use mote_render::{encode_png, Image};
use std::path::{Path, PathBuf};

/// Cut it to an aspect, if there is one, and write it into a new file.
pub fn keep(i: Image, aspect: f32, title: &str) -> Result<PathBuf, String> {
    // The title comes from the game and must stay one folder name.
    let name: String = title.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let name = match name.trim_matches(['.', ' ']) {
        "" => "Game",
        n => n,
    };
    let folder = pictures().ok_or("this computer has no folder for pictures")?.join(name);
    let png = encode_png(&cut(i, aspect))?;
    write(&folder, &format!("{name} {}", chrono::Local::now().format("%Y-%m-%d %H-%M-%S")), &png).map_err(|e| format!("{}: {e}", folder.display()))
}

/// Never over another picture.
fn write(folder: &Path, name: &str, png: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(folder)?;
    let mut n = 1;
    loop {
        let to = folder.join(if n == 1 { format!("{name}.png") } else { format!("{name} ({n}).png") });
        match std::fs::File::create_new(&to) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(png) {
                    let _ = std::fs::remove_file(&to);
                    return Err(e);
                }
                return Ok(to);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// The middle of it, `aspect` times as wide as high; 0 leaves it whole.
fn cut(i: Image, aspect: f32) -> Image {
    if aspect <= 0.0 {
        return i;
    }
    let (w, h) = (i.width as f32, i.height as f32);
    let (cw, ch) = if w / h > aspect { ((h * aspect).round() as u32, i.height) } else { (i.width, (w / aspect).round() as u32) };
    let (cw, ch) = (cw.clamp(1, i.width), ch.clamp(1, i.height));
    let (x, y) = ((i.width - cw) / 2, (i.height - ch) / 2);
    let rgba = (y..y + ch).flat_map(|y| { let at = ((y * i.width + x) * 4) as usize; &i.rgba[at..at + cw as usize * 4] }).copied().collect();
    Image { width: cw, height: ch, rgba }
}

fn pictures() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(p) = known() {
        return Some(p);
    }
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return var("USERPROFILE").map(|h| h.join("Pictures"));
    }
    let home = var("HOME")?;
    if cfg!(target_os = "linux") {
        // Desktops name it in the language of the person.
        let config = var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("user-dirs.dirs");
        if let Some(p) = std::fs::read_to_string(config).ok().and_then(|t| named(&t, &home)) {
            return Some(p);
        }
    }
    Some(home.join("Pictures"))
}

fn named(dirs: &str, home: &Path) -> Option<PathBuf> {
    let v = dirs.lines().find_map(|l| l.trim().strip_prefix("XDG_PICTURES_DIR="))?.trim().trim_matches('"');
    match v.strip_prefix("$HOME") {
        // The home itself means that there is none.
        Some(rest) => Some(rest.trim_matches('/')).filter(|r| !r.is_empty()).map(|r| home.join(r)),
        None => Some(PathBuf::from(v)).filter(|p| p.is_absolute()),
    }
}

/// People move this folder, and OneDrive does it for them.
#[cfg(windows)]
fn known() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    const PICTURES: Guid = Guid(0x33E28130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB]);
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut std::ffi::c_void, path: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *mut std::ffi::c_void);
    }
    let mut p: *mut u16 = std::ptr::null_mut();
    // SAFETY: as documented, the system gives a string that ends in 0, or null, and it is freed in both cases.
    unsafe {
        let ok = SHGetKnownFolderPath(&PICTURES, 0, std::ptr::null_mut(), &mut p) == 0;
        let found = (ok && !p.is_null()).then(|| {
            let len = (0..).take_while(|i| *p.add(*i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len)))
        });
        CoTaskMemFree(p.cast());
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_cut_from_the_middle() {
        let i = |w: u32, h: u32| Image { width: w, height: h, rgba: (0..w * h).flat_map(|n| [(n % w) as u8, (n / w) as u8, 0, 255]).collect() };
        let c = cut(i(16, 9), 1.0);
        assert_eq!((c.width, c.height, c.rgba.len()), (9, 9, 9 * 9 * 4));
        assert_eq!(c.rgba[..2], [3, 0]);
        let c = cut(i(16, 10), 2.0);
        assert_eq!((c.width, c.height), (16, 8));
        assert_eq!(c.rgba[..2], [0, 1]);
        assert_eq!(cut(i(16, 9), 0.0).width, 16);
    }

    #[test]
    fn no_picture_replaces_another() {
        let dir = std::env::temp_dir().join(format!("mote-photos-{}", std::process::id()));
        let (a, b) = (write(&dir, "x", b"1").unwrap(), write(&dir, "x", b"2").unwrap());
        assert_ne!(a, b);
        assert_eq!(std::fs::read(a).unwrap(), b"1");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_folder_may_have_another_name() {
        let home = Path::new("/home/x");
        assert_eq!(named("# a\nXDG_PICTURES_DIR=\"$HOME/K\u{e9}pek\"\n", home), Some(home.join("K\u{e9}pek")));
        assert_eq!(named("XDG_PICTURES_DIR=\"/data/p\"", home), Some("/data/p".into()));
        assert_eq!(named("XDG_PICTURES_DIR=\"$HOME/\"", home), None);
    }
}
