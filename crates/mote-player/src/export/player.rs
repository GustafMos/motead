//! The engine programs that go into releases: found next to an installed engine, or built from
//! its source.

use super::host;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

fn crate_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).into()
}

/// Programs that were delivered with the engine: `MOTE_PLAYERS`, or `players` next to `mote`.
fn delivered(name: &str) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("players")));
    std::env::var_os("MOTE_PLAYERS").map(PathBuf::from).into_iter().chain(beside).map(|d| d.join(name)).find(|p| p.exists())
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| crate_dir().join("../../target"))
}
/// For players that need other compiler settings than normal builds.
fn special_dir() -> PathBuf {
    target_dir().join("players")
}

fn cargo(args: &[&str], dir: &Path, settings: &[(&str, &str)]) -> Result<(), String> {
    if !crate_dir().join("Cargo.toml").is_file() {
        return Err("this engine came without the player for this target and without its source. Install the complete engine, or set MOTE_PLAYERS to the folder with the players".into());
    }
    let mut c = Command::new("cargo");
    c.args(args).current_dir(crate_dir()).env("CARGO_TARGET_DIR", dir).env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS");
    // Set when this itself runs under `cargo test`.
    c.env_remove("RUSTC_WORKSPACE_WRAPPER").envs(settings.iter().copied());
    let child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("the player must be built from the engine's source, which needs Rust from https://rustup.rs: {e}"))?;
    // Nobody waits minutes for a command that says nothing.
    let (done, told) = std::sync::mpsc::channel::<()>();
    let teller = std::thread::spawn(move || {
        if told.recv_timeout(Duration::from_secs(3)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            eprintln!("building the engine's player for this release; the first time takes some minutes");
        }
    });
    let out = child.wait_with_output().map_err(|e| e.to_string());
    drop(done);
    let _ = teller.join();
    let out = out?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    if let Some(i) = args.iter().position(|a| *a == "--target").filter(|_| text.contains("target may not be installed")) {
        let t = args[i + 1];
        return Err(format!("Rust cannot compile for this target yet. Run `rustup target add {t}`, then export again"));
    }
    let errors: Vec<&str> = text.lines().skip_while(|l| !l.starts_with("error")).take(40).collect();
    Err(format!("the player does not compile:\n{}", errors.join("\n")))
}

/// The `mote-game` program for a desktop system, or with `dev` `mote-dev`, which has the tools.
pub fn player(target: &str, dev: bool) -> Result<PathBuf, String> {
    let (name, features) = if dev { ("mote-dev", "window,tools") } else { ("mote-game", "window") };
    let file = &if target == "windows" { format!("{name}.exe") } else { name.to_string() };
    if let Some(p) = delivered(&format!("{target}/{file}")) {
        return Ok(p);
    }
    let triple = match target {
        t if t == host() => None,
        "windows" => Some("x86_64-pc-windows-gnu"),
        _ => return Err(format!("the {target} player can only be built on {target}. Run the export there, use `mote export --ci`, or pass a finished {name} as the player option")),
    };
    let mut args = vec!["build", "--release", "-p", "mote-player", "--bin", name, "--no-default-features", "--features", features];
    args.extend(triple.iter().flat_map(|t| ["--target", t]));
    // The library of the C++ parts would be one more file to deliver.
    cargo(&args, &target_dir(), &[("CXXSTDLIB_STATIC_x86_64_pc_windows_gnu", "1")])?;
    Ok(target_dir().join(triple.unwrap_or("")).join("release").join(file))
}

/// Folder with `mote_player.js` and `mote_player_bg.wasm`. Another export may build it anew as soon
/// as the file that comes with it is dropped, so read both before.
pub fn web_player(dev: bool, notes: &mut Vec<String>) -> Result<(PathBuf, Option<File>), String> {
    let name = if dev { "web-dev" } else { "web" };
    if let Some(p) = delivered(name) {
        return Ok((p, None));
    }
    // Two exports at once would delete, write and read the same files. Also around cargo, because
    // both kinds of player come out of it under one name.
    let lock = special_dir().join("web.lock");
    let turn = std::fs::create_dir_all(special_dir()).and_then(|()| File::create(&lock)).and_then(|f| f.lock().map(|()| f)).map_err(|e| format!("{}: {e}", lock.display()))?;
    let mut args = vec!["rustc", "--release", "-p", "mote-player", "--lib", "--crate-type", "cdylib", "--target", "wasm32-unknown-unknown", "--no-default-features"];
    if dev {
        args.extend(["--features", "tools"]);
    }
    cargo(&args, &special_dir(), &[("CARGO_PROFILE_RELEASE_LTO", "fat"), ("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s"), ("CARGO_PROFILE_RELEASE_STRIP", "debuginfo")])?;
    let input = special_dir().join("wasm32-unknown-unknown/release/mote_player.wasm");
    let out = special_dir().join(name);
    let newer = |a: &Path, b: &Path| Some(a.metadata().ok()?.modified().ok()? > b.metadata().ok()?.modified().ok()?);
    let wasm = out.join("mote_player_bg.wasm");
    if newer(&wasm, &input) == Some(true) && out.join("done").exists() {
        return Ok((out, Some(turn)));
    }
    let _ = std::fs::remove_dir_all(&out);
    let mut b = wasm_bindgen_cli_support::Bindgen::new();
    b.input_path(&input).typescript(false).remove_producers_section(true);
    b.web(true).and_then(|b| b.generate(&out)).map_err(|e| format!("wasm-bindgen: {e:#}"))?;
    match optimize(&wasm) {
        Ok(()) => std::fs::write(out.join("done"), "").map_err(|e| e.to_string())?,
        // Not marked as done, so a later export tries again.
        Err(e) => notes.push(format!("the engine is larger than it needs to be: {e}")),
    }
    Ok((out, Some(turn)))
}

