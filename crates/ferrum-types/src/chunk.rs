use serde::{Deserialize, Serialize};

/// Chunking limits and defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkConfig {
    pub target_tokens: usize,
    pub overlap_tokens: usize,
    pub max_tokens: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            target_tokens: 512,
            overlap_tokens: 64,
            max_tokens: 768,
        }
    }
}

impl ChunkConfig {
    pub fn validate(&self) -> Result<(), crate::FerrumError> {
        if self.target_tokens == 0 {
            return Err(crate::FerrumError::InvalidChunkConfig(
                "target_tokens must be > 0".into(),
            ));
        }
        if self.overlap_tokens >= self.target_tokens {
            return Err(crate::FerrumError::InvalidChunkConfig(format!(
                "overlap ({}) must be < target ({})",
                self.overlap_tokens, self.target_tokens
            )));
        }
        if self.target_tokens > self.max_tokens {
            return Err(crate::FerrumError::InvalidChunkConfig(format!(
                "target ({}) must be <= max ({})",
                self.target_tokens, self.max_tokens
            )));
        }
        Ok(())
    }
}

/// Normalized chunk of document text with provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chunk {
    pub id: crate::ChunkId,
    pub document_id: crate::DocumentId,
    pub generation_id: crate::GenerationId,
    pub page: Option<u32>,
    pub ordinal: u32,
    pub byte_start: usize,
    pub byte_end: usize,
    pub line_start: Option<u32>,
    pub line_end: Option<u32>,
    pub text: String,
    pub text_hash: String,
    pub token_count: usize,
}
