//! Try-it-out request tab view.
use super::*;
use gpui_kit::component::tooltip::Tooltip;

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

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
            parts.push(format!("-H {}", shell_quote(&format!("{}: {}", name.trim(), value))));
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
            parts.push(format!("-H {}", shell_quote(&format!("{header_name}: <api-key>"))));
        }
        "cookie" => {
            let cookie_name = if auth_name.trim().is_empty() {
                "session"
            } else {
                auth_name.trim()
            };
            parts.push(format!("-b {}", shell_quote(&format!("{cookie_name}=<api-key>"))));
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
            parts.push(format!("-H {}", shell_quote(&format!("Content-Type: {content_type}"))));
        }
        parts.push(format!("--data-raw {}", shell_quote(trimmed_body)));
    }
    parts.join(" \\\n  ")
}

impl Workspace {
        pub(crate) fn render_request_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
            let ui_language = self.settings.ui_language.clone();
            let Some(tab_id) = self.active_request_tab else {
                return div().into_any_element();
            };
            let editor_preset = ThemePreset::from_id(&self.settings.editor_theme_preset);
            let (document_id, _method_name, _operation_path, tab_content_type, tab_auth_mode, section, response_section, response_raw_mode) = {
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
                    tab.response_raw_mode,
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
            if let Some((index, _, _)) = &resolved {
                if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                    tab.operation_index = *index;
                }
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

            let (
                server_input,
                server_var_inputs,
                body_input,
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
                            None => "Custom query parameter".to_string(),
                        };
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
                            value: row.value_input.read(cx).value().to_string(),
                            name_input: row.name_input.clone(),
                            value_input: row.value_input.clone(),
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
                )
            };

            let background = cx.theme().background;
            let border = cx.theme().border;
            let muted_bg = cx.theme().muted;
            let muted_foreground = cx.theme().muted_foreground;
            let mono_font = cx.theme().mono_font_family.clone();
            let pending = tab_pending
                || (self.active_request.is_some()
                    && self.active_request_document == Some(document_id)
                    && self.active_request_operation == Some(operation_index));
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
            let failed = summary.is_none() && !result_text.is_empty();
            let canceled = result_text.starts_with("Request canceled");

            if !result_text.is_empty() {
                let raw_body = if summary.is_some() {
                    body_text.clone()
                } else {
                    result_text.clone()
                };
                let parsed_json = serde_json::from_str::<serde_json::Value>(&raw_body).ok();
                let shown_body = if let Some(json_value) = &parsed_json {
                    if response_raw_mode {
                        serde_json::to_string(json_value).unwrap_or_else(|_| raw_body.clone())
                    } else {
                        serde_json::to_string_pretty(json_value).unwrap_or_else(|_| raw_body.clone())
                    }
                } else {
                    raw_body
                };
                let language = if parsed_json.is_some() {
                    "json"
                } else if headers_text.to_ascii_lowercase().contains("yaml") {
                    "yaml"
                } else {
                    "json"
                };
                if response_input.read(cx).value().to_string() != shown_body {
                    response_input.update(cx, |state, cx| {
                        state.set_value(shown_body.clone(), window, cx);
                        state.set_highlighter(language, cx);
                    });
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
                .or_else(|| api_info.as_ref().and_then(|info| info.servers.first()).cloned());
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
            let url_preview = request_url_preview(&effective_server, &operation.path, &url_entries);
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
                    line.split_once(':').map(|(name, value)| {
                        (name.trim().to_string(), value.trim().to_string())
                    })
                })
                .collect::<Vec<_>>();
            let status_label = if parsed.status.is_empty() {
                None
            } else {
                Some(parsed.status.clone())
            };
            let status_metrics = parsed.metrics.clone();

            let mut top_bar_servers = Vec::new();
            for server in operation
                .servers
                .iter()
                .chain(api_info.iter().flat_map(|info| info.servers.iter()))
            {
                if !top_bar_servers.contains(server) {
                    top_bar_servers.push(server.clone());
                }
            }
            let mut curl_headers: Vec<(String, String)> = param_views
                .iter()
                .filter(|row| row.enabled && row.location == "header" && !row.value.trim().is_empty())
                .map(|row| (row.name.clone(), row.value.clone()))
                .collect();
            for (_, enabled, _, _, name, value) in &header_rows {
                if *enabled && !name.trim().is_empty() {
                    curl_headers.push((name.clone(), value.clone()));
                }
            }
            let body_snapshot = body_input.read(cx).value().to_string();
            let auth_name_snapshot = auth_name_input.read(cx).value().to_string();
            let curl_command = build_curl_command(
                &operation.method,
                &url_preview,
                &curl_headers,
                &tab_content_type,
                &tab_auth_mode,
                &auth_name_snapshot,
                &body_snapshot,
            );
            let url_tooltip = url_preview.clone();
            let top_bar = h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .p_3()
                .border_b_1()
                .border_color(border)
                .bg(muted_bg)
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
                    let active_server = effective_server.clone();
                    let server_ws = workspace.clone();
                    this.child(
                        Button::new(format!("request-tab-server-picker-{tab_id}"))
                            .icon(assets::IconName::Globe)
                            .outline()
                            .dropdown_caret(true)
                            .tooltip(ui_text(&ui_language, "Switch server URL"))
                            .accessibility_label(ui_text(&ui_language, "Switch server URL"))
                            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                                servers_for_menu.iter().fold(menu, |menu, server| {
                                    let ws = server_ws.clone();
                                    let value = server.clone();
                                    menu.item(
                                        PopupMenuItem::new(server.clone())
                                            .checked(active_server == *server)
                                            .on_click(move |_, window, app| {
                                                let _ = ws.update(app, |this, cx| {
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
                .child(
                    div()
                        .id(format!("request-url-preview-{tab_id}"))
                        .flex_1()
                        .min_w_0()
                        .px_3()
                        .py_2()
                        .rounded(cx.theme().radius_lg)
                        .border_1()
                        .border_color(border)
                        .bg(background)
                        .font_family(mono_font.clone())
                        .text_sm()
                        .truncate()
                        .tooltip(move |window, cx| {
                            Tooltip::new(url_tooltip.clone()).build(window, cx)
                        })
                        .child(url_preview.clone()),
                )
                .child(
                    Clipboard::new(format!("copy-request-url-{tab_id}"))
                        .label(ui_text(&ui_language, "Copy URL"))
                        .value(url_preview.clone()),
                )
                .child(
                    Clipboard::new(format!("copy-request-curl-{tab_id}"))
                        .label(ui_text(&ui_language, "Copy cURL"))
                        .value(curl_command.clone()),
                )
                .when(!tab_snippets.is_empty(), |this| {
                    let snippets_for_menu = tab_snippets.clone();
                    let snippet_ws = workspace.clone();
                    this.child(
                        Button::new(format!("copy-request-snippets-{tab_id}"))
                            .label(ui_text(&ui_language, "Copy as"))
                            .outline()
                            .dropdown_caret(true)
                            .tooltip(ui_text(&ui_language, "Copy request snippet in another language"))
                            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                                snippets_for_menu.iter().fold(menu, |menu, (lang, code)| {
                                    let code_copy = code.clone();
                                    let lang_label = *lang;
                                    let ws = snippet_ws.clone();
                                    menu.item(PopupMenuItem::new(lang_label).on_click(
                                        move |_, _, app| {
                                            app.write_to_clipboard(ClipboardItem::new_string(
                                                code_copy.clone(),
                                            ));
                                            let _ = ws.update(app, |this, cx| {
                                                this.status = format!("Copied {lang_label} snippet");
                                                cx.notify();
                                            });
                                        },
                                    ))
                                })
                            }),
                    )
                })
                .child(
                    Button::new(format!("request-tab-send-{tab_id}"))
                        .label(ui_text(
                            &ui_language,
                            if pending { "Request in progress" } else { "Send" },
                        ))
                        .icon(assets::IconName::Send)
                        .primary()
                        .disabled(pending)
                        .loading(pending)
                        .accessibility_label(ui_text(
                            &ui_language,
                            if pending { "Request in progress" } else { "Send" },
                        ))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.send_request_tab(tab_id, window, cx);
                        })),
                )
                .when(pending, |this| {
                    this.child(
                        Button::new(format!("request-tab-cancel-{tab_id}"))
                            .label(ui_text(&ui_language, "Cancel Request"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_request_tab(tab_id, cx);
                                this.cancel_request(cx);
                            })),
                    )
                });

            let table_header = |label: &'static str| {
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted_foreground)
                    .child(label)
            };
            let make_group_table_header = || {
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(border)
                    .child(div().flex_none().w(px(28.)))
                    .child(table_header("Name"))
                    .child(table_header("Value"))
                    .child(table_header("Description"))
                    .child(div().flex_none().w(px(28.)))
            };

            let left_content: AnyElement = match section {
                RequestSection::Params => {
                    let mut content = v_flex().w_full().gap_3();
                    let mut any_rows = false;
                    for group in ["query", "path", "header", "cookie"] {
                        let group_title = match group {
                            "path" => "Path",
                            "header" => "Headers",
                            "cookie" => "Cookie",
                            _ => "Query",
                        };
                        let rows = param_views
                            .iter()
                            .filter(|row| row.location == group)
                            .cloned()
                            .collect::<Vec<_>>();
                        if rows.is_empty() {
                            continue;
                        }
                        any_rows = true;
                        content = content.child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(muted_foreground)
                                        .child(format!("{group_title} · {}", rows.len())),
                                )
                                .child(make_group_table_header())
                                .children(
                                    rows.iter().map(|row| {
                                        self.request_param_row_element(
                                            tab_id,
                                            row,
                                            workspace.clone(),
                                            cx.theme(),
                                        )
                                    }),
                                ),
                        );
                    }
                    if !any_rows {
                        content = content.child(
                            div()
                                .text_sm()
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "No parameters")),
                        );
                    }
                    if !missing_params.is_empty() {
                        content = content.child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_2()
                                .py_1p5()
                                .rounded(cx.theme().radius)
                                .border_1()
                                .border_color(cx.theme().yellow.opacity(0.4))
                                .bg(cx.theme().yellow.opacity(0.12))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(cx.theme().yellow)
                                        .child(format!(
                                            "{} {}",
                                            ui_text(&ui_language, "New parameters in specification:"),
                                            missing_params.join(", ")
                                        )),
                                )
                                .child(
                                    Button::new(format!("sync-request-params-{tab_id}"))
                                        .label(ui_text(&ui_language, "Sync from spec"))
                                        .small()
                                        .outline()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.sync_request_tab_params(tab_id, window, cx);
                                        })),
                                ),
                        );
                    }
                    content
                        .child(
                            Button::new(format!("request-tab-add-param-{tab_id}"))
                                .icon(assets::IconName::Plus)
                                .label(ui_text(&ui_language, "Add parameter"))
                                .outline()
                                .w_full()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.add_request_param(tab_id, window, cx);
                                })),
                        )
                        .into_any_element()
                }
                RequestSection::Body => {
                    if operation.request_body.is_none() {
                        panel_card(cx.theme())
                            .w_full()
                            .items_center()
                            .gap_2()
                            .p_4()
                            .child(
                                Icon::new(assets::IconName::FileX)
                                    .small()
                                    .text_color(muted_foreground),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(muted_foreground)
                                    .text_center()
                                    .child(ui_text(
                                        &ui_language,
                                        "No request body defined for this operation.",
                                    )),
                            )
                            .into_any_element()
                    } else {
                        let request_body = operation.request_body.clone().unwrap_or_default();
                        let body_required =
                            request_body.get("required").and_then(serde_json::Value::as_bool) == Some(true);
                        let media_types = request_body_media_types(&operation);
                        let current_content_type =
                            selected_request_content_type(&operation, &tab_content_type);
                        let menu_current = current_content_type.clone();
                        let menu_language = ui_language.clone();
                        let menu_workspace = workspace.clone();
                        let content_selector = Button::new(format!(
                            "request-tab-content-type-{tab_id}"
                        ))
                        .label(current_content_type.clone())
                        .outline()
                        .dropdown_caret(true)
                        .w_full()
                        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                            if media_types.is_empty() {
                                menu.item(
                                    PopupMenuItem::new(ui_text(&menu_language, "No media types declared"))
                                        .disabled(true),
                                )
                            } else {
                                media_types.iter().fold(menu, |menu, media_type| {
                                    let item_workspace = menu_workspace.clone();
                                    let selected_type = media_type.clone();
                                    let checked = media_type == &menu_current;
                                    menu.item(
                                        PopupMenuItem::new(media_type.clone())
                                            .checked(checked)
                                            .on_click(move |_, window, app| {
                                                let _ = item_workspace.update(app, |this, cx| {
                                                    this.set_request_tab_content_type(
                                                        tab_id,
                                                        &selected_type,
                                                        window,
                                                        cx,
                                                    );
                                                });
                                            }),
                                    )
                                })
                            }
                        });
                        let mut content = v_flex()
                            .w_full()
                            .flex_1()
                            .min_h_0()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_3()
                                    .pt_3()
                                    .child(section_label_owned(
                                        ui_text(&ui_language, "Request body"),
                                        muted_foreground,
                                    ))
                                    .when(body_required, |this| {
                                        this.child(required_badge(cx.theme(), &ui_language))
                                    }),
                            )
                            .child(
                                div()
                                    .px_3()
                                    .text_xs()
                                    .text_color(muted_foreground)
                                    .child(ui_text(
                                        &ui_language,
                                        if body_required {
                                            "This operation requires a request body. Choose its content type and provide a value."
                                        } else {
                                            "The request body is optional; leave it empty when it is not needed."
                                        },
                                    )),
                            )
                            .child(div().w_full().px_3().child(content_selector))
                            .child(
                                div()
                                    .w_full()
                                    .flex_1()
                                    .min_h_0()
                                    .child(super::editor_pane::ThemedEditor::new(
                                        Editor::new(&body_input)
                                            .bordered(false)
                                            .text_size(px(self.settings.editor_font_size as f32))
                                            .line_height(px(
                                                self.settings.editor_font_size as f32
                                                    * self.settings.editor_line_spacing_percent as f32
                                                    / 100.,
                                            ))
                                            .aria_label(ui_text(&ui_language, "Request body editor"))
                                            .size_full(),
                                        editor_preset,
                                        false,
                                        cx,
                                    )),
                            );
                        if let Some(description) = request_body
                            .get("description")
                            .and_then(serde_json::Value::as_str)
                            .filter(|description| !description.is_empty())
                        {
                            content = content.child(
                                div()
                                    .px_3()
                                    .pb_2()
                                    .text_sm()
                                    .text_color(muted_foreground)
                                    .child(description.to_string()),
                            );
                        }
                        content.into_any_element()
                    }
                }
                RequestSection::Headers => {
                    let mut content = v_flex().w_full().gap_3();
                    let documented: Vec<_> = param_views
                        .iter()
                        .filter(|row| row.location == "header")
                        .cloned()
                        .collect();
                    content = content.child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_foreground)
                            .child(ui_text(&ui_language, "Documented headers")),
                    );
                    if documented.is_empty() {
                        content = content.child(
                            div()
                                .text_sm()
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "No documented headers.")),
                        );
                    } else {
                        content = content
                            .child(make_group_table_header())
                            .children(documented.iter().map(|row| {
                                self.request_param_row_element(
                                    tab_id,
                                    row,
                                    workspace.clone(),
                                    cx.theme(),
                                )
                            }));
                    }
                    content = content.child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_foreground)
                            .child(ui_text(&ui_language, "Custom headers")),
                    );
                    if header_rows.is_empty() {
                        content = content.child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "No custom headers yet.")),
                        );
                    }
                    for (row_index, enabled, name_input, value_input, _, _) in &header_rows {
                        let row_index = *row_index;
                        let enabled = *enabled;
                        let checkbox_workspace = workspace.clone();
                        let remove_workspace = workspace.clone();
                        content = content.child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .py_1()
                                .border_b_1()
                                .border_color(border)
                                .child(
                                    div().flex_none().w(px(28.)).child(
                                        Checkbox::new(format!(
                                            "request-header-enabled-{tab_id}-{row_index}"
                                        ))
                                        .small()
                                        .checked(enabled)
                                        .accessibility_label(ui_text(
                                            &ui_language,
                                            "Include header",
                                        ))
                                        .on_click(move |checked, _, cx| {
                                            let _ = checkbox_workspace.update(cx, |this, cx| {
                                                this.set_request_header_enabled(
                                                    tab_id,
                                                    row_index,
                                                    *checked,
                                                    cx,
                                                );
                                            });
                                        }),
                                    ),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(name_input)
                                            .disabled(!enabled)
                                            .aria_label(ui_text(&ui_language, "Header name"))
                                            .w_full(),
                                    ),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(value_input)
                                            .disabled(!enabled)
                                            .aria_label(ui_text(&ui_language, "Header value"))
                                            .w_full(),
                                    ),
                                )
                                .child(
                                    div().flex_none().child(
                                        Button::new(format!(
                                            "request-header-remove-{tab_id}-{row_index}"
                                        ))
                                        .icon(assets::IconName::Trash)
                                        .ghost()
                                        .small()
                                        .accessibility_label(ui_text(
                                            &ui_language,
                                            "Remove header",
                                        ))
                                        .tooltip(ui_text(&ui_language, "Remove header"))
                                        .on_click(move |_, _, cx| {
                                            let _ = remove_workspace.update(cx, |this, cx| {
                                                this.remove_request_header(tab_id, row_index, cx);
                                            });
                                        }),
                                    ),
                                ),
                        );
                    }
                    content
                        .child(
                            Button::new(format!("request-tab-add-header-{tab_id}"))
                                .icon(assets::IconName::Plus)
                                .label(ui_text(&ui_language, "Add header"))
                                .outline()
                                .w_full()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.add_request_header(tab_id, window, cx);
                                })),
                        )
                        .into_any_element()
                }
                RequestSection::Auth => {
                    let current_auth_mode = auth_mode_value(&tab_auth_mode).to_string();
                    let auth_options = AUTH_MODES
                        .iter()
                        .map(|mode| {
                            (*mode, ui_text(&ui_language, auth_mode_label(mode)))
                        })
                        .collect::<Vec<_>>();
                    let selected_label = auth_options
                        .iter()
                        .find(|(mode, _)| *mode == current_auth_mode.as_str())
                        .map(|(_, label)| label.clone())
                        .unwrap_or_else(|| ui_text(&ui_language, auth_mode_label(&current_auth_mode)));
                    let menu_current = current_auth_mode.clone();
                    let menu_workspace = workspace.clone();
                    let auth_selector = Button::new(format!("request-tab-auth-mode-{tab_id}"))
                        .label(selected_label)
                        .outline()
                        .dropdown_caret(true)
                        .w_full()
                        .accessibility_label(ui_text(&ui_language, "Authentication type"))
                        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                            auth_options.clone().into_iter().fold(menu, |menu, (mode, label)| {
                                let item_workspace = menu_workspace.clone();
                                let selected_mode = mode.to_string();
                                let checked = mode == menu_current.as_str();
                                menu.item(
                                    PopupMenuItem::new(label)
                                        .checked(checked)
                                        .on_click(move |_, window, app| {
                                            let _ = item_workspace.update(app, |this, cx| {
                                                this.set_request_tab_auth_mode(
                                                    tab_id,
                                                    &selected_mode,
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }),
                                )
                            })
                        });
                    let auth_is_api_key =
                        matches!(current_auth_mode.as_str(), "header" | "query" | "cookie");
                    let auth_name_label = match current_auth_mode.as_str() {
                        "header" => "Header name",
                        "query" => "Query parameter name",
                        "cookie" => "Cookie name",
                        _ => "API-key name",
                    };
                    let mut content = v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Icon::new(assets::IconName::Shield)
                                        .xsmall()
                                        .text_color(muted_foreground),
                                )
                                .child(section_label_owned(
                                    ui_text(&ui_language, "Authentication"),
                                    muted_foreground,
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(ui_text(
                                    &ui_language,
                                    if current_auth_mode == "none" {
                                        "No credentials will be sent with this request."
                                    } else {
                                        "Credentials stay only in memory and are excluded from request history."
                                    },
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "Authentication type")),
                        )
                        .child(auth_selector);
                    if auth_is_api_key {
                        content = content
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(muted_foreground)
                                    .child(ui_text(&ui_language, auth_name_label)),
                            )
                            .child(
                                Input::new(&auth_name_input)
                                    .aria_label(ui_text(&ui_language, auth_name_label))
                                    .w_full(),
                            );
                    }
                    if current_auth_mode != "none" {
                        content = content
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(muted_foreground)
                                    .child(ui_text(&ui_language, "Credential")),
                            )
                            .child(
                                Input::new(&bearer_input)
                                    .mask_toggle()
                                    .aria_label(ui_text(&ui_language, "Credential"))
                                    .w_full(),
                            );
                    }
                    // OAuth2 Client Credentials token helper.
                    let mut oauth_card = panel_card(cx.theme())
                        .w_full()
                        .mt_2()
                        .gap_2()
                        .p_3()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Icon::new(assets::IconName::Key)
                                        .xsmall()
                                        .text_color(muted_foreground),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(ui_text(&ui_language, "OAuth2 Client Credentials")),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(ui_text(
                                    &ui_language,
                                    "Fetch a Bearer access token from an OAuth2 token endpoint and apply it automatically.",
                                )),
                        )
                        .child(
                            Input::new(&oauth_token_url_input)
                                .small()
                                .aria_label("OAuth2 token URL")
                                .w_full(),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&oauth_client_id_input)
                                            .small()
                                            .aria_label("Client ID")
                                            .w_full(),
                                    ),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&oauth_client_secret_input)
                                            .small()
                                            .mask_toggle()
                                            .aria_label("Client secret")
                                            .w_full(),
                                    ),
                                ),
                        )
                        .child(
                            Input::new(&oauth_scope_input)
                                .small()
                                .aria_label("OAuth2 scopes")
                                .w_full(),
                        )
                        .child(
                            Button::new(format!("oauth2-fetch-token-{tab_id}"))
                                .label(ui_text(
                                    &ui_language,
                                    if oauth_fetching {
                                        "Fetching token…"
                                    } else {
                                        "Fetch Bearer token"
                                    },
                                ))
                                .icon(assets::IconName::Key)
                                .outline()
                                .small()
                                .disabled(oauth_fetching)
                                .loading(oauth_fetching)
                                .w_full()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.fetch_oauth2_token(tab_id, window, cx);
                                })),
                        );
                    if let Some((is_err, msg)) = &oauth_feedback {
                        oauth_card = oauth_card.child(
                            div()
                                .text_xs()
                                .text_color(if *is_err {
                                    cx.theme().red
                                } else {
                                    cx.theme().green
                                })
                                .child(msg.clone()),
                        );
                    }
                    content.child(oauth_card).into_any_element()
                }
                RequestSection::Vars => {
                    let mut servers = operation.servers.clone();
                    if let Some(info) = &api_info {
                        for server in &info.servers {
                            if !servers.contains(server) {
                                servers.push(server.clone());
                            }
                        }
                    }
                    let mut server_var_defs: Vec<api::ServerVariable> = Vec::new();
                    for info in operation
                        .server_infos
                        .iter()
                        .chain(api_info.iter().flat_map(|i| i.server_infos.iter()))
                    {
                        for var in &info.variables {
                            if !server_var_defs.iter().any(|v| v.name == var.name) {
                                server_var_defs.push(var.clone());
                            }
                        }
                    }
                    let active_env_name = self.settings.active_environment.clone();
                    let env_names: Vec<String> = self
                        .settings
                        .environments
                        .iter()
                        .map(|env| env.name.clone())
                        .collect();
                    let active_vars = self.active_env_variables();
                    let env_name_input = self.env_var_name_input.clone();
                    let env_val_input = self.env_var_value_input.clone();

                    let mut content = v_flex()
                        .w_full()
                        .gap_2()
                        .child(section_label_owned(
                            ui_text(&ui_language, "Variables"),
                            muted_foreground,
                        ))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "Base URL")),
                        )
                        .child(
                            Input::new(&server_input)
                                .aria_label(ui_text(&ui_language, "Base URL"))
                                .w_full(),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "The URL bar combines this base URL, server variables, {{env}} variables, and enabled parameters.")),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1p5()
                                .rounded(cx.theme().radius)
                                .border_1()
                                .border_color(border)
                                .bg(muted_bg)
                                .child(
                                    Icon::new(assets::IconName::Globe)
                                        .flex_none()
                                        .xsmall()
                                        .text_color(muted_foreground),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(mono_font.clone())
                                        .text_sm()
                                        .text_color(cx.theme().link)
                                        .child(if effective_server.is_empty() {
                                            ui_text(
                                                &ui_language,
                                                "No server URL defined in this document",
                                            )
                                        } else {
                                            effective_server.clone()
                                        }),
                                ),
                        );

                    // OpenAPI Server Variables (`servers[].variables`)
                    if !server_var_inputs.is_empty() {
                        content = content.child(
                            div()
                                .pt_1()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "Server variables")),
                        );
                        for (var_idx, (var_name, var_input)) in server_var_inputs.iter().enumerate() {
                            let var_def = server_var_defs.iter().find(|v| &v.name == var_name);
                            let mut var_box = v_flex()
                                .w_full()
                                .gap_1()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(format!("{{{var_name}}}")),
                                        )
                                        .when_some(
                                            var_def.filter(|d| !d.description.is_empty()),
                                            |this, d| {
                                                this.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(muted_foreground)
                                                        .truncate()
                                                        .child(d.description.clone()),
                                                )
                                            },
                                        ),
                                )
                                .child(
                                    Input::new(var_input)
                                        .small()
                                        .aria_label(format!("Server variable {var_name}"))
                                        .w_full(),
                                );
                            if let Some(def) = var_def
                                && !def.enum_values.is_empty()
                            {
                                let mut chips = h_flex().flex_wrap().gap_1();
                                let current_val = var_input.read(cx).value().to_string();
                                for (opt_idx, opt) in def.enum_values.iter().enumerate() {
                                    let target_input = var_input.clone();
                                    let opt_val = opt.clone();
                                    let selected = current_val == *opt;
                                    chips = chips.child(
                                        Button::new(format!(
                                            "server-var-opt-{tab_id}-{var_idx}-{opt_idx}"
                                        ))
                                        .label(opt.clone())
                                        .ghost()
                                        .small()
                                        .selected(selected)
                                        .on_click(move |_, window, cx| {
                                            target_input.update(cx, |state, cx| {
                                                state.set_value(opt_val.clone(), window, cx);
                                            });
                                        }),
                                    );
                                }
                                var_box = var_box.child(chips);
                            }
                            content = content.child(var_box);
                        }
                    }

                    // Named Environments (`{{var}}`)
                    let mut env_selector_row = h_flex().w_full().flex_wrap().items_center().gap_1();
                    for env_name in env_names {
                        let is_active = env_name == active_env_name;
                        let name_for_click = env_name.clone();
                        env_selector_row = env_selector_row.child(
                            Button::new(format!("env-select-{tab_id}-{env_name}"))
                                .label(env_name)
                                .ghost()
                                .small()
                                .selected(is_active)
                                .aria_selected(is_active)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_active_environment(name_for_click.clone(), cx);
                                })),
                        );
                    }
                    let mut env_card = panel_card(cx.theme())
                        .w_full()
                        .mt_1()
                        .gap_2()
                        .p_3()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(ui_text(&ui_language, "Environment variables")),
                                )
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child("{{var}}"),
                                ),
                        )
                        .child(env_selector_row);
                    if active_vars.is_empty() {
                        env_card = env_card.child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(format!(
                                    "No variables in {active_env_name}. Reference them as {{{{name}}}} in URLs, params, headers, or body."
                                )),
                        );
                    } else {
                        for (v_idx, (k, v)) in active_vars.iter().enumerate() {
                            let remove_key = k.clone();
                            env_card = env_card.child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .py_0p5()
                                    .border_b_1()
                                    .border_color(border)
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_family(mono_font.clone())
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(format!("{{{{{k}}}}}")),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(mono_font.clone())
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(v.clone()),
                                    )
                                    .child(
                                        Button::new(format!("env-var-del-{tab_id}-{v_idx}"))
                                            .icon(assets::IconName::Trash)
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.remove_env_variable(&remove_key, cx);
                                            })),
                                    ),
                            );
                        }
                    }
                    env_card = env_card.child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&env_name_input)
                                        .small()
                                        .aria_label("Variable name")
                                        .w_full(),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&env_val_input)
                                        .small()
                                        .aria_label("Variable value")
                                        .w_full(),
                                ),
                            )
                            .child(
                                Button::new(format!("env-var-add-{tab_id}"))
                                    .icon(assets::IconName::Plus)
                                    .outline()
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_env_variable(window, cx);
                                    })),
                            ),
                    );
                    content = content.child(env_card);
                    if !servers.is_empty() {
                        content = content.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "Documented servers")),
                        );
                        for (server_index, server) in servers.into_iter().enumerate() {
                            let server_value = server.clone();
                            content = content.child(
                                h_flex()
                                    .id(format!("request-tab-server-{tab_id}-{server_index}"))
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1p5()
                                    .rounded(cx.theme().radius)
                                    .cursor_pointer()
                                    .hover(|this| this.bg(muted_bg))
                                    .aria_label(server.clone())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(tab) = this
                                            .request_tabs
                                            .iter_mut()
                                            .find(|tab| tab.id == tab_id)
                                        {
                                            let input = tab.server_input.clone();
                                            input.update(cx, |state, cx| {
                                                state.set_value(
                                                    server_value.clone(),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }
                                        this.request_validation_message.clear();
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(assets::IconName::Server)
                                            .flex_none()
                                            .xsmall()
                                            .text_color(muted_foreground),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(mono_font.clone())
                                            .text_sm()
                                            .child(server),
                                    )
                                    .into_any_element(),
                            );
                        }
                    }
                    content.into_any_element()
                }
            };

            let param_count = param_views.len();
            let documented_header_count = param_views
                .iter()
                .filter(|row| row.location == "header")
                .count();
            let mut left_tabs = h_flex()
                .w_full()
                .items_center()
                .gap_1()
                .px_3()
                .pt_2()
                .border_b_1()
                .border_color(border)
                .bg(muted_bg);
            for (tab_section, label) in [
                (RequestSection::Params, format!("{} {param_count}", ui_text(&ui_language, "Params"))),
                (RequestSection::Body, ui_text(&ui_language, "Body")),
                (
                    RequestSection::Headers,
                    format!(
                        "{} {}",
                        ui_text(&ui_language, "Headers"),
                        documented_header_count + header_rows.len()
                    ),
                ),
                (RequestSection::Auth, ui_text(&ui_language, "Auth")),
                (RequestSection::Vars, ui_text(&ui_language, "Vars")),
            ] {
                let selected_section = section == tab_section;
                left_tabs = left_tabs.child(
                    Button::new(format!("request-section-{tab_id}-{tab_section:?}"))
                        .label(label.clone())
                        .ghost()
                        .selected(selected_section)
                        .aria_selected(selected_section)
                        .accessibility_label(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(tab) =
                                this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                            {
                                tab.section = tab_section;
                            }
                            this.request_validation_message.clear();
                            cx.notify();
                        })),
                );
            }
            let show_body_editor =
                section == RequestSection::Body && operation.request_body.is_some();
            let left_body: AnyElement = if show_body_editor {
                // Let the body editor own the remaining pane height and scroll
                // internally; an outer scroll container would leave its height
                // indefinite (same fix as the response editor).
                left_content
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(div().w_full().p_3().child(left_content))
                    .into_any_element()
            };
            let left_panel = v_flex()
                .w_full()
                .h_full()
                .min_h_0()
                .border_r_1()
                .border_color(border)
                .bg(background)
                .child(left_tabs)
                .child(left_body);

            let contract_issue_count = tab_contract_report
                .as_ref()
                .map(|r| r.issues.len())
                .unwrap_or(0);
            let mut response_tabs = h_flex().items_center().gap_1();
            for (tab_section, label) in [
                (
                    RequestResponseSection::Response,
                    ui_text(&ui_language, "Response"),
                ),
                (
                    RequestResponseSection::Headers,
                    format!(
                        "{} {}",
                        ui_text(&ui_language, "Headers"),
                        header_pairs.len()
                    ),
                ),
                (
                    RequestResponseSection::Contract,
                    if tab_contract_report.is_some() {
                        if contract_issue_count == 0 {
                            "Contract ✓".to_string()
                        } else {
                            format!("Contract ({contract_issue_count})")
                        }
                    } else {
                        "Contract".to_string()
                    },
                ),
                (
                    RequestResponseSection::Timeline,
                    ui_text(&ui_language, "Timeline"),
                ),
            ] {
                let selected_section = response_section == tab_section;
                response_tabs = response_tabs.child(
                    Button::new(format!("request-response-section-{tab_id}-{tab_section:?}"))
                        .label(label.clone())
                        .ghost()
                        .selected(selected_section)
                        .aria_selected(selected_section)
                        .accessibility_label(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(tab) =
                                this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                            {
                                tab.response_section = tab_section;
                            }
                            cx.notify();
                        })),
                );
            }
            let response_header_right = h_flex()
                .items_center()
                .gap_2()
                .when_some(tab_contract_report.as_ref(), |this, report| {
                    let ok = report.issues.is_empty();
                    let pill_color = if ok { cx.theme().green } else { cx.theme().yellow };
                    let pill_label = if ok {
                        "Schema OK".to_string()
                    } else {
                        format!(
                            "{} schema mismatch{}",
                            report.issues.len(),
                            if report.issues.len() == 1 { "" } else { "es" }
                        )
                    };
                    this.child(
                        Button::new(format!("response-contract-pill-{tab_id}"))
                            .label(pill_label)
                            .ghost()
                            .small()
                            .text_color(pill_color)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(tab) =
                                    this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                                {
                                    tab.response_section = RequestResponseSection::Contract;
                                }
                                cx.notify();
                            })),
                    )
                })
                .child(response_status_chips(&parsed, cx.theme(), muted_bg, true));
            let response_header = h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(border)
                .bg(muted_bg)
                .child(response_tabs)
                .child(response_header_right);

            let response_content: AnyElement = if pending {
                panel_card(cx.theme())
                    .w_full()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .p_4()
                    .border_color(cx.theme().blue.opacity(0.5))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(assets::IconName::LoaderCircle)
                                    .small()
                                    .text_color(cx.theme().blue),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(ui_text(&ui_language, "Request in progress")),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted_foreground)
                            .text_center()
                            .child(ui_text(&ui_language, "Waiting for the server response. You can cancel this request here.")),
                    )
                    .child(
                        Button::new(format!("request-tab-cancel-body-{tab_id}"))
                            .label(ui_text(&ui_language, "Cancel Request"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_request_tab(tab_id, cx);
                                this.cancel_request(cx);
                            })),
                    )
                    .into_any_element()
            } else if result_text.is_empty() {
                panel_card(cx.theme())
                    .w_full()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .p_4()
                    .child(
                        Icon::new(assets::IconName::Globe)
                            .small()
                            .text_color(muted_foreground),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(ui_text(&ui_language, "No response yet")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted_foreground)
                            .text_center()
                            .child(ui_text(&ui_language, "Set values on the left, then press Send to call this endpoint.")),
                    )
                    .into_any_element()
            } else if failed {
                if canceled {
                    v_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            Alert::warning(
                                format!("request-tab-canceled-{tab_id}"),
                                result_text
                                    .strip_prefix("Request canceled: ")
                                    .unwrap_or(&result_text)
                                    .to_string(),
                            )
                            .title(ui_text(&ui_language, "Request canceled"))
                            .w_full(),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new(format!("request-tab-retry-canceled-{tab_id}"))
                                        .label(ui_text(&ui_language, "Retry"))
                                        .icon(assets::IconName::Send)
                                        .primary()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.send_request_tab(tab_id, window, cx);
                                        })),
                                ),
                        )
                        .into_any_element()
                } else {
                    let error_detail = result_text
                        .strip_prefix("Request failed: ")
                        .unwrap_or(&result_text)
                        .to_string();
                    v_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            Alert::error(format!("request-tab-failed-{tab_id}"), error_detail)
                                .title(ui_text(&ui_language, "Request failed"))
                                .w_full(),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new(format!("request-tab-retry-{tab_id}"))
                                        .label(ui_text(&ui_language, "Retry"))
                                        .icon(assets::IconName::Send)
                                        .primary()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.send_request_tab(tab_id, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new(format!("request-tab-edit-server-{tab_id}"))
                                        .label(ui_text(&ui_language, "Edit Base URL"))
                                        .icon(assets::IconName::Globe)
                                        .outline()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(tab) = this
                                                .request_tabs
                                                .iter_mut()
                                                .find(|tab| tab.id == tab_id)
                                            {
                                                tab.section = RequestSection::Vars;
                                            }
                                            cx.notify();
                                        })),
                                ),
                        )
                        .into_any_element()
                }
            } else {
                match response_section {
                    RequestResponseSection::Response => {
                        let save_body = body_text.clone();
                        let save_headers = headers_text.clone();
                        let search_response_input = response_input.clone();
                        let content = v_flex()
                            .w_full()
                            .flex_1()
                            .min_h_0()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w_full()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_3()
                                    .pt_2()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(muted_foreground)
                                                    .child(ui_text(&ui_language, "Response body")),
                                            )
                                            .child(
                                                Button::new(format!("response-pretty-{tab_id}"))
                                                    .label(ui_text(&ui_language, "Pretty"))
                                                    .ghost()
                                                    .small()
                                                    .selected(!response_raw_mode)
                                                    .aria_selected(!response_raw_mode)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Some(tab) = this
                                                            .request_tabs
                                                            .iter_mut()
                                                            .find(|tab| tab.id == tab_id)
                                                        {
                                                            tab.response_raw_mode = false;
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new(format!("response-raw-{tab_id}"))
                                                    .label(ui_text(&ui_language, "Raw"))
                                                    .ghost()
                                                    .small()
                                                    .selected(response_raw_mode)
                                                    .aria_selected(response_raw_mode)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Some(tab) = this
                                                            .request_tabs
                                                            .iter_mut()
                                                            .find(|tab| tab.id == tab_id)
                                                        {
                                                            tab.response_raw_mode = true;
                                                        }
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                Button::new(format!("response-search-{tab_id}"))
                                                    .icon(assets::IconName::Search)
                                                    .ghost()
                                                    .small()
                                                    .tooltip(ui_text(&ui_language, "Search response"))
                                                    .accessibility_label(ui_text(&ui_language, "Search response"))
                                                    .on_click(move |_, _, cx| {
                                                        search_response_input.update(cx, |state, cx| {
                                                            state.open_search(false, cx);
                                                        });
                                                    }),
                                            )
                                            .child(
                                                Button::new(format!("response-save-{tab_id}"))
                                                    .icon(assets::IconName::Save)
                                                    .label(ui_text(&ui_language, "Save"))
                                                    .ghost()
                                                    .small()
                                                    .tooltip(ui_text(&ui_language, "Save response to file"))
                                                    .accessibility_label(ui_text(&ui_language, "Save response to file"))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.save_response_to_file(
                                                            save_body.clone(),
                                                            save_headers.clone(),
                                                            cx,
                                                        );
                                                    })),
                                            )
                                            .child(response_copy_buttons(
                                                &format!("copy-request-response-{tab_id}"),
                                                &result_text,
                                                Some(&format!("copy-request-response-body-{tab_id}")),
                                                &body_text,
                                                &ui_language,
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .child(super::editor_pane::ThemedEditor::new(
                                        Editor::new(&response_input)
                                            .bordered(false)
                                            .readonly(true)
                                            .text_size(px(self.settings.editor_font_size as f32))
                                            .line_height(px(
                                                self.settings.editor_font_size as f32
                                                    * self.settings.editor_line_spacing_percent as f32
                                                    / 100.,
                                            ))
                                            .aria_label(ui_text(&ui_language, "Response body"))
                                            .size_full(),
                                        editor_preset,
                                        false,
                                        cx,
                                    )),
                            );
                        content.into_any_element()
                    }
                    RequestResponseSection::Headers => {
                        if header_pairs.is_empty() {
                            div()
                                .text_sm()
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "No response headers."))
                                .into_any_element()
                        } else {
                            v_flex()
                                .w_full()
                                .gap_0()
                                .children(header_pairs.iter().map(|(name, value)| {
                                    h_flex()
                                        .w_full()
                                        .items_start()
                                        .gap_3()
                                        .px_2()
                                        .py_2()
                                        .rounded(cx.theme().radius)
                                        .border_b_1()
                                        .border_color(border)
                                        .hover(|this| this.bg(cx.theme().list_hover))
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(210.))
                                                .font_family(mono_font.clone())
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(muted_foreground)
                                                .child(name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .font_family(mono_font.clone())
                                                .text_sm()
                                                .text_color(cx.theme().foreground)
                                                .child(value.clone()),
                                        )
                                }))
                                .into_any_element()
                        }
                    }
                    RequestResponseSection::Contract => {
                        match &tab_contract_report {
                            None => div()
                                .text_sm()
                                .text_color(muted_foreground)
                                .child("Contract validation was skipped (response truncated or unavailable).")
                                .into_any_element(),
                            Some(report) if report.issues.is_empty() => panel_card(cx.theme())
                                .w_full()
                                .gap_2()
                                .p_3()
                                .border_color(cx.theme().green.opacity(0.4))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Icon::new(assets::IconName::CircleCheck)
                                                .small()
                                                .text_color(cx.theme().green),
                                        )
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child("Response matches OpenAPI contract"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child(format!(
                                            "Matched status {} · media type {}",
                                            report
                                                .matched_status
                                                .as_deref()
                                                .unwrap_or("documented"),
                                            report
                                                .matched_content_type
                                                .as_deref()
                                                .unwrap_or("any")
                                        )),
                                )
                                .into_any_element(),
                            Some(report) => v_flex()
                                .w_full()
                                .gap_2()
                                .child(
                                    Alert::warning(
                                        format!("contract-issues-summary-{tab_id}"),
                                        format!(
                                            "Found {} OpenAPI contract mismatch{} against this operation's response schema.",
                                            report.issues.len(),
                                            if report.issues.len() == 1 { "" } else { "es" }
                                        ),
                                    )
                                    .w_full(),
                                )
                                .children(report.issues.iter().map(|issue| {
                                    h_flex()
                                        .w_full()
                                        .items_start()
                                        .gap_3()
                                        .px_2()
                                        .py_1p5()
                                        .rounded(cx.theme().radius)
                                        .border_b_1()
                                        .border_color(border)
                                        .child(
                                            div()
                                                .flex_none()
                                                .min_w(px(140.))
                                                .font_family(mono_font.clone())
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(cx.theme().yellow)
                                                .child(issue.path.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_sm()
                                                .child(issue.message.clone()),
                                        )
                                }))
                                .into_any_element(),
                        }
                    }
                    RequestResponseSection::Timeline => {
                        let duration = status_metrics
                            .iter()
                            .find(|metric| metric.ends_with("ms"))
                            .cloned()
                            .unwrap_or_default();
                        let size = status_metrics
                            .iter()
                            .find(|metric| {
                                metric.contains("byte") || metric.contains("at least")
                            })
                            .cloned()
                            .unwrap_or_default();
                        let entries = vec![
                            (
                                ui_text(&ui_language, "Started"),
                                ui_text(&ui_language, "Waiting for the server response…"),
                                cx.theme().blue,
                            ),
                            (
                                ui_text(&ui_language, "Completed"),
                                format!(
                                    "{} · {} · {}",
                                    status_label.clone().unwrap_or_default(),
                                    duration,
                                    size
                                ),
                                cx.theme().green,
                            ),
                        ];
                        v_flex()
                            .w_full()
                            .gap_3()
                            .children(entries.into_iter().map(|(label, detail, color)| {
                                h_flex()
                                    .w_full()
                                    .items_start()
                                    .gap_3()
                                    .child(
                                        div()
                                            .mt_1()
                                            .flex_none()
                                            .w(px(8.))
                                            .h(px(8.))
                                            .rounded_full()
                                            .bg(color),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(label),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(muted_foreground)
                                                    .child(detail),
                                            ),
                                    )
                            }))
                            .into_any_element()
                    }
                }
            };

            let endpoint_panel = self.render_endpoint_panel(document_id, operation_index, cx);

            let show_response_editor = !pending
                && !failed
                && !result_text.is_empty()
                && response_section == RequestResponseSection::Response;
            let response_body: AnyElement = if show_response_editor {
                // Let the read-only editor own the remaining pane height and
                // scroll internally; an outer scroll container would leave its
                // height indefinite and collapse it to a few lines.
                response_content
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .p_3()
                    .child(
                        v_flex()
                            .w_full()
                            .min_h_full()
                            .child(response_content),
                    )
                    .into_any_element()
            };
            let right_panel = v_flex()
                .w_full()
                .h_full()
                .min_h_0()
                .bg(background)
                .child(response_header)
                .child(response_body);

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
                            .title(ui_text(&ui_language, "Request needs attention"))
                            .w_full(),
                        ),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            h_resizable("request-tab-main")
                                .with_state(&self.request_main_state)
                                .child(
                                    resizable_panel()
                                        .size(px(280.))
                                        .size_range(px(210.)..px(420.))
                                        .child(endpoint_panel),
                                )
                                .child(
                                    resizable_panel()
                                        .size(px(440.))
                                        .size_range(px(300.)..px(640.))
                                        .child(left_panel),
                                )
                                .child(resizable_panel().child(right_panel)),
                        ),
                )
                .into_any_element()
        }

}
