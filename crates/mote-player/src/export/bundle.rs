//! Laying out the files of a release.

use super::{files, pack, player, scripts, web_player, Job};
use crate::release::{ASSEMBLIES, DOTNET};
use mote_script::project;
use std::io::Write;
use std::path::Path;

fn write(path: &Path, data: impl AsRef<[u8]>) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The game's icon as a square picture, or the engine's.
fn icon(job: &mut Job) -> Result<image::RgbaImage, String> {
    let name = &job.settings.window.icon;
    if name.is_empty() {
        job.notes.push("no icon: set window.icon in mote.toml to a square PNG".into());
        return Ok(image::RgbaImage::from_fn(256, 256, |x, y| {
            let d = (x as f32 - 128.0).hypot(y as f32 - 128.0);
            image::Rgba(if d < 100.0 { [232, 237, 246, 255] } else { [36, 44, 62, 255] })
        }));
    }
    let i = image::load_from_memory(&read(&job.root.join(name))?).map_err(|e| format!("window.icon {name}: {e}"))?.into_rgba8();
    if i.width() != i.height() || i.width() < 256 {
        job.notes.push(format!("window.icon {name} is {}x{}; a square picture of at least 256 pixels looks best", i.width(), i.height()));
    }
    Ok(i)
}

fn png(i: &image::RgbaImage, size: u32) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(vec![]);
    let filter = if i.width() < size { image::imageops::FilterType::Nearest } else { image::imageops::FilterType::Lanczos3 };
    image::imageops::resize(i, size, size, filter).write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

// ---------------------------------------------------------------- desktop

pub fn desktop(job: &mut Job, target: &str, has_scripts: bool) -> Result<(), String> {
    if job.options.dev {
        return open(job, target, has_scripts);
    }
    let exe = match &job.options.player {
        Some(p) => p.clone(),
        None => player(target, false)?,
    };
    let across = has_scripts && job.options.scripts.is_none() && target != super::host();
    let library = match &job.options.scripts {
        _ if !has_scripts || across => None,
        Some(p) => Some(p.clone()),
        None => Some(scripts(project::publish_native(job.root, &project::host_rid(), false))?),
    };
    let data = pack(job.root, &job.settings, job.options.test, &mut job.notes)?;
    let icon = icon(job)?;
    let packs = |to: &Path| std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display())).and_then(|()| mote_runtime::packs::write_packs(to, &data, mote_runtime::packs::LARGE));
    let (out, name) = (job.out, job.slug.clone());
    match target {
        "windows" => {
            write(&out.join(format!("{name}.exe")), brand(&read(&exe)?, job, &icon)?)?;
            packs(out)?;
            if let Some(l) = library {
                write(&out.join("scripts.dll"), read(&l)?)?;
            }
            if across {
                bring_dotnet(job, "win-x64", false)?;
                job.notes.push("scripts were made on another system than the game is for, so .NET's runtime comes along (about 70 MB, 30 compressed); an export on that system is smaller".into());
            }
            steam(job, target, out)?;
            job.notes.push("the program is not signed, so Windows warns when it was downloaded; sign it with signtool and your certificate".into());
        }
        "macos" => {
            // Finder shows the folder's name, not the one inside.
            let app = out.join(format!("{}.app", super::slug(job.settings.title())));
            let contents = app.join("Contents");
            program(&exe, &contents.join("MacOS").join(&name))?;
            packs(&contents.join("Resources"))?;
            write(&contents.join("Resources/icon.icns"), icns(&icon)?)?;
            write(&contents.join("Info.plist"), plist(job))?;
            if let Some(l) = library {
                write(&contents.join("Frameworks/scripts.dylib"), read(&l)?)?;
            }
            steam(job, target, &contents.join("Frameworks"))?;
            sign(job, &app);
        }
        _ => {
            program(&exe, &out.join(&name))?;
            packs(out)?;
            write(&out.join("icon.png"), png(&icon, 256)?)?;
            if let Some(l) = library {
                write(&out.join("scripts.so"), read(&l)?)?;
            }
            steam(job, target, out)?;
            job.notes.push("the program needs a C library at least as new as this system's; build on an old distribution to reach more computers".into());
        }
    }
    Ok(())
}

/// Valve's library for a game on Steam. A release without it is whole and plays without Steam.
fn steam(job: &mut Job, target: &str, to: &Path) -> Result<(), String> {
    if job.settings.steam.app_id == 0 {
        return Ok(());
    }
    match mote_steam::sdk::library(target) {
        Ok(l) => write(&to.join(l.file_name().unwrap_or_default()), read(&l)?)?,
        Err(e) => job.notes.push(format!("this release has no Steam, although mote.toml has an app_id: {e}")),
    }
    Ok(())
}

