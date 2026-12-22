//! JavaScript-facing wrapper around `pdf2audio-core`. Keep logic in the core crate.

use js_sys::{Error, Reflect};
use pdf2audio_core::{IngestError, Limits, detect};
use serde::Serialize;
use serde_wasm_bindgen::Serializer;
use wasm_bindgen::prelude::{JsError, JsValue, wasm_bindgen};

/// Describes the values below to TypeScript. Written by hand, so a new field, kind, reason or error
/// code in `pdf2audio-core` has to be added here too.
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
export type DocumentFormat = 'pdf' | 'epub' | 'docx' | 'html' | 'markdown' | 'text'

/** A document ready to be spoken. */
export interface ParsedDocument {
  title: string | null
  language: string
  chapters: Chapter[]
  cover: Cover | null
}

export interface Cover {
  mime: string
  bytes: Uint8Array
}

export interface Chapter {
  index: number
  title: string
  skip: SkipReason | null
  sentences: Sentence[]
}

export interface Sentence {
  /** Unique within the document, counting up in reading order. */
  id: number
  text: string
  kind: SentenceKind
  skip: SkipReason | null
}

export type SentenceKind = 'body' | 'dialogue' | 'footnote' | 'heading'

export type SkipReason = 'table_of_contents' | 'references' | 'index' | 'running_header'

/** Thrown by `ingest` and `detectFormat`. */
export interface IngestError extends Error {
  code: 'unsupported' | 'too_large' | 'zip_bomb' | 'protected' | 'malformed' | 'no_text'
}
"#;

#[wasm_bindgen(js_name = coreVersion)]
pub fn core_version() -> String {
    pdf2audio_core::VERSION.to_owned()
}

/// Identifies a file by its contents. The name only helps to tell Markdown from plain text.
#[wasm_bindgen(js_name = detectFormat, unchecked_return_type = "DocumentFormat")]
pub fn detect_format(bytes: &[u8], name: Option<String>) -> Result<String, JsValue> {
    let format = detect::detect(bytes, name.as_deref()).map_err(to_js_error)?;
    Ok(format.name().to_owned())
}

/// Reads a document and splits it into chapters and sentences.
#[wasm_bindgen(unchecked_return_type = "ParsedDocument")]
pub fn ingest(bytes: &[u8], name: Option<String>) -> Result<JsValue, JsValue> {
    let document =
        pdf2audio_core::ingest(bytes, name.as_deref(), &Limits::default()).map_err(to_js_error)?;
    document
        .serialize(&Serializer::new().serialize_missing_as_null(true))
        .map_err(|error| JsError::from(error).into())
}

fn to_js_error(error: IngestError) -> JsValue {
    let js_error = Error::new(&error.to_string());
    js_error.set_name("IngestError");
    // Setting a property on an object we just created can't fail.
    let _ = Reflect::set(&js_error, &"code".into(), &error.code().into());
    js_error.into()
}
