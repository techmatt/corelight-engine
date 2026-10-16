# corelight-engine — standing contract

Rules engine for **Corelight**, a sci-fi roguelike deckbuilder with Monster Train-style
unit placement. The engine must stay fully separable from any front end so runs can be
simulated at scale. Build commands, toolchain and layout are in [README.md](README.md).

## Engine invariants

`corelight-core` is pure and deterministic:

- No I/O: no files, network, env vars, stdout or logging. Content is embedded at compile
  time from `content/`.
- No wall clock (`std::time`, `Instant`, `SystemTime`).
- No global or thread RNG (`thread_rng`, `rand::random`, `getrandom`, `OsRng`). All
  randomness comes from seeded per-purpose streams held in the state (`RngStreams`); a
  new purpose gets a new stream, never a draw from someone else's.
- No `HashMap`/`HashSet` iteration order leaking into results. Use `BTreeMap`, `Vec`, or
  sort before iterating.
- State is serde-serializable, and a run replays exactly from seed + action list.

Front-end crates (`corelight-sim`, `corelight-wasm`) are thin adapters: no rules in them.

## Working rules

- Commit to the branch you are on.
- Times are written in local 12-hour clock (e.g. 3:40pm).
- Any step expected to take over ~30 seconds (builds, `cargo install`, `wasm-pack`,
  long sims) runs in the background, with the completion waiter on the real process,
  never on a launcher wrapper that exits early.
- LF line endings everywhere; `.gitattributes` holds `* text=auto eol=lf`.
- Operational facts learned while working (build commands, toolchain quirks, layout) go
  into README.md, never only into a report.

## Report

Write the report to the path given in the conductor preamble. It starts with exactly:

```
status: done | partial | red
blocks: <what this blocks, or none>
carry: <what state.md should change, or none>
```

- Soft target ~60 lines.
- Findings, decisions and surprises only — no recap of routine steps.
- Mention tests only for a red that could not be fixed.
- The final message ends with `Report written to <path>`.
