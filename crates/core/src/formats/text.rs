use crate::{
    error::IngestError,
    model::{Block, BlockKind, RawDoc},
    normalize::{clean, decode_text},
};

const MAX_HEADING_CHARS: usize = 80;

const NUMBER_WORDS: [&str; 20] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// Reads a plain text file. Blank lines separate paragraphs, and lines like "Chapter 4" that
/// follow a blank line open a chapter.
pub fn parse_text(bytes: &[u8]) -> Result<RawDoc, IngestError> {
    let text = decode_text(bytes)?
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut blocks = Vec::new();
    let mut pending = String::new();
    let mut after_blank = true;

    for line in text.lines() {
        if after_blank && is_chapter_heading(line.trim()) {
            push_paragraphs(&mut blocks, &pending);
            pending.clear();
            let title = clean(line);
            let kind = BlockKind::ChapterStart {
                title: title.clone(),
                skip: None,
            };
            blocks.push(Block::new(kind, title));
        } else {
            pending.push_str(line);
            pending.push('\n');
        }
        after_blank = line.trim().is_empty();
    }
    push_paragraphs(&mut blocks, &pending);

    Ok(RawDoc {
        blocks,
        ..RawDoc::default()
    })
}

fn push_paragraphs(blocks: &mut Vec<Block>, text: &str) {
    let cleaned = clean(text);
    blocks.extend(
        cleaned
            .split("\n\n")
            .filter(|paragraph| !paragraph.is_empty())
            .map(|paragraph| Block::new(BlockKind::Paragraph, paragraph)),
    );
}

fn is_chapter_heading(line: &str) -> bool {
    if line.chars().count() > MAX_HEADING_CHARS {
        return false;
    }
    let mut words = line.split_whitespace();
    let (Some(label), Some(number)) = (words.next(), words.next()) else {
        return false;
    };
    let bare_number = number.trim_end_matches(['.', ':', '-', '\u{2013}', '\u{2014}']);
    if !(label.eq_ignore_ascii_case("chapter") || label.eq_ignore_ascii_case("part"))
        || !is_number(bare_number)
    {
        return false;
    }
    // "Chapter 1: the end" is a heading, "Chapter 1 was hard to write" is a sentence.
    let has_separator = bare_number.len() < number.len();
    has_separator
        || words
            .next()
            .is_none_or(|word| !word.starts_with(char::is_lowercase))
}

fn is_number(word: &str) -> bool {
    !word.is_empty()
        && (word.chars().all(|c| c.is_ascii_digit())
            || word.chars().all(|c| "ivxlcIVXLC".contains(c))
            || NUMBER_WORDS.iter().any(|n| word.eq_ignore_ascii_case(n)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, BlockKind};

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

    #[test]
    fn splits_paragraphs_on_blank_lines() {
        let doc = parse_text(b"One\nline.\n\nTwo.").unwrap();
        assert_eq!(doc.blocks, [paragraph("One line."), paragraph("Two.")]);
    }

    #[test]
    fn recognizes_chapter_headings() {
        for heading in [
            "Chapter 1",
            "CHAPTER XII.",
            "Chapter One",
            "Part 2: The Return",
            "chapter 3 - Home",
            "Chapter 4 The Boy",
        ] {
            let doc = parse_text(format!("{heading}\nText.").as_bytes()).unwrap();
            assert_eq!(
                doc.blocks,
                [chapter(heading), paragraph("Text.")],
                "{heading}"
            );
        }
    }

    #[test]
    fn does_not_mistake_prose_for_a_chapter_heading() {
        for prose in [
            "Chapter 1 was hard to write.",
            "Part of the deal",
            "Chapters 1",
            "Part I of the deal",
        ] {
            let doc = parse_text(prose.as_bytes()).unwrap();
            assert_eq!(doc.blocks, [paragraph(prose)], "{prose}");
        }
    }

    #[test]
    fn ignores_a_heading_in_the_middle_of_a_paragraph() {
        let doc = parse_text(b"as we saw in\nChapter 1").unwrap();
        assert_eq!(doc.blocks, [paragraph("as we saw in Chapter 1")]);
    }
}
