//! HTTP request construction, parameter serialization, environment substitution, and redaction.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{
    Method,
    header::{HeaderName, HeaderValue},
};
use serde_json::Value;
use url::Url;

use super::model::{Operation, Parameter};

#[derive(Clone, Debug)]
pub struct BuiltRequest {
    pub method: Method,
    pub url: Url,
    pub safe_url: String,
    pub headers: Vec<(HeaderName, HeaderValue)>,
    pub body: Option<String>,
    pub raw_body_bytes: Option<Vec<u8>>,
    /// For snippet generation when sending `multipart/form-data`: `(name, value_or_path, is_file)`.
    pub multipart_fields: Vec<(String, String, bool)>,
}

#[derive(Clone, Debug)]
pub enum MultipartValue {
    Text(String),
    File {
        filename: String,
        content_type: String,
        bytes: Vec<u8>,
    },
}

#[derive(Clone, Debug)]
pub struct MultipartField {
    pub name: String,
    pub value: MultipartValue,
}

/// Encode key-value pairs as `application/x-www-form-urlencoded`.
pub fn encode_form_urlencoded(fields: &[(String, String)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in fields {
        if !name.trim().is_empty() {
            serializer.append_pair(name, value);
        }
    }
    serializer.finish()
}

/// Guess a common MIME type from a filename extension for multipart file uploads.
pub fn guess_mime_type(filename: &str) -> &'static str {
    let ext = filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "yaml" | "yml" => "application/yaml",
        "xml" => "application/xml",
        "txt" | "log" | "md" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "zip" => "application/zip",
        "gz" | "gzip" => "application/gzip",
        _ => "application/octet-stream",
    }
}

fn sanitize_multipart_param(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("%22"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            _ => out.push(ch),
        }
    }
    out
}

fn sanitize_header_value(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !matches!(ch, '\r' | '\n' | '\0'))
        .collect()
}

/// Encode RFC 7578 `multipart/form-data` bytes using the supplied boundary string.
pub fn encode_multipart_form(fields: &[MultipartField], boundary: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for field in fields {
        let safe_name = sanitize_multipart_param(&field.name);
        out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match &field.value {
            MultipartValue::Text(text) => {
                out.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{safe_name}\"\r\n\r\n")
                        .as_bytes(),
                );
                out.extend_from_slice(text.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            MultipartValue::File {
                filename,
                content_type,
                bytes,
            } => {
                let safe_filename = sanitize_multipart_param(filename);
                let safe_content_type = sanitize_header_value(content_type);
                out.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{safe_name}\"; filename=\"{safe_filename}\"\r\nContent-Type: {safe_content_type}\r\n\r\n"
                    )
                    .as_bytes(),
                );
                out.extend_from_slice(bytes);
                out.extend_from_slice(b"\r\n");
            }
        }
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}

#[derive(Clone, Copy, Debug, Default)]
pub enum AuthInput<'a> {
    #[default]
    None,
    Bearer(&'a str),
    Basic(&'a str),
    ApiKey {
        location: &'a str,
        name: &'a str,
        value: &'a str,
    },
}

/// Optional query parameters and headers layered on top of an operation's own.
#[derive(Clone, Copy, Debug, Default)]
pub struct RequestExtras<'a> {
    pub query: &'a [(String, String)],
    pub headers: &'a [(String, String)],
}

#[allow(dead_code)]
pub fn build_request(
    operation: &Operation,
    server: &str,
    parameter_values: &str,
    body: &str,
    content_type: &str,
    auth: AuthInput<'_>,
) -> Result<BuiltRequest, String> {
    build_request_with_extras(
        operation,
        server,
        parameter_values,
        body,
        content_type,
        auth,
        RequestExtras::default(),
    )
}

