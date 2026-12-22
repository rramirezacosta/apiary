//! POSIX-aware cURL command parser and OpenAPI 3.1 YAML generator.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use url::Url;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ParsedCurlAuth {
    #[default]
    None,
    Bearer(String),
    Basic(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCurl {
    pub method: String,
    pub server_url: String,
    pub path: String,
    pub query_params: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub content_type: Option<String>,
    pub body: Option<String>,
    pub auth: ParsedCurlAuth,
}

/// Parse a `curl` command (single-line or multi-line, copied from DevTools, docs, or Postman)
/// into structured HTTP request components.
pub fn parse_curl(input: &str) -> Result<ParsedCurl, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Paste a cURL command first".to_string());
    }

    let tokens = tokenize_shell(trimmed)?;
    if tokens.is_empty() {
        return Err("Paste a cURL command first".to_string());
    }

    let mut idx = 0;
    // Skip leading `curl` or `curl.exe` (or full path like `/usr/bin/curl`).
    if let Some(first) = tokens.first() {
        let base = first
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(first)
            .to_ascii_lowercase();
        if base == "curl" || base == "curl.exe" {
            idx = 1;
        }
    }

    let mut explicit_method: Option<String> = None;
    let mut force_get = false;
    let mut raw_url: Option<String> = None;
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut data_parts: Vec<String> = Vec::new();
    let mut auth = ParsedCurlAuth::None;
    let mut content_type: Option<String> = None;
    let mut is_json_flag = false;

    while idx < tokens.len() {
        let token = &tokens[idx];
        idx += 1;

        if token == "--" {
            if idx < tokens.len() && raw_url.is_none() {
                raw_url = Some(tokens[idx].clone());
            }
            break;
        }

        // Long flags with `=` form: `--header=...`, `--request=...`, `--url=...`, `--data=...`
        if let Some(rest) = token.strip_prefix("--") {
            let (flag, inline_val) = match rest.split_once('=') {
                Some((f, v)) => (f, Some(v.to_string())),
                None => (rest, None),
            };
            let take_val = |inline: Option<String>,
                            tokens: &[String],
                            idx: &mut usize|
             -> Result<String, String> {
                if let Some(v) = inline {
                    Ok(v)
                } else if *idx < tokens.len() {
                    let v = tokens[*idx].clone();
                    *idx += 1;
                    Ok(v)
                } else {
                    Err(format!("Missing value for --{flag}"))
                }
            };

            match flag {
                "request" => {
                    let m = take_val(inline_val, &tokens, &mut idx)?;
                    explicit_method = Some(m.trim().to_ascii_uppercase());
                }
                "url" => {
                    raw_url = Some(take_val(inline_val, &tokens, &mut idx)?);
                }
                "header" => {
                    let h = take_val(inline_val, &tokens, &mut idx)?;
                    push_header(&h, &mut headers, &mut content_type, &mut auth);
                }
                "data" | "data-raw" | "data-binary" | "data-ascii" | "data-urlencode" => {
                    let d = take_val(inline_val, &tokens, &mut idx)?;
                    data_parts.push(d);
                }
                "json" => {
                    let d = take_val(inline_val, &tokens, &mut idx)?;
                    data_parts.push(d);
                    is_json_flag = true;
                }
                "user" => {
                    let u = take_val(inline_val, &tokens, &mut idx)?;
                    auth = ParsedCurlAuth::Basic(u);
                }
                "user-agent" => {
                    let ua = take_val(inline_val, &tokens, &mut idx)?;
                    headers.push(("User-Agent".to_string(), ua));
                }
                "referer" => {
                    let r = take_val(inline_val, &tokens, &mut idx)?;
                    headers.push(("Referer".to_string(), r));
                }
                "cookie" => {
                    let c = take_val(inline_val, &tokens, &mut idx)?;
                    headers.push(("Cookie".to_string(), c));
                }
                "get" => force_get = true,
                "head" => explicit_method = Some("HEAD".to_string()),
                // Known value-taking flags we safely ignore so their arg isn't treated as a URL.
                "output" | "max-time" | "connect-timeout" | "proxy" | "proxy-user" | "resolve"
                | "cacert" | "cert" | "key" | "cookie-jar" | "dump-header" | "write-out"
                | "retry" | "retry-delay" | "interface" | "unix-socket" | "form"
                | "form-string" | "upload-file" | "range" | "max-redirs" => {
                    if inline_val.is_none() && idx < tokens.len() {
                        idx += 1;
                    }
                }
                // Boolean flags we safely ignore.
                _ => {}
            }
            continue;
        }

        // Short flags (`-X`, `-H`, `-d`, `-u`, `-sSL`, `-XPOST`, etc.)
        if token.starts_with('-') && token.len() > 1 {
            let chars: Vec<char> = token[1..].chars().collect();
            let mut c_idx = 0;
            while c_idx < chars.len() {
                let ch = chars[c_idx];
                c_idx += 1;
                let rest_attached = if c_idx < chars.len() {
                    Some(chars[c_idx..].iter().collect::<String>())
                } else {
                    None
                };
                let take_short_val = |attached: Option<String>,
                                      tokens: &[String],
                                      idx: &mut usize,
                                      c_idx: &mut usize,
                                      len: usize|
                 -> Result<String, String> {
                    if let Some(v) = attached {
                        *c_idx = len;
                        Ok(v)
                    } else if *idx < tokens.len() {
                        let v = tokens[*idx].clone();
                        *idx += 1;
                        Ok(v)
                    } else {
                        Err(format!("Missing value for -{ch}"))
                    }
                };

                match ch {
                    'X' => {
                        let m = take_short_val(
                            rest_attached,
                            &tokens,
                            &mut idx,
                            &mut c_idx,
                            chars.len(),
                        )?;
                        explicit_method = Some(m.trim().to_ascii_uppercase());
                    }
                    'H' => {
                        let h = take_short_val(
                            rest_attached,
                            &tokens,
                            &mut idx,
                            &mut c_idx,
                            chars.len(),
                        )?;
                        push_header(&h, &mut headers, &mut content_type, &mut auth);
                    }
                    'd' => {
                        let d = take_short_val(
                            rest_attached,
                            &tokens,
                            &mut idx,
                            &mut c_idx,
                            chars.len(),
                        )?;
                        data_parts.push(d);
                    }
                    'u' => {
                        let u = take_short_val(
                            rest_attached,
                            &tokens,
                            &mut idx,
                            &mut c_idx,
                            chars.len(),
                        )?;
                        auth = ParsedCurlAuth::Basic(u);
                    }
                    'A' => {
                        let ua = take_short_val(
                            rest_attached,
                            &tokens,
                            &mut idx,
                            &mut c_idx,
                            chars.len(),
                        )?;
                        headers.push(("User-Agent".to_string(), ua));
                    }
                    'e' => {
                        let r = take_short_val(
                            rest_attached,
                            &tokens,
                            &mut idx,
                            &mut c_idx,
                            chars.len(),
                        )?;
                        headers.push(("Referer".to_string(), r));
                    }
                    'b' => {
                        let c = take_short_val(
                            rest_attached,
                            &tokens,
                            &mut idx,
                            &mut c_idx,
                            chars.len(),
                        )?;
                        headers.push(("Cookie".to_string(), c));
                    }
                    'G' => force_get = true,
                    'I' => explicit_method = Some("HEAD".to_string()),
                    // Short flags that take a value we ignore
                    'o' | 'm' | 'x' | 'U' | 'c' | 'D' | 'w' | 'F' | 'T' | 'r' | 'K' | 'E' => {
                        if rest_attached.is_some() {
                            c_idx = chars.len();
                        } else if idx < tokens.len() {
                            idx += 1;
                        }
                    }
                    // Short boolean flags (`-s`, `-S`, `-L`, `-i`, `-v`, `-k`, `-N`, etc.)
                    _ => {}
                }
            }
            continue;
        }

        // Positional argument -> URL
        if raw_url.is_none() {
            raw_url = Some(token.clone());
        }
    }

    let raw_url = raw_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .ok_or_else(|| "Could not find a URL in the cURL command".to_string())?;

    let normalized_url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
        raw_url
    } else if raw_url.contains("://") {
        return Err("Only http:// and https:// URLs are supported".to_string());
    } else {
        format!("https://{raw_url}")
    };

    let parsed_url =
        Url::parse(&normalized_url).map_err(|err| format!("Invalid URL in cURL command: {err}"))?;

    if !matches!(parsed_url.scheme(), "http" | "https") {
        return Err("Only http:// and https:// URLs are supported".to_string());
    }

    let host = parsed_url
        .host_str()
        .ok_or_else(|| "URL in cURL command is missing a host".to_string())?;
    let server_url = match parsed_url.port() {
        Some(port) => format!("{}://{host}:{port}", parsed_url.scheme()),
        None => format!("{}://{host}", parsed_url.scheme()),
    };

    let path = if parsed_url.path().is_empty() {
        "/".to_string()
    } else {
        parsed_url.path().to_string()
    };

    let mut query_params: Vec<(String, String)> = parsed_url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    // If `--json` was used, ensure JSON headers are present.
    if is_json_flag {
        if content_type.is_none() {
            content_type = Some("application/json".to_string());
        }
        if !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("accept"))
        {
            headers.push(("Accept".to_string(), "application/json".to_string()));
        }
    }

    let mut body = if data_parts.is_empty() {
        None
    } else {
        Some(data_parts.join("&"))
    };

    let method = if force_get {
        if let Some(data) = body.take() {
            for (k, v) in url::form_urlencoded::parse(data.as_bytes()) {
                query_params.push((k.into_owned(), v.into_owned()));
            }
        }
        explicit_method.unwrap_or_else(|| "GET".to_string())
    } else if let Some(m) = explicit_method {
        m
    } else if body.is_some() {
        "POST".to_string()
    } else {
        "GET".to_string()
    };

    // Infer Content-Type if body is present and no Content-Type header was given.
    if body.is_some() && content_type.is_none() {
        if let Some(ref b) = body {
            let trimmed_b = b.trim();
            if (trimmed_b.starts_with('{') && trimmed_b.ends_with('}'))
                || (trimmed_b.starts_with('[') && trimmed_b.ends_with(']'))
            {
                if serde_json::from_str::<Value>(trimmed_b).is_ok() {
                    content_type = Some("application/json".to_string());
                }
            }
        }
        if content_type.is_none() {
            content_type = Some("application/x-www-form-urlencoded".to_string());
        }
    }

    Ok(ParsedCurl {
        method,
        server_url,
        path,
        query_params,
        headers,
        content_type,
        body,
        auth,
    })
}

