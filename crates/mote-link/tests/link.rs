//! Started with `stand-in`, this program behaves as RSMPS, a drawing program or an MCP server; otherwise it runs the tests.

use mote_link::make::{self, Maker};
use mote_link::mcp::{Client, Server};
use mote_link::Tool;
use serde_json::{json, Value as Json};
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "stand-in") {
        return stand_in(&args[1..]);
    }
    // For what asks for programs by name.
    let t = std::env::temp_dir().join(format!("mote-link-tools-{}.toml", std::process::id()));
    let quoted = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    std::fs::write(&t, format!("[rsmps]\nrun = {}\n[ffmpeg]\nrun = {}\n", quoted(me(&[])), quoted(me(&["ffmpeg"])))).unwrap();
    std::env::set_var("MOTE_TOOLS", &t);
    let tests: &[(&str, fn())] = &[
        ("files_are_made_and_made_again", files_are_made_and_made_again),
        ("a_film_becomes_a_sheet_and_sound_a_file", a_film_becomes_a_sheet_and_sound_a_file),
        ("nothing_of_others_is_replaced", nothing_of_others_is_replaced),
        ("saved_while_the_game_runs", saved_while_the_game_runs),
        ("a_server_on_standard_input", a_server_on_standard_input),
        ("a_server_over_http", a_server_over_http),
        ("the_users_file", the_users_file),
        ("a_link_holds_a_graph", a_link_holds_a_graph),
        ("a_film_is_written", a_film_is_written),
        #[cfg(windows)]
        ("the_command_of_the_app_is_found", the_command_of_the_app_is_found),
    ];
    let wanted: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    for (name, f) in tests.iter().filter(|t| wanted.is_empty() || wanted.iter().any(|w| t.0.contains(w.as_str()))) {
        f();
        println!("test {name} ... ok");
    }
    let _ = std::fs::remove_file(t);
}

// ------------------------------------------------------------ the other program

fn stand_in(a: &[String]) {
    let after = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned().unwrap_or_default();
    match a[0].as_str() {
        // paint <in> <out/name>: two copies of the text.
        "paint" => {
            let text = std::fs::read_to_string(&a[1]).unwrap();
            if text.contains("broken") {
                eprintln!("line one\ncannot read this");
                std::process::exit(3);
            }
            std::fs::write(format!("{}.png", a[2]), text.repeat(2)).unwrap();
            if text.contains("two") {
                std::fs::write(format!("{}_b.png", a[2]), &text).unwrap();
            }
        }
        // The part of `rsmps render` that Mote uses.
        "render" => {
            let g: Json = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
            let out = PathBuf::from(after("--out"));
            if after("--kind") == "video" {
                eprintln!("Warning: of no interest");
                if g["bad"] == true {
                    println!("{}\n{}", json!({"event": "progress"}), json!({"event": "error", "message": "no such node"}));
                    std::process::exit(1);
                }
                return std::fs::write(out.join("Look.mp4"), format!("graded {} at {}", std::fs::read_to_string(&a[2]).unwrap(), after("--fps"))).unwrap();
            }
            let frames = g["frames"].as_u64().unwrap_or(1);
            if a.iter().any(|x| x == "--dry-run") && !a.iter().any(|x| x == "--json") {
                // An old version, which takes no models.
                println!("{} input(s) → Hero", if g["old"] == true { 0 } else { 1 });
            } else if a.iter().any(|x| x == "--dry-run") {
                println!("{}", json!({"event": "job-start"}));
                println!("{}", json!({"event": "plan", "plan": [{"output": "out", "kind": if frames > 1 { "video (H.264 MP4)" } else { "image" }, "frames": frames, "width": 16, "height": 8}]}));
            } else if after("--format") == "flac" {
                std::fs::write(out.join("Any Name.flac"), "sound").unwrap();
            } else if a.iter().any(|x| x == "out.kind=\"spritesheet\"") {
                std::fs::write(out.join("Any Name.png"), "sheet").unwrap();
                let list: Vec<Json> = (0..frames).map(|i| json!({"x": i * 16, "y": 0, "w": 16, "h": 8, "page": 0, "duration": 0.125})).collect();
                std::fs::write(out.join("Any Name.json"), json!({"format": "rsmps-spritesheet", "image": "Any Name.png", "width": frames * 16, "height": 8, "loop": true, "frames": list, "tags": [{"name": "Any Name", "from": 0, "to": frames - 1}]}).to_string()).unwrap();
            } else {
                std::fs::write(out.join("Any Name.png"), a[2..].iter().take_while(|x| *x != "--out").cloned().collect::<Vec<_>>().join(" ")).unwrap();
            }
        }
        "model" => {
            assert_eq!(a[1], "save");
            let g: Json = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
            if g["old"] == true {
                eprintln!("error: Usage: rsmps model check <file.recipe...>");
                std::process::exit(2);
            }
            if after("--node") == "Cart" {
                eprintln!("error: No node with 3D is called \"Cart\":\n{}", "  Another\n".repeat(9));
                std::process::exit(2);
            }
            println!("Saved it: 1 part.\n- Lights are not saved.");
            std::fs::write(after("--out"), format!("{} with {}", after("--node"), after("--input"))).unwrap();
        }
        // Pictures from standard input, or a film and its sound.
        "ffmpeg" => {
            let text = if after("-i") == "-" {
                let mut b = vec![];
                std::io::stdin().read_to_end(&mut b).unwrap();
                format!("{} bytes of {}", b.len(), after("-s"))
            } else {
                let ends: Vec<String> = a.iter().zip(&a[1..]).filter(|w| w.0 == "-i").map(|w| std::fs::read_to_string(w.1).unwrap()).collect();
                ends.join(" with ")
            };
            std::fs::write(a.last().unwrap(), text).unwrap();
        }
        "mcp" => {
            for l in std::io::stdin().lock().lines().map_while(Result::ok) {
                println!("{}", json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {}}));
                if let Some(r) = answer(&serde_json::from_str(&l).unwrap()) {
                    println!("{r}");
                }
            }
        }
        x => panic!("{x}"),
    }
}

