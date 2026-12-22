//! Collapsible JSON response tree with per-node copy.
//!
//! Expansion overrides live on the request tab (keyed by JSON pointer), so the
//! tree keeps its shape while inputs elsewhere re-render the workspace. The
//! root starts expanded and everything below it starts collapsed; rendering is
//! capped so a multi-megabyte response cannot stall a frame.

use std::sync::Arc;

use super::super::*;

/// Hard cap on rendered rows; deeper documents show the truncation notice.
const JSON_TREE_MAX_ROWS: usize = 2000;
/// Longest string preview before the value is elided.
const JSON_TREE_STRING_PREVIEW: usize = 240;
/// Horizontal indent per nesting level.
const JSON_TREE_INDENT: f32 = 14.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JsonNodeKind {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
}

impl JsonNodeKind {
    fn of(value: &serde_json::Value) -> Self {
        match value {
            serde_json::Value::Object(_) => Self::Object,
            serde_json::Value::Array(_) => Self::Array,
            serde_json::Value::String(_) => Self::String,
            serde_json::Value::Number(_) => Self::Number,
            serde_json::Value::Bool(_) => Self::Bool,
            serde_json::Value::Null => Self::Null,
        }
    }

    fn is_container(self) -> bool {
        matches!(self, Self::Object | Self::Array)
    }

    fn color(self, theme: &Theme) -> Hsla {
        match self {
            Self::Object | Self::Array => theme.muted_foreground,
            Self::String => theme.green,
            Self::Number => theme.yellow,
            Self::Bool => theme.magenta,
            Self::Null => theme.red,
        }
    }
}

struct JsonTreeRow {
    /// RFC 6901 pointer used as the identity of the node.
    path: String,
    depth: usize,
    key: Option<String>,
    is_index: bool,
    kind: JsonNodeKind,
    /// Primitive preview, or a brace summary for containers.
    summary: String,
    expanded: bool,
}

/// Appends a JSON-pointer segment, escaping `~` and `/` as RFC 6901 requires.
fn push_pointer_segment(path: &mut String, key: &str) {
    path.push('/');
    for character in key.chars() {
        match character {
            '~' => path.push_str("~0"),
            '/' => path.push_str("~1"),
            other => path.push(other),
        }
    }
}

/// Quoted, escaped and length-capped string preview.
fn json_string_preview(text: &str) -> String {
    let truncated: String = text.chars().take(JSON_TREE_STRING_PREVIEW).collect();
    let quoted = serde_json::to_string(&truncated).unwrap_or_else(|_| format!("\"{truncated}\""));
    if truncated.chars().count() < text.chars().count() {
        format!("{quoted}…")
    } else {
        quoted
    }
}

fn json_primitive_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => json_string_preview(text),
        other => other.to_string(),
    }
}

fn collect_json_rows(
    value: &serde_json::Value,
    path: &mut String,
    key: Option<String>,
    is_index: bool,
    depth: usize,
    state: &HashMap<String, bool>,
    rows: &mut Vec<JsonTreeRow>,
    truncated: &mut bool,
) {
    if rows.len() >= JSON_TREE_MAX_ROWS {
        *truncated = true;
        return;
    }
    let kind = JsonNodeKind::of(value);
    let child_count = match value {
        serde_json::Value::Object(map) => map.len(),
        serde_json::Value::Array(items) => items.len(),
        _ => 0,
    };
    let expanded = kind.is_container()
        && state
            .get(path.as_str())
            .copied()
            .unwrap_or(depth == 0);
    let summary = if kind.is_container() {
        match (kind, expanded, child_count) {
            (_, _, 0) => "{}".to_string(),
            (JsonNodeKind::Object, true, _) => "{".to_string(),
            (JsonNodeKind::Array, true, _) => "[".to_string(),
            (JsonNodeKind::Object, false, count) => format!("{{ {count} }}"),
            (JsonNodeKind::Array, false, count) => format!("[ {count} ]"),
            _ => String::new(),
        }
    } else {
        json_primitive_text(value)
    };
    rows.push(JsonTreeRow {
        path: path.clone(),
        depth,
        key,
        is_index,
        kind,
        summary,
        expanded,
    });
    if !expanded {
        return;
    }
    match value {
        serde_json::Value::Object(map) => {
            for (child_key, child) in map {
                let saved = path.len();
                push_pointer_segment(path, child_key);
                collect_json_rows(
                    child,
                    path,
                    Some(child_key.clone()),
                    false,
                    depth + 1,
                    state,
                    rows,
                    truncated,
                );
                path.truncate(saved);
            }
        }
        serde_json::Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                let saved = path.len();
                path.push_str(&format!("/{index}"));
                collect_json_rows(
                    child,
                    path,
                    Some(format!("[{index}]")),
                    true,
                    depth + 1,
                    state,
                    rows,
                    truncated,
                );
                path.truncate(saved);
            }
        }
        _ => {}
    }
}

