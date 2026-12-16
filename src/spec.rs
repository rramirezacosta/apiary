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
        let mut current = Url::parse(url).map_err(|_| RetrieveError::new("Invalid remote reference URL"))?;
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
            if host.parse::<IpAddr>().is_err() {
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
                    return Err(RetrieveError::new("Remote reference exceeded redirect limit"));
                }
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| RetrieveError::new("Remote reference redirect has no valid location"))?;
                current = current
                    .join(location)
                    .map_err(|_| RetrieveError::new("Remote reference redirect URL is invalid"))?;
                continue;
            }
            if !response.status().is_success() {
                return Err(RetrieveError::new("Remote reference returned an unsuccessful status"));
            }
            if response
                .content_length()
                .is_some_and(|length| length > MAX_REMOTE_REF_BYTES as u64)
            {
                return Err(RetrieveError::new("Remote reference exceeds the 2 MiB size limit"));
            }
            let mut bytes = Vec::with_capacity(MAX_REMOTE_REF_BYTES.min(64 * 1024));
            response
                .take(MAX_REMOTE_REF_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| RetrieveError::new("Could not read remote reference"))?;
            if bytes.len() > MAX_REMOTE_REF_BYTES {
                return Err(RetrieveError::new("Remote reference exceeds the 2 MiB size limit"));
            }
            return Ok(bytes);
        }
        Err(RetrieveError::new("Remote reference exceeded redirect limit"))
    }
}

fn public_addresses(url: &Url) -> Result<Vec<SocketAddr>, String> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Only credential-free HTTP(S) references are allowed".to_string());
    }
    let host = url.host_str().ok_or_else(|| "Remote reference has no host".to_string())?;
    let normalized_host = host.trim_end_matches('.').to_ascii_lowercase();
    if normalized_host == "localhost"
        || normalized_host.ends_with(".localhost")
        || normalized_host.ends_with(".local")
    {
        return Err("Remote references to local hosts are not allowed".to_string());
    }
    let port = url.port_or_known_default().ok_or_else(|| "Remote reference has no port".to_string())?;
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
        normalized: Option<roas::v3_1::spec::Spec>,
    },
    V31(roas::v3_1::spec::Spec),
}

impl SpecDocument {
    pub fn version_label(&self) -> &'static str {
        match self {
            Self::V30 { source: _source, .. } => "OpenAPI 3.0",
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
}

#[derive(Clone, Debug)]
struct Location {
    start_line: usize,
    start_column: usize,
    end_line: usize,
    end_column: usize,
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
            };
        }
    };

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
        Outcome::Error(message) => vec![make_diagnostic(
            Severity::Error,
            message,
            None,
            &locations,
        )],
    };

    let preview_value = value.clone();
    let (document, model_error) = match version {
        SpecVersion::V3_0 => match serde_json::from_value::<roas::v3_0::spec::Spec>(value) {
            Ok(source) => match roas::v3_1::spec::Spec::try_from(source.clone()) {
                Ok(normalized) => (
                    Some(SpecDocument::V30 {
                        source,
                        normalized: Some(normalized),
                    }),
                    None,
                ),
                Err(error) => (
                    Some(SpecDocument::V30 {
                        source,
                        normalized: None,
                    }),
                    Some(format!("Could not normalize the OpenAPI 3.0 model: {error}")),
                ),
            },
            Err(error) => (None, Some(format!("Could not build the OpenAPI 3.0 model: {error}"))),
        },
        SpecVersion::V3_1 => match serde_json::from_value::<roas::v3_1::spec::Spec>(value) {
            Ok(spec) => (Some(SpecDocument::V31(spec)), None),
            Err(error) => (None, Some(format!("Could not build the OpenAPI 3.1 model: {error}"))),
        },
        _ => unreachable!("version was restricted to OpenAPI 3.0 and 3.1"),
    };
    if diagnostics.is_empty() {
        if let Some(message) = model_error {
            diagnostics.push(make_diagnostic(Severity::Error, message, None, &locations));
        }
    }

    Analysis {
        document,
        diagnostics,
        value: Some(preview_value),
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
                if let yaml_spanned::Value::String(key) = &key.inner {
                    path.push(key.clone());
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

fn validation_diagnostic(error: &ValidationError, locations: &HashMap<String, Location>) -> Diagnostic {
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

#[cfg(test)]
mod tests {
    use super::{analyze, is_public_ip, public_addresses, Format, Severity, SpecDocument};
    use std::net::IpAddr;
    use std::path::Path;
    use url::Url;

    const VALID_30_YAML: &str =
        include_str!("../tests/fixtures/spec-core/valid-3.0.yaml");
    const VALID_31_JSON: &str =
        include_str!("../tests/fixtures/spec-core/valid-3.1.json");
    const MISSING_TITLE_YAML: &str =
        include_str!("../tests/fixtures/spec-core/missing-title.yaml");
    const EXTERNAL_REF_YAML: &str =
        include_str!("../tests/fixtures/spec-core/external-ref.yaml");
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
        assert!(analysis
            .document
            .as_ref()
            .is_some_and(SpecDocument::is_normalized));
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
            assert!(!is_public_ip(address.parse::<IpAddr>().unwrap()), "{address}");
        }
        assert!(is_public_ip("1.1.1.1".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));

        for url in [
            "http://127.0.0.1/spec.json",
            "http://169.254.169.254/latest/meta-data/",
            "http://localhost/spec.json",
            "https://user:password@example.com/spec.json",
        ] {
            assert!(public_addresses(&Url::parse(url).unwrap()).is_err(), "{url}");
        }
    }

    #[test]
    fn validates_fixture_corpus_and_snapshots_diagnostics() {
        for (source, format) in [(VALID_30_YAML, Format::Yaml), (VALID_31_JSON, Format::Json)] {
            let analysis = analyze(source, format, None, false);
            assert!(analysis.diagnostics.is_empty(), "{:#?}", analysis.diagnostics);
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
            include_str!("../tests/snapshots/missing-title.json").trim()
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

        assert!(analysis.diagnostics.is_empty(), "{:#?}", analysis.diagnostics);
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
            .unwrap_or_else(|| panic!("missing info.title diagnostic: {:#?}", analysis.diagnostics));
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
            .unwrap_or_else(|| panic!("missing info.title diagnostic: {:#?}", analysis.diagnostics));

        assert_eq!(diagnostic.range.start_line, 2);
        assert_eq!(diagnostic.range.start_column, 10);
    }

    #[test]
    fn rejects_unsupported_versions_and_malformed_documents() {
        let unsupported = analyze(
            UNSUPPORTED_VERSION_YAML,
            Format::Yaml,
            None,
            false,
        );
        assert!(unsupported.document.is_none());
        assert!(unsupported.diagnostics[0].message.contains("Unsupported OpenAPI"));

        let malformed = analyze(MALFORMED_JSON, Format::Json, None, false);
        assert!(malformed.document.is_none());
        assert_eq!(malformed.diagnostics[0].severity, Severity::Error);
    }
}