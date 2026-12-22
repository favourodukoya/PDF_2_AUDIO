//! Feeds raw bytes to every format that isn't an archive.
#![no_main]

use libfuzzer_sys::fuzz_target;
use pdf2audio_core::{Limits, formats::html::parse_html, ingest};

fuzz_target!(|data: &[u8]| {
    let limits = Limits::default();
    let _ = ingest(data, None, &limits);
    let _ = ingest(data, Some("a.md"), &limits);
    let _ = parse_html(data);
});
