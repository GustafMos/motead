#![forbid(unsafe_code)]

mod game;

use serde_json::json;
use std::process::ExitCode;

fn main() -> ExitCode {
    // `mote do tree | head` ends quietly.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if p.payload().downcast_ref::<String>().is_some_and(|m| m.starts_with("failed printing to stdout")) {
            std::process::exit(0);
        }
        hook(p);
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("help");
    match command {
        "help" | "--help" | "-h" => {
            print!("mote: a game engine for AI agents\n\n{}", game::HELP);
            ExitCode::SUCCESS
        }
        "version" | "--version" | "-V" => {
            println!(
                "{}",
                json!({"engine": "mote", "version": env!("CARGO_PKG_VERSION")})
            );
            ExitCode::SUCCESS
        }
        other => game::main(&args).unwrap_or_else(|| {
            eprintln!("unknown command `{other}`\n\n{}", game::HELP);
            ExitCode::from(2)
        }),
    }
}
