//! Player actions and their legality.

use serde::{Deserialize, Serialize};

use crate::content::{content, AbilityDef, Capability, Effect, TargetKind};
use crate::state::{GameState, Phase, Place, Team};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    None,
    Unit { id: u32 },
    Place { place: Place },
    /// Where a crew card deploys: insert at `position` (0 = front) of `room`.
    Slot { room: u8, position: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    PlayCard { hand_index: usize, target: Target },
    UseAbility { ability_index: usize, target: Target },
    /// Move a crew member to `position` in `room` (its own room or an adjacent one).
    MoveCrew { unit: u32, room: u8, position: u8 },
    EndTurn,
    ChooseReward { index: usize },
    SkipReward,
}

/// Every target of a given kind that exists, useful or not.
fn raw_targets(state: &GameState, kind: TargetKind) -> Vec<Target> {
    let board = &state.battle.board;
    let place = |place| Target::Place { place };
    match kind {
        TargetKind::None => vec![Target::None],
        TargetKind::Enemy => board.team_order(Team::Enemy).into_iter().map(|id| Target::Unit { id }).collect(),
        TargetKind::Crew => board.team_order(Team::Crew).into_iter().map(|id| Target::Unit { id }).collect(),
        TargetKind::Room => board.room_order().into_iter().map(|r| place(Place::Room(r))).collect(),
        TargetKind::Place => board.order.iter().copied().map(place).collect(),
    }
}

/// Targets of a kind where at least one effect would change something
/// (docs/rules.md §7: no useless actions).
pub fn targets(state: &GameState, kind: TargetKind, effects: &[Effect]) -> Vec<Target> {
    raw_targets(state, kind)
        .into_iter()
        .filter(|t| effects.iter().any(|e| state.effect_useful(e, t)))
        .collect()
}

/// Every free deploy slot: each room with room, each insert position.
pub fn deploy_slots(state: &GameState) -> Vec<Target> {
    let board = &state.battle.board;
    let mut slots = Vec::new();
    for room in board.room_order() {
        let n = board.rooms[room as usize].crew.len() as u8;
        if n < state.config.crew_slots {
            for position in 0..=n {
                slots.push(Target::Slot { room, position });
            }
        }
    }
    slots
}

fn card_targets(state: &GameState, card_id: &str) -> Vec<Target> {
    let card = content().card(card_id);
    if let Some(t) = &card.tactic {
        return targets(state, t.target, &t.effects);
    }
    if card.module.is_some() {
        // Any room whose socket does not already hold this module.
        let board = &state.battle.board;
        return board
            .room_order()
            .into_iter()
            .filter(|&r| board.rooms[r as usize].socket.as_ref().is_none_or(|m| m.card != card.id))
            .map(|r| Target::Place { place: Place::Room(r) })
            .collect();
    }
    deploy_slots(state)
}

/// Whether an ability's charge and sub-core gate allow it now.
fn ability_ready(state: &GameState, ability: &AbilityDef) -> bool {
    let sub = &state.battle.board.sub_core;
    let gated = sub
        .capabilities
        .iter()
        .any(|c| matches!(c, Capability::Ability { ability: a } if *a == ability.id));
    ability.cost <= state.core.charge && (!gated || sub.online)
}

/// Energy a move of this crew member would cost now.
pub fn move_cost(state: &GameState, unit: u32) -> i32 {
    match state.battle.board.unit(unit) {
        Some(u) if u.free_move => 0,
        _ => state.config.move_cost,
    }
}

/// Every legal move for one crew member.
fn crew_moves(state: &GameState, unit: u32) -> Vec<Action> {
    let board = &state.battle.board;
    let mut moves = Vec::new();
    let Some((Place::Room(from), Team::Crew, index)) = board.find(unit) else { return moves };
    if move_cost(state, unit) > state.battle.energy {
        return moves;
    }
    for room in board.room_order() {
        let n = board.rooms[room as usize].crew.len() as u8;
        if room == from {
            for position in (0..n).filter(|&p| p as usize != index) {
                moves.push(Action::MoveCrew { unit, room, position });
            }
        } else if board.adjacent(from, room) && n < state.config.crew_slots {
            for position in 0..=n {
                moves.push(Action::MoveCrew { unit, room, position });
            }
        }
    }
    moves
}

/// All legal actions. Copies of the same card in hand are listed once, under
/// the first hand index holding that card.
pub fn legal_actions(state: &GameState) -> Vec<Action> {
    let mut actions = Vec::new();
    match state.phase {
        Phase::Battle => {
            let b = &state.battle;
            for (i, card_id) in b.hand.iter().enumerate() {
                if b.hand[..i].contains(card_id) || content().card(card_id).cost > b.energy {
                    continue;
                }
                for target in card_targets(state, card_id) {
                    actions.push(Action::PlayCard { hand_index: i, target });
                }
            }
            for (i, ability) in content().core_abilities.iter().enumerate() {
                if ability_ready(state, ability) {
                    for target in targets(state, ability.target, &ability.effects) {
                        actions.push(Action::UseAbility { ability_index: i, target });
                    }
                }
            }
            for unit in b.board.team_order(Team::Crew) {
                actions.extend(crew_moves(state, unit));
            }
            actions.push(Action::EndTurn);
        }
        Phase::Reward => {
            for index in 0..state.reward_options.len() {
                actions.push(Action::ChooseReward { index });
            }
            actions.push(Action::SkipReward);
        }
        Phase::Won | Phase::Lost => {}
    }
    actions
}

/// Checks an action against the rules without listing every legal action.
pub fn validate(state: &GameState, action: &Action) -> Result<(), String> {
    match (state.phase, action) {
        (Phase::Battle, Action::PlayCard { hand_index, target }) => {
            let b = &state.battle;
            let card_id = b.hand.get(*hand_index).ok_or("hand index out of range")?;
            if content().card(card_id).cost > b.energy {
                return Err(format!("not enough energy for {card_id}"));
            }
            if !card_targets(state, card_id).contains(target) {
                return Err(format!("illegal or useless target for {card_id}: {target:?}"));
            }
            Ok(())
        }
        (Phase::Battle, Action::UseAbility { ability_index, target }) => {
            let ability = content()
                .core_abilities
                .get(*ability_index)
                .ok_or("ability index out of range")?;
            if !ability_ready(state, ability) {
                return Err(format!("{} is not usable now", ability.id));
            }
            if !targets(state, ability.target, &ability.effects).contains(target) {
                return Err(format!("illegal or useless target for {}: {target:?}", ability.id));
            }
            Ok(())
        }
        (Phase::Battle, Action::MoveCrew { unit, .. }) => {
            if crew_moves(state, *unit).contains(action) {
                Ok(())
            } else {
                Err(format!("illegal move: {action:?}"))
            }
        }
        (Phase::Battle, Action::EndTurn) => Ok(()),
        (Phase::Reward, Action::ChooseReward { index }) if *index < state.reward_options.len() => Ok(()),
        (Phase::Reward, Action::SkipReward) => Ok(()),
        (phase, action) => Err(format!("{action:?} is not legal in phase {phase:?}")),
    }
}
