//! Incremental Server-Sent Events (SSE / `text/event-stream`) parser.

/// A single parsed Server-Sent Event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SseEvent {
    pub index: usize,
    pub elapsed_ms: u128,
    pub event_type: String,
    pub id: Option<String>,
    pub data: String,
    pub retry: Option<u64>,
}

/// Returns true if the given `Content-Type` header value represents an SSE stream.
pub fn is_sse_content_type(content_type: Option<&str>) -> bool {
    content_type
        .map(|ct| {
            ct.split(';')
                .next()
                .unwrap_or(ct)
                .trim()
                .eq_ignore_ascii_case("text/event-stream")
        })
        .unwrap_or(false)
}

const MAX_SSE_BUFFER_BYTES: usize = 1024 * 1024;
const MAX_SSE_EVENT_BYTES: usize = 2 * 1024 * 1024;

/// Incremental WHATWG-compliant `text/event-stream` parser.
#[derive(Default)]
pub struct SseParser {
    byte_buffer: Vec<u8>,
    event_type: Option<String>,
    data_lines: Vec<String>,
    data_bytes: usize,
    last_event_id: Option<String>,
    retry: Option<u64>,
    event_count: usize,
    bom_checked: bool,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a raw byte chunk from the HTTP stream and return any completed SSE events.
    pub fn feed(&mut self, chunk: &[u8], elapsed_ms: u128) -> Vec<SseEvent> {
        let available = MAX_SSE_BUFFER_BYTES.saturating_sub(self.byte_buffer.len());
        let take = available.min(chunk.len());
        self.byte_buffer.extend_from_slice(&chunk[..take]);

        // Strip UTF-8 BOM at the very start of the stream if present.
        if !self.bom_checked && self.byte_buffer.len() >= 3 {
            self.bom_checked = true;
            if self.byte_buffer.starts_with(&[0xEF, 0xBB, 0xBF]) {
                self.byte_buffer.drain(..3);
            }
        }

        let mut events = Vec::new();
        let mut cursor = 0usize;
        while let Some((line, next_cursor)) = Self::next_line_at(&self.byte_buffer, cursor) {
            cursor = next_cursor;
            if let Some(event) = self.process_line(&line, elapsed_ms) {
                events.push(event);
            }
        }
        if cursor > 0 {
            self.byte_buffer.drain(..cursor);
        }
        events
    }

    /// Flush any remaining buffered line/event when the HTTP stream closes.
    pub fn finish(&mut self, elapsed_ms: u128) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if !self.byte_buffer.is_empty() {
            let mut remaining = std::mem::take(&mut self.byte_buffer);
            if remaining.last() == Some(&b'\r') {
                remaining.pop();
            }
            let line = String::from_utf8_lossy(&remaining).into_owned();
            if let Some(event) = self.process_line(&line, elapsed_ms) {
                events.push(event);
            }
        }
        if let Some(event) = self.dispatch_event(elapsed_ms) {
            events.push(event);
        }
        events
    }

    fn next_line_at(buffer: &[u8], start: usize) -> Option<(String, usize)> {
        let mut i = start;
        while i < buffer.len() {
            match buffer[i] {
                b'\n' => {
                    let line = String::from_utf8_lossy(&buffer[start..i]).into_owned();
                    return Some((line, i + 1));
                }
                b'\r' => {
                    // If '\r' is the very last byte in the buffer, wait for next chunk to see
                    // whether it's followed by '\n'.
                    if i + 1 == buffer.len() {
                        return None;
                    }
                    let line = String::from_utf8_lossy(&buffer[start..i]).into_owned();
                    let next = if buffer[i + 1] == b'\n' { i + 2 } else { i + 1 };
                    return Some((line, next));
                }
                _ => i += 1,
            }
        }
        None
    }

    fn process_line(&mut self, line: &str, elapsed_ms: u128) -> Option<SseEvent> {
        if line.is_empty() {
            return self.dispatch_event(elapsed_ms);
        }
        // Comment line
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => {
                self.event_type = Some(value.to_string());
            }
            "data" => {
                if self.data_bytes < MAX_SSE_EVENT_BYTES {
                    let remaining = MAX_SSE_EVENT_BYTES - self.data_bytes;
                    let slice = if value.len() <= remaining {
                        value
                    } else {
                        let mut end = remaining;
                        while end > 0 && !value.is_char_boundary(end) {
                            end -= 1;
                        }
                        &value[..end]
                    };
                    self.data_bytes += slice.len();
                    self.data_lines.push(slice.to_string());
                }
            }
            "id" => {
                if !value.contains('\0') {
                    self.last_event_id = Some(value.to_string());
                }
            }
            "retry" => {
                if let Ok(ms) = value.parse::<u64>() {
                    self.retry = Some(ms);
                }
            }
            _ => {}
        }
        None
    }

    fn dispatch_event(&mut self, elapsed_ms: u128) -> Option<SseEvent> {
        if self.data_lines.is_empty() {
            self.event_type = None;
            return None;
        }
        self.event_count += 1;
        self.data_bytes = 0;
        let event_type = self
            .event_type
            .take()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "message".to_string());
        let data = std::mem::take(&mut self.data_lines).join("\n");
        let id = self.last_event_id.clone();
        let retry = self.retry.take();
        Some(SseEvent {
            index: self.event_count,
            elapsed_ms,
            event_type,
            id,
            data,
            retry,
        })
    }
}
