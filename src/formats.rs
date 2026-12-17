//! Document format detection, conversion and formatting helpers.

use std::path::Path;
pub(crate) fn language_for_path(path: &Path, contents: &str) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("json") => "json",
        Some("yaml" | "yml") => "yaml",
        _ if contents.trim_start().starts_with('{') => "json",
        _ => "yaml",
    }
}

pub(crate) fn language_from_string(language: &str) -> &'static str {
    language_from_string_checked(language).unwrap_or("yaml")
}

pub(crate) fn language_from_string_checked(language: &str) -> Option<&'static str> {
    match language {
        "json" => Some("json"),
        "yaml" | "yml" => Some("yaml"),
        _ => None,
    }
}

pub(crate) fn convert_document(source: &str, target: &str) -> Option<String> {
    serialize_document(&parse_document_value(source)?, target)
}

pub(crate) fn format_document_code_action(
    source: &str,
    language: &str,
    title: &str,
) -> Option<lsp_types::CodeAction> {
    format_document_contents(source, language)?;
    Some(lsp_types::CodeAction {
        title: title.to_string(),
        kind: Some(lsp_types::CodeActionKind::SOURCE),
        ..Default::default()
    })
}

pub(crate) fn format_document_contents(source: &str, language: &str) -> Option<String> {
    format_document_contents_with_indent(source, language, 2)
}

pub(crate) fn format_document_contents_with_indent(
    source: &str,
    language: &str,
    indent_size: u8,
) -> Option<String> {
    let value = parse_document_value(source)?;
    if !value.is_object() {
        return None;
    }
    let formatted = serialize_document_with_indent(&value, language, indent_size)?;
    (formatted != source).then_some(formatted)
}

pub(crate) fn parse_document_value(source: &str) -> Option<serde_json::Value> {
    if source.trim_start().starts_with('{') {
        serde_json::from_str(source).ok().or_else(|| serde_yaml::from_str(source).ok())
    } else {
        serde_yaml::from_str(source).ok().or_else(|| serde_json::from_str(source).ok())
    }
}

pub(crate) fn serialize_document(value: &serde_json::Value, target: &str) -> Option<String> {
    serialize_document_with_indent(value, target, 2)
}

pub(crate) fn serialize_document_with_indent(
    value: &serde_json::Value,
    target: &str,
    indent_size: u8,
) -> Option<String> {
    match target {
        "json" => {
            if indent_size == 4 {
                let mut buf = Vec::new();
                let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
                let mut serializer = serde_json::Serializer::with_formatter(&mut buf, formatter);
                serde::Serialize::serialize(value, &mut serializer).ok()?;
                String::from_utf8(buf).ok()
            } else {
                serde_json::to_string_pretty(value).ok()
            }
        }
        "yaml" | "yml" => serde_yaml::to_string(&value).ok(),
        _ => None,
    }
}

pub(crate) fn file_stem(title: &str) -> &str {
    Path::new(title)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("openapi")
}
