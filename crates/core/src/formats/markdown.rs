use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::{
    html::{notes_by_link, read_page},
    outline::{Collector, outline},
};
use crate::{error::IngestError, model::RawDoc, normalize::decode_text};

/// Reads a Markdown file. Code blocks, images and link addresses are left out.
pub fn parse_markdown(bytes: &[u8]) -> Result<RawDoc, IngestError> {
    let text = decode_text(bytes)?;
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;

    let mut out = Collector::default();
    let mut html = String::new();
    let mut front_matter = String::new();
    let mut in_front_matter = false;
    // How many elements deep we are inside something that isn't read aloud.
    let mut skipped = 0;

    for event in Parser::new_ext(&text, options) {
        match event {
            Event::Start(_) if skipped > 0 => skipped += 1,
            Event::End(_) if skipped > 0 => skipped -= 1,
            _ if skipped > 0 => {}

            Event::Start(Tag::Image { .. }) => skipped = 1,
            Event::Start(Tag::MetadataBlock(_)) => in_front_matter = true,
            Event::End(TagEnd::MetadataBlock(_)) => in_front_matter = false,
            Event::Text(text) if in_front_matter => front_matter.push_str(&text),
            Event::Start(Tag::CodeBlock(_)) => {
                out.end_passage();
                skipped = 1;
            }
            Event::Start(Tag::Heading { level, .. }) => out.start_heading(level as u8),
            Event::Start(Tag::FootnoteDefinition(label)) => out.start_note(&label.to_lowercase()),
            Event::End(TagEnd::FootnoteDefinition) => out.end_note(),
            Event::End(TagEnd::HtmlBlock) => {
                let page = read_page(&html);
                out.passages.extend(page.passages);
                out.notes.extend(notes_by_link(page.notes));
                html.clear();
            }
            Event::Start(tag) if is_inline(tag.to_end()) => {}
            Event::End(tag) if is_inline(tag) => {}
            Event::Start(_) | Event::End(_) | Event::Rule => out.end_passage(),

            Event::Text(text) | Event::Code(text) => out.push_text(&text),
            Event::Html(part) => html.push_str(&part),
            Event::InlineHtml(tag) if is_line_break(&tag) => out.push_text(" "),
            Event::SoftBreak | Event::HardBreak => out.push_text(" "),
            Event::FootnoteReference(label) => out.cite(&label.to_lowercase(), ""),
            _ => {}
        }
    }

    let (title, blocks) = outline(None, out.passages, &mut out.notes);
    Ok(RawDoc {
        title: title_in(&front_matter).or(title),
        blocks,
        ..RawDoc::default()
    })
}

/// Finds the title in the settings that site generators keep at the top of a file.
fn title_in(front_matter: &str) -> Option<String> {
    let title = front_matter
        .lines()
        .find_map(|line| line.strip_prefix("title:"))?
        .trim()
        .trim_matches(['"', '\'']);
    (!title.is_empty()).then(|| title.to_owned())
}

fn is_line_break(tag: &str) -> bool {
    tag.get(..3)
        .is_some_and(|start| start.eq_ignore_ascii_case("<br"))
}

fn is_inline(tag: TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FOOTNOTE_MARK;

    fn texts(markdown: &str) -> Vec<String> {
        let doc = parse_markdown(markdown.as_bytes()).unwrap();
        doc.blocks.into_iter().map(|block| block.text).collect()
    }

    #[test]
    fn finds_title_chapters_and_paragraphs() {
        let doc =
            parse_markdown(b"# Book\n\n## One\n\nHello\n*world*.\n\n### Part\n\n## Two\n\nBye.")
                .unwrap();
        assert_eq!(doc.title.as_deref(), Some("Book"));
        let texts: Vec<_> = doc.blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(texts, ["One", "Hello world.", "Part", "Two", "Bye."]);
    }

    #[test]
    fn keeps_link_text_and_inline_code_only() {
        assert_eq!(
            texts("See [the docs](https://x.example) and `foo`.\n\n![A cat](cat.png)\n\nEnd."),
            ["See the docs and foo.", "End."]
        );
    }

    #[test]
    fn leaves_out_code_blocks_and_front_matter() {
        assert_eq!(
            texts("---\nlayout: post\n---\n\nA.\n\n```rust\nlet x = 1;\n```\n\n    indented\n\nB."),
            ["A.", "B."]
        );
    }

    #[test]
    fn reads_list_items_and_table_cells_separately() {
        assert_eq!(
            texts("- one\n- two\n  - nested\n- [x] done\n\n| a | b |\n|---|---|\n| c | d |"),
            ["one", "two", "nested", "done", "a", "b", "c", "d"]
        );
    }

    #[test]
    fn keeps_only_the_text_of_embedded_html() {
        assert_eq!(
            texts(
                "One<br>two <b>bold</b>.\n\n<div onclick=\"x()\">Boxed</div>\n\n<script>evil()</script>"
            ),
            ["One two bold.", "Boxed"]
        );
    }

    #[test]
    fn takes_the_title_from_front_matter() {
        let doc = parse_markdown(b"---\nlayout: post\ntitle: \"My: Post\"\n---\n\nHi.").unwrap();
        assert_eq!(doc.title.as_deref(), Some("My: Post"));
    }

    #[test]
    fn matches_footnotes_loosely() {
        for markdown in [
            "Fact[^Note].\n\n[^note]: Source.",
            "<p>Fact<a role=doc-noteref href=#n>1</a>.</p>\n\n<aside role=doc-footnote id=n>Source.</aside>",
        ] {
            let doc = parse_markdown(markdown.as_bytes()).unwrap();
            assert_eq!(doc.blocks[0].footnotes, ["Source."], "{markdown}");
        }
        assert_eq!(texts("a<BR>b"), ["a b"]);
    }

    #[test]
    fn reads_footnotes_where_they_are_cited() {
        let doc = parse_markdown(b"Fact[^1]. More.\n\n[^1]: The source.\n").unwrap();
        assert_eq!(doc.blocks.len(), 1);
        assert_eq!(doc.blocks[0].text, format!("Fact{FOOTNOTE_MARK}. More."));
        assert_eq!(doc.blocks[0].footnotes, ["The source."]);
    }
}
