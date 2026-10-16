//! Typed events emitted while applying actions, for the UI to animate and log.

use serde::{Deserialize, Serialize};

use crate::action::Target;
use crate::state::{Loc, Side};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    BattleStarted { battle_index: usize, id: String, name: String },
    TurnStarted { turn: u32, energy: i32 },
    Reshuffled,
    CardDrawn { card: String },
    /// A draw that would exceed the hand limit; the card goes to discard.
    CardBurned { card: String },
    CardPlayed { card: String, target: Target },
    AbilityUsed { ability: String, target: Target },
    Deployed { unit: u32, def: String, loc: Loc, position: u8 },
    RoundStarted { round: u32 },
    Acted { unit: u32 },
    Attacked { attacker: u32, target: u32 },
    Damaged { unit: u32, amount: i32, blocked: i32, hp: i32 },
    ShieldAbsorbed { unit: u32, shield: i32 },
    ShieldGained { unit: u32, amount: i32, shield: i32 },
    Healed { unit: u32, amount: i32, hp: i32 },
    AttackBuffed { unit: u32, amount: i32, attack: i32 },
    Delayed { unit: u32, amount: u32, countdown: u32 },
    Died { unit: u32, def: String, loc: Loc },
    Exploded { unit: u32, amount: i32 },
    /// `source` is the unit that hit the core, if any.
    CoreHit { source: Option<u32>, amount: i32, hp: i32 },
    ChargeChanged { delta: i32, charge: i32 },
    EnergyChanged { delta: i32, energy: i32 },
    Moved { unit: u32, from: Loc, to: Loc },
    Summoned { unit: u32, def: String, by: u32, side: Side },
    WaveArrived { wave: usize },
    /// An enemy joined an airlock queue (wave arrival).
    Queued { unit: u32, def: String, side: Side },
    Boarded { unit: u32, side: Side, compartment: u8 },
    Grew { unit: u32, attack: i32, hp: i32 },
    BattleWon { battle_index: usize },
    RewardOffered { cards: Vec<String> },
    RewardTaken { card: Option<String> },
    RunWon,
    RunLost,
}
