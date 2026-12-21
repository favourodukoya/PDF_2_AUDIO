/// Upper bounds that keep a hostile or enormous document from exhausting the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub max_input_bytes: u64,
    /// Longest piece of text handed to a voice engine, in characters.
    pub max_sentence_chars: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 100 * 1024 * 1024,
            max_sentence_chars: 400,
        }
    }
}
