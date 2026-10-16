# content

Game content lives here as JSON, embedded into `corelight-core` at compile time
(`include_str!`), so the engine never does file I/O. It is parsed and cross-checked once
on first use (`corelight_core::content()`); a dangling id or malformed card panics with
the file name. Field meanings are in [docs/rules.md](../docs/rules.md) and the types in
`crates/corelight-core/src/content.rs`.

| File | What it holds |
|---|---|
| `config.json` | Board size (compartments per side, crew/enemy slots) and economy (core hp, charge, energy, hand size, reward choices). Copied into each run's state. |
| `run.json` | Starter deck, reward pool, and the battle pool for each of the run's battles (last = boss). |
| `cards.json` | Crew cards (`crew`: unit stats) and tactic cards (`tactic`: target kind + effects). |
| `enemies.json` | Enemy roster: stats, `behaviors`, `hold`, `growth`, `on_death`, `boss`. |
| `core_abilities.json` | Core abilities: charge cost, target kind, effects. Add an entry to add an ability. |
| `battles.json` | Battles as wave lists: `delay` (rounds) plus enemies per side. |

Unit stat defaults when omitted: `armor` 0, `shield` 0, `period` 1, `hold` false,
`squad` 0, `behaviors` `[{"type": "melee"}]`.
