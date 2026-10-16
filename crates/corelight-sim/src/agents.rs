//! Agents that play Corelight through the public API only.

use corelight_core::content::content;
use corelight_core::{apply, legal_actions, preview_end_turn, Action, GameState, Phase};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

pub trait Agent {
    fn name(&self) -> String;
    fn act(&mut self, state: &GameState) -> Action;
}

/// Picks uniformly among legal actions. Seeded, so its runs replay too.
pub struct RandomAgent {
    rng: ChaCha8Rng,
}

impl RandomAgent {
    pub fn new(seed: u64) -> Self {
        RandomAgent { rng: ChaCha8Rng::seed_from_u64(seed ^ 0x5eed_a6e7) }
    }
}

impl Agent for RandomAgent {
    fn name(&self) -> String {
        "random".into()
    }

    fn act(&mut self, state: &GameState) -> Action {
        let actions = legal_actions(state);
        actions[self.rng.gen_range(0..actions.len())].clone()
    }
}

/// Beam search over the current turn's action sequences, scoring each
/// candidate by `preview_end_turn`. Plans once per turn, then plays the plan.
pub struct GreedyAgent {
    pub beam: usize,
    pub depth: usize,
    plan: Vec<Action>,
}

impl GreedyAgent {
    pub fn new(beam: usize, depth: usize) -> Self {
        GreedyAgent { beam, depth, plan: Vec::new() }
    }

    /// Score of a state reached by actions this turn: terminal states score
    /// directly, others by the resolved end of turn.
    fn evaluate(state: &GameState) -> f64 {
        match state.phase {
            Phase::Battle => score(&preview_end_turn(state).expect("battle phase").0),
            _ => score(state),
        }
    }

    fn plan_turn(&self, state: &GameState) -> Vec<Action> {
        let mut best = (Self::evaluate(state), Vec::new());
        let mut beam = vec![(state.clone(), Vec::<Action>::new())];
        for _ in 0..self.depth {
            let mut children = Vec::new();
            for (s, seq) in &beam {
                for a in legal_actions(s) {
                    if a == Action::EndTurn {
                        continue;
                    }
                    let next = apply(s, &a).expect("legal").0;
                    let value = Self::evaluate(&next);
                    let mut seq = seq.clone();
                    seq.push(a);
                    // A finished battle ends the sequence.
                    let open = next.phase == Phase::Battle;
                    children.push((value, next, seq, open));
                }
            }
            if children.is_empty() {
                break;
            }
            // Stable sort: ties keep legal-action order, so play stays deterministic.
            children.sort_by(|a, b| b.0.total_cmp(&a.0));
            if children[0].0 > best.0 {
                best = (children[0].0, children[0].2.clone());
            }
            beam = children
                .into_iter()
                .filter(|c| c.3)
                .take(self.beam)
                .map(|(_, s, seq, _)| (s, seq))
                .collect();
        }
        best.1
    }
}

impl Agent for GreedyAgent {
    fn name(&self) -> String {
        format!("greedy(beam {}, depth {})", self.beam, self.depth)
    }

    fn act(&mut self, state: &GameState) -> Action {
        match state.phase {
            Phase::Reward => {
                self.plan.clear();
                pick_reward(state)
            }
            _ => {
                if self.plan.is_empty() {
                    self.plan = self.plan_turn(state);
                    self.plan.push(Action::EndTurn);
                    self.plan.reverse();
                }
                self.plan.pop().expect("plan ends with EndTurn")
            }
        }
    }
}

/// Reward heuristic: the most expensive offered card, first on ties.
fn pick_reward(state: &GameState) -> Action {
    let cost = |i: usize| content().card(&state.reward_options[i]).cost;
    let best = (0..state.reward_options.len()).fold(0, |b, i| if cost(i) > cost(b) { i } else { b });
    Action::ChooseReward { index: best }
}

/// Heuristic value of a state, from the player's point of view.
pub fn score(s: &GameState) -> f64 {
    match s.phase {
        Phase::Lost => return -1e9,
        Phase::Won => return 1e9,
        Phase::Reward => return 1e6 + s.core.hp as f64 * 100.0,
        Phase::Battle => {}
    }
    let board = &s.battle.board;
    let outermost = board.outermost() as f64;
    let mut value = s.core.hp as f64 * 60.0 + s.core.charge as f64 * 2.0;
    for side in &board.sides {
        for (c, comp) in side.compartments.iter().enumerate() {
            // Enemies closer to the core are more dangerous.
            let proximity = 1.0 + (outermost - c as f64) * 0.5;
            for e in &comp.enemies {
                value -= threat(e) * proximity;
            }
            for u in &comp.crew {
                // Shield credit is capped so the agent does not hoard it.
                value += (u.hp + 3 * u.attack + 3 * u.shield.min(2) + 2 * u.armor) as f64 * 0.6;
                // Crew facing enemies are worth more than idle crew.
                if !comp.enemies.is_empty() {
                    value += 4.0;
                }
            }
        }
        for e in &side.core_zone {
            value -= threat(e) * 4.0;
        }
        for e in &side.airlock {
            value -= threat(e);
        }
    }
    value
}

fn threat(e: &corelight_core::Unit) -> f64 {
    (e.hp + 3 * e.armor + 4 * e.shield + 4 * e.attack) as f64
}
