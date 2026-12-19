use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable error codes matching PRD Section 15.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    InvalidQuery,
    UnsupportedFormat,
    FileTooLarge,
    PdfParseFailed,
    NeedsOcr,
    DuplicateDocument,
    InvalidChunkConfig,
    EmbeddingSpecMismatch,
    ProviderAuth,
    ProviderRateLimited,
    ProviderUnavailable,
    ProviderInvalidResponse,
    DbBusy,
    DbMigrationFailed,
    IndexCorrupt,
    IndexStale,
    NoEvidence,
    CitationInvalid,
    Cancelled,
    InvalidConfig,
    Io,
    Internal,
}

#[derive(Debug, Error)]
pub enum FerrumError {
    #[error("invalid query: {0}")]
    InvalidQuery(String),

    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),

    #[error("file too large: {0}")]
    FileTooLarge(String),

    #[error("PDF parse failed: {0}")]
    PdfParseFailed(String),

    #[error("document requires OCR (zero extractable text): {0}")]
    NeedsOcr(String),

    #[error("duplicate document already indexed: {0}")]
    DuplicateDocument(String),

    #[error("invalid chunk configuration: {0}")]
    InvalidChunkConfig(String),

    #[error("embedding spec mismatch: {0}")]
    EmbeddingSpecMismatch(String),

    #[error("provider authentication failed: {0}")]
    ProviderAuth(String),

    #[error("provider rate limited: {0}")]
    ProviderRateLimited(String),

    #[error("provider unavailable: {0}")]
    ProviderUnavailable(String),

    #[error("invalid provider response: {0}")]
    ProviderInvalidResponse(String),

    #[error("database busy: {0}")]
    DbBusy(String),

    #[error("database migration failed: {0}")]
    DbMigrationFailed(String),

    #[error("index corrupt: {0}")]
    IndexCorrupt(String),

    #[error("index stale: {0}")]
    IndexStale(String),

    #[error("insufficient evidence: {0}")]
    NoEvidence(String),

    #[error("citation validation failed: {0}")]
    CitationInvalid(String),

    #[error("operation cancelled")]
    Cancelled,

    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("internal error: {0}")]
    Internal(String),
}

impl FerrumError {
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidQuery(_) => ErrorCode::InvalidQuery,
            Self::UnsupportedFormat(_) => ErrorCode::UnsupportedFormat,
            Self::FileTooLarge(_) => ErrorCode::FileTooLarge,
            Self::PdfParseFailed(_) => ErrorCode::PdfParseFailed,
            Self::NeedsOcr(_) => ErrorCode::NeedsOcr,
            Self::DuplicateDocument(_) => ErrorCode::DuplicateDocument,
            Self::InvalidChunkConfig(_) => ErrorCode::InvalidChunkConfig,
            Self::EmbeddingSpecMismatch(_) => ErrorCode::EmbeddingSpecMismatch,
            Self::ProviderAuth(_) => ErrorCode::ProviderAuth,
            Self::ProviderRateLimited(_) => ErrorCode::ProviderRateLimited,
            Self::ProviderUnavailable(_) => ErrorCode::ProviderUnavailable,
            Self::ProviderInvalidResponse(_) => ErrorCode::ProviderInvalidResponse,
            Self::DbBusy(_) => ErrorCode::DbBusy,
            Self::DbMigrationFailed(_) => ErrorCode::DbMigrationFailed,
            Self::IndexCorrupt(_) => ErrorCode::IndexCorrupt,
            Self::IndexStale(_) => ErrorCode::IndexStale,
            Self::NoEvidence(_) => ErrorCode::NoEvidence,
            Self::CitationInvalid(_) => ErrorCode::CitationInvalid,
            Self::Cancelled => ErrorCode::Cancelled,
            Self::InvalidConfig(_) => ErrorCode::InvalidConfig,
            Self::Io(_) => ErrorCode::Io,
            Self::Internal(_) => ErrorCode::Internal,
        }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::ProviderRateLimited(_) | Self::ProviderUnavailable(_) | Self::DbBusy(_)
        )
    }

    pub fn user_message(&self) -> String {
        self.to_string()
    }
}
