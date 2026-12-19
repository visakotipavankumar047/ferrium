use ferrum_rag::IndexSummary;
use ferrum_types::{
    AppConfig, ChatMessage, Collection, CollectionId, Conversation, ConversationId, Document,
    DocumentId, DocumentStatus, EvalCase, EvalRunSummary, GenerationState, JobId,
    ModelComparisonResult, RequestId, RetrievalTimings, SourceCitation,
};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Chat,
    Documents,
    RetrievalLab,
    Evaluation,
    Settings,
}

impl Route {
    pub const ALL: [Route; 5] = [
        Route::Chat,
        Route::Documents,
        Route::RetrievalLab,
        Route::Evaluation,
        Route::Settings,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Route::Chat => "Chat",
            Route::Documents => "Documents",
            Route::RetrievalLab => "Retrieval Lab",
            Route::Evaluation => "Evaluation",
            Route::Settings => "Settings",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self {
            Route::Chat => "Grounded Q&A with [S#] evidence",
            Route::Documents => "Corpus, generations & metadata",
            Route::RetrievalLab => "Exact KNN, HNSW, BM25 & RRF",
            Route::Evaluation => "Recall@K, MRR, nDCG & latency",
            Route::Settings => "OpenAI keys, limits & theme",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActiveJobView {
    pub request_id: RequestId,
    pub job_id: Option<JobId>,
    pub file_name: String,
    pub stage: GenerationState,
    pub progress: f32,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MetadataEditor {
    pub document_id: DocumentId,
    pub display_name: String,
    pub status: DocumentStatus,
    pub version: String,
    pub authority: String,
    pub effective_from: String,
    pub effective_to: String,
}

#[derive(Debug, Clone)]
pub struct BannerNotice {
    pub is_error: bool,
    pub message: String,
}

pub struct AppState {
    pub route: Route,
    pub inspector_open: bool,
    pub inspected_source: Option<SourceCitation>,

    pub config: AppConfig,
    pub collections: Vec<Collection>,
    pub selected_collection_id: Option<CollectionId>,
    pub new_collection_name: String,

    pub documents: Vec<Document>,
    pub doc_search_filter: String,
    pub metadata_editor: Option<MetadataEditor>,
    pub confirm_delete_doc: Option<DocumentId>,

    pub conversations: Vec<Conversation>,
    pub active_conversation_id: Option<ConversationId>,
    pub messages: Vec<ChatMessage>,
    pub chat_input: String,

    pub lab_query: String,
    pub lab_hits: Vec<SourceCitation>,
    pub lab_timings: Option<RetrievalTimings>,
    pub comparison_label: String,
    pub comparison_query: String,
    pub comparison_results: Vec<ModelComparisonResult>,

    pub eval_dataset_path: Option<PathBuf>,
    pub eval_dataset_name: String,
    pub eval_dataset_digest: String,
    pub eval_cases: Vec<EvalCase>,
    pub eval_running: bool,
    pub eval_summary: Option<EvalRunSummary>,

    pub index_summary: IndexSummary,
    pub has_api_key: bool,
    pub masked_key: Option<String>,
    pub api_key_draft: String,
    pub connection_status: Option<(bool, String)>,

    pub active_jobs: Vec<ActiveJobView>,
    pub pending_requests: HashSet<RequestId>,
    pub pending_chat_request: Option<RequestId>,
    pub pending_lab_request: Option<RequestId>,
    pub banner: Option<BannerNotice>,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            route: Route::Chat,
            inspector_open: true,
            inspected_source: None,
            config,
            collections: Vec::new(),
            selected_collection_id: None,
            new_collection_name: String::new(),
            documents: Vec::new(),
            doc_search_filter: String::new(),
            metadata_editor: None,
            confirm_delete_doc: None,
            conversations: Vec::new(),
            active_conversation_id: None,
            messages: Vec::new(),
            chat_input: String::new(),
            lab_query: String::new(),
            lab_hits: Vec::new(),
            lab_timings: None,
            comparison_label: String::new(),
            comparison_query: String::new(),
            comparison_results: Vec::new(),
            eval_dataset_path: None,
            eval_dataset_name: String::new(),
            eval_dataset_digest: String::new(),
            eval_cases: Vec::new(),
            eval_running: false,
            eval_summary: None,
            index_summary: IndexSummary::default(),
            has_api_key: false,
            masked_key: None,
            api_key_draft: String::new(),
            connection_status: None,
            active_jobs: Vec::new(),
            pending_requests: HashSet::new(),
            pending_chat_request: None,
            pending_lab_request: None,
            banner: None,
        }
    }

    pub fn active_collection(&self) -> Option<&Collection> {
        let id = self.selected_collection_id.as_ref()?;
        self.collections.iter().find(|c| &c.id == id)
    }
}
