//! Turns descriptions into models: `cargo run --release -p mote-kit --example kit -- house.kit.json house.glb [...]`
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.len() % 2 != 0 {
        eprintln!("usage: kit <in.kit.json> <out.glb> [<in> <out> ...]");
        std::process::exit(2);
    }
    for pair in args.chunks(2) {
        let start = std::time::Instant::now();
        let made = std::fs::read_to_string(&pair[0]).map_err(|e| e.to_string()).and_then(|t| mote_kit::build(&t).map_err(|e| e.to_string()));
        match made.and_then(|b| std::fs::write(&pair[1], &b).map(|_| b.len()).map_err(|e| e.to_string())) {
            Ok(n) => println!("{}: {} KB in {} ms", pair[1], n / 1024, start.elapsed().as_millis()),
            Err(e) => {
                eprintln!("{}: {e}", pair[0]);
                std::process::exit(1);
            }
        }
    }
}