/// A release for developers: `mote play` for a computer that has neither the engine nor the project. How it finds
/// its parts: [`project::Delivered`].
fn open(job: &mut Job, target: &str, has_scripts: bool) -> Result<(), String> {
    let exe = match &job.options.player {
        Some(p) => p.clone(),
        None => player(target, true)?,
    };
    let there = job.out.join("project");
    let mut all = files(job.root, &job.settings, true, &mut job.notes)?;
    for (name, data) in std::mem::take(&mut all) {
        // The game knows moves by another name than the folder has.
        let name = name.strip_prefix("packs/").map(|n| format!(".mote/packs/{n}")).unwrap_or(name);
        let to = there.join(name);
        std::fs::create_dir_all(to.parent().unwrap_or(&there)).and_then(|()| std::fs::File::create(&to)).map_err(|e| format!("{}: {e}", to.display())).and_then(|mut f| data.write(&mut f))?;
    }
    if job.options.recorded {
        write(&there.join(".mote/recorded"), "")?;
    }
    if has_scripts {
        let rid = if target == "windows" { "win-x64".into() } else { project::host_rid() };
        bring_dotnet(job, &rid, true)?;
        project::deliver(&job.out.join(ASSEMBLIES), &there)?;
    }
    let out = job.out;
    steam(job, target, out)?;
    let icon = icon(job)?;
    if target == "windows" {
        write(&job.out.join(format!("{}.exe", job.slug)), brand(&read(&exe)?, job, &icon)?)?;
    } else {
        program(&exe, &job.out.join(&job.slug))?;
    }
    job.notes.push("this release is for developers: it holds the project's scripts and lets agents on that computer change the game".into());
    Ok(())
}

/// Scripts as .NET assemblies and the runtime for them, for a system that NativeAOT cannot compile for here. With `open`
/// also the compiler.
fn bring_dotnet(job: &mut Job, rid: &str, open: bool) -> Result<(), String> {
    let made = scripts(project::publish_bundled(job.root, rid, open))?;
    let mut files = Default::default();
    super::list(&made, "", &mut files);
    for f in files.keys().filter(|f| [ASSEMBLIES, DOTNET, "compiler"].iter().any(|d| f.starts_with(&format!("{d}/")))) {
        write(&job.out.join(f), read(&made.join(f))?)?;
    }
    Ok(())
}

