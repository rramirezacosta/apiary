//! Schema-aware editor intelligence: completions, hover and go-to-definition
//! for GraphQL documents. Pure text helpers so they are easy to test.

use std::collections::BTreeSet;

use super::{
    parser::{self, FieldDef, FieldSelection, Pos, Selection},
    schema::{NamedKind, NamedType, Schema},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    Field,
    Argument,
    EnumValue,
    Type,
    Directive,
    Keyword,
    Fragment,
    Variable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphqlCompletion {
    pub label: String,
    pub detail: String,
    pub kind: CompletionKind,
}

impl GraphqlCompletion {
    fn new(label: impl Into<String>, detail: impl Into<String>, kind: CompletionKind) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            kind,
        }
    }
}

/// Byte range and Markdown for hover results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphqlHover {
    pub start: usize,
    pub end: usize,
    pub markdown: String,
}

fn parse(source: &str) -> (Option<Schema>, Option<parser::SchemaDoc>) {
    let Ok(document) = parser::parse_sdl(source) else {
        return (None, None);
    };
    let (schema, _) = Schema::from_doc(document.clone());
    (Some(schema), Some(document))
}

/// Parses the document and merges an attached schema over it. Returns the
/// names of types that only exist in the attached schema, so callers don't map
/// their positions into this document.
fn parse_with_schema(
    source: &str,
    attached_schema: Option<&str>,
) -> (Option<Schema>, Option<parser::SchemaDoc>, BTreeSet<String>) {
    let (schema, document) = parse(source);
    let mut attached_names = BTreeSet::new();
    let Some(mut schema) = schema else {
        return (None, document, attached_names);
    };
    if let Some(attached) = attached_schema.filter(|attached| !attached.trim().is_empty())
        && let Ok(attached_document) = parser::parse_sdl(attached)
    {
        let (attached_schema, _) = Schema::from_doc(attached_document);
        attached_names.extend(attached_schema.types.keys().cloned());
        schema.merge(attached_schema);
    }
    (Some(schema), document, attached_names)
}

/// 0-based line/column of a byte offset.
pub fn offset_to_pos(source: &str, offset: usize) -> Pos {
    let offset = offset.min(source.len());
    let before = &source[..offset];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map(|index| index + 1).unwrap_or(0);
    Pos::new(line, source[line_start..offset].chars().count())
}

/// Byte offset of a 0-based line/column position.
pub fn pos_to_offset(source: &str, pos: Pos) -> usize {
    let mut offset = 0;
    for (index, line) in source.split_inclusive('\n').enumerate() {
        if index == pos.line {
            let column_offset = line
                .char_indices()
                .nth(pos.column)
                .map(|(index, _)| index)
                .unwrap_or(line.trim_end_matches(['\r', '\n']).len());
            return (offset + column_offset).min(source.len());
        }
        offset += line.len();
    }
    source.len()
}

fn pos_in(start: Pos, end: Pos, cursor: Pos) -> bool {
    let cursor = (cursor.line, cursor.column);
    (start.line, start.column) <= cursor && cursor <= (end.line, end.column)
}

/// Word (name characters) around a byte offset.
pub fn word_at(source: &str, offset: usize) -> Option<(String, usize, usize)> {
    let offset = offset.min(source.len());
    let bytes = source.as_bytes();
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut start = offset;
    while start > 0 && is_word(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = offset;
    while end < bytes.len() && is_word(bytes[end]) {
        end += 1;
    }
    (start < end).then(|| (source[start..end].to_string(), start, end))
}

/// Innermost open `(`, `[` or `{` before the cursor, ignoring strings and
/// comments.
fn open_delimiter(before: &str) -> Option<(char, usize)> {
    let mut stack: Vec<(char, usize)> = Vec::new();
    let bytes = before.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'#' => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'"' => {
                if bytes[index..].starts_with(b"\"\"\"") {
                    index += 3;
                    while index < bytes.len() {
                        if bytes[index..].starts_with(b"\\\"\"\"") {
                            index += 4;
                        } else if bytes[index..].starts_with(b"\"\"\"") {
                            index += 3;
                            break;
                        } else {
                            index += 1;
                        }
                    }
                } else {
                    index += 1;
                    while index < bytes.len() {
                        if bytes[index] == b'\\' {
                            index += 2;
                        } else if bytes[index] == b'"' {
                            index += 1;
                            break;
                        } else {
                            index += 1;
                        }
                    }
                }
            }
            b'(' | b'[' | b'{' => {
                stack.push((bytes[index] as char, index));
                index += 1;
            }
            b')' | b']' | b'}' => {
                stack.pop();
                index += 1;
            }
            _ => index += 1,
        }
    }
    stack.last().copied()
}

