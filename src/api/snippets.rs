//! Multi-language HTTP request snippet generation with credential redaction.

use super::request::{BuiltRequest, is_sensitive_name, redact_json_body};

fn redact_snippet_body(request: &BuiltRequest) -> Option<String> {
    let body = request.body.as_deref()?;
    if let Some(redacted) = redact_json_body(body) {
        return Some(redacted);
    }
    let is_form = request.headers.iter().any(|(name, value)| {
        name.as_str().eq_ignore_ascii_case("content-type")
            && value
                .to_str()
                .ok()
                .is_some_and(|ct| ct.to_ascii_lowercase().contains("x-www-form-urlencoded"))
    });
    if is_form {
        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in url::form_urlencoded::parse(body.as_bytes()) {
            if is_sensitive_name(&key) {
                serializer.append_pair(&key, "<REDACTED>");
            } else {
                serializer.append_pair(&key, &value);
            }
        }
        return Some(serializer.finish());
    }
    None
}

pub fn curl_snippet(request: &BuiltRequest) -> String {
    let mut snippet = format!(
        "curl -X {} '{}'",
        request.method,
        shell_quote(&request.safe_url)
    );
    for (name, value) in &request.headers {
        let value = if is_sensitive_name(name.as_str()) {
            "<REDACTED>".to_string()
        } else {
            value.to_str().unwrap_or("<binary>").to_string()
        };
        snippet.push_str(&format!(
            " \\\n  -H '{}'",
            shell_quote(&format!("{name}: {value}"))
        ));
    }
    if !request.multipart_fields.is_empty() {
        for (name, value, is_file) in &request.multipart_fields {
            let safe_value = if !*is_file && is_sensitive_name(name) {
                "<REDACTED>".to_string()
            } else if *is_file {
                format!("@{value}")
            } else {
                value.clone()
            };
            snippet.push_str(&format!(
                " \\\n  -F '{}'",
                shell_quote(&format!("{name}={safe_value}"))
            ));
        }
    } else if request.body.is_some() {
        let body = redact_snippet_body(request).unwrap_or_else(|| "<BODY OMITTED>".to_string());
        snippet.push_str(&format!(" \\\n  --data '{}'", shell_quote(&body)));
    }
    snippet
}

pub fn request_snippets(request: &BuiltRequest) -> Vec<(&'static str, String)> {
    let url = request.safe_url.clone();
    let headers = request
        .headers
        .iter()
        .map(|(name, value)| {
            let value = if is_sensitive_name(name.as_str()) {
                "<REDACTED>".to_string()
            } else {
                value.to_str().unwrap_or("<binary>").to_string()
            };
            (name.as_str().to_string(), value)
        })
        .collect::<Vec<_>>();
    let safe_body = redact_snippet_body(request);
    let body = safe_body
        .as_deref()
        .map(|body| format!(", data={}", serde_json::to_string(body).unwrap_or_default()))
        .unwrap_or_default();
    let header_object: serde_json::Map<String, serde_json::Value> = headers
        .iter()
        .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
        .collect();
    let python = format!(
        "import requests\nresponse = requests.request({}, {}, headers={}{})\nprint(response.status_code, response.text)",
        serde_json::to_string(request.method.as_str()).unwrap_or_default(),
        serde_json::to_string(&url).unwrap_or_default(),
        serde_json::to_string(&header_object).unwrap_or_default(),
        body
    );
    let mut powershell = format!(
        "Invoke-RestMethod -Method {} -Uri {}",
        request.method,
        powershell_quote(&url)
    );
    let header_map = headers
        .iter()
        .map(|(name, value)| format!("{}={}", powershell_quote(name), powershell_quote(value)))
        .collect::<Vec<_>>();
    if !header_map.is_empty() {
        powershell.push_str(&format!(" -Headers @{{{}}}", header_map.join("; ")));
    }
    if let Some(body) = safe_body.as_deref() {
        powershell.push_str(&format!(" -Body {}", powershell_quote(body)));
    }
    let fetch = build_fetch_snippet(
        request.method.as_str(),
        &url,
        &headers,
        safe_body.as_deref(),
    );
    let go = build_go_snippet(
        request.method.as_str(),
        &url,
        &headers,
        safe_body.as_deref(),
    );
    let rust = build_rust_snippet(
        request.method.as_str(),
        &url,
        &headers,
        safe_body.as_deref(),
    );
    vec![
        ("curl", curl_snippet(request)),
        ("Fetch (JS)", fetch),
        ("Python", python),
        ("Go", go),
        ("Rust", rust),
        ("PowerShell", powershell),
    ]
}

fn build_fetch_snippet(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> String {
    let mut lines = vec![format!(
        "const response = await fetch({}, {{",
        serde_json::to_string(url).unwrap_or_default()
    )];
    lines.push(format!(
        "  method: {},",
        serde_json::to_string(method).unwrap_or_default()
    ));
    if !headers.is_empty() {
        lines.push("  headers: {".to_string());
        for (name, value) in headers {
            lines.push(format!(
                "    {}: {},",
                serde_json::to_string(name).unwrap_or_default(),
                serde_json::to_string(value).unwrap_or_default()
            ));
        }
        lines.push("  },".to_string());
    }
    if let Some(body) = body {
        lines.push(format!(
            "  body: {},",
            serde_json::to_string(body).unwrap_or_default()
        ));
    }
    lines.push("});".to_string());
    lines.push("console.log(response.status, await response.text());".to_string());
    lines.join("\n")
}

fn build_go_snippet(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> String {
    let mut out = String::new();
    let body_expr = if let Some(body) = body {
        format!(
            "strings.NewReader({})",
            serde_json::to_string(body).unwrap_or_default()
        )
    } else {
        "nil".to_string()
    };
    out.push_str(&format!(
        "req, err := http.NewRequest({}, {}, {body_expr})\nif err != nil {{ panic(err) }}\n",
        serde_json::to_string(method).unwrap_or_default(),
        serde_json::to_string(url).unwrap_or_default()
    ));
    for (name, value) in headers {
        out.push_str(&format!(
            "req.Header.Set({}, {})\n",
            serde_json::to_string(name).unwrap_or_default(),
            serde_json::to_string(value).unwrap_or_default()
        ));
    }
    out.push_str("resp, err := http.DefaultClient.Do(req)\nif err != nil { panic(err) }\ndefer resp.Body.Close()");
    out
}

fn build_rust_snippet(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> String {
    let mut lines = vec![format!(
        "let response = reqwest::Client::new()\n    .request(reqwest::Method::from_bytes(b{}).unwrap(), {})",
        serde_json::to_string(method).unwrap_or_default(),
        serde_json::to_string(url).unwrap_or_default()
    )];
    for (name, value) in headers {
        lines.push(format!(
            "    .header({}, {})",
            serde_json::to_string(name).unwrap_or_default(),
            serde_json::to_string(value).unwrap_or_default()
        ));
    }
    if let Some(body) = body {
        lines.push(format!(
            "    .body({})",
            serde_json::to_string(body).unwrap_or_default()
        ));
    }
    lines.push("    .send()\n    .await?;".to_string());
    lines.join("\n")
}

fn shell_quote(value: &str) -> String {
    value.replace('\'', "'\\''")
}

fn powershell_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        // PowerShell treats ASCII `'` and Unicode smart single quotes as
        // single-quoted string delimiters; doubling each escapes it literally.
        if matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(ch);
        }
        out.push(ch);
    }
    out.push('\'');
    out
}
