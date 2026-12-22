use std::{cell::RefCell, collections::HashMap};

use html5ever::{
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
        states::RawKind,
    },
};

use super::outline::{Collector, Notes, Passage, outline};
use crate::{
    error::IngestError,
    model::{RawDoc, SkipReason},
    normalize::{clean, decode_text},
};

/// Elements that never have content, so they have no end tag to wait for.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// Elements whose content isn't part of the text.
const SKIPPED: &[&str] = &[
    "annotation",
    "annotation-xml",
    "audio",
    "button",
    "iframe",
    "nav",
    "noscript",
    "object",
    "rp",
    "rt",
    "script",
    "select",
    "style",
    "svg",
    "template",
    "textarea",
    "video",
];

/// Common names for page numbers printed in the margin (Project Gutenberg) and "[edit]" links
/// (Wikipedia).
const SKIPPED_CLASSES: &[&str] = &["pagenum", "mw-editsection"];

/// Elements that may leave out their end tag, so there is no telling where they stop.
const OPTIONAL_END: &[&str] = &["dd", "dt", "li", "p", "td", "th", "tr"];

/// Elements that separate the text before them from the text after them.
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "caption",
    "center",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "html",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "td",
    "th",
    "tr",
    "ul",
];

/// Reads a web page saved as a file.
pub fn parse_html(bytes: &[u8]) -> Result<RawDoc, IngestError> {
    let page = read_page(&decode_text(bytes)?);
    let mut notes = notes_by_link(page.notes).collect();
    let (heading, blocks) = outline(None, page.passages, &mut notes);
    Ok(RawDoc {
        title: heading.or(page.title),
        blocks,
        ..RawDoc::default()
    })
}

/// Keys notes by the link that leads to them from within the same page.
pub(super) fn notes_by_link(notes: Notes) -> impl Iterator<Item = (String, Option<String>)> {
    notes.into_iter().map(|(id, note)| (format!("#{id}"), note))
}

/// The readable parts of one HTML file.
#[derive(Default)]
pub(super) struct Page {
    pub title: Option<String>,
    pub passages: Vec<Passage>,
    /// Footnote bodies by element id. Citations hold the link as written, such as "notes.html#n1".
    pub notes: Notes,
    /// Which passage each element id points at.
    pub anchors: HashMap<String, usize>,
    /// Set when the whole page is marked as a bibliography, index or similar.
    pub skip: Option<SkipReason>,
}

/// Extracts readable text from HTML or XHTML.
///
/// This follows the stream of tags instead of building a tree. Nothing is ever rendered, memory
/// use stays flat however deeply a file nests, and XHTML's self-closing tags keep their meaning.
pub(super) fn read_page(html: &str) -> Page {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(PageReader::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.into_inner().finish()
}

#[derive(Default)]
struct PageReader(RefCell<Walker>);

impl TokenSink for PageReader {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut walker = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) if tag.kind == TagKind::StartTag => {
                walker.open(&tag);
                if !tag.self_closing {
                    return content_mode(&tag.name);
                }
            }
            Token::TagToken(tag) => walker.close(&tag.name),
            Token::CharacterTokens(text) => walker.text(&text),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// Tells the tokenizer which elements contain something other than markup.
fn content_mode(name: &str) -> TokenSinkResult<()> {
    match name {
        "script" => TokenSinkResult::RawData(RawKind::ScriptData),
        "style" => TokenSinkResult::RawData(RawKind::Rawtext),
        "title" | "textarea" => TokenSinkResult::RawData(RawKind::Rcdata),
        _ => TokenSinkResult::Continue,
    }
}

/// An element whose end we're waiting for. Counting only tags of the same name is enough to find
/// it, and costs nothing however deep the content is.
struct OpenElement {
    name: String,
    depth: usize,
}

impl OpenElement {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            depth: 1,
        }
    }

    fn open(&mut self, name: &str) {
        if self.name == name {
            self.depth += 1;
        }
    }

    /// Returns whether this was the matching end tag.
    fn close(&mut self, name: &str) -> bool {
        if self.name == name {
            self.depth -= 1;
        }
        self.depth == 0
    }
}

struct OpenNote {
    element: OpenElement,
    /// How many lists are open inside the note.
    lists: usize,
}

impl OpenNote {
    /// Paragraphs and list items may leave out their end tag, which the next element implies.
    fn ends_before(&self, name: &str) -> bool {
        match self.element.name.as_str() {
            "p" => true,
            "li" => name == "li" && self.lists == 0,
            _ => false,
        }
    }

