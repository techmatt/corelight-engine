//! The serializable game state: run, battle, board and units.

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::content::{Behavior, Config, Growth, OnDeath, UnitStats, Wave};

/// One independent random stream per purpose, so drawing for one system
/// (say, battle selection) never shifts the sequence another system sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RngStreams {
    /// Battle selection for the run.
    pub map: ChaCha8Rng,
    /// Reserved: v0.1 combat resolution has no randomness.
    pub combat: ChaCha8Rng,
    /// Card reward offers.
    pub rewards: ChaCha8Rng,
    /// Deck shuffles.
    pub deck: ChaCha8Rng,
}

impl RngStreams {
    pub fn new(seed: u64) -> Self {
        let stream = |id: u64| {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            rng.set_stream(id);
            rng
        };
        Self {
            map: stream(1),
            combat: stream(2),
            rewards: stream(3),
            deck: stream(4),
        }
    }
}

/// Fisher-Yates, written out so the sequence never depends on a library's
/// shuffle implementation.
pub fn shuffle<T>(items: &mut [T], rng: &mut ChaCha8Rng) {
    for i in (1..items.len()).rev() {
        let j = rng.gen_range(0..=i);
        items.swap(i, j);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Port,
    Starboard,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Port, Side::Starboard];

    pub fn index(self) -> usize {
        match self {
            Side::Port => 0,
            Side::Starboard => 1,
        }
    }
}

