use thiserror::Error;

/// Why a document could not be turned into something speakable.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IngestError {
    #[error("this file type is not supported")]
    Unsupported,
    #[error("the file is larger than {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("the file unpacks to far more data than a real book would")]
    ZipBomb,
    #[error("the file is copy-protected")]
    Protected,
    #[error("the file is damaged: {0}")]
    Malformed(String),
    #[error("the document contains no readable text")]
    NoText,
}

impl IngestError {
    /// Names the problem for the interface, which has its own wording. Never change an existing
    /// code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::TooLarge { .. } => "too_large",
            Self::ZipBomb => "zip_bomb",
            Self::Protected => "protected",
            Self::Malformed(_) => "malformed",
            Self::NoText => "no_text",
        }
    }
}
