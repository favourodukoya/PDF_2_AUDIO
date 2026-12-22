/// Upper bounds that keep a hostile or enormous document from exhausting the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub max_input_bytes: u64,
    /// Total size of everything read out of one archive.
    pub max_unpacked_bytes: u64,
    pub max_archive_entries: usize,
    /// How many times larger than its compressed form an archive entry may be.
    pub max_compression_ratio: u64,
    pub max_xml_depth: usize,
    /// Longest piece of text handed to a voice engine, in characters.
    pub max_sentence_chars: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 100 * 1024 * 1024,
            max_unpacked_bytes: 300 * 1024 * 1024,
            max_archive_entries: 5000,
            max_compression_ratio: 200,
            max_xml_depth: 128,
            max_sentence_chars: 400,
        }
    }
}
