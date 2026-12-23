//! A server plays the same game as a player's computer. The server program is built without
//! `view`, so it cannot be a part of this test build: `scripts/ci/server.sh` makes it first.

use mote_core::input::InputEvent;
use mote_runtime::{Game, Options};
use std::path::Path;
use std::process::Command;

#[test]
#[ignore = "needs MOTE_SERVER, see scripts/ci/server.sh"]
fn a_server_has_the_same_state() {
    let server = std::env::var("MOTE_SERVER").expect("MOTE_SERVER names the program");
    let games = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mote-player/tests/games");
    for name in ["coins", "roll", "fall"] {
        let root = games.join(name);
        let mut g = Game::open(&root, Options::default()).unwrap();
        for t in 0..400u32 {
            let key = |k: &str, pressed| InputEvent::Key { key: k.into(), pressed };
            g.step(match t % 100 {
                5 => vec![key("ArrowRight", true), key("D", true)],
                40 => vec![key("Space", true)],
                50 => vec![key("Space", false)],
                80 => vec![key("ArrowRight", false), key("D", false)],
                _ => vec![],
            });
        }
        let replay = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("server-{name}.json"));
        std::fs::write(&replay, serde_json::to_string(&g.export_replay().unwrap()).unwrap()).unwrap();
        let out = Command::new(&server).arg(&root).arg("--replay").arg(&replay).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let there: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let here = serde_json::to_value(g.world.readable_state()).unwrap();
        assert!(here.as_object().unwrap().len() > 3);
        for (path, state) in here.as_object().unwrap() {
            // What a script shows or plays goes nowhere on a server.
            let shown = |v: &serde_json::Value| {
                let mut v = v.clone();
                let ty = v["type"].as_str().unwrap_or_default().to_string();
                for k in if ty == "UILayer" { &["data"][..] } else if ty.starts_with("AudioStream") { &["playing", "playback_position"][..] } else { &[][..] } {
                    v.as_object_mut().unwrap().remove(*k);
                }
                v
            };
            assert_eq!(shown(state), shown(&there[path]), "{name}: {path}");
        }
    }
}
