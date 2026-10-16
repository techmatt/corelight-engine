//! The public API: start a run, list legal actions, apply them.

use rand::Rng;

use crate::action::{validate, Action};
use crate::content::{content, Config};
use crate::event::Event;
use crate::state::{Battle, Board, Core, GameState, Phase, RngStreams};

/// Starts a run with the default config from `content/config.json`.
pub fn new_run(seed: u64) -> GameState {
    new_run_with_config(seed, content().config.clone())
}

/// Starts a run with an explicit config (board size, economy).
pub fn new_run_with_config(seed: u64, config: Config) -> GameState {
    let mut rng = RngStreams::new(seed);
    let battle_plan = content()
        .run
        .battle_tiers
        .iter()
        .map(|tier| tier[rng.map.gen_range(0..tier.len())].clone())
        .collect();
    let placeholder = Battle {
        id: String::new(),
        name: String::new(),
        turn: 0,
        energy: 0,
        draw_pile: Vec::new(),
        hand: Vec::new(),
        discard: Vec::new(),
        board: Board::new(&config, content().sub_core(&content().run.sub_core)),
        waves: Vec::new(),
        next_wave: 0,
        wave_timer: 0,
    };
    let mut state = GameState {
        seed,
        core: Core { hp: config.core_hp, max_hp: config.core_hp, charge: 0, shield: 0 },
        sub_core: content().run.sub_core.clone(),
        config,
        rng,
        phase: Phase::Battle,
        deck: content().run.starter_deck.clone(),
        battle_plan,
        battle_index: 0,
        battles_cleared: 0,
        battle: placeholder,
        reward_options: Vec::new(),
        next_unit_id: 1,
    };
    state.start_battle(&mut Vec::new());
    state
}

/// Applies an action in place, appending its events. Errors leave the state untouched.
pub fn apply_mut(state: &mut GameState, action: &Action, events: &mut Vec<Event>) -> Result<(), String> {
    validate(state, action)?;
    match action {
        Action::PlayCard { hand_index, target } => state.play_card(*hand_index, target, events),
        Action::UseAbility { ability_index, target } => state.use_ability(*ability_index, target, events),
        Action::MoveCrew { unit, room, position } => state.move_crew(*unit, *room, *position, events),
        Action::EndTurn => state.end_turn(events),
        Action::ChooseReward { index } => state.take_reward(Some(*index), events),
        Action::SkipReward => state.take_reward(None, events),
    }
    Ok(())
}

/// Applies an action to a copy of the state.
pub fn apply(state: &GameState, action: &Action) -> Result<(GameState, Vec<Event>), String> {
    let mut next = state.clone();
    let mut events = Vec::new();
    apply_mut(&mut next, action, &mut events)?;
    Ok((next, events))
}

/// The deterministic outcome of ending the turn now: the round resolved by
/// `EndTurn`, stopping before the next turn's energy refill and draw so it
/// never reveals hidden cards.
pub fn preview_end_turn(state: &GameState) -> Result<(GameState, Vec<Event>), String> {
    validate(state, &Action::EndTurn)?;
    let mut next = state.clone();
    let mut events = Vec::new();
    next.resolve_round(&mut events);
    Ok((next, events))
}