fn push_header(
    raw: &str,
    headers: &mut Vec<(String, String)>,
    content_type: &mut Option<String>,
    auth: &mut ParsedCurlAuth,
) {
    let Some((name, value)) = raw.split_once(':') else {
        return;
    };
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() {
        return;
    }

    if name.eq_ignore_ascii_case("content-type") {
        let media = value.split(';').next().unwrap_or(value).trim();
        if !media.is_empty() {
            *content_type = Some(media.to_string());
        }
        return;
    }

    if name.eq_ignore_ascii_case("authorization") {
        if let Some(token) = strip_prefix_ignore_ascii_case(value, "bearer ") {
            let token = token.trim();
            if !token.is_empty() {
                *auth = ParsedCurlAuth::Bearer(token.to_string());
                return;
            }
        } else if let Some(encoded) = strip_prefix_ignore_ascii_case(value, "basic ") {
            if let Ok(decoded_bytes) = STANDARD.decode(encoded.trim()) {
                if let Ok(decoded) = String::from_utf8(decoded_bytes) {
                    if decoded.contains(':') {
                        *auth = ParsedCurlAuth::Basic(decoded);
                        return;
                    }
                }
            }
        }
    }

    headers.push((name.to_string(), value.to_string()));
}

fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    if value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&value[prefix.len()..])
    } else {
        None
    }
}

