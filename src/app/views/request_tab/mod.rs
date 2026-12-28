//! Try-it-out request tab view: top bar, left request builder, and right response inspector.

mod json_tree;
mod left_pane;
mod response_pane;

use super::*;
use gpui_kit::component::tooltip::Tooltip;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UrlSegmentKind {
    Plain,
    UnresolvedVar,
    UnresolvedPathParam,
    QueryPunct,
    QueryKey,
    QueryValue,
}

/// Split a request URL preview into styled segments so unresolved `{{vars}}`,
/// unresolved `{pathParams}`, and query-string key/value pairs stand out.
pub(crate) fn tokenize_url_preview(url: &str) -> Vec<(UrlSegmentKind, String)> {
    let mut out = Vec::new();
    let (base, query_part) = match url.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (url, None),
    };
    tokenize_placeholders(base, UrlSegmentKind::Plain, &mut out);
    if let Some(query) = query_part {
        out.push((UrlSegmentKind::QueryPunct, "?".to_string()));
        for (idx, pair) in query.split('&').enumerate() {
            if idx > 0 {
                out.push((UrlSegmentKind::QueryPunct, "&".to_string()));
            }
            if let Some((key, val)) = pair.split_once('=') {
                if !key.is_empty() {
                    tokenize_placeholders(key, UrlSegmentKind::QueryKey, &mut out);
                }
                out.push((UrlSegmentKind::QueryPunct, "=".to_string()));
                if !val.is_empty() {
                    tokenize_placeholders(val, UrlSegmentKind::QueryValue, &mut out);
                }
            } else if !pair.is_empty() {
                tokenize_placeholders(pair, UrlSegmentKind::QueryKey, &mut out);
            }
        }
    }
    out
}

fn tokenize_placeholders(
    input: &str,
    default_kind: UrlSegmentKind,
    out: &mut Vec<(UrlSegmentKind, String)>,
) {
    let bytes = input.as_bytes();
    let mut cursor = 0;
    let mut plain_start = 0;
    while cursor < bytes.len() {
        if bytes[cursor] == b'{' {
            // Check for `{{envVar}}` first, then `{pathParam}`
            if cursor + 1 < bytes.len() && bytes[cursor + 1] == b'{' {
                if let Some(end_rel) = input[cursor + 2..].find("}}") {
                    if cursor > plain_start {
                        out.push((default_kind.clone(), input[plain_start..cursor].to_string()));
                    }
                    let token_end = cursor + 2 + end_rel + 2;
                    out.push((
                        UrlSegmentKind::UnresolvedVar,
                        input[cursor..token_end].to_string(),
                    ));
                    cursor = token_end;
                    plain_start = cursor;
                    continue;
                }
            } else if let Some(end_rel) = input[cursor + 1..].find('}') {
                let inner = &input[cursor + 1..cursor + 1 + end_rel];
                if !inner.is_empty() && !inner.contains('{') && !inner.contains('/') {
                    if cursor > plain_start {
                        out.push((default_kind.clone(), input[plain_start..cursor].to_string()));
                    }
                    let token_end = cursor + 1 + end_rel + 1;
                    out.push((
                        UrlSegmentKind::UnresolvedPathParam,
                        input[cursor..token_end].to_string(),
                    ));
                    cursor = token_end;
                    plain_start = cursor;
                    continue;
                }
            }
        }
        cursor += 1;
    }
    if plain_start < input.len() {
        out.push((default_kind, input[plain_start..].to_string()));
    }
}

#[allow(dead_code)]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[allow(dead_code)]
pub(crate) fn build_curl_command(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    content_type: &str,
    auth_mode: &str,
    auth_name: &str,
    body: &str,
) -> String {
    let mut parts = vec![format!("curl -X {}", method.to_uppercase())];
    parts.push(shell_quote(url));
    for (name, value) in headers {
        if !name.trim().is_empty() {
            parts.push(format!(
                "-H {}",
                shell_quote(&format!("{}: {}", name.trim(), value))
            ));
        }
    }
    match auth_mode_value(auth_mode) {
        "bearer" => parts.push("-H 'Authorization: Bearer <token>'".to_string()),
        "basic" => parts.push("-u '<username>:<password>'".to_string()),
        "header" => {
            let header_name = if auth_name.trim().is_empty() {
                "X-API-Key"
            } else {
                auth_name.trim()
            };
            parts.push(format!(
                "-H {}",
                shell_quote(&format!("{header_name}: <api-key>"))
            ));
        }
        "cookie" => {
            let cookie_name = if auth_name.trim().is_empty() {
                "session"
            } else {
                auth_name.trim()
            };
            parts.push(format!(
                "-b {}",
                shell_quote(&format!("{cookie_name}=<api-key>"))
            ));
        }
        _ => {}
    }
    let trimmed_body = body.trim();
    if !trimmed_body.is_empty() && !matches!(method.to_ascii_uppercase().as_str(), "GET" | "HEAD") {
        if !content_type.is_empty()
            && !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            parts.push(format!(
                "-H {}",
                shell_quote(&format!("Content-Type: {content_type}"))
            ));
        }
        parts.push(format!("--data-raw {}", shell_quote(trimmed_body)));
    }
    parts.join(" \\\n  ")
}

