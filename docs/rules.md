# Corelight rules — v0.2

This is the source of truth for the engine (`corelight-core`), the UI and the agents. The
code follows this document; when they disagree, the code is the bug. Numbers quoted here
are the current values in `content/*.json` — the data files win if they drift.

v0.2 replaces v0.1's two-front, countdown-driven board (rejected in alpha: too wide, two
fronts, countdowns everywhere, too close to Monster Train) with one branching corridor
where everything acts every round. Run structure, cards, rewards, RNG streams, replay
and the API shape carry over.

Decisions marked **(v0.2 choice)** were underspecified in the brief and picked for
readability. They are the first things to revisit in alpha.

## 1. The run

A run is 3 regular battles (tiers 1–3) followed by a boss battle. At run start one battle
is drawn per tier from `content/run.json` (`map` RNG stream).

- The **core** HP persists across the whole run; at 0 the run is lost immediately, even
  mid-resolution. Core charge and core shield reset each battle. The **sub-core** is
  fully restored at the start of each battle (§4).
- The **deck** persists. Each battle starts with the whole deck shuffled into the draw pile.
- After winning a non-boss battle the player is offered `reward_choices` (3) distinct cards
  from the reward pool (`rewards` stream) and takes one or skips.
- Winning the boss battle wins the run.

A run is fully determined by `seed + action list`. All randomness comes from per-purpose
seeded streams in the state: `map` (battle selection), `deck` (shuffles), `rewards`
(reward offers). `combat` is reserved; combat has no randomness.

## 2. The board

```
                         ┌─ [Corridor] ─ [Reactor Hall] ─────────────┐
 airlock queue → [Junction]                                         ⟨CORE⟩
                         └─ [Aux Bay] ─ ⟨SUB-CORE⟩ ──────────────────┘
```

- The layout is data (`content/config.json` → `layout`): a list of **rooms** and two
  **routes**, `core` and `sub_core`, each a list of places from the entry room inward.
  The core is implied at the end of both. The current layout:
  - **core branch**: Junction → Corridor → Reactor Hall → core
  - **sub-core branch**: Junction → Aux Bay → sub-core → core
- Both routes start at the same **entry room** (the Junction). Places are written
  `{"room": i}` (index into `layout.rooms`), `"sub_core"` or `"core"`.
- A **room** holds up to `crew_slots` (4) crew and up to `enemy_slots` (5) enemies, each
  ordered front (index 0) to back, plus one **system socket** (§6). When a unit leaves or
  dies, those behind it close up.
- The **sub-core** and the **core** are places enemies can occupy (unlimited) but crew
  cannot. They have no socket.
- The **airlock queue** holds enemies waiting to board, front first. Unlimited and visible
  but off the board: queued enemies cannot act, be targeted or be damaged.
- **Adjacent rooms** are rooms that follow each other on a route (Junction–Corridor,
  Corridor–Reactor Hall, Junction–Aux Bay).
- **Depth** of a place is its number of steps to the core along its route (Reactor Hall
  and the sub-core are depth 1, the Junction depth 3). **Board order**, used for every
  "in order" rule below, is innermost first: the core, then each depth outward; at equal
  depth the core branch comes before the sub-core branch; front to back within a place.
  Currently: core, Reactor Hall, sub-core, Corridor, Aux Bay, Junction.

## 3. Units

| Stat | Meaning |
|---|---|
| `hp` / `max_hp` | Dies at 0 or below. Heals cap at `max_hp`. |
| `attack` | Damage per hit. 0 means the unit never attacks. |
| `armor` | Reduces **every** hit by this much (min 0). |
| `shield` | Soaks damage point for point, after armor. Capped at `max_shield` (3). |
| `keywords` | See below. |
| `squad` | Crew: +`squad` attack per *other* crew in the same room. |
| `behaviors` | What the unit does every round, in listed order. Default `[attack]`. |
| `cycle` | Optional `{every, label, behaviors}`: a visible countdown (`cycle_timer`) for the few things where waiting is the point — artillery `reload`, boss `wind-up`. |
| `route` | Enemy: `core`, `sub_core` or `weaker` (§5). |
| `on_death` | Effect resolved the moment the unit dies. |

