//! Releases as players get them: built, started and compared with the project. These build
//! players in release mode, which takes minutes the first time.
#![cfg(target_os = "linux")]

mod common;
use common::*;
use mote_agent::server::Client;
use mote_core::input::InputEvent;
use mote_player::export::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn ready() -> bool {
    if mote_script::project::dotnet_root().is_none() {
        skip(".NET");
        return false;
    }
    if !has("which", &["Xvfb"]) {
        skip("Xvfb");
        return false;
    }
    true
}

/// The sample game played well: run, jump on platforms, collect, open and close the menu.
fn recording(root: &Path) -> mote_runtime::Replay {
    let key = |k: &str, pressed| InputEvent::Key { key: k.into(), pressed };
    let click = |x, y| vec![InputEvent::MouseMove { x, y, dx: 0.0, dy: 0.0 }, InputEvent::MouseButton { button: "left".into(), pressed: true }];
    let up = || vec![InputEvent::MouseButton { button: "left".into(), pressed: false }];
    let inputs = BTreeMap::from([
        (10, vec![key("D", true)]),
        (30, vec![key("Space", true)]),
        (34, vec![key("Space", false)]),
        (90, vec![InputEvent::PadAxis { pad: 0, axis: "left_x".into(), value: 0.7 }]),
        (95, vec![key("D", false)]),
        (140, vec![InputEvent::PadButton { pad: 0, button: "south".into(), value: 1.0 }]),
        (160, vec![InputEvent::PadButton { pad: 0, button: "south".into(), value: 0.0 }]),
        (200, click(320.0, 20.0)),
        (203, up()),
        (210, vec![InputEvent::Text { text: "Zoë".into() }]),
        (230, click(592.0, 20.0)),
        (233, up()),
        (260, vec![key("ArrowDown", true)]),
        (262, vec![key("ArrowDown", false)]),
        (270, vec![key("ArrowLeft", true)]),
        (272, vec![key("ArrowLeft", false)]),
        (290, vec![key("ArrowUp", true)]),
        (292, vec![key("ArrowUp", false)]),
        (300, vec![key("Enter", true)]),
        (302, vec![key("Enter", false)]),
        (330, vec![InputEvent::ReleaseAll, key("A", true)]),
    ]);
    reference(root, &inputs, 480).unwrap()
}

#[test]
fn a_release_plays_like_the_project() {
    if !ready() {
        return;
    }
    let root = game("coins", "release/coins");
    std::fs::write(root.join("art/LICENSE.txt"), "The hero is by the tests.\n").unwrap();
    let out = root.join("dist/linux");
    let r = export(&root, "linux", &out, &ExportOptions { archive: true, ..Default::default() }).unwrap();
    println!("{r:#?}");
    let names: Vec<&str> = r.files.keys().map(String::as_str).collect();
    assert_eq!(names, ["Coin-Run", "game.pack", "icon.png", "licenses.txt", "scripts.so"]);
    let licenses = std::fs::read_to_string(out.join("licenses.txt")).unwrap();
    for part in ["/symphonia-core/", ".NET (MIT)", "Inter, a typeface", "art/LICENSE.txt\n\nThe hero is by the tests."] {
        assert!(licenses.contains(part), "{part}");
    }
    let pack = String::from_utf8_lossy(&std::fs::read(out.join("game.pack")).unwrap()).into_owned();
    assert!(pack.contains("art/hero.png") && !pack.contains("Player.cs") && !pack.contains("tiles.txt"));
    // Nothing of the workshop is delivered.
    let program = std::fs::read(out.join("Coin-Run")).unwrap();
    // (`Bearer ` alone says nothing: the library that connects players has it too.)
    for word in ["live.json", "requests from web pages are refused", "notes.md", "tools/call", "shelf.json", "EditGhost"] {
        assert!(!program.windows(word.len()).any(|w| w == word.as_bytes()), "the release contains `{word}`");
    }

    let replay = recording(&root);
    assert!(replay.hashes.len() >= 9);
    let v = verify(&out, &replay, Some(&root), Some(&root.join("dist/linux.png"))).unwrap();
    assert_eq!(v.hashes, replay.hashes);
    println!("{v:#?}");

    // The comparison does notice a difference.
    let mut other = replay.clone();
    other.inputs.remove(&30);
    let e = verify(&out, &other, Some(&root), None).unwrap_err();
    assert!(e.contains("plays differently") && e.contains("tick 60"), "{e}");
    // And a release with a missing part says so.
    std::fs::remove_file(out.join("game.pack")).unwrap();
    assert!(verify(&out, &replay, None, None).unwrap_err().contains("game.pack is missing"));
}

