//! Puts the fuzzer's bytes inside valid archives. Random bytes almost never form a readable zip
//! file, so the EPUB and Word parsers behind it would otherwise go untested.
#![no_main]

use std::io::{Cursor, Write};

use libfuzzer_sys::fuzz_target;
use pdf2audio_core::{Limits, ingest};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const CONTAINER: &[u8] = b"<c><rootfile full-path=\"book.opf\"/></c>";
const PACKAGE: &[u8] = b"<p><item id=\"a\" href=\"a\" media-type=\"application/xhtml+xml\"/>\
    <item id=\"n\" href=\"n\" properties=\"nav\"/>\
    <item id=\"t\" href=\"t\" media-type=\"application/x-dtbncx+xml\"/><itemref idref=\"a\"/></p>";

fn read_archive(files: &[(&str, &[u8])]) {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(body).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    let _ = ingest(&bytes, None, &Limits::default());
}

fuzz_target!(|parts: (&[u8], &[u8])| {
    let (first, second) = parts;
    read_archive(&[("word/document.xml", first), ("word/footnotes.xml", second)]);
    read_archive(&[("word/document.xml", first), ("word/styles.xml", second)]);
    read_archive(&[("META-INF/container.xml", CONTAINER), ("book.opf", first)]);
    read_archive(&[
        ("META-INF/container.xml", CONTAINER),
        ("book.opf", PACKAGE),
        ("a", first),
        ("n", second),
    ]);
    read_archive(&[
        ("META-INF/container.xml", CONTAINER),
        ("META-INF/encryption.xml", first),
        ("book.opf", PACKAGE),
        ("a", b"<p id=\"x\">Text."),
        ("t", second),
    ]);
});