/// Tokenize a shell command line supporting single quotes, double quotes, ANSI-C `$'...'`,
/// backslash escapes, and `\` or `^` line continuations.
fn tokenize_shell(input: &str) -> Result<Vec<String>, String> {
    // Normalize Windows cmd `^\r\n` / `^\n` and POSIX `\\\r\n` / `\\\n` line continuations.
    let mut normalized = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' || ch == '^' {
            if chars.peek() == Some(&'\r') {
                chars.next();
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                continue;
            } else if chars.peek() == Some(&'\n') {
                chars.next();
                continue;
            }
        }
        normalized.push(ch);
    }

    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut chars = normalized.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\'' => {
                in_token = true;
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '\'' {
                        closed = true;
                        break;
                    }
                    current.push(c);
                }
                if !closed {
                    return Err("Unterminated single quote in cURL command".to_string());
                }
            }
            '$' if chars.peek() == Some(&'\'') => {
                // ANSI-C quoting: $'...'
                chars.next();
                in_token = true;
                let mut closed = false;
                while let Some(c) = chars.next() {
                    if c == '\'' {
                        closed = true;
                        break;
                    }
                    if c == '\\' {
                        match chars.next() {
                            Some('n') => current.push('\n'),
                            Some('r') => current.push('\r'),
                            Some('t') => current.push('\t'),
                            Some('\\') => current.push('\\'),
                            Some('\'') => current.push('\''),
                            Some('"') => current.push('"'),
                            Some('x') => {
                                let h1 = chars.next();
                                let h2 = chars.next();
                                if let (Some(a), Some(b)) = (h1, h2) {
                                    let hex = format!("{a}{b}");
                                    if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                                        current.push(byte as char);
                                    }
                                }
                            }
                            Some(other) => current.push(other),
                            None => break,
                        }
                    } else {
                        current.push(c);
                    }
                }
                if !closed {
                    return Err("Unterminated $'...' quote in cURL command".to_string());
                }
            }
            '"' => {
                in_token = true;
                let mut closed = false;
                while let Some(c) = chars.next() {
                    if c == '"' {
                        closed = true;
                        break;
                    }
                    if c == '\\' {
                        match chars.peek().copied() {
                            Some('"' | '\\' | '$' | '`') => {
                                current.push(chars.next().unwrap());
                            }
                            Some('\n') => {
                                chars.next();
                            }
                            _ => current.push('\\'),
                        }
                    } else {
                        current.push(c);
                    }
                }
                if !closed {
                    return Err("Unterminated double quote in cURL command".to_string());
                }
            }
            '\\' => {
                in_token = true;
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            other => {
                in_token = true;
                current.push(other);
            }
        }
    }

    if in_token {
        tokens.push(current);
    }

    Ok(tokens)
}

