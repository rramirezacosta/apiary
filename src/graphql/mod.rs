//! GraphQL document support: format detection, schema parsing, validation,
//! preview and request execution.
//!
//! GraphQL documents are recognized in two shapes:
//!
//! - SDL (`.graphql` / `.gql`) written by hand.
//! - Introspection results (`__schema`) exported as JSON or YAML, which are
//!   converted to the same in-memory schema before being analyzed.

pub(crate) mod lsp;
mod openapi;
mod parser;
mod schema;
pub(crate) mod subscription;

use std::collections::HashMap;

use serde_json::Value;

use crate::spec::{Analysis, Format, Severity};

pub(crate) use openapi::{is_graphql_operation, is_subscription_operation};
pub(crate) use parser::Pos;

/// Editor language identifier used for GraphQL SDL documents.
pub(crate) const LANGUAGE: &str = "graphql";

/// File extensions recognized as GraphQL documents.
pub(crate) const EXTENSIONS: &[&str] = &["graphql", "gql", "graphqls"];

/// Returns true when `source` should be analyzed as GraphQL rather than
/// OpenAPI: either the editor already knows it is SDL, or the document is an
/// introspection result.
pub(crate) fn should_analyze(source: &str, format: Format, language: &str) -> bool {
    language == LANGUAGE || looks_like_introspection(source, format)
}

/// Returns true when `source` is a GraphQL introspection result serialized as
/// JSON or YAML (`{ "__schema": … }` or `{ "data": { "__schema": … } }`).
pub(crate) fn looks_like_introspection(source: &str, format: Format) -> bool {
    parse_source(source, format)
        .as_ref()
        .is_some_and(has_introspection_schema)
}

/// Returns true when the value carries a GraphQL introspection `__schema`.
pub(crate) fn has_introspection_schema(value: &Value) -> bool {
    value.pointer("/__schema").is_some() || value.pointer("/data/__schema").is_some()
}

fn parse_source(source: &str, format: Format) -> Option<Value> {
    match format {
        Format::Json => serde_json::from_str::<Value>(source).ok(),
        Format::Yaml => serde_yaml::from_str::<Value>(source).ok(),
    }
}

/// Analyzes a GraphQL document, producing diagnostics and an OpenAPI-shaped
/// value that the existing preview and request tabs can consume.
pub(crate) fn analyze(source: &str, format: Format) -> Analysis {
    analyze_with_schema(source, format, None)
}

/// Like [`analyze`], but merges an attached SDL schema (fetched from an
/// endpoint) so operations can be checked and completed against it. Types
/// declared in the document itself take precedence.
pub(crate) fn analyze_with_schema(
    source: &str,
    format: Format,
    attached_schema: Option<&str>,
) -> Analysis {
    if let Some(value) = parse_source(source, format)
        && has_introspection_schema(&value)
    {
        return analyze_introspection(&value);
    }
    match parser::parse_sdl(source) {
        Ok(document) => {
            let executable_count = document.operations.len();
            let (mut schema, mut diagnostics) = schema::Schema::from_doc(document);
            // Locations are collected before merging: attached-schema positions
            // refer to a different document.
            let locations = schema.locations();
            if let Some(attached) = attached_schema.filter(|attached| !attached.trim().is_empty()) {
                match parser::parse_sdl(attached) {
                    Ok(attached_document) => {
                        let (attached, _) = schema::Schema::from_doc(attached_document);
                        schema.merge(attached);
                    }
                    Err(error) => diagnostics.push(schema::diagnostic(
                        Severity::Warning,
                        format!("Attached schema could not be parsed: {}", error.message),
                        Pos::default(),
                        Pos::default(),
                    )),
                }
            }
            diagnostics.extend(schema::validate(&schema));
            if executable_count > 0 {
                diagnostics.push(schema::diagnostic(
                    Severity::Info,
                    format!(
                        "Found {executable_count} executable GraphQL definition(s); they are listed as operations in the preview."
                    ),
                    Pos::default(),
                    Pos::default(),
                ));
            }
            Analysis {
                document: None,
                diagnostics,
                value: Some(schema.to_openapi()),
                locations,
                is_swagger2: false,
            }
        }
        Err(error) => Analysis {
            document: None,
            diagnostics: vec![schema::diagnostic(
                Severity::Error,
                format!("GraphQL syntax error: {}", error.message),
                error.pos,
                error.end,
            )],
            value: None,
            locations: HashMap::new(),
            is_swagger2: false,
        },
    }
}

fn analyze_introspection(value: &Value) -> Analysis {
    match schema::Schema::from_introspection(value) {
        Ok((schema, mut diagnostics)) => {
            diagnostics.extend(schema::validate(&schema));
            Analysis {
                document: None,
                diagnostics,
                value: Some(schema.to_openapi()),
                locations: schema.locations(),
                is_swagger2: false,
            }
        }
        Err(error) => Analysis {
            document: None,
            diagnostics: vec![schema::diagnostic(
                Severity::Error,
                format!("Could not read GraphQL introspection result: {error}"),
                Pos::default(),
                Pos::default(),
            )],
            value: None,
            locations: HashMap::new(),
            is_swagger2: false,
        },
    }
}

