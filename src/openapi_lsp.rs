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