impl Workspace {
    pub(crate) fn render_request_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let Some(tab_id) = self.active_request_tab else {
            return div().into_any_element();
        };
        let editor_preset = ThemePreset::from_id(&self.settings.editor_theme_preset);
        let (
            document_id,
            _method_name,
            _operation_path,
            tab_content_type,
            tab_auth_mode,
            section,
            response_section,
            response_view,
        ) = {
            let Some(tab) = self.request_tabs.iter().find(|tab| tab.id == tab_id) else {
                return div().into_any_element();
            };
            (
                tab.document_id,
                tab.method.clone(),
                tab.operation_path.clone(),
                tab.content_type.clone(),
                tab.auth_mode.clone(),
                tab.section,
                tab.response_section,
                tab.response_view,
            )
        };
        let resolved = {
            let tab = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .expect("request tab checked above");
            self.request_tab_operation(tab)
        };
        if let Some((index, _, _)) = &resolved
            && let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
        {
            tab.operation_index = *index;
        }
        let workspace = cx.entity();
        if resolved.is_none() {
            return v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_4()
                    .child(
                        Alert::warning(
                            format!("request-tab-unavailable-{tab_id}"),
                            ui_text(&ui_language, "This operation is no longer in the document. Close this tab and reopen Try it out."),
                        )
                        // Keep the variant tint and border, but paint the
                        // copy with the accent text color.
                        .text_color(cx.theme().yellow)
                        .w_full(),
                    )
                    .child(
                        Button::new(format!("close-request-tab-{tab_id}"))
                            .label(ui_text(&ui_language, "Close request tab"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.close_request_tab(tab_id, cx);
                            })),
                    )
                    .into_any_element();
        }
        let (operation_index, operation, api_info) = resolved.expect("checked above");
        let is_grpc = operation.grpc.is_some();

        let (
            server_input,
            server_var_inputs,
            body_input,
            variables_input,
            graphql_method,
            persisted_query,
            persisted_query_hash,
            response_input,
            auth_name_input,
            bearer_input,
            oauth_token_url_input,
            oauth_client_id_input,
            oauth_client_secret_input,
            oauth_scope_input,
            oauth_fetching,
            oauth_feedback,
            tab_pending,
            tab_result_text,
            tab_validation_message,
            tab_contract_report,
            tab_snippets,
            param_views,
            header_rows,
            stream_open,
        ) = {
            let tab = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .expect("request tab checked above");
            let param_views = tab
                .params
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    let current = operation.parameters.iter().find(|parameter| {
                        !row.custom
                            && parameter.location == row.location
                            && parameter.name == row.name
                    });
                    let description = match current {
                        Some(parameter) if !parameter.description.is_empty() => {
                            parameter.description.clone()
                        }
                        Some(parameter) => {
                            let mut text = parameter
                                .schema
                                .get("type")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("any")
                                .to_string();
                            if let Some(default) = parameter.schema.get("default") {
                                text.push_str(&format!(
                                    " · default {}",
                                    serde_json::to_string(default)
                                        .unwrap_or_else(|_| default.to_string())
                                ));
                            } else if let Some(example) = &parameter.example {
                                text.push_str(&format!(
                                    " · example {}",
                                    serde_json::to_string(example)
                                        .unwrap_or_else(|_| example.to_string())
                                ));
                            }
                            text
                        }
                        None => ui_text(&ui_language, "Custom query parameter"),
                    };
                    let enum_values = current
                        .and_then(|parameter| {
                            parameter
                                .schema
                                .get("enum")
                                .or_else(|| {
                                    parameter
                                        .schema
                                        .get("items")
                                        .and_then(|items| items.get("enum"))
                                })
                                .and_then(serde_json::Value::as_array)
                        })
                        .map(|values| {
                            values
                                .iter()
                                .filter_map(|v| match v {
                                    serde_json::Value::String(s) => Some(s.clone()),
                                    serde_json::Value::Number(n) => Some(n.to_string()),
                                    serde_json::Value::Bool(b) => Some(b.to_string()),
                                    _ => None,
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    RequestParamRowView {
                        index,
                        location: row.location.clone(),
                        name: current
                            .map(|parameter| parameter.name.clone())
                            .unwrap_or_else(|| row.name.clone()),
                        enabled: row.enabled,
                        custom: row.custom,
                        required: current.map(|parameter| parameter.required).unwrap_or(false),
                        description,
                        enum_values,
                        value: row.value_input.read(cx).value().to_string(),
                        name_input: row.name_input.clone(),
                        value_input: row.value_input.clone(),
                        list_item: row.name.rsplit_once('.').and_then(|(base, index)| {
                            index
                                .parse::<usize>()
                                .ok()
                                .map(|index| (base.to_string(), index))
                        }),
                        is_list: current
                            .map(|parameter| {
                                parameter
                                    .schema
                                    .get("type")
                                    .and_then(serde_json::Value::as_str)
                                    == Some("array")
                            })
                            .unwrap_or(false),
                    }
                })
                .collect::<Vec<_>>();
            let header_rows = tab
                .headers
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    (
                        index,
                        row.enabled,
                        row.name_input.clone(),
                        row.value_input.clone(),
                        row.name_input.read(cx).value().to_string(),
                        row.value_input.read(cx).value().to_string(),
                    )
                })
                .collect::<Vec<_>>();
            (
                tab.server_input.clone(),
                tab.server_var_inputs.clone(),
                tab.body_input.clone(),
                tab.variables_input.clone(),
                tab.graphql_method.clone(),
                tab.persisted_query,
                tab.persisted_query_hash.clone(),
                tab.response_input.clone(),
                tab.auth_name_input.clone(),
                tab.bearer_input.clone(),
                tab.oauth_token_url_input.clone(),
                tab.oauth_client_id_input.clone(),
                tab.oauth_client_secret_input.clone(),
                tab.oauth_scope_input.clone(),
                tab.oauth_fetching,
                tab.oauth_feedback.clone(),
                tab.active_request.is_some(),
                tab.request_result.clone(),
                tab.request_validation_message.clone(),
                tab.contract_report.clone(),
                tab.request_snippets.clone(),
                param_views,
                header_rows,
                tab.grpc
                    .as_ref()
                    .is_some_and(|grpc| grpc.outgoing.is_some()),
            )
        };
        let (
            tab_raw_body,
            editing_server_url,
            allow_adhoc_body,
            is_sse,
            sse_streaming,
            sse_events,
            sse_truncated,
            form_rows,
            grpc_client_streaming,
            queued_grpc_messages,
            grpc_deadline_input,
        ) = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| {
                let form_rows = tab
                    .form_rows
                    .iter()
                    .enumerate()
                    .map(|(index, row)| {
                        (
                            index,
                            row.enabled,
                            row.name_input.clone(),
                            row.value_input.clone(),
                            row.kind,
                            row.file_path.clone(),
                        )
                    })
                    .collect::<Vec<_>>();
                (
                    tab.raw_response_body.clone(),
                    tab.editing_server_url,
                    tab.allow_adhoc_body,
                    tab.is_sse,
                    tab.sse_streaming,
                    tab.sse_events.clone(),
                    tab.sse_truncated,
                    form_rows,
                    tab.grpc.as_ref().is_some_and(|grpc| grpc.client_streaming),
                    tab.grpc
                        .as_ref()
                        .map(|grpc| grpc.queued_messages.clone())
                        .unwrap_or_default(),
                    tab.grpc.as_ref().map(|grpc| grpc.deadline_input.clone()),
                )
            })
            .unwrap_or_default();
        let narrow_request_layout = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        let sidebar_collapsed = self.request_sidebar_collapsed || narrow_request_layout;

        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_bg = cx.theme().muted;
        let accent = cx.theme().blue;
        let faint = cx.theme().muted_foreground;
        let mono_font = cx.theme().mono_font_family.clone();
        let in_flight = tab_pending
            || (self.active_request.is_some()
                && self.active_request_document == Some(document_id)
                && self.active_request_operation == Some(operation_index));
        // An open client/bidi stream keeps accepting messages, so Send stays enabled.
        let pending = in_flight && !stream_open;
        let result_for_tab = self.request_result_document == Some(document_id)
            && self.request_result_operation == Some(operation_index);
        let result_text = if !tab_result_text.is_empty() {
            tab_result_text
        } else if result_for_tab {
            self.request_result.clone()
        } else {
            String::new()
        };
        let validation_message = if !tab_validation_message.is_empty() {
            tab_validation_message
        } else {
            self.request_validation_message.clone()
        };
        let parsed = parse_response(&result_text);
        let summary = parsed.summary.clone();
        let headers_text = parsed.headers.clone();
        let body_text = parsed.body.clone();
        // gRPC transcripts have no HTTP summary line; their status is shown as chips.
        let failed = summary.is_none() && !result_text.is_empty() && !is_grpc;
        let canceled = result_text.starts_with("Request canceled");

        if !result_text.is_empty() {
            let sync_key = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .map(|tab| {
                    (
                        tab.request_generation,
                        response_view,
                        result_text.len(),
                        tab_raw_body.len(),
                    )
                });
            let needs_editor_sync = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .is_none_or(|tab| tab.response_editor_sync_key != sync_key);
            if needs_editor_sync {
                let pretty_body = if summary.is_some() {
                    body_text.clone()
                } else {
                    result_text.clone()
                };
                let content_type_header = headers_text
                    .lines()
                    .find_map(|line| {
                        line.split_once(':').and_then(|(name, value)| {
                            name.trim()
                                .eq_ignore_ascii_case("content-type")
                                .then(|| value.trim().to_ascii_lowercase())
                        })
                    })
                    .unwrap_or_default();
                let parsed_json = serde_json::from_str::<serde_json::Value>(&pretty_body).ok();
                let shown_body = if response_view == ResponseBodyView::Raw
                    && !tab_raw_body.is_empty()
                {
                    tab_raw_body.clone()
                } else if let Some(json_value) = &parsed_json {
                    if response_view == ResponseBodyView::Raw {
                        serde_json::to_string(json_value).unwrap_or_else(|_| pretty_body.clone())
                    } else {
                        serde_json::to_string_pretty(json_value)
                            .unwrap_or_else(|_| pretty_body.clone())
                    }
                } else {
                    pretty_body
                };
                let language = if parsed_json.is_some() || content_type_header.contains("json") {
                    "json"
                } else if content_type_header.contains("yaml") {
                    "yaml"
                } else if content_type_header.contains("html") {
                    "html"
                } else if content_type_header.contains("xml") {
                    "xml"
                } else {
                    "text"
                };
                if response_input.read(cx).value() != shown_body {
                    response_input.update(cx, |state, cx| {
                        state.set_value(shown_body.clone(), window, cx);
                        state.set_highlighter(language, cx);
                    });
                }
                if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                    tab.response_editor_sync_key = sync_key;
                }
            }
        }

        let env_vars = self.active_env_variables();
        let server_var_overrides: HashMap<String, String> = server_var_inputs
            .iter()
            .map(|(name, input)| (name.clone(), input.read(cx).value().trim().to_string()))
            .collect();
        let server_override = server_input.read(cx).value().trim().to_string();
        let documented_server = operation
            .server_infos
            .first()
            .or_else(|| api_info.as_ref().and_then(|info| info.server_infos.first()))
            .map(|info| info.resolve(&server_var_overrides))
            .or_else(|| operation.servers.first().cloned())
            .or_else(|| {
                api_info
                    .as_ref()
                    .and_then(|info| info.servers.first())
                    .cloned()
            });
        let base_server = if server_override.is_empty() {
            documented_server.clone().unwrap_or_default()
        } else {
            let mut resolved = server_override.clone();
            for (name, value) in &server_var_overrides {
                if !value.is_empty() {
                    resolved = resolved.replace(&format!("{{{name}}}"), value);
                }
            }
            resolved
        };
        let effective_server = api::substitute_env_vars(&base_server, &env_vars);
        let url_entries = param_views
            .iter()
            .map(|row| {
                let name = if row.custom {
                    row.name_input
                        .as_ref()
                        .map(|input| input.read(cx).value().trim().to_string())
                        .unwrap_or_default()
                } else {
                    row.name.clone()
                };
                let resolved_value = api::substitute_env_vars(&row.value, &env_vars);
                let enabled = row.enabled
                    && if row.custom {
                        !name.trim().is_empty()
                    } else {
                        !resolved_value.trim().is_empty()
                    };
                (row.location.clone(), name, resolved_value, enabled)
            })
            .collect::<Vec<_>>();
        let url_preview = request_url_preview(
            &effective_server,
            if crate::graphql::is_graphql_operation(&operation) {
                ""
            } else {
                &operation.path
            },
            &url_entries,
        );
        let missing_params = operation
            .parameters
            .iter()
            .filter(|parameter| {
                !param_views.iter().any(|row| {
                    !row.custom && row.location == parameter.location && row.name == parameter.name
                })
            })
            .map(|parameter| format!("{} {}", parameter.location, parameter.name))
            .collect::<Vec<_>>();

        let header_pairs = headers_text
            .lines()
            .filter_map(|line| {
                line.split_once(':')
                    .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
            })
            .collect::<Vec<_>>();
        let (status_label, status_metrics) = if is_grpc {
            let grpc = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .and_then(|tab| tab.grpc.as_ref());
            match grpc.and_then(|grpc| grpc.outcome.as_ref()) {
                Some(outcome) => (
                    Some(format!("{} {}", outcome.status_code, outcome.status_name)),
                    vec![format!("{} ms", outcome.elapsed.as_millis())],
                ),
                None if result_text.starts_with("GRPC stream") => {
                    (Some("STREAM".to_string()), Vec::new())
                }
                None => (None, Vec::new()),
            }
        } else {
            (
                if parsed.status.is_empty() {
                    None
                } else {
                    Some(parsed.status.clone())
                },
                parsed.metrics.clone(),
            )
        };

        let mut top_bar_servers: Vec<(String, String)> = Vec::new();
        for info in operation
            .server_infos
            .iter()
            .chain(api_info.iter().flat_map(|info| info.server_infos.iter()))
        {
            if !top_bar_servers.iter().any(|(url, _)| *url == info.url) {
                top_bar_servers.push((info.url.clone(), info.description.clone()));
            }
        }
        if top_bar_servers.is_empty() {
            for server in operation
                .servers
                .iter()
                .chain(api_info.iter().flat_map(|info| info.servers.iter()))
            {
                if !top_bar_servers.iter().any(|(url, _)| url == server) {
                    top_bar_servers.push((server.clone(), String::new()));
                }
            }
        }
        let raw_server_override = server_input.read(cx).value().trim().to_string();
        let url_tooltip = url_preview.clone();
        let effective_server_for_edit = if raw_server_override.is_empty() {
            top_bar_servers
                .first()
                .map(|(url, _)| url.clone())
                .unwrap_or_default()
        } else {
            raw_server_override.clone()
        };
        let env_names: Vec<String> = self
            .settings
            .environments
            .iter()
            .map(|env| env.name.clone())
            .collect();
        let active_env = self.settings.active_environment.clone();
        let top_bar = h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .p_3()
            .border_b_1()
            .border_color(border)
            .bg(muted_bg)
            .child(
                Button::new(format!("request-tab-toggle-sidebar-{tab_id}"))
                    .icon(if sidebar_collapsed {
                        assets::IconName::PanelLeftOpen
                    } else {
                        assets::IconName::PanelLeftClose
                    })
                    .ghost()
                    .small()
                    .disabled(narrow_request_layout)
                    .accessibility_label(ui_text(&ui_language, "Toggle endpoint sidebar"))
                    .tooltip(ui_text(&ui_language, "Toggle endpoint sidebar"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.request_sidebar_collapsed = !this.request_sidebar_collapsed;
                        cx.notify();
                    })),
            )
            .child(
                method_badge(&operation.method, cx.theme())
                    .min_w(px(72.))
                    .px_2()
                    .py_2()
                    .rounded(cx.theme().radius_lg)
                    .text_sm(),
            )
            .when(top_bar_servers.len() > 1, |this| {
                let servers_for_menu = top_bar_servers.clone();
                let active_template = if raw_server_override.is_empty() {
                    top_bar_servers
                        .first()
                        .map(|(url, _)| url.clone())
                        .unwrap_or_default()
                } else {
                    raw_server_override.clone()
                };
                let server_ws = workspace.clone();
                this.child(
                    Button::new(format!("request-tab-server-picker-{tab_id}"))
                        .icon(assets::IconName::Globe)
                        .outline()
                        .dropdown_caret(true)
                        .tooltip(ui_text(&ui_language, "Switch server URL"))
                        .accessibility_label(ui_text(&ui_language, "Switch server URL"))
                        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                            servers_for_menu
                                .iter()
                                .fold(menu, |menu, (server, description)| {
                                    let ws = server_ws.clone();
                                    let value = server.clone();
                                    let label = if description.trim().is_empty() {
                                        server.clone()
                                    } else {
                                        format!("{server} — {}", description.trim())
                                    };
                                    menu.item(
                                        PopupMenuItem::new(label)
                                            .checked(active_template == *server)
                                            .on_click(move |_, window, app| {
                                                ws.update(app, |this, cx| {
                                                    if let Some(tab) = this
                                                        .request_tabs
                                                        .iter_mut()
                                                        .find(|tab| tab.id == tab_id)
                                                    {
                                                        let input = tab.server_input.clone();
                                                        input.update(cx, |state, cx| {
                                                            state.set_value(
                                                                value.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        });
                                                    }
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                })
                        }),
                )
            })
            .when(editing_server_url, |this| {
                this.child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_1()
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&server_input)
                                    .aria_label(ui_text(&ui_language, "Base URL"))
                                    .w_full(),
                            ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(220.))
                                .truncate()
                                .font_family(mono_font.clone())
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(operation.path.clone()),
                        )
                        .child(
                            Button::new(format!("request-url-edit-done-{tab_id}"))
                                .icon(assets::IconName::Check)
                                .ghost()
                                .small()
                                .accessibility_label(ui_text(&ui_language, "Done editing base URL"))
                                .tooltip(ui_text(&ui_language, "Done editing base URL"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(tab) =
                                        this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                                    {
                                        tab.editing_server_url = false;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(!editing_server_url, |this| {
                let server_for_click = effective_server_for_edit.clone();
                let server_for_key = effective_server_for_edit.clone();
                let focus_ring = cx.theme().ring;
                let preview_radius = cx.theme().radius_lg;
                this.child(
                    h_flex()
                        .id(format!("request-url-preview-{tab_id}"))
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(preview_radius)
                        .border_1()
                        .border_color(border)
                        .bg(background)
                        .hover(move |this| this.border_color(accent.opacity(0.6)))
                        .focusable()
                        .tab_stop(true)
                        .aria_label(ui_text(&ui_language, "Edit base URL"))
                        .focus_visible(move |style| {
                            style
                                .rounded(preview_radius)
                                .border_2()
                                .border_color(focus_ring)
                        })
                        .cursor_text()
                        .tooltip({
                            let hint = format!(
                                "{url_tooltip}\n{}",
                                ui_text(&ui_language, "Click to edit base URL")
                            );
                            move |window, cx| Tooltip::new(hint.clone()).build(window, cx)
                        })
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                            if is_activation_key(event) {
                                let server_value = server_for_key.clone();
                                if let Some(tab) =
                                    this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                                {
                                    tab.editing_server_url = true;
                                    let input = tab.server_input.clone();
                                    input.update(cx, |state, cx| {
                                        if state.value().trim().is_empty() {
                                            state.set_value(server_value, window, cx);
                                        }
                                        state.focus(window, cx);
                                    });
                                }
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let server_value = server_for_click.clone();
                            if let Some(tab) =
                                this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                            {
                                tab.editing_server_url = true;
                                let input = tab.server_input.clone();
                                input.update(cx, |state, cx| {
                                    if state.value().trim().is_empty() {
                                        state.set_value(server_value, window, cx);
                                    }
                                    state.focus(window, cx);
                                });
                            }
                            cx.notify();
                        }))
                        .child({
                            let theme = cx.theme();
                            let fg = theme.foreground;
                            let yellow = theme.yellow;
                            let blue = theme.blue;
                            let muted_fg = theme.muted_foreground;
                            let segments = tokenize_url_preview(&url_preview);
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .items_center()
                                .font_family(mono_font.clone())
                                .text_sm()
                                .whitespace_nowrap()
                                .children(segments.into_iter().map(move |(kind, text)| {
                                    match kind {
                                        UrlSegmentKind::Plain => {
                                            div().flex_none().text_color(fg).child(text)
                                        }
                                        UrlSegmentKind::UnresolvedVar
                                        | UrlSegmentKind::UnresolvedPathParam => div()
                                            .flex_none()
                                            .px_1()
                                            .mx_0p5()
                                            .rounded_sm()
                                            .bg(yellow.opacity(0.16))
                                            .text_color(yellow)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(text),
                                        UrlSegmentKind::QueryPunct => {
                                            div().flex_none().text_color(muted_fg).child(text)
                                        }
                                        UrlSegmentKind::QueryKey => {
                                            div().flex_none().text_color(fg).child(text)
                                        }
                                        UrlSegmentKind::QueryValue => {
                                            div().flex_none().text_color(blue).child(text)
                                        }
                                    }
                                }))
                        })
                        .child(
                            Icon::new(assets::IconName::SquarePen)
                                .flex_none()
                                .xsmall()
                                .text_color(faint),
                        ),
                )
            })
            .when(!env_names.is_empty(), |this| {
                let env_ws = workspace.clone();
                let current_env = active_env.clone();
                let names = env_names.clone();
                this.child(
                    Button::new(format!("request-tab-env-picker-{tab_id}"))
                        .label(if active_env.is_empty() {
                            ui_text(&ui_language, "No environment")
                        } else {
                            active_env.clone()
                        })
                        .icon(assets::IconName::Settings2)
                        .outline()
                        .small()
                        .dropdown_caret(true)
                        .tooltip(ui_text(&ui_language, "Active environment"))
                        .accessibility_label(ui_text(&ui_language, "Active environment"))
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                            names.iter().fold(menu, |menu, name| {
                                let ws = env_ws.clone();
                                let value = name.clone();
                                menu.item(
                                    PopupMenuItem::new(name.clone())
                                        .checked(current_env == *name)
                                        .on_click(move |_, _, app| {
                                            ws.update(app, |this, cx| {
                                                this.set_active_environment(value.clone(), cx);
                                            });
                                        }),
                                )
                            })
                        }),
                )
            })
            .child({
                let fallback_snippets = tab_snippets.clone();
                let snippet_ws = workspace.clone();
                let url_for_menu = url_preview.clone();
                Button::new(format!("copy-request-snippets-{tab_id}"))
                    .label(ui_text(&ui_language, "Copy as"))
                    .icon(assets::IconName::Copy)
                    .outline()
                    .dropdown_caret(true)
                    .tooltip(ui_text(
                        &ui_language,
                        "Copy request snippet in another language",
                    ))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                        let snippets_for_menu = {
                            let live = snippet_ws
                                .read(cx)
                                .live_request_snippets_for_tab(tab_id, cx);
                            if live.is_empty() {
                                fallback_snippets.clone()
                            } else {
                                live
                            }
                        };
                        let ws = snippet_ws.clone();
                        let url = url_for_menu.clone();
                        let menu =
                            menu.item(PopupMenuItem::new("URL").on_click(move |_, _, app| {
                                app.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                ws.update(app, |this, cx| {
                                    this.status = ui_text(&this.settings.ui_language, "Copied URL");
                                    cx.notify();
                                });
                            }));
                        let menu = if snippets_for_menu.is_empty() {
                            menu
                        } else {
                            menu.separator()
                        };
                        snippets_for_menu.iter().fold(menu, |menu, (lang, code)| {
                            let code_copy = code.clone();
                            let lang_label = *lang;
                            let ws = snippet_ws.clone();
                            menu.item(PopupMenuItem::new(lang_label).on_click(move |_, _, app| {
                                app.write_to_clipboard(ClipboardItem::new_string(
                                    code_copy.clone(),
                                ));
                                ws.update(app, |this, cx| {
                                    this.status = ui_text_with(
                                        &this.settings.ui_language,
                                        "Copied {lang} snippet",
                                        &[("{lang}", lang_label)],
                                    );
                                    cx.notify();
                                });
                            }))
                        })
                    })
            })
            .child(
                Button::new(format!("request-tab-send-{tab_id}"))
                    .label(ui_text(
                        &ui_language,
                        if pending {
                            "Request in progress"
                        } else {
                            "Send"
                        },
                    ))
                    .icon(assets::IconName::Send)
                    .primary()
                    .disabled(pending)
                    .loading(pending)
                    .accessibility_label(ui_text(
                        &ui_language,
                        if pending {
                            "Request in progress"
                        } else {
                            "Send"
                        },
                    ))
                    .tooltip_with_action(
                        ui_text(&ui_language, "Send request"),
                        &SendActiveRequest,
                        Some(WORKSPACE_CONTEXT),
                    )
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.send_request_tab(tab_id, cx);
                    })),
            )
            .when(stream_open, |this| {
                this.child(
                    Button::new(format!("request-tab-complete-stream-{tab_id}"))
                        .label(ui_text(&ui_language, "Complete stream"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.complete_grpc_stream(tab_id, cx);
                        })),
                )
            })
            .when(in_flight, |this| {
                this.child(
                    Button::new(format!("request-tab-cancel-{tab_id}"))
                        .label(ui_text(&ui_language, "Cancel Request"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cancel_request_tab(tab_id, cx);
                            this.cancel_request(cx);
                        })),
                )
            });

        let endpoint_panel = self.render_endpoint_panel(document_id, operation_index, cx);
        let left_panel = self.render_request_left_pane(
            RequestLeftPaneProps {
                tab_id,
                ui_language: ui_language.clone(),
                section,
                operation,
                api_info,
                workspace,
                server_input,
                server_var_inputs,
                body_input,
                variables_input,
                graphql_method,
                persisted_query,
                persisted_query_hash,
                auth_name_input,
                bearer_input,
                oauth_token_url_input,
                oauth_client_id_input,
                oauth_client_secret_input,
                oauth_scope_input,
                oauth_fetching,
                oauth_feedback,
                tab_content_type,
                tab_auth_mode,
                effective_server,
                missing_params,
                param_views,
                header_rows,
                form_rows,
                editor_preset,
                allow_adhoc_body,
                grpc_client_streaming,
                grpc_stream_open: stream_open,
                queued_grpc_messages,
                grpc_deadline_input,
            },
            cx,
        );
        let right_panel = self.render_request_response_pane(
            RequestResponsePaneProps {
                tab_id,
                ui_language: ui_language.clone(),
                response_section,
                response_view,
                response_input,
                pending,
                failed,
                canceled,
                result_text,
                parsed,
                headers_text,
                body_text,
                header_pairs,
                status_label,
                status_metrics,
                tab_contract_report,
                editor_preset,
                is_sse,
                sse_streaming,
                sse_events,
                sse_truncated,
                is_grpc,
            },
            cx,
        );

        v_flex()
            .size_full()
            .min_h_0()
            .bg(background)
            .child(top_bar)
            .when(!validation_message.is_empty(), |this| {
                this.child(
                    div().px_3().pt_2().child(
                        Alert::error(
                            format!("request-tab-validation-{tab_id}"),
                            validation_message.clone(),
                        )
                        // Keep the variant tint and border, but paint the
                        // copy with the accent text color.
                        .text_color(cx.theme().red)
                        .title(ui_text(&ui_language, "Request needs attention"))
                        .w_full(),
                    ),
                )
            })
            .child(div().flex_1().min_h_0().child(if narrow_request_layout {
                v_flex()
                    .size_full()
                    .min_h_0()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .border_b_1()
                            .border_color(border)
                            .child(left_panel),
                    )
                    .child(div().flex_1().min_h_0().child(right_panel))
                    .into_any_element()
            } else {
                h_resizable("request-tab-main")
                    .with_state(&self.request_main_state)
                    .child(
                        resizable_panel()
                            .size(px(280.))
                            .size_range(px(210.)..px(420.))
                            .visible(!sidebar_collapsed)
                            .child(endpoint_panel),
                    )
                    .child(
                        resizable_panel()
                            .size(px(440.))
                            .size_range(px(300.)..px(640.))
                            .child(left_panel),
                    )
                    .child(resizable_panel().child(right_panel))
                    .into_any_element()
            }))
            .into_any_element()
    }
}

