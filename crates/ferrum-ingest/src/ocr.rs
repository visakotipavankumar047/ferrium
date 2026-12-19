use ferrum_types::{FerrumError, PageExtraction};

/// Explicit OCR adapter boundary (P2 hook; P0/P1 marks image-only pages with NeedsOCR warning).
pub trait OcrProvider: Send + Sync {
    fn extract_page_text(&self, _page: &PageExtraction) -> Result<Option<String>, FerrumError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DisabledOcrProvider;

impl OcrProvider for DisabledOcrProvider {
    fn extract_page_text(&self, _page: &PageExtraction) -> Result<Option<String>, FerrumError> {
        Ok(None)
    }
}
