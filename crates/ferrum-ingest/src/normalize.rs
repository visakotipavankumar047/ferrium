use unicode_normalization::UnicodeNormalization;

/// Normalizes text to Unicode NFC, normalizing CRLF to LF and stripping disallowed control characters
/// while preserving newlines, tabs, accents, punctuation, code identifiers, and mathematical symbols.
pub fn normalize_text(raw: &str) -> String {
    let lf = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(lf.len());
    for ch in lf.nfc() {
        if ch == '\0' {
            continue;
        }
        if ch.is_control() && ch != '\n' && ch != '\t' {
            continue;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_nfd_and_strips_nul() {
        let nfd = "cafe\u{0301}\0\r\nline2";
        assert_eq!(normalize_text(nfd), "caf\u{00e9}\nline2");
    }
}
