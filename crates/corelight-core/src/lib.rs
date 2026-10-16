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
pub use state::{Branch, GameState, Phase, Place, RngStreams, Team, Unit};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{RngCore, SeedableRng};

    // Rooms in the default layout.
    const JUNCTION: Place = Place::Room(0);
    const CORRIDOR: Place = Place::Room(1);
    const REACTOR: Place = Place::Room(2);
    const AUX: Place = Place::Room(3);

    /// A fresh run with an empty board, no pending waves and an empty hand.
    fn quiet_state() -> GameState {
        let mut s = new_run(1);
        s.battle.waves.truncate(1);
        s.battle.next_wave = 1;
        s.battle.hand.clear();
        s
    }

    fn add_enemy(s: &mut GameState, at: Place, def: &str, branch: Branch) -> u32 {
        let mut u = s.new_enemy(def);
        u.branch = Some(branch);
        let id = u.id;
        s.battle.board.enemies_mut(at).push(u);
        id
    }

    fn add_crew(s: &mut GameState, at: Place, card: &str) -> u32 {
        let d = content().card(card);
        let id = s.next_unit_id;
        s.next_unit_id += 1;
        let unit = Unit::new(id, &d.id, &d.name, Team::Crew, d.crew.as_ref().unwrap());
        s.battle.board.crew_mut(at).unwrap().push(unit);
        id
    }

    fn end_turn(s: &GameState) -> (GameState, Vec<Event>) {
        apply(s, &Action::EndTurn).unwrap()
    }

    fn place_of(s: &GameState, id: u32) -> Place {
        s.battle.board.find(id).unwrap().0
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
    fn state_round_trips_through_json_with_string_seeds() {
        let mut g = new_run(u64::MAX - 3);
        g.rng.deck.next_u64();
        let json = serde_json::to_string(&g).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["seed"], serde_json::json!((u64::MAX - 3).to_string()));
        assert!(v["rng"]["deck"]["word_pos"].is_string());
        assert!(v["rng"]["deck"]["stream"].is_string());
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
    fn board_order_is_innermost_first() {
        let s = new_run(1);
        let b = &s.battle.board;
        assert_eq!(b.order, vec![Place::Core, REACTOR, Place::SubCore, CORRIDOR, AUX, JUNCTION]);
        assert!(b.adjacent(0, 1) && b.adjacent(0, 3) && b.adjacent(1, 2));
        assert!(!b.adjacent(1, 3) && !b.adjacent(2, 3));
    }

    #[test]
    fn armor_reduces_and_shield_absorbs() {
        let mut s = quiet_state();
        let hulk = add_enemy(&mut s, CORRIDOR, "hulk", Branch::Core);
        let warden = add_enemy(&mut s, AUX, "warden", Branch::SubCore);
        add_crew(&mut s, CORRIDOR, "marine");
        add_crew(&mut s, AUX, "marine");
        let (s, _) = end_turn(&s);
        let b = &s.battle.board;
        assert_eq!(b.unit(hulk).unwrap().hp, 16 - (3 - 2));
        // Shield soaks point for point: a 3-damage hit spends all 3 shield.
        assert_eq!(b.unit(warden).unwrap().hp, 8);
        assert_eq!(b.unit(warden).unwrap().shield, 0);
    }

    #[test]
    fn enemies_advance_along_their_branch_only_through_empty_rooms() {
        let mut s = quiet_state();
        let blocked = add_enemy(&mut s, CORRIDOR, "hulk", Branch::Core);
        add_crew(&mut s, CORRIDOR, "marine");
        let free = add_enemy(&mut s, REACTOR, "raider", Branch::Core);
        let saboteur = add_enemy(&mut s, AUX, "sapper", Branch::SubCore);
        let held = add_enemy(&mut s, JUNCTION, "mortar", Branch::Core);
        let (s, events) = end_turn(&s);
        assert_eq!(place_of(&s, blocked), CORRIDOR);
        assert_eq!(place_of(&s, free), Place::Core);
        assert_eq!(place_of(&s, saboteur), Place::SubCore);
        assert_eq!(place_of(&s, held), JUNCTION);
        assert!(!s.battle.board.sub_core.online);
        assert!(events.contains(&Event::SubCoreOffline));
        // Next round: the raider hits the core (no shield: the array was offline at
        // upkeep), the sapper hits the sub-core, then moves on into the core.
        let hp = s.battle.board.sub_core.hp;
        let (s, events) = end_turn(&s);
        assert!(events.iter().any(|e| matches!(e, Event::CoreHit { source: Some(id), .. } if *id == free)));
        assert_eq!(s.battle.board.sub_core.hp, hp - 3);
        assert_eq!(place_of(&s, saboteur), Place::Core);
        // It left, so the sub-core comes back online at upkeep.
        assert!(s.battle.board.sub_core.online);
    }

    #[test]
    fn weaker_enemies_take_the_less_defended_branch_and_declare_it() {
        let mut s = quiet_state();
        add_crew(&mut s, CORRIDOR, "marine");
        let mut mite = s.new_enemy("mite");
        let id = mite.id;
        mite.branch = None;
        s.battle.board.airlock.push(mite);
        let (s, events) = end_turn(&s);
        assert!(events.contains(&Event::Boarded { unit: id, room: 0, branch: Branch::SubCore }));
        assert_eq!(s.battle.board.unit(id).unwrap().branch, Some(Branch::SubCore));
    }

    #[test]
    fn traps_fire_on_entry_then_rearm() {
        let mut s = quiet_state();
        for def in ["raider", "raider"] {
            let u = s.new_enemy(def);
            s.battle.board.airlock.push(u);
        }
        s.battle.hand.push("snare_mine".into());
        s.battle.energy = 3;
        let install = Action::PlayCard { hand_index: 0, target: Target::Place { place: JUNCTION } };
        let (s, _) = apply(&s, &install).unwrap();
        let (s, events) = end_turn(&s);
        let sprung = events.iter().filter(|e| matches!(e, Event::TrapSprung { .. })).count();
        assert_eq!(sprung, 1);
        let trap = s.battle.board.rooms[0].socket.as_ref().unwrap();
        assert_eq!(trap.rearm_timer, 2);
    }

    #[test]
    fn first_strike_kills_before_the_enemy_acts() {
        let mut s = quiet_state();
        let scout = add_crew(&mut s, CORRIDOR, "scout");
        add_enemy(&mut s, CORRIDOR, "mite", Branch::Core);
        s.battle.board.enemies_mut(CORRIDOR)[0].hp = 2;
        let (s, _) = end_turn(&s);
        assert_eq!(s.battle.board.unit(scout).unwrap().hp, 4);
        assert!(s.battle.board.enemies(CORRIDOR).is_empty());
    }

    #[test]
    fn moving_crew_costs_energy_except_an_agile_free_move() {
        let mut s = quiet_state();
        s.battle.energy = 3;
        let marine = add_crew(&mut s, JUNCTION, "marine");
        let scout = add_crew(&mut s, JUNCTION, "scout");
        s.battle.board.unit_mut(scout).unwrap().free_move = true;
        let (s, _) = apply(&s, &Action::MoveCrew { unit: marine, room: 1, position: 0 }).unwrap();
        assert_eq!(s.battle.energy, 2);
        let (s, _) = apply(&s, &Action::MoveCrew { unit: scout, room: 3, position: 0 }).unwrap();
        assert_eq!(s.battle.energy, 2);
        // Not adjacent: Corridor -> Aux Bay.
        assert!(apply(&s, &Action::MoveCrew { unit: marine, room: 3, position: 1 }).is_err());
    }

    #[test]
    fn no_useless_targets_are_offered() {
        let mut s = quiet_state();
        s.battle.energy = 3;
        s.battle.hand = vec!["blaster_shot".into(), "barrier".into()];
        // No enemies, no crew: neither card has a useful target.
        assert_eq!(legal_actions(&s), vec![Action::EndTurn]);
    }

    #[test]
    fn shield_is_capped() {
        let mut s = quiet_state();
        let crew = add_crew(&mut s, CORRIDOR, "marine");
        s.battle.board.unit_mut(crew).unwrap().shield = 3;
        s.battle.energy = 3;
        s.battle.hand = vec!["barrier".into()];
        assert!(!legal_actions(&s).iter().any(|a| matches!(a, Action::PlayCard { .. })));
    }

    #[test]
    fn preview_stops_before_the_next_draw() {
        let s = new_run(5);
        let (p, events) = preview_end_turn(&s).unwrap();
        assert!(p.battle.hand.is_empty());
        assert!(!events.iter().any(|e| matches!(e, Event::CardDrawn { .. } | Event::TurnStarted { .. })));
        assert!(events.iter().any(|e| matches!(e, Event::Discarded { .. })));
        let (a, _) = end_turn(&s);
        assert_eq!(a.battle.hand.len(), 5);
    }

    #[test]
    fn breached_sub_core_needs_a_repair() {
        let mut s = quiet_state();
        s.battle.board.sub_core.hp = 2;
        add_enemy(&mut s, Place::SubCore, "sapper", Branch::SubCore);
        s.battle.board.sub_core.online = false;
        let (mut s, events) = end_turn(&s);
        assert!(events.contains(&Event::SubCoreBreached));
        assert!(!s.battle.board.sub_core.online);
        s.battle.hand = vec!["field_repair".into()];
        s.battle.energy = 1;
        s.battle.board.core_zone.clear();
        let (s, _) = apply(&s, &Action::PlayCard { hand_index: 0, target: Target::None }).unwrap();
        assert!(s.battle.board.sub_core.online);
        assert_eq!(s.battle.board.sub_core.hp, 6);
    }

    #[test]
    fn on_death_explosion_hits_crew() {
        let mut s = quiet_state();
        add_enemy(&mut s, AUX, "volatile", Branch::SubCore);
        s.battle.board.enemies_mut(AUX)[0].hp = 1;
        let crew = add_crew(&mut s, AUX, "marine");
        let (s, events) = end_turn(&s);
        assert!(events.iter().any(|e| matches!(e, Event::Exploded { .. })));
        assert_eq!(s.battle.board.unit(crew).unwrap().hp, 8 - 3 - 3);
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
        let id = add_enemy(&mut s, JUNCTION, "mite", Branch::Core);
        s.battle.hand.push("blaster_shot".into());
        s.battle.energy = 3;
        let (s, events) = apply(&s, &Action::PlayCard { hand_index: 0, target: Target::Unit { id } }).unwrap();
        assert!(events.iter().any(|e| matches!(e, Event::BattleWon { .. })));
        assert!(events.iter().any(|e| matches!(e, Event::EnergySpent { amount: 1, energy: 2 })));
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
