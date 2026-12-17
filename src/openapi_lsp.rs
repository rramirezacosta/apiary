//! Editor integrations for OpenAPI documents: format code actions and
//! `$ref` go-to-definition.

use gpui_kit::{
    base::input::{CodeActionProvider, EditorState},
    *,
};

use crate::formats::{format_document_code_action, format_document_contents};
pub(crate) struct OpenApiFormatCodeActionProvider {
    pub(crate) language: &'static str,
    pub(crate) title: String,
}

impl CodeActionProvider for OpenApiFormatCodeActionProvider {
    fn id(&self) -> SharedString {
        "apiary-openapi-format".into()
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        _range: std::ops::Range<usize>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<lsp_types::CodeAction>>> {
        let source = state.read(cx).text().to_string();
        let action = format_document_code_action(&source, self.language, &self.title);
        Task::ready(Ok(action.into_iter().collect()))
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        _action: lsp_types::CodeAction,
        _push_to_history: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<()>> {
        let source = state.read(cx).text().to_string();
        if let Some(formatted) = format_document_contents(&source, self.language) {
            let _ = state.update(cx, |state, cx| state.replace_all(formatted, window, cx));
        }
        Task::ready(Ok(()))
    }
}

pub(crate) struct OpenApiDefinitionProvider;

impl gpui_kit::base::input::DefinitionProvider for OpenApiDefinitionProvider {
    fn definitions(
        &self,
        text: &gpui_kit::base::input::Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<Result<Vec<lsp_types::LocationLink>>> {
        Task::ready(Ok(
            find_openapi_definition(text, offset).into_iter().collect(),
        ))
    }
}

pub(crate) fn find_openapi_definition(
    text: &gpui_kit::base::input::Rope,
    offset: usize,
) -> Option<lsp_types::LocationLink> {
    use gpui_kit::base::input::RopeExt as _;

    let document = text.to_string();
    if offset > document.len() {
        return None;
    }
    let position = text.offset_to_position(offset);
    let line_start = text.line_start_offset(position.line as usize);
    let line_end = text
        .line_end_offset(position.line as usize)
        .min(document.len());
    if line_start >= line_end {
        return None;
    }
    let line = &document[line_start..line_end];
    let column = offset.saturating_sub(line_start).min(line.len());

    let Some((reference_start, reference_end)) = quoted_value_at(line, column) else {
        return None;
    };
    let prefix = line[..reference_start.saturating_sub(1)].trim_end();
    if !(prefix.ends_with("$ref:")
        || prefix.ends_with("\"$ref\":")
        || prefix.ends_with("'$ref':"))
    {
        return None;
    }
    let Some(pointer) = line[reference_start..reference_end].strip_prefix("#/") else {
        return None;
    };
    let segments = pointer
        .split('/')
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"))
        .collect::<Vec<_>>();
    let Some((target_start, target_end)) = find_definition_key(&document, &segments) else {
        return None;
    };

    let origin_start = text.offset_to_position(line_start + reference_start);
    let origin_end = text.offset_to_position(line_start + reference_end);
    let target_selection_start = text.offset_to_position(target_start);
    let target_selection_end = text.offset_to_position(target_end);

    Some(lsp_types::LocationLink {
        origin_selection_range: Some(lsp_types::Range::new(origin_start, origin_end)),
        target_uri: "file:///openapi".parse().ok()?,
        target_range: lsp_types::Range::new(target_selection_start, target_selection_end),
        target_selection_range: lsp_types::Range::new(target_selection_start, target_selection_end),
    })
}

fn quoted_value_at(line: &str, column: usize) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut open: Option<(usize, u8)> = None;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        match open {
            Some((start, quote)) => {
                if byte == b'\\' && quote == b'"' {
                    index += 2;
                    continue;
                }
                if byte == quote {
                    if start < column && column <= index {
                        return Some((start + 1, index));
                    }
                    open = None;
                }
            }
            None if byte == b'"' || byte == b'\'' => open = Some((index, byte)),
            _ => {}
        }
        index += 1;
    }
    None
}

fn find_definition_key(document: &str, segments: &[String]) -> Option<(usize, usize)> {
    let mut lines = Vec::new();
    let mut offset = 0;
    for line in document.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let body = body.strip_suffix('\r').unwrap_or(body);
        lines.push((offset, body));
        offset += line.len();
    }

    let mut last_indent = None;
    let mut search_index = 0;
    let mut found = None;
    for segment in segments {
        let mut matched = None;
        for (line_index, (line_offset, body)) in lines.iter().enumerate().skip(search_index) {
            let indent = body.len() - body.trim_start().len();
            if last_indent.map_or(true, |last_indent| indent > last_indent)
                && let Some((start, end)) = key_span_in_line(body, segment)
            {
                matched = Some((line_index, line_offset + start, line_offset + end, indent));
                break;
            }
        }
        let (line_index, start, end, indent) = matched?;
        search_index = line_index + 1;
        last_indent = Some(indent);
        found = Some((start, end));
    }
    found
}

