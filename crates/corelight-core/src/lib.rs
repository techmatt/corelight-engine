//! Corelight rules engine.
//!
//! This crate is pure and deterministic: no I/O, no wall clock, no global or
//! thread RNG, and no `HashMap` iteration order leaking into results. All
//! randomness comes from seeded per-purpose streams held in [`GameState`], the
//! state is serde-serializable, and a run replays exactly from seed + actions.
//!
//! The rules are specified in `docs/rules.md`; the code follows it.

pub mod action;
mod battle;
pub mod content;
pub mod event;
mod run;
pub mod state;

pub use action::{legal_actions, validate, Action, Target};
pub use content::{content, Config, Content};
pub use event::Event;
pub use run::{apply, apply_mut, new_run, new_run_with_config, preview_end_turn};
pub use state::{GameState, Loc, Phase, RngStreams, Side, Team, Unit, Zone};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{RngCore, SeedableRng};

    fn loc(side: Side, c: u8) -> Loc {
        Loc { side, zone: Zone::Compartment(c) }
    }

    /// A fresh run with an empty board, no pending waves and an empty hand.
    fn quiet_state() -> GameState {
        let mut s = new_run(1);
        s.battle.waves.truncate(1);
        s.battle.next_wave = 1;
        s.battle.hand.clear();
        s
    }

    fn add_enemy(s: &mut GameState, at: Loc, def: &str) -> u32 {
        let d = content().enemy(def);
        let id = s.next_unit_id;
        s.next_unit_id += 1;
        s.battle.board.enemies_mut(at).push(Unit::new(id, &d.id, &d.name, Team::Enemy, &d.stats));
        id
    }

    fn add_crew(s: &mut GameState, at: Loc, card: &str) -> u32 {
        let d = content().card(card);
        let id = s.next_unit_id;
        s.next_unit_id += 1;
        let unit = Unit::new(id, &d.id, &d.name, Team::Crew, d.crew.as_ref().unwrap());
        s.battle.board.crew_mut(at).unwrap().push(unit);
        id
    }

    fn end_turn(s: &GameState) -> (GameState, Vec<Event>) {
        preview_end_turn(s).unwrap()
    }

    #[test]
    fn same_seed_same_state() {
        assert_eq!(new_run(42), new_run(42));
        assert_ne!(new_run(42), new_run(43));
    }

    #[test]
    fn streams_are_independent() {
        let mut s = RngStreams::new(7);
        assert_ne!(s.map.next_u64(), s.combat.next_u64());
    }

    #[test]
    fn state_round_trips_through_json() {
        let g = new_run(9);
        let json = serde_json::to_string(&g).unwrap();
        let back: GameState = serde_json::from_str(&json).unwrap();
        assert_eq!(g, back);
    }

    #[test]
    fn actions_and_events_round_trip_through_json() {
        let s = new_run(3);
        for a in legal_actions(&s) {
            let back: Action = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
            assert_eq!(a, back);
        }
        let (_, events) = end_turn(&s);
        let json = serde_json::to_string(&events).unwrap();
        let back: Vec<Event> = serde_json::from_str(&json).unwrap();
        assert_eq!(events, back);
    }

    #[test]
    fn armor_reduces_and_shield_absorbs() {
        let mut s = quiet_state();
        let hulk = add_enemy(&mut s, loc(Side::Port, 2), "hulk");
        let warden = add_enemy(&mut s, loc(Side::Starboard, 2), "warden");
        add_crew(&mut s, loc(Side::Port, 2), "marine");
        add_crew(&mut s, loc(Side::Starboard, 2), "marine");
        let (s, _) = end_turn(&s);
        let b = &s.battle.board;
        assert_eq!(b.unit(hulk).unwrap().hp, 12 - (3 - 2));
        assert_eq!(b.unit(warden).unwrap().hp, 6);
        assert_eq!(b.unit(warden).unwrap().shield, 1);
    }

    #[test]
    fn enemies_advance_only_through_empty_compartments() {
        let mut s = quiet_state();
        let blocked = add_enemy(&mut s, loc(Side::Port, 2), "hulk");
        add_crew(&mut s, loc(Side::Port, 2), "marine");
        let free = add_enemy(&mut s, loc(Side::Starboard, 0), "raider");
        let held = add_enemy(&mut s, loc(Side::Starboard, 2), "mortar");
        let (s, _) = end_turn(&s);
        let b = &s.battle.board;
        assert_eq!(b.find(blocked).unwrap().0, loc(Side::Port, 2));
        assert_eq!(b.find(free).unwrap().0, Loc { side: Side::Starboard, zone: Zone::Core });
        assert_eq!(b.find(held).unwrap().0, loc(Side::Starboard, 2));
        // Next round the raider in the core zone hits the core.
        let hp = s.core.hp;
        let (s, events) = end_turn(&s);
        assert!(events.iter().any(|e| matches!(e, Event::CoreHit { source: Some(id), .. } if *id == free)));
        assert!(s.core.hp < hp);
    }

    #[test]
    fn on_death_explosion_hits_crew() {
        let mut s = quiet_state();
        add_enemy(&mut s, loc(Side::Port, 1), "volatile");
        s.battle.board.enemies_mut(loc(Side::Port, 1))[0].hp = 1;
        let crew = add_crew(&mut s, loc(Side::Port, 1), "deckhand");
        let (s, events) = end_turn(&s);
        assert!(events.iter().any(|e| matches!(e, Event::Exploded { .. })));
        assert_eq!(s.battle.board.unit(crew).unwrap().hp, 4 - 3);
    }

    #[test]
    fn vent_pushes_outward_or_delays_at_the_airlock() {
        let mut s = quiet_state();
        s.core.charge = 10;
        let outer = add_enemy(&mut s, loc(Side::Port, 2), "raider");
        let core = add_enemy(&mut s, Loc { side: Side::Port, zone: Zone::Core }, "raider");
        let vent = content().core_abilities.iter().position(|a| a.id == "vent").unwrap();
        let at = |zone| Target::Zone { side: Side::Port, zone };
        let (s, _) = apply(&s, &Action::UseAbility { ability_index: vent, target: at(Zone::Compartment(2)) }).unwrap();
        assert_eq!(s.battle.board.find(outer).unwrap().0, loc(Side::Port, 2));
        assert_eq!(s.battle.board.unit(outer).unwrap().countdown, 2);
        let (s, _) = apply(&s, &Action::UseAbility { ability_index: vent, target: at(Zone::Core) }).unwrap();
        assert_eq!(s.battle.board.find(core).unwrap().0, loc(Side::Port, 0));
    }

    #[test]
    fn early_call_brings_the_next_wave_when_the_board_is_empty() {
        let s = new_run(5);
        assert_eq!(s.battle.next_wave, 0);
        let (s, _) = end_turn(&s);
        assert_eq!(s.battle.next_wave, 1);
        assert!(s.battle.board.any_enemies());
    }

    #[test]
    fn last_enemy_dying_wins_the_battle() {
        let mut s = quiet_state();
        let id = add_enemy(&mut s, loc(Side::Port, 2), "mite");
        s.battle.hand.push("blaster_shot".into());
        let (s, events) = apply(&s, &Action::PlayCard { hand_index: 0, target: Target::Unit { id } }).unwrap();
        assert!(events.iter().any(|e| matches!(e, Event::BattleWon { .. })));
        assert_eq!(s.phase, Phase::Reward);
        assert_eq!(s.reward_options.len(), 3);
    }

    #[test]
    fn illegal_actions_are_rejected() {
        let s = new_run(1);
        assert!(apply(&s, &Action::SkipReward).is_err());
        let bad = Action::PlayCard { hand_index: 99, target: Target::None };
        assert!(apply(&s, &bad).is_err());
    }

    /// Plays whole runs with a seeded pseudo-random policy and checks that
    /// every legal action applies and that replaying gives the same state.
    #[test]
    fn random_runs_replay_exactly() {
        for seed in 0..20u64 {
            let mut pick = rand_chacha::ChaCha8Rng::seed_from_u64(seed);
            let mut s = new_run(seed);
            let mut log = Vec::new();
            for _ in 0..3000 {
                let actions = legal_actions(&s);
                if actions.is_empty() {
                    break;
                }
                let a = actions[(pick.next_u32() as usize) % actions.len()].clone();
                s = apply(&s, &a).unwrap().0;
                log.push(a);
            }
            let mut r = new_run(seed);
            for a in &log {
                r = apply(&r, a).unwrap().0;
            }
            assert_eq!(s, r);
        }
    }
}
