//! Turns document bytes into clean, speakable chapters and sentences.
//!
//! This crate knows nothing about browsers, so it can be tested and fuzzed natively.

pub mod assemble;
pub mod detect;
pub mod error;
pub mod formats;
pub mod limits;
pub mod model;
pub mod normalize;
pub mod segment;

use assemble::assemble;
use detect::{Format, detect};
use formats::{
    docx::parse_docx, epub::parse_epub, html::parse_html, markdown::parse_markdown,
    text::parse_text,
};

pub use error::IngestError;
pub use limits::Limits;
pub use model::{Chapter, Cover, Document, Sentence, SentenceKind, SkipReason};

/// Version of the core, shown in the app so bug reports can name an exact build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Reads a document of any supported format.
///
/// `name_hint` is the file name, used only to tell Markdown from plain text.
pub fn ingest(
    bytes: &[u8],
    name_hint: Option<&str>,
    limits: &Limits,
) -> Result<Document, IngestError> {
    if bytes.len() as u64 > limits.max_input_bytes {
        return Err(IngestError::TooLarge {
            limit: limits.max_input_bytes,
        });
    }
    let raw = match detect(bytes, name_hint)? {
        Format::Text => parse_text(bytes)?,
        Format::Html => parse_html(bytes)?,
        Format::Markdown => parse_markdown(bytes)?,
        Format::Epub => parse_epub(bytes, limits)?,
        Format::Docx => parse_docx(bytes, limits)?,
        Format::Pdf => {
            return Err(IngestError::Unsupported);
        }
    };
    assemble(raw, limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ingest_text(text: &str) -> Result<Document, IngestError> {
        ingest(text.as_bytes(), Some("book.txt"), &Limits::default())
    }

    #[test]
    fn version_is_semver() {
        assert_eq!(VERSION.split('.').count(), 3);
    }

    #[test]
    fn reads_a_plain_text_book() {
        let doc = ingest_text(
            "Chapter 1\n\nDr. Reed sat\ndown. \u{201C}Well?\u{201D} she asked.\n\nChapter 2\n\nHe left.",
        )
        .unwrap();

        let spoken: Vec<Vec<&str>> = doc
            .chapters
            .iter()
            .map(|c| c.sentences.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert_eq!(
            spoken,
            [
                vec![
                    "Chapter 1",
                    "Dr. Reed sat down.",
                    "\u{201C}Well?\u{201D}",
                    "she asked."
                ],
                vec!["Chapter 2", "He left."],
            ]
        );
        assert_eq!(doc.language, "en");
    }

    #[test]
    fn rejects_input_over_the_size_limit() {
        let limits = Limits {
            max_input_bytes: 4,
            ..Limits::default()
        };
        assert!(ingest(b"four", None, &limits).is_ok());
        assert_eq!(
            ingest(b"fives", None, &limits),
            Err(IngestError::TooLarge { limit: 4 })
        );
    }

    #[test]
    fn reports_documents_without_words() {
        for text in ["", " \n\t\n ", "* * *\n\n---"] {
            assert_eq!(ingest_text(text), Err(IngestError::NoText), "{text:?}");
        }
    }

    /// Text without spaces once made the work grow with the square of the file size, so a file
    /// of a few megabytes could freeze the page.
    #[test]
    fn time_grows_in_proportion_to_file_size() {
        for unit in ["a.", "aa-\n", "\"a", ". (", "Dr. ", "\u{201C}a.\u{201D}"] {
            let text = unit.repeat(100_000 / unit.len());
            let started = std::time::Instant::now();
            let _ = ingest_text(&text);
            let elapsed = started.elapsed();
            assert!(elapsed.as_secs() < 5, "{unit:?} took {elapsed:?}");
        }
    }

    proptest! {
        #[test]
        fn never_panics(bytes in prop::collection::vec(any::<u8>(), 0..2000)) {
            let _ = ingest(&bytes, None, &Limits::default());
        }

        #[test]
        fn never_panics_on_text(text in "(?s).{0,600}") {
            let _ = ingest_text(&text);
        }
    }
}
