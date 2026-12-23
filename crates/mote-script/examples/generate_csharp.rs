//! Writes `csharp/Mote.Sdk/Generated/*.cs` from the engine's own tables.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../csharp/Mote.Sdk/Generated");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in mote_script::codegen::generate(&mote_script::codegen::all_globals()) {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
            continue;
        }
        std::fs::write(&path, text).unwrap();
        println!("wrote {}", path.display());
    }
}
