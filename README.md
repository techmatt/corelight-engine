# corelight-engine

Rules engine for Corelight, a sci-fi roguelike deckbuilder with Monster Train-style unit
placement. The rules are kept fully separate from any front end so runs can be simulated
at scale. The standing contract and engine invariants are in [CLAUDE.md](CLAUDE.md).
The game rules are specified in [docs/rules.md](docs/rules.md); the code follows it.

## Layout

| Path | What it is |
|---|---|
| `crates/corelight-core` | The rules. Pure and deterministic: no I/O, no clock, seeded per-purpose RNG streams in the state, serde-serializable state. API: `new_run(seed)`, `legal_actions(&state)`, `apply(&state, &action) -> Result<(state, events), String>`, `preview_end_turn(&state)`, plus `apply_mut` for hot loops and `content()` for the parsed data. |
| `crates/corelight-sim` | Native CLI: plays runs with a random agent and a greedy (beam-search) agent over a seed range, prints win rate / battles cleared / core HP / runtime, and replay-checks every run. |
| `crates/corelight-wasm` | wasm-bindgen bindings, JSON strings in and out: `version()`, `content()`, `new_run(seed)` (`seed` is a decimal **string**), `legal_actions(state)`, `apply(state, action)` and `preview_end_turn(state)` (both return an `Outcome` object with separate `.state` and `.events` JSON strings; illegal actions throw a string). Full table in [docs/rules.md §9](docs/rules.md#9-api). |
| `content/` | Game data (JSON), embedded into the engine at compile time. See [content/README.md](content/README.md). |
| `docs/rules.md` | The rules spec: board, turn structure, resolution order, API shapes. |

Core source map: `content.rs` (data types + embedded JSON), `state.rs` (state, board and
layout, places, RNG streams and their string serialization), `action.rs` (actions,
targets, legality incl. the no-useless-target filter), `battle.rs` (all rules and round
resolution), `run.rs` (public API), `event.rs` (event types).

JSON notes: `state.seed` and the RNG stream fields are decimal strings (they exceed JS's
53-bit integers). `preview_end_turn` stops before the next turn's draw, so it is not the
same as `apply(state, end_turn)`.

## Toolchain

- Rust stable (built with 1.98.1), target `wasm32-unknown-unknown`
  (`rustup target add wasm32-unknown-unknown`).
- wasm-pack (`cargo install wasm-pack --locked`).

## Build

```sh
cargo build --workspace                 # native build
cargo test --workspace                  # tests
wasm-pack build crates/corelight-wasm --target web   # wasm package -> crates/corelight-wasm/pkg
```

`wasm-pack build` can also be run from inside `crates/corelight-wasm` as
`wasm-pack build --target web`. On first run it downloads a matching `wasm-bindgen` CLI
and `wasm-opt` into its cache, so it needs network once. `pkg/` is git-ignored.

## Simulation CLI

Always build the sim in release; the greedy agent's search is far slower in debug.

```sh
cargo run --release -p corelight-sim -- --runs 200            # both agents, seeds 0..200
cargo run --release -p corelight-sim -- --agent greedy --runs 50 --seed 1000
cargo run --release -p corelight-sim -- --agent random --runs 1 --seed 7 --trace   # print every action + event
```

| Flag | Default | Meaning |
|---|---|---|
| `--agent random\|greedy\|all` | `all` | Which agents to run. |
| `--runs N` / `--seed S` | `100` / `0` | Seeds `S..S+N`, one run per seed per agent. |
| `--beam W` / `--depth D` | `4` / `4` | Greedy search: beam width and max actions searched per turn. |
| `--max-actions N` | `20000` | Per-run action cap; a run hitting it counts as a timeout (not a win). |
| `--trace` | off | Print actions and events (JSON lines) for the first seed. |

Columns: `win %`, mean `battles` cleared (of 4), mean final `core hp` (losses count 0),
mean `turns`, `timeouts`, `ms/run` (includes the replay pass, so about 2x a bare run) and
`replay` (runs whose seed + action list reproduced the same final state hash). The exit
code is 1 if any replay mismatches.

The greedy agent plans once per turn: beam search over that turn's action sequences
(EndTurn excluded), scoring each candidate state by `preview_end_turn`, then plays the best
sequence found. It never sees hidden cards: `preview_end_turn` stops before the next
draw, and a searched action that draws (or reshuffles) ends its branch of the search. It
picks the most expensive offered card as its reward. Its scoring heuristic is `score` in
`crates/corelight-sim/src/agents.rs`.

The random agent picks uniformly among legal actions, and crew moves are most of them
on a busy board, so it spends much of its energy shuffling crew. Treat it as a floor,
not a model of a weak player.

Building `corelight-sim` in release while a sim from the same `target/` is running fails
on Windows (the exe is locked); wait for the run to finish.
