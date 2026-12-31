//! The window player with real devices: an X server without a screen, keys and mouse from
//! xdotool, and the agent server to look inside.
#![cfg(target_os = "linux")]

mod common;
use common::*;
use mote_agent::server::Client;
use serde_json::{json, Value as Json};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Desk {
    display: String,
    root: PathBuf,
    window: String,
    client: Client,
    // Ended in this order.
    player: Stop,
    _screen: Stop,
}

impl Desk {
    fn open(root: PathBuf) -> Option<Desk> {
        if !has("which", &["xdotool"]) || !has("which", &["Xvfb"]) || !has("which", &["import"]) {
            skip("Xvfb, xdotool and ImageMagick");
            return None;
        }
        if mote_script::project::dotnet_root().is_none() {
            skip(".NET");
            return None;
        }
        let mut x = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "1280x800x24", "-nolisten", "tcp"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(x.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let (screen, display) = (Stop(x), format!(":{}", line.trim()));
        let log = std::fs::File::create(root.join("../player.log")).unwrap();
        // Pictures that are taken stay beside the game.
        let config = root.join("../config");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("user-dirs.dirs"), format!("XDG_PICTURES_DIR=\"{}\"\n", root.join("../pictures").display())).unwrap();
        let player = Command::new(env!("CARGO_BIN_EXE_mote-game")).arg(&root).env("DISPLAY", &display).env("XDG_CONFIG_HOME", &config).env_remove("WAYLAND_DISPLAY").stdout(Stdio::null()).stderr(log).spawn().unwrap();
        let mut player = Stop(player);
        let start = Instant::now();
        let client = loop {
            if let Some(c) = Client::connect(&root) {
                break c;
            }
            if let Some(s) = player.0.try_wait().unwrap() {
                panic!("the player ended with {s}: {}", std::fs::read_to_string(root.join("../player.log")).unwrap());
            }
            assert!(start.elapsed() < Duration::from_secs(120), "the player does not open its server");
            std::thread::sleep(Duration::from_millis(100));
        };
        let mut d = Desk { display, root, window: String::new(), client, player, _screen: screen };
        d.window = d.x(&["search", "--sync", "--onlyvisible", "--pid", &d.player.0.id().to_string()]).lines().next().unwrap().to_string();
        d.x(&["windowfocus", "--sync", &d.window.clone()]);
        Some(d)
    }