struct CursorContext<'a> {
    parent_type: Option<String>,
    field: Option<&'a FieldSelection>,
    field_def: Option<&'a FieldDef>,
}

fn resolve_context<'a>(
    schema: &'a Schema,
    selections: &'a [Selection],
    cursor: Pos,
    parent: Option<&str>,
) -> Option<CursorContext<'a>> {
    for selection in selections {
        match selection {
            Selection::Field(field) => {
                if !pos_in(field.pos, field.end, cursor) {
                    continue;
                }
                let field_def = parent
                    .and_then(|name| schema.types.get(name))
                    .and_then(|named| {
                        named
                            .kind
                            .fields()
                            .iter()
                            .find(|candidate| candidate.name == field.name)
                    });
                let return_type = field_def.map(|definition| definition.ty.named_type());
                if let Some(nested) =
                    resolve_context(schema, &field.selections, cursor, return_type)
                {
                    return Some(nested);
                }
                return Some(CursorContext {
                    parent_type: parent.map(str::to_string),
                    field: Some(field),
                    field_def,
                });
            }
            Selection::InlineFragment {
                type_condition,
                selections,
                ..
            } => {
                if let Some(found) = resolve_context(
                    schema,
                    selections,
                    cursor,
                    type_condition.as_deref().or(parent),
                ) {
                    return Some(found);
                }
            }
            Selection::FragmentSpread { .. } => {}
        }
    }
    None
}

fn operation_at(document: &parser::SchemaDoc, cursor: Pos) -> Option<&parser::ExecutableOperation> {
    document
        .operations
        .iter()
        .find(|operation| pos_in(operation.pos, operation.end, cursor))
}

fn root_type<'a>(schema: &'a Schema, kind: &str) -> Option<&'a str> {
    match kind {
        "query" => schema.query.as_deref(),
        "mutation" => schema.mutation.as_deref(),
        "subscription" => schema.subscription.as_deref(),
        _ => None,
    }
}

fn field_completions(
    schema: &Schema,
    parent_type: Option<&str>,
    prefix: &str,
) -> Vec<GraphqlCompletion> {
    let mut items = Vec::new();
    let Some(parent) = parent_type.and_then(|name| schema.types.get(name)) else {
        return items;
    };
    match &parent.kind {
        NamedKind::Union { members } => {
            if "__typename".starts_with(prefix) {
                items.push(GraphqlCompletion::new(
                    "__typename",
                    "Name of the concrete type at runtime",
                    CompletionKind::Field,
                ));
            }
            for member in members {
                let label = format!("... on {member}");
                if label.starts_with(prefix) || prefix.is_empty() {
                    items.push(GraphqlCompletion::new(
                        label,
                        format!("Inline fragment for `{member}`"),
                        CompletionKind::Fragment,
                    ));
                }
            }
        }
        _ => {
            if "__typename".starts_with(prefix) {
                items.push(GraphqlCompletion::new(
                    "__typename",
                    "Name of the concrete type at runtime",
                    CompletionKind::Field,
                ));
            }
            for field in parent.kind.fields() {
                if !field.name.starts_with(prefix) {
                    continue;
                }
                let detail = if field.args.is_empty() {
                    format!("{}: {}", field.name, field.ty)
                } else {
                    format!(
                        "{}({}): {}",
                        field.name,
                        field
                            .args
                            .iter()
                            .map(|argument| format!("{}: {}", argument.name, argument.ty))
                            .collect::<Vec<_>>()
                            .join(", "),
                        field.ty
                    )
                };
                items.push(GraphqlCompletion::new(
                    field.name.clone(),
                    field
                        .description
                        .as_deref()
                        .map(|description| {
                            format!("{detail} · {}", description.lines().next().unwrap_or(""))
                        })
                        .unwrap_or(detail),
                    CompletionKind::Field,
                ));
            }
        }
    }
    items
}

