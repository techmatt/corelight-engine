# content

Game content lives here as JSON, embedded into `corelight-core` at compile time
(`include_str!`), so the engine never does file I/O. It is parsed and cross-checked once
on first use (`corelight_core::content()`); a dangling id or malformed card panics with
the file name. Field meanings are in [docs/rules.md](../docs/rules.md) and the types in
`crates/corelight-core/src/content.rs`.

| File | What it holds |
|---|---|
| `config.json` | Board `layout` (rooms, and the `core` / `sub_core` routes from the entry room inward), slot counts, `max_shield`, `move_cost`, and economy (core hp, charge, energy, hand size, reward choices). Copied into each run's state. |
| `run.json` | The faction's `sub_core`, starter deck, reward pool, and the battle pool for each of the run's battles (last = boss). |
| `cards.json` | Crew cards (`crew`: unit stats), tactic cards (`tactic`: target kind + effects) and module cards (`module`: turret / trap / shield emitter). |
| `enemies.json` | Enemy roster: stats, `keywords`, `route` (`core` / `sub_core` / `weaker`), `behaviors`, `cycle`, `on_death`, `boss`. |
| `core_abilities.json` | Core abilities: charge cost, target kind, effects. Add an entry to add an ability. |
| `sub_cores.json` | Sub-cores: hp and the `capabilities` they power while online. |
| `battles.json` | Battles as wave lists: `delay` (rounds) plus `enemies`. |

Unit stat defaults when omitted: `armor` 0, `shield` 0, `keywords` `[]`, `squad` 0,
`behaviors` `[{"type": "attack"}]`, no `cycle`, no `on_death`; enemy `route` `core`.
