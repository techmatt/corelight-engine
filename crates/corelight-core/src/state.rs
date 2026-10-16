//! The serializable game state: run, battle, board and units.

use std::ops::{Deref, DerefMut};

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::content::{
    Behavior, Capability, Config, Cycle, Keyword, ModuleDef, OnDeath, Routing, SubCoreDef, UnitStats, SUB_CORE,
};

/// Serde helpers that write integers as decimal strings, so they survive
/// JavaScript's 53-bit numbers.
pub(crate) mod as_string {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    use std::fmt::Display;
    use std::str::FromStr;

    pub fn serialize<T: Display, S: Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(v)
    }

    pub fn deserialize<'de, T: FromStr, D: Deserializer<'de>>(d: D) -> Result<T, D::Error>
    where
        T::Err: Display,
    {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}

/// A ChaCha8 stream that serializes as
/// `{"seed": "<64 hex>", "stream": "<u64>", "word_pos": "<u128>"}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream(pub ChaCha8Rng);

impl Deref for Stream {
    type Target = ChaCha8Rng;
    fn deref(&self) -> &ChaCha8Rng {
        &self.0
    }
}

impl DerefMut for Stream {
    fn deref_mut(&mut self) -> &mut ChaCha8Rng {
        &mut self.0
    }
}

#[derive(Serialize, Deserialize)]
struct StreamJson {
    seed: String,
    #[serde(with = "as_string")]
    stream: u64,
    #[serde(with = "as_string")]
    word_pos: u128,
}

impl Serialize for Stream {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let seed = self.0.get_seed().iter().map(|b| format!("{b:02x}")).collect();
        StreamJson { seed, stream: self.0.get_stream(), word_pos: self.0.get_word_pos() }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Stream {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let j = StreamJson::deserialize(d)?;
        let hex = j.seed.as_bytes();
        if hex.len() != 64 {
            return Err(D::Error::custom("stream seed must be 64 hex chars"));
        }
        let mut seed = [0u8; 32];
        for (i, b) in seed.iter_mut().enumerate() {
            let pair = std::str::from_utf8(&hex[2 * i..2 * i + 2]).map_err(D::Error::custom)?;
            *b = u8::from_str_radix(pair, 16).map_err(D::Error::custom)?;
        }
        let mut rng = ChaCha8Rng::from_seed(seed);
        rng.set_stream(j.stream);
        rng.set_word_pos(j.word_pos);
        Ok(Stream(rng))
    }
}

/// One independent random stream per purpose, so drawing for one system
/// (say, battle selection) never shifts the sequence another system sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RngStreams {
    /// Battle selection for the run.
    pub map: Stream,
    /// Reserved: combat resolution has no randomness.
    pub combat: Stream,
    /// Card reward offers.
    pub rewards: Stream,
    /// Deck shuffles.
    pub deck: Stream,
}

impl RngStreams {
    pub fn new(seed: u64) -> Self {
        let stream = |id: u64| {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            rng.set_stream(id);
            Stream(rng)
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

/// Where a unit can be: a room (index into the layout's rooms), the sub-core
/// or the core. JSON: `{"room": 0}`, `"sub_core"`, `"core"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Room(u8),
    SubCore,
    Core,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Branch {
    Core,
    SubCore,
}

impl Branch {
    pub const BOTH: [Branch; 2] = [Branch::Core, Branch::SubCore];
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
    pub keywords: Vec<Keyword>,
    pub squad: i32,
    pub behaviors: Vec<Behavior>,
    pub cycle: Option<Cycle>,
    /// Rounds until the cycle fires (0 when there is no cycle).
    pub cycle_timer: u32,
    pub on_death: Option<OnDeath>,
    /// Enemy: how it picks its branch.
    pub route: Option<Routing>,
    /// Enemy: its branch, declared at boarding; `None` in the airlock.
    pub branch: Option<Branch>,
    /// Agile crew: the free move is still available this turn.
    pub free_move: bool,
}

impl Unit {
    pub fn new(id: u32, def: &str, name: &str, team: Team, stats: &UnitStats) -> Self {
        let agile = stats.keywords.contains(&Keyword::Agile);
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
            keywords: stats.keywords.clone(),
            squad: stats.squad,
            behaviors: stats.behaviors.clone(),
            cycle: stats.cycle.clone(),
            cycle_timer: stats.cycle.as_ref().map_or(0, |c| c.every),
            on_death: stats.on_death.clone(),
            route: None,
            branch: None,
            free_move: agile,
        }
    }

    pub fn has(&self, k: Keyword) -> bool {
        self.keywords.contains(&k)
    }
}

/// An installed socket module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Module {
    /// The card that installed it.
    pub card: String,
    pub name: String,
    pub kind: ModuleDef,
    /// Trap: rounds until armed again (0 = armed).
    pub rearm_timer: u32,
}

/// Crew and enemies in a room, front (index 0) to back, plus its socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub crew: Vec<Unit>,
    pub enemies: Vec<Unit>,
    pub socket: Option<Module>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubCore {
    pub id: String,
    pub name: String,
    pub hp: i32,
    pub max_hp: i32,
    pub online: bool,
    pub capabilities: Vec<Capability>,
    /// Enemies occupying it (it is offline while any are here).
    pub enemies: Vec<Unit>,
}

/// The two routes as resolved places, entry room first, ending at the core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routes {
    pub core: Vec<Place>,
    pub sub_core: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub rooms: Vec<Room>,
    pub sub_core: SubCore,
    /// Enemies that reached the core. They strike it every round.
    pub core_zone: Vec<Unit>,
    /// Enemies waiting to board, front of the queue first. Off the board.
    pub airlock: Vec<Unit>,
    pub routes: Routes,
    /// Every place in board order: innermost first, core branch first on ties.
    pub order: Vec<Place>,
}

