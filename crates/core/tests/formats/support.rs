use std::io::{Cursor, Write};

use pdf2audio_core::{Document, IngestError, Limits, SentenceKind, ingest};
use zip::{ZipWriter, write::SimpleFileOptions};

pub fn zip_of<N: AsRef<str>, B: AsRef<[u8]>>(entries: &[(N, B)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in entries {
        zip.start_file(name.as_ref(), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_ref()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub fn read(bytes: &[u8]) -> Result<Document, IngestError> {
    ingest(bytes, None, &Limits::default())
}

pub fn titles(doc: &Document) -> Vec<&str> {
    doc.chapters.iter().map(|c| c.title.as_str()).collect()
}

pub fn texts(doc: &Document, chapter: usize) -> Vec<&str> {
    doc.chapters[chapter]
        .sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect()
}

pub fn footnotes(doc: &Document) -> Vec<&str> {
    doc.chapters
        .iter()
        .flat_map(|c| &c.sentences)
        .filter(|s| s.kind == SentenceKind::Footnote)
        .map(|s| s.text.as_str())
        .collect()
}