    /// Returns whether this end tag closes the note.
    fn close(&mut self, name: &str) -> bool {
        if is_list(name) {
            if self.element.name == "li" && self.lists == 0 {
                return true;
            }
            self.lists = self.lists.saturating_sub(1);
        }
        self.element.close(name)
    }
}

struct Link {
    href: String,
    /// Where the link's text starts in the pending passage.
    start: usize,
    cites_note: bool,
    raised: bool,
}

#[derive(Default)]
struct Walker {
    out: Collector,
    page: Page,
    page_title: String,
    in_page_title: bool,
    skipped: Option<OpenElement>,
    note: Option<OpenNote>,
    link: Option<Link>,
    raised: bool,
    preformatted: bool,
    /// Whether any text has been read yet.
    has_text: bool,
}

impl Walker {
    fn open(&mut self, tag: &Tag) {
        let name = &*tag.name;
        let has_content = !tag.self_closing && !VOID.contains(&name);

        if let Some(skipped) = &mut self.skipped {
            if has_content {
                skipped.open(name);
            }
            return;
        }
        if BLOCKS.contains(&name) {
            self.end_passage();
            if self
                .note
                .as_ref()
                .is_some_and(|note| note.ends_before(name))
            {
                self.end_note();
            }
        }
        let is_code_block = name == "code" && self.preformatted;
        if SKIPPED.contains(&name)
            || is_code_block
            || has_type(tag, &["backlink", "pagebreak"])
            || is_hidden(tag)
        {
            self.skipped = has_content.then(|| OpenElement::new(name));
            return;
        }
        if name == "title" {
            self.in_page_title = has_content;
            return;
        }
        if let Some(note) = &mut self.note
            && has_content
        {
            note.element.open(name);
            note.lists += usize::from(is_list(name));
        }

        self.note_page_type(tag);
        self.open_note(tag, has_content);
        let anchor_name = attr(tag, "name").filter(|_| name == "a");
        for id in attr(tag, "id").into_iter().chain(anchor_name) {
            let index = self.out.passages.len();
            self.page.anchors.entry(id.to_owned()).or_insert(index);
        }

        match name {
            "br" => self.out.push_text(" "),
            "img" if self.out.pending().is_empty() => {
                // The ornate first letter of a chapter is often a picture.
                let letter = attr(tag, "alt").filter(|alt| is_single_letter(alt));
                self.out.push_text(letter.unwrap_or_default());
            }
            "a" if has_content => {
                self.link = attr(tag, "href").map(|href| Link {
                    href: href.to_owned(),
                    start: self.out.pending().len(),
                    cites_note: has_type(tag, &["noteref"]),
                    raised: self.raised,
                });
            }
            "sup" if has_content => {
                self.raised = true;
                if let Some(link) = &mut self.link {
                    link.raised = true;
                }
            }
            "pre" => self.preformatted = has_content,
            _ => {
                if let Some(level) = heading_level(name).filter(|_| has_content) {
                    self.out.start_heading(level);
                }
            }
        }
    }

    fn close(&mut self, name: &str) {
        if let Some(skipped) = &mut self.skipped {
            if skipped.close(name) {
                self.skipped = None;
            }
            return;
        }
        if self.note.as_mut().is_some_and(|note| note.close(name)) {
            self.end_note();
        }
        match name {
            "title" => self.in_page_title = false,
            "a" => self.close_link(),
            "sup" => self.raised = false,
            "pre" => self.preformatted = false,
            _ => {}
        }
        if BLOCKS.contains(&name) {
            self.end_passage();
        }
    }

    fn text(&mut self, text: &str) {
        if self.in_page_title {
            self.page_title.push_str(text);
        } else if self.skipped.is_none() {
            self.has_text |= !text.trim().is_empty();
            self.out.push_text(text);
        }
    }

    fn end_passage(&mut self) {
        self.out.end_passage();
        self.link = None;
    }

    fn end_note(&mut self) {
        self.out.end_note();
        self.note = None;
        self.link = None;
    }

    fn open_note(&mut self, tag: &Tag, has_content: bool) {
        if let Some(id) = attr(tag, "id")
            && is_note(tag)
            && has_content
            && self.note.is_none()
        {
            self.end_passage();
            self.out.start_note(id);
            self.note = Some(OpenNote {
                element: OpenElement::new(&tag.name),
                lists: 0,
            });
        }
    }

