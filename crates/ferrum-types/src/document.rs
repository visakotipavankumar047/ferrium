use crate::{CollectionId, DocumentId, GenerationId, JobId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub id: CollectionId,
    pub name: String,
    pub corpus_revision: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentStatus {
    Current,
    Archive,
    Draft,
    Unknown,
}

impl DocumentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Archive => "archive",
            Self::Draft => "draft",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "current" => Self::Current,
            "archive" => Self::Archive,
            "draft" => Self::Draft,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub id: DocumentId,
    pub collection_id: CollectionId,
    pub display_name: String,
    pub original_path: String,
    pub sha256: String,
    pub file_bytes: u64,
    pub status: DocumentStatus,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
    pub version: String,
    pub authority: String,
    pub active_generation_id: Option<GenerationId>,
    pub active_state: Option<GenerationState>,
    pub page_count: usize,
    pub chunk_count: usize,
    pub warning_count: usize,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GenerationState {
    Queued,
    Validating,
    Parsing,
    Chunking,
    Embedding,
    Staging,
    Committing,
    Ready,
    ReadyWithWarnings,
    NeedsOcr,
    Failed,
    Cancelled,
}

impl GenerationState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Validating => "validating",
            Self::Parsing => "parsing",
            Self::Chunking => "chunking",
            Self::Embedding => "embedding",
            Self::Staging => "staging",
            Self::Committing => "committing",
            Self::Ready => "ready",
            Self::ReadyWithWarnings => "ready_with_warnings",
            Self::NeedsOcr => "needs_ocr",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "validating" => Self::Validating,
            "parsing" => Self::Parsing,
            "chunking" => Self::Chunking,
            "embedding" => Self::Embedding,
            "staging" => Self::Staging,
            "committing" => Self::Committing,
            "ready" => Self::Ready,
            "ready_with_warnings" => Self::ReadyWithWarnings,
            "needs_ocr" => Self::NeedsOcr,
            "cancelled" => Self::Cancelled,
            _ => Self::Failed,
        }
    }

    pub fn is_searchable(&self) -> bool {
        matches!(self, Self::Ready | Self::ReadyWithWarnings)
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Ready | Self::ReadyWithWarnings | Self::NeedsOcr | Self::Failed | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generation {
    pub id: GenerationId,
    pub document_id: DocumentId,
    pub config_hash: String,
    pub embedding_spec_id: crate::SpecId,
    pub state: GenerationState,
    pub created_at: String,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtractionStatus {
    Extracted,
    ImageOnly,
    Empty,
}

impl ExtractionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Extracted => "extracted",
            Self::ImageOnly => "image_only",
            Self::Empty => "empty",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "extracted" => Self::Extracted,
            "image_only" => Self::ImageOnly,
            _ => Self::Empty,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageExtraction {
    pub page_number: u32,
    pub normalized_text: String,
    pub status: ExtractionStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: JobId,
    pub document_id: DocumentId,
    pub generation_id: GenerationId,
    pub stage: GenerationState,
    pub progress: f32,
    pub attempt: u32,
    pub warnings: Vec<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
