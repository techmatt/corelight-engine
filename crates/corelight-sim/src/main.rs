//! Simulation CLI: plays runs with each agent over a seed range, prints
//! summary statistics, and replay-checks every run.
//!
//! Usage: `corelight-sim [--agent random|greedy|all] [--runs N] [--seed S]
//!         [--beam W] [--depth D] [--max-actions N] [--trace]`

mod agents;

use std::process::exit;
use std::time::Instant;

use agents::{Agent, GreedyAgent, RandomAgent};
use corelight_core::{apply_mut, new_run, Action, Event, GameState, Phase};

struct Options {
    agents: Vec<String>,
    runs: u64,
    seed: u64,
    beam: usize,
    depth: usize,
    max_actions: usize,
    trace: bool,
}

const USAGE: &str = "usage: corelight-sim [--agent random|greedy|all] [--runs N] [--seed S] \
[--beam W] [--depth D] [--max-actions N] [--trace]";

fn parse_args() -> Options {
    let mut o = Options {
        agents: vec!["random".into(), "greedy".into()],
        runs: 100,
        seed: 0,
        beam: 4,
        depth: 4,
        max_actions: 20_000,
        trace: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = |name: &str| -> String {
            args.next().unwrap_or_else(|| {
                eprintln!("{name} needs a value\n{USAGE}");
                exit(2)
            })
        };
        fn num<T: std::str::FromStr>(name: &str, v: String) -> T {
            v.parse().unwrap_or_else(|_| {
                eprintln!("{name}: not a number: {v:?}\n{USAGE}");
                exit(2)
            })
        }
        match flag.as_str() {
            "--agent" => {
                o.agents = match value("--agent").as_str() {
                    "all" => vec!["random".into(), "greedy".into()],
                    a @ ("random" | "greedy") => vec![a.into()],
                    a => {
                        eprintln!("unknown agent {a:?}\n{USAGE}");
                        exit(2)
                    }
                }
            }
            "--runs" => o.runs = num("--runs", value("--runs")),
            "--seed" => o.seed = num("--seed", value("--seed")),
            "--beam" => o.beam = num("--beam", value("--beam")),
            "--depth" => o.depth = num("--depth", value("--depth")),
            "--max-actions" => o.max_actions = num("--max-actions", value("--max-actions")),
            "--trace" => o.trace = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                exit(0)
            }
            other => {
                eprintln!("unknown argument {other:?}\n{USAGE}");
                exit(2)
            }
        }
    }
    o
}

/// FNV-1a over the state's JSON: a stable fingerprint for replay checks.
fn state_hash(state: &GameState) -> u64 {
    let json = serde_json::to_string(state).expect("state serializes");
    json.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

struct RunResult {
    won: bool,
    timed_out: bool,
    battles_cleared: usize,
    core_hp: i32,
    turns: u32,
    actions: Vec<Action>,
    hash: u64,
}

fn play(seed: u64, agent: &mut dyn Agent, max_actions: usize, trace: bool) -> RunResult {
    let mut state = new_run(seed);
    let mut actions = Vec::new();
    let mut turns = 1;
    let mut events = Vec::new();
    while matches!(state.phase, Phase::Battle | Phase::Reward) && actions.len() < max_actions {
        let action = agent.act(&state);
        events.clear();
        apply_mut(&mut state, &action, &mut events).expect("agents only pick legal actions");
        turns += events.iter().filter(|e| matches!(e, Event::TurnStarted { .. })).count() as u32;
        if trace {
            println!("> {}", serde_json::to_string(&action).unwrap());
            for e in &events {
                println!("    {}", serde_json::to_string(e).unwrap());
            }
        }
        actions.push(action);
    }
    RunResult {
        won: state.phase == Phase::Won,
        timed_out: matches!(state.phase, Phase::Battle | Phase::Reward),
        battles_cleared: state.battles_cleared,
        core_hp: state.core.hp.max(0),
        turns,
        actions,
        hash: state_hash(&state),
    }
}

/// Re-runs a run from seed + actions and compares the final state hash.
fn replays(seed: u64, result: &RunResult) -> bool {
    let mut state = new_run(seed);
    let mut events = Vec::new();
    for a in &result.actions {
        if apply_mut(&mut state, a, &mut events).is_err() {
            return false;
        }
    }
    state_hash(&state) == result.hash
}

fn main() {
    let o = parse_args();
    println!(
        "{} runs per agent, seeds {}..{}, battles per run {}",
        o.runs,
        o.seed,
        o.seed + o.runs,
        corelight_core::content().run.battle_tiers.len()
    );
    println!(
        "{:<24} {:>6} {:>8} {:>9} {:>8} {:>7} {:>9} {:>8} {:>7}",
        "agent", "runs", "win %", "battles", "core hp", "turns", "timeouts", "ms/run", "replay"
    );
    let mut replay_failures = 0;
    for name in &o.agents {
        let (mut wins, mut battles, mut hp, mut turns, mut timeouts, mut replay_ok) = (0, 0, 0, 0, 0, 0);
        let mut label = String::new();
        let started = Instant::now();
        for seed in o.seed..o.seed + o.runs {
            let mut agent: Box<dyn Agent> = match name.as_str() {
                "random" => Box::new(RandomAgent::new(seed)),
                _ => Box::new(GreedyAgent::new(o.beam, o.depth)),
            };
            label = agent.name();
            let trace = o.trace && seed == o.seed;
            let r = play(seed, agent.as_mut(), o.max_actions, trace);
            wins += r.won as u64;
            battles += r.battles_cleared as u64;
            hp += r.core_hp as i64;
            turns += r.turns as u64;
            timeouts += r.timed_out as u64;
            if replays(seed, &r) {
                replay_ok += 1;
            } else {
                replay_failures += 1;
                eprintln!("replay mismatch: agent {name}, seed {seed}");
            }
        }
        // Includes the replay pass, which costs about one more run each.
        let ms = started.elapsed().as_secs_f64() * 1000.0 / o.runs as f64;
        let n = o.runs as f64;
        println!(
            "{:<24} {:>6} {:>7.1}% {:>9.2} {:>8.1} {:>7.1} {:>9} {:>8.1} {:>7}",
            label,
            o.runs,
            100.0 * wins as f64 / n,
            battles as f64 / n,
            hp as f64 / n,
            turns as f64 / n,
            timeouts,
            ms,
            format!("{replay_ok}/{}", o.runs)
        );
    }
    if replay_failures > 0 {
        exit(1);
    }
}
