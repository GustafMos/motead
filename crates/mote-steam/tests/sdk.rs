use mote_steam::sdk::library_in;
use std::io::Write;

#[test]
fn the_library_is_found_unpacked_and_in_the_zip() {
    let dir = std::env::temp_dir().join(format!("mote-steam-sdk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let e = library_in(&dir, "windows").unwrap_err();
    assert!(e.contains("steam_api64.dll") && e.contains("partner.steamgames.com"), "{e}");
    assert!(library_in(&dir, "web").is_err());

    let mut z = zip::ZipWriter::new(std::fs::File::create(dir.join("steamworks_sdk_162.zip")).unwrap());
    for f in ["win64/steam_api64.dll", "osx/libsteam_api.dylib", "linux64/libsteam_api.so", "linuxarm64/libsteam_api.so"] {
        z.start_file(format!("sdk/redistributable_bin/{f}"), zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(f.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    for (target, name) in [("windows", "win64/steam_api64.dll"), ("macos", "osx/libsteam_api.dylib")] {
        let p = library_in(&dir, target).unwrap();
        assert!(p.ends_with(name) && std::fs::read_to_string(&p).unwrap() == name);
        assert_eq!(library_in(&dir, target).unwrap(), p);
    }

    // As Valve's zip unpacks.
    let flat = dir.join("unpacked/sdk/redistributable_bin/linux64");
    std::fs::create_dir_all(&flat).unwrap();
    std::fs::write(flat.join("libsteam_api.so"), "").unwrap();
    if cfg!(target_arch = "x86_64") {
        assert_eq!(library_in(&dir.join("unpacked"), "linux").unwrap(), flat.join("libsteam_api.so"));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
