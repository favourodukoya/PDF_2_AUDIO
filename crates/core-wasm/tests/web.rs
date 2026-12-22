#![cfg(target_arch = "wasm32")]

use std::io::{Cursor, Write};

use js_sys::{Array, Error, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::wasm_bindgen_test;
use zip::{ZipWriter, write::SimpleFileOptions};

fn get(value: &JsValue, key: &str) -> JsValue {
    Reflect::get(value, &key.into()).unwrap()
}

fn first(value: &JsValue, key: &str) -> JsValue {
    get(value, key).unchecked_into::<Array>().get(0)
}

fn ingest(bytes: &[u8], name: &str) -> Result<JsValue, JsValue> {
    core_wasm::ingest(bytes, Some(name.to_owned()))
}

#[wasm_bindgen_test]
fn core_version_matches_the_core_crate() {
    assert_eq!(core_wasm::core_version(), pdf2audio_core::VERSION);
}

#[wasm_bindgen_test]
fn documents_become_plain_objects() {
    let doc = ingest(b"# Book\n\n## Index\n\nHi.\n\n## One\n\nBye.", "book.md").unwrap();
    assert_eq!(get(&doc, "title"), "Book");
    assert_eq!(get(&doc, "cover"), JsValue::NULL);

    let chapter = first(&doc, "chapters");
    assert_eq!(get(&chapter, "title"), "Index");
    assert_eq!(get(&chapter, "skip"), "index");
    let sentence = first(&chapter, "sentences");
    assert_eq!(get(&sentence, "id"), 0);
    assert_eq!(get(&sentence, "kind"), "heading");
}

#[wasm_bindgen_test]
fn covers_become_byte_arrays() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in [
        (
            "META-INF/container.xml",
            &b"<c><rootfile full-path=\"o\"/></c>"[..],
        ),
        (
            "o",
            b"<p><item id=\"a\" href=\"a\" media-type=\"application/xhtml+xml\"/>\
              <item id=\"c\" href=\"c\" properties=\"cover-image\"/><itemref idref=\"a\"/></p>",
        ),
        ("a", b"<p>Hi.</p>"),
        ("c", b"GIF89a"),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body).unwrap();
    }
    let doc = ingest(&zip.finish().unwrap().into_inner(), "book.epub").unwrap();

    let cover = get(&doc, "cover");
    assert_eq!(get(&cover, "mime"), "image/gif");
    let bytes: Uint8Array = get(&cover, "bytes").dyn_into().unwrap();
    assert_eq!(bytes.to_vec(), b"GIF89a");
}

#[wasm_bindgen_test]
fn errors_carry_a_code_the_interface_can_translate() {
    let error: Error = ingest(b"\x89PNG\r\n\x1a\n", "a.png")
        .unwrap_err()
        .dyn_into()
        .unwrap();
    assert_eq!(get(&error, "code"), "unsupported");
    assert_eq!(error.message(), "this file type is not supported");
}

#[wasm_bindgen_test]
fn detects_formats() {
    let detect = |bytes: &[u8]| core_wasm::detect_format(bytes, None);
    assert_eq!(detect(b"%PDF-1.7").unwrap(), "pdf");
    assert_eq!(detect(b"<html>").unwrap(), "html");
    assert!(detect(b"\0").is_err());
}
