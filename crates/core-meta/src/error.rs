use thiserror::Error;

#[derive(Debug, Error)]
pub enum MetaError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Unsupported file format: {0}")]
    UnsupportedFormat(String),

    #[error("Read-only format: tag writing is not supported for {0}")]
    ReadOnlyFormat(String),

    #[error("Corrupted or invalid media file: {0}")]
    InvalidFormat(String),

    #[error("Tag library error: {0}")]
    TagLib(String),

    #[error("File or embedded data exceeds safety limit ({0} bytes)")]
    SizeLimitExceeded(u64),

    #[error("Config error: {0}")]
    Config(String),
}

pub type Result<T> = std::result::Result<T, MetaError>;
