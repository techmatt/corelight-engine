# Corelight rules — v0.1

This is the source of truth for the engine (`corelight-core`), the UI and the agents. The
code follows this document; when they disagree, the code is the bug. Numbers quoted here
are the current values in `content/*.json` — the data files win if they drift.

Decisions marked **(v0.1 choice)** were underspecified in the brief and picked for
readability. They are the first things to revisit in alpha.

## 1. The run

A run is 3 regular battles (tiers 1–3) followed by a boss battle. At run start one battle
is drawn per tier from `content/run.json` (`map` RNG stream).

- The **core** (HP, max HP) persists across the whole run. Core HP at 0 loses the run
  immediately, even mid-resolution. Core charge resets to `start_charge` each battle.
- The **deck** persists. Each battle starts with the whole deck shuffled into the draw pile.
- After winning a non-boss battle the player is offered `reward_choices` (3) distinct cards
  drawn from the reward pool (`rewards` stream) and takes one or skips.
- Winning the boss battle wins the run.

A run is fully determined by `seed + action list`. All randomness comes from per-purpose
seeded streams in the state: `map` (battle selection), `deck` (shuffles), `rewards`
(reward offers). `combat` is reserved; v0.1 combat has no randomness at all.

## 2. The board

```
 port airlock → [P3][P2][P1] ⟨CORE⟩ [S1][S2][S3] ← starboard airlock
```

- Two **sides**, port and starboard. Each side has `compartments_per_side` (3)
  compartments. Compartment 1 is next to the core; the highest number is at the airlock.
  In code and JSON compartments are 0-based from the core (`{"compartment": 0}` is P1/S1).
- Each compartment holds up to `crew_slots` (3) crew and up to `enemy_slots` (3) enemies.
- Each side also has a **core zone** (`"core"`): enemies that got past compartment 1.
  Unlimited capacity, never holds crew.
- Each side has an **airlock queue**: enemies waiting to board. Unlimited, not on the
  board — they cannot act, be targeted or be damaged.
- Crew and enemies in a compartment each have a front-to-back order (index 0 = front).
  The front crew faces the front enemy. When a unit leaves or dies, those behind it close up.

## 3. Units

| Stat | Meaning |
|---|---|
| `hp` / `max_hp` | Dies at 0 or below. Heals cap at `max_hp`. |
| `attack` | Damage per hit. 0 means the unit never attacks. |
| `armor` | Reduces **every** hit by this much (min 0). |
| `shield` | Damage shield: each point absorbs one whole hit, then is spent. |
| `period` / `countdown` | Countdown is visible. It ticks down by 1 each round; at 0 the unit acts and resets to `period`. Period 1 = acts every round. |
| `hold` | Never advances (artillery, beacons). Can still be vented. |
| `squad` | Crew: +`squad` attack per *other* crew in the same compartment. |
| `behaviors` | What the unit does when it acts, performed in listed order. |
| `growth` | Enemy: gains this much attack and hp (and max hp) at every round's upkeep. |
| `on_death` | Effect resolved the moment the unit dies. |

A newly placed unit (deployed crew, spawned enemy) starts with `countdown = period`.

**Behaviors**

- `melee`: hit the front opposing unit in the unit's compartment. An enemy in a core zone
  hits the core instead. Nothing to hit → nothing happens.
- `cleave`: hit every opposing unit in the compartment (core zone: hit the core once).
- `shell`: (enemy) hit the core from anywhere. Artillery.
- `rally {amount}`: (enemy) every *other* enemy on the board on the same side gains
  `amount` attack permanently.
- `charge {amount}`: (crew) the core gains `amount` charge.
- `summon {enemy, count}`: put `count` new enemies at the back of this side's airlock queue.

Crew always attack the front enemy, from any slot (**v0.1 choice**: no front-only melee;
the front crew is simply the one that gets hit).

**Hits.** A hit of `n`: if the target has shield, one shield point is spent and the hit
does nothing. Otherwise the target loses `max(0, n - armor)` hp. *Pierce* damage ignores
both shield and armor. Card and core-ability damage are hits too, so armor and shield tax
them.

**Death.** A unit at 0 hp is removed at once (units behind close up), a `died` event is
emitted, then its `on_death` resolves immediately and fully (depth-first) before
anything else continues. `explode {amount}` hits every crew in the dying enemy's
compartment for `amount` (in a core zone it hits the core). A dead unit that had not yet
acted this phase does not act.

## 4. Core

- `hp` 30 for the whole run; loss at 0.
- `charge`: starts each battle at `start_charge` (0), gains `charge_per_round` (1) at every
  upkeep, capped at `max_charge` (10). Crew with `charge` behaviors add more.
- **Core abilities** (`content/core_abilities.json`) are used during the player's turn,
  pay charge, and act across space. Any number of uses per turn while charge lasts.

| Ability | Cost | Target | Effect |
|---|---|---|---|
| Pulse | 3 | — | 3 damage to every enemy in compartment 1 and the core zone, both sides. |
| Shield | 2 | compartment | Every crew there gains 1 shield. |
| Vent | 2 | compartment or core zone | Push every enemy there one step outward. |

**Vent / push out.** Enemies are pushed front to back: core zone → compartment 1,
compartment k → k+1. Pushed enemies join the back of the destination. An enemy that
cannot move — destination full, or already in the outermost compartment — stays and its
countdown is delayed by 1 instead. (**v0.1 choice**: an earlier draft vented the outermost
compartment back into the airlock; that let the core stall a battle forever for 2 charge a
turn, so it was dropped.)