**Rounds, not countdowns.** Every unit acts every round. A unit with a `cycle` also
decrements `cycle_timer` at each of its turns; when it reaches 0 it performs the cycle's
behaviors (after its normal ones) and resets to `every`. A new unit starts with
`cycle_timer = every`, so a reload-2 mortar fires on its second round on the board.

**Behaviors**

- `attack`: one strike according to the unit's keywords (below). Nothing to hit → nothing.
- `sweep`: a strike that hits every target in the place (as if it had *sweep*).
- `charge {amount}`: (crew) the core gains `amount` charge.
- `summon {enemy, count}`: `count` new enemies join the back of the airlock queue.

**Strikes.** By default a crew strike hits the **front enemy in its own room**; an enemy
strike hits the **front crew in its room**. An enemy in the **sub-core** hits the sub-core;
an enemy in the **core** hits the core. An enemy in a room with no crew has nothing to hit.

**Keywords**

| Keyword | Effect |
|---|---|
| `first_strike` | Crew: acts in the first-strike step, before enemies (§8). |
| `artillery` | Crew: strikes the innermost place holding enemies, anywhere (core and sub-core included). Enemy: shells the core from wherever it is. |
| `agile` | Crew: one free move per turn (§7). Enemy: slips past crew — advances even out of a room that holds crew (**v0.2 choice**, see below). |
| `hold` | Never advances. |
| `sweep` | Strikes hit every target in the place, not just the front one. |
| `pierce` | Strikes ignore armor and shield. |
| `snipe` | Strikes hit the back target instead of the front. |
| `hunt` | Strikes hit the target with the lowest hp (front-most on ties). |

Everyone in a room may strike, not just the front unit (**v0.2 choice**, as in v0.1): the
front crew is simply the one that gets hit.

**Agile enemies (v0.2 choice).** With only crew blocking advancement, one well-held
Junction stopped every enemy and routing never mattered (first sim: greedy 100% at full
hp, nothing ever reached either branch). Agile enemies — Mites, Sappers, Stalkers — slip
past crew, so the branches behind the Junction need their own defense.

**Hits.** A hit of `n`: armor reduces it to `max(0, n - armor)`, then shield soaks what is
left point for point, then hp takes the rest. *Pierce* ignores armor and shield. Card,
ability and module damage are hits too.

**Death.** A unit at 0 hp is removed at once, a `died` event is emitted, then its
`on_death` resolves fully before anything else continues. `explode {amount}` hits every
crew in the dying enemy's room for `amount` (in the sub-core: the sub-core; in the core:
the core). A dead unit that had not yet acted this round does not act.

**Shield cap (v0.2 choice).** Unit shield and core shield both soak point for point and
are capped at `max_shield` (3); gains beyond the cap are lost. No decay: a cap is one
number to read, and since everything attacks every round, shields get spent anyway.
(v0.1's "one point absorbs one whole hit" made a 1-energy Barrier cancel four hits; with
it the greedy agent shielded its way to full hp.)

## 4. Core and sub-core

**Core.** `hp` 30 for the whole run; loss at 0. Enemies in the core strike it every round.
`shield` (core shield) soaks damage like unit shield, capped at `max_shield`, reset
to 0 each battle. `charge` starts each battle at `start_charge` (0), gains
`charge_per_round` (1) at upkeep, capped at `max_charge` (10).

**Core abilities** (`content/core_abilities.json`) are used during the player's turn and
pay charge; any number per turn while charge lasts.

| Ability | Cost | Target | Effect |
|---|---|---|---|
| Pulse | 3 | — | 3 damage to every enemy at depth 0–1 (core, sub-core, Reactor Hall). |
| Bulwark | 2 | room with crew | Every crew there gains 1 shield. |
| Vent | 2 | place with enemies | Every enemy there moves one place back along its route. |