fn argument_value_completions(
    schema: &Schema,
    argument_ty: &super::parser::TypeRef,
    variables: &[parser::VariableDef],
    prefix: &str,
) -> Vec<GraphqlCompletion> {
    let mut items = Vec::new();
    for variable in variables {
        let label = format!("${}", variable.name);
        if label.starts_with(prefix) {
            items.push(GraphqlCompletion::new(
                label,
                format!("Variable of type {}", variable.ty),
                CompletionKind::Variable,
            ));
        }
    }
    let named = argument_ty.named_type();
    if let Some(named) = schema.types.get(named) {
        match &named.kind {
            NamedKind::Enum { values } => {
                for value in values {
                    if value.name.starts_with(prefix) {
                        items.push(GraphqlCompletion::new(
                            value.name.clone(),
                            format!("Value of enum `{}`", named.name),
                            CompletionKind::EnumValue,
                        ));
                    }
                }
            }
            NamedKind::InputObject { fields } => {
                for field in fields {
                    if field.name.starts_with(prefix) {
                        items.push(GraphqlCompletion::new(
                            field.name.clone(),
                            format!("{}: {}", field.name, field.ty),
                            CompletionKind::Argument,
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    if named == "Boolean" {
        for value in ["true", "false"] {
            if value.starts_with(prefix) {
                items.push(GraphqlCompletion::new(
                    value,
                    "Boolean literal",
                    CompletionKind::EnumValue,
                ));
            }
        }
    }
    items
}

/// Completions for the cursor position. Falls back to keyword/type/directive
/// suggestions while the document does not parse yet.
pub fn completions(
    source: &str,
    offset: usize,
    attached_schema: Option<&str>,
) -> Vec<GraphqlCompletion> {
    let offset = offset.min(source.len());
    let before = &source[..offset];
    let prefix = word_at(source, offset)
        .map(|(word, _, _)| word)
        .unwrap_or_default();
    let (schema, document, _) = parse_with_schema(source, attached_schema);
    let Some(schema) = schema else {
        return fallback_completions(source, before, &prefix);
    };
    let Some(document) = document else {
        return fallback_completions(source, before, &prefix);
    };
    let cursor = offset_to_pos(source, offset);

    // Directives are valid almost everywhere.
    if let Some(at) = before.rfind('@')
        && !before[at + 1..].contains(char::is_whitespace)
    {
        let mut items = Vec::new();
        for directive in schema.directive_names_in_document(&document) {
            if directive.starts_with(&prefix) {
                items.push(GraphqlCompletion::new(
                    directive,
                    "GraphQL directive",
                    CompletionKind::Directive,
                ));
            }
        }
        return items;
    }

    let Some(operation) = operation_at(&document, cursor) else {
        return fallback_completions(source, before, &prefix);
    };
    let root = root_type(&schema, &operation.kind);
    let context = resolve_context(&schema, &operation.selections, cursor, root);
    let open = open_delimiter(before);
    match open {
        Some(('(', open_at)) => {
            let field_name = before[..open_at]
                .trim_end()
                .rsplit(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .next()
                .unwrap_or_default()
                .to_string();
            let parent = context
                .as_ref()
                .and_then(|context| context.parent_type.clone());
            let field = parent
                .as_deref()
                .and_then(|name| schema.types.get(name))
                .and_then(|named| {
                    named
                        .kind
                        .fields()
                        .iter()
                        .find(|candidate| candidate.name == field_name)
                });
            let inside = &before[open_at + 1..];
            if let Some(colon) = inside.rfind(':') {
                let argument_name = inside[..colon]
                    .trim_end()
                    .rsplit(|ch: char| !ch.is_alphanumeric() && ch != '_')
                    .next()
                    .unwrap_or_default();
                if let Some(argument) = field.and_then(|field| {
                    field
                        .args
                        .iter()
                        .find(|candidate| candidate.name == argument_name)
                }) {
                    return argument_value_completions(
                        &schema,
                        &argument.ty,
                        &operation.variables,
                        &prefix,
                    );
                }
                return Vec::new();
            }
            let mut items = Vec::new();
            for argument in field.map(|field| field.args.as_slice()).unwrap_or_default() {
                if argument.name.starts_with(&prefix)
                    && !inside.contains(&format!("{}:", argument.name))
                {
                    items.push(GraphqlCompletion::new(
                        argument.name.clone(),
                        format!("{}: {}", argument.name, argument.ty),
                        CompletionKind::Argument,
                    ));
                }
            }
            items
        }
        Some(('{', _)) | None => {
            let parent = context
                .as_ref()
                .and_then(|context| context.field_def)
                .map(|field| field.ty.named_type())
                .or(root);
            let mut items = field_completions(&schema, parent, &prefix);
            if prefix.is_empty() {
                for fragment in &document.fragments {
                    items.push(GraphqlCompletion::new(
                        format!("...{}", fragment.name),
                        format!("Fragment on `{}`", fragment.type_condition),
                        CompletionKind::Fragment,
                    ));
                }
            }
            items
        }
        Some((_, _)) => Vec::new(),
    }
}

fn fallback_completions(source: &str, before: &str, prefix: &str) -> Vec<GraphqlCompletion> {
    let mut items = Vec::new();
    let directive_context = before
        .rfind('@')
        .is_some_and(|at| !before[at + 1..].contains(char::is_whitespace));
    if directive_context {
        for name in super::declared_directive_names(source) {
            if name.starts_with(prefix) {
                items.push(GraphqlCompletion::new(
                    name,
                    "GraphQL directive",
                    CompletionKind::Directive,
                ));
            }
        }
        return items;
    }
    let tail = before.rsplit(['{', '}']).next().unwrap_or(before);
    if tail.contains(':') || before.trim_end().ends_with('[') || before.trim_end().ends_with('!') {
        for name in super::declared_type_names(source) {
            if name.starts_with(prefix) {
                items.push(GraphqlCompletion::new(
                    name,
                    "GraphQL type",
                    CompletionKind::Type,
                ));
            }
        }
        return items;
    }
    for keyword in [
        "type",
        "interface",
        "union",
        "enum",
        "input",
        "scalar",
        "schema",
        "directive",
        "extend",
        "query",
        "mutation",
        "subscription",
        "fragment",
    ] {
        if keyword.starts_with(prefix) {
            items.push(GraphqlCompletion::new(
                keyword,
                "GraphQL keyword",
                CompletionKind::Keyword,
            ));
        }
    }
    items
}

impl Schema {
    fn directive_names_in_document(&self, document: &parser::SchemaDoc) -> Vec<String> {
        let mut names = vec![
            "deprecated".to_string(),
            "specifiedBy".to_string(),
            "oneOf".to_string(),
            "include".to_string(),
            "skip".to_string(),
        ];
        names.extend(
            document
                .directives
                .iter()
                .map(|directive| directive.name.clone()),
        );
        names.sort();
        names.dedup();
        names
    }
}

/// Hover documentation for the word under the cursor.
pub fn hover(source: &str, offset: usize, attached_schema: Option<&str>) -> Option<GraphqlHover> {
    let (schema, document, _) = parse_with_schema(source, attached_schema);
    let schema = schema?;
    let document = document?;
    let (word, start, end) = word_at(source, offset)?;
    let before = &source[..start];
    let cursor = offset_to_pos(source, offset);

    if word == "__typename" {
        return Some(GraphqlHover {
            start,
            end,
            markdown: "**`__typename`** — name of the concrete object type at runtime.".to_string(),
        });
    }

    // A variable use: `$id`.
    if before.ends_with('$')
        && let Some(operation) = operation_at(&document, cursor)
        && let Some(variable) = operation
            .variables
            .iter()
            .find(|variable| variable.name == word)
    {
        let mut markdown = format!("```graphql\n${}: {}\n```", variable.name, variable.ty);
        if let Some(default) = &variable.default {
            markdown.push_str(&format!("\n\nDefault: `{default}`"));
        }
        return Some(GraphqlHover {
            start,
            end,
            markdown,
        });
    }

    // A fragment spread: `...Name`.
    if before.ends_with("...")
        && let Some(fragment) = document
            .fragments
            .iter()
            .find(|fragment| fragment.name == word)
    {
        return Some(GraphqlHover {
            start,
            end,
            markdown: format!(
                "```graphql\nfragment {} on {}\n```\n\n{} selection(s)",
                fragment.name,
                fragment.type_condition,
                count_selections(&fragment.selections)
            ),
        });
    }

    // Field hover, resolved against the enclosing selection instead of the
    // first type that happens to declare the same field name.
    if let Some((_, root, Some(context))) = context_for(&schema, &document, cursor)
        && let Some(field) = context.field
        && (field.name == word || field.alias.as_deref() == Some(word.as_str()))
        && let Some(definition) = context.field_def
    {
        let owner = context.parent_type.as_deref().or(root).unwrap_or("");
        return Some(GraphqlHover {
            start,
            end,
            markdown: field_markdown(owner, definition),
        });
    }

    if let Some(named) = schema.types.get(&word) {
        return Some(GraphqlHover {
            start,
            end,
            markdown: type_markdown(named),
        });
    }

    for named in schema.types.values() {
        if let NamedKind::Enum { values } = &named.kind
            && values.iter().any(|value| value.name == word)
        {
            return Some(GraphqlHover {
                start,
                end,
                markdown: format!("`{word}` — value of enum `{}`", named.name),
            });
        }
    }

    // Fallback for type-system positions outside an operation.
    for named in schema.types.values() {
        if let Some(field) = named.kind.fields().iter().find(|field| field.name == word) {
            return Some(GraphqlHover {
                start,
                end,
                markdown: field_markdown(&named.name, field),
            });
        }
    }
    None
}

fn context_for<'a>(
    schema: &'a Schema,
    document: &'a parser::SchemaDoc,
    cursor: Pos,
) -> Option<(
    &'a parser::ExecutableOperation,
    Option<&'a str>,
    Option<CursorContext<'a>>,
)> {
    let operation = operation_at(document, cursor)?;
    let root = root_type(schema, &operation.kind);
    let context = resolve_context(schema, &operation.selections, cursor, root);
    Some((operation, root, context))
}

fn count_selections(selections: &[Selection]) -> usize {
    selections
        .iter()
        .map(|selection| match selection {
            Selection::Field(field) => 1 + count_selections(&field.selections),
            Selection::InlineFragment { selections, .. } => count_selections(selections),
            Selection::FragmentSpread { .. } => 1,
        })
        .sum()
}

fn type_markdown(named: &NamedType) -> String {
    let mut markdown = format!("### `{}`\n{}", named.name, capitalize(named.kind.label()));
    if let Some(description) = &named.description {
        markdown.push_str(&format!("\n\n{description}"));
    }
    match &named.kind {
        NamedKind::Object { fields, .. } | NamedKind::Interface { fields, .. } => {
            markdown.push_str("\n\n```graphql\n");
            for field in fields.iter().take(20) {
                markdown.push_str(&format!("{}: {}\n", field.name, field.ty));
            }
            markdown.push_str("```");
        }
        NamedKind::Enum { values } => {
            markdown.push_str(&format!(
                "\n\nValues: {}",
                values
                    .iter()
                    .map(|value| value.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        NamedKind::Union { members } => {
            markdown.push_str(&format!("\n\nMembers: {}", members.join(" | ")));
        }
        NamedKind::InputObject { fields } => {
            markdown.push_str(&format!(
                "\n\nInput fields: {}",
                fields
                    .iter()
                    .map(|field| format!("{}: {}", field.name, field.ty))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        NamedKind::Scalar => {}
    }
    markdown
}

fn field_markdown(owner: &str, field: &FieldDef) -> String {
    let signature = if field.args.is_empty() {
        format!("{}: {}", field.name, field.ty)
    } else {
        format!(
            "{}({}): {}",
            field.name,
            field
                .args
                .iter()
                .map(|argument| format!("{}: {}", argument.name, argument.ty))
                .collect::<Vec<_>>()
                .join(", "),
            field.ty
        )
    };
    let mut markdown = format!("```graphql\n{signature}\n```\n\nOn `{owner}`");
    if let Some(description) = &field.description {
        markdown.push_str(&format!("\n\n{description}"));
    }
    markdown
}

/// Byte range of the definition the word under the cursor refers to.
pub fn definition(
    source: &str,
    offset: usize,
    attached_schema: Option<&str>,
) -> Option<(usize, usize)> {
    let (schema, document, attached_names) = parse_with_schema(source, attached_schema);
    let schema = schema?;
    let document = document?;
    let (word, start, _) = word_at(source, offset)?;
    let before = &source[..start];
    let cursor = offset_to_pos(source, offset);

    if before.ends_with('$')
        && let Some(operation) = operation_at(&document, cursor)
        && let Some(variable) = operation
            .variables
            .iter()
            .find(|variable| variable.name == word)
    {
        let variable_start = pos_to_offset(source, variable.pos) + 1;
        return Some((variable_start, variable_start + word.len()));
    }

    if before.ends_with("...")
        && let Some(fragment) = document
            .fragments
            .iter()
            .find(|fragment| fragment.name == word)
    {
        return Some((
            pos_to_offset(source, fragment.pos),
            pos_to_offset(source, fragment.end),
        ));
    }

    if let Some((_, _, Some(context))) = context_for(&schema, &document, cursor)
        && let Some(field) = context.field
        && (field.name == word || field.alias.as_deref() == Some(word.as_str()))
        && let Some(definition) = context.field_def
    {
        let target = definition.ty.named_type();
        let field_from_attached = context
            .parent_type
            .as_deref()
            .is_some_and(|parent| attached_names.contains(parent));
        if let Some(named) = schema.types.get(target) {
            if !attached_names.contains(target) {
                return Some((
                    pos_to_offset(source, named.pos),
                    pos_to_offset(source, named.end),
                ));
            }
            if field_from_attached {
                return None;
            }
            return Some((
                pos_to_offset(source, definition.pos),
                pos_to_offset(source, definition.end),
            ));
        }
        if field_from_attached {
            return None;
        }
        return Some((
            pos_to_offset(source, definition.pos),
            pos_to_offset(source, definition.end),
        ));
    }

    if let Some(named) = schema.types.get(&word) {
        if attached_names.contains(&word) {
            return None;
        }
        return Some((
            pos_to_offset(source, named.pos),
            pos_to_offset(source, named.end),
        ));
    }
    for named in schema.types.values() {
        if let Some(field) = named.kind.fields().iter().find(|field| field.name == word) {
            let target = field.ty.named_type();
            if let Some(named) = schema.types.get(target) {
                if attached_names.contains(target) {
                    return Some((
                        pos_to_offset(source, field.pos),
                        pos_to_offset(source, field.end),
                    ));
                }
                return Some((
                    pos_to_offset(source, named.pos),
                    pos_to_offset(source, named.end),
                ));
            }
            return Some((
                pos_to_offset(source, field.pos),
                pos_to_offset(source, field.end),
            ));
        }
        if let NamedKind::Enum { values } = &named.kind
            && values.iter().any(|value| value.name == word)
        {
            if attached_names.contains(&named.name) {
                return None;
            }
            return Some((
                pos_to_offset(source, named.pos),
                pos_to_offset(source, named.end),
            ));
        }
    }
    None
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = "\
type Query {
  user(id: ID!): User
  search(term: String!): SearchResult
}

type User {
  id: ID!
  name: String
  role: Role
}

enum Role { ADMIN USER }

union SearchResult = User

input Filter { name: String }
";

    #[test]
    fn completes_fields_of_the_enclosing_type() {
        let source = format!("{SCHEMA}\nquery {{ user(id: 1) {{ name }} }}");
        let offset = source.find("{ name }").unwrap() + 1;
        let items = completions(&source, offset, None);
        assert!(items.iter().any(|item| item.label == "name"));
        assert!(items.iter().any(|item| item.label == "role"));
        assert!(!items.iter().any(|item| item.label == "search"));
    }

    #[test]
    fn completes_arguments_enum_values_and_variables() {
        let argument_source = format!("{SCHEMA}\nquery {{ user(id: 1) {{ id }} }}");
        let open = argument_source.rfind("user(").unwrap() + "user(".len();
        let items = completions(&argument_source, open, None);
        assert!(items.iter().any(|item| item.label == "id"));

        let variable_source = format!("{SCHEMA}\nquery Q($id: ID!) {{ user(id: $id) {{ id }} }}");
        let value_offset = variable_source.find("$id)").unwrap();
        let value_items = completions(&variable_source, value_offset, None);
        assert!(value_items.iter().any(|item| item.label == "$id"));

        let enum_source = format!(
            "{SCHEMA}\ntype Mutation {{ setRole(role: Role!): User }}\nmutation {{ setRole(role: ADMIN) {{ id }} }}"
        );
        let enum_offset = enum_source.rfind("ADMIN").unwrap();
        let enum_items = completions(&enum_source, enum_offset, None);
        assert!(enum_items.iter().any(|item| item.label == "ADMIN"));
    }

    #[test]
    fn hovers_types_and_fields() {
        let source = format!("{SCHEMA}\nquery {{ user(id: 1) {{ name }} }}");
        let type_offset = source.find("User").unwrap() + 1;
        let type_hover = hover(&source, type_offset, None).expect("type hover");
        assert!(type_hover.markdown.contains("### `User`"));
        assert!(type_hover.markdown.contains("id: ID!"));
        let field_offset = source.rfind("name").unwrap();
        let field_hover = hover(&source, field_offset, None).expect("field hover");
        assert!(field_hover.markdown.contains("name: String"));
    }

    #[test]
    fn jumps_from_field_to_its_type() {
        let source = format!("{SCHEMA}\nquery {{ user(id: 1) {{ name }} }}");
        let field_offset = source.find("user(").unwrap();
        let (start, end) = definition(&source, field_offset, None).expect("definition");
        assert!(source[start..end].starts_with("type User"));
    }

    #[test]
    fn maps_positions_and_offsets() {
        let source = "type Query {\n  hello: String\n}\n";
        let offset = source.find("hello").unwrap();
        let pos = offset_to_pos(source, offset);
        assert_eq!(pos, Pos::new(1, 2));
        assert_eq!(pos_to_offset(source, pos), offset);
    }

    #[test]
    fn resolves_repeated_field_names_by_context() {
        let schema = "type Query { a: A }\ntype A { thing: B }\ntype B { thing: C }\ntype C { value: String }";
        let source = format!("{schema}\nquery {{ a {{ thing {{ thing {{ value }} }} }} }}");
        let innermost = source.rfind("thing").unwrap();
        let (start, end) = definition(&source, innermost, None).expect("definition");
        assert!(source[start..end].starts_with("type C"));
        let hover = hover(&source, innermost, None).expect("hover");
        assert!(hover.markdown.contains("thing: C"));
        assert!(hover.markdown.contains("On `B`"));
    }

    #[test]
    fn completes_from_an_attached_schema() {
        let source = "query { user(id: 1) { na } }";
        let attached = "type Query { user(id: ID!): User } type User { id: ID! name: String }";
        let offset = source.find("{ na }").unwrap() + 1;
        let without = completions(source, offset, None);
        assert!(!without.iter().any(|item| item.label == "name"));
        let with = completions(source, offset, Some(attached));
        assert!(with.iter().any(|item| item.label == "name"));
    }

    #[test]
    fn jumps_to_variables_and_fragments() {
        let source = "type Query { user(id: ID!): User }\ntype User { id: ID! name: String }\nquery Q($id: ID!) { user(id: $id) { ...F } }\nfragment F on User { name }";
        let variable_use = source.rfind("$id").unwrap() + 1;
        let (start, end) = definition(source, variable_use, None).expect("variable definition");
        assert_eq!(&source[start..end], "id");
        let variable_hover = hover(source, variable_use, None).expect("variable hover");
        assert!(variable_hover.markdown.contains("$id: ID!"));

        let spread = source.rfind("...F").unwrap() + 3;
        let (start, end) = definition(source, spread, None).expect("fragment definition");
        assert!(source[start..end].starts_with("fragment F"));
    }

    #[test]
    fn handles_multibyte_utf8_in_block_strings_without_panicking() {
        let source = "\"\"\"héllo 日本語 🚀\"\"\"\ntype Query { user: String }\nquery { us }";
        let offset = source.rfind("us").unwrap() + 2;
        let items = completions(source, offset, None);
        assert!(items.iter().any(|item| item.label == "user"));
    }

    #[test]
    fn does_not_jump_into_active_source_for_attached_schema_definitions() {
        let source = "query { user { name } }";
        let attached = "type Query { user: User } type User { name: String }";
        let offset = source.find("name").unwrap() + 1;
        assert!(definition(source, offset, Some(attached)).is_none());
    }
}
