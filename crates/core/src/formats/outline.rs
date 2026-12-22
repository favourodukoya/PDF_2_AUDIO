use std::collections::HashMap;

use crate::{
    model::{Block, BlockKind, FOOTNOTE_MARK},
    normalize::clean,
};

/// A paragraph or heading as a format parser found it, before footnotes are matched up.
#[derive(Debug, Clone, PartialEq)]
pub struct Passage {
    /// 1 for the most important heading, `None` for ordinary text.
    pub level: Option<u8>,
    /// Holds one [`FOOTNOTE_MARK`] per citation.
    pub text: String,
    /// What each mark refers to.
    pub citations: Vec<Citation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Citation {
    pub note: String,
    /// What to read if there is no such note. A linked "3" may cite a note or name a chapter, and
    /// only the target tells which.
    pub fallback: String,
}

impl Passage {
    /// The text with every citation read as an ordinary word.
    pub fn plain_text(&self) -> String {
        let mut pieces = self.text.split(FOOTNOTE_MARK);
        let mut text = pieces.next().unwrap_or_default().to_owned();
        for (piece, citation) in pieces.zip(&self.citations) {
            text.push_str(&citation.fallback);
            text.push_str(piece);
        }
        text
    }
}

/// Footnote bodies. A body is taken out when it is read, which leaves `None`.
pub type Notes = HashMap<String, Option<String>>;

/// A passage put aside while another one is read.
pub struct Suspended {
    text: String,
    citations: Vec<Citation>,
    level: Option<u8>,
}

/// Collects running text into passages, and footnote bodies into notes.
#[derive(Default)]
pub struct Collector {
    pub passages: Vec<Passage>,
    pub notes: Notes,
    text: String,
    citations: Vec<Citation>,
    level: Option<u8>,
    note: Option<(String, String)>,
}

impl Collector {
    /// Text of the passage being collected.
    pub fn pending(&self) -> &str {
        &self.text
    }

    /// Takes back pending text from byte `start` on.
    pub fn retract(&mut self, start: usize) {
        self.text.truncate(start);
    }

    pub fn push_text(&mut self, text: &str) {
        let text = if self.text.is_empty() {
            text.trim_start()
        } else {
            text
        };
        // Line breaks mean nothing in markup, and a literal mark would be taken for a citation.
        self.text.extend(
            text.chars()
                .filter(|&c| c != FOOTNOTE_MARK)
                .map(|c| if c.is_whitespace() { ' ' } else { c }),
        );
    }

    /// Marks the spot where a footnote is cited. `label` is read instead if the note doesn't exist.
    pub fn cite(&mut self, note: &str, label: &str) {
        if self.note.is_some() {
            return;
        }
        let end = self.text.trim_end().len();
        let gap = if end < self.text.len() { " " } else { "" };
        let fallback = match label.trim() {
            "" => String::new(),
            label => format!("{gap}{label}"),
        };
        self.text.truncate(end);
        self.text.push(FOOTNOTE_MARK);
        self.citations.push(Citation {
            note: note.to_owned(),
            fallback,
        });
    }

    /// Puts the pending passage aside, for content that interrupts it.
    pub fn suspend(&mut self) -> Suspended {
        Suspended {
            text: std::mem::take(&mut self.text),
            citations: std::mem::take(&mut self.citations),
            level: self.level.take(),
        }
    }

    pub fn resume(&mut self, suspended: Suspended) {
        self.end_passage();
        self.text = suspended.text;
        self.citations = suspended.citations;
        self.level = suspended.level;
    }

    pub fn start_heading(&mut self, level: u8) {
        self.end_passage();
        self.level = Some(level);
    }

    pub fn end_passage(&mut self) {
        let text = clean(&std::mem::take(&mut self.text));
        let citations = std::mem::take(&mut self.citations);
        let level = self.level.take();
        if text.is_empty() {
            return;
        }
        if let Some((_, body)) = &mut self.note {
            if !body.is_empty() {
                body.push(' ');
            }
            body.push_str(&text);
        } else {
            self.passages.push(Passage {
                level,
                text,
                citations,
            });
        }
    }

