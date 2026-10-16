//! Simulation CLI (stub): prints the initial state for a seed.
//!
//! Usage: `corelight-sim [seed]` (default seed 0).

fn main() {
    let seed = match std::env::args().nth(1) {
        Some(arg) => arg.parse().unwrap_or_else(|_| {
            eprintln!("seed must be a u64, got {arg:?}");
            std::process::exit(2);
        }),
        None => 0,
    };
    let state = corelight_core::new_game(seed);
    println!("{}", serde_json::to_string_pretty(&state).expect("state serializes"));
}
