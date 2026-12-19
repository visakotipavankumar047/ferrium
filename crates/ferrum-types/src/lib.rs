//! Core domain types, identifiers, configuration, and typed errors for Ferrum.

mod answer;
mod chunk;
mod config;
mod document;
mod embedding;
mod error;
mod ids;
mod search;

pub use answer::{
    AnswerStatus, ChatMessage, ChatRole, Conversation, EvalCase, EvalCaseResult, EvalMetrics,
    EvalRunSummary, RetrievalRunRecord, SourceCitation, UsageMetrics,
};
pub use chunk::{Chunk, ChunkConfig};
pub use config::AppConfig;
pub use document::{
    Collection, Document, DocumentStatus, ExtractionStatus, Generation, GenerationState, JobRecord,
    PageExtraction,
};
pub use embedding::EmbeddingSpec;
pub use error::{ErrorCode, FerrumError};
pub use ids::{
    ChunkId, CollectionId, ConversationId, DocumentId, EvalRunId, GenerationId, JobId, MessageId,
    RequestId, RunId, SpecId,
};
pub use search::{ModelComparisonResult, RankedHit, RetrievalTimings, SearchConfig, SearchMethod};
