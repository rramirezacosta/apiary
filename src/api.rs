use std::collections::{BTreeMap, HashSet};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Method, header::{HeaderName, HeaderValue}};
use serde_json::Value;
use url::Url;

#[derive(Clone, Debug, Default)]
pub struct ApiInfo {
    pub title: String,
    pub version: String,
    pub description: String,
    pub servers: Vec<String>,
    pub tags: Vec<TagInfo>,
    pub schemas: Vec<(String, Value)>,
    pub security_schemes: Vec<SecurityScheme>,
    /// `info.externalDocs.url`
    pub external_docs: Option<String>,
    /// `info.contact.url` (or a mailto link for `info.contact.email`)
    pub contact_url: Option<String>,
    /// `info.license.url`
    pub license_url: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct TagInfo {
    pub name: String,
    pub description: String,
    pub external_docs: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SecurityScheme {
    pub name: String,
    pub scheme_type: String,
    pub description: String,
    pub location: String,
    /// OAuth2 flows declared by the scheme (`authorizationCode`, `implicit`,
    /// `password`, `clientCredentials`).
    pub oauth_flows: Vec<OAuthFlow>,
}

#[derive(Clone, Debug)]
pub struct OAuthFlow {
    pub name: String,
    pub authorization_url: Option<String>,
    pub token_url: Option<String>,
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub name: String,
    pub location: String,
    pub required: bool,
    pub style: String,
    pub explode: bool,
    pub schema: Value,
    pub description: String,
    pub example: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Response {
    pub status: String,
    pub description: String,
    pub headers: Vec<(String, String)>,
    pub content: Vec<(String, Value)>,
}

#[derive(Clone, Debug)]
pub struct Operation {
    pub method: String,
    pub path: String,
    pub tag: String,
    pub summary: String,
    pub description: String,
    pub operation_id: String,
    pub deprecated: bool,
    pub secured: bool,
    pub servers: Vec<String>,
    pub parameters: Vec<Parameter>,
    pub request_body: Option<Value>,
    pub responses: Vec<Response>,
    /// `operation.externalDocs.url`
    pub external_docs: Option<String>,
}

#[derive(Clone, Debug)]
pub struct BuiltRequest {
    pub method: Method,
    pub url: Url,
    pub safe_url: String,
    pub headers: Vec<(HeaderName, HeaderValue)>,
    pub body: Option<String>,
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

pub fn api_info(document: &Value) -> ApiInfo {
    let info = document.get("info").unwrap_or(&Value::Null);
    let schemas = document
        .pointer("/components/schemas")
        .and_then(Value::as_object)
        .map(|schemas| {
            schemas
                .iter()
                .map(|(name, schema)| (name.clone(), schema.clone()))
                .collect()
        })
        .unwrap_or_default();
    let tags = document
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some(TagInfo {
                        name: tag.get("name").and_then(Value::as_str)?.to_string(),
                        description: string_value(tag.get("description"), ""),
                        external_docs: external_docs_url(tag),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let security_schemes = document
        .pointer("/components/securitySchemes")
        .and_then(Value::as_object)
        .map(|schemes| {
            schemes
                .iter()
                .map(|(name, scheme)| SecurityScheme {
                    name: name.clone(),
                    scheme_type: string_value(scheme.get("type"), "unknown"),
                    description: string_value(scheme.get("description"), ""),
                    location: scheme
                        .get("scheme")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| scheme.get("in").and_then(Value::as_str).map(str::to_string))
                        .unwrap_or_default(),
                    oauth_flows: scheme
                        .get("flows")
                        .and_then(Value::as_object)
                        .map(|flows| {
                            flows
                                .iter()
                                .map(|(flow_name, flow)| OAuthFlow {
                                    name: flow_name.clone(),
                                    authorization_url: flow
                                        .get("authorizationUrl")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    token_url: flow
                                        .get("tokenUrl")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    scopes: flow
                                        .get("scopes")
                                        .and_then(Value::as_object)
                                        .map(|scopes| scopes.keys().cloned().collect())
                                        .unwrap_or_default(),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    ApiInfo {
        title: string_value(info.get("title"), "Untitled API"),
        version: string_value(info.get("version"), ""),
        description: string_value(info.get("description"), ""),
        servers: server_urls(document.get("servers")),
        tags,
        schemas,
        security_schemes,
        external_docs: external_docs_url(info),
        contact_url: info
            .pointer("/contact/url")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(str::to_string)
            .or_else(|| {
                info.pointer("/contact/email")
                    .and_then(Value::as_str)
                    .map(|email| format!("mailto:{email}"))
            }),
        license_url: info
            .pointer("/license/url")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(str::to_string),
    }
}

/// `externalDocs.url` of a document, info, tag or operation object.
fn external_docs_url(container: &Value) -> Option<String> {
    container
        .get("externalDocs")
        .and_then(|docs| docs.get("url"))
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .map(str::to_string)
}

fn resolve_local_reference(document: &Value, value: &Value, visited: &mut HashSet<String>) -> Option<Value> {
    let Some(reference) = value.get("$ref").and_then(Value::as_str) else {
        return Some(value.clone());
    };
    if !reference.starts_with('#') || !visited.insert(reference.to_string()) {
        return None;
    }
    let target = document.pointer(&reference[1..])?;
    let mut resolved = resolve_local_reference(document, target, visited)?;
    visited.remove(reference);
    if let (Some(resolved), Some(siblings)) = (resolved.as_object_mut(), value.as_object()) {
        for (key, value) in siblings {
            if key != "$ref" {
                resolved.insert(key.clone(), value.clone());
            }
        }
    }
    Some(resolved)
}

pub fn operations(document: &Value) -> Vec<Operation> {
    let Some(paths) = document.get("paths").and_then(Value::as_object) else {
        return Vec::new();
    };
    let global_servers = server_urls(document.get("servers"));
    let global_security = document.get("security").and_then(Value::as_array);
    let mut operations = Vec::new();
    for (path, path_item) in paths {
        let Some(path_item) = resolve_local_reference(document, path_item, &mut HashSet::new())
        else {
            continue;
        };
        let Some(path_item) = path_item.as_object() else {
            continue;
        };
        let common_parameters = path_item
            .get("parameters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for method in ["get", "put", "post", "delete", "options", "head", "patch", "trace"] {
            let Some(details) = path_item.get(method) else {
                continue;
            };
            if !details.is_object() {
                continue;
            }
            let mut parameter_map = BTreeMap::new();
            for parameter in common_parameters
                .iter()
                .chain(details.get("parameters").and_then(Value::as_array).into_iter().flatten())
            {
                let Some(parameter) = resolve_local_reference(document, parameter, &mut HashSet::new())
                else {
                    continue;
                };
                if let (Some(name), Some(location)) = (
                    parameter.get("name").and_then(Value::as_str),
                    parameter.get("in").and_then(Value::as_str),
                ) {
                    let style = parameter
                        .get("style")
                        .and_then(Value::as_str)
                        .unwrap_or(if matches!(location, "query" | "cookie") { "form" } else { "simple" })
                        .to_string();
                    let explode = parameter
                        .get("explode")
                        .and_then(Value::as_bool)
                        .unwrap_or(style == "form");
                    parameter_map.insert(
                        (location.to_string(), name.to_string()),
                        Parameter {
                            name: name.to_string(),
                            location: location.to_string(),
                            required: parameter.get("required").and_then(Value::as_bool).unwrap_or(false),
                            style,
                            explode,
                            schema: parameter.get("schema").cloned().unwrap_or(Value::Null),
                            description: string_value(parameter.get("description"), ""),
                            example: parameter
                                .get("example")
                                .or_else(|| parameter.pointer("/schema/example"))
                                .cloned(),
                        },
                    );
                }
            }
            let servers = details
                .get("servers")
                .map(|servers| server_urls(Some(servers)))
                .filter(|servers| !servers.is_empty())
                .unwrap_or_else(|| global_servers.clone());
            let tag = details
                .get("tags")
                .and_then(Value::as_array)
                .and_then(|tags| tags.first())
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_string();
            let responses = details
                .get("responses")
                .and_then(Value::as_object)
                .map(|responses| {
                    responses
                        .iter()
                        .filter_map(|(status, response)| {
                            let response = resolve_local_reference(document, response, &mut HashSet::new())?;
                            let headers = response
                                .get("headers")
                                .and_then(Value::as_object)
                                .map(|headers| {
                                    headers
                                        .iter()
                                        .map(|(name, header)| {
                                            (name.clone(), string_value(header.get("description"), ""))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            let content = response
                                .get("content")
                                .and_then(Value::as_object)
                                .map(|content| {
                                    content
                                        .iter()
                                        .map(|(media_type, media)| (media_type.clone(), media.clone()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            Some(Response {
                                status: status.clone(),
                                description: string_value(response.get("description"), ""),
                                headers,
                                content,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let secured = details
                .get("security")
                .and_then(Value::as_array)
                .map(|security| !security.is_empty())
                .unwrap_or_else(|| global_security.is_some_and(|security| !security.is_empty()));
            operations.push(Operation {
                method: method.to_uppercase(),
                path: path.clone(),
                tag,
                summary: string_value(details.get("summary"), ""),
                description: string_value(details.get("description"), ""),
                operation_id: string_value(details.get("operationId"), ""),
                deprecated: details.get("deprecated").and_then(Value::as_bool).unwrap_or(false),
                secured,
                servers,
                parameters: parameter_map.into_values().collect(),
                request_body: details
                    .get("requestBody")
                    .and_then(|body| resolve_local_reference(document, body, &mut HashSet::new())),
                responses,
                external_docs: external_docs_url(details),
            });
        }
    }
    operations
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
        &[],
        &[],
    )
}

pub fn build_request_with_extras(
    operation: &Operation,
    server: &str,
    parameter_values: &str,
    body: &str,
    content_type: &str,
    auth: AuthInput<'_>,
    extra_query: &[(String, String)],
    extra_headers: &[(String, String)],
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
        let value = values.get(&qualified).or_else(|| values.get(&parameter.name));
        let Some(value) = value else {
            if parameter.required {
                return Err(format!("Missing required {} parameter `{}`", parameter.location, parameter.name));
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
                cookies.extend(serialized_pairs.into_iter().map(|(name, value)| {
                    format!("{}={}", name, encode_cookie_value(&value))
                }));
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
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    url = format!("{}{}", url.trim_end_matches('/'), path);
    let mut url = Url::parse(&url).map_err(|error| format!("Invalid request URL: {error}"))?;
    let mut request_headers = Vec::new();
    for (name, value) in headers {
        request_headers.push((
            HeaderName::from_bytes(name.as_bytes()).map_err(|error| format!("Invalid header name: {error}"))?,
            HeaderValue::from_str(&value).map_err(|error| format!("Invalid header value: {error}"))?,
        ));
    }
    match auth {
        AuthInput::None => {}
        AuthInput::Bearer(token) if !token.trim().is_empty() => {
            let value = format!("Bearer {}", token.trim());
            request_headers.push((
                HeaderName::from_static("authorization"),
                HeaderValue::from_str(&value).map_err(|error| format!("Invalid bearer token: {error}"))?,
            ));
        }
        AuthInput::Basic(credentials) if !credentials.is_empty() => {
            if !credentials.contains(':') {
                return Err("Basic auth must use username:password format".to_string());
            }
            let value = format!("Basic {}", STANDARD.encode(credentials));
            request_headers.push((
                HeaderName::from_static("authorization"),
                HeaderValue::from_str(&value).map_err(|error| format!("Invalid basic credentials: {error}"))?,
            ));
        }
        AuthInput::ApiKey { location, name, value } if !value.is_empty() => {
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
    for (name, value) in extra_query {
        if !name.trim().is_empty() {
            query.push((name.clone(), value.clone()));
        }
    }
    for (name, value) in extra_headers {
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
            HeaderValue::from_str(&cookies.join("; ")).map_err(|error| format!("Invalid cookie value: {error}"))?,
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
    if body.is_some() && !request_headers.iter().any(|(name, _)| name == "content-type") {
        let content_type = if content_type.trim().is_empty() {
            "application/json"
        } else {
            content_type.trim()
        };
        request_headers.push((
            HeaderName::from_static("content-type"),
            HeaderValue::from_str(content_type).map_err(|error| format!("Invalid content type: {error}"))?,
        ));
    }
    let method = Method::from_bytes(operation.method.as_bytes())
        .map_err(|error| format!("Unsupported HTTP method: {error}"))?;
    let safe_url = safe_request_url(&url, &sensitive_path_values);
    Ok(BuiltRequest { method, url, safe_url, headers: request_headers, body })
}

pub fn curl_snippet(request: &BuiltRequest) -> String {
    let mut snippet = format!(
        "curl -X {} '{}'",
        request.method,
        request.safe_url
    );
    for (name, value) in &request.headers {
        let value = if is_sensitive_name(name.as_str()) {
            "<REDACTED>".to_string()
        } else {
            value.to_str().unwrap_or("<binary>").to_string()
        };
        snippet.push_str(&format!(" \\\n  -H '{}'", shell_quote(&format!("{name}: {value}"))));
    }
    if let Some(body) = &request.body {
        let body = redact_json_body(body).unwrap_or_else(|| "<BODY OMITTED>".to_string());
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
    let safe_body = request.body.as_deref().and_then(redact_json_body);
    let body = safe_body
        .as_deref()
        .map(|body| format!(", data={}", serde_json::to_string(body).unwrap_or_default()))
        .unwrap_or_default();
    let python = format!(
        "import requests\nresponse = requests.request({}, {}, headers={}{} )\nprint(response.status_code, response.text)",
        serde_json::to_string(request.method.as_str()).unwrap_or_default(),
        serde_json::to_string(&url).unwrap_or_default(),
        serde_json::to_string(&headers).unwrap_or_default(),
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
    vec![
        ("curl", curl_snippet(request)),
        ("PowerShell", powershell),
        ("Python", python),
    ]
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
        for index in 1..segments.len() {
            if is_sensitive_name(&segments[index - 1]) || looks_like_path_token(&segments[index]) {
                safe_segments[index] = "%3CREDACTED%3E".to_string();
            }
        }
        let prefix = &redacted[..url::Position::BeforePath];
        let suffix = &redacted[url::Position::AfterPath..];
        redacted = Url::parse(&format!("{prefix}{}{suffix}", safe_segments.join("/")))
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

pub fn schema_lines(name: &str, schema: &Value, schemas: &[(String, Value)]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut visited = vec![name.to_string()];
    render_schema(name, schema, 0, schemas, &mut visited, &mut lines);
    lines
}

pub fn operation_schema_references(operation: &Operation) -> Vec<String> {
    let mut references = Vec::new();
    for parameter in &operation.parameters {
        collect_schema_references(&parameter.schema, &mut references);
    }
    if let Some(request_body) = &operation.request_body {
        collect_schema_references(request_body, &mut references);
    }
    for response in &operation.responses {
        for (_, content) in &response.content {
            collect_schema_references(content, &mut references);
        }
    }
    references.sort();
    references.dedup();
    references
}

fn collect_schema_references(value: &Value, references: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(Value::as_str)
                && let Some(name) = reference.strip_prefix("#/components/schemas/")
            {
                references.push(name.replace("~1", "/").replace("~0", "~"));
            }
            for value in object.values() {
                collect_schema_references(value, references);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_schema_references(value, references);
            }
        }
        _ => {}
    }
}

fn render_schema(
    name: &str,
    schema: &Value,
    depth: usize,
    schemas: &[(String, Value)],
    visited: &mut Vec<String>,
    lines: &mut Vec<String>,
) {
    if lines.len() >= 250 {
        return;
    }
    let indent = "  ".repeat(depth.min(12));
    let reference = schema.get("$ref").and_then(Value::as_str);
    let type_name = schema.get("type").and_then(Value::as_str).unwrap_or("object");
    let mut details = type_name.to_string();
    if let Some(format) = schema.get("format").and_then(Value::as_str) {
        details.push_str(&format!(" ({format})"));
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        details.push_str(&format!(" enum [{}]", values.iter().map(value_label).collect::<Vec<_>>().join(", ")));
    }
    if let Some(default) = schema.get("default") {
        details.push_str(&format!(" default {}", value_label(default)));
    }
    lines.push(format!("{indent}{name}: {details}"));
    if let Some(reference) = reference {
        lines.push(format!("{indent}  → {reference}"));
        let target = reference
            .strip_prefix("#/components/schemas/")
            .map(|name| name.replace("~1", "/").replace("~0", "~"));
        let Some(target) = target else {
            return;
        };
        if visited.contains(&target) {
            lines.push(format!("{indent}  (cycle omitted)"));
            return;
        }
        let Some((_, target_schema)) = schemas.iter().find(|(schema_name, _)| schema_name == &target) else {
            return;
        };
        if depth >= 8 {
            lines.push(format!("{indent}  (depth limit)"));
            return;
        }
        visited.push(target.clone());
        render_schema(&target, target_schema, depth + 1, schemas, visited, lines);
        visited.pop();
        return;
    }
    if depth >= 8 {
        lines.push(format!("{indent}  (depth limit)"));
        return;
    }
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (property, value) in properties {
            let marker = if required.contains(&property.as_str()) { " *" } else { "" };
            render_schema(&format!("{property}{marker}"), value, depth + 1, schemas, visited, lines);
        }
    }
    if let Some(items) = schema.get("items") {
        render_schema("items", items, depth + 1, schemas, visited, lines);
    }
    for composition in ["allOf", "oneOf", "anyOf"] {
        if let Some(compositions) = schema.get(composition).and_then(Value::as_array) {
            for (index, child) in compositions.iter().enumerate() {
                render_schema(&format!("{composition}[{index}]"), child, depth + 1, schemas, visited, lines);
            }
        }
    }
}

pub fn media_type_example(media: &Value, schemas: &[(String, Value)]) -> Option<Value> {
    if let Some(example) = media.get("example") {
        return Some(example.clone());
    }
    if let Some(examples) = media.get("examples").and_then(Value::as_object) {
        if let Some(value) = examples.values().find_map(|example| example.get("value")) {
            return Some(value.clone());
        }
    }
    example_from_schema(media.get("schema")?, schemas, &mut Vec::new(), 0)
}

fn example_from_schema(
    schema: &Value,
    schemas: &[(String, Value)],
    visited: &mut Vec<String>,
    depth: usize,
) -> Option<Value> {
    if depth >= 8 {
        return None;
    }
    if let Some(example) = schema.get("example") {
        return Some(example.clone());
    }
    if let Some(value) = schema.get("default") {
        return Some(value.clone());
    }
    if let Some(value) = schema.get("const") {
        return Some(value.clone());
    }
    if let Some(value) = schema
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|values| values.first())
    {
        return Some(value.clone());
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        let target = reference
            .strip_prefix("#/components/schemas/")?
            .replace("~1", "/")
            .replace("~0", "~");
        if visited.contains(&target) {
            return None;
        }
        let (_, target_schema) = schemas.iter().find(|(name, _)| name == &target)?;
        visited.push(target);
        let value = example_from_schema(target_schema, schemas, visited, depth + 1);
        visited.pop();
        return value;
    }
    if let Some(compositions) = schema.get("allOf").and_then(Value::as_array) {
        let mut object = serde_json::Map::new();
        for child in compositions {
            if let Some(Value::Object(properties)) =
                example_from_schema(child, schemas, visited, depth + 1)
            {
                object.extend(properties);
            }
        }
        if !object.is_empty() {
            return Some(Value::Object(object));
        }
        return compositions
            .first()
            .and_then(|child| example_from_schema(child, schemas, visited, depth + 1));
    }
    for composition in ["oneOf", "anyOf"] {
        if let Some(compositions) = schema.get(composition).and_then(Value::as_array) {
            if let Some(value) = compositions
                .iter()
                .find_map(|child| example_from_schema(child, schemas, visited, depth + 1))
            {
                return Some(value);
            }
        }
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        let mut object = serde_json::Map::new();
        for (name, property) in properties {
            if property.get("readOnly").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let value = example_from_schema(property, schemas, visited, depth + 1)
                .unwrap_or(Value::Null);
            object.insert(name.clone(), value);
        }
        return Some(Value::Object(object));
    }
    match schema.get("type").and_then(Value::as_str).unwrap_or("string") {
        "object" => Some(Value::Object(serde_json::Map::new())),
        "array" => {
            let item = schema
                .get("items")
                .and_then(|items| example_from_schema(items, schemas, visited, depth + 1));
            Some(Value::Array(item.into_iter().collect()))
        }
        "integer" | "number" => Some(Value::from(0)),
        "boolean" => Some(Value::Bool(false)),
        "null" => Some(Value::Null),
        _ => Some(Value::String("string".to_string())),
    }
}

pub fn format_example_for_media_type(
    media_type: &str,
    value: &Value,
    schema: Option<&Value>,
) -> String {
    let media_type = media_type.to_ascii_lowercase();
    if media_type.contains("xml") {
        let root = xml_root_name(schema);
        let mut output = String::new();
        write_xml_value(&root, value, 0, &mut output);
        output
    } else if media_type.contains("x-www-form-urlencoded") {
        match value {
            Value::Object(object) => {
                let mut serializer = url::form_urlencoded::Serializer::new(String::new());
                for (name, value) in object {
                    match value {
                        Value::Array(values) => {
                            for value in values {
                                serializer.append_pair(name, &example_scalar_text(value));
                            }
                        }
                        _ => {
                            serializer.append_pair(name, &example_scalar_text(value));
                        }
                    }
                }
                serializer.finish()
            }
            _ => example_scalar_text(value),
        }
    } else if media_type.starts_with("text/") || media_type.contains("octet-stream") {
        value
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string()))
    } else {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    }
}

fn xml_root_name(schema: Option<&Value>) -> String {
    let Some(schema) = schema else {
        return "request".to_string();
    };
    if let Some(name) = schema
        .get("xml")
        .and_then(|xml| xml.get("name"))
        .and_then(Value::as_str)
    {
        return name.to_string();
    }
    schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference.rsplit('/').next())
        .map(|name| name.replace("~1", "/").replace("~0", "~"))
        .unwrap_or_else(|| "request".to_string())
}

fn write_xml_value(name: &str, value: &Value, depth: usize, output: &mut String) {
    let indent = "  ".repeat(depth.min(12));
    match value {
        Value::Object(object) if !object.is_empty() => {
            output.push_str(&format!("{indent}<{name}>"));
            for (key, value) in object {
                output.push('\n');
                write_xml_value(key, value, depth + 1, output);
            }
            output.push_str(&format!("\n{indent}</{name}>"));
        }
        Value::Array(values) if !values.is_empty() => {
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    output.push('\n');
                }
                write_xml_value(name, value, depth, output);
            }
        }
        Value::Object(_) | Value::Array(_) | Value::Null => {
            output.push_str(&format!("{indent}<{name}/>"));
        }
        Value::String(text) => {
            output.push_str(&format!("{indent}<{name}>{}</{name}>", escape_xml(text)));
        }
        other => {
            output.push_str(&format!("{indent}<{name}>{other}</{name}>"));
        }
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn example_scalar_text(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

fn server_urls(servers: Option<&Value>) -> Vec<String> {
    servers
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|server| server.get("url").and_then(Value::as_str).map(|url| {
            let mut url = url.to_string();
            if let Some(variables) = server.get("variables").and_then(Value::as_object) {
                for (name, variable) in variables {
                    if let Some(value) = variable.get("default").and_then(Value::as_str) {
                        url = url.replace(&format!("{{{name}}}"), value);
                    }
                }
            }
            url
        }))
        .collect()
}

fn string_value(value: Option<&Value>, fallback: &str) -> String {
    value.and_then(Value::as_str).unwrap_or(fallback).to_string()
}

fn parameter_string(value: &Value) -> String {
    value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string())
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

fn serialize_parameter(parameter: &Parameter, value: &Value) -> Result<(String, Vec<(String, String)>), String> {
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
            let separator = if parameter.style == "spaceDelimited" { " " } else { "|" };
            if !matches!(value, Value::Array(_)) {
                return Err(format!("{} parameter `{name}` must be an array", parameter.style));
            }
            Ok((
                String::new(),
                vec![(name.clone(), joined(separator))],
            ))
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

fn value_label(value: &Value) -> String {
    value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string())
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

fn shell_quote(value: &str) -> String {
    value.replace('\'', "'\\''")
}

fn powershell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn is_sensitive_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['-', '_'], "");
    name == "cookie"
        || name == "setcookie"
        || name.contains("authorization")
        || name.contains("token")
        || name.contains("secret")
        || name.contains("password")
        || name.contains("apikey")
        || name.contains("key")
        || name.contains("credential")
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

fn redact_json_body(body: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::{
        api_info, build_request, build_request_with_extras, curl_snippet,
        format_example_for_media_type, media_type_example,
        operation_schema_references, operations, redact_sensitive_url, request_snippets,
        schema_lines, AuthInput,
    };
    use serde_json::json;

    #[test]
    fn extracts_operation_metadata_and_inherits_path_parameters() {        let spec = json!({
            "info": {"title": "Pet API", "version": "1.0"},
            "servers": [{"url": "https://{region}.example.test/v1", "variables": {"region": {"default": "us"}}}],
            "paths": {"/pets/{id}": {
                "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": "integer"}}],
                "get": {"summary": "Get a pet", "responses": {"200": {
                    "description": "OK",
                    "headers": {"X-Rate-Limit": {"description": "Remaining calls"}},
                    "content": {"application/json": {"schema": {"type": "object"}}}
                }}}
            }}
        });
        let info = api_info(&spec);
        assert_eq!(info.title, "Pet API");
        assert_eq!(info.servers[0], "https://us.example.test/v1");
        let operations = operations(&spec);
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].parameters[0].name, "id");
        assert_eq!(operations[0].responses[0].status, "200");
        assert_eq!(operations[0].responses[0].headers[0].0, "X-Rate-Limit");
        assert!(operations[0].responses[0].content[0].1.get("schema").is_some());
    }

    #[test]
    fn collects_nested_schema_references_from_operation_inputs_and_outputs() {
        let spec = json!({
            "paths": {"/pets/{id}": {
                "get": {
                    "parameters": [{
                        "name": "id",
                        "in": "path",
                        "required": true,
                        "schema": {"$ref": "#/components/schemas/Pet"}
                    }],
                    "responses": {"200": {
                        "description": "OK",
                        "content": {"application/json": {"schema": {
                            "type": "array",
                            "items": {"$ref": "#/components/schemas/Pet~1Record"}
                        }}}
                    }}
                },
                "post": {
                    "requestBody": {
                        "content": {"application/json": {"schema": {
                            "$ref": "#/components/schemas/Pet"
                        }}}
                    },
                    "responses": {}
                }
            }}
        });
        let operations = operations(&spec);

        assert_eq!(
            operation_schema_references(&operations[0]),
            vec!["Pet".to_string(), "Pet/Record".to_string()]
        );
        assert_eq!(operation_schema_references(&operations[1]), vec!["Pet"]);
    }

    #[test]
    fn resolves_local_parameter_refs_and_serializes_parameter_styles() {
        let spec = json!({
            "components": {"parameters": {
                "Labels": {
                    "name": "labels",
                    "in": "query",
                    "style": "form",
                    "explode": true,
                    "schema": {"type": "array"}
                },
                "Filter": {
                    "name": "filter",
                    "in": "query",
                    "style": "deepObject",
                    "explode": true,
                    "schema": {"type": "object"}
                }
            }},
            "paths": {"/items": {"get": {"parameters": [
                {"$ref": "#/components/parameters/Labels"},
                {"$ref": "#/components/parameters/Filter"}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"labels":["red","blue"],"filter":{"role":"admin","active":true}}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert_eq!(
            request.url.query().unwrap(),
            "filter%5Brole%5D=admin&filter%5Bactive%5D=true&labels=red&labels=blue"
        );
    }

    #[test]
    fn serializes_space_delimited_query_arrays() {
        let spec = json!({
            "paths": {"/items": {"get": {"parameters": [{
                "name": "colors",
                "in": "query",
                "style": "spaceDelimited",
                "schema": {"type": "array"}
            }]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"colors":["red","blue"]}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert_eq!(
            request
                .url
                .query_pairs()
                .find(|(name, _)| name == "colors")
                .unwrap()
                .1,
            "red blue"
        );
    }

    #[test]
    fn path_styles_keep_delimiters_separate_from_parameter_values() {
        let spec = json!({
            "paths": {"/items/{tags}/{id}": {"get": {"parameters": [
                {"name": "tags", "in": "path", "required": true, "schema": {"type": "array"}},
                {"name": "id", "in": "path", "required": true, "schema": {"type": "string"}}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"tags":["red","blue"],"id":"a,b"}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert_eq!(request.url.path(), "/items/red,blue/a%2Cb");
    }

    #[test]
    fn extracts_tag_descriptions_and_operation_security() {
        let spec = json!({
            "info": {"title": "Pet API", "version": "1.0"},
            "tags": [{"name": "pet", "description": "Everything about your Pets"}],
            "security": [{"petstore_auth": ["read:pets"]}],
            "paths": {
                "/pets": {"get": {"tags": ["pet"]}},
                "/login": {"post": {"tags": ["user"], "security": []}}
            }
        });
        let info = api_info(&spec);
        assert_eq!(info.tags.len(), 1);
        assert_eq!(info.tags[0].name, "pet");
        assert_eq!(info.tags[0].description, "Everything about your Pets");
        let operations = operations(&spec);
        assert!(operations.iter().find(|operation| operation.path == "/pets").unwrap().secured);
        assert!(!operations.iter().find(|operation| operation.path == "/login").unwrap().secured);
    }

    #[test]
    fn builds_encoded_request_and_redacts_auth_in_curl_snippet() {
        let spec = json!({
            "paths": {"/pets/{id}": {"get": {"parameters": [
                {"name": "id", "in": "path", "required": true},
                {"name": "verbose", "in": "query"},
                {"name": "X-Trace", "in": "header"}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test/api",
            r#"{"path.id":"a/b","query.verbose":true,"header.X-Trace":"trace"}"#,
            "",
            "",
            AuthInput::Bearer("top-secret"),
        )
        .unwrap();
        assert_eq!(request.url.as_str(), "https://example.test/api/pets/a%2Fb?verbose=true");
        assert!(request.headers.iter().any(|(name, _)| name == "x-trace"));
        assert!(!curl_snippet(&request).contains("top-secret"));
        assert!(curl_snippet(&request).contains("<REDACTED>"));
    }

    #[test]
    fn rejects_missing_required_parameters_and_unsupported_servers() {
        let spec = json!({"paths": {"/pets/{id}": {"get": {"parameters": [
            {"name": "id", "in": "path", "required": true}
        ]}}}});
        let operation = operations(&spec).remove(0);
        assert!(build_request(&operation, "https://example.test", "{}", "", "", AuthInput::None)
            .unwrap_err()
            .contains("Missing required path parameter"));
        assert!(build_request(&operation, "file:///tmp", r#"{"id":1}"#, "", "", AuthInput::None)
            .unwrap_err()
            .contains("Only HTTP and HTTPS"));
    }

    #[test]
    fn renders_nested_schema_with_required_fields_and_cycle_safe_references() {
        let schema = json!({
            "type": "object", "required": ["id"],
            "properties": {"id": {"type": "integer", "format": "int64"}, "friend": {"$ref": "#/components/schemas/Pet"}}
        });
        let lines = schema_lines("Pet", &schema, &[("Pet".to_string(), schema.clone())]);
        assert!(lines.iter().any(|line| line.contains("id *: integer (int64)")));
        assert!(lines.iter().any(|line| line.contains("cycle omitted")));
    }

    #[test]
    fn redacts_sensitive_query_parameters_and_json_body_fields() {
        let url = url::Url::parse("https://example.test?api_key=secret&limit=5").unwrap();
        let redacted = redact_sensitive_url(&url);
        assert!(redacted.contains("api_key=%3CREDACTED%3E"));
        assert!(redacted.contains("limit=5"));
        let spec = json!({"paths": {"/login": {"post": {}}}});
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            "{}",
            r#"{"username":"alice","password":"secret"}"#,
            "application/json",
            AuthInput::None,
        )
        .unwrap();
        let snippet = curl_snippet(&request);
        assert!(snippet.contains("<REDACTED>"));
        assert!(!snippet.contains("secret"));
    }

    #[test]
    fn redacts_userinfo_and_sensitive_path_values_in_import_urls() {
        let url = url::Url::parse(
            "https://alice:password@example.test/v1/access_token/super-secret?api_key=query-secret#token=fragment-secret",
        )
        .unwrap();
        let redacted = redact_sensitive_url(&url);
        assert!(!redacted.contains("alice"));
        assert!(!redacted.contains("password"));
        assert!(!redacted.contains("super-secret"));
        assert!(!redacted.contains("query-secret"));
        assert!(!redacted.contains("fragment-secret"));
        assert!(redacted.contains("REDACTED"));
    }

    #[test]
    fn supports_basic_and_api_key_auth_without_exposing_credentials_in_snippets() {
        let spec = json!({"paths": {"/private": {"get": {}}}});
        let operation = operations(&spec).remove(0);
        let api_key = build_request(
            &operation,
            "https://example.test",
            "{}",
            "",
            "",
            AuthInput::ApiKey {
                location: "query",
                name: "api_key",
                value: "query-secret",
            },
        )
        .unwrap();
        assert!(api_key.url.as_str().contains("api_key=query-secret"));
        assert!(request_snippets(&api_key)
            .iter()
            .all(|(_, snippet)| !snippet.contains("query-secret")));

        let basic = build_request(
            &operation,
            "https://example.test",
            "{}",
            "",
            "",
            AuthInput::Basic("alice:password"),
        )
        .unwrap();
        assert!(basic.headers.iter().any(|(name, value)| {
            name == "authorization" && value.to_str().unwrap().starts_with("Basic ")
        }));
        assert!(request_snippets(&basic)
            .iter()
            .all(|(_, snippet)| !snippet.contains("password")));
    }

    #[test]
    fn redacts_sensitive_path_parameters_in_all_generated_urls() {
        let spec = json!({
            "paths": {"/sessions/{access_token}": {"get": {"parameters": [
                {"name": "access_token", "in": "path", "required": true}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"path.access_token":"super-secret"}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert!(request.url.as_str().contains("super-secret"));
        assert!(!request.safe_url.contains("super-secret"));
        assert!(request.safe_url.contains("REDACTED"));
        assert!(request_snippets(&request)
            .iter()
            .all(|(_, snippet)| !snippet.contains("super-secret")));
    }

    #[test]
    fn enforces_required_request_body_and_uses_content_type_override() {
        let spec = json!({
            "paths": {"/items": {"post": {"requestBody": {
                "required": true,
                "content": {"application/json": {"schema": {"type": "object"}}}
            }}}}
        });
        let operation = operations(&spec).remove(0);
        assert!(build_request(
            &operation,
            "https://example.test",
            "{}",
            "",
            "",
            AuthInput::None
        )
        .unwrap_err()
        .contains("requires a request body"));

        let request = build_request(
            &operation,
            "https://example.test",
            "{}",
            r#"{"name":"new"}"#,
            "application/vnd.example+json",
            AuthInput::None,
        )
        .unwrap();
        assert!(request.headers.iter().any(|(name, value)| {
            name == "content-type" && value == "application/vnd.example+json"
        }));
    }

    #[test]
    fn adds_custom_query_and_headers_without_leaking_secrets_in_safe_url() {
        let spec = json!({"paths": {"/items": {"get": {"responses": {"200": {"description": "OK"}}}}}});
        let operation = operations(&spec).remove(0);
        let request = build_request_with_extras(
            &operation,
            "https://example.test",
            "{}",
            "",
            "",
            AuthInput::None,
            &[
                ("q".to_string(), "bruno".to_string()),
                ("api_key".to_string(), "super-secret".to_string()),
            ],
            &[("X-Request-Id".to_string(), "abc-123".to_string())],
        )
        .unwrap();
        assert!(request.url.as_str().contains("q=bruno"));
        assert!(request.url.as_str().contains("super-secret"));
        assert!(!request.safe_url.contains("super-secret"));
        assert!(request.safe_url.contains("REDACTED"));
        assert!(request.headers.iter().any(|(name, value)| {
            name.as_str() == "x-request-id" && value == "abc-123"
        }));
    }

    #[test]
    fn generates_request_examples_per_media_type() {
        let schemas = vec![
            (
                "Pet".to_string(),
                json!({
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "example": 10},
                        "name": {"type": "string", "example": "doggie"},
                        "tags": {"type": "array", "items": {"$ref": "#/components/schemas/Tag"}},
                        "status": {"type": "string", "enum": ["available", "pending"]}
                    }
                }),
            ),
            (
                "Tag".to_string(),
                json!({
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer"},
                        "name": {"type": "string"}
                    }
                }),
            ),
        ];
        let media = json!({"schema": {"$ref": "#/components/schemas/Pet"}});
        let example = media_type_example(&media, &schemas).unwrap();
        assert_eq!(example["id"], 10);
        assert_eq!(example["name"], "doggie");
        assert_eq!(example["status"], "available");
        assert_eq!(example["tags"][0]["id"], 0);

        let json_text =
            format_example_for_media_type("application/json", &example, media.get("schema"));
        assert!(json_text.contains("\"name\": \"doggie\""));

        let xml_text =
            format_example_for_media_type("application/xml", &example, media.get("schema"));
        assert!(xml_text.starts_with("<Pet>"));
        assert!(xml_text.contains("<name>doggie</name>"));

        let form_text = format_example_for_media_type(
            "application/x-www-form-urlencoded",
            &example,
            media.get("schema"),
        );
        assert!(form_text.contains("name=doggie"));
        assert!(form_text.contains("status=available"));
    }
}