pub fn build_request_with_extras(
    operation: &Operation,
    server: &str,
    parameter_values: &str,
    body: &str,
    content_type: &str,
    auth: AuthInput<'_>,
    extras: RequestExtras<'_>,
) -> Result<BuiltRequest, String> {
    let mut url = server.trim().to_string();
    if url.is_empty() {
        return Err("Select or enter an absolute HTTP server URL first".to_string());
    }
    let values: Value = if parameter_values.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(parameter_values)
            .map_err(|error| format!("Parameter values must be a JSON object: {error}"))?
    };
    let values = values
        .as_object()
        .ok_or_else(|| "Parameter values must be a JSON object".to_string())?;
    let mut path = operation.path.clone();
    let mut sensitive_path_values = Vec::new();
    let mut query = Vec::new();
    let mut headers = Vec::new();
    let mut cookies = Vec::new();
    for parameter in &operation.parameters {
        let qualified = format!("{}.{}", parameter.location, parameter.name);
        let value = values
            .get(&qualified)
            .or_else(|| values.get(&parameter.name));
        let Some(value) = value else {
            if parameter.required {
                return Err(format!(
                    "Missing required {} parameter `{}`",
                    parameter.location, parameter.name
                ));
            }
            continue;
        };
        let (value, serialized_pairs) = if parameter.location == "path" {
            (serialize_path_parameter(parameter, value)?, Vec::new())
        } else {
            serialize_parameter(parameter, value)?
        };
        match parameter.location.as_str() {
            "path" => {
                if is_sensitive_name(&parameter.name) && !value.is_empty() {
                    sensitive_path_values.push(value.clone());
                }
                path = path.replace(&format!("{{{}}}", parameter.name), &value);
            }
            "query" => query.extend(serialized_pairs),
            "header" => headers.push((parameter.name.clone(), value)),
            "cookie" => {
                HeaderName::from_bytes(parameter.name.as_bytes())
                    .map_err(|error| format!("Invalid cookie parameter name: {error}"))?;
                cookies.extend(
                    serialized_pairs
                        .into_iter()
                        .map(|(name, value)| format!("{}={}", name, encode_cookie_value(&value))),
                );
            }
            _ => {}
        }
    }
    if path.contains('{') {
        return Err("A path template parameter has no matching parameter definition".to_string());
    }
    let base = Url::parse(&url).map_err(|error| format!("Invalid server URL: {error}"))?;
    if !matches!(base.scheme(), "http" | "https") {
        return Err("Only HTTP and HTTPS server URLs are supported".to_string());
    }
    if !path.is_empty() {
        if !path.starts_with('/') {
            path.insert(0, '/');
        }
        url = format!("{}{}", url.trim_end_matches('/'), path);
    }
    let mut url = Url::parse(&url).map_err(|error| format!("Invalid request URL: {error}"))?;
    let mut request_headers = Vec::new();
    for (name, value) in headers {
        request_headers.push((
            HeaderName::from_bytes(name.as_bytes())
                .map_err(|error| format!("Invalid header name: {error}"))?,
            HeaderValue::from_str(&value)
                .map_err(|error| format!("Invalid header value: {error}"))?,
        ));
    }
    match auth {
        AuthInput::None => {}
        AuthInput::Bearer(token) if !token.trim().is_empty() => {
            let value = format!("Bearer {}", token.trim());
            request_headers.push((
                HeaderName::from_static("authorization"),
                HeaderValue::from_str(&value)
                    .map_err(|error| format!("Invalid bearer token: {error}"))?,
            ));
        }
        AuthInput::Basic(credentials) if !credentials.is_empty() => {
            if !credentials.contains(':') {
                return Err("Basic auth must use username:password format".to_string());
            }
            let value = format!("Basic {}", STANDARD.encode(credentials));
            request_headers.push((
                HeaderName::from_static("authorization"),
                HeaderValue::from_str(&value)
                    .map_err(|error| format!("Invalid basic credentials: {error}"))?,
            ));
        }
        AuthInput::ApiKey {
            location,
            name,
            value,
        } if !value.is_empty() => {
            if name.trim().is_empty() {
                return Err("API-key name cannot be empty".to_string());
            }
            match location {
                "header" => request_headers.push((
                    HeaderName::from_bytes(name.as_bytes())
                        .map_err(|error| format!("Invalid API-key header name: {error}"))?,
                    HeaderValue::from_str(value)
                        .map_err(|error| format!("Invalid API-key header value: {error}"))?,
                )),
                "query" => query.push((name.to_string(), value.to_string())),
                "cookie" => {
                    HeaderName::from_bytes(name.as_bytes())
                        .map_err(|error| format!("Invalid API-key cookie name: {error}"))?;
                    cookies.push(format!("{}={}", name, encode_cookie_value(value)));
                }
                _ => return Err("API-key location must be header, query, or cookie".to_string()),
            }
        }
        AuthInput::Bearer(_) | AuthInput::Basic(_) | AuthInput::ApiKey { .. } => {}
    }
    for (name, value) in extras.query {
        if !name.trim().is_empty() {
            query.push((name.clone(), value.clone()));
        }
    }
    for (name, value) in extras.headers {
        if name.trim().is_empty() {
            continue;
        }
        request_headers.push((
            HeaderName::from_bytes(name.as_bytes())
                .map_err(|error| format!("Invalid header name `{name}`: {error}"))?,
            HeaderValue::from_str(value)
                .map_err(|error| format!("Invalid header value for `{name}`: {error}"))?,
        ));
    }
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    if !cookies.is_empty() {
        request_headers.push((
            HeaderName::from_static("cookie"),
            HeaderValue::from_str(&cookies.join("; "))
                .map_err(|error| format!("Invalid cookie value: {error}"))?,
        ));
    }
    let body = (!body.trim().is_empty()).then(|| body.to_string());
    if body.is_none()
        && operation
            .request_body
            .as_ref()
            .and_then(|request_body| request_body.get("required"))
            .and_then(Value::as_bool)
            == Some(true)
    {
        return Err("This operation requires a request body".to_string());
    }
    if body.is_some()
        && !request_headers
            .iter()
            .any(|(name, _)| name == "content-type")
    {
        let content_type = if content_type.trim().is_empty() {
            "application/json"
        } else {
            content_type.trim()
        };
        request_headers.push((
            HeaderName::from_static("content-type"),
            HeaderValue::from_str(content_type)
                .map_err(|error| format!("Invalid content type: {error}"))?,
        ));
    }
    let method = Method::from_bytes(operation.method.as_bytes())
        .map_err(|error| format!("Unsupported HTTP method: {error}"))?;
    let safe_url = safe_request_url(&url, &sensitive_path_values);
    Ok(BuiltRequest {
        method,
        url,
        safe_url,
        headers: request_headers,
        body,
        raw_body_bytes: None,
        multipart_fields: Vec::new(),
    })
}

