//! Typed events emitted while applying actions, for the UI to animate and log.

use serde::{Deserialize, Serialize};

use crate::action::Target;
use crate::state::{Branch, Place};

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
    /// Energy paid for a card or a move; `energy` is what is left.
    EnergySpent { amount: i32, energy: i32 },
    /// The hand discarded at end of turn.
    Discarded { cards: Vec<String> },
    AbilityUsed { ability: String, target: Target },
    Deployed { unit: u32, def: String, room: u8, position: u8 },
    CrewMoved { unit: u32, from: u8, to: u8, position: u8, cost: i32 },
    RoundStarted { round: u32 },
    Acted { unit: u32 },
    /// A unit's cycle (reload, wind-up) came round.
    CycleFired { unit: u32, label: String },
    Attacked { attacker: u32, target: u32 },
    Damaged { unit: u32, amount: i32, blocked: i32, hp: i32 },
    ShieldAbsorbed { unit: u32, amount: i32, shield: i32 },
    ShieldGained { unit: u32, amount: i32, shield: i32 },
    Healed { unit: u32, amount: i32, hp: i32 },
    AttackBuffed { unit: u32, amount: i32, attack: i32 },
    Died { unit: u32, def: String, place: Place },
    Exploded { unit: u32, amount: i32 },
    /// `source` is the unit that hit the core, if any.
    CoreHit { source: Option<u32>, amount: i32, hp: i32 },
    CoreShieldAbsorbed { source: Option<u32>, amount: i32, shield: i32 },
    CoreShieldGained { amount: i32, shield: i32 },
    SubCoreHit { source: Option<u32>, amount: i32, hp: i32 },
    SubCoreBreached,
    SubCoreOffline,
    SubCoreOnline,
    SubCoreRepaired { amount: i32, hp: i32 },
    ChargeChanged { delta: i32, charge: i32 },
    EnergyChanged { delta: i32, energy: i32 },
    /// An enemy moved (advancing, or pushed back).
    Moved { unit: u32, from: Place, to: Place },
    ModuleInstalled { room: u8, card: String },
    ModuleRemoved { room: u8, card: String },
    /// A turret or emitter acted; `target` is the unit it hit or shielded.
    ModuleFired { room: u8, card: String, target: u32 },
    TrapSprung { room: u8, unit: u32 },
    TrapRearmed { room: u8 },
    Summoned { unit: u32, def: String, by: u32 },
    WaveArrived { wave: usize },
    /// An enemy joined the airlock queue (wave arrival).
    Queued { unit: u32, def: String },
    /// An enemy boarded the entry room and declared its branch.
    Boarded { unit: u32, room: u8, branch: Branch },
    BattleWon { battle_index: usize },
    RewardOffered { cards: Vec<String> },
    RewardTaken { card: Option<String> },
    RunWon,
    RunLost,
}