/// A place on one side of the board. Compartments are 0-based from the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    Compartment(u8),
    Core,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Loc {
    pub side: Side,
    pub zone: Zone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Team {
    Crew,
    Enemy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub id: u32,
    /// Card id (crew) or enemy id.
    pub def: String,
    pub name: String,
    pub team: Team,
    pub hp: i32,
    pub max_hp: i32,
    pub attack: i32,
    pub armor: i32,
    pub shield: i32,
    pub period: u32,
    pub countdown: u32,
    pub hold: bool,
    pub squad: i32,
    pub behaviors: Vec<Behavior>,
    pub growth: Option<Growth>,
    pub on_death: Option<OnDeath>,
}

impl Unit {
    pub fn new(id: u32, def: &str, name: &str, team: Team, stats: &UnitStats) -> Self {
        Unit {
            id,
            def: def.to_string(),
            name: name.to_string(),
            team,
            hp: stats.hp,
            max_hp: stats.hp,
            attack: stats.attack,
            armor: stats.armor,
            shield: stats.shield,
            period: stats.period,
            countdown: stats.period,
            hold: stats.hold,
            squad: stats.squad,
            behaviors: stats.behaviors.clone(),
            growth: stats.growth.clone(),
            on_death: stats.on_death.clone(),
        }
    }
}

/// Crew and enemies in a compartment, front (index 0) to back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compartment {
    pub crew: Vec<Unit>,
    pub enemies: Vec<Unit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideState {
    /// Index 0 is next to the core; the last is at the airlock.
    pub compartments: Vec<Compartment>,
    /// Enemies that got past compartment 0. They hit the core.
    pub core_zone: Vec<Unit>,
    /// Enemies waiting to board, front of the queue first. Off the board.
    pub airlock: Vec<Unit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    /// `[port, starboard]`.
    pub sides: Vec<SideState>,
}

impl Board {
    pub fn new(cfg: &Config) -> Self {
        let side = || SideState {
            compartments: vec![Compartment::default(); cfg.compartments_per_side as usize],
            core_zone: Vec::new(),
            airlock: Vec::new(),
        };
        Board { sides: vec![side(), side()] }
    }

    pub fn side(&self, side: Side) -> &SideState {
        &self.sides[side.index()]
    }

    pub fn side_mut(&mut self, side: Side) -> &mut SideState {
        &mut self.sides[side.index()]
    }

    pub fn outermost(&self) -> u8 {
        self.sides[0].compartments.len() as u8 - 1
    }

    pub fn enemies(&self, loc: Loc) -> &Vec<Unit> {
        let s = self.side(loc.side);
        match loc.zone {
            Zone::Compartment(c) => &s.compartments[c as usize].enemies,
            Zone::Core => &s.core_zone,
        }
    }

    pub fn enemies_mut(&mut self, loc: Loc) -> &mut Vec<Unit> {
        let s = self.side_mut(loc.side);
        match loc.zone {
            Zone::Compartment(c) => &mut s.compartments[c as usize].enemies,
            Zone::Core => &mut s.core_zone,
        }
    }

    /// Crew at a location; core zones never hold crew.
    pub fn crew(&self, loc: Loc) -> &[Unit] {
        match loc.zone {
            Zone::Compartment(c) => &self.side(loc.side).compartments[c as usize].crew,
            Zone::Core => &[],
        }
    }

    pub fn crew_mut(&mut self, loc: Loc) -> Option<&mut Vec<Unit>> {
        match loc.zone {
            Zone::Compartment(c) => Some(&mut self.side_mut(loc.side).compartments[c as usize].crew),
            Zone::Core => None,
        }
    }

    /// Every compartment, in board order (outermost first, port before starboard).
    pub fn compartment_locs(&self) -> Vec<Loc> {
        let mut locs = Vec::new();
        for c in (0..=self.outermost()).rev() {
            for side in Side::BOTH {
                locs.push(Loc { side, zone: Zone::Compartment(c) });
            }
        }
        locs
    }

    /// Every compartment then both core zones: the board acting order.
    pub fn zone_locs(&self) -> Vec<Loc> {
        let mut locs = self.compartment_locs();
        for side in Side::BOTH {
            locs.push(Loc { side, zone: Zone::Core });
        }
        locs
    }

    /// Ids of a team's units on the board, in acting order.
    pub fn order(&self, team: Team) -> Vec<u32> {
        let mut ids = Vec::new();
        for loc in self.zone_locs() {
            let units = match team {
                Team::Crew => self.crew(loc),
                Team::Enemy => self.enemies(loc).as_slice(),
            };
            ids.extend(units.iter().map(|u| u.id));
        }
        ids
    }

    /// Location and index of a unit on the board (airlocks excluded).
    pub fn find(&self, id: u32) -> Option<(Loc, Team, usize)> {
        for loc in self.zone_locs() {
            if let Some(i) = self.crew(loc).iter().position(|u| u.id == id) {
                return Some((loc, Team::Crew, i));
            }
            if let Some(i) = self.enemies(loc).iter().position(|u| u.id == id) {
                return Some((loc, Team::Enemy, i));
            }
        }
        None
    }

    pub fn unit(&self, id: u32) -> Option<&Unit> {
        let (loc, team, i) = self.find(id)?;
        Some(match team {
            Team::Crew => &self.crew(loc)[i],
            Team::Enemy => &self.enemies(loc)[i],
        })
    }

    pub fn unit_mut(&mut self, id: u32) -> Option<&mut Unit> {
        let (loc, team, i) = self.find(id)?;
        Some(match team {
            Team::Crew => &mut self.crew_mut(loc)?[i],
            Team::Enemy => &mut self.enemies_mut(loc)[i],
        })
    }

    /// Removes a unit from the board; those behind it close up.
    pub fn remove(&mut self, id: u32) -> Option<(Loc, Unit)> {
        let (loc, team, i) = self.find(id)?;
        let unit = match team {
            Team::Crew => self.crew_mut(loc)?.remove(i),
            Team::Enemy => self.enemies_mut(loc).remove(i),
        };
        Some((loc, unit))
    }

    /// Enemies on the board, in core zones or in airlocks.
    pub fn any_enemies(&self) -> bool {
        self.sides.iter().any(|s| {
            !s.core_zone.is_empty()
                || !s.airlock.is_empty()
                || s.compartments.iter().any(|c| !c.enemies.is_empty())
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Core {
    pub hp: i32,
    pub max_hp: i32,
    pub charge: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battle {
    pub id: String,
    pub name: String,
    /// Current turn; turn N ends with round N.
    pub turn: u32,
    pub energy: i32,
    pub draw_pile: Vec<String>,
    pub hand: Vec<String>,
    pub discard: Vec<String>,
    pub board: Board,
    /// The battle's full wave list (visible intent).
    pub waves: Vec<Wave>,
    /// Index of the next wave to arrive; `waves.len()` once all have arrived.
    pub next_wave: usize,
    /// Rounds until the next wave arrives (it arrives at the end of the round
    /// in which this reaches 0).
    pub wave_timer: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Battle,
    Reward,
    Won,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    pub seed: u64,
    pub config: Config,
    pub rng: RngStreams,
    pub phase: Phase,
    pub core: Core,
    /// The run's deck (card ids); each battle shuffles a copy.
    pub deck: Vec<String>,
    /// Battle ids for this run, the last being the boss.
    pub battle_plan: Vec<String>,
    /// Index into `battle_plan` of the current (or just-won) battle.
    pub battle_index: usize,
    pub battles_cleared: usize,
    pub battle: Battle,
    /// Card ids offered while `phase == Reward`.
    pub reward_options: Vec<String>,
    pub next_unit_id: u32,
}
