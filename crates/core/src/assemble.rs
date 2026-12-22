use crate::{
    error::IngestError,
    limits::Limits,
    model::{
        Block, BlockKind, Chapter, Document, FOOTNOTE_MARK, RawDoc, Sentence, SentenceKind,
        SkipReason,
    },
    segment::{break_up, sentences, split_dialogue},
};

/// Groups a parsed document's blocks into chapters and splits them into sentences.
pub fn assemble(raw: RawDoc, limits: &Limits) -> Result<Document, IngestError> {
    let mut chapters: Vec<Chapter> = Vec::new();

    for block in &raw.blocks {
        if let BlockKind::ChapterStart { title, skip } = &block.kind {
            chapters.push(empty_chapter(title, skip.or_else(|| skip_reason(title))));
        } else if chapters.is_empty() {
            let title = raw.title.as_deref().unwrap_or("Start");
            chapters.push(empty_chapter(title, None));
        }
        if let Some(chapter) = chapters.last_mut() {
            speak(block, limits.max_sentence_chars, &mut chapter.sentences);
        }
    }

    chapters.retain(|chapter| !chapter.sentences.is_empty());
    if chapters.is_empty() {
        return Err(IngestError::NoText);
    }
    // A file that is nothing but notes was opened to hear the notes.
    if chapters.iter().all(|chapter| chapter.skip.is_some()) {
        chapters.iter_mut().for_each(|chapter| chapter.skip = None);
    }
    number(&mut chapters);

    Ok(Document {
        title: raw.title,
        language: "en".to_owned(),
        chapters,
        cover: raw.cover,
    })
}

fn empty_chapter(title: &str, skip: Option<SkipReason>) -> Chapter {
    Chapter {
        index: 0,
        title: title.to_owned(),
        skip,
        sentences: Vec::new(),
    }
}

pub(crate) fn skip_reason(title: &str) -> Option<SkipReason> {
    match title.trim().to_lowercase().as_str() {
        "contents" | "table of contents" => Some(SkipReason::TableOfContents),
        "references" | "bibliography" | "works cited" | "notes" => Some(SkipReason::References),
        "index" => Some(SkipReason::Index),
        _ => None,
    }
}

fn number(chapters: &mut [Chapter]) {
    let mut next_id = 0;
    for (index, chapter) in (0..).zip(chapters) {
        chapter.index = index;
        for sentence in &mut chapter.sentences {
            sentence.id = next_id;
            sentence.skip = chapter.skip;
            next_id += 1;
        }
    }
}

fn speak(block: &Block, max_chars: usize, out: &mut Vec<Sentence>) {
    let mut footnotes = block.footnotes.iter();
    let mut say = |text: &str, kind| {
        push_sentence(text, kind, out);
        for _ in text.matches(FOOTNOTE_MARK) {
            let Some(note) = footnotes.next() else { break };
            for text in sentences(note, max_chars) {
                push_sentence(&text, SentenceKind::Footnote, out);
            }
        }
    };

    if block.kind == BlockKind::Paragraph {
        for span in split_dialogue(&block.text) {
            for text in sentences(&span.text, max_chars) {
                say(&text, span.kind);
            }
        }
    } else {
        for text in break_up(&block.text, max_chars) {
            say(&text, SentenceKind::Heading);
        }
    }
}

