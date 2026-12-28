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
        Some("proto") => "proto",
        Some("graphql" | "gql" | "graphqls") => crate::graphql::LANGUAGE,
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
        "proto" => Some("proto"),
        "graphql" | "gql" | "graphqls" => Some(crate::graphql::LANGUAGE),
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
    if language == crate::graphql::LANGUAGE {
        return crate::graphql::format_source(source);
    }
    if language == "proto" {
        let formatted = crate::proto::format_source(source, indent_size as usize);
        return (formatted != source).then_some(formatted);
    }
    let value = parse_document_value(source)?;
    if !value.is_object() {
        return None;
    }
    let formatted = serialize_document_with_indent(&value, language, indent_size)?;
    (formatted != source).then_some(formatted)
}

pub(crate) fn parse_document_value(source: &str) -> Option<serde_json::Value> {
    if source.trim_start().starts_with('{') {
        serde_json::from_str(source)
            .ok()
            .or_else(|| serde_yaml::from_str(source).ok())
    } else {
        serde_yaml::from_str(source)
            .ok()
            .or_else(|| serde_json::from_str(source).ok())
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
        "yaml" | "yml" => {
            let yaml = serde_yaml::to_string(&value).ok()?;
            if indent_size == 4 {
                Some(reindent_yaml_to_four_spaces(&yaml))
            } else {
                Some(yaml)
            }
        }
        _ => None,
    }
}

fn reindent_yaml_to_four_spaces(yaml: &str) -> String {
    let mut out = String::with_capacity(yaml.len() + yaml.len() / 4);
    let mut block_scalar_indent: Option<usize> = None;
    for line in yaml.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let leading_spaces = trimmed.bytes().take_while(|&b| b == b' ').count();
        if let Some(base_indent) = block_scalar_indent {
            if trimmed.trim().is_empty() || leading_spaces > base_indent {
                let extra = leading_spaces.saturating_sub(base_indent);
                out.push_str(&" ".repeat(base_indent * 2 + extra));
                out.push_str(&line[leading_spaces..]);
                continue;
            }
            block_scalar_indent = None;
        }
        out.push_str(&" ".repeat(leading_spaces * 2));
        out.push_str(&line[leading_spaces..]);
        let content = trimmed.trim_end();
        if content.ends_with(": |")
            || content.ends_with(": |-")
            || content.ends_with(": |+")
            || content.ends_with(": >")
            || content.ends_with(": >-")
            || content.ends_with(": >+")
        {
            block_scalar_indent = Some(leading_spaces);
        }
    }
    out
}

/// Returns true if a YAML source string contains comment lines or inline `#` comments.
pub(crate) fn has_yaml_comments(source: &str) -> bool {
    for line in source.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            return true;
        }
        let mut in_single = false;
        let mut in_double = false;
        let mut prev = ' ';
        for ch in trimmed.chars() {
            match ch {
                '\'' if !in_double => in_single = !in_single,
                '"' if !in_single && prev != '\\' => in_double = !in_double,
                '#' if !in_single && !in_double && prev.is_whitespace() => return true,
                _ => {}
            }
            prev = ch;
        }
    }
    false
}

pub(crate) fn convert_swagger2_document(
    source: &str,
    target: &str,
    indent_size: u8,
) -> Result<String, String> {
    let value = parse_document_value(source)
        .ok_or_else(|| "Could not parse the document as YAML or JSON".to_string())?;
    let converted = crate::spec::convert_swagger2_to_openapi3(&value)?;
    serialize_document_with_indent(&converted, target, indent_size)
        .ok_or_else(|| "Could not serialize the converted OpenAPI 3.0 document".to_string())
}

pub(crate) fn bundle_document_contents(
    source: &str,
    base_path: &Path,
    target: &str,
    indent_size: u8,
) -> Result<(String, usize), String> {
    let value = parse_document_value(source)
        .ok_or_else(|| "Could not parse the document as YAML or JSON".to_string())?;
    let (bundled, count) = crate::spec::bundle_external_refs(&value, base_path)?;
    let serialized = serialize_document_with_indent(&bundled, target, indent_size)
        .ok_or_else(|| "Could not serialize the bundled OpenAPI document".to_string())?;
    Ok((serialized, count))
}

pub(crate) fn file_stem(title: &str) -> &str {
    Path::new(title)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("openapi")
}