/// Resolves a sequence of OpenAPI keys (e.g. `["paths", "/pets", "get"]` or
/// `["components", "schemas", "Pet"]`) to a 0-based `(line, column)` location
/// in a YAML or JSON document.
pub(crate) fn find_line_for_pointer(document: &str, segments: &[&str]) -> Option<(usize, usize)> {
    let owned: Vec<String> = segments.iter().map(|segment| (*segment).to_string()).collect();
    let (start_offset, _) = find_definition_key(document, &owned)?;
    let prefix = &document[..start_offset.min(document.len())];
    let line = prefix.bytes().filter(|&b| b == b'\n').count();
    let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
    let column = prefix[line_start..].chars().count();
    Some((line, column))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OpenApiSymbolAtLine {
    Operation { path: String, method: String },
    Schema { name: String },
}

/// Finds the OpenAPI operation or schema enclosing a 0-based line number in a
/// YAML or pretty-printed JSON document.
pub(crate) fn find_symbol_at_line(
    document: &str,
    target_line: usize,
) -> Option<OpenApiSymbolAtLine> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (line_index, raw_line) in document.lines().enumerate() {
        if line_index > target_line {
            break;
        }
        let body = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = body.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "{" || trimmed == "}" || trimmed == "}," {
            continue;
        }
        let indent = body.len() - body.trim_start().len();
        if let Some(key) = extract_key_from_line(body) {
            while stack
                .last()
                .is_some_and(|(last_indent, _)| *last_indent >= indent)
            {
                stack.pop();
            }
            stack.push((indent, key));
        }
    }

    if stack.len() >= 3 && stack[0].1 == "paths" {
        let path = stack[1].1.clone();
        let method_lower = stack[2].1.to_ascii_lowercase();
        if matches!(
            method_lower.as_str(),
            "get" | "post" | "put" | "patch" | "delete" | "options" | "head" | "trace"
        ) {
            return Some(OpenApiSymbolAtLine::Operation {
                path,
                method: method_lower.to_ascii_uppercase(),
            });
        }
    }
    if stack.len() >= 3 && stack[0].1 == "components" && stack[1].1 == "schemas" {
        return Some(OpenApiSymbolAtLine::Schema {
            name: stack[2].1.clone(),
        });
    }
    None
}

fn extract_key_from_line(line: &str) -> Option<String> {
    let rest = line.trim_start();
    if rest.starts_with('-') {
        return None;
    }
    for quote in ['"', '\''] {
        if let Some(after_open) = rest.strip_prefix(quote) {
            let mut key = String::new();
            let mut chars = after_open.chars().peekable();
            while let Some(ch) = chars.next() {
                if ch == '\\' && quote == '"' {
                    if let Some(escaped) = chars.next() {
                        key.push(escaped);
                    }
                    continue;
                }
                if ch == quote {
                    let remainder: String = chars.collect();
                    if remainder.trim_start().starts_with(':') {
                        return Some(key);
                    }
                    return None;
                }
                key.push(ch);
            }
            return None;
        }
    }
    let colon = rest.find(':')?;
    let key = rest[..colon].trim_end();
    if key.is_empty() || key.contains(' ') {
        return None;
    }
    Some(key.to_string())
}

fn key_span_in_line(line: &str, key: &str) -> Option<(usize, usize)> {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];
    for quote in ['"', '\''] {
        let Some(after_quote) = rest.strip_prefix(quote) else {
            continue;
        };
        let Some(after_key) = after_quote.strip_prefix(key) else {
            continue;
        };
        if let Some(after_closing_quote) = after_key.strip_prefix(quote)
            && after_closing_quote.trim_start().starts_with(':')
        {
            return Some((indent + 1, indent + 1 + key.len()));
        }
    }
    let after_key = rest.strip_prefix(key)?;
    if after_key.starts_with(':') {
        return Some((indent, indent + key.len()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{find_line_for_pointer, find_symbol_at_line, OpenApiSymbolAtLine};

    const SAMPLE: &str = "\
openapi: 3.1.0
paths:
  /pets:
    get:
      summary: List pets
      parameters:
        - name: limit
components:
  schemas:
    Pet:
      type: object
      properties:
        id:
          type: integer
";

    #[test]
    fn resolves_operation_and_schema_lines() {
        assert_eq!(find_line_for_pointer(SAMPLE, &["paths", "/pets", "get"]), Some((3, 4)));
        assert_eq!(
            find_line_for_pointer(SAMPLE, &["components", "schemas", "Pet"]),
            Some((9, 4))
        );
    }

    #[test]
    fn resolves_symbol_at_cursor_line() {
        assert_eq!(
            find_symbol_at_line(SAMPLE, 5),
            Some(OpenApiSymbolAtLine::Operation {
                path: "/pets".to_string(),
                method: "GET".to_string(),
            })
        );
        assert_eq!(
            find_symbol_at_line(SAMPLE, 12),
            Some(OpenApiSymbolAtLine::Schema {
                name: "Pet".to_string(),
            })
        );
        assert_eq!(find_symbol_at_line(SAMPLE, 0), None);
    }
}
