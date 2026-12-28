//! Editor integrations for `.proto` documents: context-aware completions and hover docs.
//!
//! Diagnostics for protobuf documents come from [`crate::proto::analyze`] through the regular
//! validation pipeline; this module only covers the interactive editor helpers.

use gpui_kit::{
    base::input::{CompletionProvider, HoverProvider, Rope, RopeExt as _},
    *,
};

const SCALAR_TYPES: &[(&str, &str)] = &[
    ("double", "64-bit IEEE 754 floating point"),
    ("float", "32-bit IEEE 754 floating point"),
    ("int32", "Variable-length signed 32-bit integer"),
    ("int64", "Variable-length signed 64-bit integer"),
    ("uint32", "Variable-length unsigned 32-bit integer"),
    ("uint64", "Variable-length unsigned 64-bit integer"),
    ("sint32", "Zig-zag encoded signed 32-bit integer"),
    ("sint64", "Zig-zag encoded signed 64-bit integer"),
    ("fixed32", "Fixed-width unsigned 32-bit integer"),
    ("fixed64", "Fixed-width unsigned 64-bit integer"),
    ("sfixed32", "Fixed-width signed 32-bit integer"),
    ("sfixed64", "Fixed-width signed 64-bit integer"),
    ("bool", "true or false"),
    ("string", "UTF-8 text"),
    ("bytes", "Arbitrary byte sequence"),
];

const KEYWORDS: &[(&str, &str)] = &[
    (
        "syntax",
        "Declares the protobuf syntax version, e.g. proto3",
    ),
    ("edition", "Declares the protobuf edition"),
    ("package", "Namespaces this file's declarations"),
    ("import", "Pulls in another .proto file"),
    ("option", "Sets a file, message, field or method option"),
    ("message", "Declares a message type"),
    ("enum", "Declares an enum type"),
    ("service", "Declares a gRPC service"),
    ("rpc", "Declares a gRPC method inside a service"),
    ("returns", "Declares an rpc's response type"),
    ("stream", "Marks an rpc parameter as a stream"),
    ("oneof", "Groups fields where at most one is set"),
    ("map", "Declares a map field, e.g. map<string, int32>"),
    ("repeated", "Marks a field as a list"),
    ("optional", "Marks explicit field presence"),
    ("required", "Marks a proto2 field as required"),
    ("reserved", "Reserves field numbers or names"),
    ("extend", "Extends a message with additional fields"),
    ("extensions", "Declares an extension range (proto2)"),
    ("group", "Declares a proto2 group"),
    ("true", "Boolean literal"),
    ("false", "Boolean literal"),
];

pub(crate) struct ProtoCompletionProvider;

impl CompletionProvider for ProtoCompletionProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: lsp_types::CompletionContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<lsp_types::CompletionResponse>> {
        let items = compute_proto_completions(text, offset);
        Task::ready(Ok(lsp_types::CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text
            .chars()
            .any(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '{' | '(' | ' '))
    }
}

