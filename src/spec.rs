use std::{
    collections::{HashMap, HashSet},
    io::Read,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    path::Path,
    sync::Arc,
    time::Duration,
};

use openapi_spec_validator_rs::{
    ErrorMode, Options, Outcome, PathItem, Retrieve, RetrieveError, SpecVersion, ValidationError,
    validate,
};
use serde_json::Value;
use url::Url;

const MAX_REMOTE_REF_BYTES: usize = 2 * 1024 * 1024;
const MAX_REMOTE_REF_REDIRECTS: usize = 5;

struct SafeHttpRetriever;

impl Retrieve for SafeHttpRetriever {
    fn retrieve(&self, url: &str) -> Result<Vec<u8>, RetrieveError> {
        let mut current =
            Url::parse(url).map_err(|_| RetrieveError::new("Invalid remote reference URL"))?;
        let mut visited = HashSet::new();
        for redirect_count in 0..=MAX_REMOTE_REF_REDIRECTS {
            if !visited.insert(current.as_str().to_string()) {
                return Err(RetrieveError::new("Remote reference redirect loop"));
            }
            let host = current
                .host_str()
                .ok_or_else(|| RetrieveError::new("Remote reference has no host"))?;
            let addresses = public_addresses(&current).map_err(RetrieveError::new)?;
            let mut builder = reqwest::blocking::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(8))
                .connect_timeout(Duration::from_secs(4))
                .no_proxy();
            let bare_host = host.trim_start_matches('[').trim_end_matches(']');
            if bare_host.parse::<IpAddr>().is_err() {
                builder = builder.resolve_to_addrs(host, &addresses);
            }
            let client = builder
                .build()
                .map_err(|_| RetrieveError::new("Could not create remote reference client"))?;
            let response = client
                .get(current.clone())
                .send()
                .map_err(|_| RetrieveError::new("Could not fetch remote reference"))?;
            if response.status().is_redirection() {
                if redirect_count == MAX_REMOTE_REF_REDIRECTS {
                    return Err(RetrieveError::new(
                        "Remote reference exceeded redirect limit",
                    ));
                }
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| {
                        RetrieveError::new("Remote reference redirect has no valid location")
                    })?;
                current = current
                    .join(location)
                    .map_err(|_| RetrieveError::new("Remote reference redirect URL is invalid"))?;
                continue;
            }
            if !response.status().is_success() {
                return Err(RetrieveError::new(
                    "Remote reference returned an unsuccessful status",
                ));
            }
            if response
                .content_length()
                .is_some_and(|length| length > MAX_REMOTE_REF_BYTES as u64)
            {
                return Err(RetrieveError::new(
                    "Remote reference exceeds the 2 MiB size limit",
                ));
            }
            let mut bytes = Vec::with_capacity(MAX_REMOTE_REF_BYTES.min(64 * 1024));
            response
                .take(MAX_REMOTE_REF_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| RetrieveError::new("Could not read remote reference"))?;
            if bytes.len() > MAX_REMOTE_REF_BYTES {
                return Err(RetrieveError::new(
                    "Remote reference exceeds the 2 MiB size limit",
                ));
            }
            return Ok(bytes);
        }
        Err(RetrieveError::new(
            "Remote reference exceeded redirect limit",
        ))
    }
}

fn public_addresses(url: &Url) -> Result<Vec<SocketAddr>, String> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Only credential-free HTTP(S) references are allowed".to_string());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "Remote reference has no host".to_string())?;
    let normalized_host = host.trim_end_matches('.').to_ascii_lowercase();
    if normalized_host == "localhost"
        || normalized_host.ends_with(".localhost")
        || normalized_host.ends_with(".local")
    {
        return Err("Remote references to local hosts are not allowed".to_string());
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "Remote reference has no port".to_string())?;
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|_| "Could not resolve remote reference host".to_string())?
        .collect::<Vec<_>>();
    if addresses.is_empty() || addresses.iter().any(|address| !is_public_ip(address.ip())) {
        return Err("Remote references must resolve only to public IP addresses".to_string());
    }
    Ok(addresses)
}

fn is_public_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            let [first, second, third, _] = address.octets();
            !matches!(first, 0 | 10 | 127)
                && first < 224
                && !(first == 100 && (64..=127).contains(&second))
                && !(first == 169 && second == 254)
                && !(first == 172 && (16..=31).contains(&second))
                && !(first == 192 && second == 168)
                && !(first == 192 && second == 0 && third == 0)
                && !(first == 192 && second == 0 && third == 2)
                && !(first == 192 && second == 88 && third == 99)
                && !(first == 198 && (18..=19).contains(&second))
                && !(first == 198 && second == 51 && third == 100)
                && !(first == 203 && second == 0 && third == 113)
        }
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(mapped));
            }
            let segments = address.segments();
            segments[0] & 0xe000 == 0x2000
                && !(segments[0] == 0x2001 && matches!(segments[1], 0 | 0x10 | 0x20 | 0xdb8))
                && segments[0] != 0x2002
                && !(segments[0] == 0x3fff && segments[1] <= 0x000f)
                && !(segments[0] == 0x0064 && segments[1] == 0xff9b)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Json,
    Yaml,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceRange {
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub pointer: Option<String>,
    pub range: SourceRange,
}

pub enum SpecDocument {
    V30 {
        source: roas::v3_0::spec::Spec,
        normalized: Option<Box<roas::v3_1::spec::Spec>>,
    },
    V31(roas::v3_1::spec::Spec),
}

impl SpecDocument {
    pub fn version_label(&self) -> &'static str {
        match self {
            Self::V30 {
                source: _source, ..
            } => "OpenAPI 3.0",
            Self::V31(_spec) => "OpenAPI 3.1",
        }
    }

    pub fn is_normalized(&self) -> bool {
        match self {
            Self::V30 { normalized, .. } => normalized.is_some(),
            Self::V31(_spec) => true,
        }
    }
}

pub struct Analysis {
    pub document: Option<SpecDocument>,
    pub diagnostics: Vec<Diagnostic>,
    pub value: Option<Value>,
    pub locations: HashMap<String, SourceRange>,
    pub is_swagger2: bool,
}

#[derive(Clone, Debug)]
struct Location {
    start_line: usize,
    start_column: usize,
    end_line: usize,
    end_column: usize,
}

impl Location {
    fn to_source_range(&self) -> SourceRange {
        SourceRange {
            start_line: self.start_line,
            start_column: self.start_column,
            end_line: self.end_line.max(self.start_line),
            end_column: if self.end_line == self.start_line && self.end_column <= self.start_column
            {
                self.start_column + 1
            } else {
                self.end_column
            },
        }
    }
}

