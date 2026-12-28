//! Editor integrations for OpenAPI documents: format & quick-fix code actions,
//! `$ref` go-to-definition, context-aware completions, and hover documentation.

use std::collections::HashMap;

use gpui_kit::{
    base::input::{
        CodeActionProvider, CompletionProvider, EditorState, HoverProvider, Rope, RopeExt as _,
    },
    *,
};
use serde_json::Value;

use crate::{
    api,
    formats::{
        convert_swagger2_document, format_document_code_action, format_document_contents,
        parse_document_value,
    },
    spec::{SourceRange, extract_path_template_params},
};

const ACTION_FORMAT: &str = "apiary.format";
const ACTION_CONVERT_SWAGGER2: &str = "apiary.convert_swagger2";
const ACTION_ADD_PATH_PARAM_PREFIX: &str = "apiary.add_path_param:";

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
        range: std::ops::Range<usize>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<lsp_types::CodeAction>>> {
        let source = state.read(cx).text().to_string();
        let mut actions = Vec::new();
        if let Some(mut action) = format_document_code_action(&source, self.language, &self.title) {
            action.data = Some(Value::String(ACTION_FORMAT.to_string()));
            actions.push(action);
        }
        if let Some(doc) = parse_document_value(&source) {
            if doc
                .get("swagger")
                .and_then(Value::as_str)
                .is_some_and(|v| v == "2.0" || v.starts_with("2."))
            {
                actions.push(lsp_types::CodeAction {
                    title: "Convert Swagger 2.0 to OpenAPI 3.0".to_string(),
                    kind: Some(lsp_types::CodeActionKind::QUICKFIX),
                    data: Some(Value::String(ACTION_CONVERT_SWAGGER2.to_string())),
                    ..Default::default()
                });
            }
            let safe_start = floor_char_boundary(&source, range.start);
            let target_line = source[..safe_start].bytes().filter(|&b| b == b'\n').count();
            if let Some(OpenApiSymbolAtLine::Operation { path, method }) =
                find_symbol_at_line(&source, target_line)
            {
                for missing in missing_path_params_for_operation(&doc, &path, &method) {
                    actions.push(lsp_types::CodeAction {
                        title: format!("Add missing path parameter `{missing}`"),
                        kind: Some(lsp_types::CodeActionKind::QUICKFIX),
                        data: Some(Value::String(format!(
                            "{ACTION_ADD_PATH_PARAM_PREFIX}{path}\t{method}\t{missing}"
                        ))),
                        ..Default::default()
                    });
                }
            }
        }
        Task::ready(Ok(actions))
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: lsp_types::CodeAction,
        _push_to_history: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<()>> {
        let source = state.read(cx).text().to_string();
        let action_id = action
            .data
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or(ACTION_FORMAT);

        let updated = if action_id == ACTION_CONVERT_SWAGGER2 {
            convert_swagger2_document(&source, self.language, 2).ok()
        } else if let Some(rest) = action_id.strip_prefix(ACTION_ADD_PATH_PARAM_PREFIX) {
            let mut parts = rest.splitn(3, '\t');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(path), Some(method), Some(param_name)) => add_missing_path_param_to_document(
                    &source,
                    self.language,
                    path,
                    method,
                    param_name,
                ),
                _ => None,
            }
        } else {
            format_document_contents(&source, self.language)
        };

        if let Some(formatted) = updated {
            state.update(cx, |state, cx| state.replace_all(formatted, window, cx));
        }
        Task::ready(Ok(()))
    }
}

fn missing_path_params_for_operation(doc: &Value, path: &str, method: &str) -> Vec<String> {
    let template_params = extract_path_template_params(path);
    if template_params.is_empty() {
        return Vec::new();
    }
    let Some(path_item) = doc.get("paths").and_then(|p| p.get(path)) else {
        return Vec::new();
    };
    let method_lower = method.to_ascii_lowercase();
    let Some(op) = path_item.get(&method_lower) else {
        return Vec::new();
    };
    let mut declared = std::collections::HashSet::new();
    for list in [
        path_item.get("parameters").and_then(Value::as_array),
        op.get("parameters").and_then(Value::as_array),
    ]
    .into_iter()
    .flatten()
    {
        for param in list {
            let resolved = param
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix('#'))
                .and_then(|ptr| doc.pointer(ptr))
                .unwrap_or(param);
            if resolved.get("in").and_then(Value::as_str) == Some("path")
                && let Some(name) = resolved.get("name").and_then(Value::as_str)
            {
                declared.insert(name.to_string());
            }
        }
    }
    template_params
        .into_iter()
        .filter(|name| !declared.contains(name))
        .collect()
}

pub(crate) fn add_missing_path_param_to_document(
    source: &str,
    language: &str,
    path: &str,
    method: &str,
    param_name: &str,
) -> Option<String> {
    let mut doc = parse_document_value(source)?;
    let method_lower = method.to_ascii_lowercase();
    let op = doc
        .get_mut("paths")?
        .as_object_mut()?
        .get_mut(path)?
        .as_object_mut()?
        .get_mut(&method_lower)?
        .as_object_mut()?;
    let params = op
        .entry("parameters".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Some(arr) = params.as_array_mut() {
        arr.push(serde_json::json!({
            "name": param_name,
            "in": "path",
            "required": true,
            "schema": {
                "type": "string"
            }
        }));
    }
    crate::formats::serialize_document(&doc, language)
}

pub(crate) struct OpenApiCompletionProvider;

impl CompletionProvider for OpenApiCompletionProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: lsp_types::CompletionContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<lsp_types::CompletionResponse>> {
        let items = compute_openapi_completions(text, offset);
        Task::ready(Ok(lsp_types::CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text.chars().any(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '/' | '#' | '"' | '\'' | ':' | '_' | '-' | '$')
        })
    }
}

pub(crate) struct GraphqlCompletionProvider {
    pub(crate) attached_schema: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}