## 5. Cards

- Energy `energy_per_turn` (3), refilled every turn. Hand: discard the whole hand at end of
  turn, draw `hand_size` (5) at the start of each turn. Hand limit `max_hand` (10); draws
  beyond it are lost. Empty draw pile → shuffle the discard pile in (`deck` stream).
- **Crew cards** deploy a unit into a chosen compartment at a chosen position
  (0..=current crew count; inserting pushes those behind back). The compartment must have
  a free crew slot. Crew deploy in any compartment, even one holding enemies.
- **Tactic cards** have a target kind: none, enemy unit, crew unit, compartment (any of
  the 6), or zone (compartments + both core zones).
- Played cards (crew or tactic) go to the discard pile and come round again. A crew card
  is not tied to its unit.
- Effects split by team (**v0.1 choice**, no friendly fire): damage/delay effects touch
  enemies only, shield/heal/attack-buff effects touch crew only. A unit target applies to
  that unit; a compartment/zone target applies to every matching unit there.

Effects: `damage`, `pierce`, `charge_damage` (damage equal to current charge, charge is
not spent), `shield`, `heal`, `buff_attack`, `delay` (+countdown), `push_out`,
`gain_charge`, `gain_energy`, `draw`, `damage_near_core`.

The starter deck and reward pool are in `content/run.json`; card text in
`content/cards.json`. The pool supports two builds:

- **Swarm** — cheap `squad` crew (Cadet, Pack Leader), Rally Cry, Muster: fill
  compartments wide and let squad bonuses stack.
- **Core-charging** — Reactor Tech (`charge 2`), Overcharge, Arc Lance (damage = charge):
  feed the core, spend it on Pulse/Vent/Shield and Arc Lance.

## 6. Battles, waves and intent

A battle is a fixed list of waves (`content/battles.json`). Each wave lists enemies per
side and a `delay`: the number of rounds after the previous wave (or battle start) at
whose end it arrives. The next wave — its enemies, sides and timer — is always visible in
the state (`battle.waves`, `battle.next_wave`, `battle.wave_timer`).

**Early call (v0.1 choice):** if at the wave step there are no enemies anywhere (board,
core zones, airlocks), the next wave arrives now regardless of its timer — no dead turns.

The battle is **won** as soon as every wave has arrived and no enemy remains anywhere.
This is checked after every player action and at the end of every round.

## 7. Turn structure

Each turn: the player plays cards and core abilities in any order, then ends the turn.
Ending the turn resolves one **round**, in this exact order:

1. **Discard** the hand.
2. **Tick**: every unit on the board (compartments and core zones; not airlocks) loses 1
   countdown (minimum 0).
3. **Crew phase**: crew with countdown 0 act, then reset to `period`.
4. **Enemy phase**: enemies with countdown 0 act, then reset to `period`.
5. **Advance**: an enemy without `hold` moves one step inward if its compartment holds no
   living crew and the destination has room: compartment k → k−1, compartment 1 → core
   zone. Each side is processed from the core outward (so a vacated space can be filled by
   the enemy behind in the same step), front to back within a compartment. Each enemy
   moves at most one step. Movers join the back of the destination.
6. **Waves**: the wave timer drops by 1; at 0 (or early call) the next wave's enemies join
   the back of their side's airlock queue, and the timer is set to the following wave's
   delay.
7. **Boarding**: on each side, airlock enemies board the outermost compartment from the
   front of the queue while it has room.
8. **Upkeep**: every enemy on the board with `growth` grows; the core gains charge.
9. **Victory check**, then the next turn starts: energy refills, draw `hand_size`.

**Acting order inside phases 3 and 4** is board order: outermost compartment first; at the
same depth port before starboard; front to back within a compartment; core zones last
(port then starboard). The order is fixed from a snapshot taken at the start of the phase:
units that die before their slot are skipped, units moved during the phase still act in
their snapshot slot, and units created during the phase (summons) do not act this round.

**Mid-resolution spawns** only happen via `summon`; summoned enemies go to the airlock
queue and board at step 7 of the same round, with `countdown = period`.

**Loss** is immediate: the moment core hp reaches 0 the run is lost and resolution stops.

## 8. API

`corelight-core` (and `corelight-wasm` as JSON strings):

- `new_run(seed) -> state`
- `legal_actions(state) -> [action]` — duplicates of the same card in hand are listed once
  (first hand index).
- `apply(state, action) -> (state, events)` — errors on an illegal action.
- `preview_end_turn(state) -> (state, events)` — exactly `apply(state, end_turn)`: the
  deterministic outcome of ending the turn now, including the next turn's draw.

Actions (`"type"`): `play_card {hand_index, target}`, `use_ability {ability_index, target}`,
`end_turn`, `choose_reward {index}`, `skip_reward`.
Targets (`"kind"`): `none`, `unit {id}`, `zone {side, zone}`, `slot {side, compartment,
position}`.
Events are a typed list (`"type"`): see `Event` in `crates/corelight-core/src/event.rs`
(battle_started, turn_started, card_drawn, card_played, ability_used, deployed, attacked,
damaged, shield_absorbed, died, core_hit, moved, wave_arrived, boarded, grew, ...).
