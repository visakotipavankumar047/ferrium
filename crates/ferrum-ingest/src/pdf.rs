use crate::normalize_text;
use ferrum_types::{ExtractionStatus, FerrumError, PageExtraction};
use std::path::Path;

pub fn parse_pdf(path: &Path, max_pages: usize) -> Result<Vec<PageExtraction>, FerrumError> {
    let doc = lopdf::Document::load(path)
        .map_err(|e| FerrumError::PdfParseFailed(format!("{}: {e}", path.display())))?;
    let pages = doc.get_pages();
    if pages.len() > max_pages {
        return Err(FerrumError::FileTooLarge(format!(
            "PDF has {} pages, exceeds limit of {max_pages}",
            pages.len()
        )));
    }
    if pages.is_empty() {
        return Err(FerrumError::PdfParseFailed("PDF contains zero pages".into()));
    }

    let mut out = Vec::with_capacity(pages.len());
    for (page_num, page_id) in pages {
        let extracted = doc.extract_text(&[page_num]).unwrap_or_default();
        let normalized = normalize_text(&extracted);
        let status = if normalized.trim().is_empty() {
            if page_has_images(&doc, page_id) {
                ExtractionStatus::ImageOnly
            } else {
                ExtractionStatus::Empty
            }
        } else {
            ExtractionStatus::Extracted
        };
        out.push(PageExtraction {
            page_number: page_num,
            normalized_text: normalized,
            status,
        });
    }
    Ok(out)
}

fn page_has_images(doc: &lopdf::Document, page_id: lopdf::ObjectId) -> bool {
    let Ok(images) = doc.get_page_images(page_id) else {
        return false;
    };
    !images.is_empty()
}