impl CompletionProvider for GraphqlCompletionProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: lsp_types::CompletionContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<lsp_types::CompletionResponse>> {
        let attached = self.attached_schema.borrow().clone();
        Task::ready(Ok(lsp_types::CompletionResponse::Array(
            compute_graphql_completions(text, offset, attached.as_deref()),
        )))
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text.chars().any(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, ':' | '@' | ' ' | '!' | '[' | ']' | '_')
        })
    }
}

/// GraphQL completions, backed by the schema-aware helpers in
/// `graphql::lsp`.
pub(crate) fn compute_graphql_completions(
    text: &Rope,
    offset: usize,
    attached_schema: Option<&str>,
) -> Vec<lsp_types::CompletionItem> {
    let document = text.to_string();
    crate::graphql::lsp::completions(&document, offset.min(document.len()), attached_schema)
        .into_iter()
        .map(|completion| lsp_types::CompletionItem {
            label: completion.label,
            kind: Some(graphql_completion_kind(completion.kind)),
            detail: Some(completion.detail),
            ..Default::default()
        })
        .collect()
}

fn graphql_completion_kind(
    kind: crate::graphql::lsp::CompletionKind,
) -> lsp_types::CompletionItemKind {
    use crate::graphql::lsp::CompletionKind as Kind;
    match kind {
        Kind::Field => lsp_types::CompletionItemKind::FIELD,
        Kind::Argument => lsp_types::CompletionItemKind::PROPERTY,
        Kind::EnumValue => lsp_types::CompletionItemKind::ENUM_MEMBER,
        Kind::Type => lsp_types::CompletionItemKind::TYPE_PARAMETER,
        Kind::Directive => lsp_types::CompletionItemKind::FUNCTION,
        Kind::Keyword => lsp_types::CompletionItemKind::KEYWORD,
        Kind::Fragment => lsp_types::CompletionItemKind::SNIPPET,
        Kind::Variable => lsp_types::CompletionItemKind::VARIABLE,
    }
}

pub(crate) struct GraphqlHoverProvider {
    pub(crate) attached_schema: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}

impl HoverProvider for GraphqlHoverProvider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<Option<lsp_types::Hover>>> {
        let document = text.to_string();
        let attached = self.attached_schema.borrow().clone();
        let hover =
            crate::graphql::lsp::hover(&document, offset.min(document.len()), attached.as_deref());
        Task::ready(Ok(hover.map(|hover| lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value: hover.markdown,
            }),
            range: Some(lsp_types::Range::new(
                text.offset_to_position(hover.start),
                text.offset_to_position(hover.end),
            )),
        })))
    }
}

pub(crate) struct GraphqlDefinitionProvider {
    pub(crate) attached_schema: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}

