use encoding_rs::{Encoding, WINDOWS_1252};
use unicode_normalization::UnicodeNormalization;

use crate::error::IngestError;

const SOFT_HYPHEN: char = '\u{AD}';

/// Decodes a text file. Old text files are rarely labelled, so anything that isn't valid Unicode
/// is assumed to be Windows-1252, the most common legacy encoding for English.
pub fn decode_text(bytes: &[u8]) -> Result<String, IngestError> {
    if let Some((encoding, _)) = Encoding::for_bom(bytes) {
        return Ok(encoding.decode(bytes).0.into_owned());
    }
    // DOS editors ended files with Ctrl-Z.
    let bytes = bytes.strip_suffix(b"\x1a").unwrap_or(bytes);
    if bytes.iter().any(|&byte| is_binary(byte)) {
        return Err(IngestError::Unsupported);
    }
    Ok(match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => WINDOWS_1252.decode(bytes).0.into_owned(),
    })
}

fn is_binary(byte: u8) -> bool {
    byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

/// Prepares extracted text for narration: undoes line wrapping and removes characters that
/// matter to a printer but not to a voice. Paragraphs come out separated by a blank line.
pub fn clean(text: &str) -> String {
    let text: String = simplify(text).nfc().collect();
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut ended_with_soft_hyphen = false;

    for line in text.lines() {
        let words = join_words(&line.replace(SOFT_HYPHEN, ""));
        if words.is_empty() {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
        } else if ended_with_soft_hyphen {
            current.push_str(&words);
        } else {
            append_line(&mut current, &words);
        }
        ended_with_soft_hyphen = !words.is_empty() && line.trim_end().ends_with(SOFT_HYPHEN);
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }
    paragraphs.join("\n\n")
}

/// Reduces whitespace to spaces and newlines, spells out ligatures and drops invisible characters.
fn simplify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            '\u{FB00}' => out.push_str("ff"),
            '\u{FB01}' => out.push_str("fi"),
            '\u{FB02}' => out.push_str("fl"),
            '\u{FB03}' => out.push_str("ffi"),
            '\u{FB04}' => out.push_str("ffl"),
            '\u{FB05}' | '\u{FB06}' => out.push_str("st"),
            '\u{200B}' | '\u{2060}' | '\u{FEFF}' => {}
            c if c.is_whitespace() => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn join_words(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn append_line(paragraph: &mut String, line: &str) {
    let word_before_hyphen = paragraph
        .strip_suffix('-')
        .filter(|stem| stem.ends_with(char::is_alphabetic))
        .map(last_word);

    if let Some(word) = word_before_hyphen {
        // "exam-/ple" was split by the printer. "mother-in-/law", "e-/mail" and "self-/Esteem"
        // most likely contain that hyphen anyway.
        let split_by_printer = line.starts_with(char::is_lowercase)
            && word.chars().count() >= 2
            && !word.contains('-');
        if split_by_printer {
            paragraph.pop();
        }
    } else if !paragraph.is_empty() {
        paragraph.push(' ');
    }
    paragraph.push_str(line);
}

/// The end of `text` after its last space, looking back no further than a real word could reach.
fn last_word(text: &str) -> &str {
    const LONGEST_WORD: usize = 64;
    let start = text
        .char_indices()
        .rev()
        .take(LONGEST_WORD)
        .take_while(|(_, c)| *c != ' ')
        .last()
        .map_or(text.len(), |(at, _)| at);
    &text[start..]
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn decodes_unicode_with_and_without_a_byte_order_mark() {
        assert_eq!(decode_text("café".as_bytes()).unwrap(), "café");
        assert_eq!(decode_text(b"\xEF\xBB\xBFhi").unwrap(), "hi");
        assert_eq!(decode_text(b"\xFF\xFEh\0i\0").unwrap(), "hi");
        assert_eq!(decode_text(b"\xFE\xFF\0h\0i").unwrap(), "hi");
    }

    #[test]
    fn falls_back_to_windows_1252() {
        assert_eq!(
            decode_text(b"\x93Hi\x94 caf\xE9").unwrap(),
            "\u{201C}Hi\u{201D} café"
        );
    }

    #[test]
    fn accepts_the_dos_end_of_file_marker() {
        assert_eq!(decode_text(b"The end.\r\n\x1a").unwrap(), "The end.\r\n");
    }

    #[test]
    fn refuses_binary_data() {
        assert_eq!(decode_text(b"abc\0def"), Err(IngestError::Unsupported));
    }

    #[test]
    fn rejoins_words_hyphenated_across_lines() {
        assert_eq!(clean("an exam-\nple"), "an example");
        assert_eq!(clean("an exam\u{AD}\nple"), "an example");
    }

    #[test]
    fn keeps_hyphens_that_belong_to_the_word() {
        assert_eq!(clean("self-\nEsteem"), "self-Esteem");
        assert_eq!(clean("mother-in-\nlaw"), "mother-in-law");
        assert_eq!(clean("a well-known fact"), "a well-known fact");
        assert_eq!(clean("he paused -\nthen left"), "he paused - then left");
    }

    #[test]
    fn unwraps_lines_but_keeps_paragraphs() {
        assert_eq!(clean("one\r\ntwo\n \t\n\n\nthree"), "one two\n\nthree");
    }

    #[test]
    fn simplifies_typographic_characters() {
        assert_eq!(clean("\u{FB01}nd e\u{FB03}cient"), "find efficient");
        assert_eq!(clean("a\u{A0}b \t c\u{200B}d"), "a b cd");
        assert_eq!(clean("e\u{301}"), "é");
        assert_eq!(clean("a\u{7}b"), "ab");
    }

    #[test]
    fn reduces_blank_text_to_nothing() {
        assert_eq!(clean(" \n\u{A0}\n"), "");
    }

    proptest! {
        #[test]
        fn cleaned_paragraphs_are_tidy(text in "(?s).{0,300}") {
            let cleaned = clean(&text);
            for paragraph in cleaned.split("\n\n").filter(|_| !cleaned.is_empty()) {
                prop_assert!(!paragraph.is_empty());
                prop_assert!(!paragraph.contains('\n'));
                prop_assert!(!paragraph.contains("  "));
                prop_assert_eq!(paragraph.trim(), paragraph);
            }
        }
    }
}
