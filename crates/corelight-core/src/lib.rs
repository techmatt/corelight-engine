//! Corelight rules engine.
//!
//! This crate is pure and deterministic: no I/O, no wall clock, no global or
//! thread RNG, and no `HashMap` iteration order leaking into results. All
//! randomness comes from seeded per-purpose streams held in [`GameState`], the
//! state is serde-serializable, and a run replays exactly from seed + actions.

use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// One independent random stream per purpose, so drawing for one system
/// (say, map generation) never shifts the sequence another system sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RngStreams {
    pub map: ChaCha8Rng,
    pub combat: ChaCha8Rng,
    pub rewards: ChaCha8Rng,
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
        }
    }
}

/// Placeholder run state; real content arrives with the rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    pub seed: u64,
    pub turn: u32,
    pub rng: RngStreams,
}

pub fn new_game(seed: u64) -> GameState {
    GameState {
        seed,
        turn: 0,
        rng: RngStreams::new(seed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::RngCore;

    #[test]
    fn same_seed_same_state() {
        assert_eq!(new_game(42), new_game(42));
        assert_ne!(new_game(42), new_game(43));
    }

    #[test]
    fn streams_are_independent() {
        let mut s = RngStreams::new(7);
        assert_ne!(s.map.next_u64(), s.combat.next_u64());
    }

    #[test]
    fn state_round_trips_through_json() {
        let mut g = new_game(9);
        g.rng.combat.next_u64();
        let json = serde_json::to_string(&g).unwrap();
        let mut back: GameState = serde_json::from_str(&json).unwrap();
        assert_eq!(g, back);
        assert_eq!(g.rng.combat.next_u64(), back.rng.combat.next_u64());
    }
}