    pub fn start_note(&mut self, key: &str) {
        self.end_note();
        self.note = Some((key.to_owned(), String::new()));
    }

    pub fn end_note(&mut self) {
        self.end_passage();
        if let Some((key, body)) = self.note.take() {
            self.notes.entry(key).or_insert(Some(body));
        }
    }
}

/// Turns passages into blocks, using the document's own headings to find the title and chapters.
///
/// Authors disagree on whether chapters are first, second or third level headings, so the
/// shallowest level in use opens chapters. A lone top heading is the title, as long as other
/// content follows from it.
///
/// `title` is given by formats that mark it separately, in which case every heading is content.
pub fn outline(
    title: Option<String>,
    passages: Vec<Passage>,
    notes: &mut Notes,
) -> (Option<String>, Vec<Block>) {
    let mut passages = passages;
    let mut title = title;
    let at_level =
        |passages: &[Passage], level| passages.iter().filter(|p| p.level == level).count();
    let has_lone_top = title.is_none() && at_level(&passages, Some(1)) == 1;
    let opens_with_top = passages.first().is_some_and(|p| p.level == Some(1));

    if has_lone_top && opens_with_top && passages.len() > 1 {
        title = Some(passages.remove(0).plain_text());
    }
    let mut chapter_level = passages.iter().filter_map(|p| p.level).min();

    if has_lone_top && !opens_with_top {
        // Something precedes the title, like a site's menu. The headings below it are chapters.
        let next_level = passages
            .iter()
            .filter_map(|p| p.level)
            .filter(|&level| level > 1)
            .min();
        if next_level.is_some() && at_level(&passages, next_level) > 1 {
            title = passages
                .iter()
                .find(|p| p.level == Some(1))
                .map(Passage::plain_text);
            chapter_level = next_level;
        }
    }

    let blocks = passages
        .into_iter()
        .map(|passage| {
            let level = passage.level;
            let mut block = to_block(passage, BlockKind::Paragraph, notes);
            if level.is_some() && level <= chapter_level {
                block.kind = BlockKind::ChapterStart {
                    title: block.text.replace(FOOTNOTE_MARK, ""),
                    skip: None,
                };
            } else if level.is_some() {
                block.kind = BlockKind::Heading;
            }
            block
        })
        .collect();
    (title, blocks)
}

/// Replaces a passage's citations with the notes they refer to.
///
/// Each note is read once, at its first citation. Otherwise a small file that cites one long note
/// thousands of times would fill the memory.
pub fn to_block(passage: Passage, kind: BlockKind, notes: &mut Notes) -> Block {
    let mut pieces = passage.text.split(FOOTNOTE_MARK);
    let mut block = Block::new(kind, pieces.next().unwrap_or_default());
    for (piece, citation) in pieces.zip(&passage.citations) {
        match notes.get_mut(&citation.note).map(Option::take) {
            Some(Some(note)) => {
                block.text.push(FOOTNOTE_MARK);
                block.footnotes.push(note);
            }
            Some(None) => {}
            None => block.text.push_str(&citation.fallback),
        }
        block.text.push_str(piece);
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading(level: u8, text: &str) -> Passage {
        Passage {
            level: Some(level),
            ..paragraph(text)
        }
    }

    fn paragraph(text: &str) -> Passage {
        Passage {
            level: None,
            text: text.into(),
            citations: Vec::new(),
        }
    }

    fn citation(note: &str) -> Citation {
        Citation {
            note: note.into(),
            fallback: String::new(),
        }
    }

    fn describe(passages: Vec<Passage>) -> (Option<String>, Vec<String>) {
        let (title, blocks) = outline(None, passages, &mut Notes::new());
        let blocks = blocks
            .into_iter()
            .map(|block| match block.kind {
                BlockKind::ChapterStart { title, .. } => {
                    assert_eq!(title, block.text);
                    format!("chapter {title}")
                }
                BlockKind::Heading => format!("heading {}", block.text),
                BlockKind::Paragraph => block.text,
            })
            .collect();
        (title, blocks)
    }

    #[test]
    fn takes_a_lone_opening_heading_as_the_title() {
        let (title, blocks) = describe(vec![
            heading(1, "Book"),
            heading(2, "One"),
            heading(3, "Detail"),
            paragraph("Text."),
        ]);
        assert_eq!(title.as_deref(), Some("Book"));
        assert_eq!(blocks, ["chapter One", "heading Detail", "Text."]);
    }

    #[test]
    fn treats_several_top_headings_as_chapters() {
        let (title, blocks) = describe(vec![heading(1, "One"), heading(2, "A"), heading(1, "Two")]);
        assert_eq!(title, None);
        assert_eq!(blocks, ["chapter One", "heading A", "chapter Two"]);
    }

    /// Web pages open with "Skip to content", and many READMEs with a tagline.
    #[test]
    fn finds_chapters_when_something_comes_before_the_title() {
        let (title, blocks) = describe(vec![
            paragraph("Skip to content"),
            heading(1, "Book"),
            heading(2, "One"),
            heading(3, "Detail"),
            heading(2, "Two"),
        ]);
        assert_eq!(title.as_deref(), Some("Book"));
        assert_eq!(
            blocks,
            [
                "Skip to content",
                "chapter Book",
                "chapter One",
                "heading Detail",
                "chapter Two"
            ]
        );
    }

    #[test]
    fn reads_the_title_when_there_is_nothing_else() {
        assert_eq!(describe(vec![heading(1, "Hello")]).1, ["chapter Hello"]);
    }

    #[test]
    fn does_not_lose_a_lone_heading_that_comes_later() {
        let (title, blocks) = describe(vec![paragraph("Text."), heading(1, "Conclusion")]);
        assert_eq!(title, None);
        assert_eq!(blocks, ["Text.", "chapter Conclusion"]);
    }

    #[test]
    fn attaches_notes_to_their_citations() {
        let mut collector = Collector::default();
        collector.push_text("One ");
        collector.cite("a", "");
        collector.push_text(" two");
        collector.cite("gone", "");
        collector.push_text(". ");
        collector.start_note("a");
        collector.push_text("First.");
        collector.end_passage();
        collector.push_text("Second.");
        collector.end_note();
        collector.push_text("After.");
        collector.end_passage();

        let (_, blocks) = outline(None, collector.passages, &mut collector.notes);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].text, format!("One{FOOTNOTE_MARK} two."));
        assert_eq!(blocks[0].footnotes, ["First. Second."]);
        assert_eq!(blocks[1].text, "After.");
    }

