/// Estimates token count conservatively for OpenAI-style BPE models (~4 UTF-8 bytes or word pieces).
/// Explicitly documented as an estimate when no model-exact tokenizer is bundled.
pub fn estimate_tokens(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }
    let words = text.split_whitespace().count();
    let chars = text.chars().count();
    let by_chars = chars.div_ceil(4);
    let by_words = (words * 4).div_ceil(3);
    by_chars.max(by_words).max(1)
}

/// Returns sorted byte spans `(start, end)` of whitespace-delimited units + trailing whitespace
/// within normalized UTF-8 text so chunk slicing always lands on valid char boundaries.
pub fn unit_byte_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let ch = text[i..].chars().next().unwrap();
        if ch.is_whitespace() {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        while i < bytes.len() {
            let c = text[i..].chars().next().unwrap();
            if c.is_whitespace() {
                break;
            }
            i += c.len_utf8();
        }
        spans.push((start, i));
    }
    spans
}
