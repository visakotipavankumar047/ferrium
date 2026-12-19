use crate::normalize_text;
use ferrum_types::{ExtractionStatus, FerrumError, PageExtraction};

pub fn parse_utf8_text(bytes: &[u8]) -> Result<Vec<PageExtraction>, FerrumError> {
    let raw = std::str::from_utf8(bytes)
        .map_err(|_| FerrumError::UnsupportedFormat("text file is not valid UTF-8".into()))?;
    let normalized = normalize_text(raw);
    let status = if normalized.trim().is_empty() {
        ExtractionStatus::Empty
    } else {
        ExtractionStatus::Extracted
    };
    Ok(vec![PageExtraction {
        page_number: 1,
        normalized_text: normalized,
        status,
    }])
}