pub fn analyze(
    source: &str,
    format: Format,
    path: Option<&Path>,
    fetch_remote_refs: bool,
) -> Analysis {
    let (value, locations) = match parse_document(source, format) {
        Ok(parsed) => parsed,
        Err(diagnostic) => {
            return Analysis {
                document: None,
                diagnostics: vec![diagnostic],
                value: None,
                locations: HashMap::new(),
                is_swagger2: false,
            };
        }
    };

    let source_locations = locations
        .iter()
        .map(|(pointer, loc)| (pointer.clone(), loc.to_source_range()))
        .collect::<HashMap<_, _>>();

    if value
        .get("swagger")
        .and_then(Value::as_str)
        .is_some_and(|version| version == "2.0" || version.starts_with("2."))
    {
        return Analysis {
            document: None,
            diagnostics: vec![make_diagnostic(
                Severity::Warning,
                "Swagger 2.0 document detected. Use \"Convert Swagger 2.0 to OpenAPI 3.0\" to upgrade and explore it."
                    .to_string(),
                Some("/swagger".to_string()),
                &locations,
            )],
            value: None,
            locations: source_locations,
            is_swagger2: true,
        };
    }

    let version = match value.get("openapi").and_then(Value::as_str) {
        Some(version) if version.starts_with("3.0.") => SpecVersion::V3_0,
        Some(version) if version.starts_with("3.1.") => SpecVersion::V3_1,
        Some(version) => {
            return Analysis {
                document: None,
                diagnostics: vec![make_diagnostic(
                    Severity::Error,
                    format!("Unsupported OpenAPI version {version}; expected 3.0.x or 3.1.x"),
                    Some("/openapi".to_string()),
                    &locations,
                )],
                value: None,
                locations: source_locations,
                is_swagger2: false,
            };
        }
        None => {
            return Analysis {
                document: None,
                diagnostics: vec![make_diagnostic(
                    Severity::Error,
                    "Missing required `openapi` version field".to_string(),
                    Some("/openapi".to_string()),
                    &locations,
                )],
                value: None,
                locations: source_locations,
                is_swagger2: false,
            };
        }
    };

    let options = Options {
        version: Some(version),
        errors: ErrorMode::All,
        base_uri: path.and_then(file_uri).unwrap_or_default(),
        retriever: if fetch_remote_refs {
            Some(Arc::new(SafeHttpRetriever))
        } else {
            None
        },
    };

    let mut diagnostics = match validate(&value, &options) {
        Outcome::Valid => Vec::new(),
        Outcome::Invalid(errors) => errors
            .iter()
            .map(|error| validation_diagnostic(error, &locations))
            .collect(),
        Outcome::Error(message) => {
            vec![make_diagnostic(Severity::Error, message, None, &locations)]
        }
    };

    let preview_value = value.clone();
    let (document, model_error) = match version {
        SpecVersion::V3_0 => match serde_json::from_value::<roas::v3_0::spec::Spec>(value) {
            Ok(source) => match roas::v3_1::spec::Spec::try_from(source.clone()) {
                Ok(normalized) => (
                    Some(SpecDocument::V30 {
                        source,
                        normalized: Some(Box::new(normalized)),
                    }),
                    None,
                ),
                Err(error) => (
                    Some(SpecDocument::V30 {
                        source,
                        normalized: None,
                    }),
                    Some(format!(
                        "Could not normalize the OpenAPI 3.0 model: {error}"
                    )),
                ),
            },
            Err(error) => (
                None,
                Some(format!("Could not build the OpenAPI 3.0 model: {error}")),
            ),
        },
        SpecVersion::V3_1 => match serde_json::from_value::<roas::v3_1::spec::Spec>(value) {
            Ok(spec) => (Some(SpecDocument::V31(spec)), None),
            Err(error) => (
                None,
                Some(format!("Could not build the OpenAPI 3.1 model: {error}")),
            ),
        },
        _ => unreachable!("version was restricted to OpenAPI 3.0 and 3.1"),
    };
    if diagnostics.is_empty()
        && let Some(message) = model_error
    {
        diagnostics.push(make_diagnostic(Severity::Error, message, None, &locations));
    }

    // Run semantic lint checks (broken local $ref, duplicate operationId,
    // path template mismatches, unused schemas, undocumented operations).
    diagnostics.extend(lint_openapi(&preview_value, &locations));

    Analysis {
        document,
        diagnostics,
        value: Some(preview_value),
        locations: source_locations,
        is_swagger2: false,
    }
}

fn parse_document(
    source: &str,
    format: Format,
) -> Result<(Value, HashMap<String, Location>), Diagnostic> {
    match format {
        Format::Json => {
            let value = serde_json::from_str::<Value>(source).map_err(|error| {
                let line = error.line().saturating_sub(1);
                let column = error.column().saturating_sub(1);
                parse_error(error.to_string(), line, column)
            })?;
            let spanned = spanned_json_parser::parse(source)
                .map_err(|error| parse_error(format!("{error:?}"), 0, 0))?;
            let mut locations = HashMap::new();
            collect_json_locations(&spanned, &mut Vec::new(), &mut locations);
            Ok((value, locations))
        }
        Format::Yaml => {
            let value = serde_yaml::from_str::<Value>(source).map_err(|error| {
                let (line, column) = error
                    .location()
                    .map(|location| {
                        (
                            location.line().saturating_sub(1),
                            location.column().saturating_sub(1),
                        )
                    })
                    .unwrap_or((0, 0));
                parse_error(error.to_string(), line, column)
            })?;
            let spanned = yaml_spanned::from_str(source)
                .map_err(|error| parse_error(error.to_string(), 0, 0))?;
            let mut locations = HashMap::new();
            collect_yaml_locations(&spanned, &mut Vec::new(), &mut locations);
            Ok((value, locations))
        }
    }
}

fn collect_json_locations(
    value: &spanned_json_parser::SpannedValue,
    path: &mut Vec<String>,
    locations: &mut HashMap<String, Location>,
) {
    let start_line = value.start.line.saturating_sub(1);
    let start_column = value.start.col.saturating_sub(1);
    let end_line = value.end.line.saturating_sub(1);
    let end_column = value.end.col.saturating_sub(1);
    locations.insert(
        json_pointer(path),
        Location {
            start_line,
            start_column,
            end_line,
            end_column,
        },
    );

    match &value.value {
        spanned_json_parser::Value::Object(entries) => {
            for (key, value) in entries {
                path.push(key.clone());
                collect_json_locations(value, path, locations);
                path.pop();
            }
        }
        spanned_json_parser::Value::Array(entries) => {
            for (index, value) in entries.iter().enumerate() {
                path.push(index.to_string());
                collect_json_locations(value, path, locations);
                path.pop();
            }
        }
        _ => {}
    }
}

fn collect_yaml_locations(
    value: &yaml_spanned::SpannedValue,
    path: &mut Vec<String>,
    locations: &mut HashMap<String, Location>,
) {
    let span = &value.span;
    if let Some(start) = span.start.as_ref() {
        let (end_line, end_column) = span
            .end
            .as_ref()
            .map(|end| (end.line, end.column))
            .unwrap_or((start.line, start.column));
        locations.insert(
            json_pointer(path),
            Location {
                start_line: start.line,
                start_column: start.column,
                end_line,
                end_column,
            },
        );
    }

    match &value.inner {
        yaml_spanned::Value::Mapping(entries) => {
            for (key, value) in entries.iter() {
                let key_str = match &key.inner {
                    yaml_spanned::Value::String(key) => Some(key.clone()),
                    yaml_spanned::Value::Number(number) => Some(number.to_string()),
                    yaml_spanned::Value::Bool(flag) => Some(flag.to_string()),
                    _ => None,
                };
                if let Some(key_str) = key_str {
                    path.push(key_str);
                    collect_yaml_locations(value, path, locations);
                    path.pop();
                }
            }
        }
        yaml_spanned::Value::Sequence(entries) => {
            for (index, value) in entries.iter().enumerate() {
                path.push(index.to_string());
                collect_yaml_locations(value, path, locations);
                path.pop();
            }
        }
        yaml_spanned::Value::Tagged(tagged) => {
            collect_yaml_locations(&tagged.value, path, locations);
        }
        _ => {}
    }
}

