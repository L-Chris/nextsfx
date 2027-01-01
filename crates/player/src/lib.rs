//! Playback-only WASM. No optimizer, JSON, WAV or UI dependencies.
use tinysfx_core::{decode, synthesize};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn render(bytes: &[u8]) -> Result<Vec<f32>, String> {
    Ok(synthesize(&decode(bytes)?))
}
