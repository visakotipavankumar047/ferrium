use bytes::Bytes;
use ferrum_types::FerrumError;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseEvent {
    Delta(String),
    Completed {
        prompt_tokens: usize,
        completion_tokens: usize,
    },
    Failed(String),
    Ignored,
}

#[derive(Debug)]
pub struct SseFramer {
    buf: Vec<u8>,
    max_bytes: usize,
    saw_terminal: bool,
}

impl Default for SseFramer {
    fn default() -> Self {
        Self::new(2 * 1024 * 1024)
    }
}

impl SseFramer {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            buf: Vec::new(),
            max_bytes,
            saw_terminal: false,
        }
    }

    pub fn saw_terminal(&self) -> bool {
        self.saw_terminal
    }

    pub fn push_chunk(&mut self, chunk: &Bytes) -> Result<Vec<SseEvent>, FerrumError> {
        if self.buf.len().saturating_add(chunk.len()) > self.max_bytes {
            return Err(FerrumError::ProviderInvalidResponse(
                "SSE buffer limit exceeded".into(),
            ));
        }
        self.buf.extend_from_slice(chunk);

        let mut events = Vec::new();
        while let Some((event_end, sep_len)) = find_event_boundary(&self.buf) {
            let raw_block = self.buf[..event_end].to_vec();
            self.buf.drain(..event_end + sep_len);
            if let Some(ev) = self.parse_block(&raw_block)? {
                match &ev {
                    SseEvent::Completed { .. } | SseEvent::Failed(_) => {
                        self.saw_terminal = true;
                    }
                    _ => {}
                }
                events.push(ev);
            }
        }
        Ok(events)
    }

    pub fn finish(&mut self) -> Result<(), FerrumError> {
        if !self.saw_terminal {
            return Err(FerrumError::ProviderUnavailable(
                "stream ended without a terminal completion event".into(),
            ));
        }
        Ok(())
    }

    fn parse_block(&self, raw: &[u8]) -> Result<Option<SseEvent>, FerrumError> {
        let text = std::str::from_utf8(raw).map_err(|_| {
            FerrumError::ProviderInvalidResponse("invalid UTF-8 in SSE event block".into())
        })?;
        let mut data_lines = Vec::new();
        for line in text.lines() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.is_empty() || line.starts_with(':') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
            }
        }
        if data_lines.is_empty() {
            return Ok(None);
        }
        let payload = data_lines.join("\n");
        if payload.trim() == "[DONE]" {
            return Ok(Some(SseEvent::Ignored));
        }

        #[derive(Deserialize)]
        struct Envelope {
            #[serde(rename = "type")]
            kind: Option<String>,
            delta: Option<String>,
            response: Option<RespInfo>,
            error: Option<ErrInfo>,
        }
        #[derive(Deserialize)]
        struct RespInfo {
            usage: Option<UsageInfo>,
            error: Option<ErrInfo>,
        }
        #[derive(Deserialize)]
        struct UsageInfo {
            input_tokens: Option<usize>,
            output_tokens: Option<usize>,
        }
        #[derive(Deserialize)]
        struct ErrInfo {
            message: Option<String>,
        }

        let env: Envelope = serde_json::from_str(&payload).map_err(|e| {
            FerrumError::ProviderInvalidResponse(format!("malformed SSE JSON: {e}"))
        })?;
        match env.kind.as_deref() {
            Some("response.output_text.delta") => {
                Ok(env.delta.map(SseEvent::Delta))
            }
            Some("response.completed") => {
                let usage = env.response.and_then(|r| r.usage);
                Ok(Some(SseEvent::Completed {
                    prompt_tokens: usage.as_ref().and_then(|u| u.input_tokens).unwrap_or(0),
                    completion_tokens: usage.as_ref().and_then(|u| u.output_tokens).unwrap_or(0),
                }))
            }
            Some("response.failed") | Some("response.incomplete") | Some("error") => {
                let msg = env
                    .error
                    .and_then(|e| e.message)
                    .or_else(|| env.response.and_then(|r| r.error.and_then(|e| e.message)))
                    .unwrap_or_else(|| "response stream failed".to_string());
                Ok(Some(SseEvent::Failed(msg)))
            }
            _ => Ok(Some(SseEvent::Ignored)),
        }
    }
}

fn find_event_boundary(buf: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    while i + 1 < buf.len() {
        if buf[i] == b'\n' && buf[i + 1] == b'\n' {
            return Some((i, 2));
        }
        if i + 3 < buf.len()
            && buf[i] == b'\r'
            && buf[i + 1] == b'\n'
            && buf[i + 2] == b'\r'
            && buf[i + 3] == b'\n'
        {
            return Some((i, 4));
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_byte_split_multibyte_utf8_crlf_and_incomplete_eof() {
        let stream = concat!(
            "event: response.output_text.delta\r\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Caf\u{00e9} \"}\r\n\r\n",
            "data: {\"type\":\"unknown.ping\"}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":2}}}\n\n"
        );

        let mut framer = SseFramer::default();
        let mut out = String::new();
        for b in stream.as_bytes() {
            let events = framer.push_chunk(&Bytes::copy_from_slice(&[*b])).unwrap();
            for ev in events {
                if let SseEvent::Delta(d) = ev {
                    out.push_str(&d);
                }
            }
        }
        assert_eq!(out, "Café ");
        assert!(framer.finish().is_ok());

        let mut incomplete = SseFramer::default();
        incomplete
            .push_chunk(&Bytes::from_static(
                b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n\n",
            ))
            .unwrap();
        assert!(matches!(
            incomplete.finish(),
            Err(FerrumError::ProviderUnavailable(_))
        ));
    }
}