fn validation_diagnostic(
    error: &ValidationError,
    locations: &HashMap<String, Location>,
) -> Diagnostic {
    let pointer = error.schema_error.as_ref().map(|details| {
        details
            .instance_path
            .iter()
            .map(|part| match part {
                PathItem::Key(key) => key.clone(),
                PathItem::Index(index) => index.to_string(),
            })
            .collect::<Vec<_>>()
    });
    let pointer = pointer.map(|parts| json_pointer(&parts));
    make_diagnostic(Severity::Error, error.to_string(), pointer, locations)
}

fn make_diagnostic(
    severity: Severity,
    message: String,
    pointer: Option<String>,
    locations: &HashMap<String, Location>,
) -> Diagnostic {
    let location = pointer
        .as_deref()
        .and_then(|pointer| find_location(pointer, locations))
        .or_else(|| find_location("", locations));
    let range = location
        .map(|location| SourceRange {
            start_line: location.start_line,
            start_column: location.start_column,
            end_line: location.end_line.max(location.start_line),
            end_column: if location.end_line == location.start_line
                && location.end_column <= location.start_column
            {
                location.start_column + 1
            } else {
                location.end_column
            },
        })
        .unwrap_or(SourceRange {
            start_line: 0,
            start_column: 0,
            end_line: 0,
            end_column: 1,
        });
    Diagnostic {
        severity,
        message,
        pointer,
        range,
    }
}

fn find_location<'a>(
    pointer: &str,
    locations: &'a HashMap<String, Location>,
) -> Option<&'a Location> {
    let mut candidate = pointer;
    loop {
        if let Some(location) = locations.get(candidate) {
            return Some(location);
        }
        let Some((parent, _)) = candidate.rsplit_once('/') else {
            return locations.get("");
        };
        candidate = parent;
    }
}

fn json_pointer(path: &[String]) -> String {
    path.iter()
        .map(|part| format!("/{}", part.replace('~', "~0").replace('/', "~1")))
        .collect()
}

fn parse_error(message: String, line: usize, column: usize) -> Diagnostic {
    Diagnostic {
        severity: Severity::Error,
        message,
        pointer: None,
        range: SourceRange {
            start_line: line,
            start_column: column,
            end_line: line,
            end_column: column + 1,
        },
    }
}

fn file_uri(path: &Path) -> Option<String> {
    let absolute = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    url::Url::from_file_path(absolute)
        .ok()
        .map(|url| url.to_string())
}

const HTTP_METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

/// Extract `{param}` names from an OpenAPI path template such as `/pets/{petId}`.
pub fn extract_path_template_params(path: &str) -> Vec<String> {
    let mut params = Vec::new();
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let name = after_open[..close].trim();
        if !name.is_empty() && !params.iter().any(|existing| existing == name) {
            params.push(name.to_string());
        }
        rest = &after_open[close + 1..];
    }
    params
}

fn lint_openapi(root: &Value, locations: &HashMap<String, Location>) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();

    // 1. Broken local `$ref` pointers anywhere in the document.
    check_local_refs(root, root, &mut Vec::new(), locations, &mut diagnostics);

    // 2. Duplicate operationIds, path template parameter mismatches, missing docs.
    let mut seen_operation_ids: HashMap<String, String> = HashMap::new();
    let mut operation_count = 0usize;

    for section in ["paths", "webhooks"] {
        let Some(entries) = root.get(section).and_then(Value::as_object) else {
            continue;
        };
        for (entry_key, item) in entries {
            let resolved_item = resolve_local_ref_value(root, item);
            let Some(item_obj) = resolved_item.as_object() else {
                continue;
            };
            let common_params = item_obj
                .get("parameters")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let template_params = if section == "paths" {
                extract_path_template_params(entry_key)
            } else {
                Vec::new()
            };

            for method in HTTP_METHODS {
                let Some(op) = item_obj.get(method).and_then(Value::as_object) else {
                    continue;
                };
                operation_count += 1;
                let op_pointer =
                    json_pointer(&[section.to_string(), entry_key.clone(), method.to_string()]);

                if let Some(op_id) = op
                    .get("operationId")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    if let Some(first_ptr) = seen_operation_ids.get(op_id) {
                        diagnostics.push(make_diagnostic(
                            Severity::Warning,
                            format!(
                                "Duplicate operationId `{op_id}` (first declared at {first_ptr})"
                            ),
                            Some(format!("{op_pointer}/operationId")),
                            locations,
                        ));
                    } else {
                        seen_operation_ids.insert(op_id.to_string(), op_pointer.clone());
                    }
                }

                let has_summary = op
                    .get("summary")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                let has_description = op
                    .get("description")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_summary && !has_description {
                    diagnostics.push(make_diagnostic(
                        Severity::Info,
                        format!(
                            "Operation `{} {entry_key}` has no summary or description",
                            method.to_ascii_uppercase()
                        ),
                        Some(op_pointer.clone()),
                        locations,
                    ));
                }

                if section == "paths" {
                    let mut declared_path_params = HashSet::new();
                    for param in common_params.iter().chain(
                        op.get("parameters")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten(),
                    ) {
                        let resolved = resolve_local_ref_value(root, param);
                        if resolved.get("in").and_then(Value::as_str) == Some("path")
                            && let Some(name) = resolved.get("name").and_then(Value::as_str)
                        {
                            declared_path_params.insert(name.to_string());
                        }
                    }
                    for required in &template_params {
                        if !declared_path_params.contains(required) {
                            diagnostics.push(make_diagnostic(
                                Severity::Warning,
                                format!(
                                    "Path template parameter `{{{required}}}` is not declared in parameters"
                                ),
                                Some(op_pointer.clone()),
                                locations,
                            ));
                        }
                    }
                    for declared in &declared_path_params {
                        if !template_params.iter().any(|tpl| tpl == declared) {
                            diagnostics.push(make_diagnostic(
                                Severity::Warning,
                                format!(
                                    "Declared path parameter `{declared}` does not appear in `{entry_key}`"
                                ),
                                Some(op_pointer.clone()),
                                locations,
                            ));
                        }
                    }
                }
            }
        }
    }

    // 3. Unused component schemas (only when the spec defines operations).
    if operation_count > 0
        && let Some(schemas) = root
            .pointer("/components/schemas")
            .and_then(Value::as_object)
    {
        let mut reachable_refs: HashSet<String> = HashSet::new();
        let mut queue: Vec<String> = Vec::new();
        for section in ["paths", "webhooks"] {
            if let Some(section_val) = root.get(section) {
                collect_all_local_refs(section_val, &mut queue);
            }
        }
        while let Some(reference) = queue.pop() {
            if !reachable_refs.insert(reference.clone()) {
                continue;
            }
            if let Some(target) = reference
                .strip_prefix('#')
                .and_then(|ptr| root.pointer(ptr))
            {
                collect_all_local_refs(target, &mut queue);
            }
        }
        for schema_name in schemas.keys() {
            let ref_pointer = format!(
                "#/components/schemas/{}",
                schema_name.replace('~', "~0").replace('/', "~1")
            );
            if !reachable_refs.contains(&ref_pointer) {
                let ptr = json_pointer(&[
                    "components".to_string(),
                    "schemas".to_string(),
                    schema_name.clone(),
                ]);
                diagnostics.push(make_diagnostic(
                    Severity::Info,
                    format!("Schema `{schema_name}` is not referenced by any operation"),
                    Some(ptr),
                    locations,
                ));
            }
        }
    }

    diagnostics
}