/// `mote-console` with the pack and the script library inside. Linux only.
pub(super) fn console(library: Option<&Path>, pack: &[u8], dir: &Path) -> Result<PathBuf, String> {
    let err = |e: std::io::Error| format!("{}: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(err)?;
    let file = dir.join("game.pack");
    std::fs::write(&file, pack).map_err(err)?;
    let mut link: Vec<String> = vec![];
    if let Some(library) = library {
        // What .NET's own console support would name; here the libraries of its Linux package.
        let rid = mote_script::project::host_rid();
        let packages = std::env::var_os("NUGET_PACKAGES").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".nuget/packages"));
        let runtime = packages.join(format!("microsoft.netcore.app.runtime.nativeaot.{rid}"));
        let newest = std::fs::read_dir(&runtime).map_err(|e| format!("{}: {e}", runtime.display()))?.flatten().map(|e| e.path()).max().ok_or("the NativeAOT runtime package is empty")?;
        let lib = newest.join(format!("runtimes/{rid}/native"));
        link.extend([lib.join("libbootstrapperdll.o").display().to_string(), library.display().to_string(), "-Wl,--start-group".into()]);
        link.extend(["Runtime.WorkstationGC", "eventpipe-disabled", "Runtime.VxsortDisabled", "standalonegc-disabled", "aotminipal", "stdc++compat", "System.Native"].map(|l| lib.join(format!("lib{l}.a")).display().to_string()));
        link.extend(["-Wl,--end-group", "-lm", "-Wl,-z,nostart-stop-gc"].map(String::from));
    }
    let triple = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
    // `rustc` instead of `build`: the arguments must reach only this program.
    let mut args = vec!["rustc", "--release", "-p", "mote-player", "--bin", "mote-console", "--no-default-features", "--target", &triple, "--features"];
    args.push(if library.is_some() { "static" } else { "console" });
    args.push("--");
    let link: Vec<String> = link.iter().map(|a| format!("-Clink-arg={a}")).collect();
    args.extend(link.iter().map(String::as_str));
    cargo(&args, &special_dir(), &[("MOTE_CONSOLE_PACK", &file.to_string_lossy()), ("CARGO_PROFILE_RELEASE_LTO", "off"), ("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "8")])?;
    Ok(special_dir().join(triple).join("release/mote-console"))
}

const GET_WASM_OPT: &str = "get it from https://github.com/WebAssembly/binaryen/releases (`npm install -g binaryen` works too, but takes minutes per run)";

fn optimize(wasm: &Path) -> Result<(), String> {
    let small = wasm.with_extension("small");
    let exe = std::env::var_os("WASM_OPT").unwrap_or_else(|| "wasm-opt".into());
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(&exe).args(args).output().map_err(|_| format!("wasm-opt is missing; {GET_WASM_OPT}"))
    };
    let version = String::from_utf8_lossy(&run(&["--version".as_ref()])?.stdout).into_owned();
    let number = version.split_whitespace().find_map(|w| w.parse::<u32>().ok()).unwrap_or(0);
    // Version 108, which Ubuntu 24.04 has, mixes up the exported tables and breaks the player.
    if number < 120 {
        return Err(format!("wasm-opt {number} is too old, 120 or later is needed; {GET_WASM_OPT}"));
    }
    let mut args: Vec<&std::ffi::OsStr> = ["-Os", "--enable-bulk-memory", "--enable-sign-ext", "--enable-nontrapping-float-to-int", "--enable-mutable-globals", "--enable-reference-types", "--enable-multivalue", "-o"].map(AsRef::as_ref).to_vec();
    args.extend([small.as_os_str(), wasm.as_os_str()]);
    let out = run(&args)?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&small);
        return Err(format!("wasm-opt failed: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("")));
    }
    std::fs::rename(&small, wasm).map_err(|e| e.to_string())
}
