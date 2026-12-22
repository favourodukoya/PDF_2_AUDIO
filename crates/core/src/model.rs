use serde::Serialize;

/// Stands in for a footnote reference inside [`Block::text`]. Unicode reserves this character
/// for embedded objects, so it doesn't occur in ordinary prose.
pub const FOOTNOTE_MARK: char = '\u{FFFC}';

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Document {
    pub title: Option<String>,
    pub language: String,
    pub chapters: Vec<Chapter>,
    pub cover: Option<Cover>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cover {
    pub mime: String,
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chapter {
    pub index: u32,
    pub title: String,
    pub skip: Option<SkipReason>,
    pub sentences: Vec<Sentence>,
}

/// The unit of speech synthesis, caching and highlighting.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sentence {
    pub id: u32,
    pub text: String,
    pub kind: SentenceKind,
    pub skip: Option<SkipReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SentenceKind {
    Body,
    Dialogue,
    Footnote,
    Heading,
}

/// Why a passage is left out of the narration unless the listener asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    TableOfContents,
    References,
    Index,
    RunningHeader,
}

/// What every format parser produces, before sentences are split.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawDoc {
    pub title: Option<String>,
    pub cover: Option<Cover>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    /// Already cleaned with [`crate::normalize::clean`].
    pub text: String,
    /// Footnote bodies, one per [`FOOTNOTE_MARK`] in `text`, in the same order.
    pub footnotes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BlockKind {
    /// Opens a chapter. `title` is for navigation; the block's `text`, if any, is read aloud.
    ChapterStart {
        title: String,
        skip: Option<SkipReason>,
    },
    Heading,
    Paragraph,
}

impl Block {
    pub fn new(kind: BlockKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            footnotes: Vec::new(),
        }
    }
}