fn answer(m: &Json) -> Option<Json> {
    let id = m.get("id")?;
    let ok = |r: Json| Some(json!({"jsonrpc": "2.0", "id": id, "result": r}));
    match m["method"].as_str()? {
        "initialize" => ok(json!({"protocolVersion": m["params"]["protocolVersion"], "capabilities": {}, "serverInfo": {"name": "x", "version": "1"}, "instructions": "Be kind."})),
        "tools/list" if m["params"]["cursor"].is_null() => ok(json!({"tools": [{"name": "echo"}], "nextCursor": "2"})),
        "tools/list" => ok(json!({"tools": [{"name": "fail"}]})),
        "tools/call" if m["params"]["name"] == "fail" => ok(json!({"isError": true, "content": [{"type": "text", "text": "it did not work"}]})),
        "tools/call" => ok(json!({"content": [{"type": "text", "text": m["params"]["arguments"].to_string()}, {"type": "image", "mimeType": "image/png", "data": "AQID"}]})),
        _ => Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "no such method"}})),
    }
}

// ------------------------------------------------------------ help

fn me(words: &[&str]) -> Vec<String> {
    let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    [exe, "stand-in".into()].into_iter().chain(words.iter().map(|w| w.to_string())).collect()
}

fn tools() -> Vec<Tool> {
    let quoted = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    mote_link::with(&format!("[rsmps]\nrun = {}\n[paint]\nfiles = [\"*.paint\"]\nrun = {}\nmake = [\"{{in}}\", \"{{out}}/{{name}}\"]\n", quoted(me(&[])), quoted(me(&["paint"])))).unwrap()
}

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("mote-link-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("mote.toml"), "").unwrap();
        Dir(d)
    }
    fn write(&self, f: &str, t: &str) {
        std::fs::create_dir_all(self.0.join(f).parent().unwrap()).unwrap();
        std::fs::write(self.0.join(f), t).unwrap();
    }
    fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.0.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"))
    }
    fn has(&self, f: &str) -> bool {
        self.0.join(f).exists()
    }
    fn sync(&self) -> Vec<String> {
        make::sync_with(&self.0, &tools()).unwrap().iter().map(ToString::to_string).collect()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------------ tests

fn files_are_made_and_made_again() {
    let d = Dir::new("make");
    d.write("art/My Tree.paint", "tree");
    assert_eq!(d.sync(), ["art/My Tree.paint: paint made art/My Tree.png"]);
    assert_eq!(d.read("art/My Tree.png"), "treetree");
    assert!(d.sync().is_empty());
    // Another line ending, as git makes them, is no change.
    d.write("art/My Tree.paint", "a\nb");
    assert_eq!(d.sync().len(), 1);
    d.write("art/My Tree.paint", "a\r\nb");
    assert!(d.sync().is_empty());
    // Two of a kind go into a folder, and what is made no more goes away.
    d.write("art/My Tree.paint", "two");
    assert_eq!(d.sync(), ["art/My Tree.paint: paint made art/My Tree/My Tree.png, art/My Tree/My Tree_b.png"]);
    assert!(!d.has("art/My Tree.png"));
    // What was made stays when it goes wrong.
    d.write("art/My Tree.paint", "broken");
    assert!(d.sync()[0].contains("cannot read this"));
    assert!(d.has("art/My Tree/My Tree.png"));
    d.write("mote.toml", "[make.\"art/My Tree.paint\"]\noff = true\n");
    assert!(d.sync().is_empty());
    // Without the program, a project that is up to date needs nothing, and another says what is missing.
    d.write("mote.toml", "");
    d.write("art/My Tree.paint", "two");
    assert!(d.sync().len() <= 1);
    let mut none = tools();
    none.iter_mut().for_each(|t| t.run.clear());
    assert!(make::sync_with(&d.0, &none).unwrap().is_empty());
    d.write("art/My Tree.paint", "three");
    assert!(make::sync_with(&d.0, &none).unwrap()[0].to_string().contains("paint was not found"));
    assert!(!std::fs::read_dir(d.0.join(".mote/make")).unwrap().any(|_| true), "work folders are removed");
    assert!(make::is_source(&tools(), "art/x.RSMPS.json") && make::is_source(&tools(), "made.json") && !make::is_source(&tools(), "data/x.json"));
}

fn a_film_becomes_a_sheet_and_sound_a_file() {
    let d = Dir::new("rsmps");
    let graph = |frames: u64, nodes: &[&str]| json!({"frames": frames, "nodes": nodes.iter().enumerate().map(|(i, t)| json!({"id": format!("n{i}"), "type": t})).collect::<Vec<_>>()}).to_string();
    d.write("art/fire.rsmps.json", &graph(4, &["noise", "image-out", "audio-out"]));
    assert_eq!(d.sync(), ["art/fire.rsmps.json: rsmps made art/fire.flac, art/fire.png, art/fire.frames"]);
    let f: Json = serde_json::from_str(&d.read("art/fire.frames")).unwrap();
    assert_eq!(f, json!({"default": {"texture": "art/fire.png", "hframes": 4, "vframes": 1, "frames": [0, 1, 2, 3], "fps": 8.0, "loop": true}}));
    // Too long for a sheet.
    d.write("art/fire.rsmps.json", &graph(1000, &["image-out"]));
    assert!(d.sync()[0].contains("a film of 1000 frames"));
    d.write("art/fire.rsmps.json", "{}");
    assert!(d.sync()[0].contains("no graph of RSMPS"));
    // A graph that takes pictures says so until it has one.
    d.write("art/fire.rsmps.json", &graph(1, &["media-in", "image-out"]));
    assert!(d.sync()[0].contains("has no picture for n0"));
    d.write("art/src/photo.jpg", "x");
    d.write("mote.toml", "[make.\"art/fire.rsmps.json\"]\ninput = { \"\" = [\"art/src/photo.jpg\"] }\n");
    assert_eq!(d.sync(), ["art/fire.rsmps.json: rsmps made art/fire.png"]);
    assert!(d.read("art/fire.png").contains("photo.jpg"));
    d.write("art/src/photo.jpg", "y");
    assert_eq!(d.sync().len(), 1);
    // Named after a file, a node gets that file, and again when it changes.
    let hero = |old: bool| json!({"old": old, "nodes": [{"id": "c", "type": "character-3d", "label": "hero.glb"}, {"id": "o", "type": "image-out"}]}).to_string();
    d.write("art/hero.rsmps.json", &hero(false));
    d.write("art/hero.glb", "x");
    assert_eq!(d.sync(), ["art/hero.rsmps.json: rsmps made art/hero.png"]);
    assert!(d.read("art/hero.png").starts_with("--input c="));
    d.write("art/hero.glb", "y");
    assert_eq!(d.sync().len(), 1);
    d.write("art/hero.rsmps.json", &hero(true));
    assert!(d.sync()[0].contains("takes no 3D files on its command line"));
    // The 3D of a graph, all of it or part by part.
    let street = |old: bool| json!({"old": old, "nodes": [{"id": "c", "type": "character-3d", "label": "hero.glb"}, {"id": "s", "type": "scene-3d"}]}).to_string();
    d.write("art/street.rsmps.json", &street(false));
    d.write("art/hero.rsmps.json", &hero(false));
    assert!(d.sync().iter().any(|l| l.contains("has no Output node") && l.contains("model = true")));
    d.write("mote.toml", "[make.\"art/street.rsmps.json\"]\nmodel = true\n");
    let said = d.sync();
    assert!(said.iter().any(|l| l.starts_with("art/street.rsmps.json: rsmps made art/street.glb") && l.contains("Lights are not saved")), "{said:?}");
    assert!(d.read("art/street.glb").starts_with(" with c=") && d.read("art/street.glb").ends_with("hero.glb"), "{}", d.read("art/street.glb"));
    d.write("mote.toml", "[make.\"art/street.rsmps.json\"]\nmodel = [\"Car\", \"Old lamp\"]\n");
    assert!(d.sync()[0].starts_with("art/street.rsmps.json: rsmps made art/street/Car.glb, art/street/Old lamp.glb"));
    assert!(d.read("art/street/Car.glb").starts_with("Car with"));
    d.write("mote.toml", "[make.\"art/street.rsmps.json\"]\nmodel = [\"Cart\"]\n");
    assert!(d.sync()[0].contains("No node with 3D is called \"Cart\""), "a long list does not hide the reason");
    d.write("art/street.rsmps.json", &street(true));
    assert!(d.sync()[0].contains("cannot save 3D"));
}

/// The desktop app of RSMPS brings `rsmps.cmd`. It is found before PATH knows of it, and words with spaces
/// and quotes get through `cmd`.
#[cfg(windows)]
fn the_command_of_the_app_is_found() {
    let d = Dir::new("app & co");
    let me = me(&[]);
    d.write("local/Microsoft/WindowsApps/rsmps.cmd", &format!("@echo off\r\nrem RSMPS command (made by the RSMPS app)\r\nsetlocal DisableDelayedExpansion\r\n\"{}\" \"{}\" %*\r\nexit /b %errorlevel%\r\n", me[0], me[1]));
    std::env::set_var("LOCALAPPDATA", d.0.join("local"));
    let all = mote_link::with("").unwrap();
    let run = &all.iter().find(|t| t.name == "rsmps").unwrap().run;
    assert!(run.len() == 1 && run[0].ends_with("rsmps.cmd"), "{run:?}");
    d.write("art/my fire.rsmps.json", &json!({"frames": 4, "nodes": [{"id": "n", "type": "image-out"}]}).to_string());
    let made: Vec<String> = make::sync_with(&d.0, &all).unwrap().iter().map(ToString::to_string).collect();
    assert_eq!(made, ["art/my fire.rsmps.json: rsmps made art/my fire.png, art/my fire.frames"]);
    d.write("art/my fire.rsmps.json", &json!({"nodes": []}).to_string());
    d.write("mote.toml", "[make.\"art/my fire.rsmps.json\"]\nmodel = [\"Old lamp\"]\nargs = [\"100%\", \"a^b\"]\n");
    make::sync_with(&d.0, &all).unwrap();
    assert!(d.read("art/my fire.glb").starts_with("Old lamp with"));
}

fn nothing_of_others_is_replaced() {
    let d = Dir::new("mine");
    d.write("a.paint", "a");
    d.write("a.png", "drawn by hand");
    assert!(d.sync()[0].contains("was not made from it"));
    assert_eq!(d.read("a.png"), "drawn by hand");
    std::fs::remove_file(d.0.join("a.png")).unwrap();
    d.sync();
    d.write("a.png", "improved by hand");
    d.write("a.paint", "b");
    assert!(d.sync()[0].contains("changed by hand"));
    assert_eq!(d.read("a.png"), "improved by hand");
    // A damaged record stops everything instead of guessing.
    d.write("made.json", "{");
    assert!(make::sync_with(&d.0, &tools()).unwrap_err().contains("made.json"));
}

fn saved_while_the_game_runs() {
    let d = Dir::new("live");
    d.write("tools.toml", &format!("[paint]\nfiles = [\".paint\"]\nrun = {}\nmake = [\"{{in}}\", \"{{out}}/{{name}}\"]\n", serde_json::to_string(&me(&["paint"])).unwrap()));
    let mut m = Maker::with(mote_link::with(&d.read("tools.toml")).unwrap(), &d.0);
    assert!(m.poll(&d.0).is_empty() && !m.is_busy());
    d.write("a.paint", "a");
    let mut told = vec![];
    for _ in 0..500 {
        told.extend(m.poll(&d.0));
        if !told.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(told[0].to_string(), "a.paint: paint made a.png");
    assert_eq!(d.read("a.png"), "aa");
}

fn talk(mut c: Client) {
    assert_eq!(c.instructions, "Be kind.");
    assert_eq!(c.tools().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["echo", "fail"]);
    let a = c.call("echo", json!({"a": "ő"}), 10).unwrap();
    assert_eq!((a.text.as_str(), a.images[0].1.as_slice()), ("{\"a\":\"ő\"}", &[1u8, 2, 3][..]));
    assert_eq!(c.call("fail", json!({}), 10).unwrap_err(), "it did not work");
}

fn a_server_on_standard_input() {
    talk(Client::connect(&Server { url: None, run: me(&["mcp"]) }).unwrap());
    // The address first, then the program.
    talk(Client::connect(&Server { url: Some("http://127.0.0.1:9/mcp".into()), run: me(&["mcp"]) }).unwrap());
    let e = Client::connect(&Server { url: Some("http://example.com/mcp".into()), run: vec![] }).err().unwrap();
    assert!(e.contains("on this computer"), "{e}");
}

fn a_server_over_http() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for (i, c) in l.incoming().flatten().enumerate() {
            let mut r = std::io::BufReader::new(c);
            let (mut n, mut line) = (0, String::new());
            while r.read_line(&mut line).unwrap() > 2 {
                if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                    n = v.trim().parse().unwrap();
                }
                line.clear();
            }
            let mut body = vec![0; n];
            r.read_exact(&mut body).unwrap();
            let c = r.get_mut();
            match answer(&serde_json::from_slice(&body).unwrap()) {
                None => write!(c, "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n").unwrap(),
                // As events in pieces, or as one document.
                Some(a) if i % 2 == 0 => {
                    let t = format!("event: message\ndata: {a}\n\n");
                    let (x, y) = t.as_bytes().split_at(20);
                    write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n", x.len()).unwrap();
                    c.write_all(x).unwrap();
                    write!(c, "\r\n{:x}\r\n", y.len()).unwrap();
                    c.write_all(y).unwrap();
                    write!(c, "\r\n0\r\n\r\n").unwrap();
                }
                Some(a) => {
                    let t = a.to_string();
                    write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{t}", t.len()).unwrap();
                }
            }
        }
    });
    talk(Client::connect(&Server { url: Some(format!("http://127.0.0.1:{port}/mcp")), run: vec![] }).unwrap());
}