/// Pretty-prints GraphQL SDL. Returns `None` when the source cannot be parsed
/// or contains no type system definitions. Comments stay attached to the
/// definitions that follow them.
pub(crate) fn format_source(source: &str) -> Option<String> {
    let document = parser::parse_sdl(source).ok()?;
    if document.types.is_empty() {
        return None;
    }
    let (schema, _) = schema::Schema::from_doc(document);
    Some(schema.to_sdl())
}

/// Folds a variables-editor value into a GraphQL request envelope's
/// `variables` field. Empty variables leave the body untouched; invalid
/// variables are reported; a non-object body is returned unchanged.
pub(crate) fn merge_variables(body: &str, variables: &str) -> Result<String, String> {
    if variables.trim().is_empty() {
        return Ok(body.to_string());
    }
    let variables = serde_json::from_str::<Value>(variables)
        .map_err(|error| format!("Variables must be valid JSON: {error}"))?;
    let Ok(mut envelope) = serde_json::from_str::<Value>(body) else {
        return Ok(body.to_string());
    };
    if let Some(object) = envelope.as_object_mut() {
        object.insert("variables".to_string(), variables);
        Ok(envelope.to_string())
    } else {
        Ok(body.to_string())
    }
}

/// Merges `argument.*` parameter values from the request-tab argument rows
/// into a GraphQL envelope's `variables` object. Argument rows win over values
/// typed directly in the variables editor.
pub(crate) fn merge_argument_values(body: &str, parameter_values: &str) -> String {
    let Ok(parameters) = serde_json::from_str::<Value>(parameter_values) else {
        return body.to_string();
    };
    let Some(parameters) = parameters.as_object() else {
        return body.to_string();
    };
    let Ok(mut envelope) = serde_json::from_str::<Value>(body) else {
        return body.to_string();
    };
    let Some(object) = envelope.as_object_mut() else {
        return body.to_string();
    };
    let mut variables = object
        .get("variables")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut changed = false;
    for (key, value) in parameters {
        if let Some(path) = key.strip_prefix("argument.") {
            let segments = path.split('.').collect::<Vec<_>>();
            insert_variable_path(&mut variables, &segments, value.clone());
            changed = true;
        }
    }
    if changed {
        object.insert("variables".to_string(), Value::Object(variables));
        envelope.to_string()
    } else {
        body.to_string()
    }
}

/// Inserts `value` at a dotted path, creating intermediate objects and arrays
/// (a numeric segment addresses a list index).
fn insert_variable_path(
    object: &mut serde_json::Map<String, Value>,
    segments: &[&str],
    value: Value,
) {
    let Some((first, rest)) = segments.split_first() else {
        return;
    };
    if rest.is_empty() {
        object.insert(first.to_string(), value);
        return;
    }
    if rest[0].parse::<usize>().is_ok() {
        let entry = object
            .entry(first.to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !entry.is_array() {
            *entry = Value::Array(Vec::new());
        }
        if let Some(array) = entry.as_array_mut() {
            insert_array_path(array, rest, value);
        }
    } else {
        let entry = object
            .entry(first.to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(serde_json::Map::new());
        }
        if let Some(child) = entry.as_object_mut() {
            insert_variable_path(child, rest, value);
        }
    }
}

const MAX_VARIABLE_ARRAY_INDEX: usize = 1024;

fn insert_array_path(array: &mut Vec<Value>, segments: &[&str], value: Value) {
    let Some((first, rest)) = segments.split_first() else {
        return;
    };
    let Ok(index) = first.parse::<usize>() else {
        return;
    };
    if index > MAX_VARIABLE_ARRAY_INDEX {
        return;
    }
    while array.len() <= index {
        array.push(Value::Null);
    }
    if rest.is_empty() {
        array[index] = value;
        return;
    }
    if rest[0].parse::<usize>().is_ok() {
        if !array[index].is_array() {
            array[index] = Value::Array(Vec::new());
        }
        if let Some(child) = array[index].as_array_mut() {
            insert_array_path(child, rest, value);
        }
    } else {
        if !array[index].is_object() {
            array[index] = Value::Object(serde_json::Map::new());
        }
        if let Some(child) = array[index].as_object_mut() {
            insert_variable_path(child, rest, value);
        }
    }
}

/// Converts a GraphQL JSON envelope into a GET URL: `query`, `operationName`,
/// `variables` and `extensions` (used by persisted queries) become query
/// parameters.
pub(crate) fn get_request_url(server: &str, body: &str) -> Result<String, String> {
    let envelope = serde_json::from_str::<Value>(body)
        .map_err(|error| format!("The request body must be a JSON object: {error}"))?;
    let object = envelope
        .as_object()
        .ok_or_else(|| "The request body must be a JSON object".to_string())?;
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for key in ["query", "operationName", "variables", "extensions"] {
        let Some(value) = object.get(key) else {
            continue;
        };
        let text = match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        serializer.append_pair(key, &text);
    }
    let query = serializer.finish();
    if query.is_empty() {
        return Err("The request body has no GraphQL fields to send".to_string());
    }
    let base = server.trim_end_matches(['?', '&']);
    let separator = if base.contains('?') { '&' } else { '?' };
    Ok(format!("{base}{separator}{query}"))
}

/// A file referenced from the variables editor with `{ "__file": "path" }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GraphqlUpload {
    /// Multipart part name (`"0"`, `"1"`, …).
    pub part: String,
    /// JSON path of the variable, e.g. `variables.avatar`.
    pub variable_path: String,
    pub file: String,
}

