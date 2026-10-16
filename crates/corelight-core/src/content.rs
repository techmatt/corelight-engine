//! Game data, embedded from `content/` at compile time and parsed once.
//!
//! Everything a designer is expected to tweak lives in the JSON files; these
//! types only say what shape that data has.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Board size and economy numbers. Copied into each run's state so a run keeps
/// replaying the same way even if the defaults change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub compartments_per_side: u8,
    pub crew_slots: u8,
    pub enemy_slots: u8,
    pub core_hp: i32,
    pub start_charge: i32,
    pub charge_per_round: i32,
    pub max_charge: i32,
    pub energy_per_turn: i32,
    pub hand_size: u32,
    pub max_hand: u32,
    pub reward_choices: u32,
}

/// What a unit does when its countdown reaches 0. A unit performs each of its
/// behaviors in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Behavior {
    /// Hit the front opposing unit in this compartment (core zone: the core).
    Melee,
    /// Hit every opposing unit in this compartment (core zone: the core once).
    Cleave,
    /// Hit the core from anywhere.
    Shell,
    /// Every other enemy on this side gains attack.
    Rally { amount: i32 },
    /// The core gains charge.
    Charge { amount: i32 },
    /// New enemies join the back of this side's airlock queue.
    Summon { enemy: String, count: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OnDeath {
    /// Hit every crew in the dying unit's compartment (core zone: the core).
    Explode { amount: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Growth {
    pub attack: i32,
    pub hp: i32,
}

fn one() -> u32 {
    1
}

fn melee() -> Vec<Behavior> {
    vec![Behavior::Melee]
}

/// Stats shared by crew (inside a crew card) and enemies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitStats {
    pub hp: i32,
    pub attack: i32,
    #[serde(default)]
    pub armor: i32,
    #[serde(default)]
    pub shield: i32,
    #[serde(default = "one")]
    pub period: u32,
    #[serde(default)]
    pub hold: bool,
    #[serde(default)]
    pub squad: i32,
    #[serde(default = "melee")]
    pub behaviors: Vec<Behavior>,
    #[serde(default)]
    pub growth: Option<Growth>,
    #[serde(default)]
    pub on_death: Option<OnDeath>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    None,
    Enemy,
    Crew,
    /// Any compartment (not core zones).
    Compartment,
    /// Any compartment or core zone.
    Zone,
}

/// A card or core-ability effect. Damage-like effects touch enemies only,
/// support effects touch crew only (see docs/rules.md §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    Damage { amount: i32 },
    Pierce { amount: i32 },
    ChargeDamage,
    Shield { amount: i32 },
    Heal { amount: i32 },
    BuffAttack { amount: i32 },
    Delay { amount: u32 },
    PushOut,
    GainCharge { amount: i32 },
    GainEnergy { amount: i32 },
    Draw { count: u32 },
    DamageNearCore { amount: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TacticDef {
    pub target: TargetKind,
    pub effects: Vec<Effect>,
}

/// A card is either a crew card (`crew` set) or a tactic card (`tactic` set).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDef {
    pub id: String,
    pub name: String,
    pub cost: i32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crew: Option<UnitStats>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tactic: Option<TacticDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnemyDef {
    pub id: String,
    pub name: String,
    pub text: String,
    #[serde(default)]
    pub boss: bool,
    #[serde(flatten)]
    pub stats: UnitStats,
}

/// A core ability: paid with charge, used during the player's turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilityDef {
    pub id: String,
    pub name: String,
    pub cost: i32,
    pub text: String,
    pub target: TargetKind,
    pub effects: Vec<Effect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wave {
    /// Rounds after the previous wave (or battle start) at whose end it arrives.
    pub delay: u32,
    #[serde(default)]
    pub port: Vec<String>,
    #[serde(default)]
    pub starboard: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleDef {
    pub id: String,
    pub name: String,
    pub waves: Vec<Wave>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDef {
    pub starter_deck: Vec<String>,
    pub reward_pool: Vec<String>,
    /// One pool per battle of the run; the last is the boss.
    pub battle_tiers: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Content {
    pub config: Config,
    pub run: RunDef,
    pub cards: Vec<CardDef>,
    pub enemies: Vec<EnemyDef>,
    pub core_abilities: Vec<AbilityDef>,
    pub battles: Vec<BattleDef>,
}

impl Content {
    pub fn card(&self, id: &str) -> &CardDef {
        self.cards
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("unknown card {id:?}"))
    }

    pub fn enemy(&self, id: &str) -> &EnemyDef {
        self.enemies
            .iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("unknown enemy {id:?}"))
    }

    pub fn battle(&self, id: &str) -> &BattleDef {
        self.battles
            .iter()
            .find(|b| b.id == id)
            .unwrap_or_else(|| panic!("unknown battle {id:?}"))
    }

    /// Panics with a readable message on dangling ids or malformed cards.
    fn validate(&self) {
        for card in &self.cards {
            assert!(
                card.crew.is_some() != card.tactic.is_some(),
                "card {:?} must have exactly one of `crew` or `tactic`",
                card.id
            );
        }
        for id in self.run.starter_deck.iter().chain(&self.run.reward_pool) {
            self.card(id);
        }
        for tier in &self.run.battle_tiers {
            assert!(!tier.is_empty(), "empty battle tier");
            for id in tier {
                self.battle(id);
            }
        }
        let summons = self.enemies.iter().flat_map(|e| &e.stats.behaviors);
        for b in summons {
            if let Behavior::Summon { enemy, .. } = b {
                self.enemy(enemy);
            }
        }
        for battle in &self.battles {
            assert!(!battle.waves.is_empty(), "battle {:?} has no waves", battle.id);
            for wave in &battle.waves {
                assert!(wave.delay >= 1, "wave delay must be at least 1 in {:?}", battle.id);
                for id in wave.port.iter().chain(&wave.starboard) {
                    self.enemy(id);
                }
            }
        }
    }
}

fn parse<T: for<'de> Deserialize<'de>>(name: &str, text: &str) -> T {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("content/{name}: {e}"))
}

/// The embedded game content, parsed on first use.
pub fn content() -> &'static Content {
    static CONTENT: OnceLock<Content> = OnceLock::new();
    CONTENT.get_or_init(|| {
        let c = Content {
            config: parse("config.json", include_str!("../../../content/config.json")),
            run: parse("run.json", include_str!("../../../content/run.json")),
            cards: parse("cards.json", include_str!("../../../content/cards.json")),
            enemies: parse("enemies.json", include_str!("../../../content/enemies.json")),
            core_abilities: parse(
                "core_abilities.json",
                include_str!("../../../content/core_abilities.json"),
            ),
            battles: parse("battles.json", include_str!("../../../content/battles.json")),
        };
        c.validate();
        c
    })
}
