use pdf2audio_core::{IngestError, SkipReason};

use crate::support::{footnotes, read, texts, titles, zip_of};

/// Builds an EPUB with everything under `OEBPS/`, as most tools do.
#[derive(Default)]
struct Epub {
    manifest: String,
    spine: String,
    metadata: String,
    files: Vec<(String, Vec<u8>)>,
}

impl Epub {
    /// A book whose pages are `p1.xhtml`, `p2.xhtml` and so on.
    fn with_pages(bodies: &[&str]) -> Self {
        let mut epub = Self::default();
        for (number, body) in (1..).zip(bodies) {
            epub = epub.page(&format!("p{number}.xhtml"), body, "");
        }
        epub
    }

    fn page(mut self, name: &str, body: &str, itemref_attrs: &str) -> Self {
        let xhtml = format!(
            "<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\">\
             <head><title/><script src=\"x.js\"/></head><body>{body}</body></html>"
        );
        self.spine += &format!("<itemref idref=\"{name}\" {itemref_attrs}/>");
        self.item(name, "application/xhtml+xml", "", xhtml.as_bytes())
    }

    fn item(mut self, name: &str, media_type: &str, attrs: &str, body: &[u8]) -> Self {
        let href = name.replace(' ', "%20");
        self.manifest +=
            &format!("<item id=\"{name}\" href=\"{href}\" media-type=\"{media_type}\" {attrs}/>");
        self.files.push((format!("OEBPS/{name}"), body.to_vec()));
        self
    }

    fn nav(self, list: &str) -> Self {
        let nav = format!(
            "<html xmlns:epub=\"http://www.idpf.org/2007/ops\"><body>\
             <nav epub:type=\"landmarks\"><ol><li><a href=\"p1.xhtml\">Landmark</a></li></ol></nav>\
             <nav epub:type=\"toc\"><h1>Contents</h1><ol>{list}</ol></nav></body></html>"
        );
        self.item(
            "nav.xhtml",
            "application/xhtml+xml",
            "properties=\"nav\"",
            nav.as_bytes(),
        )
    }

    fn metadata(mut self, xml: &str) -> Self {
        self.metadata += xml;
        self
    }

    fn file(mut self, path: &str, body: &str) -> Self {
        self.files.push((path.into(), body.into()));
        self
    }

    fn build(self) -> Vec<u8> {
        let package = format!(
            "<package xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
             <metadata><dc:title>The Book</dc:title>{}</metadata>\
             <manifest>{}</manifest><spine toc=\"toc.ncx\">{}</spine></package>",
            self.metadata, self.manifest, self.spine
        );
        let container = "<container><rootfiles><rootfile full-path=\"OEBPS/book.opf\"/></rootfiles></container>";
        let mut files = vec![
            ("mimetype".into(), b"application/epub+zip".to_vec()),
            ("META-INF/container.xml".into(), container.into()),
            ("OEBPS/book.opf".into(), package.into_bytes()),
        ];
        files.extend(self.files);
        zip_of(&files)
    }
}

fn link(href: &str, title: &str) -> String {
    format!("<li><a href=\"{href}\"><span>{title}</span></a></li>")
}

#[test]
fn takes_chapters_from_the_table_of_contents_in_reading_order() {
    let nav = [
        ("p2.xhtml", "Two"),
        ("p1.xhtml#top", "One"),
        ("p3.xhtml", "Three"),
    ]
    .map(|(href, title)| link(href, title))
    .concat();
    let book = Epub::with_pages(&["<p>A.</p>", "<h1>II</h1><p>B.</p>", "<p>C.</p>"]).nav(&nav);
    let doc = read(&book.build()).unwrap();

    assert_eq!(doc.title.as_deref(), Some("The Book"));
    assert_eq!(titles(&doc), ["One", "Two", "Three"]);
    assert_eq!(texts(&doc, 1), ["II", "B."]);
}

#[test]
fn reads_the_older_ncx_table_of_contents() {
    let ncx = "<!DOCTYPE ncx PUBLIC \"-//NISO//DTD ncx 2005-1//EN\" \"http://www.daisy.org/z3986/2005/ncx-2005-1.dtd\">\
        <ncx><docTitle><text>Ignored</text></docTitle><navMap>\
        <navPoint><navLabel><text>One</text></navLabel><content src=\"p1.xhtml\"/></navPoint>\
        <navPoint><navLabel><text>Two</text></navLabel><content src=\"p2.xhtml\"/></navPoint>\
        </navMap></ncx>";
    let book = Epub::with_pages(&["<p>A.</p>", "<p>B.</p>"]).item(
        "toc.ncx",
        "application/x-dtbncx+xml",
        "",
        ncx.as_bytes(),
    );
    assert_eq!(titles(&read(&book.build()).unwrap()), ["One", "Two"]);
}

