//! Files built to crash or freeze the reader.

use std::time::Instant;

use pdf2audio_core::{IngestError, Limits, ingest};
use proptest::prelude::*;

use crate::support::{read, zip_of};

/// Every case is a fragment that, repeated, once made or could make the work grow with the square
/// of the file size.
fn assert_reads_quickly(name: &str, unit: &str, wrap: impl Fn(&str) -> Vec<u8>) {
    let bytes = wrap(&unit.repeat(200_000 / unit.len()));
    let started = Instant::now();
    let result = ingest(&bytes, Some(name), &Limits::default());
    let elapsed = started.elapsed();
    assert!(elapsed.as_secs() < 5, "{name} {unit:?} took {elapsed:?}");
    // A file turned away at the door says nothing about the parser's speed.
    assert!(
        matches!(result, Ok(_) | Err(IngestError::NoText)),
        "{name} {unit:?}: {result:?}"
    );
}

#[test]
fn html_takes_time_in_proportion_to_its_size() {
    for unit in [
        "<div>",
        "<b> ",
        "<b role=doc-x> ",
        "<a href=#><sup>1",
        "<p role=doc-footnote id=x>",
        "<sup><a href=#>1</a></sup>",
        "&amp",
        "<!--",
        "<nav>",
        "</p>",
        "<h1>a",
    ] {
        assert_reads_quickly("page.html", unit, |body| {
            format!("<html> {body}").into_bytes()
        });
    }
}

#[test]
fn markdown_takes_time_in_proportion_to_its_size() {
    for unit in [
        "[",
        "[a](",
        "*a ",
        "**a_ ",
        "> ",
        "`a",
        "<b ",
        "[^a]",
        "- ",
        "# a\n",
        "|a",
        "[^1]: x[^1]\n\n",
        "![",
        "<div>\n\n",
        "a\n: b\n",
    ] {
        assert_reads_quickly("notes.md", unit, |body| body.as_bytes().to_vec());
    }
}

#[test]
fn word_documents_take_time_in_proportion_to_their_size() {
    for unit in [
        "<p><t>a</t></p>",
        "<p/>",
        "<t> </t>",
        "<footnoteReference id=\"1\"/>",
        "<pStyle val=\"Title\"/>",
        "&amp;",
    ] {
        assert_reads_quickly("report.docx", unit, |body| {
            zip_of(&[("word/document.xml", format!("<document>{body}</document>"))])
        });
    }
}

fn epub(package_path: &str, items: &str, ncx: &str) -> Vec<u8> {
    let folder = package_path.trim_end_matches("book.opf");
    let package = format!(
        "<p><item id=\"a\" href=\"a\" media-type=\"application/xhtml+xml\"/>\
         <item id=\"n\" href=\"n\" media-type=\"application/x-dtbncx+xml\"/>{items}<itemref idref=\"a\"/></p>"
    );
    zip_of(&[
        (
            "META-INF/container.xml".to_owned(),
            format!("<c><rootfile full-path=\"{package_path}\"/></c>"),
        ),
        (package_path.to_owned(), package),
        (format!("{folder}a"), "<p>Hi.</p>".to_owned()),
        (format!("{folder}n"), ncx.to_owned()),
    ])
}

#[test]
fn a_long_contents_entry_is_not_copied_for_every_link() {
    let label = "a ".repeat(20_000);
    assert_reads_quickly("book.epub", "<content src=\"a\"/>", |links| {
        let ncx = format!("<n><navPoint><navLabel>{label}</navLabel>{links}</navPoint></n>");
        epub("book.opf", "", &ncx)
    });
}

#[test]
fn refuses_absurdly_long_paths() {
    let path = "d".repeat(60_000) + "/book.opf";
    let result = ingest(&epub(&path, "", "<n/>"), None, &Limits::default());
    assert!(
        matches!(result, Err(IngestError::Malformed(_))),
        "{result:?}"
    );
}

#[test]
fn a_long_style_name_is_not_read_again_for_every_paragraph() {
    let styles = format!(
        "<s><style styleId=\"A\"><name val=\"{}\"/></style></s>",
        "n".repeat(200_000)
    );
    assert_reads_quickly("report.docx", "<pStyle val=\"A\"/>", |body| {
        zip_of(&[
            (
                "word/document.xml",
                format!("<d><p><t>Hi.</t></p>{body}</d>"),
            ),
            ("word/styles.xml", styles.clone()),
        ])
    });
}

#[test]
fn refuses_a_zip_bomb() {
    let bomb = zip_of(&[("word/document.xml", vec![b' '; 20 * 1024 * 1024])]);
    assert_eq!(read(&bomb), Err(IngestError::ZipBomb));
}

/// Fragments of every format, so that random combinations get past the first few checks.
fn soup() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just("<p>"),
        Just("</p>"),
        Just("<h1>"),
        Just("</h2>"),
        Just("<a href=\"#x\">"),
        Just("</a>"),
        Just("<sup>"),
        Just("</sup>"),
        Just("1"),
        Just("word. "),
        Just("\u{201C}Hi"),
        Just("<aside epub:type=\"footnote\" id=\"x\">"),
        Just("</aside>"),
        Just("<nav>"),
        Just("</nav>"),
        Just("<pre>"),
        Just("<code>"),
        Just("<title>"),
        Just("<script>"),
        Just("</script>"),
        Just("<div/>"),
        Just("&#0;"),
        Just("&nbsp;"),
        Just("\u{FFFC}"),
        Just("\n\n"),
        Just("# "),
        Just("[^x]"),
        Just("[^x]: "),
        Just("```\n"),
        Just("- "),
        Just("| a "),
        Just("é\u{301}"),
        Just("<w:p>"),
        Just("</w:p>"),
        Just("<w:t>"),
        Just("</w:t>"),
        Just("<w:footnoteReference w:id=\"1\"/>"),
        Just("<w:footnote w:id=\"1\">"),
        Just("</w:footnote>"),
        Just("<w:pStyle w:val=\"Heading1\"/>"),
        Just("<item id=\"a\" href=\"../a#b\"/>"),
        Just("<li>"),
        Just("<ol>"),
        Just("</ol>"),
    ];
    prop::collection::vec(piece, 0..60).prop_map(|pieces| pieces.concat())
}

proptest! {
    #[test]
    fn never_panics_on_scrambled_markup(body in soup()) {
        let limits = Limits::default();
        let _ = ingest(format!("<html>{body}").as_bytes(), None, &limits);
        let _ = ingest(body.as_bytes(), Some("a.md"), &limits);
        let _ = ingest(&zip_of(&[
            ("word/document.xml", format!("<d>{body}</d>")),
            ("word/footnotes.xml", format!("<d>{body}</d>")),
        ]), None, &limits);
        let package = "<package><item id=\"a\" href=\"a\" media-type=\"html\"/>\
            <item id=\"n\" href=\"n\" properties=\"nav\"/><itemref idref=\"a\"/></package>";
        let _ = ingest(&zip_of(&[
            ("META-INF/container.xml", "<c><rootfile full-path=\"o\"/></c>".to_owned()),
            ("o", package.to_owned()),
            ("a", body.clone()),
            ("n", format!("<nav type=\"toc\"><ol><li><a href=\"a#x\">T</a></li>{body}")),
        ]), None, &limits);
    }

    #[test]
    fn never_panics_on_damaged_archives(at in 0usize..400, value in any::<u8>()) {
        let mut bytes = zip_of(&[
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", "<c><rootfile full-path=\"o\"/></c>"),
        ]);
        let at = at % bytes.len();
        bytes[at] = value;
        let _ = read(&bytes);
    }
}