impl Workspace {
    pub(super) fn render_json_response_tree(
        &mut self,
        tab_id: u64,
        body: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let ui_language = self.settings.ui_language.clone();
        let compact = self.settings.compact_rows;
        let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
            // The Tree chip is only offered for object/array bodies, but a
            // malformed document still gets a readable fallback.
            return response_code_block(body.to_string(), &theme);
        };
        let root = Arc::new(value);
        let state = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.json_tree_state.clone())
            .unwrap_or_default();
        let mut rows = Vec::new();
        let mut truncated = false;
        let mut path = String::new();
        collect_json_rows(
            &root,
            &mut path,
            None,
            false,
            0,
            &state,
            &mut rows,
            &mut truncated,
        );

        let row_padding = if compact { 1. } else { 2. };
        let hover = theme.list_hover;
        let radius = theme.radius;
        let muted = theme.muted_foreground;
        let mono = theme.mono_font_family.clone();
        let copy_label: SharedString = ui_text(&ui_language, "Copy").into();

        let list = v_flex()
            .w_full()
            .children(rows.into_iter().map(|row| {
                let JsonTreeRow {
                    path,
                    depth,
                    key,
                    is_index,
                    kind,
                    summary,
                    expanded,
                } = row;
                let indent = depth as f32 * JSON_TREE_INDENT;
                let key_color = if is_index { muted } else { theme.blue };
                let value_color = kind.color(&theme);
                let key_text = key.map(|key| {
                    if is_index {
                        key
                    } else {
                        format!("{key}:")
                    }
                });
                let toggle_workspace = cx.entity();
                let toggle_path = path.clone();
                let toggle_next = !expanded;
                let main: AnyElement = if kind.is_container() {
                    let chevron = if expanded {
                        assets::IconName::ChevronDown
                    } else {
                        assets::IconName::ChevronRight
                    };
                    clickable_row(
                        format!("json-tree-toggle-{tab_id}-{path}"),
                        key_text.clone().unwrap_or_else(|| "$".to_string()),
                        &theme,
                        None,
                        move |_, cx| {
                            let _ = toggle_workspace.update(cx, |this, cx| {
                                if let Some(tab) = this
                                    .request_tabs
                                    .iter_mut()
                                    .find(|tab| tab.id == tab_id)
                                {
                                    tab.json_tree_state
                                        .insert(toggle_path.clone(), toggle_next);
                                }
                                cx.notify();
                            });
                        },
                    )
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .child(
                        Icon::new(chevron)
                            .flex_none()
                            .xsmall()
                            .text_color(muted),
                    )
                    .when_some(key_text, |this, key| {
                        this.child(
                            div()
                                .flex_none()
                                .font_family(mono.clone())
                                .text_sm()
                                .text_color(key_color)
                                .child(key),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_sm()
                            .text_color(muted)
                            .child(summary),
                    )
                    .into_any_element()
                } else {
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_1()
                        .child(div().flex_none().w(px(12.)))
                        .when_some(key_text, |this, key| {
                            this.child(
                                div()
                                    .flex_none()
                                    .font_family(mono.clone())
                                    .text_sm()
                                    .text_color(key_color)
                                    .child(key),
                            )
                        })
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family(mono.clone())
                                .text_sm()
                                .text_color(value_color)
                                .child(summary),
                        )
                        .into_any_element()
                };
                let copy_root = root.clone();
                let copy_path = path.clone();
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .pl(px(indent))
                    .pr_1()
                    .py(px(row_padding))
                    .rounded(radius)
                    .hover(move |this| this.bg(hover))
                    .child(main)
                    .child(
                        Button::new(format!("json-tree-copy-{tab_id}-{path}"))
                            .icon(assets::IconName::Copy)
                            .ghost()
                            .xsmall()
                            .tooltip(copy_label.clone())
                            .accessibility_label(copy_label.clone())
                            .on_click(move |_, _, app| {
                                if let Some(value) = copy_root.pointer(&copy_path) {
                                    let text = serde_json::to_string_pretty(value)
                                        .unwrap_or_else(|_| value.to_string());
                                    app.write_to_clipboard(ClipboardItem::new_string(text));
                                }
                            }),
                    )
            }));

        v_flex()
            .w_full()
            .gap_1()
            .child(list)
            .when(truncated, |this| {
                let count = JSON_TREE_MAX_ROWS.to_string();
                this.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(ui_text_with(
                            &ui_language,
                            "Tree view truncated at {count} rows.",
                            &[("{count}", &count)],
                        )),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        collect_json_rows, json_string_preview, push_pointer_segment, JsonTreeRow,
        JSON_TREE_MAX_ROWS, JSON_TREE_STRING_PREVIEW,
    };

    fn rows_for(value: serde_json::Value, state: &HashMap<String, bool>) -> Vec<JsonTreeRow> {
        let mut rows = Vec::new();
        let mut truncated = false;
        let mut path = String::new();
        collect_json_rows(&value, &mut path, None, false, 0, state, &mut rows, &mut truncated);
        rows
    }

    #[test]
    fn root_expands_and_nested_containers_start_collapsed() {
        let rows = rows_for(
            serde_json::json!({"user": {"name": "Ada", "roles": ["admin"]}}),
            &HashMap::new(),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].path, "");
        assert!(rows[0].expanded);
        assert_eq!(rows[1].path, "/user");
        assert!(!rows[1].expanded);
        assert_eq!(rows[1].summary, "{ 2 }");
    }

    #[test]
    fn state_overrides_default_expansion() {
        let value = serde_json::json!({"user": {"name": "Ada"}});
        let expanded = HashMap::from([("/user".to_string(), true)]);
        let rows = rows_for(value.clone(), &expanded);
        assert!(rows.iter().any(|row| row.path == "/user/name"));

        let collapsed = HashMap::from([("".to_string(), false)]);
        let rows = rows_for(value, &collapsed);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn pointer_segments_escape_tilde_and_slash() {
        let mut path = String::new();
        push_pointer_segment(&mut path, "a/b~c");
        assert_eq!(path, "/a~1b~0c");
    }

    #[test]
    fn long_strings_are_quoted_and_elided() {
        assert_eq!(json_string_preview("hi"), "\"hi\"");
        let long = json_string_preview(&"x".repeat(JSON_TREE_STRING_PREVIEW + 5));
        assert!(long.starts_with('"'));
        assert!(long.ends_with('…'));
    }

    #[test]
    fn row_collection_stops_at_the_cap() {
        let value = serde_json::json!((0..JSON_TREE_MAX_ROWS + 10).collect::<Vec<_>>());
        let mut rows = Vec::new();
        let mut truncated = false;
        let mut path = String::new();
        collect_json_rows(
            &value,
            &mut path,
            None,
            false,
            0,
            &HashMap::new(),
            &mut rows,
            &mut truncated,
        );
        assert_eq!(rows.len(), JSON_TREE_MAX_ROWS);
        assert!(truncated);
    }
}
