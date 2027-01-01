//! Thin Web Worker bindings. Only the compact SFX1 patch crosses the optimizer boundary.
use std::sync::atomic::AtomicBool;
use tinysfx_core::{Budget, decode, encode, from_json, synthesize, to_json};
use tinysfx_inverse::{decode_wav, fit, loss, spectrum};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    // JS must copy the borrowed bytes before returning to the optimizer.
    #[wasm_bindgen(js_namespace = globalThis, js_name = nextsfxProgress)]
    fn report(iteration: u32, error: f32, patch: &[u8]);
}

#[wasm_bindgen]
pub fn wav(input: &[u8]) -> Result<Vec<f32>, String> {
    decode_wav(input)
}

#[wasm_bindgen]
pub fn from_text(text: &str) -> Result<Vec<u8>, String> {
    encode(&from_json(text)?)
}

#[wasm_bindgen]
pub fn to_text(bytes: &[u8]) -> Result<String, String> {
    to_json(&decode(bytes)?)
}

#[wasm_bindgen]
pub fn render(bytes: &[u8]) -> Result<Vec<f32>, String> {
    Ok(synthesize(&decode(bytes)?))
}

#[wasm_bindgen]
pub fn plot(samples: &[f32]) -> Vec<f32> {
    spectrum(samples)
}

#[wasm_bindgen]
pub fn compare(reference: &[f32], candidate: &[f32]) -> f32 {
    loss(reference, candidate)
}

#[wasm_bindgen]
pub fn optimize(input: &[f32], bytes: u32, rounds: u32) -> Result<(), String> {
    let budget = match bytes {
        256 => Budget::B256,
        1024 => Budget::K1,
        4096 => Budget::K4,
        _ => return Err("不支持的参数预算".into()),
    };
    let mut best = f32::INFINITY;
    fit(
        input,
        budget,
        rounds as usize,
        &AtomicBool::new(false),
        |step| {
            if step.loss < best {
                // fit only returns checked, already quantized patches.
                let data = encode(&step.patch).expect("valid fit candidate");
                report(step.iteration as u32, step.loss, &data);
                best = step.loss;
            } else {
                report(step.iteration as u32, best, &[]);
            }
        },
    )?;
    Ok(())
}