pub(crate) fn compute_proto_completions(
    text: &Rope,
    offset: usize,
) -> Vec<lsp_types::CompletionItem> {
    let document = text.to_string();
    let clamped = floor_char_boundary(&document, offset);
    let position = text.offset_to_position(clamped);
    let line_index = position.line as usize;
    let line_start = floor_char_boundary(&document, text.line_start_offset(line_index));
    let line_end = floor_char_boundary(&document, text.line_end_offset(line_index));
    if line_start > clamped || clamped > line_end {
        return Vec::new();
    }
    let line = &document[line_start..line_end];
    let column = floor_char_boundary(line, clamped.saturating_sub(line_start));
    let before_cursor = &line[..column];

    let prefix_start = before_cursor
        .char_indices()
        .rev()
        .find(|(_, ch)| !(ch.is_alphanumeric() || matches!(ch, '_' | '.')))
        .map(|(index, ch)| index + ch.len_utf8())
        .unwrap_or(0);
    let prefix = before_cursor[prefix_start..].to_ascii_lowercase();
    let replace_start = text.offset_to_position(line_start + prefix_start);
    let replace_end = position;

    let trimmed = before_cursor.trim_start();
    let inside_service = enclosing_block(&document[..clamped], "service");
    let after_rpc = trimmed.starts_with("rpc")
        || (inside_service && (trimmed.contains("returns") || trimmed.contains('(')));

    let declared = declared_proto_symbols(&document);
    let mut candidates: Vec<(String, &'static str, lsp_types::CompletionItemKind)> = Vec::new();

    if after_rpc {
        for (kind, name) in &declared {
            if matches!(*kind, "message") {
                candidates.push((
                    name.clone(),
                    "Message type",
                    lsp_types::CompletionItemKind::STRUCT,
                ));
            }
        }
    }
    if inside_service {
        candidates.push((
            "rpc".to_string(),
            "Declare a gRPC method",
            lsp_types::CompletionItemKind::KEYWORD,
        ));
    }
    for (keyword, detail) in KEYWORDS {
        candidates.push((
            (*keyword).to_string(),
            detail,
            lsp_types::CompletionItemKind::KEYWORD,
        ));
    }
    for (scalar, detail) in SCALAR_TYPES {
        candidates.push((
            (*scalar).to_string(),
            detail,
            lsp_types::CompletionItemKind::CLASS,
        ));
    }
    for (kind, name) in &declared {
        let (detail, item_kind) = match *kind {
            "message" => ("Message", lsp_types::CompletionItemKind::STRUCT),
            "enum" => ("Enum", lsp_types::CompletionItemKind::ENUM),
            _ => ("Service", lsp_types::CompletionItemKind::INTERFACE),
        };
        candidates.push((name.clone(), detail, item_kind));
    }

    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter(|(label, _, _)| {
            (prefix.is_empty() || label.to_ascii_lowercase().starts_with(&prefix))
                && seen.insert(label.clone())
        })
        .map(|(label, detail, kind)| lsp_types::CompletionItem {
            label: label.clone(),
            kind: Some(kind),
            detail: Some(detail.to_string()),
            text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
                range: lsp_types::Range::new(replace_start, replace_end),
                new_text: label,
            })),
            ..Default::default()
        })
        .collect()
}

fn floor_char_boundary(text: &str, offset: usize) -> usize {
    let mut index = offset.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// Whether the cursor sits inside an unclosed `keyword ... {` block.
fn enclosing_block(before: &str, keyword: &str) -> bool {
    let mut stack: Vec<bool> = Vec::new();
    let mut pending_keyword = false;
    for line in before.lines() {
        let code = line.split("//").next().unwrap_or(line);
        let trimmed = code.trim_start();
        if trimmed.starts_with(keyword)
            && trimmed
                .as_bytes()
                .get(keyword.len())
                .is_some_and(u8::is_ascii_whitespace)
        {
            pending_keyword = true;
        }
        let mut in_quote: Option<char> = None;
        let mut escaped = false;
        for ch in code.chars() {
            if let Some(quote) = in_quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == quote {
                    in_quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => in_quote = Some(ch),
                '{' => {
                    stack.push(pending_keyword);
                    pending_keyword = false;
                }
                '}' => {
                    stack.pop();
                    pending_keyword = false;
                }
                ';' => pending_keyword = false,
                _ => {}
            }
        }
    }
    stack.iter().any(|&inside| inside)
}

fn declared_proto_symbols(document: &str) -> Vec<(&'static str, String)> {
    let mut symbols = Vec::new();
    for line in document.lines() {
        let trimmed = line.trim_start();
        for kind in ["message", "enum", "service"] {
            if let Some(rest) = trimmed.strip_prefix(kind)
                && rest.starts_with(char::is_whitespace)
            {
                let name = rest
                    .trim_start()
                    .split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                    .next()
                    .unwrap_or_default();
                if !name.is_empty() {
                    symbols.push((kind, name.to_string()));
                }
            }
        }
    }
    symbols
}

pub(crate) struct ProtoHoverProvider;

impl HoverProvider for ProtoHoverProvider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<Option<lsp_types::Hover>>> {
        Task::ready(Ok(compute_proto_hover(text, offset)))
    }
}