#[test]
fn a_web_release_plays_like_the_project() {
    if !ready() {
        return;
    }
    for name in ["coins", "roll"] {
        let root = game(name, &format!("web/{name}"));
        let out = root.join("dist/web");
        let r = export(&root, "web", &out, &ExportOptions::default()).unwrap();
        println!("{name}: {} KB, {} KB compressed, {:?}", r.bytes / 1024, r.compressed / 1024, r.notes);
        let replay = if name == "coins" { recording(&root) } else { reference(&root, &exercise(&root, 420).unwrap(), 420).unwrap() };
        let v = verify(&out, &replay, Some(&root), Some(&root.join("dist/web.png"))).unwrap();
        println!("{v:#?}");
    }
}

/// The same project gives the same release, and a small change a small update, in every way that updates take.
#[test]
fn small_changes_are_small_updates() {
    let root = game("fall", "updates/fall");
    let noise = |seed: u32, n: usize| -> Vec<u8> { (0..n as u32).scan(seed, |s, _| { *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); Some((*s >> 24) as u8) }).collect() };
    std::fs::create_dir_all(root.join("art")).unwrap();
    for i in 0..30 {
        std::fs::write(root.join(format!("art/{i:02}.bin")), noise(i, 900_000)).unwrap();
    }
    std::fs::write(root.join("words.txt"), "Good morning.\n".repeat(50)).unwrap();
    // The program is not what this is about.
    let program = root.join("dist/program");
    std::fs::create_dir_all(root.join("dist")).unwrap();
    std::fs::write(&program, noise(99, 3_000_000)).unwrap();
    let o = ExportOptions { player: Some(program), force: true, ..Default::default() };
    let make = |name: &str| {
        let out = root.join("dist").join(name);
        export(&root, "linux", &out, &o).unwrap();
        out
    };
    let one = make("one");
    let same = compare(&one, &make("same")).unwrap();
    assert!(same.causes.is_empty() && same.shop == 0 && same.removed == 0, "{same}");

    std::fs::write(root.join("words.txt"), format!("{}Good night.\n", "Good morning.\n".repeat(50))).unwrap();
    let text = compare(&one, &make("text")).unwrap();
    println!("{text}");
    assert!(text.size > 29_000_000 && text.shop < 2_200_000 && text.shop_in_place < 2_200_000 && text.own < 500_000, "{text}");
    assert!(text.causes[0].name == "words.txt" && !text.causes[0].added, "{text}");

    std::fs::write(root.join("art/07.bin"), noise(1000, 950_000)).unwrap();
    std::fs::remove_file(root.join("art/20.bin")).unwrap();
    std::fs::write(root.join("art/new.bin"), noise(1001, 10_000)).unwrap();
    let art = compare(&root.join("dist/text"), &make("art")).unwrap();
    println!("{art}");
    assert_eq!(art.removed, 1);
    assert!(art.causes[..2].iter().any(|c| c.name == "art/07.bin" && !c.added));
    assert!(art.causes.iter().any(|c| c.name == "art/new.bin" && c.added));
    assert!(art.shop < 6_500_000 && art.own < 1_800_000, "{art}");

    // An export over an earlier one says it by itself, and leaves nothing behind.
    let r = export(&root, "linux", &root.join("dist/one"), &o).unwrap();
    assert!(r.notes[0].starts_with("update from the release that was here before: "), "{:?}", r.notes);
    assert!(std::fs::read_dir(root.join("dist")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".before")));

    // The commands: two versions on a web host, and a copy that follows.
    let word = |p: &str| root.join("dist").join(p).to_string_lossy().into_owned();
    let run = |f: fn(&[String]) -> Result<String, String>, a: &[String]| f(a).unwrap();
    println!("{}", run(publish_command, &[word("text"), word("web")]));
    println!("{}", run(update_command, &[word("web"), word("Installed")]));
    println!("{}", run(publish_command, &[word("art"), word("web"), "--version".into(), "2".into()]));
    let said = run(update_command, &[word("web"), word("Installed")]);
    assert!(said.contains("is version 2 now"), "{said}");
    assert!(compare(&root.join("dist/art"), &root.join("dist/Installed")).unwrap().causes.is_empty());
    assert!(update_command(&[word("web"), root.join("art").to_string_lossy().into_owned()]).unwrap_err().contains("not a release"));
}

