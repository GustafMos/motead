//! The C# mirror of the engine must be up to date.
#![cfg(not(target_arch = "wasm32"))]

use mote_script::codegen::{all_globals, generate};

#[test]
fn generated_csharp_is_current() {
    let globals = all_globals();
    assert!(globals.iter().any(|g| g.name == "tree.change_scene"), "the sources were not read");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../csharp/Mote.Sdk/Generated");
    for (name, text) in generate(&globals) {
        let there = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        assert!(there.replace("\r\n", "\n") == text, "{name} is out of date; run `cargo run -p mote-script --example generate_csharp`");
    }
}