/// Generate a valid OpenAPI 3.1.0 YAML document from a parsed cURL request.
pub fn curl_to_openapi_yaml(parsed: &ParsedCurl) -> String {
    let method_lower = parsed.method.to_ascii_lowercase();
    let title = format!("{} {}", parsed.method, parsed.path);

    let mut parameters = Vec::new();
    for (name, value) in &parsed.query_params {
        parameters.push(json!({
            "name": name,
            "in": "query",
            "required": false,
            "schema": infer_scalar_schema(value),
            "example": value,
        }));
    }

    let mut operation = Map::new();
    operation.insert("summary".to_string(), Value::String(title.clone()));
    if !parameters.is_empty() {
        operation.insert("parameters".to_string(), Value::Array(parameters));
    }

    if let Some(body) = &parsed.body {
        let ct = parsed.content_type.as_deref().unwrap_or("application/json");
        let media = if ct.contains("json") {
            if let Ok(json_val) = serde_json::from_str::<Value>(body) {
                json!({
                    "schema": infer_json_schema(&json_val),
                    "example": json_val,
                })
            } else {
                json!({
                    "schema": { "type": "string" },
                    "example": body,
                })
            }
        } else {
            json!({
                "schema": { "type": "string" },
                "example": body,
            })
        };
        let mut content = Map::new();
        content.insert(ct.to_string(), media);
        operation.insert(
            "requestBody".to_string(),
            json!({
                "required": true,
                "content": Value::Object(content),
            }),
        );
    }

    let expects_sse = parsed.headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("accept") && v.to_ascii_lowercase().contains("text/event-stream")
    });

    let response_media = if expects_sse {
        "text/event-stream"
    } else {
        "application/json"
    };
    let mut resp_content = Map::new();
    resp_content.insert(
        response_media.to_string(),
        json!({ "schema": { "type": if expects_sse { "string" } else { "object" } } }),
    );
    operation.insert(
        "responses".to_string(),
        json!({
            "200": {
                "description": "OK",
                "content": Value::Object(resp_content),
            }
        }),
    );

    let mut path_item = Map::new();
    path_item.insert(method_lower, Value::Object(operation));

    let mut paths = Map::new();
    paths.insert(parsed.path.clone(), Value::Object(path_item));

    let mut doc = Map::new();
    doc.insert("openapi".to_string(), Value::String("3.1.0".to_string()));
    doc.insert(
        "info".to_string(),
        json!({
            "title": format!("Imported cURL ({})", parsed.path),
            "version": "1.0.0",
        }),
    );
    doc.insert("servers".to_string(), json!([{ "url": parsed.server_url }]));
    doc.insert("paths".to_string(), Value::Object(paths));

    serde_yaml::to_string(&Value::Object(doc)).unwrap_or_else(|_| {
        format!(
            "openapi: 3.1.0\ninfo:\n  title: Imported cURL\n  version: 1.0.0\nservers:\n  - url: {}\npaths:\n  {}:\n    {}:\n      responses:\n        '200':\n          description: OK\n",
            parsed.server_url, parsed.path, parsed.method.to_ascii_lowercase()
        )
    })
}

fn infer_scalar_schema(value: &str) -> Value {
    if value == "true" || value == "false" {
        json!({ "type": "boolean" })
    } else if value.parse::<i64>().is_ok() {
        json!({ "type": "integer" })
    } else if value.parse::<f64>().is_ok() {
        json!({ "type": "number" })
    } else {
        json!({ "type": "string" })
    }
}

fn infer_json_schema(value: &Value) -> Value {
    match value {
        Value::Null => json!({ "type": "null" }),
        Value::Bool(_) => json!({ "type": "boolean" }),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                json!({ "type": "integer" })
            } else {
                json!({ "type": "number" })
            }
        }
        Value::String(_) => json!({ "type": "string" }),
        Value::Array(items) => {
            let item_schema = items
                .first()
                .map(infer_json_schema)
                .unwrap_or_else(|| json!({ "type": "string" }));
            json!({
                "type": "array",
                "items": item_schema,
            })
        }
        Value::Object(map) => {
            let mut props = Map::new();
            for (k, v) in map {
                props.insert(k.clone(), infer_json_schema(v));
            }
            json!({
                "type": "object",
                "properties": Value::Object(props),
            })
        }
    }
}
