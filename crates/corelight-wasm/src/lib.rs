//! Thin wasm-bindgen layer over `corelight-core`. No rules live here.
//!
//! Everything crosses the boundary as JSON strings. States, actions and events
//! use the serde shapes documented in docs/rules.md §8. Errors (bad JSON,
//! illegal actions) are thrown as JavaScript strings.

use corelight_core::{Action, GameState};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
struct Outcome<'a> {
    state: &'a GameState,
    events: &'a [corelight_core::Event],
}

fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("engine types serialize")
}

fn parse<T: for<'de> serde::Deserialize<'de>>(what: &str, json: &str) -> Result<T, JsValue> {
    serde_json::from_str(json).map_err(|e| JsValue::from_str(&format!("bad {what} JSON: {e}")))
}

fn outcome(result: Result<(GameState, Vec<corelight_core::Event>), String>) -> Result<String, JsValue> {
    let (state, events) = result.map_err(|e| JsValue::from_str(&e))?;
    Ok(to_json(&Outcome { state: &state, events: &events }))
}

#[wasm_bindgen]
pub fn version() -> String {
    corelight_core::VERSION.to_string()
}

/// All game content (cards, enemies, core abilities, battles, config) as JSON,
/// so the UI can show names and text for ids found in the state.
#[wasm_bindgen]
pub fn content() -> String {
    to_json(corelight_core::content())
}

/// Starts a run and returns its state as JSON. The seed is a `u64`, which
/// arrives from JavaScript as a `BigInt`.
#[wasm_bindgen]
pub fn new_run(seed: u64) -> String {
    to_json(&corelight_core::new_run(seed))
}

/// Legal actions for a state, as a JSON array.
#[wasm_bindgen]
pub fn legal_actions(state_json: &str) -> Result<String, JsValue> {
    let state: GameState = parse("state", state_json)?;
    Ok(to_json(&corelight_core::legal_actions(&state)))
}

/// Applies an action. Returns `{"state": ..., "events": [...]}`.
#[wasm_bindgen]
pub fn apply(state_json: &str, action_json: &str) -> Result<String, JsValue> {
    let state: GameState = parse("state", state_json)?;
    let action: Action = parse("action", action_json)?;
    outcome(corelight_core::apply(&state, &action))
}

/// The outcome of ending the turn now. Returns `{"state": ..., "events": [...]}`.
#[wasm_bindgen]
pub fn preview_end_turn(state_json: &str) -> Result<String, JsValue> {
    let state: GameState = parse("state", state_json)?;
    outcome(corelight_core::preview_end_turn(&state))
}
