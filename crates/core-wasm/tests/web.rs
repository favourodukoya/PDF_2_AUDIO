#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn core_version_matches_the_core_crate() {
    assert_eq!(core_wasm::core_version(), pdf2audio_core::VERSION);
}
