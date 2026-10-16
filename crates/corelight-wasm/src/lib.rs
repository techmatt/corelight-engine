//! Thin wasm-bindgen layer over `corelight-core`. No rules live here.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn version() -> String {
    corelight_core::VERSION.to_string()
}

/// Starts a run and returns its state as JSON. The seed is a `u64`, which
/// arrives from JavaScript as a `BigInt`.
#[wasm_bindgen]
pub fn new_game(seed: u64) -> String {
    serde_json::to_string(&corelight_core::new_game(seed)).expect("state serializes")
}