/// Copy a file and mark it as a program.
fn program(from: &Path, to: &Path) -> Result<(), String> {
    write(to, read(from)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The icon in the sizes that Windows uses.
fn ico(icon: &image::RgbaImage) -> Result<Vec<u8>, String> {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    let mut frames = vec![];
    for size in [16, 24, 32, 48, 64, 256] {
        frames.push(IcoFrame::with_encoded(png(icon, size)?, size, size, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?);
    }
    let mut out = vec![];
    IcoEncoder::new(&mut out).encode_images(&frames).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Icon and version details that Windows shows for a program.
fn brand(exe: &[u8], job: &Job, icon: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("the Windows program could not be labelled: {e}");
    let mut image = editpe::Image::parse(exe).map_err(|e| bad(&e))?;
    let mut r = image.resource_directory().cloned().unwrap_or_default();
    r.set_main_icon(ico(icon)?).map_err(|e| bad(&e))?;
    let s = &job.settings;
    let mut parts = s.version.split(['.', '-', '+']).map(|p| p.parse::<u16>().unwrap_or(0));
    let mut part = || parts.next().unwrap_or(0) as u32;
    let version = editpe::types::VersionU32 { major: part() << 16 | part(), minor: part() << 16 | part() };
    let strings = [("ProductName", s.title().to_string()), ("FileDescription", s.title().to_string()), ("ProductVersion", s.version.clone()), ("FileVersion", s.version.clone()), ("OriginalFilename", format!("{}.exe", job.slug)), ("InternalName", s.id.clone())];
    let info = editpe::VersionInfo {
        info: editpe::types::FixedFileInfo {
            file_version: version,
            product_version: version,
            ..Default::default()
        },
        strings: vec![editpe::VersionStringTable { key: "040904b0".into(), strings: strings.into_iter().map(|(k, v)| (k.to_string(), v)).collect() }],
        vars: vec![editpe::types::VersionU16 { major: 0x409, minor: 0x4b0 }],
    };
    r.set_version_info(&info).map_err(|e| bad(&e))?;
    image.set_resource_directory(r).map_err(|e| bad(&e))?;
    Ok(image.data().to_vec())
}

fn icns(icon: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut body = vec![];
    for (kind, size) in [(b"ic07", 128), (b"ic08", 256), (b"ic09", 512)] {
        let p = png(icon, size)?;
        body.extend(kind);
        body.extend((p.len() as u32 + 8).to_be_bytes());
        body.extend(p);
    }
    let mut out = b"icns".to_vec();
    out.extend((body.len() as u32 + 8).to_be_bytes());
    out.extend(body);
    Ok(out)
}

fn plist(job: &Job) -> String {
    let s = &job.settings;
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // Apple accepts up to three numbers here.
    let version: Vec<&str> = s.version.split(['-', '+']).next().unwrap_or("0").split('.').take(3).collect();
    let rows = [
        ("CFBundleExecutable", esc(&job.slug)), ("CFBundleIdentifier", esc(&s.id)), ("CFBundleName", esc(s.title())), ("CFBundleDisplayName", esc(s.title())),
        ("CFBundleShortVersionString", esc(&version.join("."))), ("CFBundleVersion", esc(&version.join("."))), ("CFBundlePackageType", "APPL".into()),
        ("CFBundleInfoDictionaryVersion", "6.0".into()), ("CFBundleIconFile", "icon".into()), ("LSMinimumSystemVersion", "12.0".into()), ("LSApplicationCategoryType", "public.app-category.games".into()),
        // macOS shows this when a game looks for others in the same house.
        ("NSLocalNetworkUsageDescription", "To play with others in the same network.".into()),
    ];
    let mut rows = rows.to_vec();
    if mote_runtime::assets::DirAssets(job.root.into()).scan().keys().any(|f| f.ends_with(".cs") && std::fs::read_to_string(job.root.join(f)).is_ok_and(|t| t.contains("VoiceChat."))) {
        // Without this, macOS ends a program that opens the microphone.
        rows.push(("NSMicrophoneUsageDescription", "To talk with the people you play with.".into()));
    }
    let rows: String = rows.iter().map(|(k, v)| format!("  <key>{k}</key><string>{v}</string>\n")).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n{rows}  <key>NSHighResolutionCapable</key><true/>\n</dict></plist>\n")
}

/// Apple computers run nothing unsigned. This signature serves the own computer and testers.
fn sign(job: &mut Job, app: &Path) {
    let ok = std::process::Command::new("codesign").args(["--force", "--deep", "--sign", "-"]).arg(app).output();
    match ok {
        Ok(o) if o.status.success() => job.notes.push("signed only for local use: others must allow the app in System Settings. For distribution sign it with a Developer ID and notarize it".into()),
        Ok(o) => job.notes.push(format!("codesign failed: {}", String::from_utf8_lossy(&o.stderr).trim())),
        Err(_) => job.notes.push("not signed, because codesign exists only on macOS; run `codesign --force --deep --sign -` there before starting the app".into()),
    }
}

// ---------------------------------------------------------------- web

/// Bytes of one pack on a page, about.
const WEB_PACK: u64 = 8 << 20;

pub fn web(job: &mut Job, has_scripts: bool) -> Result<(), String> {
    let (player, turn) = match &job.options.player {
        Some(p) => (p.clone(), None),
        None => web_player(job.options.dev || job.options.talk, &mut job.notes)?,
    };
    let out = job.out;
    let wasm = read(&player.join("mote_player_bg.wasm"))?;
    let glue = read(&player.join("mote_player.js"))?;
    drop(turn);
    let data = pack(job.root, &job.settings, false, &mut job.notes)?;
    // Browsers keep files that did not change since the last visit, so several small ones are better than one.
    let packs = super::packs_in_memory(&data, WEB_PACK)?;
    let icon = icon(job)?;
    if has_scripts {
        let framework = scripts(project::publish_web(job.root, job.options.aot))?;
        let mut files = Default::default();
        super::list(&framework, "", &mut files);
        // Hosts compress by themselves; the copies .NET makes would only double the upload.
        for f in files.keys().filter(|f| ![".br", ".gz", ".map", ".pdb", ".symbols"].iter().any(|e| f.ends_with(e))) {
            write(&out.join("_framework").join(f), read(&framework.join(f))?)?;
        }
    }
    let page = include_str!("../../web/page.js");
    let sound = include_str!("../../web/sound.js");
    let talk = if job.options.talk { include_str!("../../web/talk.js") } else { "" };
    // In the addresses, so that no cache mixes two versions, and none fetches again what is the same.
    let hash = |data: &[u8]| mote_update::Id::of(data).to_string()[..16].to_string();
    let mut builds: serde_json::Map<String, serde_json::Value> = [("mote_player_bg.wasm", &wasm[..]), ("mote_player.js", &glue), ("sound.js", sound.as_bytes()), ("talk.js", talk.as_bytes())].iter().map(|(n, d)| (n.to_string(), hash(d).into())).collect();
    builds.extend(packs.iter().map(|(n, d)| (n.clone(), hash(d).into())));
    let s = &job.settings;
    let build = hash(format!("{}{}", serde_json::Value::from(builds.clone()), page).as_bytes());
    let mut config = serde_json::json!({
        "name": s.name, "id": s.id, "version": s.version, "build": build, "builds": builds, "scripts": has_scripts,
        "size": [s.window.width, s.window.height], "packs": packs.iter().map(|p| &p.0).collect::<Vec<_>>(),
        "sizes": {"wasm": wasm.len(), "pack": packs.iter().map(|p| p.1.len()).sum::<usize>()},
    });
    if job.options.talk {
        config["talk"] = guide(&std::fs::read_to_string(job.root.join("talk.md")).unwrap_or_default());
        write(&out.join("talk.js"), talk)?;
    }
    // Neither text may end the element it stands in.
    let config = config.to_string().replace('<', "\\u003c");
    let name = s.name.replace('&', "&amp;").replace('<', "&lt;");
    let html = include_str!("../../web/index.html").replace("{{name}}", &name).replace("{{build}}", &build).replace("{{config}}", &config);
    write(&out.join("index.html"), html)?;
    write(&out.join("page.js"), page)?;
    write(&out.join("sound.js"), sound)?;
    write(&out.join("mote_player.js"), glue)?;
    write(&out.join("mote_player_bg.wasm"), wasm)?;
    write(&out.join("mote-script.js"), read(&project::csharp_dir()?.join("web/mote-script.js"))?)?;
    for (name, data) in packs {
        write(&out.join(name), data)?;
    }
    write(&out.join("icon.png"), png(&icon, 256)?)
}

/// `talk.md` of a project: what Claude should know about the game. Lines `show: <expression>` name values
/// that go along with every message.
fn guide(text: &str) -> serde_json::Value {
    let (show, rest): (Vec<&str>, Vec<&str>) = text.lines().partition(|l| l.starts_with("show:"));
    serde_json::json!({"guide": rest.join("\n").trim(), "show": show.iter().map(|l| l[5..].trim()).collect::<Vec<_>>()})
}

// ---------------------------------------------------------------- archives

/// Everything below `dir` in one file; web archives have index.html at the top, as game sites
/// want it, others have one folder.
pub fn archive(dir: &Path, file: &Path, top: &str, flat: bool) -> Result<u64, String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
    let mut names = Default::default();
    super::list(dir, "", &mut names);
    let target = std::fs::File::create(file).map_err(|e| err(&e))?;
    let runs = |p: &Path| -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            p.metadata().is_ok_and(|m| m.permissions().mode() & 0o100 != 0)
        }
        #[cfg(not(unix))]
        {
            let _ = p;
            false
        }
    };
    let inside = |n: &str| if flat { n.to_string() } else { format!("{top}/{n}") };
    let mode = |n: &str| if runs(&dir.join(n)) { 0o755 } else { 0o644 };
    if file.extension().is_some_and(|e| e == "gz") {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(target, flate2::Compression::best()));
        for n in names.keys() {
            let data = read(&dir.join(n))?;
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(mode(n));
            tar.append_data(&mut h, inside(n), &data[..]).map_err(|e| err(&e))?;
        }
        tar.into_inner().and_then(|g| g.finish()).map_err(|e| err(&e))?;
    } else {
        let mut zip = zip::ZipWriter::new(target);
        for n in names.keys() {
            let o = zip::write::SimpleFileOptions::default().compression_level(Some(9)).unix_permissions(mode(n));
            zip.start_file(inside(n), o).map_err(|e| err(&e))?;
            zip.write_all(&read(&dir.join(n))?).map_err(|e| err(&e))?;
        }
        zip.finish().map_err(|e| err(&e))?;
    }
    Ok(file.metadata().map_err(|e| err(&e))?.len())
}