pub(super) type HeaderRowView = (
    usize,
    bool,
    Entity<InputState>,
    Entity<InputState>,
    String,
    String,
);

pub(super) type FormRowView = (
    usize,
    bool,
    Entity<InputState>,
    Entity<InputState>,
    FormFieldKind,
    Option<PathBuf>,
);

pub(super) struct RequestLeftPaneProps {
    pub tab_id: u64,
    pub ui_language: String,
    pub section: RequestSection,
    pub operation: Operation,
    pub api_info: Option<ApiInfo>,
    pub workspace: Entity<Workspace>,
    pub server_input: Entity<InputState>,
    pub server_var_inputs: Vec<(String, Entity<InputState>)>,
    pub body_input: Entity<EditorState>,
    pub variables_input: Option<Entity<EditorState>>,
    pub graphql_method: String,
    pub persisted_query: bool,
    pub persisted_query_hash: Option<String>,
    pub auth_name_input: Entity<InputState>,
    pub bearer_input: Entity<InputState>,
    pub oauth_token_url_input: Entity<InputState>,
    pub oauth_client_id_input: Entity<InputState>,
    pub oauth_client_secret_input: Entity<InputState>,
    pub oauth_scope_input: Entity<InputState>,
    pub oauth_fetching: bool,
    pub oauth_feedback: Option<(bool, String)>,
    pub tab_content_type: String,
    pub tab_auth_mode: String,
    pub effective_server: String,
    pub missing_params: Vec<String>,
    pub param_views: Vec<RequestParamRowView>,
    pub header_rows: Vec<HeaderRowView>,
    pub form_rows: Vec<FormRowView>,
    pub editor_preset: Option<ThemePreset>,
    pub allow_adhoc_body: bool,
    pub grpc_client_streaming: bool,
    pub grpc_stream_open: bool,
    pub queued_grpc_messages: Vec<String>,
    pub grpc_deadline_input: Option<Entity<InputState>>,
}

pub(super) struct RequestResponsePaneProps {
    pub tab_id: u64,
    pub ui_language: String,
    pub response_section: RequestResponseSection,
    pub response_view: ResponseBodyView,
    pub response_input: Entity<EditorState>,
    pub pending: bool,
    pub failed: bool,
    pub canceled: bool,
    pub result_text: String,
    pub parsed: crate::response::ParsedResponse,
    pub headers_text: String,
    pub body_text: String,
    pub header_pairs: Vec<(String, String)>,
    pub status_label: Option<String>,
    pub status_metrics: Vec<String>,
    pub tab_contract_report: Option<api::ResponseContractReport>,
    pub editor_preset: Option<ThemePreset>,
    pub is_sse: bool,
    pub is_grpc: bool,
    pub sse_streaming: bool,
    pub sse_events: Vec<api::SseEvent>,
    pub sse_truncated: bool,
}