pub(crate) fn compute_proto_hover(text: &Rope, offset: usize) -> Option<lsp_types::Hover> {
    let document = text.to_string();
    let clamped = floor_char_boundary(&document, offset);
    let (start, end) = word_span(&document, clamped)?;
    let word = document[start..end].trim_matches('.');
    if word.is_empty() {
        return None;
    }

    let (title, body) =
        if let Some((_, detail)) = SCALAR_TYPES.iter().find(|(name, _)| *name == word) {
            (format!("`{word}`"), (*detail).to_string())
        } else if let Some((_, detail)) = KEYWORDS.iter().find(|(name, _)| *name == word) {
            (format!("`{word}`"), (*detail).to_string())
        } else if let Some((line, comment)) = find_declaration(&document, word) {
            (
                format!("`{word}`"),
                format!("{comment}\n```proto\n{}\n```", line.trim_end()),
            )
        } else {
            return None;
        };

    let range = lsp_types::Range::new(text.offset_to_position(start), text.offset_to_position(end));
    Some(lsp_types::Hover {
        contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
            kind: lsp_types::MarkupKind::Markdown,
            value: format!("### {title}\n{body}"),
        }),
        range: Some(range),
    })
}

fn word_span(document: &str, offset: usize) -> Option<(usize, usize)> {
    if document.is_empty() {
        return None;
    }
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '.';
    let mut start = floor_char_boundary(document, offset);
    let mut end = start;
    while start > 0 {
        let previous = document[..start].chars().next_back()?;
        if !is_word(previous) {
            break;
        }
        start -= previous.len_utf8();
    }
    while end < document.len() {
        let next = document[end..].chars().next()?;
        if !is_word(next) {
            break;
        }
        end += next.len_utf8();
    }
    (start < end).then_some((start, end))
}

/// Finds a declaration for `name`, returning its line and the comment block above it.
fn find_declaration(document: &str, name: &str) -> Option<(String, String)> {
    let lines = document.lines().collect::<Vec<_>>();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let declared = ["message", "enum", "service", "rpc"].iter().any(|kind| {
            trimmed.strip_prefix(kind).is_some_and(|rest| {
                rest.starts_with(char::is_whitespace)
                    && rest
                        .trim_start()
                        .split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                        .next()
                        == Some(name)
            })
        });
        if !declared {
            continue;
        }
        let mut comment = Vec::new();
        for previous in lines[..index].iter().rev() {
            let trimmed = previous.trim_start();
            if let Some(text) = trimmed.strip_prefix("//") {
                comment.push(text.trim().to_string());
            } else {
                break;
            }
        }
        comment.reverse();
        return Some(((*line).to_string(), comment.join("\n")));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{Rope, compute_proto_completions, compute_proto_hover, enclosing_block};

    fn rope(text: &str) -> Rope {
        Rope::from(text)
    }

    #[test]
    fn completes_declared_types_and_keywords() {
        let text = "syntax = \"proto3\";\nmessage Hello {}\nservice Greeter {\n  ";
        let items = compute_proto_completions(&rope(text), text.len());
        let labels = items
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>();
        assert!(labels.contains(&"Hello"), "{labels:?}");
        assert!(labels.contains(&"rpc"), "{labels:?}");
        assert!(labels.contains(&"string"), "{labels:?}");
    }

    #[test]
    fn hovers_scalar_types_and_declarations() {
        let text = "// Says hello.\nmessage Hello {\n  string name = 1;\n}\n";
        let string_offset = text.find("string").unwrap() + 2;
        let hover = compute_proto_hover(&rope(text), string_offset).unwrap();
        let lsp_types::HoverContents::Markup(markup) = hover.contents else {
            panic!("expected markup");
        };
        assert!(markup.value.contains("UTF-8"));

        let hello_offset = text.find("Hello").unwrap() + 1;
        let hover = compute_proto_hover(&rope(text), hello_offset).unwrap();
        let lsp_types::HoverContents::Markup(markup) = hover.contents else {
            panic!("expected markup");
        };
        assert!(markup.value.contains("Says hello."));
    }

    #[test]
    fn tracks_unclosed_service_blocks() {
        let source = "service Greeter {\n  rpc Say";
        assert!(enclosing_block(source, "service"));
        let closed = "service Greeter {\n  rpc Say(A) returns (B);\n}\nmessage Foo {\n  ";
        assert!(!enclosing_block(closed, "service"));
    }
}
