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
        self.status
            .strip_prefix("HTTP ")
            .and_then(|rest| rest.split_whitespace().next())
    }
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
    if let Some((summary, payload)) = result
        .strip_prefix("HTTP ")
        .and_then(|response| response.split_once('\n'))
    {
        let (headers, body) = if let Some(body) = payload.strip_prefix("\n\n") {
            ("", body)
        } else {
            payload.split_once("\n\n").unwrap_or(("", payload))
        };
        (
            Some(format!("HTTP {summary}")),
            headers.to_string(),
            body.to_string(),
        )
    } else {
        (None, String::new(), result.to_string())
    }
}