impl Board {
    pub fn new(cfg: &Config, sub_core: &SubCoreDef) -> Self {
        let layout = &cfg.layout;
        let resolve = |ids: &[String]| -> Vec<Place> {
            let mut path: Vec<Place> = ids
                .iter()
                .map(|id| match layout.rooms.iter().position(|r| &r.id == id) {
                    Some(i) => Place::Room(i as u8),
                    None if id == SUB_CORE => Place::SubCore,
                    None => panic!("unknown room {id:?}"),
                })
                .collect();
            path.push(Place::Core);
            path
        };
        let routes = Routes { core: resolve(&layout.routes.core), sub_core: resolve(&layout.routes.sub_core) };
        let mut order = Vec::new();
        let longest = routes.core.len().max(routes.sub_core.len());
        for depth in 0..longest {
            for path in [&routes.core, &routes.sub_core] {
                if depth < path.len() {
                    let place = path[path.len() - 1 - depth];
                    if !order.contains(&place) {
                        order.push(place);
                    }
                }
            }
        }
        Board {
            rooms: layout
                .rooms
                .iter()
                .map(|r| Room { id: r.id.clone(), name: r.name.clone(), crew: Vec::new(), enemies: Vec::new(), socket: None })
                .collect(),
            sub_core: SubCore {
                id: sub_core.id.clone(),
                name: sub_core.name.clone(),
                hp: sub_core.hp,
                max_hp: sub_core.hp,
                online: true,
                capabilities: sub_core.capabilities.clone(),
                enemies: Vec::new(),
            },
            core_zone: Vec::new(),
            airlock: Vec::new(),
            routes,
            order,
        }
    }

    pub fn path(&self, branch: Branch) -> &[Place] {
        match branch {
            Branch::Core => &self.routes.core,
            Branch::SubCore => &self.routes.sub_core,
        }
    }

    /// The room enemies board into.
    pub fn entry(&self) -> u8 {
        match self.routes.core[0] {
            Place::Room(r) => r,
            _ => unreachable!("validated: routes start at a room"),
        }
    }

    /// Steps from a place to the core along its route.
    pub fn depth(&self, place: Place) -> usize {
        Branch::BOTH
            .iter()
            .filter_map(|&b| {
                let path = self.path(b);
                path.iter().position(|p| *p == place).map(|i| path.len() - 1 - i)
            })
            .min()
            .unwrap_or(0)
    }

    /// The next place along a branch, if any.
    pub fn next(&self, branch: Branch, place: Place) -> Option<Place> {
        let path = self.path(branch);
        let i = path.iter().position(|p| *p == place)?;
        path.get(i + 1).copied()
    }

    /// The previous place along a branch, if any.
    pub fn prev(&self, branch: Branch, place: Place) -> Option<Place> {
        let path = self.path(branch);
        let i = path.iter().position(|p| *p == place)?;
        i.checked_sub(1).map(|j| path[j])
    }

    /// Rooms that follow each other on a route.
    pub fn adjacent(&self, a: u8, b: u8) -> bool {
        Branch::BOTH.iter().any(|&br| {
            self.path(br)
                .windows(2)
                .any(|w| (w[0] == Place::Room(a) && w[1] == Place::Room(b)) || (w[0] == Place::Room(b) && w[1] == Place::Room(a)))
        })
    }

