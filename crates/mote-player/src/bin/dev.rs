//! The player of a developer's release: the project that lies next to it, with the tools of `mote play`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    mote_player::release_main()
}
