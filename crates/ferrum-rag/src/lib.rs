//! RAG coordinator: ingestion pipeline, retrieval orchestration, citation validation, and async worker.

mod citations;
mod commands;
mod context;
mod events;
mod ingestion;
mod prompt;
mod retrieval;
mod worker;

pub use citations::validate_citations;
pub use commands::AppCommand;
pub use context::build_context_sources;
pub use events::{AppEvent, IndexSummary};
pub use prompt::build_prompt;
pub use retrieval::run_all_models;
pub use worker::{CoordinatorHandle, spawn_coordinator};