**Vent / push back.** Each enemy moves to the previous place on its route, front to back,
joining the back of the destination. An enemy in the entry room, or whose destination
room is full, stays. Being pushed into a room springs its trap (§6).

**Sub-core.** Defined by the faction (`content/sub_cores.json`; the run's sub-core is
`run.json` → `sub_core`). It has `hp` and a list of **capabilities** that apply only while
it is **online**:

| Capability | While online |
|---|---|
| `core_shield {amount}` | At upkeep, the core gains `amount` shield. |
| `energy {amount}` | +`amount` energy at the start of each turn. |
| `draw {count}` | +`count` cards drawn at the start of each turn. |
| `turret_damage {amount}` | Every turret hits for +`amount`. |
| `ability {ability}` | That core ability can only be used while the sub-core is online. |

The starter faction's sub-core is the **Shield Array** (12 hp): `core_shield 1` and
`energy 1`. With it online the player has 4 energy a turn and the core regrows a shield
point every round.

- The sub-core goes **offline** the moment an enemy enters it (`sub_core_offline`).
- Enemies in the sub-core strike its hp instead of the core. At 0 hp it is **breached**.
- **Repair (v0.2 default: a clear round).** At upkeep, an offline sub-core with no enemy
  in it and hp above 0 comes back online (`sub_core_online`). A breached sub-core stays
  offline until a repair effect (`repair_sub_core`, e.g. the Field Repair card) gives it
  hp again; it then comes online at once if no enemy is in it. Card or ability repair is
  supported by the data (`repair_sub_core`), so other defaults are a content change.
- Enemies in the sub-core do not stop there: like any enemy in a place without crew, they
  advance into the core next round.
- Hp and online state reset at the start of every battle; only core hp persists.

## 5. Routing

Every enemy has a `route` in data:

- `core` — **core-seekers**: always take the core branch.
- `sub_core` — **saboteurs**: always take the sub-core branch.
- `weaker` — take the **less-defended** branch, decided at boarding.

**Less-defended rule (v0.2 choice).** At the moment the enemy boards, each branch's
**defense** is counted over the rooms only that branch has (Corridor + Reactor Hall vs.
Aux Bay): 1 per crew plus 1 per installed module. The enemy takes the branch with lower
defense; on a tie, the core branch.

An enemy's `branch` is `null` while it waits in the airlock and is set when it boards
(the `boarded` event carries it). It never changes afterwards. Push-back moves an enemy
backwards along its own branch; it does not reroute.

## 6. Sockets and modules

Each room has one socket. **Module cards** install a module into a room's socket
(`install` target: a room). Installing into an occupied socket replaces the old module
(`module_removed`, then `module_installed`); installing the same module a socket already
holds is not legal. Modules have no hp: enemies never strike them.

| Module | Effect |
|---|---|
| Turret `{damage}` | Modules step: hits the front enemy in its room for `damage`. |
| Trap `{damage, rearm}` | When an enemy enters its room (boarding, advancing, being pushed) and the trap is armed, it hits that enemy for `damage` and disarms for `rearm` rounds (`rearm_timer`, ticks down each modules step; 0 = armed). |
| Shield emitter `{amount}` | Modules step: the front crew in its room gains `amount` shield. |

## 7. Cards and the turn

- Energy: `energy_per_turn` (3) plus sub-core energy, refilled every turn. Hand: the
  whole hand is discarded at end of turn (`discarded`); draw `hand_size` (5, plus
  sub-core draw) at the start of each turn. Hand limit `max_hand` (10); draws beyond it
  are lost (`card_burned`). Empty draw pile → shuffle the discard in (`deck` stream).
- Every energy payment emits `energy_spent`.
- **Crew cards** deploy a unit into a room at a position (0..=current crew count;
  inserting pushes those behind back). The room needs a free crew slot.
