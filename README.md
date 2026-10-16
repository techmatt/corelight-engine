# corelight-engine

Rules engine for Corelight, a sci-fi roguelike deckbuilder with Monster Train-style unit
placement. The rules are kept fully separate from any front end so runs can be simulated
at scale. The standing contract and engine invariants are in [CLAUDE.md](CLAUDE.md).

## Layout

| Path | What it is |
|---|---|
| `crates/corelight-core` | The rules. Pure and deterministic: no I/O, no clock, seeded per-purpose RNG streams in the state, serde-serializable state. Currently a placeholder `GameState` and `new_game(seed)`. |
| `crates/corelight-sim` | Native CLI for running simulations. Stub: `corelight-sim [seed]` prints the initial state as JSON. |
| `crates/corelight-wasm` | wasm-bindgen bindings for a web front end. Exports `version()` and `new_game(seed)` (state as a JSON string; `seed` is a `u64`, so JS passes a `BigInt`). |
| `content/` | Game data files, embedded into the engine at compile time. |

## Toolchain

- Rust stable (built with 1.98.1), target `wasm32-unknown-unknown`
  (`rustup target add wasm32-unknown-unknown`).
- wasm-pack (`cargo install wasm-pack --locked`).

## Build

```sh
cargo build --workspace                 # native build
cargo test --workspace                  # tests
cargo run -p corelight-sim -- 42        # run the sim stub with seed 42
wasm-pack build crates/corelight-wasm --target web   # wasm package -> crates/corelight-wasm/pkg
```

`wasm-pack build` can also be run from inside `crates/corelight-wasm` as
`wasm-pack build --target web`. On first run it downloads a matching `wasm-bindgen` CLI
and `wasm-opt` into its cache, so it needs network once. `pkg/` is git-ignored.
