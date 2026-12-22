use std::io::{Cursor, Read};

use zip::ZipArchive;

use crate::{error::IngestError, formats::docx::is_main_part, normalize::decode_text};

/// How much of a text file to look at when deciding what it is.
const SNIFF_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Epub,
    Docx,
    Html,
    Markdown,
    Text,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Epub => "epub",
            Self::Docx => "docx",
            Self::Html => "html",
            Self::Markdown => "markdown",
            Self::Text => "text",
        }
    }
}

/// Identifies a document by its contents. File names lie, so `name_hint` only settles the one
/// case contents can't: Markdown is indistinguishable from plain text.
pub fn detect(bytes: &[u8], name_hint: Option<&str>) -> Result<Format, IngestError> {
    if bytes.trim_ascii_start().starts_with(b"%PDF-") {
        return Ok(Format::Pdf);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return detect_archive(bytes);
    }
    let head = decode_text(&bytes[..bytes.len().min(SNIFF_BYTES)])?;
    if looks_like_html(&head) {
        return Ok(Format::Html);
    }
    Ok(match name_hint.and_then(|name| name.rsplit_once('.')) {
        Some((_, ext)) if ext.eq_ignore_ascii_case("md") => Format::Markdown,
        Some((_, ext)) if ext.eq_ignore_ascii_case("markdown") => Format::Markdown,
        _ => Format::Text,
    })
}

fn detect_archive(bytes: &[u8]) -> Result<Format, IngestError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| IngestError::Malformed(error.to_string()))?;

    let mut mimetype = String::new();
    if let Ok(entry) = archive.by_name("mimetype") {
        // An unreadable entry leaves `mimetype` empty, and the checks below still apply.
        let _ = entry.take(64).read_to_string(&mut mimetype);
    }
    if mimetype.trim() == "application/epub+zip"
        || archive.index_for_name("META-INF/container.xml").is_some()
    {
        Ok(Format::Epub)
    } else if archive
        .file_names()
        .flatten()
        .any(|path| is_main_part(&path))
    {
        Ok(Format::Docx)
    } else {
        Err(IngestError::Unsupported)
    }
}

fn looks_like_html(head: &str) -> bool {
    let head = head.trim_start().to_ascii_lowercase();
    let has_preamble = head.starts_with("<?xml") || head.starts_with("<!--");
    ["<!doctype html", "<html", "<head", "<body"]
        .iter()
        .any(|start| head.starts_with(start))
        || (has_preamble && head.contains("<html"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn zip_of(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn recognizes_pdf() {
        assert_eq!(detect(b"%PDF-1.7\n...", None), Ok(Format::Pdf));
        assert_eq!(detect(b"\r\n%PDF-1.4", None), Ok(Format::Pdf));
    }

    #[test]
    fn recognizes_epub_by_its_mimetype_entry() {
        let epub = zip_of(&[("mimetype", "application/epub+zip")]);
        assert_eq!(detect(&epub, None), Ok(Format::Epub));
    }

    #[test]
    fn recognizes_epub_whose_mimetype_entry_is_missing() {
        let epub = zip_of(&[("META-INF/container.xml", "<container/>")]);
        assert_eq!(detect(&epub, None), Ok(Format::Epub));
    }

    #[test]
    fn recognizes_docx() {
        let docx = zip_of(&[("[Content_Types].xml", ""), ("word/document.xml", "")]);
        assert_eq!(detect(&docx, None), Ok(Format::Docx));
    }

    #[test]
    fn rejects_other_archives() {
        let other = zip_of(&[("photo.txt", "hi")]);
        assert_eq!(
            detect(&other, Some("book.epub")),
            Err(IngestError::Unsupported)
        );
    }

    #[test]
    fn reports_a_truncated_archive_as_damaged() {
        let epub = zip_of(&[("mimetype", "application/epub+zip")]);
        assert!(matches!(
            detect(&epub[..30], None),
            Err(IngestError::Malformed(_))
        ));
    }

    #[test]
    fn recognizes_html() {
        for html in [
            "  <!DOCTYPE html><p>hi",
            "<HTML>",
            "<head><title>x",
            "<body>",
            "\u{FEFF}<html>",
            "<?xml version=\"1.0\"?>\n<html xmlns=\"x\">",
        ] {
            assert_eq!(detect(html.as_bytes(), None), Ok(Format::Html), "{html}");
        }
    }

    #[test]
    fn uses_the_name_only_to_tell_markdown_from_text() {
        let bytes = b"# Title\n";
        assert_eq!(detect(bytes, Some("notes.md")), Ok(Format::Markdown));
        assert_eq!(detect(bytes, Some("NOTES.MARKDOWN")), Ok(Format::Markdown));
        assert_eq!(detect(bytes, Some("notes.txt")), Ok(Format::Text));
        assert_eq!(detect(bytes, Some("notes.pdf")), Ok(Format::Text));
        assert_eq!(detect(bytes, None), Ok(Format::Text));
    }

    #[test]
    fn rejects_binary_files() {
        assert_eq!(
            detect(b"\x89PNG\r\n\x1a\nrest", Some("notes.txt")),
            Err(IngestError::Unsupported)
        );
        assert_eq!(
            detect(b"\xFF\xD8\xFF\xE0\x00\x10JFIF", None),
            Err(IngestError::Unsupported)
        );
    }
}