/// Applies auth settings to an endpoint URL and header list, mirroring the
/// request-tab auth modes. API keys in `query` or `cookie` location mutate the
/// URL or headers respectively.
pub fn apply_auth(
    auth_mode: &str,
    name: &str,
    secret: &str,
    url: &mut String,
    headers: &mut Vec<(String, String)>,
) {
    match auth_mode {
        "bearer" if !secret.trim().is_empty() => headers.push((
            "Authorization".to_string(),
            format!("Bearer {}", secret.trim()),
        )),
        "basic" if !secret.is_empty() => headers.push((
            "Authorization".to_string(),
            format!("Basic {}", STANDARD.encode(secret)),
        )),
        "header" if !name.trim().is_empty() && !secret.is_empty() => {
            headers.push((name.trim().to_string(), secret.to_string()));
        }
        "query" if !name.trim().is_empty() && !secret.is_empty() => {
            if let Ok(mut parsed) = Url::parse(url) {
                parsed.query_pairs_mut().append_pair(name.trim(), secret);
                *url = parsed.to_string();
            } else {
                let (base, fragment) = match url.split_once('#') {
                    Some((base, frag)) => (base.to_string(), Some(frag.to_string())),
                    None => (url.clone(), None),
                };
                let separator = if base.contains('?') { '&' } else { '?' };
                let encoded_name = url::form_urlencoded::byte_serialize(name.trim().as_bytes())
                    .collect::<String>();
                let encoded_value =
                    url::form_urlencoded::byte_serialize(secret.as_bytes()).collect::<String>();
                *url = format!("{base}{separator}{encoded_name}={encoded_value}");
                if let Some(fragment) = fragment {
                    url.push('#');
                    url.push_str(&fragment);
                }
            }
        }
        "cookie" if !name.trim().is_empty() && !secret.is_empty() => {
            let safe_name: String = name
                .trim()
                .chars()
                .filter(|ch| !matches!(ch, ';' | '=' | '\r' | '\n' | '\0'))
                .collect();
            let safe_secret = encode_cookie_value(secret);
            if !safe_name.is_empty() {
                headers.push(("Cookie".to_string(), format!("{safe_name}={safe_secret}")));
            }
        }
        _ => {}
    }
}

/// Replace `{{var}}` placeholders in a single pass using the supplied environment variables.
pub fn substitute_env_vars(input: &str, variables: &[(String, String)]) -> String {
    if variables.is_empty() || !input.contains("{{") {
        return input.to_string();
    }
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            output.push_str(&rest[start..]);
            return output;
        };
        let key = &after_open[..end];
        if let Some((_, value)) = variables
            .iter()
            .find(|(candidate, _)| !candidate.trim().is_empty() && candidate.trim() == key)
        {
            output.push_str(value);
        } else {
            output.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after_open[end + 2..];
    }
    output.push_str(rest);
    output
}

