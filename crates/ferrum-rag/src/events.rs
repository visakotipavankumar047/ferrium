use ferrum_types::{
    ChatMessage, Collection, Conversation, Document, GenerationState, JobId, ModelComparisonResult,
    RequestId, RetrievalTimings, SourceCitation,
};

#[derive(Debug, Clone, Default)]
pub struct IndexSummary {
    pub corpus_revision: u64,
    pub total_chunks: usize,
    pub dense_dims: usize,
    pub hnsw_built: bool,
    pub hnsw_nodes: usize,
    pub bm25_docs: usize,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    InitialStateLoaded {
        collections: Vec<Collection>,
        documents: Vec<Document>,
        conversations: Vec<Conversation>,
        active_conversation_id: Option<ferrum_types::ConversationId>,
        messages: Vec<ChatMessage>,
        index_summary: IndexSummary,
        has_api_key: bool,
        masked_key: Option<String>,
    },
    CollectionsUpdated(Vec<Collection>),
    DocumentsUpdated(Vec<Document>),
    ConversationsUpdated {
        conversations: Vec<Conversation>,
        active_id: Option<ferrum_types::ConversationId>,
    },
    MessagesLoaded {
        conversation_id: ferrum_types::ConversationId,
        messages: Vec<ChatMessage>,
    },
    IndexStatsUpdated(IndexSummary),
    JobProgress {
        request_id: RequestId,
        job_id: JobId,
        file_name: String,
        stage: GenerationState,
        progress: f32,
        warnings: Vec<String>,
    },
    JobFinished {
        request_id: RequestId,
        job_id: JobId,
        file_name: String,
        state: GenerationState,
        warnings: Vec<String>,
    },
    JobFailed {
        request_id: RequestId,
        file_name: String,
        error: String,
    },
    SearchCompleted {
        request_id: RequestId,
        query: String,
        hits: Vec<SourceCitation>,
        timings: RetrievalTimings,
    },
    AllModelsCompared {
        request_id: RequestId,
        trigger_label: String,
        query: String,
        results: Vec<ModelComparisonResult>,
    },
    SearchFailed {
        request_id: RequestId,
        error: String,
    },
    AnswerCompleted {
        request_id: RequestId,
        message: ChatMessage,
    },
    AnswerFailed {
        request_id: RequestId,
        conversation_id: ferrum_types::ConversationId,
        error: String,
    },
    ConnectionTested {
        request_id: RequestId,
        ok: bool,
        message: String,
    },
    CredentialsUpdated {
        has_api_key: bool,
        masked_key: Option<String>,
    },
    Cancelled {
        request_id: RequestId,
    },
    StatusNotice {
        is_error: bool,
        message: String,
    },
}