fn the_users_file() {
    let t = mote_link::with("[blender]\nmcp = [\"blender-mcp\"]\n[krita]\ndoc = \"Krita\"\nmcp = \"http://127.0.0.1:5000/mcp\"").unwrap();
    let of = |n: &str| t.iter().find(|t| t.name == n).unwrap().mcp.clone().unwrap();
    assert_eq!(of("blender").run, ["blender-mcp"]);
    assert_eq!(of("krita").url.unwrap(), "http://127.0.0.1:5000/mcp");
    assert!(mote_link::with("[x]\nfiles = [\".x\"]").unwrap_err().contains("no `make`"));
    assert!(mote_link::with("[x]\nfiels = []").is_err());
}

fn a_film_is_written() {
    use mote_link::film::Film;
    let d = Dir::new("film");
    let take = |to: &str, look: Option<&str>| {
        let mut f = Film::new(&d.0.join(to), 30, (4, 2))?;
        for i in 0..3 {
            f.picture(&[i; 32], || Ok(vec![i]))?;
        }
        f.finish(b"sound", look.map(|l| d.0.join(l)).as_deref())
    };
    take("out/a.mp4", None).unwrap();
    assert_eq!(d.read("out/a.mp4"), "96 bytes of 4x2 with sound");
    d.write("look.rsmps.json", "{}");
    d.write("bad.rsmps.json", r#"{"bad": true}"#);
    take("out/a.mp4", Some("look.rsmps.json")).unwrap();
    assert_eq!(d.read("out/a.mp4"), "graded 96 bytes of 4x2 with sound at 30");
    let e = take("out/a.mp4", Some("bad.rsmps.json")).unwrap_err();
    assert!(e.contains("RSMPS: no such node") && e.contains("without the look"), "{e}");
    assert_eq!(d.read("out/a.mp4"), "96 bytes of 4x2 with sound");
    // Given up: nothing is left over.
    drop(Film::new(&d.0.join("out/b.mp4"), 30, (4, 2)).unwrap());
    assert_eq!(std::fs::read_dir(d.0.join("out")).unwrap().count(), 1);
    // A folder is emptied of an earlier film, and of nothing else.
    take("frames", None).unwrap();
    std::fs::write(d.0.join("frames/frame_00009.png"), "old").unwrap();
    take("frames", None).unwrap();
    assert!(d.has("frames/frame_00002.png") && !d.has("frames/frame_00009.png") && d.read("frames/sound.wav") == "sound");
    d.write("frames/mine.txt", "");
    assert!(take("frames", None).unwrap_err().contains("other files"));
    assert!(take("a.gif", None).is_err());
}

fn a_link_holds_a_graph() {
    let link = "Open this:\nhttps://gustafmos.github.io/rsmps/#g=bZDPTsMwDIffxeespDDQyDtwAokD2iE0bhO0_JGTDqYq746zTjAkLpHlfN_PThbIg0WvQQFln_LNRDpZEHBEyi4GULcC0LhyrnsBXht8dcWyILtH2cnNOxbd3W_ZCdoj918iDS0iUfzAoYBa4NOZpjxsBVh0k-Vmq8eUQe0EmJn0z4RDjAlUoRm5xjAV-xRNyyU8MHVEjiYckTAM-OzaVS93svJ85jjwbQFnmA8MllNqaoguN-8LlBRwOp9Jk_aML7WKixHn8us4ryfcrC327uR_5r79znQ9FXvmR4q-vbttdNkkReJXr6nAy5Z4BaxT_iJ1X78B\nand more";
    let g: Json = serde_json::from_str(&mote_link::graph_of_link(link).unwrap()).unwrap();
    assert_eq!((&g["name"], g["nodes"].as_array().unwrap().len()), (&json!("Torch"), 2));
    assert!(mote_link::graph_of_link("#g=AAAA").is_none() && mote_link::graph_of_link("no link").is_none());
}
