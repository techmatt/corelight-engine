//! Player actions and their legality.

use serde::{Deserialize, Serialize};

use crate::content::{content, TargetKind};
use crate::state::{GameState, Loc, Phase, Side, Team, Zone};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    None,
    Unit { id: u32 },
    Zone { side: Side, zone: Zone },
    /// Where a crew card deploys: insert at `position` (0 = front).
    Slot { side: Side, compartment: u8, position: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    PlayCard { hand_index: usize, target: Target },
    UseAbility { ability_index: usize, target: Target },
    EndTurn,
    ChooseReward { index: usize },
    SkipReward,
}

fn zone_target(loc: Loc) -> Target {
    Target::Zone { side: loc.side, zone: loc.zone }
}

/// Every legal target of a given kind in the current battle.
pub fn targets(state: &GameState, kind: TargetKind) -> Vec<Target> {
    let board = &state.battle.board;
    match kind {
        TargetKind::None => vec![Target::None],
        TargetKind::Enemy => board.order(Team::Enemy).into_iter().map(|id| Target::Unit { id }).collect(),
        TargetKind::Crew => board.order(Team::Crew).into_iter().map(|id| Target::Unit { id }).collect(),
        TargetKind::Compartment => board.compartment_locs().into_iter().map(zone_target).collect(),
        TargetKind::Zone => board.zone_locs().into_iter().map(zone_target).collect(),
    }
}

/// Every free deploy slot: each compartment with room, each insert position.
pub fn deploy_slots(state: &GameState) -> Vec<Target> {
    let board = &state.battle.board;
    let mut slots = Vec::new();
    for loc in board.compartment_locs() {
        let Zone::Compartment(compartment) = loc.zone else { continue };
        let n = board.crew(loc).len() as u8;
        if n < state.config.crew_slots {
            for position in 0..=n {
                slots.push(Target::Slot { side: loc.side, compartment, position });
            }
        }
    }
    slots
}

fn card_targets(state: &GameState, card_id: &str) -> Vec<Target> {
    let card = content().card(card_id);
    match &card.tactic {
        Some(t) => targets(state, t.target),
        None => deploy_slots(state),
    }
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
                if ability.cost <= state.core.charge {
                    for target in targets(state, ability.target) {
                        actions.push(Action::UseAbility { ability_index: i, target });
                    }
                }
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
                return Err(format!("illegal target for {card_id}: {target:?}"));
            }
            Ok(())
        }
        (Phase::Battle, Action::UseAbility { ability_index, target }) => {
            let ability = content()
                .core_abilities
                .get(*ability_index)
                .ok_or("ability index out of range")?;
            if ability.cost > state.core.charge {
                return Err(format!("not enough charge for {}", ability.id));
            }
            if !targets(state, ability.target).contains(target) {
                return Err(format!("illegal target for {}: {target:?}", ability.id));
            }
            Ok(())
        }
        (Phase::Battle, Action::EndTurn) => Ok(()),
        (Phase::Reward, Action::ChooseReward { index }) if *index < state.reward_options.len() => Ok(()),
        (Phase::Reward, Action::SkipReward) => Ok(()),
        (phase, action) => Err(format!("{action:?} is not legal in phase {phase:?}")),
    }
}