    #[test]
    fn reads_a_note_only_where_it_is_first_cited() {
        let cite = || Passage {
            citations: vec![citation("a")],
            ..paragraph(&format!("Text.{FOOTNOTE_MARK}"))
        };
        let mut notes = Notes::from([("a".into(), Some("Note.".into()))]);
        let (_, blocks) = outline(None, vec![cite(), cite()], &mut notes);
        assert_eq!(blocks[0].footnotes, ["Note."]);
        assert_eq!(blocks[1], Block::new(BlockKind::Paragraph, "Text."));
    }

    #[test]
    fn keeps_marks_out_of_chapter_titles() {
        let cited = Passage {
            citations: vec![citation("a")],
            ..heading(1, &format!("One{FOOTNOTE_MARK}"))
        };
        let mut notes = Notes::from([("a".into(), Some("Note.".into()))]);
        let (_, blocks) = outline(None, vec![paragraph("Hi."), cited], &mut notes);
        let expected = BlockKind::ChapterStart {
            title: "One".into(),
            skip: None,
        };
        assert_eq!(blocks[1].kind, expected);
        assert_eq!(blocks[1].footnotes, ["Note."]);
    }

    #[test]
    fn ignores_marks_already_in_the_source() {
        let mut collector = Collector::default();
        collector.push_text(&format!("a{FOOTNOTE_MARK}b\n c"));
        collector.end_passage();
        assert_eq!(collector.passages, [paragraph("ab c")]);
    }

    #[test]
    fn leaves_out_blank_passages() {
        let mut collector = Collector::default();
        collector.push_text(" \n ");
        collector.end_passage();
        assert_eq!(collector.passages, []);
    }
}