impl gpui_kit::base::input::DefinitionProvider for GraphqlDefinitionProvider {
    fn definitions(
        &self,
        text: &gpui_kit::base::input::Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<Result<Vec<lsp_types::LocationLink>>> {
        let document = text.to_string();
        let clamped = offset.min(document.len());
        let attached = self.attached_schema.borrow().clone();
        let definition = crate::graphql::lsp::definition(&document, clamped, attached.as_deref());
        let origin = crate::graphql::lsp::word_at(&document, clamped);
        Task::ready(Ok(definition
            .map(|(start, end)| lsp_types::LocationLink {
                origin_selection_range: origin.map(|(_, start, end)| {
                    lsp_types::Range::new(
                        text.offset_to_position(start),
                        text.offset_to_position(end),
                    )
                }),
                target_uri: "file:///graphql".parse().expect("valid uri"),
                target_range: lsp_types::Range::new(
                    text.offset_to_position(start),
                    text.offset_to_position(end),
                ),
                target_selection_range: lsp_types::Range::new(
                    text.offset_to_position(start),
                    text.offset_to_position(end),
                ),
            })
            .into_iter()
            .collect()))
    }
}

const ACTION_GRAPHQL_INTROSPECTION: &str = "apiary.graphql.introspection_to_sdl";

/// Offers converting an introspection result (JSON or YAML) into SDL.
pub(crate) struct GraphqlIntrospectionCodeActionProvider;

impl CodeActionProvider for GraphqlIntrospectionCodeActionProvider {
    fn id(&self) -> SharedString {
        "apiary-graphql-introspection".into()
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        _range: std::ops::Range<usize>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<lsp_types::CodeAction>>> {
        let source = state.read(cx).text().to_string();
        let actions = if crate::graphql::introspection_to_sdl(&source).is_some() {
            vec![lsp_types::CodeAction {
                title: "Convert GraphQL introspection result to SDL".to_string(),
                kind: Some(lsp_types::CodeActionKind::REFACTOR_REWRITE),
                data: Some(Value::String(ACTION_GRAPHQL_INTROSPECTION.to_string())),
                ..Default::default()
            }]
        } else {
            Vec::new()
        };
        Task::ready(Ok(actions))
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: lsp_types::CodeAction,
        _push_to_history: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<()>> {
        if action.data.as_ref().and_then(Value::as_str) == Some(ACTION_GRAPHQL_INTROSPECTION) {
            let source = state.read(cx).text().to_string();
            if let Some(sdl) = crate::graphql::introspection_to_sdl(&source) {
                state.update(cx, |state, cx| state.replace_all(sdl, window, cx));
            }
        }
        Task::ready(Ok(()))
    }
}

const ACTION_GRAPHQL_MERGE_ATTACHED: &str = "apiary.graphql.merge_attached_schema";

/// Offers writing a fetched attached schema back into the document.
pub(crate) struct GraphqlAttachedSchemaCodeActionProvider {
    pub(crate) attached_schema: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}

impl CodeActionProvider for GraphqlAttachedSchemaCodeActionProvider {
    fn id(&self) -> SharedString {
        "apiary-graphql-attached-schema".into()
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        _range: std::ops::Range<usize>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<lsp_types::CodeAction>>> {
        let attached = self.attached_schema.borrow().clone();
        let actions = match attached {
            Some(attached)
                if crate::graphql::merge_schema_into_source(
                    &state.read(cx).text().to_string(),
                    &attached,
                )
                .is_some() =>
            {
                vec![lsp_types::CodeAction {
                    title: "Merge attached schema into document".to_string(),
                    kind: Some(lsp_types::CodeActionKind::REFACTOR_REWRITE),
                    data: Some(Value::String(ACTION_GRAPHQL_MERGE_ATTACHED.to_string())),
                    ..Default::default()
                }]
            }
            _ => Vec::new(),
        };
        Task::ready(Ok(actions))
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: lsp_types::CodeAction,
        _push_to_history: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<()>> {
        if action.data.as_ref().and_then(Value::as_str) == Some(ACTION_GRAPHQL_MERGE_ATTACHED) {
            let source = state.read(cx).text().to_string();
            let attached = self.attached_schema.borrow().clone();
            if let Some(attached) = attached
                && let Some(merged) = crate::graphql::merge_schema_into_source(&source, &attached)
            {
                state.update(cx, |state, cx| {
                    state.replace_all(merged, window, cx);
                    state.set_highlighter(crate::graphql::LANGUAGE, cx);
                });
                *self.attached_schema.borrow_mut() = None;
            }
        }
        Task::ready(Ok(()))
    }
}

fn floor_char_boundary(text: &str, offset: usize) -> usize {
    let mut index = offset.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

pub(crate) fn compute_openapi_completions(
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

    // 1. Inside `$ref:` value -> complete local `#/components/...` targets.
    if let Some(ref_items) = complete_ref_targets(&document, text, line_start, line, column) {
        return ref_items;
    }

    // 2. Completing a known scalar value after `key: `.
    if let Some((key, value_start_col, typed_value)) = scalar_value_context(before_cursor) {
        let candidates: &[(&str, &str)] = match key.as_str() {
            "in" => &[
                ("path", "Path template parameter (required: true)"),
                ("query", "URL query string parameter"),
                ("header", "HTTP request header parameter"),
                ("cookie", "HTTP Cookie header parameter"),
            ],
            "type" => &[
                ("object", "JSON object with properties"),
                ("array", "JSON array with items schema"),
                ("string", "UTF-8 text string"),
                ("integer", "Whole number"),
                ("number", "Floating-point or decimal number"),
                ("boolean", "true or false"),
                ("null", "Null value (OpenAPI 3.1)"),
            ],
            "format" => &[
                ("uuid", "RFC 4122 UUID string"),
                ("date-time", "RFC 3339 date-time string"),
                ("date", "RFC 3339 full-date string"),
                ("email", "Email address"),
                ("uri", "URI reference"),
                ("int32", "Signed 32-bit integer"),
                ("int64", "Signed 64-bit integer"),
                ("float", "32-bit floating point"),
                ("double", "64-bit floating point"),
                ("binary", "Binary file / octet sequence"),
                ("byte", "Base64-encoded characters"),
                ("password", "UI hint for sensitive input"),
            ],
            "style" => &[
                ("form", "Default for query & cookie (e.g. ?id=3&id=4)"),
                ("simple", "Default for path & header (e.g. 3,4,5)"),
                ("label", "Dot-prefixed path style (e.g. .3.4.5)"),
                ("matrix", "Semicolon-prefixed path style (e.g. ;id=3)"),
                ("spaceDelimited", "Space-separated query array"),
                ("pipeDelimited", "Pipe-separated query array"),
                ("deepObject", "Bracketed query object (e.g. filter[name]=a)"),
            ],
            "scheme" => &[
                ("bearer", "HTTP Bearer token authentication"),
                ("basic", "HTTP Basic username/password authentication"),
                ("digest", "HTTP Digest authentication"),
            ],
            "openapi" => &[
                ("3.1.0", "OpenAPI Specification 3.1.0 (JSON Schema 2020-12)"),
                ("3.0.3", "OpenAPI Specification 3.0.3"),
            ],
            _ => &[],
        };
        if !candidates.is_empty() {
            let replace_start = text.offset_to_position(line_start + value_start_col);
            let replace_end = text.offset_to_position(clamped);
            let prefix_lower = typed_value.to_ascii_lowercase();
            return candidates
                .iter()
                .filter(|(label, _)| {
                    prefix_lower.is_empty() || label.to_ascii_lowercase().starts_with(&prefix_lower)
                })
                .map(|(label, detail)| {
                    make_completion_item(
                        label,
                        label,
                        detail,
                        lsp_types::CompletionItemKind::VALUE,
                        replace_start,
                        replace_end,
                    )
                })
                .collect();
        }
    }

    // 3. Key / keyword completions based on enclosing OpenAPI path.
    let trimmed_before = before_cursor.trim_start();
    if trimmed_before.contains(':') {
        return Vec::new();
    }
    let is_json = document.trim_start().starts_with('{');
    let indent = before_cursor.len() - trimmed_before.len();
    let token_raw = trimmed_before
        .strip_prefix("- ")
        .unwrap_or(trimmed_before)
        .trim_start_matches(['"', '\'']);
    let token_start_col = column.saturating_sub(token_raw.len());
    let replace_start = text.offset_to_position(line_start + token_start_col);
    let replace_end = text.offset_to_position(clamped);
    let stack = key_stack_at_line(&document, line_index, indent);

    let suggestions = context_key_suggestions(&stack);
    let typed_lower = token_raw.to_ascii_lowercase();
    suggestions
        .into_iter()
        .filter(|(label, _, _)| {
            typed_lower.is_empty() || label.to_ascii_lowercase().starts_with(&typed_lower)
        })
        .map(|(label, yaml_insert, detail)| {
            let insert_text = if is_json {
                format!("\"{label}\": ")
            } else {
                yaml_insert.to_string()
            };
            make_completion_item(
                label,
                &insert_text,
                detail,
                lsp_types::CompletionItemKind::PROPERTY,
                replace_start,
                replace_end,
            )
        })
        .collect()
}

fn complete_ref_targets(
    document: &str,
    text: &Rope,
    line_start: usize,
    line: &str,
    column: usize,
) -> Option<Vec<lsp_types::CompletionItem>> {
    let before = &line[..column];
    let ref_pos = before.find("$ref")?;
    let after_ref = &before[ref_pos + 4..];
    let colon_pos = after_ref.find(':')?;
    let value_part = &after_ref[colon_pos + 1..];
    let trimmed = value_part.trim_start();
    let quote_offset = value_part.len() - trimmed.len();
    let (quote_char, typed) = if let Some(rest) = trimmed.strip_prefix('"') {
        (Some('"'), rest)
    } else if let Some(rest) = trimmed.strip_prefix('\'') {
        (Some('\''), rest)
    } else {
        (None, trimmed)
    };
    let start_col = ref_pos + 4 + colon_pos + 1 + quote_offset + usize::from(quote_char.is_some());
    let replace_start = text.offset_to_position(line_start + start_col);
    let replace_end = text.offset_to_position(line_start + column);

    let targets = collect_component_ref_targets(document);
    let typed_lower = typed.to_ascii_lowercase();
    let items = targets
        .into_iter()
        .filter(|(pointer, _)| {
            typed_lower.is_empty() || pointer.to_ascii_lowercase().contains(&typed_lower)
        })
        .map(|(pointer, detail)| {
            let insert = if quote_char.is_none() {
                format!("'{pointer}'")
            } else {
                pointer.clone()
            };
            make_completion_item(
                &pointer,
                &insert,
                &detail,
                lsp_types::CompletionItemKind::REFERENCE,
                replace_start,
                replace_end,
            )
        })
        .collect::<Vec<_>>();
    Some(items)
}

fn collect_component_ref_targets(document: &str) -> Vec<(String, String)> {
    const SECTIONS: [(&str, &str); 6] = [
        ("schemas", "Schema"),
        ("parameters", "Parameter"),
        ("responses", "Response"),
        ("requestBodies", "Request body"),
        ("securitySchemes", "Security scheme"),
        ("headers", "Header"),
    ];
    let mut results = Vec::new();
    if let Some(doc) = parse_document_value(document) {
        if let Some(components) = doc.get("components").and_then(Value::as_object) {
            for (section, label) in SECTIONS {
                if let Some(bucket) = components.get(section).and_then(Value::as_object) {
                    for (name, def) in bucket {
                        let escaped = name.replace('~', "~0").replace('/', "~1");
                        let pointer = format!("#/components/{section}/{escaped}");
                        let detail = def
                            .get("description")
                            .and_then(Value::as_str)
                            .filter(|d| !d.trim().is_empty())
                            .map(|d| d.lines().next().unwrap_or(d).to_string())
                            .or_else(|| {
                                def.get("type")
                                    .and_then(Value::as_str)
                                    .map(|t| format!("{label} ({t})"))
                            })
                            .unwrap_or_else(|| label.to_string());
                        results.push((pointer, detail));
                    }
                }
            }
        }
        return results;
    }

    // Fallback line-scanner when the YAML/JSON buffer is mid-edit and does not parse yet.
    let mut stack: Vec<(usize, String)> = Vec::new();
    for raw_line in document.lines() {
        let body = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = body.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || matches!(trimmed, "{" | "}" | "},") {
            continue;
        }
        let indent = body.len() - body.trim_start().len();
        if let Some(key) = extract_key_from_line(body) {
            while stack.last().is_some_and(|(last, _)| *last >= indent) {
                stack.pop();
            }
            stack.push((indent, key));
            if stack.len() == 3
                && stack[0].1 == "components"
                && let Some((_, label)) = SECTIONS.iter().find(|(sec, _)| *sec == stack[1].1)
            {
                let escaped = stack[2].1.replace('~', "~0").replace('/', "~1");
                results.push((
                    format!("#/components/{}/{escaped}", stack[1].1),
                    (*label).to_string(),
                ));
            }
        }
    }
    results
}

fn scalar_value_context(before_cursor: &str) -> Option<(String, usize, String)> {
    let trimmed = before_cursor.trim_start();
    let stripped = trimmed.strip_prefix("- ").unwrap_or(trimmed);
    let colon = stripped.find(':')?;
    let key = stripped[..colon]
        .trim()
        .trim_matches(|ch| ch == '"' || ch == '\'');
    if key.is_empty() || key == "$ref" {
        return None;
    }
    let after_colon_start = before_cursor.len() - stripped.len() + colon + 1;
    let after_colon = &before_cursor[after_colon_start..];
    let value_trimmed = after_colon.trim_start();
    let quote_trimmed = value_trimmed.trim_start_matches(['"', '\'']);
    let value_start_col = before_cursor.len() - quote_trimmed.len();
    Some((key.to_string(), value_start_col, quote_trimmed.to_string()))
}

fn key_stack_at_line(document: &str, target_line: usize, cursor_indent: usize) -> Vec<String> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (line_index, raw_line) in document.lines().enumerate() {
        if line_index >= target_line {
            break;
        }
        let body = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = body.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || matches!(trimmed, "{" | "}" | "},") {
            continue;
        }
        let indent = body.len() - body.trim_start().len();
        if let Some(key) = extract_key_from_line(body) {
            while stack.last().is_some_and(|(last, _)| *last >= indent) {
                stack.pop();
            }
            stack.push((indent, key));
        }
    }
    while stack.last().is_some_and(|(last, _)| *last >= cursor_indent) {
        stack.pop();
    }
    stack.into_iter().map(|(_, key)| key).collect()
}

fn context_key_suggestions(stack: &[String]) -> Vec<(&'static str, &'static str, &'static str)> {
    if stack.is_empty() {
        return vec![
            ("openapi", "openapi: 3.1.0", "OpenAPI Specification version"),
            (
                "info",
                "info:\n  title: \n  version: 1.0.0",
                "API metadata (required)",
            ),
            (
                "servers",
                "servers:\n  - url: https://api.example.com",
                "Target server URLs",
            ),
            ("paths", "paths:\n  /", "Available API paths and operations"),
            (
                "webhooks",
                "webhooks:\n  ",
                "Incoming webhooks (OpenAPI 3.1)",
            ),
            (
                "components",
                "components:\n  schemas:\n    ",
                "Reusable schemas, parameters & responses",
            ),
            (
                "security",
                "security:\n  - ",
                "Global security requirements",
            ),
            (
                "tags",
                "tags:\n  - name: ",
                "Tag metadata for grouping operations",
            ),
            (
                "externalDocs",
                "externalDocs:\n  url: ",
                "Additional external documentation",
            ),
        ];
    }
    let last = stack.last().map(String::as_str).unwrap_or("");
    let parent = stack
        .len()
        .checked_sub(2)
        .and_then(|idx| stack.get(idx))
        .map(String::as_str);

    if last == "info" {
        return vec![
            ("title", "title: ", "Title of the API (required)"),
            (
                "version",
                "version: 1.0.0",
                "API document version (required)",
            ),
            (
                "summary",
                "summary: ",
                "Short summary of the API (OpenAPI 3.1)",
            ),
            (
                "description",
                "description: ",
                "Markdown description of the API",
            ),
            (
                "termsOfService",
                "termsOfService: ",
                "URL to the Terms of Service",
            ),
            (
                "contact",
                "contact:\n  name: \n  url: \n  email: ",
                "Contact information",
            ),
            ("license", "license:\n  name: MIT", "License information"),
        ];
    }
    if last == "components" {
        return vec![
            ("schemas", "schemas:\n  ", "Reusable Schema Objects"),
            ("responses", "responses:\n  ", "Reusable Response Objects"),
            (
                "parameters",
                "parameters:\n  ",
                "Reusable Parameter Objects",
            ),
            (
                "requestBodies",
                "requestBodies:\n  ",
                "Reusable Request Body Objects",
            ),
            (
                "securitySchemes",
                "securitySchemes:\n  ",
                "Reusable Security Scheme Objects",
            ),
            ("headers", "headers:\n  ", "Reusable Header Objects"),
            ("examples", "examples:\n  ", "Reusable Example Objects"),
            ("callbacks", "callbacks:\n  ", "Reusable Callback Objects"),
        ];
    }
    if matches!(parent, Some("paths" | "webhooks")) {
        return vec![
            (
                "get",
                "get:\n  summary: \n  responses:\n    '200':\n      description: OK",
                "HTTP GET operation",
            ),
            (
                "post",
                "post:\n  summary: \n  responses:\n    '201':\n      description: Created",
                "HTTP POST operation",
            ),
            (
                "put",
                "put:\n  summary: \n  responses:\n    '200':\n      description: OK",
                "HTTP PUT operation",
            ),
            (
                "patch",
                "patch:\n  summary: \n  responses:\n    '200':\n      description: OK",
                "HTTP PATCH operation",
            ),
            (
                "delete",
                "delete:\n  summary: \n  responses:\n    '204':\n      description: No Content",
                "HTTP DELETE operation",
            ),
            (
                "head",
                "head:\n  summary: \n  responses:\n    '200':\n      description: OK",
                "HTTP HEAD operation",
            ),
            (
                "options",
                "options:\n  summary: \n  responses:\n    '200':\n      description: OK",
                "HTTP OPTIONS operation",
            ),
            (
                "parameters",
                "parameters:\n  - name: \n    in: path\n    required: true\n    schema:\n      type: string",
                "Shared parameters for all methods on this path",
            ),
            (
                "servers",
                "servers:\n  - url: ",
                "Server override for this path",
            ),
            ("summary", "summary: ", "Path item summary"),
            ("description", "description: ", "Path item description"),
        ];
    }
    if matches!(
        last.to_ascii_lowercase().as_str(),
        "get" | "post" | "put" | "patch" | "delete" | "options" | "head" | "trace"
    ) {
        return vec![
            (
                "summary",
                "summary: ",
                "Short summary of what the operation does",
            ),
            (
                "description",
                "description: ",
                "Verbose Markdown explanation",
            ),
            (
                "operationId",
                "operationId: ",
                "Unique string identifying the operation",
            ),
            ("tags", "tags:\n  - ", "Tags for documentation grouping"),
            (
                "parameters",
                "parameters:\n  - name: \n    in: query\n    required: false\n    schema:\n      type: string",
                "Operation parameters",
            ),
            (
                "requestBody",
                "requestBody:\n  required: true\n  content:\n    application/json:\n      schema:\n        type: object",
                "Request body payload",
            ),
            (
                "responses",
                "responses:\n  '200':\n    description: OK",
                "Expected responses (required)",
            ),
            ("callbacks", "callbacks:\n  ", "Out-of-band callbacks"),
            (
                "deprecated",
                "deprecated: true",
                "Mark operation as deprecated",
            ),
            (
                "security",
                "security:\n  - ",
                "Operation-level security requirements",
            ),
            (
                "servers",
                "servers:\n  - url: ",
                "Operation-level server overrides",
            ),
            (
                "externalDocs",
                "externalDocs:\n  url: ",
                "External documentation link",
            ),
        ];
    }
    if last == "parameters" {
        return vec![
            ("name", "name: ", "Parameter name (required)"),
            (
                "in",
                "in: query",
                "Location: path, query, header, or cookie",
            ),
            ("description", "description: ", "Parameter description"),
            (
                "required",
                "required: true",
                "Whether the parameter is mandatory",
            ),
            (
                "deprecated",
                "deprecated: true",
                "Mark parameter as deprecated",
            ),
            ("style", "style: form", "Serialization style"),
            (
                "explode",
                "explode: true",
                "Explode array/object parameters",
            ),
            (
                "schema",
                "schema:\n  type: string",
                "Parameter value schema",
            ),
            ("example", "example: ", "Example value"),
            (
                "$ref",
                "$ref: '#/components/parameters/'",
                "Reference reusable parameter",
            ),
        ];
    }
    if last == "responses" {
        return vec![
            (
                "'200'",
                "'200':\n  description: OK\n  content:\n    application/json:\n      schema:\n        ",
                "200 OK",
            ),
            ("'201'", "'201':\n  description: Created", "201 Created"),
            (
                "'204'",
                "'204':\n  description: No Content",
                "204 No Content",
            ),
            (
                "'400'",
                "'400':\n  description: Bad Request",
                "400 Bad Request",
            ),
            (
                "'401'",
                "'401':\n  description: Unauthorized",
                "401 Unauthorized",
            ),
            ("'403'", "'403':\n  description: Forbidden", "403 Forbidden"),
            ("'404'", "'404':\n  description: Not Found", "404 Not Found"),
            (
                "'422'",
                "'422':\n  description: Unprocessable Entity",
                "422 Unprocessable Entity",
            ),
            (
                "'500'",
                "'500':\n  description: Internal Server Error",
                "500 Internal Server Error",
            ),
            (
                "default",
                "default:\n  description: Unexpected error",
                "Default fallback response",
            ),
        ];
    }
    if last == "requestBody" {
        return vec![
            ("description", "description: ", "Request body description"),
            (
                "required",
                "required: true",
                "Whether the request body is required",
            ),
            (
                "content",
                "content:\n  application/json:\n    schema:\n      ",
                "Media types map (required)",
            ),
        ];
    }
    if last == "content" {
        return vec![
            (
                "application/json",
                "application/json:\n  schema:\n    ",
                "JSON payload",
            ),
            (
                "application/xml",
                "application/xml:\n  schema:\n    ",
                "XML payload",
            ),
            (
                "multipart/form-data",
                "multipart/form-data:\n  schema:\n    type: object",
                "Multipart form / file upload",
            ),
            (
                "application/x-www-form-urlencoded",
                "application/x-www-form-urlencoded:\n  schema:\n    type: object",
                "URL-encoded form",
            ),
            (
                "text/plain",
                "text/plain:\n  schema:\n    type: string",
                "Plain text",
            ),
        ];
    }
    // Schema context (`schema`, `items`, `properties.*`, `components.schemas.*`).
    if last == "schema" || last == "items" || matches!(parent, Some("schemas" | "properties")) {
        return vec![
            (
                "type",
                "type: object",
                "Data type (object, array, string, integer, number, boolean)",
            ),
            (
                "format",
                "format: ",
                "Format modifier (uuid, date-time, email, int64, …)",
            ),
            ("description", "description: ", "Schema description"),
            (
                "properties",
                "properties:\n  ",
                "Object property definitions",
            ),
            (
                "required",
                "required:\n  - ",
                "List of required property names",
            ),
            ("items", "items:\n  type: ", "Array item schema"),
            (
                "$ref",
                "$ref: '#/components/schemas/'",
                "Reference a component schema",
            ),
            ("enum", "enum:\n  - ", "Allowed literal values"),
            ("default", "default: ", "Default value"),
            ("example", "example: ", "Example value"),
            (
                "nullable",
                "nullable: true",
                "Allow null value (OpenAPI 3.0)",
            ),
            ("allOf", "allOf:\n  - ", "Compose all sub-schemas"),
            ("oneOf", "oneOf:\n  - ", "Match exactly one sub-schema"),
            ("anyOf", "anyOf:\n  - ", "Match one or more sub-schemas"),
            (
                "additionalProperties",
                "additionalProperties: false",
                "Control extra object properties",
            ),
            ("minimum", "minimum: 0", "Minimum numeric value"),
            ("maximum", "maximum: 100", "Maximum numeric value"),
            ("minLength", "minLength: 1", "Minimum string length"),
            ("maxLength", "maxLength: 255", "Maximum string length"),
            ("pattern", "pattern: ''", "ECMA-262 regular expression"),
        ];
    }
    Vec::new()
}

fn make_completion_item(
    label: &str,
    insert_text: &str,
    detail: &str,
    kind: lsp_types::CompletionItemKind,
    replace_start: lsp_types::Position,
    replace_end: lsp_types::Position,
) -> lsp_types::CompletionItem {
    lsp_types::CompletionItem {
        label: label.to_string(),
        kind: Some(kind),
        detail: Some(detail.to_string()),
        text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
            range: lsp_types::Range::new(replace_start, replace_end),
            new_text: insert_text.to_string(),
        })),
        ..Default::default()
    }
}

pub(crate) struct OpenApiHoverProvider;

impl HoverProvider for OpenApiHoverProvider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<anyhow::Result<Option<lsp_types::Hover>>> {
        Task::ready(Ok(compute_openapi_hover(text, offset)))
    }
}

pub(crate) fn compute_openapi_hover(text: &Rope, offset: usize) -> Option<lsp_types::Hover> {
    let document = text.to_string();
    if offset > document.len() {
        return None;
    }
    let clamped = floor_char_boundary(&document, offset);
    let position = text.offset_to_position(clamped);
    let line_start = floor_char_boundary(&document, text.line_start_offset(position.line as usize));
    let line_end = floor_char_boundary(&document, text.line_end_offset(position.line as usize));
    if line_start >= line_end {
        return None;
    }
    let line = &document[line_start..line_end];
    let column = floor_char_boundary(line, clamped.saturating_sub(line_start));

    // 1. Hover over a `$ref` value -> show resolved component summary & schema tree.
    if let Some((ref_start, ref_end)) = quoted_value_at(line, column) {
        let prefix = line[..ref_start.saturating_sub(1)].trim_end();
        if prefix.ends_with("$ref:") || prefix.ends_with("\"$ref\":") || prefix.ends_with("'$ref':")
        {
            let reference = &line[ref_start..ref_end];
            if let Some(pointer) = reference.strip_prefix('#')
                && let Some(doc) = parse_document_value(&document)
                && let Some(target) = doc.pointer(pointer)
            {
                let name = pointer
                    .rsplit('/')
                    .next()
                    .unwrap_or(reference)
                    .replace("~1", "/")
                    .replace("~0", "~");
                let schemas = api::api_info(&doc).schemas;
                let mut md = format!("### `{name}`\n`{reference}`\n");
                if let Some(desc) = target
                    .get("description")
                    .and_then(Value::as_str)
                    .filter(|d| !d.trim().is_empty())
                {
                    md.push_str(&format!("\n{desc}\n"));
                }
                let lines = api::schema_lines(&name, target, &schemas);
                if !lines.is_empty() {
                    let preview = lines.into_iter().take(24).collect::<Vec<_>>().join("\n");
                    md.push_str(&format!("\n```text\n{preview}\n```"));
                }
                let range = lsp_types::Range::new(
                    text.offset_to_position(line_start + ref_start),
                    text.offset_to_position(line_start + ref_end),
                );
                return Some(lsp_types::Hover {
                    contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                        kind: lsp_types::MarkupKind::Markdown,
                        value: md,
                    }),
                    range: Some(range),
                });
            }
        }
    }

    // 2. Hover over an OpenAPI specification keyword key on this line.
    if let Some(key) = extract_key_from_line(line)
        && let Some((key_start, key_end)) = key_span_in_line(line, &key)
        && column >= key_start
        && column <= key_end
        && let Some(doc_text) = openapi_keyword_docs(&key)
    {
        let range = lsp_types::Range::new(
            text.offset_to_position(line_start + key_start),
            text.offset_to_position(line_start + key_end),
        );
        return Some(lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value: format!("**`{key}`** — {doc_text}"),
            }),
            range: Some(range),
        });
    }

    None
}

