//! OpenAI Embeddings and Responses API adapter, SSE parser, bounded retries, and mock fake.

mod client;
mod embeddings;
mod responses;
mod retry;
mod secret;
mod sse;

pub use client::{
    GenerationRequest, GenerationResponse, LlmProvider, MockProvider, OpenAiClient,
};
pub use secret::ApiKey;
pub use sse::{SseEvent, SseFramer};
