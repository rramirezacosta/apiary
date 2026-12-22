//! OpenAPI metadata, server definitions, operations, webhooks, and reference resolution.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerVariable {
    pub name: String,
    pub default: String,
    pub enum_values: Vec<String>,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerInfo {
    pub url: String,
    pub description: String,
    pub variables: Vec<ServerVariable>,
}

impl ServerInfo {
    pub fn resolve(&self, overrides: &HashMap<String, String>) -> String {
        let mut resolved = self.url.clone();
        for var in &self.variables {
            let value = overrides
                .get(&var.name)
                .filter(|v| !v.is_empty())
                .map(String::as_str)
                .unwrap_or(var.default.as_str());
            resolved = resolved.replace(&format!("{{{}}}", var.name), value);
        }
        resolved
    }
}


#[derive(Clone, Debug, Default)]
pub struct ApiInfo {
    pub title: String,
    pub version: String,
    pub description: String,
    pub servers: Vec<String>,
    pub server_infos: Vec<ServerInfo>,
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
    pub is_webhook: bool,
    pub callbacks: Vec<String>,
    pub servers: Vec<String>,
    pub server_infos: Vec<ServerInfo>,
    pub parameters: Vec<Parameter>,
    pub request_body: Option<Value>,
    pub responses: Vec<Response>,
    /// `operation.externalDocs.url`
    pub external_docs: Option<String>,
    /// Set when the operation was synthesized from a gRPC method in a `.proto` document.
    pub grpc: Option<GrpcOperation>,
}

/// gRPC-specific metadata attached to preview operations from `.proto` documents.
#[derive(Clone, Debug)]
pub struct GrpcOperation {
    /// Canonical gRPC method path, `package.Service/Method`.
    pub method_path: String,
    pub input_type: String,
    pub output_type: String,
    pub streaming_label: String,
    /// The method accepts a stream of request messages (client/bidi streaming).
    pub client_streaming: bool,
}


pub fn api_info(document: &Value) -> ApiInfo {
    api_info_with_base(document, None)
}