pub fn redact_sensitive_url(url: &Url) -> String {
    let mut redacted = url.clone();
    redacted.set_fragment(None);
    if !redacted.username().is_empty() {
        let _ = redacted.set_username("<REDACTED>");
    }
    if redacted.password().is_some() {
        let _ = redacted.set_password(Some("<REDACTED>"));
    }
    let query = redacted
        .query_pairs()
        .map(|(name, value)| {
            let value = if is_sensitive_name(&name) {
                "<REDACTED>".to_string()
            } else {
                value.into_owned()
            };
            (name.into_owned(), value)
        })
        .collect::<Vec<_>>();
    if !query.is_empty() {
        redacted.set_query(None);
        redacted.query_pairs_mut().extend_pairs(query);
    }
    let segments = redacted
        .path_segments()
        .map(|segments| segments.map(str::to_string).collect::<Vec<_>>())
        .unwrap_or_default();
    if !segments.is_empty() {
        let mut safe_segments = segments.clone();
        if looks_like_path_token(&segments[0]) {
            safe_segments[0] = "%3CREDACTED%3E".to_string();
        }
        for index in 1..segments.len() {
            if is_sensitive_name(&segments[index - 1]) || looks_like_path_token(&segments[index]) {
                safe_segments[index] = "%3CREDACTED%3E".to_string();
            }
        }
        let prefix = &redacted[..url::Position::BeforePath];
        let suffix = &redacted[url::Position::AfterPath..];
        redacted = Url::parse(&format!("{prefix}/{}{suffix}", safe_segments.join("/")))
            .unwrap_or(redacted);
    }
    redacted.to_string()
}

pub fn safe_url_for_display(value: &str) -> String {
    Url::parse(value)
        .map(|url| redact_sensitive_url(&url))
        .unwrap_or_else(|_| "<invalid URL>".to_string())
}

