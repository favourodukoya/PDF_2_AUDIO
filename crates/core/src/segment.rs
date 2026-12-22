use std::ops::Range;

use crate::model::{FOOTNOTE_MARK, SentenceKind};

/// Abbreviations that are always followed by more of the same sentence.
const NEVER_LAST: &[&str] = &[
    "dr", "mr", "mrs", "ms", "prof", "rev", "gen", "sen", "rep", "capt", "lt", "col", "sgt", "st",
    "hon", "mt", "gov", "maj", "cmdr", "adm", "brig", "cpl", "pvt", "supt", "fr", "mme", "mlle",
    "e.g", "i.e", "cf", "viz", "vs", "messrs",
];

/// Abbreviations that belong to the number after them, as in "Fig. 3". Without a number they are
/// ordinary words: "I said no."
const BEFORE_NUMBER: &[&str] = &[
    "no", "nos", "fig", "figs", "vol", "p", "pp", "ch", "sec", "eq", "jan", "feb", "mar", "apr",
    "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec", "mon", "tue", "tues", "wed", "thu",
    "thurs", "fri", "sat", "sun", "approx",
];

/// Abbreviations that may or may not end a sentence.
const SOMETIMES_LAST: &[&str] = &["jr", "sr", "inc", "ltd", "corp", "co", "al", "etc"];

/// Words that show a new sentence has begun after an acronym: "the U.S. He" but not "the U.S. Army".
const SENTENCE_OPENERS: &[&str] = &[
    "a", "after", "all", "an", "and", "as", "at", "but", "for", "he", "her", "his", "i", "if",
    "in", "it", "its", "my", "on", "she", "so", "that", "the", "their", "then", "there", "these",
    "they", "this", "we", "when", "you",
];

/// A run of text spoken in one voice.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub kind: SentenceKind,
}

/// Splits a paragraph into sentences of at most `max_chars` characters. Longer sentences are
/// broken where a reader would pause.
pub fn sentences(paragraph: &str, max_chars: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut chars = paragraph.char_indices().peekable();

    while let Some((at, c)) = chars.next() {
        if !is_terminator(c) {
            continue;
        }
        let mut end = at + c.len_utf8();
        while let Some((_, c)) = chars.next_if(|&(_, c)| is_terminator(c)) {
            end += c.len_utf8();
        }
        // Many books print an ellipsis as ". . ."
        while is_spaced_dot(&paragraph[end..]) {
            chars.nth(1);
            end += " .".len();
        }
        let terminators = &paragraph[at..end];
        while let Some((_, c)) = chars.next_if(|&(_, c)| is_closer(c)) {
            end += c.len_utf8();
        }
        if ends_sentence(&paragraph[start..at], terminators, &paragraph[end..]) {
            pieces.extend(break_up(&paragraph[start..end], max_chars));
            start = end;
        }
    }
    pieces.extend(break_up(&paragraph[start..], max_chars));
    pieces
}

fn is_spaced_dot(text: &str) -> bool {
    text.strip_prefix(" .")
        .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
}

fn is_terminator(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '\u{2026}')
}

fn is_closer(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | ')' | ']' | '\u{201D}' | '\u{2019}' | FOOTNOTE_MARK
    )
}

fn is_opener(c: char) -> bool {
    matches!(c, '"' | '\'' | '(' | '[' | '\u{201C}' | '\u{2018}')
}

/// Decides whether punctuation between `before` and `after` ends the sentence.
fn ends_sentence(before: &str, terminators: &str, after: &str) -> bool {
    // Checked before looking for the next word: in text without spaces, that word is the whole
    // rest of the file.
    if !after.is_empty() && !after.starts_with(char::is_whitespace) {
        return false;
    }
    let Some(next) = after.split_whitespace().next() else {
        return true;
    };
    let next = next.trim_start_matches(is_opener);
    if next.starts_with(char::is_lowercase) {
        return false;
    }
    if terminators != "." {
        return true;
    }

    let word = before
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or_default()
        .trim_start_matches(is_opener);
    let lower = word.to_lowercase();

    if NEVER_LAST.contains(&lower.as_str()) || is_initial(word) {
        return false;
    }
    if BEFORE_NUMBER.contains(&lower.as_str()) {
        let next = next.trim_start_matches(['$', '\u{A3}', '\u{20AC}']);
        return !next.starts_with(char::is_numeric) && !is_roman_numeral(next);
    }
    let is_first_word = before.trim().len() == word.len();
    if is_first_word && is_list_number(word) {
        return false;
    }
    let is_undecided = SOMETIMES_LAST.contains(&lower.as_str())
        || (is_acronym(word) && !matches!(lower.as_str(), "a.m" | "p.m"));
    if is_undecided {
        let next = next.trim_end_matches(|c: char| !c.is_alphanumeric());
        return SENTENCE_OPENERS.contains(&next.to_lowercase().as_str());
    }
    true
}

/// Leaves out "I", which is far more often the pronoun: "I said no. I left."
fn is_roman_numeral(word: &str) -> bool {
    let word = word.trim_end_matches(|c: char| !c.is_alphanumeric());
    word != "I" && !word.is_empty() && word.chars().all(|c| "IVXLC".contains(c))
}