fn check_local_refs(
    root: &Value,
    node: &Value,
    path: &mut Vec<String>,
    locations: &HashMap<String, Location>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match node {
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str)
                && let Some(pointer) = reference.strip_prefix('#')
                && !pointer.is_empty()
                && root.pointer(pointer).is_none()
            {
                path.push("$ref".to_string());
                let ptr = json_pointer(path);
                path.pop();
                diagnostics.push(make_diagnostic(
                    Severity::Error,
                    format!("Unresolved local $ref `{reference}`"),
                    Some(ptr),
                    locations,
                ));
            }
            for (key, value) in map {
                path.push(key.clone());
                check_local_refs(root, value, path, locations, diagnostics);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(index.to_string());
                check_local_refs(root, item, path, locations, diagnostics);
                path.pop();
            }
        }
        _ => {}
    }
}

fn collect_all_local_refs(node: &Value, out: &mut Vec<String>) {
    match node {
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str)
                && reference.starts_with("#/")
            {
                out.push(reference.to_string());
            }
            for value in map.values() {
                collect_all_local_refs(value, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_all_local_refs(item, out);
            }
        }
        _ => {}
    }
}

fn resolve_local_ref_value<'a>(root: &'a Value, value: &'a Value) -> &'a Value {
    let mut current = value;
    for _ in 0..8 {
        let Some(reference) = current.get("$ref").and_then(Value::as_str) else {
            break;
        };
        let Some(pointer) = reference.strip_prefix('#') else {
            break;
        };
        let Some(target) = root.pointer(pointer) else {
            break;
        };
        current = target;
    }
    current
}