/// Adds a sentence unless it has nothing to pronounce, like the "* * *" between scenes.
fn push_sentence(text: &str, kind: SentenceKind, out: &mut Vec<Sentence>) {
    if text.contains(char::is_alphanumeric) {
        out.push(Sentence {
            id: 0,
            text: text.replace(FOOTNOTE_MARK, "").trim().to_owned(),
            kind,
            skip: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Block, BlockKind, FOOTNOTE_MARK, SentenceKind,
        SentenceKind::{Body, Footnote, Heading},
        SkipReason,
    };

    fn chapter(title: &str) -> Block {
        Block::new(
            BlockKind::ChapterStart {
                title: title.into(),
                skip: None,
            },
            title,
        )
    }

    fn paragraph(text: &str) -> Block {
        Block::new(BlockKind::Paragraph, text)
    }

    fn build(blocks: Vec<Block>) -> Document {
        let raw = RawDoc {
            title: Some("Book".into()),
            cover: None,
            blocks,
        };
        assemble(raw, &Limits::default()).unwrap()
    }

    fn spoken(doc: &Document, chapter: usize) -> Vec<(SentenceKind, &str)> {
        doc.chapters[chapter]
            .sentences
            .iter()
            .map(|s| (s.kind, s.text.as_str()))
            .collect()
    }

    #[test]
    fn puts_text_before_the_first_chapter_in_an_opening_chapter() {
        let doc = build(vec![
            paragraph("Preface."),
            chapter("One"),
            paragraph("Hi."),
        ]);
        let titles: Vec<_> = doc
            .chapters
            .iter()
            .map(|c| (c.index, c.title.as_str()))
            .collect();
        assert_eq!(titles, [(0, "Book"), (1, "One")]);
    }

    #[test]
    fn names_the_only_chapter_of_an_untitled_document() {
        let raw = RawDoc {
            blocks: vec![paragraph("Hi.")],
            ..RawDoc::default()
        };
        let doc = assemble(raw, &Limits::default()).unwrap();
        assert_eq!(doc.chapters.len(), 1);
        assert_eq!(doc.chapters[0].title, "Start");
    }

    #[test]
    fn reads_chapter_titles_and_headings_aloud() {
        let doc = build(vec![
            chapter("One"),
            Block::new(BlockKind::Heading, "Dr. Who? A study"),
            paragraph("Hi."),
        ]);
        assert_eq!(
            spoken(&doc, 0),
            [
                (Heading, "One"),
                (Heading, "Dr. Who? A study"),
                (Body, "Hi.")
            ]
        );
    }

    #[test]
    fn numbers_sentences_across_the_whole_document() {
        let doc = build(vec![
            chapter("One"),
            paragraph("A. B c."),
            chapter("Two"),
            paragraph("D."),
        ]);
        let ids: Vec<_> = doc
            .chapters
            .iter()
            .flat_map(|c| &c.sentences)
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, (0..ids.len() as u32).collect::<Vec<_>>());
    }

    #[test]
    fn places_a_footnote_after_the_sentence_that_cites_it() {
        let mut block = paragraph(&format!(
            "One.{FOOTNOTE_MARK} Two{FOOTNOTE_MARK} three. Four."
        ));
        block.footnotes = vec!["First note. It is long.".into(), "Second note.".into()];
        assert_eq!(
            spoken(&build(vec![block]), 0),
            [
                (Body, "One."),
                (Footnote, "First note."),
                (Footnote, "It is long."),
                (Body, "Two three."),
                (Footnote, "Second note."),
                (Body, "Four."),
            ]
        );
    }

    #[test]
    fn removes_marks_that_have_no_footnote() {
        let doc = build(vec![paragraph(&format!("One{FOOTNOTE_MARK}."))]);
        assert_eq!(spoken(&doc, 0), [(Body, "One.")]);
    }

    #[test]
    fn marks_sections_nobody_wants_read_aloud() {
        for (title, reason) in [
            ("Contents", SkipReason::TableOfContents),
            (" TABLE OF CONTENTS ", SkipReason::TableOfContents),
            ("References", SkipReason::References),
            ("Bibliography", SkipReason::References),
            ("Works Cited", SkipReason::References),
            ("Notes", SkipReason::References),
            ("Index", SkipReason::Index),
        ] {
            let doc = build(vec![
                chapter(title),
                paragraph("X."),
                chapter("One"),
                paragraph("Y."),
            ]);
            assert_eq!(doc.chapters[0].skip, Some(reason), "{title}");
            assert!(
                doc.chapters[0]
                    .sentences
                    .iter()
                    .all(|s| s.skip == Some(reason))
            );
            assert_eq!(doc.chapters[1].skip, None);
        }
    }

    #[test]
    fn trusts_the_skip_reason_given_by_the_parser() {
        let marked = Block::new(
            BlockKind::ChapterStart {
                title: "Sources".into(),
                skip: Some(SkipReason::References),
            },
            "",
        );
        let doc = build(vec![
            marked,
            paragraph("X."),
            chapter("One"),
            paragraph("Y."),
        ]);
        assert_eq!(doc.chapters[0].skip, Some(SkipReason::References));
    }

    #[test]
    fn reads_everything_when_every_chapter_would_be_skipped() {
        let doc = build(vec![chapter("Notes"), paragraph("Buy milk.")]);
        assert_eq!(doc.chapters[0].skip, None);
        assert!(doc.chapters[0].sentences.iter().all(|s| s.skip.is_none()));
    }

    #[test]
    fn drops_ornaments_and_empty_chapters() {
        let empty = Block::new(
            BlockKind::ChapterStart {
                title: "Plate".into(),
                skip: None,
            },
            "",
        );
        let doc = build(vec![
            empty,
            paragraph("* * *"),
            chapter("One"),
            paragraph("Hi."),
        ]);
        assert_eq!(doc.chapters.len(), 1);
        assert_eq!(
            (doc.chapters[0].index, doc.chapters[0].title.as_str()),
            (0, "One")
        );
    }

    #[test]
    fn rejects_a_document_with_nothing_to_say() {
        let raw = RawDoc {
            blocks: vec![paragraph("---")],
            ..RawDoc::default()
        };
        assert_eq!(assemble(raw, &Limits::default()), Err(IngestError::NoText));
    }
}
