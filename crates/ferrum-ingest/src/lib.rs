//! Document loading, PDF/TXT parsing, Unicode normalization, and page-aware chunking.

mod chunker;
mod hash;
mod loader;
mod normalize;
mod ocr;
mod pdf;
mod text;
mod tokenizer;

pub use chunker::chunk_pages;
pub use hash::sha256_hex;
pub use loader::{IngestedFile, load_document};
pub use normalize::normalize_text;
pub use ocr::{DisabledOcrProvider, OcrProvider};
pub use tokenizer::estimate_tokens;