fn looks_like_path_token(segment: &str) -> bool {
    let segment = segment.trim_matches(|character: char| !character.is_ascii_alphanumeric());
    segment.len() >= 32
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn parameter_string(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

fn serialize_path_parameter(parameter: &Parameter, value: &Value) -> Result<String, String> {
    let name = encode_path_segment(&parameter.name);
    let values = value
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| encode_path_segment(&parameter_string(value)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let object = value.as_object();
    let object_values = |explode: bool, separator: &str| {
        let Some(object) = object else {
            return String::new();
        };
        if explode {
            object
                .iter()
                .map(|(key, value)| {
                    format!(
                        "{}={}",
                        encode_path_segment(key),
                        encode_path_segment(&parameter_string(value))
                    )
                })
                .collect::<Vec<_>>()
                .join(separator)
        } else {
            object
                .iter()
                .flat_map(|(key, value)| {
                    [
                        encode_path_segment(key),
                        encode_path_segment(&parameter_string(value)),
                    ]
                })
                .collect::<Vec<_>>()
                .join(",")
        }
    };

    match parameter.style.as_str() {
        "simple" => {
            if object.is_some() {
                Ok(object_values(parameter.explode, ","))
            } else if matches!(value, Value::Array(_)) {
                Ok(values.join(","))
            } else {
                Ok(encode_path_segment(&parameter_string(value)))
            }
        }
        "label" => {
            let serialized = if object.is_some() {
                object_values(parameter.explode, ".")
            } else if matches!(value, Value::Array(_)) {
                values.join(if parameter.explode { "." } else { "," })
            } else {
                encode_path_segment(&parameter_string(value))
            };
            Ok(format!(".{serialized}"))
        }
        "matrix" => {
            let serialized = if object.is_some() {
                if parameter.explode {
                    object_values(true, ";")
                } else {
                    format!("{name}={}", object_values(false, ","))
                }
            } else if matches!(value, Value::Array(_)) {
                if parameter.explode {
                    values
                        .iter()
                        .map(|value| format!("{name}={value}"))
                        .collect::<Vec<_>>()
                        .join(";")
                } else {
                    format!("{name}={}", values.join(","))
                }
            } else {
                format!("{name}={}", encode_path_segment(&parameter_string(value)))
            };
            Ok(format!(";{serialized}"))
        }
        _ => Err(format!(
            "Unsupported path parameter style `{}` for `{}`",
            parameter.style, parameter.name
        )),
    }
}

fn serialize_parameter(
    parameter: &Parameter,
    value: &Value,
) -> Result<(String, Vec<(String, String)>), String> {
    let name = &parameter.name;
    let values = match value {
        Value::Array(values) => values.iter().map(parameter_string).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let object = value.as_object();
    let joined = |separator: &str| values.join(separator);
    let object_pairs = |explode: bool, separator: &str| {
        let Some(object) = object else {
            return String::new();
        };
        let fields = object
            .iter()
            .map(|(key, value)| format!("{key}={}", parameter_string(value)))
            .collect::<Vec<_>>();
        if explode {
            fields.join(separator)
        } else {
            object
                .iter()
                .flat_map(|(key, value)| [key.clone(), parameter_string(value)])
                .collect::<Vec<_>>()
                .join(",")
        }
    };

    match (parameter.location.as_str(), parameter.style.as_str()) {
        ("query" | "cookie", "form") => {
            let pairs = if parameter.explode {
                if let Value::Array(values) = value {
                    values
                        .iter()
                        .map(|value| (name.clone(), parameter_string(value)))
                        .collect()
                } else if let Some(object) = object {
                    object
                        .iter()
                        .map(|(key, value)| (key.clone(), parameter_string(value)))
                        .collect()
                } else {
                    vec![(name.clone(), parameter_string(value))]
                }
            } else {
                let serialized = if object.is_some() {
                    object_pairs(false, ",")
                } else if matches!(value, Value::Array(_)) {
                    joined(",")
                } else {
                    parameter_string(value)
                };
                vec![(name.clone(), serialized)]
            };
            Ok((String::new(), pairs))
        }
        ("query", "deepObject") => {
            let Some(object) = object else {
                return Err(format!("deepObject parameter `{name}` must be an object"));
            };
            Ok((
                String::new(),
                object
                    .iter()
                    .map(|(key, value)| (format!("{name}[{key}]"), parameter_string(value)))
                    .collect(),
            ))
        }
        ("query", "spaceDelimited" | "pipeDelimited") => {
            let separator = if parameter.style == "spaceDelimited" {
                " "
            } else {
                "|"
            };
            if !matches!(value, Value::Array(_)) {
                return Err(format!(
                    "{} parameter `{name}` must be an array",
                    parameter.style
                ));
            }
            Ok((String::new(), vec![(name.clone(), joined(separator))]))
        }
        ("header", "simple") => {
            let serialized = if object.is_some() {
                object_pairs(parameter.explode, ",")
            } else if matches!(value, Value::Array(_)) {
                joined(",")
            } else {
                parameter_string(value)
            };
            Ok((serialized, Vec::new()))
        }
        _ => Err(format!(
            "Unsupported {} parameter style `{}` for `{name}`",
            parameter.location, parameter.style
        )),
    }
}

fn encode_path_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn encode_cookie_value(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

pub fn is_sensitive_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['-', '_'], "");
    name == "cookie"
        || name == "setcookie"
        || name == "auth"
        || name == "pass"
        || name == "sig"
        || name == "signature"
        || name.contains("authorization")
        || name.contains("token")
        || name.contains("secret")
        || name.contains("password")
        || name.contains("passwd")
        || name.contains("apikey")
        || name.contains("key")
        || name.contains("credential")
        || name.contains("jwt")
        || name.contains("session")
}

fn safe_request_url(url: &Url, sensitive_path_values: &[String]) -> String {
    let mut safe_path = url.path().to_string();
    for value in sensitive_path_values {
        safe_path = safe_path.replace(value, "%3CREDACTED%3E");
    }
    let prefix = &url[..url::Position::BeforePath];
    let suffix = &url[url::Position::AfterPath..];
    let safe_url = format!("{prefix}{safe_path}{suffix}");
    let safe_url = Url::parse(&safe_url).unwrap_or_else(|_| url.clone());
    redact_sensitive_url(&safe_url)
}

pub fn redact_json_body(body: &str) -> Option<String> {
    fn redact(value: &mut Value) {
        match value {
            Value::Object(object) => {
                for (name, value) in object.iter_mut() {
                    if is_sensitive_name(name) {
                        *value = Value::String("<REDACTED>".to_string());
                    } else {
                        redact(value);
                    }
                }
            }
            Value::Array(values) => values.iter_mut().for_each(redact),
            _ => {}
        }
    }
    let mut value = serde_json::from_str::<Value>(body).ok()?;
    redact(&mut value);
    serde_json::to_string_pretty(&value).ok()
}