    fn x(&self, args: &[&str]) -> String {
        let o = Command::new("xdotool").args(args).env("DISPLAY", &self.display).output().unwrap();
        assert!(o.status.success(), "xdotool {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
    fn call(&mut self, cmd: &str, params: Json) -> Json {
        self.client.call(cmd, &params).unwrap_or_else(|e| panic!("{cmd} {params}: {e:?}")).body
    }
    /// Value of an expression, as text.
    fn eval(&mut self, expr: &str) -> String {
        let v = self.call("eval", json!({"exprs": [expr]}));
        v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())
    }
    fn number(&mut self, expr: &str) -> f64 {
        let t = self.eval(expr);
        t.trim().parse().unwrap_or_else(|_| panic!("{expr} is {t}"))
    }
    /// Wait until an expression has a value; frames on a software renderer take their time.
    fn until(&mut self, expr: &str, want: &str) {
        let start = Instant::now();
        loop {
            let v = self.eval(expr);
            if v.trim().trim_matches('"') == want {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{expr} stays {v} instead of {want}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    fn wait(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    /// Click a window position.
    fn click(&self, x: i32, y: i32) {
        self.x(&["mousemove", "--window", &self.window, &x.to_string(), &y.to_string()]);
        self.wait(120);
        self.x(&["mousedown", "1"]);
        self.wait(80);
        self.x(&["mouseup", "1"]);
    }
    /// Pixel of the window as the screen shows it.
    fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let file = self.root.join("../shot.png");
        assert!(Command::new("import").args(["-window", &self.window]).arg(&file).env("DISPLAY", &self.display).status().unwrap().success());
        let i = image::open(&file).unwrap().into_rgb8();
        i.get_pixel(x, y).0
    }
}

#[test]
fn playing_with_keys_and_mouse() {
    let Some(mut d) = Desk::open(game("coins", "desk/coins")) else { return };

    // Keys move the character as long as they are down.
    d.until("Player.on_floor", "true");
    let x0 = d.number("Player.position.x");
    d.x(&["keydown", "d"]);
    d.wait(700);
    let x1 = d.number("Player.position.x");
    assert!(x1 > x0 + 40.0, "{x0} -> {x1}");

    // Another window takes the focus while the key is down: the character must not run on.
    let mut other = Stop(Command::new("xterm").env("DISPLAY", &d.display).spawn().unwrap());
    let id = d.x(&["search", "--sync", "--onlyvisible", "--class", "xterm"]);
    d.x(&["windowfocus", "--sync", id.lines().next().unwrap()]);
    d.wait(400);
    let (a, b) = (d.number("Player.position.x"), { d.wait(300); d.number("Player.position.x") });
    assert_eq!(a, b, "the key hangs after the focus was lost");
    d.x(&["keyup", "d"]);
    let _ = other.0.kill();
    d.wait(200);
    d.x(&["windowfocus", "--sync", &d.window.clone()]);
    d.wait(200);

    // Typing, special characters and the clipboard.
    d.click(320, 21);
    d.wait(200);
    d.x(&["type", "--delay", "40", "Ada-1"]);
    d.until("Hud.get_value(\"#name\")", "Ada-1");
    assert_eq!(d.number("Player.velocity.x"), 0.0, "typed letters are not meant for the character");
    if has("which", &["xclip"]) {
        let mut c = Command::new("xclip").args(["-selection", "clipboard"]).env("DISPLAY", &d.display).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        std::io::Write::write_all(&mut c.stdin.take().unwrap(), "é!".as_bytes()).unwrap();
        c.wait().unwrap();
        d.x(&["key", "ctrl+v"]);
        d.until("Hud.get_value(\"#name\")", "Ada-1é!");
    }

    // A button of the interface opens the menu; the arrow keys and Enter work in it.
    d.click(592, 21);
    d.until("Menu.visible", "true");
    d.x(&["key", "Return"]);
    d.until("Menu.visible", "false");

    // Twice the size: the picture grows with it, and the mouse still hits the same things.
    let grass = d.pixel(300, 324);
    d.x(&["windowsize", "--sync", &d.window.clone(), "1280", "720"]);
    d.wait(600);
    assert_eq!(d.pixel(600, 648), grass);
    d.click(1184, 42);
    d.until("Menu.visible", "true");

    // A file changes: the running game follows.
    let scene = d.root.join("main.scene");
    let text = std::fs::read_to_string(&scene).unwrap();
    std::fs::write(&scene, text.replace("\"volume\": 80", "\"volume\": 30")).unwrap();
    d.until("Menu.data.volume", "30");

    // Quit in the menu ends the program properly and removes the door for agents.
    d.click(640, 490);
    let start = Instant::now();
    let status = loop {
        if let Some(s) = d.player.0.try_wait().unwrap() {
            break s;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "the player does not quit");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "{status}");
    assert!(!d.root.join(".mote/live.json").exists());
}

#[test]
fn captured_mouse_turns_the_camera() {
    let Some(mut d) = Desk::open(game("roll", "desk3/roll")) else { return };
    let yaw = d.number("Camera.Yaw");
    d.x(&["mousemove", "--window", &d.window.clone(), "400", "300"]);
    d.x(&["mousemove_relative", "50", "0"]);
    d.wait(200);
    assert_eq!(d.number("Camera.Yaw"), yaw, "a free mouse does not turn");
    d.x(&["click", "3"]);
    d.wait(500);
    // Much farther than the screen is wide.
    for _ in 0..20 {
        d.x(&["mousemove_relative", "100", "0"]);
        d.wait(20);
    }
    d.wait(300);
    let turned = yaw - d.number("Camera.Yaw");
    assert!((turned - 2000.0 * 0.004).abs() < 0.9, "turned by {turned} instead of 8");
    // Forward now goes where the camera looks.
    d.x(&["keydown", "w"]);
    d.wait(900);
    d.x(&["keyup", "w"]);
    assert!(d.number("Ball.position.x").abs() > 0.2);
    d.x(&["click", "3"]);
    d.wait(300);
    let free = d.number("Camera.Yaw");
    d.x(&["mousemove_relative", "--", "-80", "0"]);
    d.wait(200);
    assert_eq!(d.number("Camera.Yaw"), free);
}

#[test]
fn a_settings_page_finds_the_screens() {
    let Some(mut d) = Desk::open(game("coins", "desk4/coins")) else { return };
    let ask = |d: &mut Desk, func: &str, args: Json| d.call("global", json!({"func": func, "args": args})).to_string();
    let screens = ask(&mut d, "display.screens", json!([]));
    assert!(screens.contains("1280") && screens.contains("800") && screens.contains("main"), "{screens}");
    ask(&mut d, "display.set_max_fps", json!([5]));
    ask(&mut d, "display.set_vsync", json!([false]));
    // Nobody has this one: the window stays, the choice is kept.
    ask(&mut d, "display.set_screen", json!(["elsewhere"]));
    d.wait(400);
    assert!(ask(&mut d, "display.get_max_fps", json!([])).contains("20"), "no fewer, or nobody finds the way back");
    assert!(ask(&mut d, "display.get_screen", json!([])).contains("elsewhere"));
    assert!(d.player.0.try_wait().unwrap().is_none());
}

#[test]
fn a_player_keeps_a_picture() {
    let Some(mut d) = Desk::open(game("roll", "desk5/roll")) else { return };
    d.call("global", json!({"func": "display.take_picture", "args": [1.5, 900]}));
    let start = Instant::now();
    let said = loop {
        let v = d.call("global", json!({"func": "display.pictures_taken", "args": []})).to_string();
        if v.contains("count: 1") {
            break v;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no picture: {v}");
        d.wait(50);
    };
    let folder = std::fs::read_dir(d.root.join("../pictures")).unwrap().next().unwrap().unwrap().path();
    let files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    assert_eq!(files.len(), 1, "{said}");
    let i = image::open(&files[0]).unwrap().into_rgb8();
    assert_eq!(i.dimensions(), (1350, 900));
    assert!(i.pixels().any(|p| p != i.get_pixel(0, 0)), "an empty picture");
    // The window goes on in its own size.
    assert!(d.player.0.try_wait().unwrap().is_none());
    d.pixel(10, 10);
}
