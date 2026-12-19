use crate::hash::sha256_hex;
use crate::ocr::OcrProvider;
use crate::pdf::parse_pdf;
use crate::text::parse_utf8_text;
use ferrum_types::{ExtractionStatus, FerrumError, PageExtraction};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct IngestedFile {
    pub display_name: String,
    pub sha256: String,
    pub raw_bytes: Vec<u8>,
    pub is_plain_text: bool,
    pub pages: Vec<PageExtraction>,
    pub warnings: Vec<String>,
}

pub fn load_document(
    path: &Path,
    max_file_size_mb: u64,
    max_pdf_pages: usize,
    ocr: &dyn OcrProvider,
) -> Result<IngestedFile, FerrumError> {
    let canonical = fs::canonicalize(path).map_err(|e| {
        FerrumError::Io(std::io::Error::new(
            e.kind(),
            format!("{}: {e}", path.display()),
        ))
    })?;
    let meta = fs::metadata(&canonical)?;
    if !meta.is_file() {
        return Err(FerrumError::UnsupportedFormat(
            "selected path is not a regular file".into(),
        ));
    }

    let max_bytes = max_file_size_mb.saturating_mul(1024 * 1024);
    if meta.len() > max_bytes {
        return Err(FerrumError::FileTooLarge(format!(
            "file is {} bytes, limit is {} MB",
            meta.len(),
            max_file_size_mb
        )));
    }

    let raw_bytes = fs::read(&canonical)?;
    let sha256 = sha256_hex(&raw_bytes);
    let display_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "document".to_string());

    let ext = canonical
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let is_pdf_magic = raw_bytes.starts_with(b"%PDF-");
    let is_plain_text = if is_pdf_magic || ext == "pdf" {
        if !is_pdf_magic {
            return Err(FerrumError::UnsupportedFormat(
                "file has .pdf extension without %PDF- header".into(),
            ));
        }
        false
    } else if ext == "txt" || ext == "md" {
        true
    } else {
        return Err(FerrumError::UnsupportedFormat(format!(
            "unsupported file type '.{ext}' (supported: .pdf, .txt)"
        )));
    };

    let mut pages = if is_plain_text {
        parse_utf8_text(&raw_bytes)?
    } else {
        parse_pdf(&canonical, max_pdf_pages)?
    };

    let mut warnings = Vec::new();
    let mut extracted_pages = 0usize;

    for page in &mut pages {
        if page.status == ExtractionStatus::ImageOnly {
            if let Some(ocr_text) = ocr.extract_page_text(page)?
                && !ocr_text.trim().is_empty()
            {
                page.normalized_text = crate::normalize_text(&ocr_text);
                page.status = ExtractionStatus::Extracted;
                extracted_pages += 1;
                continue;
            }
            warnings.push(format!(
                "Page {} appears to be image-only and requires OCR",
                page.page_number
            ));
        } else if page.status == ExtractionStatus::Extracted {
            extracted_pages += 1;
        } else {
            warnings.push(format!("Page {} has no extractable text", page.page_number));
        }
    }

    if extracted_pages == 0 {
        return Err(FerrumError::NeedsOcr(format!(
            "{display_name} contains zero extractable text pages"
        )));
    }

    Ok(IngestedFile {
        display_name,
        sha256,
        raw_bytes,
        is_plain_text,
        pages,
        warnings,
    })
}