/// Replaces every `{ "__file": "path" }` marker in `variables` with `null` and
/// returns the uploads to send with a GraphQL multipart request.
pub(crate) fn extract_uploads(variables: &mut Value) -> Vec<GraphqlUpload> {
    let mut uploads = Vec::new();
    collect_upload_markers(variables, "variables", &mut uploads);
    uploads
}

fn collect_upload_markers(value: &mut Value, path: &str, uploads: &mut Vec<GraphqlUpload>) {
    let file_marker = value
        .get("__file")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(file) = file_marker {
        uploads.push(GraphqlUpload {
            part: uploads.len().to_string(),
            variable_path: path.to_string(),
            file,
        });
        *value = Value::Null;
        return;
    }
    match value {
        Value::Object(object) => {
            for (key, child) in object.iter_mut() {
                collect_upload_markers(child, &format!("{path}.{key}"), uploads);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter_mut().enumerate() {
                collect_upload_markers(child, &format!("{path}.{index}"), uploads);
            }
        }
        _ => {}
    }
}

/// SHA-256 of a query, hex encoded, for automatic persisted queries.
pub(crate) fn persisted_query_hash(query: &str) -> String {
    use sha2::{Digest as _, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(query.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Prepared automatic-persisted-query envelopes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersistedQueryRequest {
    pub hash: String,
    /// Envelope without the operation text (the first, hash-only attempt).
    pub hash_only: String,
    /// Envelope with the operation text (the fallback attempt).
    pub full: String,
}

/// Adds `extensions.persistedQuery` to a GraphQL envelope and prepares both
/// the hash-only and full request bodies.
pub(crate) fn persisted_query_request(body: &str) -> Result<PersistedQueryRequest, String> {
    let mut envelope = serde_json::from_str::<Value>(body)
        .map_err(|error| format!("The request body must be a JSON object: {error}"))?;
    let query = envelope
        .get("query")
        .and_then(Value::as_str)
        .ok_or_else(|| "The request body must contain a `query` field".to_string())?
        .to_string();
    let hash = persisted_query_hash(&query);
    let object = envelope
        .as_object_mut()
        .ok_or_else(|| "The request body must be a JSON object".to_string())?;
    let extensions = object
        .entry("extensions".to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if let Some(extensions) = extensions.as_object_mut() {
        extensions.insert(
            "persistedQuery".to_string(),
            serde_json::json!({ "version": 1, "sha256Hash": hash }),
        );
    }
    let full = envelope.to_string();
    let mut hash_only_value = envelope;
    if let Some(object) = hash_only_value.as_object_mut() {
        object.remove("query");
    }
    Ok(PersistedQueryRequest {
        hash,
        hash_only: hash_only_value.to_string(),
        full,
    })
}

/// True when a GraphQL response says the persisted hash is not registered yet.
pub(crate) fn persisted_query_not_found(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("persistedquerynotfound") || lower.contains("persisted_query_not_found")
}

/// Appends the types (and missing root types/directives) of an attached schema
/// that the source document does not declare yet. Returns `None` when either
/// side does not parse or nothing is missing. The original text, including
/// executable operations and comments, is preserved.
pub(crate) fn merge_schema_into_source(source: &str, attached: &str) -> Option<String> {
    let document = parser::parse_sdl(source).ok()?;
    let (main_schema, _) = schema::Schema::from_doc(document);
    let attached_document = parser::parse_sdl(attached).ok()?;
    let (attached_schema, _) = schema::Schema::from_doc(attached_document);
    let mut missing = schema::Schema::default();
    for (name, named) in attached_schema.types {
        if !main_schema.types.contains_key(&name) {
            missing.types.insert(name, named);
        }
    }
    if main_schema.query.is_none() {
        missing.query = attached_schema.query;
    }
    if main_schema.mutation.is_none() {
        missing.mutation = attached_schema.mutation;
    }
    if main_schema.subscription.is_none() {
        missing.subscription = attached_schema.subscription;
    }
    missing.directives = attached_schema
        .directives
        .into_iter()
        .filter(|directive| {
            !main_schema
                .directives
                .iter()
                .any(|existing| existing.name == directive.name)
        })
        .collect();
    if missing.types.is_empty()
        && missing.query.is_none()
        && missing.mutation.is_none()
        && missing.subscription.is_none()
        && missing.directives.is_empty()
    {
        return None;
    }
    let sdl = missing.to_sdl();
    Some(format!("{}\n\n{}", source.trim_end(), sdl.trim_end()))
}

/// Fetches a GraphQL introspection result from an endpoint with the supplied
/// extra headers (auth, cookies, …).
pub(crate) async fn fetch_introspection(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
) -> Result<String, String> {
    let mut request = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::ACCEPT, "application/json");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = request
        .body(serde_json::json!({ "query": INTROSPECTION_QUERY }).to_string())
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| error.without_url().to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {status}: {}", body.trim()));
    }
    Ok(body)
}

/// Adds an upload marker at a dotted variables path (`avatar` or
/// `variables.filter.avatar`).
pub(crate) fn add_upload_marker(variables: &mut Value, path: &str, file: &str) {
    let path = path.trim();
    let path = path.strip_prefix("variables.").unwrap_or(path);
    let segments = path
        .split('.')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();
    if segments.is_empty() {
        return;
    }
    if let Some(object) = variables.as_object_mut() {
        insert_variable_path(object, &segments, serde_json::json!({ "__file": file }));
    }
}

/// Collects uploads from `{ "__file": … }` markers plus explicit
/// `(variables path, file path)` rows from the request tab.
pub(crate) fn collect_uploads(
    variables: &mut Value,
    rows: &[(String, String)],
) -> Vec<GraphqlUpload> {
    for (path, file) in rows {
        add_upload_marker(variables, path, file);
    }
    extract_uploads(variables)
}

/// Converts a GraphQL schema into an introspection result serialized as JSON
/// or YAML.
pub(crate) fn export_schema(source: &str, target: &str) -> Option<String> {
    let document = parser::parse_sdl(source).ok()?;
    let (schema, _) = schema::Schema::from_doc(document);
    crate::formats::serialize_document(&schema.to_introspection(), target)
}

/// Checks one subscription payload (`next`/`data` message) and returns a
/// human-readable issue when it is not a valid GraphQL response.
pub(crate) fn subscription_event_issue(data: &str) -> Option<String> {
    let value = serde_json::from_str::<Value>(data).ok()?;
    if let Some(errors) = value.get("errors").and_then(Value::as_array) {
        let messages = errors
            .iter()
            .filter_map(|error| error.get("message").and_then(Value::as_str))
            .collect::<Vec<_>>();
        return Some(if messages.is_empty() {
            "GraphQL event contains errors".to_string()
        } else {
            format!("GraphQL error: {}", messages.join("; "))
        });
    }
    if value.get("data").is_none() {
        return Some("GraphQL event has neither `data` nor `errors`".to_string());
    }
    None
}

/// Converts an introspection result (JSON or YAML) to SDL.
pub(crate) fn introspection_to_sdl(source: &str) -> Option<String> {
    let value = crate::formats::parse_document_value(source)?;
    if !has_introspection_schema(&value) {
        return None;
    }
    let (schema, _) = schema::Schema::from_introspection(&value).ok()?;
    Some(schema.to_sdl())
}

/// Adds GraphQL-specific findings to the HTTP contract report of a GraphQL
/// operation: spec `errors`, missing `data`/`errors`, and non-JSON bodies.
pub(crate) fn annotate_response_contract(
    report: &mut crate::api::ResponseContractReport,
    operation: &crate::api::Operation,
    body: &str,
) {
    if !is_graphql_operation(operation) {
        return;
    }
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        report.issues.push(crate::api::ContractIssue {
            path: "body".to_string(),
            message: "GraphQL responses must be JSON.".to_string(),
        });
        return;
    };
    if let Some(errors) = value.get("errors").and_then(Value::as_array) {
        for (index, error) in errors.iter().enumerate() {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Unknown GraphQL error");
            let path = error
                .get("path")
                .map(|path| serde_json::to_string(path).unwrap_or_default())
                .unwrap_or_default();
            report.issues.push(crate::api::ContractIssue {
                path: if path.is_empty() {
                    format!("errors[{index}]")
                } else {
                    format!("errors[{index}] {path}")
                },
                message: format!("GraphQL error: {message}"),
            });
        }
    }
    if value.get("data").is_none() && value.get("errors").is_none() {
        report.issues.push(crate::api::ContractIssue {
            path: "body".to_string(),
            message: "GraphQL responses must contain a `data` or `errors` field.".to_string(),
        });
    }
}

/// Type names declared in a (possibly incomplete) GraphQL document. Used for
/// editor completions; falls back to a line scan while the document is being
/// typed and does not parse yet.
pub(crate) fn declared_type_names(source: &str) -> Vec<String> {
    let mut names = schema::BUILTIN_SCALARS
        .iter()
        .map(|name| name.to_string())
        .collect::<Vec<_>>();
    let parsed = parser::parse_sdl(source)
        .map(|document| {
            document
                .types
                .iter()
                .map(|ty| ty.name.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|_| {
            source
                .lines()
                .filter_map(|line| {
                    let mut words = line.split_whitespace();
                    let keyword = words.next()?;
                    if matches!(
                        keyword,
                        "type" | "interface" | "union" | "enum" | "input" | "scalar"
                    ) {
                        words
                            .next()
                            .map(|name| {
                                name.trim_matches(|ch: char| !ch.is_alphanumeric() && ch != '_')
                            })
                            .filter(|name| !name.is_empty())
                            .map(str::to_string)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        });
    for name in parsed {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Directive names usable in a GraphQL document.
pub(crate) fn declared_directive_names(source: &str) -> Vec<String> {
    let mut names = vec![
        "deprecated".to_string(),
        "specifiedBy".to_string(),
        "oneOf".to_string(),
        "include".to_string(),
        "skip".to_string(),
    ];
    if let Ok(document) = parser::parse_sdl(source) {
        for directive in document.directives {
            names.push(directive.name);
        }
    } else {
        for line in source.lines() {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix("directive @") {
                let name = rest
                    .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
                    .next()
                    .unwrap_or("");
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Standard introspection query used to discover a schema from an endpoint.
pub(crate) const INTROSPECTION_QUERY: &str = r#"query IntrospectionQuery {
  __schema {
    description
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types {
      kind
      name
      description
      fields(includeDeprecated: true) {
        name
        description
        args {
          name
          description
          type { ...TypeRef }
          defaultValue
        }
        type { ...TypeRef }
        isDeprecated
        deprecationReason
      }
      inputFields {
        name
        description
        type { ...TypeRef }
        defaultValue
      }
      interfaces { kind name }
      enumValues(includeDeprecated: true) {
        name
        description
        isDeprecated
        deprecationReason
      }
      possibleTypes { kind name }
    }
    directives {
      name
      description
      locations
      args {
        name
        description
        type { ...TypeRef }
        defaultValue
      }
    }
  }
}

fragment TypeRef on __Type {
  kind
  name
  ofType {
    kind
    name
    ofType {
      kind
      name
      ofType {
        kind
        name
        ofType {
          kind
          name
          ofType {
            kind
            name
            ofType {
              kind
              name
              ofType {
                kind
                name
              }
            }
          }
        }
      }
    }
  }
}"#;

#[cfg(test)]
mod tests {
    use super::*;

    const SDL: &str = r#"
# @server https://api.example.com/graphql
type Query {
  user(id: ID!): User
}

type User {
  id: ID!
  name: String
}
"#;

    #[test]
    fn analyzes_sdl_into_a_preview_document() {
        let analysis = analyze(SDL, Format::Yaml);
        assert!(
            analysis.diagnostics.is_empty(),
            "{:?}",
            analysis.diagnostics
        );
        let value = analysis.value.expect("value");
        assert_eq!(value["info"]["title"], "GraphQL API");
        assert!(value["paths"]["/query/user"]["post"].is_object());
        assert!(value["components"]["schemas"]["User"].is_object());
        assert_eq!(
            value["servers"][0]["url"].as_str(),
            Some("https://api.example.com/graphql")
        );
        assert!(analysis.locations.contains_key("/components/schemas/User"));
        assert!(analysis.locations.contains_key("/paths/~1query~1user/post"));
        let operations = crate::api::operations(&value);
        assert!(!operations.is_empty());
        assert!(operations.iter().all(is_graphql_operation));
    }

    #[test]
    fn analyzes_introspection_json() {
        let source = r#"{
          "data": {
            "__schema": {
              "queryType": { "name": "Query" },
              "types": [
                { "kind": "OBJECT", "name": "Query", "fields": [
                  { "name": "hello", "args": [], "type": { "kind": "SCALAR", "name": "String" } }
                ] }
              ]
            }
          }
        }"#;
        assert!(looks_like_introspection(source, Format::Json));
        let analysis = analyze(source, Format::Json);
        assert!(
            analysis.diagnostics.is_empty(),
            "{:?}",
            analysis.diagnostics
        );
        let value = analysis.value.expect("value");
        assert!(value["paths"]["/query/hello"]["post"].is_object());
    }

    #[test]
    fn analyzes_introspection_yaml() {
        let source = "data:\n  __schema:\n    queryType:\n      name: Query\n    types:\n      - kind: OBJECT\n        name: Query\n        fields:\n          - name: hello\n            args: []\n            type:\n              kind: SCALAR\n              name: String\n";
        assert!(looks_like_introspection(source, Format::Yaml));
        let analysis = analyze(source, Format::Yaml);
        assert!(
            analysis.diagnostics.is_empty(),
            "{:?}",
            analysis.diagnostics
        );
        let value = analysis.value.expect("value");
        assert!(value["paths"]["/query/hello"]["post"].is_object());
    }

    #[test]
    fn merges_variables_into_the_request_envelope() {
        let body =
            r#"{"query":"query Q($id: ID!) { user(id: $id) { id } }","variables":{"id":""}}"#;
        let merged = merge_variables(body, r#"{"id":"42","limit":3}"#).expect("merges");
        let value: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(value["variables"]["id"], "42");
        assert_eq!(value["variables"]["limit"], 3);
        assert!(value["query"].as_str().unwrap().contains("query Q"));

        assert_eq!(merge_variables(body, "  ").unwrap(), body);
        assert!(merge_variables(body, "{not json").is_err());
        assert_eq!(merge_variables("not json", "{}").unwrap(), "not json");
    }

    #[test]
    fn merges_indexed_argument_rows_into_lists() {
        let body = r#"{"query":"q","variables":{}}"#;
        let merged =
            merge_argument_values(body, r#"{"argument.tags.0":"a","argument.tags.2":"c"}"#);
        let value: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(
            value["variables"]["tags"],
            serde_json::json!(["a", null, "c"])
        );
    }

    #[test]
    fn merges_attached_schema_types_into_the_source() {
        let source = "query { user { id } }";
        let attached = "type Query { user: User } type User { id: ID! name: String }";
        let merged = merge_schema_into_source(source, attached).expect("merges");
        assert!(merged.starts_with(source));
        assert!(merged.contains("type User"));
        assert!(merged.contains("name: String"));
        assert_eq!(merged.matches("type Query").count(), 1);
        assert!(merge_schema_into_source(&merged, attached).is_none());
    }

    #[test]
    fn hashes_queries_for_persisted_requests() {
        assert_eq!(
            persisted_query_hash("query { hello }"),
            "ec2e01311ab3b02f3d8c8c712f9e579356d332cd007ac4c1ea5df727f482f05f"
        );
        let request = persisted_query_request(r#"{"query":"query { hello }","variables":{}}"#)
            .expect("prepares");
        let full: Value = serde_json::from_str(&request.full).unwrap();
        let hash_only: Value = serde_json::from_str(&request.hash_only).unwrap();
        assert_eq!(full["extensions"]["persistedQuery"]["version"], 1);
        assert_eq!(
            full["extensions"]["persistedQuery"]["sha256Hash"],
            request.hash
        );
        assert!(full["query"].as_str().unwrap().contains("hello"));
        assert!(hash_only.get("query").is_none());
        assert!(hash_only["extensions"]["persistedQuery"].is_object());
        assert!(persisted_query_request("{}").is_err());
        assert!(persisted_query_not_found(
            r#"{"errors":[{"message":"PersistedQueryNotFound"}]}"#
        ));
        assert!(!persisted_query_not_found(r#"{"data":{}}"#));
    }

    #[test]
    fn collects_uploads_from_markers_and_rows() {
        let mut variables = serde_json::json!({
            "avatar": { "__file": "/tmp/a.png" },
            "name": "x"
        });
        let uploads = collect_uploads(
            &mut variables,
            &[("filter.attachment".to_string(), "/tmp/b.pdf".to_string())],
        );
        assert_eq!(uploads.len(), 2);
        assert_eq!(uploads[0].variable_path, "variables.avatar");
        assert_eq!(uploads[1].variable_path, "variables.filter.attachment");
        assert_eq!(uploads[1].file, "/tmp/b.pdf");
        assert_eq!(variables["filter"]["attachment"], Value::Null);
        assert_eq!(variables["name"], "x");
    }

    #[test]
    fn extracts_file_uploads_from_variables() {
        let mut variables = serde_json::json!({
            "avatar": { "__file": "/tmp/avatar.png" },
            "filter": { "attachments": [{ "__file": "/tmp/a.pdf" }, "keep"] },
            "name": "x"
        });
        let uploads = extract_uploads(&mut variables);
        assert_eq!(uploads.len(), 2);
        assert_eq!(uploads[0].part, "0");
        assert_eq!(uploads[0].variable_path, "variables.avatar");
        assert_eq!(uploads[0].file, "/tmp/avatar.png");
        assert_eq!(uploads[1].variable_path, "variables.filter.attachments.0");
        assert_eq!(variables["avatar"], Value::Null);
        assert_eq!(variables["filter"]["attachments"][1], "keep");
    }

    #[test]
    fn merges_argument_rows_into_variables() {
        let body = r#"{"query":"query($id: ID!) { user(id: $id) { id } }","variables":{"id":""}}"#;
        let merged = merge_argument_values(body, r#"{"argument.id":"42","query.other":"x"}"#);
        let value: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(value["variables"]["id"], "42");
        assert!(value["variables"].get("other").is_none());
        assert_eq!(merge_argument_values(body, "{}"), body);
        let nested = merge_argument_values(
            body,
            r#"{"argument.filter.name":"x","argument.filter.nested.level":3}"#,
        );
        let nested: Value = serde_json::from_str(&nested).unwrap();
        assert_eq!(nested["variables"]["filter"]["name"], "x");
        assert_eq!(nested["variables"]["filter"]["nested"]["level"], 3);
        assert_eq!(
            merge_argument_values("not json", r#"{"argument.id":1}"#),
            "not json"
        );
    }

    #[test]
    fn builds_get_urls_from_the_envelope() {
        let url = get_request_url(
            "https://api.test/graphql",
            r#"{"query":"{ hello }","operationName":"Hello","variables":{"id":1},"extensions":{"persistedQuery":{"version":1,"sha256Hash":"abc"}}}"#,
        )
        .expect("url");
        assert!(url.starts_with("https://api.test/graphql?query="));
        assert!(url.contains("operationName=Hello"));
        assert!(url.contains("variables="));
        assert!(url.contains("extensions="));
        let with_query =
            get_request_url("https://api.test/graphql?key=1", r#"{"query":"{ x }"}"#).expect("url");
        assert!(with_query.starts_with("https://api.test/graphql?key=1&query="));
        assert!(get_request_url("https://api.test/graphql", "{}").is_err());
        assert!(
            get_request_url(
                "https://api.test/graphql",
                r#"{"extensions":{"persistedQuery":{"version":1,"sha256Hash":"abc"}}}"#
            )
            .is_ok()
        );
    }

    #[test]
    fn introspection_query_parses() {
        let document = parser::parse_sdl(INTROSPECTION_QUERY).expect("introspection query parses");
        assert_eq!(document.operations.len(), 1);
        assert_eq!(document.fragments.len(), 1);
        assert_eq!(document.operations[0].kind, "query");
    }

    #[test]
    fn analyzes_executable_operations() {
        let source = "query Hello($name: String = \"world\") { greeting(name: $name) }";
        let analysis = analyze(source, Format::Yaml);
        assert!(
            !analysis
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity != Severity::Info),
            "{:?}",
            analysis.diagnostics
        );
        let value = analysis.value.expect("value");
        assert!(value["paths"]["/operation/Hello"]["post"].is_object());
        let example = &value["paths"]["/operation/Hello"]["post"]["requestBody"]["content"]["application/json"]
            ["example"];
        assert!(
            example["query"]
                .as_str()
                .unwrap()
                .contains("query Hello($name: String = \"world\")")
        );
        assert_eq!(example["variables"]["name"], "world");
        assert!(
            analysis
                .locations
                .contains_key("/paths/~1operation~1Hello/post")
        );
    }

    #[test]
    fn validates_operations_against_the_schema() {
        let source = "type Query { user(id: ID!): User }\ntype User { id: ID! name: String }\nquery Bad { user(nope: 1) { missing } }";
        let analysis = analyze(source, Format::Yaml);
        let messages = analysis
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect::<Vec<_>>();
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Unknown argument `nope`"))
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Missing required argument `id`"))
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Unknown field `missing`"))
        );
    }

    #[test]
    fn validates_operations_against_an_attached_schema() {
        let attached = "type Query { user(id: ID!): User } type User { id: ID! name: String }";
        let good = analyze_with_schema(
            "query Q { user(id: 1) { name } }",
            Format::Yaml,
            Some(attached),
        );
        assert!(
            !good
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == Severity::Error),
            "{:?}",
            good.diagnostics
        );
        let bad = analyze_with_schema(
            "query Q { user(id: 1) { missing } }",
            Format::Yaml,
            Some(attached),
        );
        assert!(
            bad.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("Unknown field `missing`"))
        );
        let value = bad.value.expect("value");
        assert!(value["components"]["schemas"]["User"].is_object());
        // Attached-schema positions are not mapped into this document.
        assert!(!bad.locations.contains_key("/components/schemas/User"));
    }

    #[test]
    fn fetches_introspection_end_to_end() {
        use std::io::{Read as _, Write as _};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = stream.read(&mut buffer).expect("read");
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request);
                if let Some(header_end) = text.find("\r\n\r\n") {
                    let content_length = text[..header_end]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if request.len() >= header_end + 4 + content_length {
                        break;
                    }
                }
            }
            let text = String::from_utf8_lossy(&request);
            assert!(text.starts_with("POST /graphql"), "{text}");
            assert!(text.contains("IntrospectionQuery"));
            assert!(text.to_ascii_lowercase().contains("x-api-key: secret"));
            let body = r#"{"data":{"__schema":{"queryType":{"name":"Query"},"types":[
              {"kind":"OBJECT","name":"Query","fields":[
                {"name":"hello","args":[],"type":{"kind":"SCALAR","name":"String"}}
              ]}
            ]}}}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).expect("write");
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let client = reqwest::Client::new();
            let body = fetch_introspection(
                &client,
                &format!("http://{address}/graphql"),
                &[("x-api-key".to_string(), "secret".to_string())],
            )
            .await
            .expect("fetches");
            let sdl = introspection_to_sdl(&body).expect("converts");
            assert!(sdl.contains("type Query"));
            assert!(sdl.contains("hello: String"));
        });
        server.join().expect("server");
    }

    #[test]
    fn checks_subscription_event_payloads() {
        assert!(subscription_event_issue(r#"{"data":{"ticks":1}}"#).is_none());
        assert_eq!(
            subscription_event_issue(r#"{"errors":[{"message":"boom"}]}"#).as_deref(),
            Some("GraphQL error: boom")
        );
        assert!(subscription_event_issue(r#"{"unexpected":true}"#).is_some());
        assert!(subscription_event_issue("not json").is_none());
    }

    #[test]
    fn exports_schemas_as_introspection() {
        let exported = export_schema(SDL, "json").expect("exports");
        let value: Value = serde_json::from_str(&exported).unwrap();
        assert!(value["data"]["__schema"]["types"].is_array());
        assert!(exported.contains("\"User\""));
        assert!(export_schema(SDL, "yaml").is_some());
    }

    #[test]
    fn reports_syntax_errors() {
        let analysis = analyze("type Query { broken: }", Format::Yaml);
        assert!(analysis.value.is_none());
        assert_eq!(analysis.diagnostics.len(), 1);
        assert_eq!(analysis.diagnostics[0].severity, Severity::Error);
        assert!(analysis.diagnostics[0].message.contains("syntax error"));
    }

    #[test]
    fn formatting_keeps_comments_next_to_their_definitions() {
        let formatted = format_source(
            "type Query {\n  # the first field\n  a: String\n  b: Int\n}\n# about user\ntype User { id: ID }\n",
        )
        .expect("formats");
        let comment = formatted.find("# about user").unwrap();
        assert!(formatted.find("type Query").unwrap() < comment);
        assert!(comment < formatted.find("type User").unwrap());
        let field_comment = formatted.find("# the first field").unwrap();
        assert!(field_comment < formatted.find("a: String").unwrap());
        assert!(field_comment > formatted.find("type Query").unwrap());
    }

    #[test]
    fn formats_sdl_from_the_schema_model() {
        let formatted = format_source("type Query{hello:String}").expect("formats");
        assert!(formatted.contains("type Query {"));
        assert!(formatted.contains("hello: String"));
        assert!(format_source("query { hello }").is_none());
        let annotated =
            format_source("# @server https://api.test/graphql\ntype Query{hello:String}")
                .expect("formats");
        assert!(annotated.starts_with("# @server https://api.test/graphql"));
    }

    #[test]
    fn converts_introspection_to_sdl() {
        let source = r#"{"__schema":{"queryType":{"name":"Query"},"types":[
          {"kind":"OBJECT","name":"Query","fields":[{"name":"hello","args":[],"type":{"kind":"SCALAR","name":"String"}}]}
        ]}}"#;
        let sdl = introspection_to_sdl(source).expect("converts");
        assert!(sdl.contains("type Query"));
        assert!(sdl.contains("hello: String"));
    }

    #[test]
    fn flags_graphql_errors_in_contract_reports() {
        let analysis = analyze(SDL, Format::Yaml);
        let operations = crate::api::operations(&analysis.value.expect("value"));
        let operation = &operations[0];
        let mut report = crate::api::ResponseContractReport::default();
        annotate_response_contract(
            &mut report,
            operation,
            r#"{"data":null,"errors":[{"message":"Not authorized","path":["user"]}]}"#,
        );
        assert_eq!(report.issues.len(), 1);
        assert!(report.issues[0].message.contains("Not authorized"));
        assert!(report.issues[0].path.contains("user"));

        let mut missing = crate::api::ResponseContractReport::default();
        annotate_response_contract(&mut missing, operation, r#"{"unexpected":true}"#);
        assert_eq!(missing.issues.len(), 1);

        let mut non_json = crate::api::ResponseContractReport::default();
        annotate_response_contract(&mut non_json, operation, "not json");
        assert_eq!(non_json.issues.len(), 1);
    }

    #[test]
    fn extracts_declared_names_for_completions() {
        let names = declared_type_names(
            "type Query { user: User } type User { id: ID } enum Role { ADMIN }",
        );
        assert!(names.contains(&"Query".to_string()));
        assert!(names.contains(&"User".to_string()));
        assert!(names.contains(&"Role".to_string()));
        assert!(names.contains(&"String".to_string()));
        let directives = declared_directive_names("directive @auth on FIELD_DEFINITION");
        assert!(directives.contains(&"auth".to_string()));
        assert!(directives.contains(&"deprecated".to_string()));
    }
}
