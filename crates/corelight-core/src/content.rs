//! Game data, embedded from `content/` at compile time and parsed once.
//!
//! Everything a designer is expected to tweak lives in the JSON files; these
//! types only say what shape that data has.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomDef {
    pub id: String,
    pub name: String,
}

/// Each route lists places from the entry room inward: room ids, or
/// `"sub_core"`. The core is implied at the end of both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutesDef {
    pub core: Vec<String>,
    pub sub_core: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutDef {
    pub rooms: Vec<RoomDef>,
    pub routes: RoutesDef,
}

/// The id used for the sub-core in route lists.
pub const SUB_CORE: &str = "sub_core";

/// Layout and economy numbers. Copied into each run's state so a run keeps
/// replaying the same way even if the defaults change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub layout: LayoutDef,
    pub crew_slots: u8,
    pub enemy_slots: u8,
    pub max_shield: i32,
    pub move_cost: i32,
    pub core_hp: i32,
    pub start_charge: i32,
    pub charge_per_round: i32,
    pub max_charge: i32,
    pub energy_per_turn: i32,
    pub hand_size: u32,
    pub max_hand: u32,
    pub reward_choices: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keyword {
    FirstStrike,
    Artillery,
    Agile,
    Hold,
    Sweep,
    Pierce,
    Snipe,
    Hunt,
}

/// What a unit does each round (or when its cycle comes round), in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Behavior {
    /// One strike, shaped by the unit's keywords.
    Attack,
    /// A strike that hits every target in the place.
    Sweep,
    /// The core gains charge.
    Charge { amount: i32 },
    /// New enemies join the back of the airlock queue.
    Summon { enemy: String, count: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OnDeath {
    /// Hit every crew in the dying unit's room (sub-core / core: hit that).
    Explode { amount: i32 },
}

/// A visible countdown for the few things where waiting is the point:
/// artillery reload, a boss wind-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cycle {
    pub every: u32,
    pub label: String,
    pub behaviors: Vec<Behavior>,
}

fn attack() -> Vec<Behavior> {
    vec![Behavior::Attack]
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
    #[serde(default)]
    pub keywords: Vec<Keyword>,
    #[serde(default)]
    pub squad: i32,
    #[serde(default = "attack")]
    pub behaviors: Vec<Behavior>,
    #[serde(default)]
    pub cycle: Option<Cycle>,
    #[serde(default)]
    pub on_death: Option<OnDeath>,
}

/// How an enemy picks its branch (docs/rules.md §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Routing {
    #[default]
    Core,
    SubCore,
    /// The less-defended branch, decided at boarding.
    Weaker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    None,
    Enemy,
    Crew,
    /// Any room.
    Room,
    /// Any room, the sub-core or the core.
    Place,
}

/// A card or core-ability effect. Damage-like effects touch enemies only,
/// support effects touch crew only (docs/rules.md §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    Damage { amount: i32 },
    Pierce { amount: i32 },
    ChargeDamage,
    Shield { amount: i32 },
    Heal { amount: i32 },
    BuffAttack { amount: i32 },
    PushBack,
    GainCharge { amount: i32 },
    GainEnergy { amount: i32 },
    Draw { count: u32 },
    DamageNearCore { amount: i32 },
    RepairSubCore { amount: i32 },
    CoreShield { amount: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TacticDef {
    pub target: TargetKind,
    pub effects: Vec<Effect>,
}

/// A socket module (docs/rules.md §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModuleDef {
    Turret { damage: i32 },
    Trap { damage: i32, rearm: u32 },
    ShieldEmitter { amount: i32 },
}

/// A card is exactly one of: crew (`crew`), tactic (`tactic`), module (`module`).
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<ModuleDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnemyDef {
    pub id: String,
    pub name: String,
    pub text: String,
    #[serde(default)]
    pub boss: bool,
    #[serde(default)]
    pub route: Routing,
    #[serde(flatten)]
    pub stats: UnitStats,
}

/// What an online sub-core powers (docs/rules.md §4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Capability {
    CoreShield { amount: i32 },
    Energy { amount: i32 },
    Draw { count: u32 },
    TurretDamage { amount: i32 },
    /// The named core ability is usable only while the sub-core is online.
    Ability { ability: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubCoreDef {
    pub id: String,
    pub name: String,
    pub text: String,
    pub hp: i32,
    pub capabilities: Vec<Capability>,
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
    pub enemies: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleDef {
    pub id: String,
    pub name: String,
    pub waves: Vec<Wave>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDef {
    /// The faction's sub-core (an id in `sub_cores.json`).
    pub sub_core: String,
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
    pub sub_cores: Vec<SubCoreDef>,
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

    pub fn sub_core(&self, id: &str) -> &SubCoreDef {
        self.sub_cores
            .iter()
            .find(|s| s.id == id)
            .unwrap_or_else(|| panic!("unknown sub-core {id:?}"))
    }

    /// Panics with a readable message on dangling ids or malformed data.
    fn validate(&self) {
        let layout = &self.config.layout;
        let routes = &layout.routes;
        assert!(
            !routes.core.is_empty() && routes.core.first() == routes.sub_core.first(),
            "layout: both routes must start at the same entry room"
        );
        assert!(!routes.core.iter().any(|p| p == SUB_CORE), "layout: core route passes the sub-core");
        assert!(
            routes.sub_core.iter().filter(|p| *p == SUB_CORE).count() == 1,
            "layout: sub_core route must pass the sub-core once"
        );
        for id in routes.core.iter().chain(&routes.sub_core).filter(|p| *p != SUB_CORE) {
            assert!(layout.rooms.iter().any(|r| &r.id == id), "layout: unknown room {id:?}");
        }
        for room in &layout.rooms {
            let on_route = routes.core.iter().chain(&routes.sub_core).any(|p| *p == room.id);
            assert!(on_route, "layout: room {:?} is on no route", room.id);
        }
        for card in &self.cards {
            let kinds = card.crew.is_some() as u8 + card.tactic.is_some() as u8 + card.module.is_some() as u8;
            assert!(kinds == 1, "card {:?} must have exactly one of `crew`, `tactic`, `module`", card.id);
        }
        for id in self.run.starter_deck.iter().chain(&self.run.reward_pool) {
            self.card(id);
        }
        let sub_core = self.sub_core(&self.run.sub_core);
        for cap in &sub_core.capabilities {
            if let Capability::Ability { ability } = cap {
                assert!(self.core_abilities.iter().any(|a| &a.id == ability), "unknown ability {ability:?}");
            }
        }
        for tier in &self.run.battle_tiers {
            assert!(!tier.is_empty(), "empty battle tier");
            for id in tier {
                self.battle(id);
            }
        }
        for e in &self.enemies {
            let cycle = e.stats.cycle.iter().flat_map(|c| &c.behaviors);
            for b in e.stats.behaviors.iter().chain(cycle) {
                if let Behavior::Summon { enemy, .. } = b {
                    self.enemy(enemy);
                }
            }
            if let Some(c) = &e.stats.cycle {
                assert!(c.every >= 1, "enemy {:?}: cycle.every must be at least 1", e.id);
            }
        }
        for battle in &self.battles {
            assert!(!battle.waves.is_empty(), "battle {:?} has no waves", battle.id);
            for wave in &battle.waves {
                assert!(wave.delay >= 1, "wave delay must be at least 1 in {:?}", battle.id);
                for id in &wave.enemies {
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
            sub_cores: parse("sub_cores.json", include_str!("../../../content/sub_cores.json")),
            battles: parse("battles.json", include_str!("../../../content/battles.json")),
        };
        c.validate();
        c
    })
}
