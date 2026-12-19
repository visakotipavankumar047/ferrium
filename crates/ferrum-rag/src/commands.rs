use ferrum_types::{
    CollectionId, ConversationId, DocumentId, DocumentStatus, RequestId, SearchConfig,
};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum AppCommand {
    LoadInitialState,
    CreateCollection {
        name: String,
    },
    ImportFiles {
        request_id: RequestId,
        collection_id: CollectionId,
        paths: Vec<PathBuf>,
    },
    DeleteDocument {
        document_id: DocumentId,
        collection_id: Option<CollectionId>,
    },
    UpdateDocumentMetadata {
        document_id: DocumentId,
        collection_id: Option<CollectionId>,
        status: DocumentStatus,
        version: String,
        authority: String,
        effective_from: Option<String>,
        effective_to: Option<String>,
    },
    SearchOnly {
        request_id: RequestId,
        query: String,
        config: SearchConfig,
    },
    CompareAllModels {
        request_id: RequestId,
        query: String,
        config: SearchConfig,
    },
    Ask {
        request_id: RequestId,
        conversation_id: ConversationId,
        query: String,
        config: SearchConfig,
    },
    RebuildIndex {
        request_id: RequestId,
        build_hnsw: bool,
    },
    CreateConversation {
        collection_id: CollectionId,
        title: String,
    },
    SelectConversation {
        conversation_id: ConversationId,
    },
    ClearChatHistory,
    TestConnection {
        request_id: RequestId,
    },
    SetApiKey {
        raw_key: Option<String>,
    },
    UpdateConfig {
        config: Box<ferrum_types::AppConfig>,
    },
    Cancel {
        request_id: RequestId,
    },
}