#[test]
fn names_chapters_itself_when_there_is_no_table_of_contents() {
    let book = Epub::with_pages(&[
        "<h2>Opening</h2><p>A.</p>",
        "<p>B.</p>",
        "<img/>",
        "<p>C.</p>",
    ]);
    assert_eq!(
        titles(&read(&book.build()).unwrap()),
        ["Opening", "Chapter 2", "Chapter 3"]
    );
}

#[test]
fn copes_with_a_broken_table_of_contents() {
    for nav in [
        link("missing.xhtml", "Gone"),
        "<li><a href=\"p1.xhtml\">".to_owned(),
    ] {
        let book = Epub::with_pages(&["<h1>One</h1><p>A.</p>", "<h1>Two</h1><p>B.</p>"]).nav(&nav);
        assert_eq!(
            titles(&read(&book.build()).unwrap()),
            ["One", "Two"],
            "{nav}"
        );
    }
}

/// Tools split long chapters across files, and only the first part is in the contents.
#[test]
fn joins_a_chapter_split_across_files() {
    let nav = link("p1.xhtml", "One") + &link("p3.xhtml", "Two");
    let book = Epub::with_pages(&["<p>A.</p>", "<p>B.</p>", "<p>C.</p>"]).nav(&nav);
    let doc = read(&book.build()).unwrap();
    assert_eq!(titles(&doc), ["One", "Two"]);
    assert_eq!(texts(&doc, 0), ["A.", "B."]);
}

/// Project Gutenberg does the opposite: many chapters share one file.
#[test]
fn separates_chapters_that_share_a_file() {
    let nav = format!(
        "<li><a href=\"p1.xhtml#t\">The Book</a><ol>{}{}</ol></li>",
        link("p1.xhtml#one", "One"),
        "<li><a href=\"p1.xhtml#two\">Two</a><ol><li><a href=\"p1.xhtml#s\">Section</a></li>\
         <li><a href=\"p1.xhtml#s2\">Section 2</a></li></ol></li>"
    );
    let page = "<h1 id=\"t\">The Book</h1><p>By me.</p><h2 id=\"one\">One</h2><p>A.</p>\
                <h2><a id=\"two\"/>Two</h2><p>B.</p><h3 id=\"s\">Section</h3><p>C.</p><p id=\"s2\">D.</p>";
    let doc = read(&Epub::with_pages(&[page]).nav(&nav).build()).unwrap();
    assert_eq!(titles(&doc), ["The Book", "One", "Two"]);
    assert_eq!(texts(&doc, 2), ["Two", "B.", "Section", "C.", "D."]);
}

#[test]
fn skips_pages_marked_as_reference_material() {
    let book = Epub::with_pages(&[
        "<p>A.</p>",
        "<section epub:type=\"bibliography\"><h1>Sources</h1><p>B.</p></section>",
        "<nav epub:type=\"toc\"><a href=\"p1.xhtml\">One</a></nav>",
    ]);
    let doc = read(&book.build()).unwrap();
    assert_eq!(doc.chapters.len(), 2);
    assert_eq!(doc.chapters[0].skip, None);
    assert_eq!(doc.chapters[1].skip, Some(SkipReason::References));
}

#[test]
fn reads_footnotes_from_the_same_file_and_from_others() {
    let book = Epub::with_pages(&[
        "<p>One.<a epub:type=\"noteref\" href=\"#n\">1</a> Two.<a epub:type=\"noteref\" href=\"notes.xhtml#n\">2</a> Three.</p>\
         <aside epub:type=\"footnote\" id=\"n\">First note.</aside>",
    ])
    .page(
        "notes.xhtml",
        "<aside epub:type=\"footnote\" id=\"n\">Second note.</aside><p>Never read.</p>",
        "linear=\"no\"",
    );
    let doc = read(&book.build()).unwrap();
    assert_eq!(
        texts(&doc, 0),
        ["One.", "First note.", "Two.", "Second note.", "Three."]
    );
    assert_eq!(footnotes(&doc), ["First note.", "Second note."]);
}

#[test]
fn finds_files_whose_names_need_decoding() {
    let book = Epub::default().page("my page.xhtml", "<p>A.</p>", "");
    assert_eq!(texts(&read(&book.build()).unwrap(), 0), ["A."]);
}

