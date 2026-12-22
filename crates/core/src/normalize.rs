use unicode_normalization::UnicodeNormalization;

use crate::error::IngestError;

const SOFT_HYPHEN: char = '\u{AD}';

/// Decodes a text file. Old text files are rarely labelled, so anything that isn't valid Unicode
/// is assumed to be Windows-1252, the most common legacy encoding for English.
pub fn decode_text(bytes: &[u8]) -> Result<String, IngestError> {
    if has_byte_order_mark(bytes) {
        return Ok(decode(bytes));
    }
    // DOS editors ended files with Ctrl-Z.
    let bytes = bytes.strip_suffix(b"\x1a").unwrap_or(bytes);
    if bytes.iter().any(|&byte| is_binary(byte)) {
        return Err(IngestError::Unsupported);
    }
    Ok(decode(bytes))
}

/// Decodes bytes already known to be text, such as a chapter inside an EPUB. A stray control
/// character there is no reason to refuse the whole book.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(text) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8_lossy(text).into_owned();
    }
    if let Some(text) = bytes.strip_prefix(b"\xFF\xFE") {
        return decode_utf16(text, u16::from_le_bytes);
    }
    if let Some(text) = bytes.strip_prefix(b"\xFE\xFF") {
        return decode_utf16(text, u16::from_be_bytes);
    }

    let text = String::from_utf8_lossy(bytes);
    let broken = text.matches(char::REPLACEMENT_CHARACTER).count();
    if broken == 0 {
        return text.into_owned();
    }
    // A damaged Unicode file still has mostly valid accents and quotation marks. In a Windows-1252
    // file nearly all of them are invalid.
    let accented = text.chars().filter(|c| !c.is_ascii()).count();
    if broken * 2 < accented {
        return text.replace(char::REPLACEMENT_CHARACTER, "");
    }
    bytes
        .iter()
        .map(|&byte| decode_windows_1252(byte))
        .collect()
}

fn has_byte_order_mark(bytes: &[u8]) -> bool {
    [&b"\xEF\xBB\xBF"[..], b"\xFF\xFE", b"\xFE\xFF"]
        .iter()
        .any(|mark| bytes.starts_with(mark))
}

fn decode_utf16(bytes: &[u8], to_unit: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.as_chunks().0.iter().copied().map(to_unit).collect();
    String::from_utf16_lossy(&units)
}

/// Windows-1252 matches Unicode except for these 32 places, which hold curly quotes and dashes.
fn decode_windows_1252(byte: u8) -> char {
    const FROM_0X80: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}',
        '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}',
        '\u{178}',
    ];
    match byte {
        0x80..=0x9F => FROM_0X80[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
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
            decode_text(b"\x93Hi\x94 caf\xE9 \x80\x9F").unwrap(),
            "\u{201C}Hi\u{201D} café \u{20AC}\u{178}"
        );
    }

    #[test]
    fn forgives_a_few_broken_bytes_in_unicode_text() {
        assert_eq!(
            decode_text(b"It\xE2\x80\x99s caf\xC3\xA9.\xE2\x80").unwrap(),
            "It\u{2019}s caf\u{E9}."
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
