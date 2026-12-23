//! Scripts in a browser: .NET's wasm module next to the engine's, in headless Chromium.
//! `MOTE_TEST_AOT=1` compiles the scripts to wasm code first, which takes minutes.
#![cfg(not(target_arch = "wasm32"))]

mod common;
use common::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn playwright() -> Option<PathBuf> {
    let mut places = vec!["playwright".to_string()];
    places.extend(["/opt/node-tools/node_modules/playwright", "/usr/lib/node_modules/playwright", "/usr/local/lib/node_modules/playwright"].map(String::from));
    places.into_iter().find(|p| Command::new("node").args(["-e", &format!("require({p:?})")]).output().is_ok_and(|o| o.status.success())).map(PathBuf::from)
}

#[test]
fn scripts_run_in_a_browser() {
    let Some(dir) = project("in_browser") else { return };
    let Some(playwright) = playwright() else {
        eprintln!("SKIPPED: this test needs node with playwright");
        return;
    };
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-target");
    let out = Command::new(env!("CARGO"))
        .args(["build", "--release", "-p", "mote-script", "--example", "web_test", "--target", "wasm32-unknown-unknown", "--no-default-features", "--target-dir"])
        .arg(&target)
        .current_dir(here)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    if text.contains("target may not be installed") {
        eprintln!("SKIPPED: run `rustup target add wasm32-unknown-unknown`");
        return;
    }
    assert!(out.status.success(), "{text}");
    let r = mote_script::project::publish_web(&dir, std::env::var_os("MOTE_TEST_AOT").is_some()).unwrap();
    assert!(r.ok, "{:#?}", r.diagnostics);
    let site = r.assembly.parent().unwrap().to_path_buf();
    std::fs::copy(target.join("wasm32-unknown-unknown/release/examples/web_test.wasm"), site.join("web_test.wasm")).unwrap();
    std::fs::copy(mote_script::project::csharp_dir().unwrap().join("web/mote-script.js"), site.join("mote-script.js")).unwrap();
    std::fs::copy(here.join("tests/web/index.html"), site.join("index.html")).unwrap();
    let size: u64 = std::fs::read_dir(&r.assembly).unwrap().flatten().map(|f| f.metadata().unwrap().len()).sum();
    println!(".NET files: {} KB", size / 1024);

    let out = Command::new("node").arg(here.join("tests/web/run.mjs")).arg(&site).env("PLAYWRIGHT", playwright).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let v: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_else(|_| panic!("{text}{}", String::from_utf8_lossy(&out.stderr)));
    assert_eq!(v["ok"], true, "{v:#}");
    println!("browser: {v}");
}