#[test]
fn finds_the_cover() {
    let png = b"\x89PNG\r\n\x1a\nimage";
    let page = || Epub::with_pages(&["<p>A.</p>"]);
    for book in [
        page().item("c.png", "image/png", "properties=\"cover-image\"", png),
        page()
            .item("c.png", "image/png", "", png)
            .metadata("<meta name=\"cover\" content=\"c.png\"/>"),
    ] {
        let cover = read(&book.build()).unwrap().cover.unwrap();
        assert_eq!(cover.mime, "image/png");
        assert_eq!(cover.bytes, png);
    }
}

/// An SVG can carry scripts, so only plain picture formats are passed on, whatever the label says.
#[test]
fn ignores_covers_that_are_not_really_pictures() {
    let book = Epub::with_pages(&["<p>A.</p>"]).item(
        "c.png",
        "image/png",
        "properties=\"cover-image\"",
        b"<svg onload=\"alert(1)\"/>",
    );
    assert_eq!(read(&book.build()).unwrap().cover, None);
}

#[test]
fn says_when_a_book_is_copy_protected() {
    let encrypted = |path: &str| {
        let xml = format!(
            "<encryption><EncryptedData><CipherData><CipherReference URI=\"{path}\"/></CipherData></EncryptedData></encryption>"
        );
        read(
            &Epub::with_pages(&["<p>A.</p>"])
                .file("META-INF/encryption.xml", &xml)
                .build(),
        )
    };
    assert_eq!(encrypted("OEBPS/p1.xhtml"), Err(IngestError::Protected));
    // Many unprotected books scramble only their fonts.
    assert!(encrypted("OEBPS/font.otf").is_ok());
}

#[test]
fn reports_a_missing_package_as_damage() {
    for files in [
        vec![("mimetype", "application/epub+zip")],
        vec![
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", "<container/>"),
        ],
        vec![(
            "META-INF/container.xml",
            "<container><rootfile full-path=\"gone.opf\"/></container>",
        )],
    ] {
        assert!(matches!(
            read(&zip_of(&files)),
            Err(IngestError::Malformed(_))
        ));
    }
}

/// A small file must not be able to multiply itself into gigabytes of speech.
#[test]
fn reads_repeated_pages_and_notes_once() {
    let page = "<p>A.<a epub:type=\"noteref\" href=\"#n\">1</a></p><p>B.<a epub:type=\"noteref\" href=\"#n\">1</a></p>\
                <aside epub:type=\"footnote\" id=\"n\">Note.</aside>";
    let mut book = Epub::with_pages(&[page]);
    book.spine = book.spine.repeat(3);
    assert_eq!(
        texts(&read(&book.build()).unwrap(), 0),
        ["A.", "Note.", "B."]
    );
}

/// Skipping a dedication because it follows the contents page would lose it without a trace.
#[test]
fn does_not_skip_what_follows_a_skipped_section() {
    let nav = link("p1.xhtml", "Contents") + &link("p3.xhtml", "One");
    let book = Epub::with_pages(&["<p>One, 5</p>", "<p>For my mother.</p>", "<p>A.</p>"]).nav(&nav);
    let doc = read(&book.build()).unwrap();
    assert_eq!(titles(&doc), ["Contents", "Chapter 2", "One"]);
    assert_eq!(doc.chapters[0].skip, Some(SkipReason::TableOfContents));
    assert_eq!(doc.chapters[1].skip, None);
}

#[test]
fn keeps_a_chapter_that_opens_with_a_picture_page() {
    let nav = link("p1.xhtml", "One") + &link("p2.xhtml", "Two") + &link("p4.xhtml", "Three");
    let book = Epub::with_pages(&["<p>A.</p>", "<img/>", "<p>B.</p>", "<p>C.</p>"]).nav(&nav);
    assert_eq!(
        titles(&read(&book.build()).unwrap()),
        ["One", "Two", "Three"]
    );
}

#[test]
fn finds_chapters_grouped_into_parts() {
    let part = |n: u32| {
        format!(
            "<li><a href=\"p{n}.xhtml#p\">Part {n}</a><ol><li><a href=\"p{n}.xhtml#a\">A{n}</a></li>\
             <li><a href=\"p{n}.xhtml#b\">B{n}</a></li></ol></li>"
        )
    };
    let page = "<h1 id=\"p\">Part</h1><p id=\"a\">A.</p><p id=\"b\">B.</p>";
    let book = Epub::with_pages(&[page, page]).nav(&(part(1) + &part(2)));
    assert_eq!(
        titles(&read(&book.build()).unwrap()),
        ["Part 1", "A1", "B1", "Part 2", "A2", "B2"]
    );
}