/// Otherwise each developer's computer would make another update.
#[test]
fn scripts_are_the_same_wherever_they_are_compiled() {
    if !ready() {
        return;
    }
    let make = |place: &str| {
        let root = game("coins", place);
        let r = mote_script::project::publish_native(&root, &mote_script::project::host_rid(), false).unwrap();
        assert!(r.ok, "{:?}", r.diagnostics);
        std::fs::read(r.assembly).unwrap()
    };
    let (a, b) = (make("same/here"), make("same/in another folder"));
    let different = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    assert!(a.len() == b.len() && different == 0, "{} and {} bytes, {different} of them different", a.len(), b.len());
}

/// Both use the same player: the second must not build it anew while the first still reads it.
#[test]
fn two_web_exports_at_once() {
    let (_, turn) = web_player(true, &mut vec![]).unwrap();
    std::thread::scope(|s| {
        let second = s.spawn(|| web_player(true, &mut vec![]).unwrap());
        std::thread::sleep(std::time::Duration::from_secs(5));
        assert!(!second.is_finished(), "the second export did not wait");
        drop(turn);
        let (folder, _turn) = second.join().unwrap();
        assert!(std::fs::read(folder.join("mote_player_bg.wasm")).unwrap().starts_with(b"\0asm"));
    });
}

/// Another system made here, once without scripts.
#[test]
fn a_windows_release_plays_like_the_project() {
    if !has("which", &["wine"]) || !has("which", &["x86_64-w64-mingw32-gcc"]) || !has("which", &["Xvfb"]) {
        return skip("Wine, MinGW and Xvfb");
    }
    let root = game("fall", "windows/fall");
    let out = root.join("dist/windows");
    let r = export(&root, "windows", &out, &ExportOptions { archive: true, ..Default::default() }).unwrap();
    assert!(r.files.keys().eq(["Fall.exe", "game.pack", "licenses.txt"]) && r.archive.unwrap().ends_with("Fall-0.1.0-windows.zip"));
    let exe = std::fs::read(out.join("Fall.exe")).unwrap();
    assert!(!exe.windows(9).any(|w| w == b"libstdc++"), "a library of the compiler would have to come along");
    let wide = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    for part in [wide("ProductName"), wide("dev.mote.fall"), b"\x89PNG\r\n".to_vec()] {
        assert!(exe.windows(part.len()).any(|w| w == part), "{} is missing", String::from_utf8_lossy(&part));
    }
    let replay = reference(&root, &BTreeMap::new(), 300).unwrap();
    println!("{:#?}", verify(&out, &replay, Some(&root), Some(&root.join("dist/windows.png"))).unwrap());
}

/// Scripts for another system: .NET's runtime comes along, and none has to be installed.
#[test]
fn a_windows_release_brings_dotnet_for_its_scripts() {
    if !ready() || !has("which", &["wine"]) || !has("which", &["x86_64-w64-mingw32-gcc"]) || !has("which", &["Xvfb"]) {
        return skip("Wine, MinGW and Xvfb");
    }
    let root = game("coins", "windows/coins");
    let out = root.join("dist/windows");
    let r = export(&root, "windows", &out, &ExportOptions::default()).unwrap();
    let has = |f: &str| r.files.keys().any(|k| k.ends_with(f));
    for f in ["scripts/Game.dll", "scripts/Mote.Sdk.dll", "scripts/Mote.Host.dll", "/hostfxr.dll", "/coreclr.dll", "dotnet/LICENSE.TXT", "dotnet/THIRD-PARTY-NOTICES.TXT"] {
        assert!(has(f), "{f} is missing");
    }
    // What is only for debuggers stays out; Microsoft's own licence covers one of these.
    for f in ["compiler/", "project/", "Microsoft.DiaSymReader.Native.amd64.dll", "mscordbi.dll", "createdump.exe", ".pdb", "Mote.Sdk.xml"] {
        assert!(!has(f), "{f} is in the release");
    }
    println!("{:#?}", verify(&out, &recording(&root), Some(&root), Some(&root.join("dist/windows.png"))).unwrap());
}

