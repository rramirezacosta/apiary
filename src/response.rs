//! Parsing of raw HTTP request results into display-ready parts.

/// A raw request result (`HTTP …\nheaders\n\nbody`, or a plain
/// failure/cancellation message) parsed into display-ready parts.
/// Shared by the operation-card response panel and the request-tab
/// response pane so both interpret results identically.
#[derive(Clone, Debug, Default)]
pub(crate) struct ParsedResponse {
    pub(crate) summary: Option<String>,
    pub(crate) status: String,
    pub(crate) metrics: Vec<String>,
    pub(crate) headers: String,
    pub(crate) body: String,
}

impl ParsedResponse {
    pub(crate) fn status_code(&self) -> Option<&str> {
        summary_prefix(&self.status)
            .and_then(|prefix| self.status.strip_prefix(prefix))
            .and_then(|rest| rest.split_whitespace().next())
    }
}

/// Recognizes the first token of a result summary: HTTP responses and gRPC
/// transcripts (see `format_grpc_outcome` in the request tab) both start with
/// an uppercase protocol name followed by the status.
fn summary_prefix(result: &str) -> Option<&'static str> {
    ["HTTP ", "GRPC "]
        .into_iter()
        .find(|prefix| result.starts_with(prefix))
}

/// Extracts `(status_code, first_metric)` from only the summary line without
/// allocating or splitting headers/body.
pub(crate) fn response_status_and_elapsed(result: &str) -> (Option<&str>, Option<&str>) {
    let first_line = result.lines().next().unwrap_or("");
    let Some(prefix) = summary_prefix(first_line) else {
        return (None, None);
    };
    let mut parts = first_line.split(" · ");
    let status_part = parts.next().unwrap_or("");
    let status_code = status_part
        .strip_prefix(prefix)
        .and_then(|rest| rest.split_whitespace().next());
    let elapsed = parts.next();
    (status_code, elapsed)
}

pub(crate) fn parse_response(result: &str) -> ParsedResponse {
    let (summary, headers, body) = split_request_result(result);
    let (status, metrics) = match &summary {
        Some(summary_text) => {
            let mut parts = summary_text.split(" · ");
            (
                parts.next().unwrap_or(summary_text).to_string(),
                parts.map(str::to_string).collect::<Vec<_>>(),
            )
        }
        None => (String::new(), Vec::new()),
    };
    ParsedResponse {
        summary,
        status,
        metrics,
        headers,
        body,
    }
}
// ---- next extracted chunk ----
pub(crate) fn split_request_result(result: &str) -> (Option<String>, String, String) {
    let Some(prefix) = summary_prefix(result) else {
        return (None, String::new(), result.to_string());
    };
    let rest = &result[prefix.len()..];
    let (summary, payload) = match rest.split_once('\n') {
        Some((summary, payload)) => (summary, Some(payload)),
        None => (rest, None),
    };
    let (headers, body) = match payload {
        None => ("", ""),
        // A blank line right after the summary means there are no headers.
        Some(payload) => match payload.strip_prefix('\n') {
            Some(body) => ("", body),
            None => payload.split_once("\n\n").unwrap_or(("", payload)),
        },
    };
    (
        Some(format!("{prefix}{summary}")),
        headers.to_string(),
        body.to_string(),
    )
}

/// Format a raw response metric string (e.g. `"48845 bytes"`, `"1736 ms"`)
/// into a compact human-readable label plus an optional exact-value tooltip.
pub(crate) fn format_response_metric(metric: &str) -> (String, Option<String>) {
    let trimmed = metric.trim();
    if let Some(ms_str) = trimmed.strip_suffix(" ms")
        && let Ok(ms) = ms_str.trim().parse::<u64>()
    {
        if ms >= 1000 {
            let secs = ms as f64 / 1000.0;
            return (format!("{secs:.2} s"), Some(trimmed.to_string()));
        }
        return (trimmed.to_string(), None);
    }
    let (prefix, rest) = if let Some(rest) = trimmed.strip_prefix("at least ") {
        ("≥ ", rest)
    } else {
        ("", trimmed)
    };
    if let Some(bytes_str) = rest.strip_suffix(" bytes")
        && let Ok(bytes) = bytes_str.trim().parse::<u64>()
    {
        let formatted = if bytes >= 1024 * 1024 * 1024 {
            format!(
                "{prefix}{:.2} GB",
                bytes as f64 / (1024.0 * 1024.0 * 1024.0)
            )
        } else if bytes >= 1024 * 1024 {
            format!("{prefix}{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
        } else if bytes >= 1024 {
            format!("{prefix}{:.1} KB", bytes as f64 / 1024.0)
        } else {
            format!("{prefix}{bytes} B")
        };
        let tooltip = if bytes >= 1024 || !prefix.is_empty() {
            Some(trimmed.to_string())
        } else {
            None
        };
        return (formatted, tooltip);
    }
    (trimmed.to_string(), None)
}