fn openapi_keyword_docs(key: &str) -> Option<&'static str> {
    match key {
        "openapi" => {
            Some("Semantic version of the OpenAPI Specification (e.g. `3.0.3` or `3.1.0`).")
        }
        "info" => Some(
            "Metadata about the API (`title`, `version`, `description`, `contact`, `license`).",
        ),
        "servers" => Some(
            "List of Server Objects providing connectivity URLs and optional `{variable}` templates.",
        ),
        "paths" => Some(
            "Available API paths and their HTTP operations (`get`, `post`, `put`, `patch`, `delete`, …).",
        ),
        "webhooks" => {
            Some("OpenAPI 3.1 incoming webhooks initiated by the API provider out-of-band.")
        }
        "components" => Some(
            "Reusable objects (`schemas`, `responses`, `parameters`, `requestBodies`, `securitySchemes`, `headers`).",
        ),
        "security" => Some("Security requirement objects declaring which `securitySchemes` apply."),
        "securitySchemes" => Some(
            "Authentication definitions (`http`, `apiKey`, `oauth2`, `openIdConnect`, `mutualTLS`).",
        ),
        "tags" => Some(
            "List of tags used to organize operations with optional descriptions and `externalDocs`.",
        ),
        "operationId" => {
            Some("Unique case-sensitive identifier for an operation across the entire document.")
        }
        "parameters" => {
            Some("List of input parameters (`in`: `path`, `query`, `header`, or `cookie`).")
        }
        "requestBody" => {
            Some("Request payload mapped by media type under `content` (e.g. `application/json`).")
        }
        "responses" => Some(
            "Expected HTTP responses keyed by status code (`'200'`, `'404'`, `'2XX'`, or `default`).",
        ),
        "callbacks" => {
            Some("Map of possible out-of-band callbacks related to the parent operation.")
        }
        "deprecated" => Some("When `true`, marks this operation or parameter as deprecated."),
        "discriminator" => Some(
            "Identifies a property name used to disambiguate `oneOf`/`anyOf` polymorphic schemas.",
        ),
        "allOf" => Some(
            "Validates that an instance satisfies **all** listed sub-schemas (composition/inheritance).",
        ),
        "oneOf" => Some(
            "Validates that an instance satisfies **exactly one** listed sub-schema (tagged union).",
        ),
        "anyOf" => Some("Validates that an instance satisfies **one or more** listed sub-schemas."),
        "$ref" => Some(
            "JSON Reference pointing to a reusable definition (local `#/components/...` or external file).",
        ),
        "required" => Some(
            "For objects: list of mandatory property names. For parameters/requestBody: boolean.",
        ),
        "nullable" => Some(
            "OpenAPI 3.0 flag allowing `null` in addition to the declared `type`. In 3.1 use `type: [string, 'null']`.",
        ),
        _ => None,
    }
}