/// `mote play` for another computer: the project lies open beside the program, its scripts compile again without the SDK,
/// and what was changed is kept outside.
#[test]
fn a_release_for_developers_can_be_changed_while_it_runs() {
    if !ready() {
        return;
    }
    let root = game("coins", "dev/coins");
    let out = root.join("dist/linux");
    let r = export(&root, "linux", &out, &ExportOptions { dev: true, ..Default::default() }).unwrap();
    for f in ["project/scripts/Player.cs", "project/mote.toml", "project/art/hero.png", "compiler/Mote.Compiler.dll", "compiler/Mote.Generators.dll", "scripts/delivered"] {
        assert!(r.files.contains_key(f), "{f} is missing");
    }
    assert!(!r.files.keys().any(|f| f.ends_with("tiles.txt") || f.ends_with(".pack")));
    // Whoever has it can play with those who have the release for players.
    std::fs::write(root.join("shelf.json"), "{}").unwrap();
    let players = root.join("dist/players");
    export(&root, "linux", &players, &ExportOptions::default()).unwrap();
    let (theirs, mine) = (mote_runtime::PackAssets::open(std::fs::read(players.join("game.pack")).unwrap().into()).unwrap(), mote_runtime::assets::DirAssets(out.join("project")));
    assert_eq!(mote_runtime::net::deciding_files(&theirs), mote_runtime::net::deciding_files(&mine));
    assert_eq!(mote_runtime::net::version_of(&theirs), mote_runtime::net::version_of(&mine));
    std::fs::remove_file(root.join("shelf.json")).unwrap();
    let replay = recording(&root);
    assert_eq!(verify(&out, &replay, Some(&root), None).unwrap().hashes, replay.hashes);

    let (home, keep) = (root.join("home"), root.join("keep"));
    std::fs::create_dir_all(&home).unwrap();
    let mut screen = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "800x600x24", "-nolisten", "tcp"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(screen.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let _screen = Stop(screen);
    let log = std::fs::File::create(root.join("player.log")).unwrap();
    // Neither .NET nor the engine can be found from here.
    let mut c = Command::new(out.join("Coin-Run"));
    c.env_clear().env("DISPLAY", format!(":{}", line.trim())).env("HOME", &home).env("MOTE_KEEP", &keep).env("PATH", "").stdout(Stdio::null()).stderr(log);
    let mut player = Stop(c.spawn().unwrap());
    let project = out.join("project");
    let start = Instant::now();
    let mut client = loop {
        if let Some(c) = Client::connect(&project) {
            break c;
        }
        let ended = player.0.try_wait().unwrap();
        assert!(ended.is_none() && start.elapsed() < Duration::from_secs(120), "{}", std::fs::read_to_string(root.join("player.log")).unwrap());
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut ask = |cmd: &str, params| client.call(cmd, &params).map(|r| r.show()).unwrap_or_else(|e| e.unwrap_or_default());
    let mut until = |cmd: &str, params: serde_json::Value, want: &str| {
        let start = Instant::now();
        loop {
            let a = ask(cmd, params.clone());
            if a.contains(want) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "{cmd} {params}: {a}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let file = project.join("scripts/Player.cs");
    let old = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, old.replace("Speed = 150;", "Speed = 150;\n    [Export] public int Added = 77;")).unwrap();
    until("eval", json!({"exprs": ["Player.Added"]}), "77");
    // A mistake is told with its place, and the game goes on.
    std::fs::write(&file, old.replace("MoveAndSlide", "MoveAndSlid")).unwrap();
    until("status", json!({}), "scripts/Player.cs:19:9: CS0103");
    until("eval", json!({"exprs": ["Player.Added"]}), "77");
    // As it was: the scripts that came along are used again.
    std::fs::write(&file, &old).unwrap();
    until("eval", json!({"exprs": ["Player.Added"]}), "no");
    std::fs::write(&file, old.replace("Speed = 150;", "Speed = 151;")).unwrap();
    let copy = keep.join("changed/1.2.0/scripts/Player.cs");
    let start = Instant::now();
    while !std::fs::read_to_string(&copy).is_ok_and(|t| t.contains("Speed = 151;")) {
        assert!(start.elapsed() < Duration::from_secs(20), "{} is missing", copy.display());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(std::fs::read_dir(keep.join("changed/1.2.0")).unwrap().count(), 1, "only what was changed");
    assert!(!project.join(".mote/saves").exists() && !project.join("playtests").exists());
}

/// The talk of a page on claude.ai, with a stand-in for what claude.ai offers.
#[test]
fn a_page_talks_only_to_its_owner() {
    if !ready() {
        return;
    }
    let root = game("coins", "talk/coins");
    std::fs::write(root.join("talk.md"), "A game about coins.\nshow: Player.speed\n").unwrap();
    let out = root.join("dist/web");
    export(&root, "web", &out, &ExportOptions { talk: true, ..Default::default() }).unwrap();
    let host = WebHost::start(&out, BTreeMap::new()).unwrap();
    let script = r##"run(async (page, log, [url]) => {
        await page.addInitScript(() => {
            const r = (globalThis.seen = { docs: {}, asked: [], results: [] });
            const sample = async (input, { tools, images }) => {
                r.asked.push({ text: input.at(-1).content, all: input[0].content, image: !!images });
                const use = (name, a) => Promise.resolve(tools.find((t) => t.name === name).execute(a)).then(String, (e) => `error: ${e.message}`);
                r.results.push(await use("look", { values: ["Player.speed", "Nobody.x"] }), await use("change", { values: { "Player.speed": 99 }, why: "Slower" }), await use("change", { values: { "Player.nothing": 1 }, why: "?" }), await use("note", { kind: "bug", text: "Too fast." }));
                return { text: "Done.", truncated: false };
            };
            sample.limits = async () => ({ images: {} });
            const parts = {
                user: { isOwner: async () => !location.search.includes("visitor") },
                sample,
                db: { doc: (path) => ({ set: async (d) => void (r.docs[path] = d) }), collection: () => ({ onSnapshot() {} }) },
            };
            globalThis.claude = { use: async (name) => ((r.used ??= []).push(name), parts[name] ?? null) };
        });
        const start = async (url) => {
            await page.goto(url);
            await page.waitForFunction(() => globalThis.__moteState && globalThis.seen.used, null, { timeout: 60000 });
        };
        const r = {};
        await start(url + "?visitor");
        await page.waitForTimeout(1000);
        r.visitor = { used: await page.evaluate(() => seen.used), button: await page.locator(".tab").count(), tools: await page.evaluate(() => typeof globalThis.mote) };
        await start(url);
        await page.locator(".tab").click();
        // Keys that move the player elsewhere.
        await page.locator("textarea").pressSequentially("wasd is fast");
        await page.keyboard.press("Enter");
        await page.waitForFunction(() => Object.values(seen.docs)[0]?.lines.length === 2, null, { timeout: 60000 });
        await page.keyboard.press("F1");
        await page.locator(".change button").click();
        await page.waitForFunction(() => document.body.lastElementChild.shadowRoot.textContent.includes("taken back"), null, { timeout: 60000 });
        return { ...r, ...(await page.evaluate(() => ({ asked: seen.asked, results: seen.results, test: Object.values(seen.docs)[0] }))), log };
    })"##;
    let r = in_browser(script, &[&host.url]).unwrap();
    assert_eq!(r["visitor"], serde_json::json!({"used": ["user"], "button": 0, "tools": "undefined"}), "{r:#}");
    let asked = r["asked"][0]["text"].as_str().unwrap();
    assert!(asked.starts_with("wasd is fast") && asked.contains("150"), "{asked}");
    assert!(r["asked"][0]["all"].as_str().unwrap().contains("A game about coins.") && r["asked"][0]["image"] == true, "{r:#}");
    let result = |i: usize| r["results"][i].as_str().unwrap().to_string();
    assert!(result(0).contains("150") && result(0).contains("Nobody") && result(1).contains("99") && result(2).starts_with("error"), "{r:#}");
    assert_eq!((&r["test"]["changes"][0]["before"]["Player.speed"], &r["test"]["notes"][0]["kind"]), (&serde_json::json!(150), &serde_json::json!("bug")), "{r:#}");
}

/// Real input events of a browser, in a development export, whose state can be asked for.
#[test]
fn a_page_takes_input() {
    if !ready() {
        return;
    }
    let root = game("coins", "page/coins");
    let out = root.join("dist/web");
    export(&root, "web", &out, &ExportOptions { dev: true, ..Default::default() }).unwrap();
    let host = WebHost::start(&out, BTreeMap::new()).unwrap();
    let shot = root.join("dist/page.png");
    let script = r##"run(async (page, log, [url, shot]) => {
        const wait = (ms) => page.waitForTimeout(ms);
        const ask = (expr) => page.evaluate((expr) => mote.call("eval", { exprs: [expr] }).then(String), expr);
        // Nothing here waits for a fixed time, because a busy computer may need seconds for a frame.
        // `page.waitForFunction` takes a promise itself for a yes, so it cannot ask the game.
        const holds = async (what, f) => {
            for (const end = Date.now() + 60000; ; await wait(50)) {
                const [ok, now] = await f();
                if (ok) return;
                if (Date.now() > end) throw new Error(`${what}, but it is ${now}`);
            }
        };
        const until = (expr, want) => holds(`${expr} should be ${want}`, async () => { const v = (await ask(expr)).replaceAll('"', ""); return [v === want, v]; });
        const until_x = (what, f) => holds(`x should be ${what}`, async () => { const v = await x(); return [f(v), v]; });
        // Three pictures, with the ticks between them.
        const frames = () => page.evaluate(async () => { for (let i = 0; i < 3; i++) await mote.screenshot(); });
        const x = async () => Number(await ask("Player.position.x"));
        const r = {};
        // A gamepad that the test can hold.
        await page.addInitScript(() => {
            globalThis.pad = { connected: true, index: 0, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, () => ({ value: 0, pressed: false })) };
            globalThis.padOn = false;
            navigator.getGamepads = () => (globalThis.padOn ? [globalThis.pad] : []);
        });
        await page.goto(url);
        await page.waitForFunction(() => globalThis.mote, null, { timeout: 60000 });
        await until("Player.on_floor", "true");
        r.soundBefore = await page.evaluate(() => __moteState().sound);

        const x0 = await x();
        await page.keyboard.down("d");
        await until_x("40 more", (v) => v > x0 + 40);
        // Focus goes away while the key is down.
        await page.evaluate(() => dispatchEvent(new Event("blur")));
        await frames();
        const a = await x();
        await frames();
        r.afterBlur = (await x()) - a;
        await page.keyboard.up("d");

        await page.evaluate(() => { padOn = true; pad.axes[0] = -1; });
        await until_x("30 less", (v) => v < a - 30);
        await page.evaluate(() => { padOn = false; });
        await frames();
        const b = await x();
        await frames();
        r.unplugged = (await x()) - b;

        // The picture keeps its shape: 1280x720 in the middle of 1280x800.
        const click = (px, py) => page.mouse.click(px * 2, py * 2 + 40);
        await click(320, 21);
        await page.waitForFunction(() => document.activeElement.id === "typing", null, { timeout: 60000 });
        await page.keyboard.type("Zoe", { delay: 30 });
        await until('Hud.get_value("#name")', "Zoe");
        await page.keyboard.press("Backspace");
        await until('Hud.get_value("#name")', "Zo");
        await click(592, 21);
        await until("Menu.visible", "true");
        await frames();
        await page.screenshot({ path: shot });
        await page.keyboard.press("Enter");
        await until("Menu.visible", "false");

        await page.setViewportSize({ width: 640, height: 360 });
        await page.waitForFunction(() => String(__moteState().size) === "640,360", null, { timeout: 60000 });
        await frames();
        await page.mouse.click(592, 21);
        await until("Menu.visible", "true");
        await page.waitForFunction(() => __moteState().sound.played > 48000, null, { timeout: 60000 });
        r.sound = await page.evaluate(() => __moteState().sound);
        // A phone takes the graphics away and gives them back.
        const lose = await page.evaluateHandle(() => document.getElementById("game").getContext("webgl2")?.getExtension("WEBGL_lose_context"));
        if (await lose.evaluate((x) => !!x)) {
            await lose.evaluate((x) => new Promise((done) => {
                document.getElementById("game").addEventListener("webglcontextlost", () => setTimeout(done, 100), { once: true });
                x.loseContext();
            }));
            await lose.evaluate((x) => x.restoreContext());
            await page.waitForFunction(() => __moteState().detail === 4, null, { timeout: 60000 });
        }
        r.picture = (await page.evaluate(() => mote.screenshot())).length;
        await page.evaluate(() => mote.call("saves", { action: "write", slot: "web" }));
        await page.evaluate(() => mote.call("global", { func: "user_data.set", args: ["volume", 0.25] }));
        const saved = await x();
        // Quit.
        await page.mouse.click(320, 245);
        await page.waitForFunction(() => !document.getElementById("message").hidden, null, { timeout: 60000 });
        r.message = await page.textContent("#message");
        // Another visit finds the saved game.
        await page.reload();
        await page.waitForFunction(() => globalThis.mote, null, { timeout: 60000 });
        await until("Player.on_floor", "true");
        r.list = String(await page.evaluate(() => mote.call("saves", { action: "list" })));
        // The menu was open in the saved game.
        r.fresh = await ask("Menu.visible");
        await page.evaluate(() => mote.call("saves", { action: "load", slot: "web" }));
        r.loaded = (await x()) - saved;
        await until("Menu.visible", "true");
        r.log = log.filter((l) => /^(error|uncaught)/.test(l));
        return r;
    });"##;
    let v = in_browser(script, &[&host.url, &shot.to_string_lossy()]).unwrap();
    println!("{v:#}");
    assert!(v["failed"].is_null(), "{v:#}");
    assert_eq!(v["afterBlur"], 0.0, "the key hangs");
    assert_eq!(v["unplugged"], 0.0, "the stick hangs");
    assert!(v["picture"].as_u64().unwrap() > 15000, "an empty picture");
    assert_eq!(v["soundBefore"]["context"], "none", "browsers forbid sound before the first key or click");
    assert_eq!(v["sound"]["context"], "running");
    assert!(v["message"].as_str().unwrap().contains("The game has ended"));
    let list = v["list"].as_str().unwrap();
    assert!(list.contains("web") && list.contains("volume = 0.25"), "{list}");
    assert!(v["fresh"] == "false" && v["loaded"] == 0.0);
    assert_eq!(v["log"], serde_json::json!([]));
}

