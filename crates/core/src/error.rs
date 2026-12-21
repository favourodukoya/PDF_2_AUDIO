use thiserror::Error;

/// Why a document could not be turned into something speakable.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IngestError {
    #[error("this file type is not supported")]
    Unsupported,
    #[error("the file is larger than {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("the file is damaged: {0}")]
    Malformed(String),
    #[error("the document contains no readable text")]
    NoText,
}
