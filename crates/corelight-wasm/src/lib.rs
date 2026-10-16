//! Thin wasm-bindgen layer over `corelight-core`. No rules live here.
//!
//! States, actions and events cross the boundary as JSON strings, in the serde
//! shapes documented in docs/rules.md §9. Seeds are decimal strings, in and
//! out. `apply` and `preview_end_turn` return an [`Outcome`] object whose
//! `state` and `events` are separate JSON strings. Errors (bad JSON, bad seed,
//! illegal actions) are thrown as JavaScript strings.

use corelight_core::{Action, Event, GameState};
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// The result of `apply` / `preview_end_turn`: `state` (JSON string, pass it
/// back as-is) and `events` (JSON array string), as separate fields.
#[wasm_bindgen(getter_with_clone)]
pub struct Outcome {
    pub state: String,
    pub events: String,
}

fn to_json<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value).expect("engine types serialize")
}

fn parse<T: for<'de> serde::Deserialize<'de>>(what: &str, json: &str) -> Result<T, JsValue> {
    serde_json::from_str(json).map_err(|e| JsValue::from_str(&format!("bad {what} JSON: {e}")))
}

fn outcome(result: Result<(GameState, Vec<Event>), String>) -> Result<Outcome, JsValue> {
    let (state, events) = result.map_err(|e| JsValue::from_str(&e))?;
    Ok(Outcome { state: to_json(&state), events: to_json(&events) })
}

#[wasm_bindgen]
pub fn version() -> String {
    corelight_core::VERSION.to_string()
}

/// All game content (cards, enemies, core abilities, sub-cores, battles,
/// config with the board layout) as JSON, so the UI can show names and text
/// for ids found in the state.
#[wasm_bindgen]
pub fn content() -> String {
    to_json(corelight_core::content())
}

/// Starts a run and returns its state as JSON. `seed` is a decimal string
/// (any `u64`), so it never loses precision in JavaScript.
#[wasm_bindgen]
pub fn new_run(seed: &str) -> Result<String, JsValue> {
    let seed: u64 = seed
        .trim()
        .parse()
        .map_err(|_| JsValue::from_str(&format!("bad seed {seed:?}: expected a decimal u64 string")))?;
    Ok(to_json(&corelight_core::new_run(seed)))
}

/// Legal actions for a state, as a JSON array.
#[wasm_bindgen]
pub fn legal_actions(state_json: &str) -> Result<String, JsValue> {
    let state: GameState = parse("state", state_json)?;
    Ok(to_json(&corelight_core::legal_actions(&state)))
}

/// Applies an action. Returns an `Outcome` (`.state`, `.events`).
#[wasm_bindgen]
pub fn apply(state_json: &str, action_json: &str) -> Result<Outcome, JsValue> {
    let state: GameState = parse("state", state_json)?;
    let action: Action = parse("action", action_json)?;
    outcome(corelight_core::apply(&state, &action))
}

/// The round that ending the turn now would resolve, stopping before the next
/// turn's draw. Returns an `Outcome` (`.state`, `.events`).
#[wasm_bindgen]
pub fn preview_end_turn(state_json: &str) -> Result<Outcome, JsValue> {
    let state: GameState = parse("state", state_json)?;
    outcome(corelight_core::preview_end_turn(&state))
}