/// Scripts and pack inside one program, played with a gamepad.
#[test]
fn a_console_port_would_run() {
    if !ready() {
        return;
    }
    let root = game("coins", "console/coins");
    let r = console_check(&root, 600).unwrap();
    println!("{r:#?}");
    assert_eq!(r.problems.len(), 1, "{:#?}", r.problems);
    assert!(r.problems[0].contains("Hud: nothing has focus") && r.problems[0].contains("name, menu"));
    assert!(r.notes.iter().any(|n| n.contains("Hud: has a text input")) && !r.notes.iter().any(|n| n.contains("Menu")));
    let m = r.memory.unwrap();
    assert!(m.ticks == 600 && m.hashes.len() >= 10 && m.engine_peak > 0.0 && m.process_peak > m.engine_peak);

    // What the check is for.
    let edit = |file: &str, from: &str, to: &str| {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        assert!(text.contains(from), "{file}");
        std::fs::write(root.join(file), text.replace(from, to)).unwrap();
    };
    edit("mote.toml", "\"key:Space\", \"mouse:left\", \"pad:south\"", "\"key:Space\"");
    edit("scripts/Coin.cs", "public void OnBodyEntered", "static readonly System.Threading.Thread T = new(() => { });\n    public void OnBodyEntered");
    let r = console_check(&root, 60).unwrap();
    for part in ["input.jump has no gamepad binding", "scripts/Coin.cs:"] {
        assert!(r.problems.iter().any(|p| p.contains(part)), "{part}: {:#?}", r.problems);
    }
}