    /// Books mark a whole file as an index or bibliography on the element that wraps it.
    fn note_page_type(&mut self, tag: &Tag) {
        if !self.has_text && self.page.skip.is_none() {
            self.page.skip = if has_type(tag, &["toc"]) {
                Some(SkipReason::TableOfContents)
            } else if has_type(tag, &["bibliography", "endnotes", "footnotes", "rearnotes"]) {
                Some(SkipReason::References)
            } else if has_type(tag, &["index"]) {
                Some(SkipReason::Index)
            } else {
                None
            };
        }
    }

    /// Swaps the "1" of a footnote link for a citation. Many books don't label these links, so any
    /// linked number is a candidate. Unless it's raised, it is read as a number if it turns out
    /// not to lead to a note. Numbers inside a note lead back to the text and are dropped.
    fn close_link(&mut self) {
        let Some(link) = self.link.take() else { return };
        let text = &self.out.pending()[link.start..];
        if link.href.contains('#') && (link.cites_note || is_note_marker(text)) {
            let is_certain = link.cites_note || link.raised;
            let label = if is_certain { "" } else { text }.to_owned();
            self.out.retract(link.start);
            self.out.cite(&link.href, &label);
        }
    }

    fn finish(mut self) -> Page {
        self.out.end_note();
        let title = clean(&self.page_title.replace(['\r', '\n'], " "));
        self.page.title = Some(title).filter(|title| !title.is_empty());
        self.page.passages = self.out.passages;
        self.page.notes = self.out.notes;
        self.page
    }
}

fn attr<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    tag.attrs
        .iter()
        .find(|attribute| &*attribute.name.local == name)
        .map(|attribute| &*attribute.value)
}

/// Checks what an element is for, as declared by EPUB (`epub:type="noteref"`) or by the
/// accessibility standard for books (`role="doc-noteref"`).
fn has_type(tag: &Tag, types: &[&str]) -> bool {
    let by_epub = attr(tag, "epub:type")
        .unwrap_or_default()
        .split_whitespace();
    let by_role = attr(tag, "role")
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|role| role.strip_prefix("doc-"));
    by_epub.chain(by_role).any(|found| types.contains(&found))
}

fn is_note(tag: &Tag) -> bool {
    has_type(tag, &["footnote", "endnote", "rearnote"])
}

fn is_list(name: &str) -> bool {
    matches!(name, "ol" | "ul")
}

/// Checks for content the reader of the page wouldn't see, or wouldn't want to hear. Notes are
/// often hidden until their number is clicked, so those don't count.
fn is_hidden(tag: &Tag) -> bool {
    let mut classes = attr(tag, "class").unwrap_or_default().split_whitespace();
    if classes.any(|class| SKIPPED_CLASSES.contains(&class)) {
        return true;
    }
    let is_invisible = attr(tag, "hidden").is_some()
        || attr(tag, "style").is_some_and(|style| {
            let style: String = style.split_whitespace().collect();
            style.to_ascii_lowercase().contains("display:none")
        });
    is_invisible && !is_note(tag) && !OPTIONAL_END.contains(&&*tag.name)
}

fn is_single_letter(text: &str) -> bool {
    let mut chars = text.trim().chars();
    chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none()
}

fn heading_level(name: &str) -> Option<u8> {
    match name.as_bytes() {
        [b'h', digit @ b'1'..=b'6'] => Some(digit - b'0'),
        _ => None,
    }
}

