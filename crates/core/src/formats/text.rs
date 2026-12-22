use crate::{
    error::IngestError,
    model::{Block, BlockKind, RawDoc},
    normalize::{clean, decode_text},
};

const MAX_HEADING_CHARS: usize = 80;

const NUMBER_WORDS: &[&str] = &[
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
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
];

/// Reads a plain text file. Blank lines separate paragraphs, and lines like "Chapter 4" at the start
/// of one open a chapter.
pub fn parse_text(bytes: &[u8]) -> Result<RawDoc, IngestError> {
    let text = decode_text(bytes)?
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let text = remove_transcription_marks(&text);
    let mut blocks = Vec::new();
    let mut pending = String::new();
    let mut at_start = true;
    let every_line_is_a_paragraph = has_one_paragraph_per_line(&text);

    for line in text.lines() {
        if at_start && is_chapter_heading(line.trim()) {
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
            if every_line_is_a_paragraph {
                pending.push('\n');
            }
            at_start = every_line_is_a_paragraph || line.trim().is_empty();
        }
    }
    push_paragraphs(&mut blocks, &pending);

    Ok(RawDoc {
        blocks,
        ..RawDoc::default()
    })
}

/// Removes the marks Project Gutenberg uses for things plain text can't show: "[Illustration: a
/// cat]" and "_italics_".
fn remove_transcription_marks(text: &str) -> String {
    const PICTURE: &str = "[Illustration";
    const LONGEST_CAPTION: usize = 1000;

    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(PICTURE) {
        let (before, picture) = rest.split_at(start);
        out.push_str(before);
        let end = picture
            .char_indices()
            .take(LONGEST_CAPTION)
            .find(|&(_, c)| c == ']');
        rest = match end {
            Some((end, _)) => &picture[end + 1..],
            None => {
                out.push_str(PICTURE);
                &picture[PICTURE.len()..]
            }
        };
    }
    out.push_str(rest);

    let mut previous = ' ';
    let mut chars = out.chars().peekable();
    let mut text = String::with_capacity(out.len());
    while let Some(c) = chars.next() {
        let is_inside_word =
            previous.is_alphanumeric() && chars.peek().is_some_and(|next| next.is_alphanumeric());
        if c != '_' || is_inside_word {
            text.push(c);
        }
        previous = c;
    }
    text
}

/// Recognizes files without blank lines where each line is a whole paragraph, as opposed to text
/// wrapped at a fixed width. Paragraphs end like sentences, wrapped lines rarely do.
fn has_one_paragraph_per_line(text: &str) -> bool {
    let mut lines = 0;
    let mut finished = 0;
    for line in text.trim().lines().map(str::trim) {
        if line.is_empty() {
            return false;
        }
        if !is_chapter_heading(line) {
            lines += 1;
            let end = line.trim_end_matches(['"', '\'', ')', '\u{201D}', '\u{2019}']);
            finished += usize::from(end.ends_with(['.', '!', '?', ':', '\u{2026}']));
        }
    }
    lines > 1 && finished * 2 >= lines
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
            || word
                .split('-')
                .all(|part| NUMBER_WORDS.iter().any(|n| part.eq_ignore_ascii_case(n))))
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
    fn recognizes_chapter_numbers_past_twenty() {
        for heading in [
            "Chapter Twenty-One",
            "CHAPTER THIRTY",
            "Chapter Forty Two",
            "Chapter One Hundred",
        ] {
            let doc = parse_text(heading.as_bytes()).unwrap();
            assert_eq!(doc.blocks, [chapter(heading)], "{heading}");
        }
    }

    #[test]
    fn recognizes_a_chapter_right_under_its_part() {
        let doc = parse_text(b"PART ONE\nCHAPTER ONE\n\nHi.").unwrap();
        assert_eq!(
            doc.blocks,
            [
                chapter("PART ONE"),
                chapter("CHAPTER ONE"),
                paragraph("Hi.")
            ]
        );
    }

    /// Word exports plain text this way.
    #[test]
    fn reads_files_with_one_paragraph_per_line() {
        let doc =
            parse_text(b"Chapter 1\r\nIt rained.\r\nWe left.\r\nChapter 2\r\nIt stopped.").unwrap();
        assert_eq!(
            doc.blocks,
            [
                chapter("Chapter 1"),
                paragraph("It rained."),
                paragraph("We left."),
                chapter("Chapter 2"),
                paragraph("It stopped."),
            ]
        );
    }

    /// Project Gutenberg marks pictures and italics this way.
    #[test]
    fn removes_transcription_marks() {
        let doc = parse_text(
            "[Illustration]\n\nA _very_ good snake_case [note].\n\n[Illustration:\n\n _Reading._ ]\n\n[Illustration: B"
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(
            doc.blocks,
            [
                paragraph("A very good snake_case [note]."),
                paragraph("[Illustration: B")
            ]
        );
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