/// A project with mistakes is not released by accident.
#[cfg(feature = "tools")]
#[test]
fn errors_stop_an_export() {
    if !ready() {
        return;
    }
    let root = game("coins", "gate/coins");
    let scene = root.join("main.scene");
    let text = std::fs::read_to_string(&scene).unwrap();
    std::fs::write(&scene, text.replace("art/hero.png", "art/hero2.png")).unwrap();
    let e = export(&root, "linux", &root.join("dist/linux"), &ExportOptions::default()).unwrap_err();
    assert!(e.contains("main.scene:") && e.contains("hero2.png") && e.contains("--force"), "{e}");
    export(&root, "linux", &root.join("dist/linux"), &ExportOptions { force: true, ..Default::default() }).unwrap();
}

#[test]
fn exports_explain_what_they_cannot_do() {
    let root = game("coins", "refuse/coins");
    let to = |target: &str| export(&root, target, &root.join("dist/x"), &ExportOptions::default()).unwrap_err();
    assert!(to("macos").contains("--ci"), "{}", to("macos"));
    assert!(to("console").contains("PLATFORMS.md"));
    assert!(to("ps5").contains("web, windows, macos, linux"));
    let (file, text) = workflow(&root).unwrap();
    assert!(file.ends_with(".github/workflows/release.yml"));
    assert!(text.contains("setup-dotnet") && !text.contains("@ENGINE@") && !text.contains("@PROJECT@"));
}