/// A person's initial, as in "J. Smith". A lone "I" is far more often the pronoun.
fn is_initial(word: &str) -> bool {
    let mut chars = word.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if c.is_uppercase() && c != 'I')
}

fn is_list_number(word: &str) -> bool {
    word == "I" || (word.len() <= 3 && word.chars().all(|c| c.is_ascii_digit()))
}

/// Dotted abbreviations such as "U.S" and "Ph.D", without their final dot.
fn is_acronym(word: &str) -> bool {
    word.contains('.')
        && word.split('.').all(|part| {
            matches!(part.len(), 1 | 2) && part.chars().all(|c| c.is_ascii_alphabetic())
        })
}

/// Cuts text into pieces of at most `max_chars`, at a pause if there is one, otherwise between
/// words. Only a single word longer than the limit is cut in the middle.
pub(crate) fn break_up(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut pieces = Vec::new();
    let mut rest = text.trim();

    while let Some((limit, next)) = rest.char_indices().nth(max_chars) {
        // One character past the limit, because a space there means the full length fits.
        let reachable = &rest[..limit + next.len_utf8()];
        let mut spaces = reachable
            .char_indices()
            .rev()
            .filter(|(_, c)| c.is_whitespace())
            .map(|(at, _)| at);
        let last_space = spaces.clone().next();
        // A pause near the start would leave a fragment that sounds choppy.
        let pause = spaces.find(|&at| at > limit / 3 && rest[..at].ends_with(is_pause));
        let cut = pause.or(last_space).unwrap_or(limit);

        pieces.push(rest[..cut].trim_end().to_owned());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        pieces.push(rest.to_owned());
    }
    pieces
}

fn is_pause(c: char) -> bool {
    matches!(c, ',' | ';' | ':' | '\u{2013}' | '\u{2014}')
}

/// Separates speech from narration, so each can have its own voice.
///
/// Quotation marks also surround titles and "scare quotes". Those stay in the narration: speech
/// is recognized by the punctuation that English puts before the closing mark.
pub fn split_dialogue(paragraph: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut push = |range: Range<usize>, kind| {
        let text = paragraph[range].trim();
        if !text.is_empty() {
            spans.push(Span {
                text: text.to_owned(),
                kind,
            });
        }
    };

    let mut narrated_to = 0;
    for speech in find_speech(paragraph).unwrap_or_default() {
        push(narrated_to..speech.start, SentenceKind::Body);
        push(speech.clone(), SentenceKind::Dialogue);
        narrated_to = speech.end;
    }
    push(narrated_to..paragraph.len(), SentenceKind::Body);
    spans
}