/// Recognizes "12", "[3]", "*" and the arrows that lead back from a note.
fn is_note_marker(text: &str) -> bool {
    let marker = text
        .trim()
        .trim_matches(|c| matches!(c, '[' | ']' | '(' | ')' | '.'));
    let is_symbol = |c| "*\u{2020}\u{2021}\u{A7}\u{B6}\u{21A9}\u{2191}^\u{FE0E}".contains(c);
    !marker.is_empty()
        && marker.chars().count() <= 4
        && (marker.chars().all(|c| c.is_ascii_digit()) || marker.chars().all(is_symbol))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BlockKind, FOOTNOTE_MARK};

    fn texts(html: &str) -> Vec<String> {
        let page = read_page(html);
        page.passages.into_iter().map(|p| p.text).collect()
    }

    #[test]
    fn finds_title_and_chapters() {
        let doc = parse_html(
            b"<!doctype html><title>Book &amp; Co</title><p>Intro.<h2>One</h2><p>Hi.<h3>A</h3><h2>Two</h2>",
        )
        .unwrap();
        assert_eq!(doc.title.as_deref(), Some("Book & Co"));
        let chapters: Vec<_> = doc
            .blocks
            .iter()
            .filter(|b| matches!(b.kind, BlockKind::ChapterStart { .. }))
            .map(|b| b.text.as_str())
            .collect();
        assert_eq!(chapters, ["One", "Two"]);
        assert_eq!(doc.blocks.len(), 5);
    }

    #[test]
    fn prefers_the_visible_title() {
        let doc = parse_html(b"<html><title>Book | Site</title><h1>Book</h1><p>Hi.").unwrap();
        assert_eq!(doc.title.as_deref(), Some("Book"));
    }

    #[test]
    fn separates_block_elements_but_not_inline_ones() {
        assert_eq!(
            texts(
                "<div>A<p>B <b>bold</b>\nword</p>C</div><ul><li>D<li>E</ul><blockquote>F</blockquote>x<br>y"
            ),
            ["A", "B bold word", "C", "D", "E", "F", "x y"]
        );
    }

    #[test]
    fn ignores_content_that_is_not_prose() {
        for hidden in [
            "<script>if (a < b) { '</p>' }</script>",
            "<style>p { color: red }</style>",
            "<nav><ul><li>Home</ul></nav>",
            "<noscript>Enable it</noscript>",
            "<template><p>T</p></template>",
            "<svg><title>S</title><text>S</text></svg>",
            "<nav>a<nav>b</nav>c</nav>",
            "<nav><script>'</nav>'</script>x</nav>",
            "<pre><code>let x;</code></pre>",
            "<!-- comment -->",
        ] {
            assert_eq!(
                texts(&format!("<p>A</p>{hidden}<p>B</p>")),
                ["A", "B"],
                "{hidden}"
            );
        }
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(
            texts("<p>a &amp; b&nbsp;&mdash; &#233;"),
            ["a & b \u{2014} é"]
        );
    }

    /// EPUB files are XHTML, where any tag may close itself. Read as ordinary HTML, the rest of
    /// the book would count as part of the script.
    #[test]
    fn accepts_self_closing_tags() {
        assert_eq!(
            texts(
                "<head><title/><script src=\"x\"/><style/></head><body><nav/><a id=\"p\"/><p>Text</p></body>"
            ),
            ["Text"]
        );
    }

    #[test]
    fn collects_footnotes_and_where_they_are_cited() {
        let page = read_page(
            "<p>Fact<a epub:type=\"noteref\" href=\"#n1\">1</a>. More <a role=\"doc-noteref\" href=\"b.html#n2\">*</a></p>\
             <aside epub:type=\"footnote\" id=\"n1\"><p><a href=\"#r1\">1</a> The <aside>odd</aside> source.</p>\
             <p>See it. <a role=\"doc-backlink\" href=\"#r1\">Back</a></p></aside><p>End.</p>",
        );
        assert_eq!(page.passages.len(), 2);
        assert_eq!(
            page.passages[0].text,
            format!("Fact{FOOTNOTE_MARK}. More{FOOTNOTE_MARK}")
        );
        let cited = page.passages[0].citations.iter().map(|c| c.note.as_str());
        assert_eq!(cited.collect::<Vec<_>>(), ["#n1", "b.html#n2"]);
        assert_eq!(page.notes["n1"].as_deref(), Some("The odd source. See it."));
    }

    #[test]
    fn finds_the_end_of_a_note_whatever_it_contains() {
        for note in [
            "<span epub:type=\"footnote\" id=\"n\">A <span>b</span> c</span>",
            "<div epub:type=\"footnote\" id=\"n\">A <div/>b c</div>",
            "<div epub:type=\"footnote\" id=\"n\">A b <nav></div></nav>c</div>",
        ] {
            let page = read_page(&format!("<p>{note}</p><p>After.</p>"));
            assert_eq!(page.notes["n"].as_deref(), Some("A b c"), "{note}");
            assert_eq!(page.passages.len(), 1, "{note}");
        }
    }

    #[test]
    fn keeps_letters_drawn_as_pictures() {
        assert_eq!(
            texts(
                "<p><span>\n<img alt=\"M\" src=m.png></span>R. BENNET sat.</p><p>A <img alt=B> c <img alt=\"A cat\"></p>"
            ),
            ["MR. BENNET sat.", "A c"]
        );
    }

    #[test]
    fn leaves_out_page_furniture() {
        for hidden in [
            "<span epub:type=\"pagebreak\">13</span>",
            "<span role=\"doc-pagebreak\">13</span>",
            "<span class=\"x pagenum\">{13}</span>",
            "<span class=\"mw-editsection\">[edit]</span>",
            "<span hidden>x</span>",
            "<span style=\"color: red; Display : none\">x</span>",
            "<math><annotation>x^2</annotation></math>",
        ] {
            assert_eq!(
                texts(&format!("<p>She {hidden}slept.")),
                ["She slept."],
                "{hidden}"
            );
        }
        assert_eq!(texts("<p hidden>x<p>Text."), ["x", "Text."]);
    }

    #[test]
    fn ends_a_note_whose_end_tag_is_left_out() {
        let page = read_page(
            "<ol><li id=a role=doc-endnote>First <ul><li>x<li>y</ul><li id=b role=doc-endnote>Second.</ol><p>Text.",
        );
        assert_eq!(page.notes["a"].as_deref(), Some("First x y"));
        assert_eq!(page.notes["b"].as_deref(), Some("Second."));
        assert_eq!(page.passages.len(), 1);
    }

    #[test]
    fn uses_the_target_to_recognize_a_plain_citation() {
        let doc = parse_html(
            b"<html><p>See part <a href=#p>3</a>. Fact<a href=#n>1</a> and<a href=#n>1</a>.</p>\
              <aside role=doc-footnote id=n>Source.</aside>",
        )
        .unwrap();
        assert_eq!(
            doc.blocks[0].text,
            format!("See part 3. Fact{FOOTNOTE_MARK} and.")
        );
        assert_eq!(doc.blocks[0].footnotes, ["Source."]);
    }

    #[test]
    fn keeps_linked_numbers_in_headings() {
        let doc = parse_html(b"<html><p>Hi.<h2>Chapter <a href=#toc>1</a></h2>").unwrap();
        assert_eq!(doc.blocks[1].text, "Chapter 1");
        assert!(
            matches!(&doc.blocks[1].kind, BlockKind::ChapterStart { title, .. } if title == "Chapter 1")
        );
    }

    #[test]
    fn recognizes_unlabelled_note_numbers() {
        for citation in [
            "<sup><a href=\"#n\">12</a></sup>",
            "<a href=\"#n\"><sup>[12]</sup></a>",
            "<a href=\"notes.html#n\"><sup>*</sup></a>",
        ] {
            assert_eq!(
                texts(&format!("<p>Fact{citation} here.</p>")),
                [format!("Fact{FOOTNOTE_MARK} here.")],
                "{citation}"
            );
        }
    }

    #[test]
    fn keeps_numbers_that_are_not_notes() {
        let doc = parse_html(
            b"<html><p>See chapter <a href=\"#c3\">3</a>, 10 m<sup>2</sup> and <sup><a href=\"#x\">this</a></sup>.</p>",
        )
        .unwrap();
        assert_eq!(doc.blocks[0].text, "See chapter 3, 10 m2 and this.");
    }

    #[test]
    fn reads_footnotes_on_a_web_page() {
        let doc = parse_html(
            b"<html><p>Fact<a role=doc-noteref href=#n>1</a>.</p><ol><li id=n role=doc-endnote>Source.</li></ol>",
        )
        .unwrap();
        assert_eq!(doc.blocks.len(), 1);
        assert_eq!(doc.blocks[0].footnotes, ["Source."]);
    }

    #[test]
    fn records_where_ids_point() {
        let page = read_page("<p id=a>A</p><h2><a id=b></a>B</h2><p>C <i id=c>c</i></p><p id=d>D");
        for (id, index) in [("a", 0), ("b", 1), ("c", 2), ("d", 3)] {
            assert_eq!(page.anchors[id], index, "{id}");
        }
    }

    #[test]
    fn notices_pages_marked_as_reference_material() {
        for (html, reason) in [
            (
                "<body epub:type=\"bibliography\"><p>X",
                SkipReason::References,
            ),
            (
                "<section epub:type=\"index chapter\"><p>X",
                SkipReason::Index,
            ),
            ("<div role=\"doc-toc\"><p>X", SkipReason::TableOfContents),
        ] {
            assert_eq!(read_page(html).skip, Some(reason), "{html}");
        }
        for html in [
            "<p>X</p><section epub:type=\"index\"><p>Y",
            "<nav epub:type=\"toc\">Y</nav><p>X",
        ] {
            assert_eq!(read_page(html).skip, None, "{html}");
        }
    }

    #[test]
    fn survives_unclosed_markup() {
        assert_eq!(texts("<h1>A</h2><p>B<nav>C"), ["A", "B"]);
        assert_eq!(texts("<p epub:type=footnote id=x>N<p>B"), ["B"]);
        assert_eq!(texts("</p></nav></a></sup>x<a href=\"#"), ["x"]);
    }
}