#[test]
fn only_a_release_for_testers_measures_itself() {
    if !ready() || !has("which", &["xdotool"]) {
        return;
    }
    let root = game("coins", "testers/coins");
    let player = root.join("scripts/Player.cs");
    let old = std::fs::read_to_string(&player).unwrap();
    std::fs::write(&player, old.replace("Speed = 150;", "Speed = 150;\n    public override void _Ready() => throw new System.InvalidOperationException(\"the ice broke\");")).unwrap();
    let scene = std::fs::read_to_string(root.join("main.scene")).unwrap();
    // The first node of the scene gets a script, if it has none, that says something about the game.
    std::fs::write(root.join("scripts/About.cs"), "using Mote;\npublic partial class About : Node2D { public string GetDebugText() => \"Coins: 7\\nPlace: here, now\"; }\n").unwrap();
    let head = scene.lines().next().unwrap().to_string();
    assert!(!scene.lines().nth(1).unwrap().contains("script"), "{scene}");
    std::fs::write(root.join("main.scene"), scene.replacen(&head, &format!("{head}\n  script = \"About\""), 1)).unwrap();

    let make = |name: &str, test| {
        let out = root.join("dist").join(name);
        export(&root, "linux", &out, &ExportOptions { test, ..Default::default() }).unwrap();
        out
    };
    let (testers, players) = (make("testers", true), make("players", false));
    let id = |out: &Path| mote_runtime::net::version_of(&mote_runtime::PackAssets::open(std::fs::read(out.join("game.pack")).unwrap().into()).unwrap());
    assert_eq!(id(&testers), id(&players), "they can play together");

    let mut screen = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "800x600x24", "-nolisten", "tcp"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(screen.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let (_screen, display) = (Stop(screen), format!(":{}", line.trim()));
    let play = |out: &Path, name: &str| {
        let (home, keep) = (root.join("home"), root.join(name));
        std::fs::create_dir_all(&home).unwrap();
        let mut p = Stop(Command::new(out.join("Coin-Run")).env("DISPLAY", &display).env("HOME", &home).env_remove("XDG_DATA_HOME").env_remove("WAYLAND_DISPLAY").env("MOTE_KEEP", &keep).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        let x = |args: &[&str]| {
            let o = Command::new("xdotool").args(args).env("DISPLAY", &display).output().unwrap();
            assert!(o.status.success(), "xdotool {args:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let window = x(&["search", "--sync", "--onlyvisible", "--pid", &p.0.id().to_string()]).lines().next().unwrap().to_string();
        x(&["windowfocus", "--sync", &window]);
        std::thread::sleep(Duration::from_secs(2));
        x(&["key", "F7"]);
        x(&["key", "F8"]);
        // The table begins after ten seconds.
        std::thread::sleep(Duration::from_secs(13));
        assert!(p.0.try_wait().unwrap().is_none(), "it still plays");
        keep
    };
    let (keep, nothing) = (play(&testers, "keep"), play(&players, "nothing"));
    assert!(!nothing.exists(), "a release for players writes none of this");
    assert_eq!(std::fs::read_to_string(keep.join("shown.txt")).unwrap(), "full");
    let only = |dir: &str| {
        let all: Vec<_> = std::fs::read_dir(keep.join(dir)).unwrap().map(|f| f.unwrap().path()).collect();
        assert_eq!(all.len(), 1, "{all:?}");
        all[0].clone()
    };
    let report = only("reports");
    let text = std::fs::read_to_string(report.join("report.txt")).unwrap();
    for part in ["Coin Run", "Pictures a second: ", "Graphics card: ", "Version: 1.2.0", "\nCoins: 7\nPlace: here, now\n", "Errors:", "the ice broke"] {
        assert!(text.contains(part), "`{part}` is missing in {text}");
    }
    assert!(image::open(report.join("picture.png")).unwrap().width() > 100);
    assert!(mote_core::saves::read_info(&std::fs::read(report.join("report.save")).unwrap()).is_ok());
    let table = std::fs::read_to_string(only("measured")).unwrap();
    println!("{table}\n{text}");
    assert!(table.starts_with("# Coin Run 1.2.0") && table.contains("the ice broke") && table.contains("Coins: 7; Place: here, now"), "{table}");
}