/// Returns `None` when the quotation marks don't pair up, since guessing would swap the voices.
fn find_speech(paragraph: &str) -> Option<Vec<Range<usize>>> {
    let mut speech = Vec::new();
    let mut open: Option<(usize, char)> = None;
    let mut chars = paragraph.char_indices().peekable();

    while let Some((at, c)) = chars.next() {
        match (c, open) {
            ('"' | '\u{201C}', None) => open = Some((at, c)),
            ('"', Some((start, '"'))) | ('\u{201D}', Some((start, '\u{201C}'))) => {
                let is_speech = paragraph[start..at]
                    .trim_end_matches(|c: char| c == FOOTNOTE_MARK || c.is_whitespace())
                    .ends_with(['.', ',', '!', '?', '\u{2026}', '\u{2014}', '-']);
                let mut end = at + c.len_utf8();
                while let Some((_, mark)) = chars.next_if(|&(_, c)| c == FOOTNOTE_MARK) {
                    end += mark.len_utf8();
                }
                if is_speech {
                    speech.push(start..end);
                }
                open = None;
            }
            ('"' | '\u{201C}' | '\u{201D}', _) => return None,
            _ => {}
        }
    }
    match open {
        // Speech that spans paragraphs is only closed in the last one.
        Some((start, '\u{201C}')) => speech.push(start..paragraph.len()),
        Some(_) => return None,
        None => {}
    }
    Some(speech)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SentenceKind::{Body, Dialogue};
    use proptest::prelude::*;

    fn split(text: &str) -> Vec<String> {
        sentences(text, 400)
    }

    fn spans(text: &str) -> Vec<(SentenceKind, String)> {
        split_dialogue(text)
            .into_iter()
            .map(|s| (s.kind, s.text))
            .collect()
    }

    fn without_whitespace(text: &str) -> String {
        text.chars().filter(|c| !c.is_whitespace()).collect()
    }

    #[test]
    fn splits_at_sentence_ends() {
        assert_eq!(
            split("One. Two! Three? Four"),
            ["One.", "Two!", "Three?", "Four"]
        );
        assert_eq!(
            split("He said \"Stop.\" Then he ran."),
            ["He said \"Stop.\"", "Then he ran."]
        );
        assert_eq!(
            split("(It was late.) We left."),
            ["(It was late.)", "We left."]
        );
    }

    #[test]
    fn does_not_split_inside_a_sentence() {
        for text in [
            "Dr. Smith met Mrs. Jones.",
            "It costs 3.50 today.",
            "See e.g. the appendix, i.e. the last part.",
            "J. K. Rowling wrote it.",
            "Wait... what?",
            "\"What?\" he asked.",
            "The U.S. Army left.",
            "See Fig. 3 and No. 7.",
            "1. Introduction",
            "Visit example.com today.",
            "It cost approx. $1,200 on Mon. 3 May.",
            "They climbed Mt. Everest with Mme. Curie.",
            "Smith et al. (2020) and Acme Inc. Holdings agree.",
            "See Ch. IV. and Vol. II for more.",
            "I thought . . . maybe we could go.",
        ] {
            assert_eq!(split(text), [text]);
        }
    }

    #[test]
    fn splits_after_an_abbreviation_that_ends_a_sentence() {
        assert_eq!(
            split("Dr. Smith arrived at 3.30 p.m. on Jan. 5. He left."),
            ["Dr. Smith arrived at 3.30 p.m. on Jan. 5.", "He left."]
        );
        assert_eq!(
            split("We met at 5 p.m. It rained."),
            ["We met at 5 p.m.", "It rained."]
        );
        assert_eq!(
            split("He moved to the U.S. He liked it."),
            ["He moved to the U.S.", "He liked it."]
        );
        assert_eq!(split("I said no. He left."), ["I said no.", "He left."]);
        assert_eq!(
            split("The report\u{2026} It was long."),
            ["The report\u{2026}", "It was long."]
        );
    }

    #[test]
    fn splits_after_suffixes_and_spaced_ellipses_that_end_a_sentence() {
        assert_eq!(
            split("I met Smith Jr. He left . . . Then I said no. I left."),
            [
                "I met Smith Jr.",
                "He left . . .",
                "Then I said no.",
                "I left."
            ]
        );
    }

    #[test]
    fn keeps_a_footnote_mark_with_its_sentence() {
        assert_eq!(split("One.\u{FFFC} Two."), ["One.\u{FFFC}", "Two."]);
    }

    #[test]
    fn breaks_long_sentences_at_pauses() {
        let text = "some words here, ".repeat(90);
        let pieces = split(&text);
        assert!(pieces.len() > 3);
        assert!(
            pieces
                .iter()
                .all(|p| p.chars().count() <= 400 && p.ends_with(','))
        );
    }

    #[test]
    fn breaks_long_sentences_between_words_when_there_is_no_pause() {
        let pieces = split(&"word ".repeat(300));
        assert!(pieces.iter().all(|p| p.chars().count() <= 400));
        assert!(pieces.iter().all(|p| p.split(' ').all(|w| w == "word")));
    }

    #[test]
    fn recognizes_dialogue() {
        assert_eq!(
            spans("\u{201C}Stop. Go home,\u{201D} she said."),
            [
                (Dialogue, "\u{201C}Stop. Go home,\u{201D}".into()),
                (Body, "she said.".into())
            ]
        );
        assert_eq!(
            spans("He asked, \"Why?\" and left."),
            [
                (Body, "He asked,".into()),
                (Dialogue, "\"Why?\"".into()),
                (Body, "and left.".into())
            ]
        );
    }

    #[test]
    fn treats_quoted_terms_as_narration() {
        for text in [
            "The so-called \"expert\" left.",
            "He read \u{201C}Dune\u{201D} twice.",
        ] {
            assert_eq!(spans(text), [(Body, text.to_owned())]);
        }
    }

    #[test]
    fn continues_dialogue_that_runs_into_the_next_paragraph() {
        let text = "\u{201C}I was born by the sea.";
        assert_eq!(spans(text), [(Dialogue, text.to_owned())]);
    }

    #[test]
    fn treats_unbalanced_straight_quotes_as_narration() {
        let text = "A 5\" pipe. \"Yes.\"";
        assert_eq!(spans(text), [(Body, text.to_owned())]);
    }

    #[test]
    fn keeps_a_footnote_mark_with_its_quote() {
        assert_eq!(
            spans("\"Yes.\"\u{FFFC} He left."),
            [
                (Dialogue, "\"Yes.\"\u{FFFC}".into()),
                (Body, "He left.".into())
            ]
        );
    }

    proptest! {
        #[test]
        fn sentences_lose_nothing_and_respect_the_limit(
            text in "[a-zA-Z0-9 .,;!?\"'\u{201C}\u{201D}\u{2026}\u{2014}é漢\u{FFFC}\\n-]{0,400}",
            max in 1usize..60,
        ) {
            let pieces = sentences(&text, max);
            prop_assert!(pieces.iter().all(|p| !p.is_empty() && p.chars().count() <= max));
            prop_assert_eq!(without_whitespace(&pieces.concat()), without_whitespace(&text));
        }

        #[test]
        fn dialogue_spans_lose_nothing(text in "[a-c .,!\"\u{201C}\u{201D}\u{FFFC}]{0,80}") {
            let joined: String = split_dialogue(&text).into_iter().map(|s| s.text).collect();
            prop_assert_eq!(without_whitespace(&joined), without_whitespace(&text));
        }
    }
}