- **Tactic cards** have a target kind: `none`, `enemy`, `crew`, `room`, or `place`
  (rooms, sub-core, core).
- **Module cards** target a room (its socket).
- Played cards go to the discard pile and come round again.
- Effects split by team (no friendly fire): damage effects touch enemies, support effects
  touch crew.
- **Moving crew**: `move_crew {unit, room, position}` moves a crew member to another
  position in its room or into an adjacent room with a free slot. Costs 1 energy (`move_cost`);
  an `agile` crew member's first move each turn is free.

**No useless actions.** An action is legal only if at least one of its effects would
change something: damage needs an enemy in the target; shield needs a crew below the cap;
heal needs a wounded crew; charge needs room below `max_charge`; draw needs cards in the
draw or discard pile; vent needs an enemy that can actually move; sub-core repair needs
it damaged or offline; a move must end somewhere different.

Effects: `damage`, `pierce`, `charge_damage` (damage = current charge, not spent),
`shield`, `heal`, `buff_attack`, `push_back`, `gain_charge`, `gain_energy`, `draw`,
`damage_near_core`, `repair_sub_core`, `core_shield`.

The starter deck and reward pool are in `content/run.json`; card text in
`content/cards.json`. Build taxes in the pool:

- **Swarm** — cheap `squad` crew (Cadet, Pack Leader) and Rally Cry: stack a room four
  deep. Taxed by crew slots and by `weaker` enemies avoiding the stacked branch.
- **Core-charging** — Reactor Tech, Overcharge, Arc Lance: feed charge, spend it on
  Pulse/Vent/Bulwark and Arc Lance. Taxed by slow tempo and fragile charge crew.
- **Sockets** — Turret Kit, Snare Mine, Shield Emitter: board presence that counts as
  defense for routing but cannot block an enemy from advancing.

**Starter set (10):** Deckhand ×2, Marine ×2, Technician, Blaster Shot ×2, Barrier,
Turret Kit, Snare Mine. **Reward pool (12):** Cadet, Pack Leader, Rally Cry, Reactor Tech,
Overcharge, Arc Lance, Sharpshooter (artillery), Scout (first strike, agile), Flamer
(sweep), Shield Emitter, Field Repair, Piercing Round.

**Enemies (9):**

| Enemy | hp / atk | Route | Notes |
|---|---|---|---|
| Raider | 9 / 3 | core | — |
| Mite | 4 / 2 | weaker | agile |
| Sapper | 8 / 3 | sub_core | agile |
| Plated Hulk | 16 / 4 | core | armor 2 |
| Warden | 8 / 3 | weaker | shield 3 |
| Stalker | 8 / 4 | weaker | hunt, agile |
| Siege Mortar | 10 / 4 | core | hold, artillery, reload 2 |
| Volatile Drone | 6 / 3 | sub_core | explodes for 3 on death |
| Dreadnought (boss) | 60 / 5 | core | armor 1; wind-up 3: sweep + summon 2 Mites |

## 8. Battles, waves and the round

A battle is a fixed list of waves (`content/battles.json`): `delay` (rounds after the
previous wave or battle start, at whose end it arrives) and `enemies`. The next wave and
its timer are always visible (`battle.waves`, `battle.next_wave`, `battle.wave_timer`).
**Early call:** if at the waves step no enemy is anywhere (board or airlock), the next
wave arrives now regardless of its timer.

The battle is **won** as soon as every wave has arrived and no enemy remains anywhere;
checked after every player action and at the end of every round.

Each turn the player plays cards, uses core abilities and moves crew in any order, then
ends the turn. Ending the turn resolves one **round**:

1. **Discard** the hand (`discarded`).
2. **First strike**: crew with `first_strike` act, in board order.
3. **Enemies** act, in board order (innermost place first, front to back).
4. **Crew** without first strike act, same order.
5. **Modules**, in board order: turrets fire, shield emitters charge, traps tick their
   rearm timer.
