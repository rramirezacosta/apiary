//! Request tab left pane: Params, Body, Headers, Auth (+ OAuth2), and Vars (+ Environments).

use super::super::*;
use super::RequestLeftPaneProps;

impl Workspace {
    pub(super) fn render_request_left_pane(
        &mut self,
        props: RequestLeftPaneProps,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RequestLeftPaneProps {
            tab_id,
            ui_language,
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
            grpc_stream_open,
            queued_grpc_messages,
            grpc_deadline_input,
        } = props;
        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_bg = cx.theme().muted;
        let muted_foreground = cx.theme().muted_foreground;
        let mono_font = cx.theme().mono_font_family.clone();

        let table_header = |label: String| {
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
                .child(table_header(ui_text(&ui_language, "Name")))
                .child(table_header(ui_text(&ui_language, "Value")))
                .child(table_header(ui_text(&ui_language, "Description")))
                .child(div().flex_none().w(px(28.)))
        };

        let left_content: AnyElement = match section {
            RequestSection::Params => {
                let mut content = v_flex().w_full().gap_3();
                let mut any_rows = false;
                for group in ["argument", "query", "path", "cookie"] {
                    let group_title = ui_text(
                        &ui_language,
                        match group {
                            "argument" => "Arguments",
                            "path" => "Path",
                            "cookie" => "Cookie",
                            _ => "Query",
                        },
                    );
                    let rows = param_views
                        .iter()
                        .filter(|row| row.location == group)
                        .cloned()
                        .collect::<Vec<_>>();
                    if rows.is_empty() {
                        continue;
                    }
                    any_rows = true;
                    let list_bases = if group == "argument" {
                        let mut bases: Vec<String> = Vec::new();
                        for row in &rows {
                            if let Some((base, index)) = row.name.rsplit_once('.')
                                && index.parse::<usize>().is_ok()
                                && !bases.iter().any(|candidate| candidate == base)
                            {
                                bases.push(base.to_string());
                            } else if row.is_list
                                && !bases.iter().any(|candidate| candidate == &row.name)
                            {
                                bases.push(row.name.clone());
                            }
                        }
                        bases
                    } else {
                        Vec::new()
                    };
                    content = content.child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().foreground)
                                    .child(format!("{group_title} · {}", rows.len())),
                            )
                            .child(make_group_table_header())
                            .children(rows.iter().map(|row| {
                                self.request_param_row_element(
                                    tab_id,
                                    row,
                                    workspace.clone(),
                                    cx.theme(),
                                )
                            }))
                            .children(list_bases.into_iter().map(|base| {
                                let add_workspace = workspace.clone();
                                let label = format!("{} {base}", ui_text(&ui_language, "Add item"));
                                h_flex().w_full().px_2().pt_1().child(
                                    Button::new(format!("request-param-add-item-{tab_id}-{base}"))
                                        .icon(assets::IconName::Plus)
                                        .label(label)
                                        .outline()
                                        .small()
                                        .on_click(move |_, window, cx| {
                                            add_workspace.update(cx, |this, cx| {
                                                this.add_request_param_item(
                                                    tab_id, &base, window, cx,
                                                )
                                            });
                                        }),
                                )
                            })),
                    );
                }
                if !any_rows {
                    content = content.child(pane_hint(
                            assets::IconName::SlidersHorizontal,
                            ui_text(&ui_language, "No parameters"),
                            ui_text(
                                &ui_language,
                                "This operation documents no parameters. Add one below to send it anyway.",
                            ),
                            cx.theme(),
                        ));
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
                if operation.request_body.is_none() && !allow_adhoc_body {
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
                        .child(
                            Button::new(format!("enable-adhoc-body-{tab_id}"))
                                .icon(assets::IconName::Plus)
                                .label(ui_text(&ui_language, "Add custom body"))
                                .outline()
                                .small()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(tab) =
                                        this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                                    {
                                        tab.allow_adhoc_body = true;
                                    }
                                    cx.notify();
                                })),
                        )
                        .into_any_element()
                } else {
                    let request_body = operation.request_body.clone().unwrap_or_default();
                    let body_required = request_body
                        .get("required")
                        .and_then(serde_json::Value::as_bool)
                        == Some(true);
                    let mut media_types = request_body_media_types(&operation);
                    for standard_ct in [
                        "application/json",
                        "multipart/form-data",
                        "application/x-www-form-urlencoded",
                        "text/plain",
                    ] {
                        if !media_types
                            .iter()
                            .any(|m| m.eq_ignore_ascii_case(standard_ct))
                        {
                            media_types.push(standard_ct.to_string());
                        }
                    }
                    let current_content_type = if !tab_content_type.trim().is_empty() {
                        tab_content_type.clone()
                    } else {
                        selected_request_content_type(&operation, &tab_content_type)
                    };
                    let is_multipart =
                        current_content_type.eq_ignore_ascii_case("multipart/form-data");
                    let is_urlencoded = current_content_type
                        .eq_ignore_ascii_case("application/x-www-form-urlencoded");
                    let menu_current = current_content_type.clone();
                    let menu_workspace = workspace.clone();
                    let content_selector =
                        Button::new(format!("request-tab-content-type-{tab_id}"))
                            .label(current_content_type.clone())
                            .outline()
                            .dropdown_caret(true)
                            .w_full()
                            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                                media_types.iter().fold(menu, |menu, media_type| {
                                    let item_workspace = menu_workspace.clone();
                                    let selected_type = media_type.clone();
                                    let checked = media_type.eq_ignore_ascii_case(&menu_current);
                                    menu.item(
                                        PopupMenuItem::new(media_type.clone())
                                            .checked(checked)
                                            .on_click(move |_, window, app| {
                                                item_workspace.update(app, |this, cx| {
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
                            );
                    if operation.grpc.is_none() {
                        content = content.child(div().w_full().px_3().child(content_selector));
                    }
                    if variables_input.is_some() {
                        let post_selected = graphql_method.eq_ignore_ascii_case("post");
                        let get_selected = graphql_method.eq_ignore_ascii_case("get");
                        let post_workspace = workspace.clone();
                        let get_workspace = workspace.clone();
                        let persisted_workspace = workspace.clone();
                        content = content.child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_1()
                                .px_3()
                                .child(pane_tab(
                                    format!("graphql-method-post-{tab_id}"),
                                    "POST".to_string(),
                                    post_selected,
                                    cx.theme(),
                                    move |_, cx| {
                                        post_workspace.update(cx, |this, cx| {
                                            this.set_graphql_method(tab_id, "POST", cx)
                                        });
                                    },
                                ))
                                .child(pane_tab(
                                    format!("graphql-method-get-{tab_id}"),
                                    "GET".to_string(),
                                    get_selected,
                                    cx.theme(),
                                    move |_, cx| {
                                        get_workspace.update(cx, |this, cx| {
                                            this.set_graphql_method(tab_id, "GET", cx)
                                        });
                                    },
                                ))
                                .child(pane_tab(
                                    format!("graphql-persisted-{tab_id}"),
                                    ui_text(&ui_language, "Persisted"),
                                    persisted_query,
                                    cx.theme(),
                                    move |_, cx| {
                                        persisted_workspace.update(cx, |this, cx| {
                                            this.set_persisted_query(
                                                tab_id,
                                                !persisted_query,
                                                cx,
                                            )
                                        });
                                    },
                                ))
                                .when_some(persisted_query_hash.clone(), |this, hash| {
                                    let short = hash
                                        .char_indices()
                                        .nth(12)
                                        .map(|(index, _)| &hash[..index])
                                        .unwrap_or(hash.as_str());
                                    this.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(format!("sha256:{short}…")),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child(ui_text(
                                            &ui_language,
                                            "GET moves the query, variables, operation name and extensions into the URL",
                                        )),
                                ),
                        );
                    }

                    if is_multipart || is_urlencoded {
                        let mut form_list = v_flex().w_full().gap_2().px_3().pb_3();
                        for (row_index, enabled, name_input, value_input, kind, file_path) in
                            &form_rows
                        {
                            let row_index = *row_index;
                            let enabled = *enabled;
                            let kind = *kind;
                            let cb_ws = workspace.clone();
                            let mut row_el = h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(
                                    Checkbox::new(format!("form-row-enabled-{tab_id}-{row_index}"))
                                        .checked(enabled)
                                        .on_click(move |checked, _, app| {
                                            cb_ws.update(app, |this, cx| {
                                                this.set_request_form_row_enabled(
                                                    tab_id, row_index, *checked, cx,
                                                );
                                            });
                                        }),
                                )
                                .child(Input::new(name_input).flex_1().min_w(px(100.)));

                            if is_multipart {
                                row_el = row_el.child(
                                    Button::new(format!("form-row-kind-{tab_id}-{row_index}"))
                                        .label(match kind {
                                            FormFieldKind::Text => "Text",
                                            FormFieldKind::File => "File",
                                        })
                                        .outline()
                                        .small()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_request_form_row_kind(
                                                tab_id, row_index, cx,
                                            );
                                        })),
                                );
                            }

                            if is_multipart && kind == FormFieldKind::File {
                                let file_label = file_path
                                    .as_ref()
                                    .and_then(|p| p.file_name())
                                    .and_then(|n| n.to_str())
                                    .map(str::to_string)
                                    .unwrap_or_else(|| ui_text(&ui_language, "Choose file…"));
                                row_el = row_el.child(
                                    Button::new(format!("form-row-pick-{tab_id}-{row_index}"))
                                        .icon(assets::IconName::FolderOpen)
                                        .label(file_label)
                                        .outline()
                                        .small()
                                        .flex_1()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.pick_request_form_file(tab_id, row_index, cx);
                                        })),
                                );
                            } else {
                                row_el =
                                    row_el.child(Input::new(value_input).flex_1().min_w(px(120.)));
                            }

                            row_el = row_el.child(
                                Button::new(format!("form-row-remove-{tab_id}-{row_index}"))
                                    .icon(assets::IconName::X)
                                    .ghost()
                                    .small()
                                    .tooltip(ui_text(&ui_language, "Remove field"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_request_form_row(tab_id, row_index, cx);
                                    })),
                            );
                            form_list = form_list.child(row_el);
                        }
                        form_list = form_list.child(
                            h_flex().pt_1().child(
                                Button::new(format!("form-row-add-{tab_id}"))
                                    .icon(assets::IconName::Plus)
                                    .label(ui_text(&ui_language, "Add field"))
                                    .outline()
                                    .small()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.add_request_form_row(tab_id, window, cx);
                                    })),
                            ),
                        );
                        content = content.child(form_list);
                    } else {
                        content = content.child(
                            div().w_full().flex_1().min_h_0().child(
                                super::super::editor_pane::ThemedEditor::new(
                                    Editor::new(&body_input)
                                        .bordered(false)
                                        .text_size(px(self.settings.editor_font_size as f32))
                                        .line_height(px(self.settings.editor_font_size as f32
                                            * self.settings.editor_line_spacing_percent as f32
                                            / 100.))
                                        .aria_label(ui_text(&ui_language, "Request body editor"))
                                        .size_full(),
                                    editor_preset,
                                    false,
                                    cx,
                                ),
                            ),
                        );
                    }
                    if let Some(variables_input) = &variables_input {
                        content = content.child(
                            v_flex()
                                .w_full()
                                .flex_1()
                                .min_h_0()
                                .border_t_1()
                                .border_color(border)
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap_2()
                                        .px_3()
                                        .py_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(muted_foreground)
                                                .child(ui_text(&ui_language, "Variables")),
                                        ),
                                )
                                .child(
                                    div().w_full().flex_1().min_h_0().child(
                                        super::super::editor_pane::ThemedEditor::new(
                                            Editor::new(variables_input)
                                                .bordered(false)
                                                .text_size(
                                                    px(self.settings.editor_font_size as f32),
                                                )
                                                .line_height(px(self.settings.editor_font_size
                                                    as f32
                                                    * self.settings.editor_line_spacing_percent
                                                        as f32
                                                    / 100.))
                                                .aria_label(ui_text(
                                                    &ui_language,
                                                    "GraphQL variables editor",
                                                ))
                                                .size_full(),
                                            editor_preset,
                                            false,
                                            cx,
                                        ),
                                    ),
                                ),
                        );
                    }
                    if variables_input.is_some() {
                        let mut uploads = v_flex().w_full().gap_1().px_3().pb_2().child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_foreground)
                                .child(ui_text(&ui_language, "File uploads")),
                        );
                        for (row_index, _enabled, name_input, _value_input, kind, file_path) in
                            &form_rows
                        {
                            if !matches!(kind, FormFieldKind::File) {
                                continue;
                            }
                            let row_index = *row_index;
                            let file_label = file_path
                                .as_ref()
                                .and_then(|path| path.file_name())
                                .and_then(|name| name.to_str())
                                .map(str::to_string)
                                .unwrap_or_else(|| ui_text(&ui_language, "Choose file…"));
                            uploads = uploads.child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_1()
                                    .child(Input::new(name_input).flex_1().min_w(px(120.)))
                                    .child(
                                        Button::new(format!("upload-file-{tab_id}-{row_index}"))
                                            .icon(assets::IconName::FolderOpen)
                                            .label(file_label)
                                            .outline()
                                            .small()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.pick_request_form_file(tab_id, row_index, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new(format!("upload-remove-{tab_id}-{row_index}"))
                                            .icon(assets::IconName::X)
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.remove_request_form_row(tab_id, row_index, cx);
                                            })),
                                    ),
                            );
                        }
                        uploads = uploads.child(
                            Button::new(format!("upload-add-{tab_id}"))
                                .icon(assets::IconName::Plus)
                                .label(ui_text(&ui_language, "Add file upload"))
                                .outline()
                                .small()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.add_request_upload_row(tab_id, window, cx);
                                })),
                        );
                        content = content.child(uploads);
                    }
                    if let Some(deadline_input) = &grpc_deadline_input {
                        content = content.child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .py_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child(ui_text(&ui_language, "Deadline (seconds)")),
                                )
                                .child(div().w(px(110.)).child(Input::new(deadline_input).small())),
                        );
                    }
                    if grpc_client_streaming {
                        let mut queue = v_flex().w_full().gap_1().px_3().pb_2().child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(section_label_owned(
                                    ui_text(&ui_language, "Message queue"),
                                    muted_foreground,
                                ))
                                .child(
                                    Button::new(format!("grpc-queue-add-{tab_id}"))
                                        .icon(assets::IconName::Plus)
                                        .label(ui_text(&ui_language, "Queue message"))
                                        .outline()
                                        .small()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.queue_grpc_message(tab_id, cx);
                                        })),
                                )
                                .when(!queued_grpc_messages.is_empty(), |this| {
                                    this.child(
                                        Button::new(format!("grpc-queue-send-{tab_id}"))
                                            .icon(assets::IconName::Send)
                                            .label(ui_text(&ui_language, "Send queued"))
                                            .small()
                                            .disabled(!grpc_stream_open)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_queued_grpc_messages(tab_id, cx);
                                            })),
                                    )
                                }),
                        );
                        for (index, message) in queued_grpc_messages.iter().enumerate() {
                            let preview = message.split_whitespace().collect::<Vec<_>>().join(" ");
                            queue = queue.child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(border)
                                    .px_2()
                                    .py_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(mono_font.clone())
                                            .text_xs()
                                            .child(preview),
                                    )
                                    .child(
                                        Button::new(format!("grpc-queue-remove-{tab_id}-{index}"))
                                            .icon(assets::IconName::X)
                                            .ghost()
                                            .small()
                                            .tooltip(ui_text(&ui_language, "Remove queued message"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.remove_queued_grpc_message(tab_id, index, cx);
                                            })),
                                    ),
                            );
                        }
                        content = content.child(queue);
                    }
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
                        .text_color(cx.theme().foreground)
                        .child(ui_text(&ui_language, "Documented headers")),
                );
                if documented.is_empty() {
                    content = content.child(pane_hint_row(
                        assets::IconName::SlidersHorizontal,
                        ui_text(&ui_language, "No documented headers."),
                        cx.theme(),
                    ));
                } else {
                    content =
                        content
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
                        .text_color(cx.theme().foreground)
                        .child(ui_text(&ui_language, "Custom headers")),
                );
                if header_rows.is_empty() {
                    content = content.child(pane_hint_row(
                        assets::IconName::List,
                        ui_text(&ui_language, "No custom headers yet. Add one below."),
                        cx.theme(),
                    ));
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
                            .when(self.settings.compact_rows, |this| this.py_0p5())
                            .when(!self.settings.compact_rows, |this| this.py_1())
                            .border_b_1()
                            .border_color(border)
                            .child(
                                div().flex_none().w(px(28.)).child(
                                    Checkbox::new(format!(
                                        "request-header-enabled-{tab_id}-{row_index}"
                                    ))
                                    .small()
                                    .checked(enabled)
                                    .accessibility_label(ui_text(&ui_language, "Include header"))
                                    .on_click(
                                        move |checked, _, cx| {
                                            checkbox_workspace.update(cx, |this, cx| {
                                                this.set_request_header_enabled(
                                                    tab_id, row_index, *checked, cx,
                                                );
                                            });
                                        },
                                    ),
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
                                    .accessibility_label(ui_text(&ui_language, "Remove header"))
                                    .tooltip(ui_text(&ui_language, "Remove header"))
                                    .on_click(
                                        move |_, _, cx| {
                                            remove_workspace.update(cx, |this, cx| {
                                                this.remove_request_header(tab_id, row_index, cx);
                                            });
                                        },
                                    ),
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
                    .map(|mode| (*mode, ui_text(&ui_language, auth_mode_label(mode))))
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
                        auth_options
                            .clone()
                            .into_iter()
                            .fold(menu, |menu, (mode, label)| {
                                let item_workspace = menu_workspace.clone();
                                let selected_mode = mode.to_string();
                                let checked = mode == menu_current.as_str();
                                menu.item(PopupMenuItem::new(label).checked(checked).on_click(
                                    move |_, window, app| {
                                        item_workspace.update(app, |this, cx| {
                                            this.set_request_tab_auth_mode(
                                                tab_id,
                                                &selected_mode,
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                ))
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
                    .child(div().text_xs().text_color(muted_foreground).child(ui_text(
                        &ui_language,
                        if current_auth_mode == "none" {
                            "No credentials will be sent with this request."
                        } else {
                            "Credentials stay only in memory and are excluded from request history."
                        },
                    )))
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
            RequestSection::Cookies => {
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let cookies = self.cookie_jar.all_cookies(now_secs);
                let default_domain = url::Url::parse(&effective_server)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_default();
                let new_cookie_domain = self.new_cookie_domain_input.clone();
                let new_cookie_name = self.new_cookie_name_input.clone();
                let new_cookie_value = self.new_cookie_value_input.clone();
                let add_domain = default_domain.clone();

                let mut content = v_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(section_label_owned(
                                    ui_text(&ui_language, "Session Cookie Jar"),
                                    muted_foreground,
                                ))
                                .when(!cookies.is_empty(), |row| {
                                    row.child(
                                        Button::new(format!("clear-cookies-{tab_id}"))
                                            .label(ui_text(&ui_language, "Clear all"))
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.clear_cookies(cx);
                                            })),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(ui_text(
                                    &ui_language,
                                    "Set-Cookie headers from responses are captured here automatically and sent on matching requests.",
                                )),
                        );

                if cookies.is_empty() {
                    content = content.child(pane_hint(
                            assets::IconName::Cookie,
                            ui_text(&ui_language, "No cookies stored yet."),
                            ui_text(
                                &ui_language,
                                "Set-Cookie headers from responses are captured here automatically. You can also add one below.",
                            ),
                            cx.theme(),
                        ));
                } else {
                    for (idx, cookie) in cookies.iter().enumerate() {
                        let del_domain = cookie.domain.clone();
                        let del_path = cookie.path.clone();
                        let del_name = cookie.name.clone();
                        content = content.child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .p_2()
                                .rounded_md()
                                .border_1()
                                .border_color(border)
                                .bg(muted_bg.opacity(0.4))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(mono_font.clone())
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(cookie.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(mono_font.clone())
                                                        .text_color(muted_foreground)
                                                        .child(format!(
                                                            "{} {}",
                                                            cookie.domain, cookie.path
                                                        )),
                                                )
                                                .when(cookie.secure, |row| {
                                                    row.child(
                                                        div()
                                                            .px_1()
                                                            .rounded_sm()
                                                            .bg(cx.theme().green.opacity(0.15))
                                                            .text_xs()
                                                            .text_color(cx.theme().green)
                                                            .child("Secure"),
                                                    )
                                                })
                                                .when(cookie.http_only, |row| {
                                                    row.child(
                                                        div()
                                                            .px_1()
                                                            .rounded_sm()
                                                            .bg(cx.theme().blue.opacity(0.15))
                                                            .text_xs()
                                                            .text_color(cx.theme().blue)
                                                            .child("HttpOnly"),
                                                    )
                                                }),
                                        )
                                        .child(
                                            Button::new(format!("remove-cookie-{tab_id}-{idx}"))
                                                .icon(assets::IconName::X)
                                                .ghost()
                                                .small()
                                                .tooltip(ui_text(&ui_language, "Delete cookie"))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.remove_cookie(
                                                        &del_domain,
                                                        &del_path,
                                                        &del_name,
                                                        cx,
                                                    );
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(mono_font.clone())
                                        .text_color(muted_foreground)
                                        .child(cookie.value.clone()),
                                ),
                        );
                    }
                }

                content = content.child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .pt_2()
                        .border_t_1()
                        .border_color(border)
                        .child(section_label_owned(
                            ui_text(&ui_language, "Add cookie"),
                            muted_foreground,
                        ))
                        .child(Input::new(&new_cookie_domain).w_full())
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Input::new(&new_cookie_name).flex_1())
                                .child(Input::new(&new_cookie_value).flex_1()),
                        )
                        .child(
                            h_flex().child(
                                Button::new(format!("add-cookie-btn-{tab_id}"))
                                    .icon(assets::IconName::Plus)
                                    .label(ui_text(&ui_language, "Add cookie"))
                                    .outline()
                                    .small()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.add_manual_cookie(&add_domain, window, cx);
                                    })),
                            ),
                        ),
                );
                content.into_any_element()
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
                                chips = chips.child(selectable_chip(
                                    format!("server-var-opt-{tab_id}-{var_idx}-{opt_idx}"),
                                    opt.clone(),
                                    selected,
                                    cx.theme(),
                                    move |window, cx| {
                                        target_input.update(cx, |state, cx| {
                                            state.set_value(opt_val.clone(), window, cx);
                                        });
                                    },
                                ));
                            }
                            var_box = var_box.child(chips);
                        }
                        content = content.child(var_box);
                    }
                }

                // Named Environments (`{{var}}`)
                let can_delete_env = env_names.len() > 1;
                let mut env_selector_row = h_flex().w_full().flex_wrap().items_center().gap_1();
                for env_name in env_names {
                    let is_active = env_name == active_env_name;
                    let name_for_click = env_name.clone();
                    let env_ws = workspace.clone();
                    env_selector_row = env_selector_row.child(selectable_chip(
                        format!("env-select-{tab_id}-{env_name}"),
                        env_name,
                        is_active,
                        cx.theme(),
                        move |_, cx| {
                            env_ws.update(cx, |this, cx| {
                                this.set_active_environment(name_for_click.clone(), cx);
                            });
                        },
                    ));
                }
                if can_delete_env && !active_env_name.is_empty() {
                    let del_name = active_env_name.clone();
                    env_selector_row = env_selector_row.child(
                        Button::new(format!("env-delete-active-{tab_id}"))
                            .icon(assets::IconName::Trash)
                            .ghost()
                            .small()
                            .tooltip(ui_text(&ui_language, "Delete active environment"))
                            .accessibility_label(ui_text(&ui_language, "Delete active environment"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_environment(&del_name, cx);
                            })),
                    );
                }
                let new_env_input = self.new_env_name_input.clone();
                let create_env_row = h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&new_env_input)
                                .small()
                                .aria_label(ui_text(&ui_language, "New environment"))
                                .w_full(),
                        ),
                    )
                    .child(
                        Button::new(format!("env-create-{tab_id}"))
                            .icon(assets::IconName::Plus)
                            .label(ui_text(&ui_language, "Add env"))
                            .outline()
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.create_environment(window, cx);
                            })),
                    );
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
                    .child(env_selector_row)
                    .child(create_env_row);
                if active_vars.is_empty() {
                    env_card = env_card.child(pane_hint_row(
                            assets::IconName::Key,
                            ui_text_with(
                                &ui_language,
                                "No variables in {env}. Reference them as {{name}} in URLs, params, headers, or body.",
                                &[("{env}", &active_env_name)],
                            ),
                            cx.theme(),
                        ));
                } else {
                    for (v_idx, (k, v)) in active_vars.iter().enumerate() {
                        let remove_key = k.clone();
                        let lower_k = k.to_ascii_lowercase();
                        let is_secret = lower_k.contains("secret")
                            || lower_k.contains("token")
                            || lower_k.contains("password")
                            || lower_k.contains("key")
                            || lower_k.contains("auth");
                        let display_val = if is_secret && !v.is_empty() {
                            "••••••••".to_string()
                        } else {
                            v.clone()
                        };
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
                                        .child(display_val),
                                )
                                .child(
                                    Button::new(format!("env-var-del-{tab_id}-{v_idx}"))
                                        .icon(assets::IconName::Trash)
                                        .ghost()
                                        .small()
                                        .accessibility_label(ui_text(
                                            &ui_language,
                                            "Remove variable",
                                        ))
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
                                    .aria_label(ui_text(&ui_language, "Variable name"))
                                    .w_full(),
                            ),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&env_val_input)
                                    .small()
                                    .aria_label(ui_text(&ui_language, "Variable value"))
                                    .w_full(),
                            ),
                        )
                        .child(
                            Button::new(format!("env-var-add-{tab_id}"))
                                .icon(assets::IconName::Plus)
                                .outline()
                                .small()
                                .accessibility_label(ui_text(&ui_language, "Add variable"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_env_variable(window, cx);
                                })),
                        ),
                );
                content = content.child(env_card);
                let mut server_entries: Vec<(String, String)> = Vec::new();
                for info in operation
                    .server_infos
                    .iter()
                    .chain(api_info.iter().flat_map(|info| info.server_infos.iter()))
                {
                    if !server_entries.iter().any(|(url, _)| *url == info.url) {
                        server_entries.push((info.url.clone(), info.description.clone()));
                    }
                }
                if server_entries.is_empty() {
                    for server in servers {
                        server_entries.push((server, String::new()));
                    }
                }
                if !server_entries.is_empty() {
                    content = content.child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_foreground)
                            .child(ui_text(&ui_language, "Documented servers")),
                    );
                    for (server_index, (server, description)) in
                        server_entries.into_iter().enumerate()
                    {
                        let server_value = server.clone();
                        let server_ws = workspace.clone();
                        content = content.child(
                            clickable_row(
                                format!("request-tab-server-{tab_id}-{server_index}"),
                                server.clone(),
                                cx.theme(),
                                Some(muted_bg),
                                move |window, cx| {
                                    server_ws.update(cx, |this, cx| {
                                        if let Some(tab) = this
                                            .request_tabs
                                            .iter_mut()
                                            .find(|tab| tab.id == tab_id)
                                        {
                                            let input = tab.server_input.clone();
                                            input.update(cx, |state, cx| {
                                                state.set_value(server_value.clone(), window, cx);
                                            });
                                        }
                                        this.request_validation_message.clear();
                                        cx.notify();
                                    });
                                },
                            )
                            .w_full()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(cx.theme().radius)
                            .child(
                                Icon::new(assets::IconName::Server)
                                    .flex_none()
                                    .xsmall()
                                    .text_color(muted_foreground),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_family(mono_font.clone())
                                            .text_sm()
                                            .child(server),
                                    )
                                    .when(!description.trim().is_empty(), |this| {
                                        this.child(
                                            div()
                                                .truncate()
                                                .text_xs()
                                                .text_color(muted_foreground)
                                                .child(description),
                                        )
                                    }),
                            )
                            .into_any_element(),
                        );
                    }
                }
                content.into_any_element()
            }
        };

        let param_count = param_views
            .iter()
            .filter(|row| row.location != "header")
            .count();
        let documented_header_count = param_views
            .iter()
            .filter(|row| row.location == "header")
            .count();
        let has_body = !body_input.read(cx).value().trim().is_empty();
        let has_auth = tab_auth_mode != "none" && !tab_auth_mode.is_empty();
        let active_env_tag = self.settings.active_environment.clone();
        let mut left_tabs = h_flex()
            .w_full()
            .items_end()
            .gap_1()
            .px_3()
            .pt_1p5()
            .border_b_1()
            .border_color(border)
            .bg(muted_bg);
        let is_grpc = operation.grpc.is_some();
        for (tab_section, label) in [
            (
                RequestSection::Params,
                format!("{} {param_count}", ui_text(&ui_language, "Params")),
            ),
            (
                RequestSection::Body,
                if has_body {
                    format!("{} •", ui_text(&ui_language, "Body"))
                } else {
                    ui_text(&ui_language, "Body")
                },
            ),
            (
                RequestSection::Headers,
                format!(
                    "{} {}",
                    ui_text(&ui_language, "Headers"),
                    documented_header_count + header_rows.len()
                ),
            ),
            (
                RequestSection::Auth,
                if has_auth {
                    format!("{} •", ui_text(&ui_language, "Auth"))
                } else {
                    ui_text(&ui_language, "Auth")
                },
            ),
            (RequestSection::Cookies, {
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let count = self.cookie_jar.len(now_secs);
                if count > 0 {
                    format!("{} {count}", ui_text(&ui_language, "Cookies"))
                } else {
                    ui_text(&ui_language, "Cookies")
                }
            }),
            (
                RequestSection::Vars,
                if active_env_tag.is_empty() {
                    ui_text(&ui_language, "Vars")
                } else {
                    format!("{} ({active_env_tag})", ui_text(&ui_language, "Vars"))
                },
            ),
        ]
        .into_iter()
        .filter(|(tab_section, _)| {
            // HTTP request parts have no gRPC equivalent; keep body, metadata and auth.
            !is_grpc
                || matches!(
                    tab_section,
                    RequestSection::Body | RequestSection::Headers | RequestSection::Auth
                )
        }) {
            let selected_section = section == tab_section;
            let tab_ws = workspace.clone();
            left_tabs = left_tabs.child(pane_tab(
                format!("request-section-{tab_id}-{tab_section:?}"),
                label,
                selected_section,
                cx.theme(),
                move |_, cx| {
                    tab_ws.update(cx, |this, cx| {
                        if let Some(tab) = this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                        {
                            tab.section = tab_section;
                        }
                        this.request_validation_message.clear();
                        cx.notify();
                    });
                },
            ));
        }
        let is_form_body = tab_content_type.eq_ignore_ascii_case("multipart/form-data")
            || tab_content_type.eq_ignore_ascii_case("application/x-www-form-urlencoded");
        let show_body_editor = section == RequestSection::Body
            && (operation.request_body.is_some() || allow_adhoc_body)
            && !is_form_body;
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

        left_panel.into_any_element()
    }
}
