//! A game with Steam, in development and as a release, against the stand-in of mote-steam.
#![cfg(target_os = "linux")]

mod common;
use common::*;
use mote_agent::server::Client;
use mote_player::export::{export, ExportOptions};
use serde_json::json;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const USER: &str = "76561197960265001";

/// A folder that looks like the Steamworks SDK, with the stand-in.
fn sdk() -> PathBuf {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new(env!("CARGO")).current_dir(engine).args(["build", "-p", "mote-steam", "--example", "pretend_steam", "--message-format", "json"]).stderr(Stdio::inherit()).output().unwrap();
    assert!(out.status.success());
    let made = String::from_utf8(out.stdout).unwrap().lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).find_map(|m| {
        (m["target"]["name"] == "pretend_steam").then(|| m["filenames"][0].as_str().map(PathBuf::from)).flatten()
    });
    let sdk = Path::new(env!("CARGO_TARGET_TMPDIR")).join("steam-sdk");
    let to = sdk.join("redistributable_bin").join(if cfg!(target_arch = "aarch64") { "linuxarm64" } else { "linux64" });
    std::fs::create_dir_all(&to).unwrap();
    std::fs::copy(made.expect("the stand-in"), to.join("libsteam_api.so")).unwrap();
    sdk
}

/// The sample game with orders from its first tick on.
fn project(copy: &str) -> PathBuf {
    let root = game("coins", copy);
    let edit = |file: &str, from: &str, to: &str| {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        assert!(text.contains(from), "{file}");
        std::fs::write(root.join(file), text.replace(from, to)).unwrap();
    };
    edit("mote.toml", "[render]", "[steam]\napp_id = 480\nstats = [\"kills\"]\n\n[render]");
    edit("scripts/Hud.cs", "    public void Add()", r#"    public override void _Ready()
    {
        Steam.Unlock("ACH_FIRST");
        Steam.SetStat("kills", 3);
    }
    public override void _PhysicsProcess(double delta)
    {
        foreach (var e in Steam.Events())
        {
            if (e["event"].AsString() == "join") Steam.JoinLobby(e["lobby"].AsString());
            if (e["event"].AsString() == "lobby") GetTree().Quit();
        }
    }

    public void Add()"#);
    root
}

fn screen() -> (Stop, String) {
    let mut x = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "1280x800x24", "-nolisten", "tcp"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(x.stdout.take().unwrap()).read_line(&mut line).unwrap();
    (Stop(x), format!(":{}", line.trim()))
}
fn ends(p: &mut Stop) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(s) = p.0.try_wait().unwrap() {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the game does not end");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_game_on_steam() {
    if !has("which", &["Xvfb"]) || mote_script::project::dotnet_root().is_none() {
        return skip("Xvfb and .NET");
    }
    let sdk = sdk();
    let (_screen, display) = screen();
    let start = |program: &Path, args: &[&str], steam: &Path, more: &[(&str, &str)]| {
        let mut c = Command::new(program);
        c.args(args).envs([("DISPLAY", display.as_str()), ("PRETEND_STEAM_USER", USER)]).env("PRETEND_STEAM", steam).env("STEAMWORKS_SDK", &sdk);
        c.env_remove("WAYLAND_DISPLAY").env_remove("SteamAppId").envs(more.iter().copied()).stdout(Stdio::null());
        Stop(c.spawn().unwrap())
    };
    let stored = |steam: &Path| std::fs::read_to_string(steam.join(format!("{USER}.json"))).unwrap_or_default();

    // In development.
    let root = project("steam/coins");
    let steam = root.join("../at-steam");
    let _ = std::fs::remove_dir_all(&steam);
    let mut player = start(Path::new(env!("CARGO_BIN_EXE_mote-game")), &[root.to_str().unwrap()], &steam, &[]);
    let begin = Instant::now();
    let mut client = loop {
        if let Some(c) = Client::connect(&root) {
            break c;
        }
        assert!(player.0.try_wait().unwrap().is_none() && begin.elapsed() < Duration::from_secs(120), "the player does not open its server");
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut ask = |f: &str, args: serde_json::Value| client.call("global", &json!({"func": format!("steam.{f}"), "args": args})).unwrap_or_else(|e| panic!("{f}: {e:?}")).body.to_string();
    while !ask("is_on", json!([])).contains("true") {
        assert!(begin.elapsed() < Duration::from_secs(120), "Steam stays off");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(ask("user_name", json!([])).contains("Player 1"));
    assert!(ask("is_unlocked", json!(["ACH_FIRST"])).contains("true"), "what _Ready did counts");
    // Asked for while the game runs, and stored by the next frame.
    ask("unlock", json!(["ACH_SECOND"]));
    let begin = Instant::now();
    while !stored(&steam).contains(r#""ACH_SECOND":true"#) {
        assert!(begin.elapsed() < Duration::from_secs(20), "{}", stored(&steam));
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(player);

    // As a release: the library comes along, an invitation arrives, and leaving stores everything.
    std::env::set_var("STEAMWORKS_SDK", &sdk);
    let out = root.join("dist/linux");
    let r = export(&root, "linux", &out, &ExportOptions::default()).unwrap();
    assert!(r.files.contains_key("libsteam_api.so") && !r.notes.iter().any(|n| n.contains("no Steam")), "{r:#?}");
    assert!(std::fs::read_to_string(out.join("licenses.txt")).unwrap().contains("Valve Corporation"));
    let program = out.join("Coin-Run");
    let steam = root.join("../at-steam-release");
    let _ = std::fs::remove_dir_all(&steam);
    assert!(ends(&mut start(&program, &["+connect_lobby", "5"], &steam, &[("STEAMWORKS_SDK", "/nowhere")])).success());
    assert!(stored(&steam).contains(r#""ACH_FIRST":true"#) && stored(&steam).contains(r#""kills":3"#), "{}", stored(&steam));

    // Started past Steam, it leaves the start to Steam and ends before anything shows.
    let steam = root.join("../at-steam-again");
    assert!(ends(&mut start(&program, &[], &steam, &[("PRETEND_STEAM_AGAIN", "480")])).success());
    assert!(!steam.exists());

    // Without the library it plays without Steam, and the export says so.
    std::env::set_var("STEAMWORKS_SDK", "/nowhere");
    let r = export(&root, "linux", &out, &ExportOptions::default()).unwrap();
    assert!(!r.files.contains_key("libsteam_api.so") && r.notes.iter().any(|n| n.contains("no Steam") && n.contains("partner.steamgames.com")), "{:#?}", r.notes);
    let mut player = start(&program, &[], &steam, &[]);
    std::thread::sleep(Duration::from_secs(3));
    assert!(player.0.try_wait().unwrap().is_none(), "the game ended without Steam");
}
