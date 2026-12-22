//! Operation detail card: summary, parameters, request body, responses, and actions.

use super::super::*;
use gpui_kit::component::tooltip::Tooltip;

impl Workspace {
        pub(crate) fn render_operation_card(
            &mut self,
            document_id: u64,
            index: usize,
            operation: &Operation,
            api_info: Option<&ApiInfo>,
            cx: &mut Context<Self>,
        ) -> AnyElement {
            let (expanded, selected, try_it_open) = self
                .documents
                .iter()
                .find(|document| document.id == document_id)
                .map(|document| {
                    (
                        document.expanded_operations.contains(&index),
                        document.selected_operation == index,
                        document.try_it_open,
                    )
                })
                .unwrap_or((false, false, false));
            let ui_language = self.settings.ui_language.clone();
            let border = cx.theme().border;
            let background = cx.theme().background;
            let muted = cx.theme().muted;
            let muted_foreground = cx.theme().muted_foreground;
            let mono_font = cx.theme().mono_font_family.clone();
            let method_color = method_color(&operation.method, cx.theme());
            let operation_hovered = self.hovered_operation == Some((document_id, index));
            let header_workspace = cx.entity();
            let request_pending = self.active_request.is_some()
                && self.active_request_document == Some(document_id)
                && self.active_request_operation == Some(index);
            let request_result_visible = self.request_result_document == Some(document_id)
                && self.request_result_operation == Some(index);
            // Reflected documents have no editor source to jump to.
            let can_jump = self
                .documents
                .iter()
                .find(|document| document.id == document_id)
                .map(|document| !document.reflected)
                .unwrap_or(false);

            let method_badge = method_badge(&operation.method, cx.theme())
                .min_w(px(58.))
                .px_2()
                .py_1();

            let header_activation = header_workspace.clone();
            let header = clickable_row(
                format!("operation-header-{document_id}-{index}"),
                format!("{} {}", operation.method, operation.path),
                cx.theme(),
                Some(cx.theme().list_hover),
                move |_window, cx| {
                    let _ = header_activation.update(cx, |this, cx| {
                        this.toggle_operation(document_id, index, cx);
                    });
                },
            )
            .aria_expanded(expanded)
            .w_full()
            .items_start()
            .gap_3()
            .px_3()
            .when(self.settings.compact_rows, |this| this.py_2())
            .when(!self.settings.compact_rows, |this| this.py_2p5())
            .bg(if expanded || selected { muted } else { background })
            .on_hover(move |hovered, _, app| {
                    let _ = header_workspace.update(app, |this, cx| {
                        this.hovered_operation = if *hovered {
                            Some((document_id, index))
                        } else if this.hovered_operation == Some((document_id, index)) {
                            None
                        } else {
                            this.hovered_operation
                        };
                        cx.notify();
                    });
                })
                .child(method_badge)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child({
                            let path_tooltip = operation.path.clone();
                            div()
                                .id(format!("operation-path-{document_id}-{index}"))
                                .font_family(mono_font.clone())
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .tooltip(move |window, cx| {
                                    Tooltip::new(path_tooltip.clone()).build(window, cx)
                                })
                                .child(operation.path.clone())
                        })
                        .when(!operation.summary.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(muted_foreground)
                                    .truncate()
                                    .child(operation.summary.clone()),
                            )
                        }),
                )
                .when(selected, |this| {
                    this.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(method_color.opacity(opacity::BADGE_FILL))
                            .text_color(method_color)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child(ui_text(&self.settings.ui_language, "SELECTED")),
                    )
                })
                .when(operation.is_webhook, |this| {
                    this.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(cx.theme().blue.opacity(opacity::BADGE_FILL))
                            .text_color(cx.theme().blue)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child("WEBHOOK"),
                    )
                })
                .when(!operation.callbacks.is_empty(), |this| {
                    this.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(cx.theme().muted)
                            .text_color(muted_foreground)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!(
                                "{} callback{}",
                                operation.callbacks.len(),
                                if operation.callbacks.len() == 1 { "" } else { "s" }
                            )),
                    )
                })
                .when_some(operation.grpc.as_ref(), |this, grpc| {
                    this.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(cx.theme().magenta.opacity(opacity::BADGE_FILL))
                            .text_color(cx.theme().magenta)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child(grpc.streaming_label.to_ascii_uppercase()),
                    )
                })
                .when(operation.deprecated, |this| {
                    this.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(cx.theme().yellow.opacity(opacity::BADGE_FILL))
                            .text_color(cx.theme().yellow)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child(ui_text(&self.settings.ui_language, "DEPRECATED")),
                    )
                })
                .when(operation.secured, |this| {
                    let secured_tip = ui_text(
                        &self.settings.ui_language,
                        "Secured — authentication required",
                    );
                    this.child(
                        div()
                            .id(format!("operation-secured-{document_id}-{index}"))
                            .flex_none()
                            .px_1()
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(secured_tip.clone())
                                    .build(window, cx)
                            })
                            .child(
                                Icon::new(assets::IconName::Lock)
                                    .xsmall()
                                    .text_color(muted_foreground),
                            ),
                    )
                })
                .when(!expanded, |this| {
                    let jump_method = operation.method.clone();
                    let jump_path = operation.path.clone();
                    this.child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap_0p5()
                            .opacity(if operation_hovered || selected { 1.0 } else { 0.45 })
                            .when(can_jump, |this| {
                                this.child(
                                    Button::new(format!("jump-source-header-{document_id}-{index}"))
                                        .icon(assets::IconName::FileCode)
                                        .ghost()
                                        .small()
                                        .tooltip(ui_text(&self.settings.ui_language, "Jump to source"))
                                        .accessibility_label(ui_text(&self.settings.ui_language, "Jump to source"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.jump_to_operation_source(
                                                document_id,
                                                &jump_method,
                                                &jump_path,
                                                window,
                                                cx,
                                            );
                                        })),
                                )
                            })
                            .child(
                                Button::new(format!("try-it-header-{document_id}-{index}"))
                                    .icon(assets::IconName::Play)
                                    .ghost()
                                    .small()
                                    .tooltip(ui_text(&self.settings.ui_language, "Try it out"))
                                    .accessibility_label(ui_text(&self.settings.ui_language, "Try it out"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_request_tab(document_id, index, window, cx)
                                    })),
                            ),
                    )
                })
                .child(
                    Icon::new(if expanded {
                        assets::IconName::ChevronDown
                    } else {
                        assets::IconName::ChevronRight
                    })
                    .small()
                    .text_color(muted_foreground),
                );

            let mut details = v_flex().gap_3().p_4().bg(background);
            if expanded && request_pending && (!selected || !try_it_open) {
                details = details.child(
                    v_flex()
                        .gap_2()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(cx.theme().blue)
                        .p_3()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(ui_text(&self.settings.ui_language, "Request in progress")))
                        .child(div().text_sm().text_color(muted_foreground).child(ui_text(&self.settings.ui_language, "Waiting for the server response. You can cancel this request here.")))
                        .child(Button::new(format!("cancel-request-{document_id}-{index}"))
                            .label(ui_text(&self.settings.ui_language, "Cancel Request"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_request(cx)))),
                );
            }
            if !operation.description.is_empty() {
                details = details.child(
                    div()
                        .w_full()
                        .text_sm()
                        .child(TextView::markdown(
                            format!("operation-description-{index}"),
                            operation.description.clone(),
                        )),
                );
            }
            if !operation.operation_id.is_empty() {
                details = details.child(
                    div()
                        .font_family(mono_font.clone())
                        .text_sm()
                        .text_color(muted_foreground)
                        .child(format!("{} · {}", ui_text(&self.settings.ui_language, "Operation ID"), operation.operation_id)),
                );
            }
            if let Some(grpc) = operation.grpc.as_ref() {
                details = details.child(
                    div()
                        .font_family(mono_font.clone())
                        .text_sm()
                        .text_color(muted_foreground)
                        .child(format!(
                            "{} → {} · {}",
                            grpc.input_type, grpc.output_type, grpc.streaming_label
                        )),
                );
            }
            if let Some(external_docs) = operation.external_docs.clone() {
                details = details.child(
                    Button::new(format!("operation-external-docs-{index}"))
                        .icon(assets::IconName::ExternalLink)
                        .label(ui_text(&self.settings.ui_language, "External docs"))
                        .ghost()
                        .small()
                        .on_click(move |_, _, cx| cx.open_url(&external_docs)),
                );
            }
            let jump_method = operation.method.clone();
            let jump_path = operation.path.clone();
            let copy_path_value = operation.path.clone();
            details = details.child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(section_label_owned(ui_text(&self.settings.ui_language, "Parameters"), cx.theme().foreground))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Clipboard::new(format!("copy-op-path-{document_id}-{index}"))
                                    .label(ui_text(&self.settings.ui_language, "Copy path"))
                                    .value(copy_path_value),
                            )
                            .when(can_jump, |this| {
                                this.child(
                                    Button::new(format!("jump-op-source-{document_id}-{index}"))
                                        .icon(assets::IconName::FileCode)
                                        .label(ui_text(&self.settings.ui_language, "Source"))
                                        .ghost()
                                        .small()
                                        .tooltip(ui_text(&self.settings.ui_language, "Jump to source"))
                                        .accessibility_label(ui_text(&self.settings.ui_language, "Jump to source"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.jump_to_operation_source(
                                                document_id,
                                                &jump_method,
                                                &jump_path,
                                                window,
                                                cx,
                                            );
                                        })),
                                )
                            })
                            .child(
                                Button::new(format!("try-it-{index}"))
                                    .label(ui_text(&self.settings.ui_language, "Try it out"))
                                    .icon(assets::IconName::Play)
                                    .accessibility_label(ui_text(&self.settings.ui_language, "Try it out"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_request_tab(document_id, index, window, cx)
                                    })),
                            ),
                    ),
            );
            if operation.parameters.is_empty() {
                details = details.child(
                    div()
                        .text_sm()
                        .text_color(muted_foreground)
                        .child(ui_text(&self.settings.ui_language, "No parameters")),
                );
            } else {
                for parameter in &operation.parameters {
                    details = details.child(parameter_row(parameter, &ui_language, cx.theme()));
                }
            }

            let schemas = api_info.map(|info| info.schemas.as_slice()).unwrap_or_default();
            if let Some(request_body) = operation.request_body.as_ref() {
                let required = request_body.get("required").and_then(serde_json::Value::as_bool)
                    == Some(true);
                let media_types = request_body_media_types(operation);
                let selected_media_type =
                    selected_request_content_type(operation, &self.selected_content_type);
                let current_content_type = selected_media_type.clone();
                let workspace = cx.entity();
                let empty_media_label = ui_text(&ui_language, "No media types declared");
                let content_type_selector = Button::new(format!(
                    "request-body-content-type-{document_id}-{index}"
                ))
                .label(selected_media_type.clone())
                .outline()
                .dropdown_caret(true)
                .w_full()
                .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                    if media_types.is_empty() {
                        menu.item(PopupMenuItem::new(empty_media_label.clone()).disabled(true))
                    } else {
                        media_types.iter().fold(menu, |menu, media_type| {
                            let workspace = workspace.clone();
                            let selected_type = media_type.clone();
                            menu.item(
                                PopupMenuItem::new(media_type.clone())
                                    .checked(media_type == &current_content_type)
                                    .on_click(move |_, window, app| {
                                        let _ = workspace.update(app, |this, cx| {
                                            this.select_request_content_type(
                                                document_id,
                                                index,
                                                selected_type.clone(),
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                        })
                    }
                });
                let mut section = v_flex()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap_2()
                                    .child(section_label_owned(ui_text(&self.settings.ui_language, "Request body"), cx.theme().foreground))
                                    .when(required, |this| {
                                        this.child(required_badge(
                                            cx.theme(),
                                            &self.settings.ui_language,
                                        ))
                                    }),
                            )
                            .child(div().flex_1().min_w_0().child(content_type_selector)),
                    );
                if let Some(description) = request_body
                    .get("description")
                    .and_then(serde_json::Value::as_str)
                    && !description.is_empty()
                {
                    section = section.child(
                        div()
                            .text_sm()
                            .text_color(muted_foreground)
                            .child(description.to_string()),
                    );
                }
                if let Some(media) = request_body
                    .get("content")
                    .and_then(serde_json::Value::as_object)
                    .and_then(|content| content.get(&selected_media_type))
                {
                    let schema = media.get("schema");
                    if let Some(examples) = media
                        .get("examples")
                        .and_then(serde_json::Value::as_object)
                        .filter(|examples| !examples.is_empty())
                    {
                        for (name, example) in examples {
                            if let Some(value) = example.get("value") {
                                section = section.child(
                                    div()
                                        .text_sm()
                                        .text_color(muted_foreground)
                                        .child(format!(
                                            "{} · {name}",
                                            ui_text(&ui_language, "Example")
                                        )),
                                );
                                section = section.child(example_code_block(
                                    api::format_example_for_media_type(
                                        &selected_media_type,
                                        value,
                                        schema,
                                    ),
                                    &selected_media_type,
                                    cx.theme(),
                                    format!("copy-request-example-{document_id}-{index}-{name}"),
                                    &ui_language,
                                ));
                            }
                        }
                    } else if let Some(example) = api::media_type_example(media, schemas) {
                        section = section.child(micro_label(
                            ui_text(&ui_language, "Example"),
                            muted_foreground,
                        ));
                        section = section.child(example_code_block(
                            api::format_example_for_media_type(
                                &selected_media_type,
                                &example,
                                schema,
                            ),
                            &selected_media_type,
                            cx.theme(),
                            format!("copy-request-example-{document_id}-{index}"),
                            &ui_language,
                        ));
                    }
                    if let Some(schema_val) = schema {
                        let schema_lines = api::schema_lines("body", schema_val, schemas);
                        if !schema_lines.is_empty() {
                            section = section
                                .child(micro_label(
                                    ui_text(&ui_language, "Schema"),
                                    muted_foreground,
                                ))
                                .child(
                                    v_flex()
                                        .w_full()
                                        .p_2()
                                        .rounded(cx.theme().radius)
                                        .border_1()
                                        .border_color(border)
                                        .bg(cx.theme().muted)
                                        .overflow_x_scrollbar()
                                        .children(schema_lines.into_iter().take(40).map(|line| {
                                            crate::ui::schema_code_line(line, cx.theme())
                                        })),
                                );
                        }
                    }
                }
                details = details.child(section);
            }

            if !operation.callbacks.is_empty() {
                details = details.child(
                    v_flex()
                        .gap_1()
                        .pt_2()
                        .border_t_1()
                        .border_color(border)
                        .child(section_label_owned(
                            ui_text(&self.settings.ui_language, "Callbacks"),
                            cx.theme().foreground,
                        ))
                        .children(operation.callbacks.iter().map(|callback| {
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded(cx.theme().radius)
                                .bg(cx.theme().muted)
                                .child(
                                    Icon::new(assets::IconName::Webhook)
                                        .xsmall()
                                        .text_color(cx.theme().magenta),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(callback.clone()),
                                )
                        })),
                );
            }

            details = details.child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(border)
                    .child(section_label_owned(ui_text(&self.settings.ui_language, "Responses"), cx.theme().foreground)),
            );
            if operation.responses.is_empty() {
                details = details.child(
                    div()
                        .text_sm()
                        .text_color(muted_foreground)
                        .child(ui_text(&self.settings.ui_language, "No documented responses")),
                );
            } else {
                for response in &operation.responses {
                    let response_content_type_key =
                        (document_id, index, response.status.clone());
                    let selected_response_content_type = self
                        .selected_response_content_types
                        .get(&response_content_type_key)
                        .map(String::as_str);
                    details = details.child(response_block(
                        response,
                        schemas,
                        document_id,
                        index,
                        selected_response_content_type,
                        cx.entity(),
                        &ui_language,
                        cx.theme(),
                    ));
                }
            }

            if expanded && request_result_visible && !self.request_result.is_empty() {
                let result_text = self.request_result.clone();
                details = details.child(self.render_response_panel(&result_text, request_pending, cx));
                if !self.request_snippet.is_empty() {
                    details = details.child(
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(muted_foreground)
                                            .child(ui_text(&ui_language, "Request snippets · secrets redacted")),
                                    )
                                    .child(
                                        Clipboard::new("copy-request-snippets")
                                            .label(ui_text(&ui_language, "Copy request snippets"))
                                            .value(self.request_snippet.clone()),
                                    ),
                            )
                            .child(code_block(self.request_snippet.clone(), cx.theme())),
                    );
                }
            }

            let mut card = v_flex()
                .flex_none()
                .w_full()
                .relative()
                .border_1()
                .border_color(border)
                .rounded(cx.theme().radius_lg)
                .overflow_hidden()
                .bg(background)
                .when(selected, |this| this.shadow_sm())
                .child(header)
                .when(expanded, |this| {
                    this.child(details.with_animation(
                        format!("operation-details-{document_id}-{index}"),
                        Animation::new(motion::BASE).with_easing(ease_out_cubic),
                        |element, progress| element.opacity(progress),
                    ))
                });
            if selected {
                card = card.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(method_color),
                );
            }
            card.into_any_element()
        }
}
impl Workspace {
}