    /// Rooms in board order.
    pub fn room_order(&self) -> Vec<u8> {
        self.order
            .iter()
            .filter_map(|p| match p {
                Place::Room(r) => Some(*r),
                _ => None,
            })
            .collect()
    }

    pub fn enemies(&self, place: Place) -> &Vec<Unit> {
        match place {
            Place::Room(r) => &self.rooms[r as usize].enemies,
            Place::SubCore => &self.sub_core.enemies,
            Place::Core => &self.core_zone,
        }
    }

    pub fn enemies_mut(&mut self, place: Place) -> &mut Vec<Unit> {
        match place {
            Place::Room(r) => &mut self.rooms[r as usize].enemies,
            Place::SubCore => &mut self.sub_core.enemies,
            Place::Core => &mut self.core_zone,
        }
    }

    /// Crew at a place; only rooms hold crew.
    pub fn crew(&self, place: Place) -> &[Unit] {
        match place {
            Place::Room(r) => &self.rooms[r as usize].crew,
            _ => &[],
        }
    }

    pub fn crew_mut(&mut self, place: Place) -> Option<&mut Vec<Unit>> {
        match place {
            Place::Room(r) => Some(&mut self.rooms[r as usize].crew),
            _ => None,
        }
    }

    /// Ids of a team's units on the board, in board order.
    pub fn team_order(&self, team: Team) -> Vec<u32> {
        let mut ids = Vec::new();
        for &place in &self.order {
            let units = match team {
                Team::Crew => self.crew(place),
                Team::Enemy => self.enemies(place).as_slice(),
            };
            ids.extend(units.iter().map(|u| u.id));
        }
        ids
    }

    /// Place and index of a unit on the board (airlock excluded).
    pub fn find(&self, id: u32) -> Option<(Place, Team, usize)> {
        for &place in &self.order {
            if let Some(i) = self.crew(place).iter().position(|u| u.id == id) {
                return Some((place, Team::Crew, i));
            }
            if let Some(i) = self.enemies(place).iter().position(|u| u.id == id) {
                return Some((place, Team::Enemy, i));
            }
        }
        None
    }

    pub fn unit(&self, id: u32) -> Option<&Unit> {
        let (place, team, i) = self.find(id)?;
        Some(match team {
            Team::Crew => &self.crew(place)[i],
            Team::Enemy => &self.enemies(place)[i],
        })
    }

    pub fn unit_mut(&mut self, id: u32) -> Option<&mut Unit> {
        let (place, team, i) = self.find(id)?;
        Some(match team {
            Team::Crew => &mut self.crew_mut(place)?[i],
            Team::Enemy => &mut self.enemies_mut(place)[i],
        })
    }

    /// Removes a unit from the board; those behind it close up.
    pub fn remove(&mut self, id: u32) -> Option<(Place, Unit)> {
        let (place, team, i) = self.find(id)?;
        let unit = match team {
            Team::Crew => self.crew_mut(place)?.remove(i),
            Team::Enemy => self.enemies_mut(place).remove(i),
        };
        Some((place, unit))
    }

    /// Enemies anywhere: board or airlock.
    pub fn any_enemies(&self) -> bool {
        !self.airlock.is_empty() || self.order.iter().any(|&p| !self.enemies(p).is_empty())
    }

    /// Routing defense of a branch: crew plus installed modules over the rooms
    /// only that branch has (docs/rules.md §5).
    pub fn defense(&self, branch: Branch) -> usize {
        let other = match branch {
            Branch::Core => Branch::SubCore,
            Branch::SubCore => Branch::Core,
        };
        self.path(branch)
            .iter()
            .filter(|p| !self.path(other).contains(p))
            .map(|&p| match p {
                Place::Room(r) => {
                    let room = &self.rooms[r as usize];
                    room.crew.len() + room.socket.is_some() as usize
                }
                _ => 0,
            })
            .sum()
    }

    pub fn has_capability(&self, f: impl Fn(&Capability) -> bool) -> bool {
        self.sub_core.online && self.sub_core.capabilities.iter().any(f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Core {
    pub hp: i32,
    pub max_hp: i32,
    pub charge: i32,
    pub shield: i32,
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
    pub waves: Vec<crate::content::Wave>,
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
    /// JSON: a decimal string.
    #[serde(with = "as_string")]
    pub seed: u64,
    pub config: Config,
    pub rng: RngStreams,
    pub phase: Phase,
    pub core: Core,
    /// The faction's sub-core id.
    pub sub_core: String,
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
