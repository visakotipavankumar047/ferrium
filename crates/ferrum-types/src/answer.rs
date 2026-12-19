use crate::{
    ChunkId, CollectionId, ConversationId, DocumentId, EvalRunId, MessageId, RequestId,
    RetrievalTimings, RunId, SearchMethod,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnswerStatus {
    Grounded,
    InsufficientEvidence,
    Unverified,
    Cancelled,
    Failed,
}

impl AnswerStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Grounded => "grounded",
            Self::InsufficientEvidence => "insufficient_evidence",
            Self::Unverified => "unverified",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "grounded" => Self::Grounded,
            "insufficient_evidence" => Self::InsufficientEvidence,
            "unverified" => Self::Unverified,
            "cancelled" => Self::Cancelled,
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceCitation {
    pub source_id: String,
    pub chunk_id: ChunkId,
    pub document_id: DocumentId,
    pub document_title: String,
    pub original_path: String,
    pub page: Option<u32>,
    pub line_start: Option<u32>,
    pub line_end: Option<u32>,
    pub version: String,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
    pub excerpt: String,
    pub neighbor_excerpt: Option<String>,
    pub score: f32,
    pub dense_rank: Option<usize>,
    pub sparse_rank: Option<usize>,
    pub method: SearchMethod,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: ConversationId,
    pub collection_id: CollectionId,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatRole {
    User,
    Assistant,
}

impl ChatRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "user" => Self::User,
            _ => Self::Assistant,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageMetrics {
    pub estimated_input_tokens: usize,
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub embedding_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: MessageId,
    pub conversation_id: ConversationId,
    pub role: ChatRole,
    pub body: String,
    pub status: AnswerStatus,
    pub citations: Vec<SourceCitation>,
    pub timings: Option<RetrievalTimings>,
    pub usage: Option<UsageMetrics>,
    pub method: Option<SearchMethod>,
    pub request_id: Option<RequestId>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalRunRecord {
    pub id: RunId,
    pub message_id: Option<MessageId>,
    pub collection_id: CollectionId,
    pub corpus_revision: u64,
    pub query: String,
    pub method: SearchMethod,
    pub timings: RetrievalTimings,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalCase {
    pub case_id: String,
    pub question: String,
    pub expected_doc: String,
    pub expected_page: Option<u32>,
    pub expected_answer: String,
    pub is_negative: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalCaseResult {
    pub case_id: String,
    pub question: String,
    pub is_negative: bool,
    pub recall_at_k: f64,
    pub precision_at_k: f64,
    pub mrr: f64,
    pub ndcg_at_k: f64,
    pub ann_recall_at_k: Option<f64>,
    pub latency_ms: f64,
    pub answer_status: Option<AnswerStatus>,
    pub passed: bool,
    pub top_hit_summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalMetrics {
    pub positive_count: usize,
    pub negative_count: usize,
    pub recall_at_k: f64,
    pub precision_at_k: f64,
    pub mrr: f64,
    pub ndcg_at_k: f64,
    pub ann_recall_at_k: Option<f64>,
    pub abstention_accuracy: Option<f64>,
    pub p50_ms: f64,
    pub p95_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalRunSummary {
    pub id: EvalRunId,
    pub dataset_name: String,
    pub dataset_digest: String,
    pub method: SearchMethod,
    pub top_k: usize,
    pub metrics: EvalMetrics,
    pub cases: Vec<EvalCaseResult>,
    pub created_at: String,
}