6. **Advancement**: every enemy without `hold` in a place with no crew (or that is
   `agile`) moves one place along its route, if the destination has room (rooms: `enemy_slots`; sub-core and core
   unlimited). Processed in board order, so a space vacated further in can be filled the
   same step; each enemy moves at most once. Movers join the back. Entering a room can
   spring its trap; entering the sub-core takes it offline.
7. **Waves and boarding**: the wave timer drops by 1; at 0 (or early call) the next
   wave's enemies join the back of the airlock queue. Then enemies board the entry room
   from the front of the queue while it has room, each declaring its branch (§5).
8. **Upkeep**: sub-core repair check, then sub-core `core_shield`; the core gains charge.
9. **Victory check**, then the next turn: energy refills, agile moves reset, cards drawn.

Acting order inside steps 2–5 is fixed from a snapshot at the start of the step: units
that die first are skipped, units created during the step (summons) do not act this round.

**Loss** is immediate: the moment core hp reaches 0 the run is lost and resolution stops.

## 9. API

`corelight-core` (and `corelight-wasm`, JSON strings):

- `new_run(seed) -> state`
- `legal_actions(state) -> [action]` — duplicates of the same card in hand are listed
  once (first hand index); actions with no useful target are not listed (§7).
- `apply(state, action) -> (state, events)` — errors on an illegal action.
- `preview_end_turn(state) -> (state, events)` — the round resolved by ending the turn
  now, **stopping before the next turn starts** (no energy refill, no draw), so it never
  reveals hidden cards. If the round wins the battle the reward offer is included.

Actions (`"type"`): `play_card {hand_index, target}`, `use_ability {ability_index,
target}`, `move_crew {unit, room, position}`, `end_turn`, `choose_reward {index}`,
`skip_reward`.
Targets (`"kind"`): `none`, `unit {id}`, `place {place}`, `slot {room, position}`.
Places: `{"room": i}`, `"sub_core"`, `"core"`.

**Seeds in JSON.** `state.seed` and every RNG stream field are JSON **strings** (decimal),
so they survive JavaScript's 53-bit numbers. Each stream is
`{"seed": "<64 hex chars>", "stream": "<u64>", "word_pos": "<u128>"}`.

Events are a typed list (`"type"`): see `Event` in `crates/corelight-core/src/event.rs`.
New in v0.2: `discarded {cards}` (end-of-turn hand), `energy_spent {amount, energy}`
(every card or move payment), `crew_moved`, `boarded {unit, room, branch}`,
`cycle_fired {unit, label}`, `module_installed / module_removed / module_fired`,
`trap_sprung / trap_rearmed`, `core_shield_gained / core_shield_absorbed`,
`sub_core_hit / sub_core_breached / sub_core_offline / sub_core_online /
sub_core_repaired`. `shield_absorbed` now carries `amount`.

### wasm (`corelight-wasm`)

All functions take and return JSON strings; errors are thrown as JS strings.

| Function | Returns |
|---|---|
| `version()` | crate version string |
| `content()` | all content JSON (config incl. `layout`, cards, enemies, core abilities, sub-cores, battles, run) |
| `new_run(seed: string)` | state JSON; `seed` is a decimal `u64` string (`"12345"`) |
| `legal_actions(state)` | action array JSON |
| `apply(state, action)` | `Outcome` object: `.state` (state JSON) and `.events` (event array JSON), separate fields |
| `preview_end_turn(state)` | `Outcome`, same shape; stops before the next draw |

`Outcome` is a wasm-bindgen class: read both fields, then call `.free()` (or let the
FinalizationRegistry collect it). Pass `.state` straight back into the next call.
The board for rendering is `state.battle.board`: `rooms[]` (each `crew`, `enemies`,
`socket`), `sub_core` (`hp`, `online`, `enemies`), `core_zone`, `airlock`, `routes`
(places per branch) and `order` (board order).