/// Convert a Swagger 2.0 document (`Value`) into an OpenAPI 3.0.3 document.
pub fn convert_swagger2_to_openapi3(value: &Value) -> Result<Value, String> {
    let Some(root) = value.as_object() else {
        return Err("Swagger 2.0 document must be a JSON/YAML object".to_string());
    };
    let is_swagger2 = root
        .get("swagger")
        .and_then(Value::as_str)
        .is_some_and(|v| v == "2.0" || v.starts_with("2."));
    if !is_swagger2 {
        return Err("Document does not have `swagger: \"2.0\"`".to_string());
    }

    let mut out = serde_json::Map::new();
    out.insert("openapi".to_string(), Value::String("3.0.3".to_string()));
    if let Some(info) = root.get("info") {
        out.insert("info".to_string(), info.clone());
    } else {
        out.insert(
            "info".to_string(),
            serde_json::json!({ "title": "Untitled API", "version": "1.0.0" }),
        );
    }

    // Build `servers` from `schemes`, `host`, `basePath`.
    let base_path = root.get("basePath").and_then(Value::as_str).unwrap_or("");
    let schemes: Vec<&str> = root
        .get("schemes")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .filter(|arr: &Vec<&str>| !arr.is_empty())
        .unwrap_or_else(|| vec!["https"]);
    if let Some(host) = root
        .get("host")
        .and_then(Value::as_str)
        .filter(|h| !h.trim().is_empty())
    {
        let normalized_base = if base_path.is_empty() || base_path == "/" {
            String::new()
        } else if base_path.starts_with('/') {
            base_path.trim_end_matches('/').to_string()
        } else {
            format!("/{}", base_path.trim_end_matches('/'))
        };
        let servers = schemes
            .iter()
            .map(|scheme| serde_json::json!({ "url": format!("{scheme}://{host}{normalized_base}") }))
            .collect::<Vec<_>>();
        out.insert("servers".to_string(), Value::Array(servers));
    } else if !base_path.is_empty() {
        out.insert(
            "servers".to_string(),
            Value::Array(vec![serde_json::json!({ "url": base_path })]),
        );
    }

    let global_consumes = string_array(root.get("consumes"));
    let global_produces = string_array(root.get("produces"));

    if let Some(tags) = root.get("tags") {
        out.insert("tags".to_string(), tags.clone());
    }
    if let Some(external_docs) = root.get("externalDocs") {
        out.insert("externalDocs".to_string(), external_docs.clone());
    }
    if let Some(security) = root.get("security") {
        out.insert("security".to_string(), security.clone());
    }

    // Convert paths.
    let mut out_paths = serde_json::Map::new();
    if let Some(paths) = root.get("paths").and_then(Value::as_object) {
        for (path_key, path_item) in paths {
            let Some(item_obj) = path_item.as_object() else {
                continue;
            };
            let mut new_item = serde_json::Map::new();
            let path_common_params = item_obj
                .get("parameters")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !path_common_params.is_empty() {
                let converted_common = path_common_params
                    .iter()
                    .filter(|p| {
                        !matches!(
                            p.get("in").and_then(Value::as_str),
                            Some("body" | "formData")
                        )
                    })
                    .map(convert_swagger2_parameter)
                    .collect::<Vec<_>>();
                if !converted_common.is_empty() {
                    new_item.insert("parameters".to_string(), Value::Array(converted_common));
                }
            }
            for (key, val) in item_obj {
                if HTTP_METHODS.contains(&key.as_str()) {
                    if let Some(op_obj) = val.as_object() {
                        new_item.insert(
                            key.clone(),
                            convert_swagger2_operation(op_obj, &global_consumes, &global_produces),
                        );
                    }
                } else if key != "parameters" {
                    new_item.insert(key.clone(), val.clone());
                }
            }
            out_paths.insert(path_key.clone(), Value::Object(new_item));
        }
    }
    out.insert("paths".to_string(), Value::Object(out_paths));

    // Convert definitions, parameters, responses, securityDefinitions into `components`.
    let mut components = serde_json::Map::new();
    if let Some(definitions) = root.get("definitions").and_then(Value::as_object) {
        components.insert("schemas".to_string(), Value::Object(definitions.clone()));
    }
    if let Some(params) = root.get("parameters").and_then(Value::as_object) {
        let mut new_params = serde_json::Map::new();
        for (name, param) in params {
            if !matches!(
                param.get("in").and_then(Value::as_str),
                Some("body" | "formData")
            ) {
                new_params.insert(name.clone(), convert_swagger2_parameter(param));
            }
        }
        if !new_params.is_empty() {
            components.insert("parameters".to_string(), Value::Object(new_params));
        }
    }
    if let Some(responses) = root.get("responses").and_then(Value::as_object) {
        let produces = if global_produces.is_empty() {
            vec!["application/json".to_string()]
        } else {
            global_produces.clone()
        };
        let mut new_responses = serde_json::Map::new();
        for (name, response) in responses {
            new_responses.insert(name.clone(), convert_swagger2_response(response, &produces));
        }
        if !new_responses.is_empty() {
            components.insert("responses".to_string(), Value::Object(new_responses));
        }
    }
    if let Some(sec_defs) = root.get("securityDefinitions").and_then(Value::as_object) {
        let mut schemes_out = serde_json::Map::new();
        for (name, scheme) in sec_defs {
            schemes_out.insert(name.clone(), convert_swagger2_security_scheme(scheme));
        }
        if !schemes_out.is_empty() {
            components.insert("securitySchemes".to_string(), Value::Object(schemes_out));
        }
    }
    if !components.is_empty() {
        out.insert("components".to_string(), Value::Object(components));
    }

    let mut converted = Value::Object(out);
    rewrite_swagger2_refs_and_nullable(&mut converted);
    Ok(converted)
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn convert_swagger2_parameter(param: &Value) -> Value {
    let Some(obj) = param.as_object() else {
        return param.clone();
    };
    if obj.contains_key("$ref") {
        return param.clone();
    }
    let mut new_param = serde_json::Map::new();
    let mut schema = serde_json::Map::new();
    const SCHEMA_KEYS: [&str; 17] = [
        "type",
        "format",
        "items",
        "enum",
        "default",
        "maximum",
        "exclusiveMaximum",
        "minimum",
        "exclusiveMinimum",
        "maxLength",
        "minLength",
        "pattern",
        "maxItems",
        "minItems",
        "uniqueItems",
        "multipleOf",
        "x-nullable",
    ];
    for (k, v) in obj {
        if SCHEMA_KEYS.contains(&k.as_str()) {
            schema.insert(k.clone(), v.clone());
        } else if k == "collectionFormat" {
            match v.as_str() {
                Some("multi") => {
                    new_param.insert("style".to_string(), Value::String("form".to_string()));
                    new_param.insert("explode".to_string(), Value::Bool(true));
                }
                Some("ssv") => {
                    new_param.insert(
                        "style".to_string(),
                        Value::String("spaceDelimited".to_string()),
                    );
                }
                Some("pipes") => {
                    new_param.insert(
                        "style".to_string(),
                        Value::String("pipeDelimited".to_string()),
                    );
                }
                Some("csv") => {
                    new_param.insert("explode".to_string(), Value::Bool(false));
                }
                _ => {}
            }
        } else if k != "allowEmptyValue" || obj.get("in").and_then(Value::as_str) == Some("query") {
            new_param.insert(k.clone(), v.clone());
        }
    }
    if !schema.is_empty() && !new_param.contains_key("schema") {
        new_param.insert("schema".to_string(), Value::Object(schema));
    }
    Value::Object(new_param)
}

fn convert_swagger2_operation(
    op: &serde_json::Map<String, Value>,
    global_consumes: &[String],
    global_produces: &[String],
) -> Value {
    let mut out = serde_json::Map::new();
    let op_consumes = {
        let local = string_array(op.get("consumes"));
        if !local.is_empty() {
            local
        } else if !global_consumes.is_empty() {
            global_consumes.to_vec()
        } else {
            vec!["application/json".to_string()]
        }
    };
    let op_produces = {
        let local = string_array(op.get("produces"));
        if !local.is_empty() {
            local
        } else if !global_produces.is_empty() {
            global_produces.to_vec()
        } else {
            vec!["application/json".to_string()]
        }
    };

    let mut kept_params = Vec::new();
    let mut body_param: Option<&serde_json::Map<String, Value>> = None;
    let mut form_params: Vec<&serde_json::Map<String, Value>> = Vec::new();

    if let Some(params) = op.get("parameters").and_then(Value::as_array) {
        for param in params {
            match param.get("in").and_then(Value::as_str) {
                Some("body") => {
                    if let Some(obj) = param.as_object() {
                        body_param = Some(obj);
                    }
                }
                Some("formData") => {
                    if let Some(obj) = param.as_object() {
                        form_params.push(obj);
                    }
                }
                _ => kept_params.push(convert_swagger2_parameter(param)),
            }
        }
    }

    for (key, value) in op {
        match key.as_str() {
            "consumes" | "produces" | "schemes" | "parameters" => {}
            "responses" => {
                if let Some(responses) = value.as_object() {
                    let mut new_responses = serde_json::Map::new();
                    for (status, resp) in responses {
                        new_responses.insert(
                            status.clone(),
                            convert_swagger2_response(resp, &op_produces),
                        );
                    }
                    out.insert("responses".to_string(), Value::Object(new_responses));
                }
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }

    if !kept_params.is_empty() {
        out.insert("parameters".to_string(), Value::Array(kept_params));
    }

    if let Some(body) = body_param {
        let mut content = serde_json::Map::new();
        let schema = body
            .get("schema")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        for media in &op_consumes {
            content.insert(
                media.clone(),
                serde_json::json!({ "schema": schema.clone() }),
            );
        }
        let mut req_body = serde_json::Map::new();
        if let Some(desc) = body.get("description") {
            req_body.insert("description".to_string(), desc.clone());
        }
        if let Some(req) = body.get("required") {
            req_body.insert("required".to_string(), req.clone());
        }
        req_body.insert("content".to_string(), Value::Object(content));
        out.insert("requestBody".to_string(), Value::Object(req_body));
    } else if !form_params.is_empty() {
        let mut props = serde_json::Map::new();
        let mut required = Vec::new();
        let mut has_file = false;
        for fp in &form_params {
            let Some(name) = fp.get("name").and_then(Value::as_str) else {
                continue;
            };
            let mut prop = serde_json::Map::new();
            if fp.get("type").and_then(Value::as_str) == Some("file") {
                has_file = true;
                prop.insert("type".to_string(), Value::String("string".to_string()));
                prop.insert("format".to_string(), Value::String("binary".to_string()));
            } else {
                for key in ["type", "format", "description", "enum", "default", "items"] {
                    if let Some(v) = fp.get(key) {
                        prop.insert(key.to_string(), v.clone());
                    }
                }
            }
            if fp.get("required").and_then(Value::as_bool) == Some(true) {
                required.push(Value::String(name.to_string()));
            }
            props.insert(name.to_string(), Value::Object(prop));
        }
        let mut schema = serde_json::Map::new();
        schema.insert("type".to_string(), Value::String("object".to_string()));
        schema.insert("properties".to_string(), Value::Object(props));
        if !required.is_empty() {
            schema.insert("required".to_string(), Value::Array(required));
        }
        let media = if has_file || op_consumes.iter().any(|c| c == "multipart/form-data") {
            "multipart/form-data"
        } else {
            "application/x-www-form-urlencoded"
        };
        let mut content = serde_json::Map::new();
        content.insert(
            media.to_string(),
            serde_json::json!({ "schema": Value::Object(schema) }),
        );
        out.insert(
            "requestBody".to_string(),
            serde_json::json!({ "content": Value::Object(content) }),
        );
    }

    Value::Object(out)
}

fn convert_swagger2_response(response: &Value, produces: &[String]) -> Value {
    let Some(obj) = response.as_object() else {
        return response.clone();
    };
    if obj.contains_key("$ref") {
        return response.clone();
    }
    let mut out = serde_json::Map::new();
    for (k, v) in obj {
        match k.as_str() {
            "schema" | "examples" => {}
            "headers" => {
                if let Some(headers) = v.as_object() {
                    let mut new_headers = serde_json::Map::new();
                    for (h_name, h_val) in headers {
                        new_headers.insert(h_name.clone(), convert_swagger2_parameter(h_val));
                    }
                    out.insert("headers".to_string(), Value::Object(new_headers));
                }
            }
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    if !out.contains_key("description") {
        out.insert("description".to_string(), Value::String(String::new()));
    }
    if let Some(schema) = obj.get("schema") {
        let examples = obj.get("examples").and_then(Value::as_object);
        let mut content = serde_json::Map::new();
        for media in produces {
            let mut media_obj = serde_json::Map::new();
            media_obj.insert("schema".to_string(), schema.clone());
            if let Some(example) = examples.and_then(|ex| ex.get(media)) {
                media_obj.insert("example".to_string(), example.clone());
            }
            content.insert(media.clone(), Value::Object(media_obj));
        }
        out.insert("content".to_string(), Value::Object(content));
    }
    Value::Object(out)
}

fn convert_swagger2_security_scheme(scheme: &Value) -> Value {
    let Some(obj) = scheme.as_object() else {
        return scheme.clone();
    };
    match obj.get("type").and_then(Value::as_str) {
        Some("basic") => {
            let mut out = serde_json::Map::new();
            out.insert("type".to_string(), Value::String("http".to_string()));
            out.insert("scheme".to_string(), Value::String("basic".to_string()));
            if let Some(desc) = obj.get("description") {
                out.insert("description".to_string(), desc.clone());
            }
            Value::Object(out)
        }
        Some("oauth2") => {
            let mut out = serde_json::Map::new();
            out.insert("type".to_string(), Value::String("oauth2".to_string()));
            if let Some(desc) = obj.get("description") {
                out.insert("description".to_string(), desc.clone());
            }
            let flow_name = match obj.get("flow").and_then(Value::as_str) {
                Some("implicit") => "implicit",
                Some("password") => "password",
                Some("application") => "clientCredentials",
                _ => "authorizationCode",
            };
            let mut flow = serde_json::Map::new();
            if let Some(auth_url) = obj.get("authorizationUrl") {
                flow.insert("authorizationUrl".to_string(), auth_url.clone());
            }
            if let Some(token_url) = obj.get("tokenUrl") {
                flow.insert("tokenUrl".to_string(), token_url.clone());
            }
            flow.insert(
                "scopes".to_string(),
                obj.get("scopes")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
            );
            let mut flows = serde_json::Map::new();
            flows.insert(flow_name.to_string(), Value::Object(flow));
            out.insert("flows".to_string(), Value::Object(flows));
            Value::Object(out)
        }
        _ => scheme.clone(),
    }
}

fn rewrite_swagger2_refs_and_nullable(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(reference)) = map.get_mut("$ref") {
                if let Some(rest) = reference.strip_prefix("#/definitions/") {
                    *reference = format!("#/components/schemas/{rest}");
                } else if let Some(rest) = reference.strip_prefix("#/parameters/") {
                    *reference = format!("#/components/parameters/{rest}");
                } else if let Some(rest) = reference.strip_prefix("#/responses/") {
                    *reference = format!("#/components/responses/{rest}");
                }
            }
            if let Some(nullable) = map.remove("x-nullable")
                && !map.contains_key("nullable")
            {
                map.insert("nullable".to_string(), nullable);
            }
            for child in map.values_mut() {
                rewrite_swagger2_refs_and_nullable(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_swagger2_refs_and_nullable(item);
            }
        }
        _ => {}
    }
}

/// Resolve a relative external file `$ref` (e.g. `./shared.yaml#/components/schemas/Pet`)
/// against `base_path`, returning the referenced `Value`.
pub fn resolve_external_file_ref(reference: &str, base_path: &Path) -> Option<Value> {
    if reference.starts_with('#')
        || reference.starts_with("http://")
        || reference.starts_with("https://")
    {
        return None;
    }
    let (file_part, fragment) = match reference.split_once('#') {
        Some((file, frag)) => (file, Some(frag)),
        None => (reference, None),
    };
    if file_part.is_empty() {
        return None;
    }
    let rel_path = Path::new(file_part);
    if rel_path.is_absolute()
        || !rel_path.components().all(|component| {
            matches!(
                component,
                std::path::Component::CurDir | std::path::Component::Normal(_)
            )
        })
    {
        return None;
    }
    let base_dir = base_path.parent()?;
    let canonical_base = std::fs::canonicalize(base_dir).ok()?;
    let target_path = base_dir.join(rel_path);
    let canonical_target = std::fs::canonicalize(&target_path).ok()?;
    if !canonical_target.starts_with(&canonical_base) {
        return None;
    }
    let metadata = std::fs::metadata(&canonical_target).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_REMOTE_REF_BYTES as u64 {
        return None;
    }
    let file = std::fs::File::open(&canonical_target).ok()?;
    let mut bytes = Vec::new();
    std::io::Read::take(file, MAX_REMOTE_REF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_REMOTE_REF_BYTES {
        return None;
    }
    let contents = String::from_utf8(bytes).ok()?;
    let doc: Value = if contents.trim_start().starts_with('{') {
        serde_json::from_str(&contents)
            .ok()
            .or_else(|| serde_yaml::from_str(&contents).ok())?
    } else {
        serde_yaml::from_str(&contents)
            .ok()
            .or_else(|| serde_json::from_str(&contents).ok())?
    };
    match fragment {
        Some(ptr) if !ptr.is_empty() => doc.pointer(ptr).cloned(),
        _ => Some(doc),
    }
}

/// Bundle relative external file `$ref`s into local `#/components/...` definitions.
pub fn bundle_external_refs(value: &Value, base_path: &Path) -> Result<(Value, usize), String> {
    let mut bundled = value.clone();
    let mut imported: HashMap<String, String> = HashMap::new();
    let mut new_components: Vec<(String, String, Value)> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut reserved_components: HashSet<(String, String)> = HashSet::new();

    // Reserve existing component names that are not pure external `$ref` aliases
    // so imported external components never silently collide with local definitions.
    if let Some(comp_obj) = bundled.get("components").and_then(Value::as_object) {
        for (section, bucket) in comp_obj {
            if let Some(bucket_obj) = bucket.as_object() {
                for (name, val) in bucket_obj {
                    let is_external_alias = val.as_object().is_some_and(|obj| {
                        obj.len() == 1
                            && obj.get("$ref").and_then(Value::as_str).is_some_and(|r| {
                                !r.starts_with('#')
                                    && !r.starts_with("http://")
                                    && !r.starts_with("https://")
                            })
                    });
                    if !is_external_alias {
                        reserved_components.insert((section.clone(), name.clone()));
                    }
                }
            }
        }
    }

    bundle_node(
        &mut bundled,
        base_path,
        &mut imported,
        &mut new_components,
        &mut visited,
        &reserved_components,
        0,
    );

    let count = new_components.len();
    if count > 0 {
        let root_obj = bundled
            .as_object_mut()
            .ok_or_else(|| "Document root must be an object".to_string())?;
        let components = root_obj
            .entry("components".to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if let Some(comp_obj) = components.as_object_mut() {
            for (section, name, target_val) in new_components {
                let self_ref = format!("#/components/{section}/{name}");
                let bucket = comp_obj
                    .entry(section)
                    .or_insert_with(|| Value::Object(serde_json::Map::new()));
                if let Some(bucket_obj) = bucket.as_object_mut() {
                    let is_self_alias = bucket_obj.get(&name).is_some_and(|existing| {
                        existing.get("$ref").and_then(Value::as_str) == Some(self_ref.as_str())
                    });
                    if is_self_alias || !bucket_obj.contains_key(&name) {
                        bucket_obj.insert(name, target_val);
                    }
                }
            }
        }
    }
    Ok((bundled, count))
}

fn bundle_node(
    node: &mut Value,
    base_path: &Path,
    imported: &mut HashMap<String, String>,
    new_components: &mut Vec<(String, String, Value)>,
    visited: &mut HashSet<String>,
    reserved_components: &HashSet<(String, String)>,
    depth: usize,
) {
    if depth >= 16 {
        return;
    }
    match node {
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str).map(str::to_string)
                && !reference.starts_with('#')
                && !reference.starts_with("http://")
                && !reference.starts_with("https://")
            {
                let (file_part, fragment) = reference
                    .split_once('#')
                    .unwrap_or((reference.as_str(), ""));
                let target_file = base_path
                    .parent()
                    .map(|dir| dir.join(file_part))
                    .unwrap_or_else(|| base_path.to_path_buf());
                let canonical_key = format!(
                    "{}#{}",
                    std::fs::canonicalize(&target_file)
                        .unwrap_or_else(|_| target_file.clone())
                        .display(),
                    fragment
                );
                if let Some(local_ref) = imported.get(&canonical_key) {
                    map.insert("$ref".to_string(), Value::String(local_ref.clone()));
                    return;
                }
                if visited.insert(canonical_key.clone())
                    && let Some(mut resolved) = resolve_external_file_ref(&reference, base_path)
                {
                    bundle_node(
                        &mut resolved,
                        &target_file,
                        imported,
                        new_components,
                        visited,
                        reserved_components,
                        depth + 1,
                    );
                    let section = if fragment.starts_with("/components/parameters/") {
                        "parameters"
                    } else if fragment.starts_with("/components/responses/") {
                        "responses"
                    } else if fragment.starts_with("/components/requestBodies/") {
                        "requestBodies"
                    } else {
                        "schemas"
                    };
                    let raw_name = fragment
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .or_else(|| Path::new(file_part).file_stem().and_then(|s| s.to_str()))
                        .unwrap_or("ExternalComponent")
                        .replace("~1", "_")
                        .replace("~0", "_");
                    let mut name = raw_name.clone();
                    let mut suffix = 2usize;
                    while reserved_components.contains(&(section.to_string(), name.clone()))
                        || new_components
                            .iter()
                            .any(|(sec, existing, _)| sec == section && existing == &name)
                    {
                        name = format!("{raw_name}_{suffix}");
                        suffix += 1;
                    }
                    let local_ref = format!("#/components/{section}/{name}");
                    imported.insert(canonical_key, local_ref.clone());
                    new_components.push((section.to_string(), name, resolved));
                    map.insert("$ref".to_string(), Value::String(local_ref));
                    return;
                }
            }
            for child in map.values_mut() {
                bundle_node(
                    child,
                    base_path,
                    imported,
                    new_components,
                    visited,
                    reserved_components,
                    depth + 1,
                );
            }
        }
        Value::Array(items) => {
            for item in items {
                bundle_node(
                    item,
                    base_path,
                    imported,
                    new_components,
                    visited,
                    reserved_components,
                    depth + 1,
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{Format, Severity, SpecDocument, analyze, is_public_ip, public_addresses};
    use std::net::IpAddr;
    use std::path::Path;
    use url::Url;

    const VALID_30_YAML: &str = include_str!("../tests/fixtures/spec-core/valid-3.0.yaml");
    const VALID_31_JSON: &str = include_str!("../tests/fixtures/spec-core/valid-3.1.json");
    const MISSING_TITLE_YAML: &str = include_str!("../tests/fixtures/spec-core/missing-title.yaml");
    const EXTERNAL_REF_YAML: &str = include_str!("../tests/fixtures/spec-core/external-ref.yaml");
    const UNSUPPORTED_VERSION_YAML: &str =
        include_str!("../tests/fixtures/spec-core/unsupported-version.yaml");
    const MALFORMED_JSON: &str = include_str!("../tests/fixtures/spec-core/malformed.json");

    #[test]
    fn parses_and_validates_openapi_31_yaml() {
        let source = "openapi: 3.1.0\ninfo:\n  title: Demo\n  version: 1.0.0\npaths: {}\n";
        let analysis = analyze(source, Format::Yaml, None, false);

        assert!(matches!(analysis.document, Some(SpecDocument::V31(_))));
        assert!(analysis.diagnostics.is_empty());

        let source = "openapi: 3.0.3\ninfo:\n  title: Demo\n  version: 1.0.0\npaths: {}\n";
        let analysis = analyze(source, Format::Yaml, None, false);
        assert!(matches!(analysis.document, Some(SpecDocument::V30 { .. })));
        assert!(
            analysis
                .document
                .as_ref()
                .is_some_and(SpecDocument::is_normalized)
        );
        assert!(analysis.diagnostics.is_empty());
    }

    #[test]
    fn remote_reference_policy_rejects_private_and_special_use_addresses() {
        for address in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.1.1",
            "198.18.0.1",
            "203.0.113.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "2001:db8::1",
        ] {
            assert!(
                !is_public_ip(address.parse::<IpAddr>().unwrap()),
                "{address}"
            );
        }
        assert!(is_public_ip("1.1.1.1".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));

        for url in [
            "http://127.0.0.1/spec.json",
            "http://169.254.169.254/latest/meta-data/",
            "http://localhost/spec.json",
            "https://user:password@example.com/spec.json",
        ] {
            assert!(
                public_addresses(&Url::parse(url).unwrap()).is_err(),
                "{url}"
            );
        }
    }

    #[test]
    fn validates_fixture_corpus_and_snapshots_diagnostics() {
        for (source, format) in [(VALID_30_YAML, Format::Yaml), (VALID_31_JSON, Format::Json)] {
            let analysis = analyze(source, format, None, false);
            assert!(
                analysis.diagnostics.is_empty(),
                "{:#?}",
                analysis.diagnostics
            );
            assert!(analysis.document.is_some());
        }

        let analysis = analyze(MISSING_TITLE_YAML, Format::Yaml, None, false);
        let snapshot = serde_json::to_string_pretty(
            &analysis
                .diagnostics
                .iter()
                .map(|diagnostic| {
                    serde_json::json!({
                        "severity": "error",
                        "message": diagnostic.message.lines().next().unwrap_or_default(),
                        "pointer": diagnostic.pointer,
                        "line": diagnostic.range.start_line + 1,
                        "column": diagnostic.range.start_column + 1,
                    })
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(
            snapshot.trim(),
            include_str!("../tests/snapshots/missing-title.json")
                .replace("\r\n", "\n")
                .trim()
        );
    }

    #[test]
    fn resolves_external_file_references_without_http_fetching() {
        let local_reference = "openapi: 3.1.0\ninfo:\n  title: Local Reference\n  version: 1.0.0\npaths: {}\ncomponents:\n  schemas:\n    Pet:\n      type: object\n    PetList:\n      type: array\n      items:\n        $ref: '#/components/schemas/Pet'\n";
        let local = analyze(local_reference, Format::Yaml, None, false);
        assert!(local.diagnostics.is_empty(), "{:#?}", local.diagnostics);

        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/spec-core/external-ref.yaml");
        let analysis = analyze(EXTERNAL_REF_YAML, Format::Yaml, Some(&path), false);

        assert!(
            analysis.diagnostics.is_empty(),
            "{:#?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn reports_openapi_30_validation_errors_at_the_instance_pointer() {
        let source = "openapi: 3.0.3\ninfo:\n  version: 1.0.0\npaths: {}\n";
        let analysis = analyze(source, Format::Yaml, None, false);

        let diagnostic = analysis
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.pointer.as_deref() == Some("/info")
                    || diagnostic.pointer.as_deref() == Some("/info/title")
            })
            .unwrap_or_else(|| {
                panic!("missing info.title diagnostic: {:#?}", analysis.diagnostics)
            });
        assert_eq!(diagnostic.severity, Severity::Error);
        assert_eq!(diagnostic.range.start_line, 2);
        assert_eq!(diagnostic.range.start_column, 2);
    }

    #[test]
    fn maps_json_pointer_to_json_source_position() {
        let source = "{\n  \"openapi\": \"3.1.0\",\n  \"info\": {\n    \"version\": \"1.0.0\"\n  },\n  \"paths\": {}\n}";
        let analysis = analyze(source, Format::Json, None, false);
        let diagnostic = analysis
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.pointer.as_deref() == Some("/info")
                    || diagnostic.pointer.as_deref() == Some("/info/title")
            })
            .unwrap_or_else(|| {
                panic!("missing info.title diagnostic: {:#?}", analysis.diagnostics)
            });

        assert_eq!(diagnostic.range.start_line, 2);
        assert_eq!(diagnostic.range.start_column, 10);
    }

    #[test]
    fn rejects_unsupported_versions_and_malformed_documents() {
        let unsupported = analyze(UNSUPPORTED_VERSION_YAML, Format::Yaml, None, false);
        assert!(unsupported.document.is_none());
        assert!(
            unsupported.diagnostics[0]
                .message
                .contains("Unsupported OpenAPI")
        );

        let malformed = analyze(MALFORMED_JSON, Format::Json, None, false);
        assert!(malformed.document.is_none());
        assert_eq!(malformed.diagnostics[0].severity, Severity::Error);
    }

    #[test]
    fn lints_broken_refs_duplicate_operation_ids_path_mismatches_and_unused_schemas() {
        let source = r#"openapi: 3.1.0
info:
  title: Lint Test
  version: 1.0.0
paths:
  /pets/{petId}:
    get:
      operationId: getPet
      summary: Get a pet
      responses:
        '200':
          description: ok
          content:
            application/json:
              schema:
                $ref: '#/components/schemas/MissingSchema'
  /other:
    get:
      operationId: getPet
      responses:
        '200':
          description: ok
components:
  schemas:
    UnusedModel:
      type: object
"#;
        let analysis = analyze(source, Format::Yaml, None, false);
        assert!(
            analysis
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error
                    && d.message.contains("Unresolved local $ref"))
        );
        assert!(analysis.diagnostics.iter().any(
            |d| d.severity == Severity::Warning && d.message.contains("Duplicate operationId")
        ));
        assert!(
            analysis
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Warning && d.message.contains("{petId}"))
        );
        assert!(
            analysis
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Info && d.message.contains("UnusedModel"))
        );
        assert!(
            analysis
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Info
                    && d.message.contains("has no summary or description"))
        );
        assert!(!analysis.locations.is_empty());
    }

    #[test]
    fn detects_and_converts_swagger_2_to_valid_openapi_3() {
        let swagger2 = r#"swagger: "2.0"
info:
  title: Legacy Store
  version: 1.0.0
host: api.legacy.example.com
basePath: /v1
schemes:
  - https
consumes:
  - application/json
produces:
  - application/json
securityDefinitions:
  ApiKeyAuth:
    type: apiKey
    in: header
    name: X-API-Key
  BasicAuth:
    type: basic
paths:
  /items:
    post:
      summary: Create item
      parameters:
        - in: body
          name: body
          required: true
          schema:
            $ref: '#/definitions/Item'
      responses:
        '201':
          description: Created
          schema:
            $ref: '#/definitions/Item'
definitions:
  Item:
    type: object
    properties:
      id:
        type: integer
"#;
        let analysis = analyze(swagger2, Format::Yaml, None, false);
        assert!(analysis.is_swagger2);

        let value: serde_json::Value = serde_yaml::from_str(swagger2).unwrap();
        let converted = super::convert_swagger2_to_openapi3(&value).unwrap();
        assert_eq!(converted["openapi"], "3.0.3");
        assert_eq!(
            converted["servers"][0]["url"],
            "https://api.legacy.example.com/v1"
        );
        assert_eq!(
            converted["paths"]["/items"]["post"]["requestBody"]["content"]["application/json"]["schema"]
                ["$ref"],
            "#/components/schemas/Item"
        );
        assert_eq!(
            converted["components"]["securitySchemes"]["BasicAuth"]["type"],
            "http"
        );
        let converted_yaml = serde_yaml::to_string(&converted).unwrap();
        let reanalyzed = analyze(&converted_yaml, Format::Yaml, None, false);
        assert!(
            reanalyzed.diagnostics.is_empty(),
            "converted swagger2 had diagnostics: {:#?}",
            reanalyzed.diagnostics
        );
    }

    #[test]
    fn bundles_external_file_references_into_local_components() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/spec-core/external-ref.yaml");
        let value: serde_json::Value = serde_yaml::from_str(EXTERNAL_REF_YAML).unwrap();
        let (bundled, count) = super::bundle_external_refs(&value, &path).unwrap();
        assert_eq!(count, 1);
        let bundled_yaml = serde_yaml::to_string(&bundled).unwrap();
        assert!(!bundled_yaml.contains("./shared-schemas.yaml"));
        assert!(bundled["components"]["schemas"]["Pet"].is_object());
    }

    #[test]
    fn rejects_external_file_ref_path_traversal_and_absolute_paths() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/spec-core/external-ref.yaml");
        assert!(super::resolve_external_file_ref("/etc/passwd", &path).is_none());
        assert!(super::resolve_external_file_ref("../../../Cargo.toml", &path).is_none());
        assert!(
            super::resolve_external_file_ref(
                "./shared-schemas.yaml#/components/schemas/Pet",
                &path
            )
            .is_some()
        );
    }
}
