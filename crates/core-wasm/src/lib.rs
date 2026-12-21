//! JavaScript-facing wrapper around `pdf2audio-core`. Keep logic in the core crate.

use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = coreVersion)]
pub fn core_version() -> String {
    pdf2audio_core::VERSION.to_owned()
}