/// Resolves a JSON pointer using the exact AST span map from `spec::analyze`
/// when available, falling back to `find_line_for_pointer`.
pub(crate) fn find_line_for_pointer_with_locations(
    document: &str,
    segments: &[&str],
    locations: &HashMap<String, SourceRange>,
) -> Option<(usize, usize)> {
    let pointer: String = segments
        .iter()
        .map(|part| format!("/{}", part.replace('~', "~0").replace('/', "~1")))
        .collect();
    if let Some(range) = locations.get(&pointer) {
        return Some((range.start_line, range.start_column));
    }
    find_line_for_pointer(document, segments)
}

/// Finds the OpenAPI operation or schema enclosing a 0-based line using exact
/// AST spans when available, falling back to `find_symbol_at_line`.
pub(crate) fn find_symbol_at_line_with_locations(
    document: &str,
    target_line: usize,
    locations: &HashMap<String, SourceRange>,
) -> Option<OpenApiSymbolAtLine> {
    if !locations.is_empty() {
        let mut best_op: Option<(usize, String, String)> = None;
        let mut best_schema: Option<(usize, String)> = None;
        for (pointer, range) in locations {
            if target_line < range.start_line || target_line > range.end_line {
                continue;
            }
            let span_len = range.end_line.saturating_sub(range.start_line);
            let parts: Vec<String> = pointer
                .strip_prefix('/')
                .map(|rest| {
                    rest.split('/')
                        .map(|s| s.replace("~1", "/").replace("~0", "~"))
                        .collect()
                })
                .unwrap_or_default();
            if parts.len() == 3 && (parts[0] == "paths" || parts[0] == "webhooks") {
                let method_lower = parts[2].to_ascii_lowercase();
                if matches!(
                    method_lower.as_str(),
                    "get" | "post" | "put" | "patch" | "delete" | "options" | "head" | "trace"
                ) && best_op
                    .as_ref()
                    .is_none_or(|(best_len, _, _)| span_len <= *best_len)
                {
                    best_op = Some((
                        span_len,
                        parts[1].clone(),
                        method_lower.to_ascii_uppercase(),
                    ));
                }
            } else if parts.len() == 3
                && parts[0] == "components"
                && parts[1] == "schemas"
                && best_schema
                    .as_ref()
                    .is_none_or(|(best_len, _)| span_len <= *best_len)
            {
                best_schema = Some((span_len, parts[2].clone()));
            }
        }
        if let Some((_, path, method)) = best_op {
            return Some(OpenApiSymbolAtLine::Operation { path, method });
        }
        if let Some((_, name)) = best_schema {
            return Some(OpenApiSymbolAtLine::Schema { name });
        }
    }
    find_symbol_at_line(document, target_line)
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
        Task::ready(Ok(find_openapi_definition(text, offset)
            .into_iter()
            .collect()))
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

    let (reference_start, reference_end) = quoted_value_at(line, column)?;
    let prefix = line[..reference_start.saturating_sub(1)].trim_end();
    if !(prefix.ends_with("$ref:") || prefix.ends_with("\"$ref\":") || prefix.ends_with("'$ref':"))
    {
        return None;
    }
    let pointer = line[reference_start..reference_end].strip_prefix("#/")?;
    let segments = pointer
        .split('/')
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"))
        .collect::<Vec<_>>();
    let (target_start, target_end) = find_definition_key(&document, &segments)?;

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
            if last_indent.is_none_or(|last_indent| indent > last_indent)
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
    let owned: Vec<String> = segments
        .iter()
        .map(|segment| (*segment).to_string())
        .collect();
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
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed == "{"
            || trimmed == "}"
            || trimmed == "},"
        {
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
    use super::{OpenApiSymbolAtLine, find_line_for_pointer, find_symbol_at_line};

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
        assert_eq!(
            find_line_for_pointer(SAMPLE, &["paths", "/pets", "get"]),
            Some((3, 4))
        );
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

    #[test]
    fn completes_local_refs_and_openapi_keywords() {
        let doc = "openapi: 3.1.0\npaths:\n  /pets:\n    get:\n      responses:\n        '200':\n          content:\n            application/json:\n              schema:\n                $ref: '#/components/schemas/P'\ncomponents:\n  schemas:\n    Pet:\n      type: object\n    Owner:\n      type: object\n";
        let rope = super::Rope::from(doc);
        let offset = doc.find("/P'").unwrap() + 2;
        let items = super::compute_openapi_completions(&rope, offset);
        assert!(items.iter().any(|i| i.label == "#/components/schemas/Pet"));
        assert!(
            !items
                .iter()
                .any(|i| i.label == "#/components/schemas/Owner")
        );

        let kw_doc = "openapi: 3.1.0\npaths:\n  /pets:\n    get:\n      su";
        let kw_rope = super::Rope::from(kw_doc);
        let kw_items = super::compute_openapi_completions(&kw_rope, kw_doc.len());
        assert!(kw_items.iter().any(|i| i.label == "summary"));
    }

    #[test]
    fn hovers_local_refs_and_openapi_keywords() {
        let doc = "openapi: 3.1.0\npaths:\n  /pets:\n    get:\n      responses:\n        '200':\n          content:\n            application/json:\n              schema:\n                $ref: '#/components/schemas/Pet'\ncomponents:\n  schemas:\n    Pet:\n      type: object\n      description: A furry companion\n      properties:\n        name:\n          type: string\n";
        let rope = super::Rope::from(doc);
        let ref_offset = doc.find("#/components/schemas/Pet").unwrap() + 5;
        let hover = super::compute_openapi_hover(&rope, ref_offset).unwrap();
        let lsp_types::HoverContents::Markup(markup) = hover.contents else {
            panic!("expected markdown hover");
        };
        assert!(markup.value.contains("A furry companion"));
        assert!(markup.value.contains("name: string"));

        let kw_offset = doc.find("paths:").unwrap() + 2;
        let kw_hover = super::compute_openapi_hover(&rope, kw_offset).unwrap();
        let lsp_types::HoverContents::Markup(kw_markup) = kw_hover.contents else {
            panic!("expected markdown hover");
        };
        assert!(kw_markup.value.contains("paths"));
    }

    #[test]
    fn completes_graphql_types_directives_and_keywords() {
        let doc = "type User { id: ID }\ntype Query { user: Us";
        let rope = super::Rope::from(doc);
        let items = super::compute_graphql_completions(&rope, doc.len(), None);
        assert!(items.iter().any(|item| item.label == "User"));

        let directive_doc = "type Query { user: User @dep";
        let directive_rope = super::Rope::from(directive_doc);
        let directive_items =
            super::compute_graphql_completions(&directive_rope, directive_doc.len(), None);
        assert!(
            directive_items
                .iter()
                .any(|item| item.label == "deprecated")
        );

        let keyword_doc = "typ";
        let keyword_rope = super::Rope::from(keyword_doc);
        let keyword_items =
            super::compute_graphql_completions(&keyword_rope, keyword_doc.len(), None);
        assert!(keyword_items.iter().any(|item| item.label == "type"));
    }

    #[test]
    fn quick_fix_adds_missing_path_parameter() {
        let doc = "openapi: 3.1.0\ninfo:\n  title: Pets\n  version: 1.0.0\npaths:\n  /pets/{petId}:\n    get:\n      summary: Get pet\n      responses:\n        '200':\n          description: OK\n";
        let updated =
            super::add_missing_path_param_to_document(doc, "yaml", "/pets/{petId}", "GET", "petId")
                .unwrap();
        assert!(updated.contains("name: petId"));
        assert!(updated.contains("in: path"));
        assert!(updated.contains("required: true"));
    }
}
