//! The player of a released game: starts the `game.pack` next to it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    mote_player::release_main()
}