pub fn api_info_with_base(document: &Value, base_path: Option<&Path>) -> ApiInfo {
    let info = document.get("info").unwrap_or(&Value::Null);
    let schemas = document
        .pointer("/components/schemas")
        .and_then(Value::as_object)
        .map(|schemas| {
            schemas
                .iter()
                .map(|(name, schema)| {
                    let resolved = resolve_reference_with_base(
                        document,
                        schema,
                        base_path,
                        &mut HashSet::new(),
                    )
                    .unwrap_or_else(|| schema.clone());
                    (name.clone(), resolved)
                })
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
    let server_infos = parse_server_infos(document.get("servers"));
    ApiInfo {
        title: string_value(info.get("title"), "Untitled API"),
        version: string_value(info.get("version"), ""),
        description: string_value(info.get("description"), ""),
        servers: server_urls(document.get("servers")),
        server_infos,
        tags,
        schemas,
        security_schemes,
        external_docs: external_docs_url(document).or_else(|| external_docs_url(info)),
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

fn resolve_reference_with_base(
    document: &Value,
    value: &Value,
    base_path: Option<&Path>,
    visited: &mut HashSet<String>,
) -> Option<Value> {
    let Some(reference) = value.get("$ref").and_then(Value::as_str) else {
        return Some(value.clone());
    };
    if !visited.insert(reference.to_string()) {
        return None;
    }
    let mut resolved = if let Some(pointer) = reference.strip_prefix('#') {
        let target = document.pointer(pointer)?;
        resolve_reference_with_base(document, target, base_path, visited)?
    } else if let Some(base) = base_path {
        crate::spec::resolve_external_file_ref(reference, base)?
    } else {
        visited.remove(reference);
        return None;
    };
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

#[cfg_attr(not(test), allow(dead_code))]
pub fn operations(document: &Value) -> Vec<Operation> {
    operations_with_base(document, None)
}

pub fn operations_with_base(document: &Value, base_path: Option<&Path>) -> Vec<Operation> {
    let global_servers = server_urls(document.get("servers"));
    let global_server_infos = parse_server_infos(document.get("servers"));
    let global_security = document.get("security").and_then(Value::as_array);
    let mut operations = Vec::new();
    for (section, is_webhook) in [("paths", false), ("webhooks", true)] {
        let Some(entries) = document.get(section).and_then(Value::as_object) else {
            continue;
        };
        for (path, path_item) in entries {
            let Some(path_item) = resolve_reference_with_base(
                document,
                path_item,
                base_path,
                &mut HashSet::new(),
            ) else {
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
                for parameter in common_parameters.iter().chain(
                    details
                        .get("parameters")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten(),
                ) {
                    let Some(parameter) = resolve_reference_with_base(
                        document,
                        parameter,
                        base_path,
                        &mut HashSet::new(),
                    ) else {
                        continue;
                    };
                    if let (Some(name), Some(location)) = (
                        parameter.get("name").and_then(Value::as_str),
                        parameter.get("in").and_then(Value::as_str),
                    ) {
                        let style = parameter
                            .get("style")
                            .and_then(Value::as_str)
                            .unwrap_or(if matches!(location, "query" | "cookie") {
                                "form"
                            } else {
                                "simple"
                            })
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
                                required: parameter
                                    .get("required")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false),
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
                let server_infos = details
                    .get("servers")
                    .map(|servers| parse_server_infos(Some(servers)))
                    .filter(|servers| !servers.is_empty())
                    .unwrap_or_else(|| global_server_infos.clone());
                let tag = details
                    .get("tags")
                    .and_then(Value::as_array)
                    .and_then(|tags| tags.first())
                    .and_then(Value::as_str)
                    .unwrap_or(if is_webhook { "Webhooks" } else { "default" })
                    .to_string();
                let callbacks = details
                    .get("callbacks")
                    .and_then(Value::as_object)
                    .map(|cbs| cbs.keys().cloned().collect())
                    .unwrap_or_default();
                let responses = details
                    .get("responses")
                    .and_then(Value::as_object)
                    .map(|responses| {
                        responses
                            .iter()
                            .filter_map(|(status, response)| {
                                let response = resolve_reference_with_base(
                                    document,
                                    response,
                                    base_path,
                                    &mut HashSet::new(),
                                )?;
                                let headers = response
                                    .get("headers")
                                    .and_then(Value::as_object)
                                    .map(|headers| {
                                        headers
                                            .iter()
                                            .map(|(name, header)| {
                                                (
                                                    name.clone(),
                                                    string_value(header.get("description"), ""),
                                                )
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
                                            .map(|(media_type, media)| {
                                                (media_type.clone(), media.clone())
                                            })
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
                    .unwrap_or_else(|| {
                        global_security.is_some_and(|security| !security.is_empty())
                    });
                operations.push(Operation {
                    method: method.to_uppercase(),
                    path: path.clone(),
                    tag,
                    summary: string_value(details.get("summary"), ""),
                    description: string_value(details.get("description"), ""),
                    operation_id: string_value(details.get("operationId"), ""),
                    deprecated: details
                        .get("deprecated")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    secured,
                    is_webhook,
                    callbacks,
                    servers,
                    server_infos,
                    parameters: parameter_map.into_values().collect(),
                    request_body: details.get("requestBody").and_then(|body| {
                        resolve_reference_with_base(
                            document,
                            body,
                            base_path,
                            &mut HashSet::new(),
                        )
                    }),
                    responses,
                    external_docs: external_docs_url(details),
                    grpc: None,
                });
            }
        }
    }
    operations
}


fn parse_server_infos(servers: Option<&Value>) -> Vec<ServerInfo> {
    servers
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|server| {
            let url = server.get("url").and_then(Value::as_str)?.to_string();
            let description = string_value(server.get("description"), "");
            let variables = server
                .get("variables")
                .and_then(Value::as_object)
                .map(|vars| {
                    vars.iter()
                        .map(|(name, def)| ServerVariable {
                            name: name.clone(),
                            default: string_value(def.get("default"), ""),
                            enum_values: def
                                .get("enum")
                                .and_then(Value::as_array)
                                .map(|vals| {
                                    vals.iter()
                                        .filter_map(Value::as_str)
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default(),
                            description: string_value(def.get("description"), ""),
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(ServerInfo {
                url,
                description,
                variables,
            })
        })
        .collect()
}

fn server_urls(servers: Option<&Value>) -> Vec<String> {
    parse_server_infos(servers)
        .into_iter()
        .map(|info| info.resolve(&HashMap::new()))
        .collect()
}

fn string_value(value: Option<&Value>, fallback: &str) -> String {
    value.and_then(Value::as_str).unwrap_or(fallback).to_string()
}

