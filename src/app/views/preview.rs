//! Preview pane: endpoint list and operation cards.
use super::*;
use gpui_kit::component::tooltip::Tooltip;

impl Workspace {
        pub(crate) fn render_endpoint_panel(
            &mut self,
            document_id: u64,
            current_index: usize,
            cx: &mut Context<Self>,
        ) -> AnyElement {
            let theme = cx.theme();
            let border = theme.border;
            let muted_foreground = theme.muted_foreground;
            let ui_language = self.settings.ui_language.clone();

            let Some(document) = self.documents.iter().find(|document| document.id == document_id)
            else {
                return div().into_any_element();
            };
            let operations = document.operations.clone();
            let endpoint_display_limit = document.endpoint_display_limit;
            let collapsed_tags = document.collapsed_tags.clone();
            let api_title = document
                .api_info
                .as_ref()
                .map(|info| info.title.clone())
                .unwrap_or_else(|| document.title.clone());
            let tag_external_docs = document
                .api_info
                .as_ref()
                .map(|info| {
                    info.tags
                        .iter()
                        .filter_map(|tag| {
                            tag.external_docs
                                .clone()
                                .map(|url| (tag.name.clone(), url))
                        })
                        .collect::<HashMap<_, _>>()
                })
                .unwrap_or_default();

            let filter = self
                .endpoint_list_filter
                .read(cx)
                .value()
                .trim()
                .to_lowercase();
            let mut tagged_operations: Vec<(String, Vec<usize>)> = Vec::new();
            for (index, operation) in operations.iter().enumerate() {
                if !filter.is_empty()
                    && !format!(
                        "{} {} {} {} {}",
                        operation.method,
                        operation.path,
                        operation.tag,
                        operation.summary,
                        operation.operation_id
                    )
                    .to_lowercase()
                    .contains(&filter)
                {
                    continue;
                }
                if let Some((_, indices)) = tagged_operations
                    .iter_mut()
                    .find(|(tag, _)| tag == &operation.tag)
                {
                    indices.push(index);
                } else {
                    tagged_operations.push((operation.tag.clone(), vec![index]));
                }
            }
            let all_collapsed = !tagged_operations.is_empty()
                && tagged_operations
                    .iter()
                    .all(|(tag, _)| collapsed_tags.contains(tag));

            let header = h_flex()
                .id(format!("endpoint-list-root-{document_id}"))
                .w_full()
                .items_center()
                .gap_1()
                .px_2()
                .py_1p5()
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(|this| this.bg(theme.list_hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(document) = this
                        .documents
                        .iter_mut()
                        .find(|document| document.id == document_id)
                    {
                        let mut tags: Vec<String> = Vec::new();
                        for operation in &document.operations {
                            if !tags.contains(&operation.tag) {
                                tags.push(operation.tag.clone());
                            }
                        }
                        let all_collapsed =
                            tags.iter().all(|tag| document.collapsed_tags.contains(tag));
                        if all_collapsed {
                            for tag in &tags {
                                document.collapsed_tags.remove(tag);
                            }
                        } else {
                            for tag in &tags {
                                document.collapsed_tags.insert(tag.clone());
                            }
                        }
                    }
                    cx.notify();
                }))
                .child(
                    Icon::new(if all_collapsed {
                        assets::IconName::ChevronRight
                    } else {
                        assets::IconName::ChevronDown
                    })
                    .flex_none()
                    .xsmall()
                    .text_color(muted_foreground),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(api_title),
                )
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(muted_foreground)
                        .child(format!("{}", operations.len())),
                );

            let mut list = v_flex().w_full().gap_0p5();
            if operations.is_empty() {
                list = list.child(
                    h_flex()
                        .items_start()
                        .gap_2()
                        .p_2()
                        .text_sm()
                        .text_color(muted_foreground)
                        .child(
                            Icon::new(assets::IconName::FileX)
                                .flex_none()
                                .small(),
                        )
                        .child(div().child(ui_text(&ui_language, "No endpoints documented"))),
                );
            } else if tagged_operations.is_empty() {
                list = list.child(
                    h_flex()
                        .items_start()
                        .gap_2()
                        .p_2()
                        .text_sm()
                        .text_color(muted_foreground)
                        .child(Icon::new(assets::IconName::Search).flex_none().small())
                        .child(div().child(ui_text(
                            &ui_language,
                            "No endpoints match these filters",
                        ))),
                );
            }
            let limited = filter.is_empty() && operations.len() > endpoint_display_limit;
            let mut rendered_endpoints = 0usize;
            for (tag, indices) in tagged_operations {
                if limited && rendered_endpoints >= endpoint_display_limit {
                    break;
                }
                let collapsed = collapsed_tags.contains(&tag) && filter.is_empty();
                let tag_workspace = cx.entity();
                let activation_tag = tag.clone();
                let mut group = v_flex().w_full().gap_0p5().child(
                    clickable_row(
                        format!("endpoint-tag-{document_id}-{tag}"),
                        ui_text(&ui_language, "Toggle tag"),
                        theme,
                        Some(theme.list_hover),
                        move |_window, cx| {
                            let _ = tag_workspace.update(cx, |this, cx| {
                                this.toggle_tag(document_id, &activation_tag, cx);
                            });
                        },
                    )
                    .w_full()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(theme.radius)
                    .aria_expanded(!collapsed)
                        .child(
                            Icon::new(if collapsed {
                                assets::IconName::ChevronRight
                            } else {
                                assets::IconName::ChevronDown
                            })
                            .flex_none()
                            .xsmall()
                            .text_color(muted_foreground),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tag.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(format!("{}", indices.len())),
                        ),
                );
                if !collapsed {
                    if let Some(url) = tag_external_docs.get(&tag).cloned() {
                        group = group.child(
                            h_flex().w_full().px_2().child(
                                Button::new(format!(
                                    "tag-external-docs-{document_id}-{tag}"
                                ))
                                .icon(assets::IconName::ExternalLink)
                                .label(ui_text(&ui_language, "External docs"))
                                .ghost()
                                .small()
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                            ),
                        );
                    }
                    for index in indices {
                        if limited && rendered_endpoints >= endpoint_display_limit {
                            break;
                        }
                        rendered_endpoints += 1;
                        let operation = &operations[index];
                        let selected = index == current_index;
                        let method = operation.method.clone();
                        let label = if operation.summary.is_empty() {
                            operation.path.clone()
                        } else {
                            operation.summary.clone()
                        };
                        let row_label = format!("{} {}", operation.method, operation.path);
                        let endpoint_workspace = cx.entity();
                        group = group.child(
                            clickable_row(
                                format!("endpoint-row-{document_id}-{index}"),
                                row_label,
                                theme,
                                (!selected).then_some(theme.list_hover),
                                move |window, cx| {
                                    let _ = endpoint_workspace.update(cx, |this, cx| {
                                        this.switch_request_tab_operation(
                                            document_id,
                                            index,
                                            window,
                                            cx,
                                        );
                                    });
                                },
                            )
                            .w_full()
                            .gap_2()
                            .pl_6()
                            .pr_2()
                            .py_1p5()
                            .rounded(theme.radius)
                            .bg(if selected {
                                if theme.mode == ThemeMode::Dark {
                                    theme.accent
                                } else {
                                    theme.list_active
                                }
                            } else {
                                theme.transparent
                            })
                            .when(selected, |this| {
                                this.border_l_2()
                                    .border_color(method_color(&method, theme))
                            })
                            .child(
                                    div()
                                        .flex_none()
                                        .min_w(px(52.))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(
                                            if selected && theme.mode == ThemeMode::Dark {
                                                theme.accent_foreground
                                            } else {
                                                method_color(&method, theme)
                                            },
                                        )
                                        .child(method),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .text_color(
                                            if selected && theme.mode == ThemeMode::Dark {
                                                theme.accent_foreground
                                            } else {
                                                theme.foreground
                                            },
                                        )
                                        .when(selected, |this| {
                                            this.font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .when(
                                            operation.deprecated
                                                && !(selected && theme.mode == ThemeMode::Dark),
                                            |this| {
                                                this.text_color(muted_foreground).line_through()
                                            },
                                        )
                                        .when(
                                            operation.deprecated
                                                && selected
                                                && theme.mode == ThemeMode::Dark,
                                            |this| this.line_through(),
                                        )
                                        .child(label),
                                ),
                        );
                    }
                }
                list = list.child(group);
            }
            if limited {
                list = list.child(
                    Button::new(format!("show-more-endpoints-{document_id}"))
                        .label(ui_text_with(
                            &ui_language,
                            "Show {count} more endpoints",
                            &[("{count}", &ENDPOINT_PAGE_SIZE.to_string())],
                        ))
                        .outline()
                        .w_full()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_more_endpoints(document_id, cx);
                        })),
                );
            }

            v_flex()
                .size_full()
                .min_h_0()
                .border_r_1()
                .border_color(border)
                .bg(theme.muted)
                .child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .p_2()
                        .border_b_1()
                        .border_color(border)
                        .child(header)
                        .child(
                            h_flex()
                                .w_full()
                                .gap_1()
                                .child(Input::new(&self.endpoint_list_filter).flex_1()),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(div().w_full().p_2().child(list)),
                )
                .into_any_element()
        }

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
            .py_2p5()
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
                    this.child(
                        Button::new(format!("operation-secured-{document_id}-{index}"))
                            .icon(assets::IconName::Lock)
                            .ghost()
                            .small()
                            .tooltip(ui_text(
                                &self.settings.ui_language,
                                "Secured — authentication required",
                            ))
                            .accessibility_label(ui_text(
                                &self.settings.ui_language,
                                "Secured — authentication required",
                            ))
                            .on_click(|_, _, _| {}),
                    )
                })
                .when(operation_hovered && !expanded, |this| {
                    let jump_method = operation.method.clone();
                    let jump_path = operation.path.clone();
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
                    )
                })
                .child(
                    Icon::new(assets::IconName::ChevronDown)
                        .small()
                        .text_color(muted_foreground)
                        .with_animation(
                            format!("operation-chevron-{document_id}-{index}-{expanded}"),
                            Animation::new(motion::BASE)
                                .with_easing(ease_out_cubic),
                            move |icon, progress| {
                                let angle = if expanded {
                                    std::f32::consts::PI * progress
                                } else {
                                    std::f32::consts::PI * (1.0 - progress)
                                };
                                icon.rotate(Radians(angle))
                            },
                        ),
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
                            .child(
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
                let content_type_selector = Button::new(format!(
                    "request-body-content-type-{document_id}-{index}"
                ))
                .label(selected_media_type.clone())
                .outline()
                .dropdown_caret(true)
                .w_full()
                .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                    if media_types.is_empty() {
                        menu.item(PopupMenuItem::new("No media types declared").disabled(true))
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
                }
                details = details.child(section);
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
    pub(crate) fn render_preview_pane(
        &mut self,
        document_id: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let document = self
            .documents
            .iter()
            .find(|document| document.id == document_id);
        let api_info = document.and_then(|document| document.api_info.clone());
        let operations = document
            .map(|document| document.operations.clone())
            .unwrap_or_default();
        let collapsed_tags = document
            .map(|document| document.collapsed_tags.clone())
            .unwrap_or_default();
        let validation_pending =
            document.is_some_and(|document| document.validation_state.is_pending());
        let spec_version = document
            .and_then(|document| document.spec_document.as_ref())
            .map(|spec| {
                format!(
                    "{} · {}",
                    spec.version_label(),
                    if spec.is_normalized() {
                        "normalized"
                    } else {
                        "normalization unavailable"
                    }
                )
            })
            .unwrap_or_else(|| "Not recognized as OpenAPI".to_string());
        let api_title = api_info
            .as_ref()
            .map(|info| info.title.clone())
            .unwrap_or_else(|| {
                document
                    .map(|document| document.title.clone())
                    .unwrap_or_default()
            });
        let filter_value = self.operation_filter.read(cx).value().to_string();
        let filter = filter_value.trim().to_lowercase();
        let method_filter = self.method_filter.clone();
        let deprecated_only = self.deprecated_only;
        let request_history = self.request_history.clone();
        let ui_language = self.settings.ui_language.clone();
        let border = cx.theme().border;
        let tab_border = cx.theme().border;
        let tab_background = cx.theme().background;
        let muted_foreground = cx.theme().muted_foreground;
        let mono_font = cx.theme().mono_font_family.clone();
        let preview_nav = h_flex()
            .w_full()
            .gap_1()
            .p_1()
            .rounded(cx.theme().radius_lg)
            .bg(cx.theme().muted)
            .children([
                (PreviewSection::Endpoints, "endpoints", ui_text(&self.settings.ui_language, "Endpoints"), operations.len()),
                (PreviewSection::Schemas, "schemas", ui_text(&self.settings.ui_language, "Schemas"), api_info.as_ref().map(|info| info.schemas.len()).unwrap_or(0)),
                (PreviewSection::History, "history", ui_text(&self.settings.ui_language, "History"), request_history.len()),
            ].into_iter().map(|(section, slug, label, count)| {
                Button::new(format!("preview-section-{slug}"))
                    .label(format!("{label} · {count}"))
                    .ghost()
                    .selected(self.preview_section == section)
                    .aria_selected(self.preview_section == section)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preview_section = section;
                        cx.notify();
                    }))
            }));

        let mut preview = v_flex()
            .size_full()
            .min_h_0()
            .border_l_1()
            .border_color(tab_border)
            .bg(tab_background)
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(page_title(api_title))
                            .when_some(
                                api_info.as_ref().filter(|info| !info.version.is_empty()),
                                |this, info| {
                                    this.child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_full()
                                            .border_1()
                                            .border_color(border)
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(format!("v{}", info.version)),
                                    )
                                },
                            )
                            .when(validation_pending, |this| {
                                this.child(
                                    h_flex()
                                        .flex_none()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Icon::new(assets::IconName::LoaderCircle)
                                                .xsmall()
                                                .text_color(muted_foreground),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(muted_foreground)
                                                .child(ui_text(&ui_language, "Validating…")),
                                        ),
                                )
                            })
                            .child(div().flex_1())
                            .child(
                                Button::new("toggle-follow-cursor")
                                    .icon(assets::IconName::FileCode)
                                    .label(ui_text(&ui_language, "Follow cursor"))
                                    .ghost()
                                    .small()
                                    .selected(self.follow_cursor)
                                    .aria_selected(self.follow_cursor)
                                    .tooltip(ui_text(
                                        &ui_language,
                                        "Sync preview to the operation or schema under the editor cursor",
                                    ))
                                    .accessibility_label(ui_text(&ui_language, "Follow editor cursor"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.follow_cursor = !this.follow_cursor;
                                        this.last_followed_line = None;
                                        this.status = ui_text(
                                            &this.settings.ui_language,
                                            if this.follow_cursor {
                                                "Preview now follows editor cursor"
                                            } else {
                                                "Preview no longer follows editor cursor"
                                            },
                                        );
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(div().text_sm().text_color(muted_foreground).child(spec_version)),
            )
            .child(div().w_full().px_4().pt_3().child(preview_nav));
        if let Some(previous_location) = self.preview_nav_history.last().cloned() {
            let back_label = match &previous_location {
                PreviewLocation::Operation { label, .. } => label.clone(),
                PreviewLocation::Schema { name, .. } => name.clone(),
            };
            let trail_items: Vec<String> = self
                .preview_nav_history
                .iter()
                .rev()
                .take(3)
                .rev()
                .map(|loc| match loc {
                    PreviewLocation::Operation { label, .. } => label.clone(),
                    PreviewLocation::Schema { name, .. } => name.clone(),
                })
                .collect();
            preview = preview.child(
                div().w_full().px_4().pt_2().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2p5()
                        .py_1()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(border)
                        .bg(cx.theme().muted)
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("preview-nav-back")
                                        .label(format!(
                                            "← {} {}",
                                            ui_text(&ui_language, "Back to"),
                                            back_label
                                        ))
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.navigate_preview_back(window, cx);
                                        })),
                                )
                                .when(trail_items.len() > 1, |this| {
                                    this.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(trail_items.join(" › ")),
                                    )
                                }),
                        )
                        .child(
                            Button::new("preview-nav-clear")
                                .icon(assets::IconName::X)
                                .ghost()
                                .small()
                                .tooltip(ui_text(&ui_language, "Clear navigation history"))
                                .accessibility_label(ui_text(&ui_language, "Clear navigation history"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.preview_nav_history.clear();
                                    cx.notify();
                                })),
                        ),
                ),
            );
        }
        let pending_scroll = self.pending_preview_scroll.clone();
        let mut preview_items: Vec<AnyElement> = Vec::new();
        let mut scroll_target_index: Option<usize> = None;
        if self.preview_section == PreviewSection::Endpoints {
        if let Some(api_info) = api_info.as_ref() {
            let description = if api_info.description.is_empty() {
                ui_text(&self.settings.ui_language, "No API description provided.")
            } else {
                api_info.description.clone()
            };
            let description_is_long =
                description.lines().count() > 5 || description.chars().count() > 300;
            let displayed_description = if description_is_long && !self.expanded_api_description {
                let mut preview_lines: Vec<&str> = description.lines().take(4).collect();
                let mut clipped = preview_lines.join("\n");
                if clipped.chars().count() > 260 {
                    clipped = clipped.chars().take(260).collect();
                }
                if !clipped.ends_with('…') {
                    clipped.push('…');
                }
                let _ = &mut preview_lines;
                clipped
            } else {
                description.clone()
            };
            preview_items.push(
                v_flex()
                    .flex_none()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .w_full()
                            .text_sm()
                            .child(TextView::markdown(
                                "openapi-info-description",
                                &displayed_description,
                            )),
                    )
                    .when(description_is_long, |this| {
                        this.child(
                            h_flex().child(
                                Button::new("toggle-api-description")
                                    .label(ui_text(
                                        &ui_language,
                                        if self.expanded_api_description {
                                            "Show less"
                                        } else {
                                            "Show more"
                                        },
                                    ))
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.expanded_api_description =
                                            !this.expanded_api_description;
                                        cx.notify();
                                    })),
                            ),
                        )
                    })
                    .into_any_element(),
            );
            let metadata_links = [
                (
                    ui_text(&self.settings.ui_language, "External docs"),
                    api_info.external_docs.clone(),
                ),
                (
                    ui_text(&self.settings.ui_language, "Contact"),
                    api_info.contact_url.clone(),
                ),
                (
                    ui_text(&self.settings.ui_language, "License"),
                    api_info.license_url.clone(),
                ),
            ];
            if metadata_links.iter().any(|(_, url)| url.is_some()) {
                preview_items.push(
                    h_flex()
                        .flex_none()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .children(metadata_links.into_iter().filter_map(|(label, url)| {
                            let url = url?;
                            Some(
                                Button::new(format!("api-metadata-{label}"))
                                    .icon(assets::IconName::ExternalLink)
                                    .label(label)
                                    .ghost()
                                    .small()
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            )
                        }))
                        .into_any_element(),
                );
            }
            if !api_info.servers.is_empty() || !api_info.security_schemes.is_empty() {
                let mut connection_details = v_flex()
                    .w_full()
                    .gap_2()
                    .rounded(cx.theme().radius_lg)
                    .border_1()
                    .border_color(border)
                    .bg(cx.theme().muted)
                    .p_3()
                    .child({
                        let connection_workspace = cx.entity();
                        clickable_row(
                            "connection-details-header",
                            ui_text(&self.settings.ui_language, "Toggle connection details"),
                            cx.theme(),
                            Some(cx.theme().list_hover),
                            move |_window, cx| {
                                let _ = connection_workspace.update(cx, |this, cx| {
                                    this.connection_details_open =
                                        !this.connection_details_open;
                                    cx.notify();
                                });
                            },
                        )
                        .w_full()
                        .justify_between()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(section_label_owned(
                                    ui_text(&self.settings.ui_language, "Connection details"),
                                    cx.theme().foreground,
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child(
                                            ui_text(
                                                &self.settings.ui_language,
                                                "{servers} servers · {schemes} schemes",
                                            )
                                            .replace(
                                                "{servers}",
                                                &api_info.servers.len().to_string(),
                                            )
                                            .replace(
                                                "{schemes}",
                                                &api_info.security_schemes.len().to_string(),
                                            ),
                                        ),
                                ),
                        )
                        .child(
                            Icon::new(if self.connection_details_open {
                                assets::IconName::ChevronUp
                            } else {
                                assets::IconName::ChevronDown
                            })
                            .small()
                            .text_color(muted_foreground),
                        )
                    });
                if self.connection_details_open && !api_info.servers.is_empty() {
                    connection_details = connection_details.child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(assets::IconName::Globe)
                                            .xsmall()
                                            .text_color(muted_foreground),
                                    )
                                    .child(micro_label(
                                        ui_text(&self.settings.ui_language, "Servers"),
                                        muted_foreground,
                                    )),
                            )
                            .children(api_info.servers.iter().map(|server| {
                                div()
                                    .w_full()
                                    .font_family(mono_font.clone())
                                    .text_sm()
                                    .text_color(cx.theme().link)
                                    .child(server.clone())
                            })),
                    );
                }
                if self.connection_details_open && !api_info.security_schemes.is_empty() {
                    connection_details = connection_details.child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(assets::IconName::Lock)
                                            .xsmall()
                                            .text_color(muted_foreground),
                                    )
                                    .child(micro_label(
                                        ui_text(&self.settings.ui_language, "Security · credentials are never saved"),
                                        muted_foreground,
                                    )),
                            )
                            .children(api_info.security_schemes.iter().map(|scheme| {
                                let oauth = scheme.scheme_type == "oauth2";
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(muted_foreground)
                                            .child(format!(
                                                "{} · {}{}{}",
                                                scheme.name,
                                                scheme.scheme_type,
                                                if scheme.location.is_empty() { String::new() } else { format!(" · {}", scheme.location) },
                                                if scheme.description.is_empty() { String::new() } else { format!(" · {}", scheme.description) }
                                            )),
                                    )
                                    .when(oauth, |this| {
                                        this.children(scheme.oauth_flows.iter().map(|flow| {
                                            h_flex()
                                                .w_full()
                                                .flex_wrap()
                                                .items_center()
                                                .gap_2()
                                                .child(micro_label(flow.name.clone(), muted_foreground))
                                                .when(!flow.scopes.is_empty(), |this| {
                                                    this.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted_foreground)
                                                            .child(flow.scopes.join(" · ")),
                                                    )
                                                })
                                                .when_some(flow.authorization_url.clone(), |this, url| {
                                                    this.child(
                                                        Button::new(format!("oauth-authorize-{}-{}", scheme.name, flow.name))
                                                            .label(ui_text(&ui_language, "Open authorization URL"))
                                                            .ghost()
                                                            .small()
                                                            .on_click(move |_, _, cx| cx.open_url(&url)),
                                                    )
                                                })
                                                .when_some(flow.token_url.clone(), |this, url| {
                                                    this.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted_foreground)
                                                            .child(url),
                                                    )
                                                })
                                        }))
                                    })
                            }))
                            .when(
                                api_info
                                    .security_schemes
                                    .iter()
                                    .any(|scheme| scheme.scheme_type == "oauth2"),
                                |this| {
                                    this.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(ui_text(
                                                &ui_language,
                                                "OAuth2 access tokens are sent as Bearer tokens: paste one in Try it out · Auth.",
                                            )),
                                    )
                                },
                            )
                            .child({
                                let has_preset = self
                                    .document_auth_presets
                                    .get(&document_id)
                                    .is_some_and(|(mode, _, secret)| {
                                        mode != "none" && !secret.trim().is_empty()
                                    });
                                let doc_auth_workspace = cx.entity();
                                let current_mode = self.auth_mode.clone();
                                let mode_dropdown = Button::new(format!("doc-auth-mode-{document_id}"))
                                    .label(ui_text(&ui_language, auth_mode_label(&current_mode)))
                                    .outline()
                                    .small()
                                    .dropdown_caret(true)
                                    .dropdown_menu_with_anchor(Anchor::BottomLeft, {
                                        let workspace = doc_auth_workspace.clone();
                                        let lang = ui_language.clone();
                                        let active_mode = current_mode.clone();
                                        move |menu, _, _| {
                                            AUTH_MODES.iter().fold(menu, |menu, mode| {
                                                let ws = workspace.clone();
                                                let mode_value = (*mode).to_string();
                                                menu.item(
                                                    PopupMenuItem::new(ui_text(
                                                        &lang,
                                                        auth_mode_label(mode),
                                                    ))
                                                    .checked(active_mode == *mode)
                                                    .on_click(move |_, window, app| {
                                                        let _ = ws.update(app, |this, cx| {
                                                            this.auth_mode = mode_value.clone();
                                                            let (cred_ph, name_ph) =
                                                                auth_field_placeholders(&this.auth_mode);
                                                            this.bearer_input.update(cx, |s, cx| {
                                                                s.set_placeholder(cred_ph, window, cx);
                                                            });
                                                            this.auth_name_input.update(cx, |s, cx| {
                                                                s.set_placeholder(name_ph, window, cx);
                                                            });
                                                            cx.notify();
                                                        });
                                                    }),
                                                )
                                            })
                                        }
                                    });
                                v_flex()
                                    .w_full()
                                    .gap_1p5()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(border)
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(micro_label(
                                                ui_text(
                                                    &ui_language,
                                                    "Session credentials · inherited by new request tabs",
                                                ),
                                                muted_foreground,
                                            ))
                                            .when(has_preset, |this| {
                                                this.child(status_chip(
                                                    ui_text(&ui_language, "Active"),
                                                    cx.theme().green,
                                                ))
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_1p5()
                                            .child(mode_dropdown)
                                            .when(
                                                matches!(
                                                    auth_mode_value(&current_mode),
                                                    "header" | "query" | "cookie"
                                                ),
                                                |this| {
                                                    this.child(
                                                        div().w(px(130.)).child(
                                                            Input::new(&self.auth_name_input)
                                                                .small()
                                                                .aria_label(ui_text(
                                                                    &ui_language,
                                                                    "API-key name",
                                                                )),
                                                        ),
                                                    )
                                                },
                                            )
                                            .when(auth_mode_value(&current_mode) != "none", |this| {
                                                this.child(
                                                    div().flex_1().min_w(px(150.)).child(
                                                        Input::new(&self.bearer_input)
                                                            .small()
                                                            .aria_label(ui_text(
                                                                &ui_language,
                                                                "Session credential",
                                                            )),
                                                    ),
                                                )
                                            })
                                            .child(
                                                Button::new(format!("doc-auth-save-{document_id}"))
                                                    .label(ui_text(&ui_language, "Apply"))
                                                    .small()
                                                    .primary()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let mode = auth_mode_value(&this.auth_mode).to_string();
                                                        let name = this.auth_name_input.read(cx).value().trim().to_string();
                                                        let secret = this.bearer_input.read(cx).value().to_string();
                                                        if mode == "none" || secret.trim().is_empty() {
                                                            this.document_auth_presets.remove(&document_id);
                                                            this.status = ui_text(
                                                                &this.settings.ui_language,
                                                                "Cleared session credentials for this document",
                                                            );
                                                        } else {
                                                            this.document_auth_presets.insert(
                                                                document_id,
                                                                (mode, name, secret),
                                                            );
                                                            this.status = ui_text(
                                                                &this.settings.ui_language,
                                                                "Saved session credentials for new request tabs (memory only)",
                                                            );
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                            .when(has_preset, |this| {
                                                this.child(
                                                    Button::new(format!("doc-auth-clear-{document_id}"))
                                                        .label(ui_text(&ui_language, "Clear"))
                                                        .ghost()
                                                        .small()
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            this.document_auth_presets.remove(&document_id);
                                                            this.bearer_input.update(cx, |s, cx| {
                                                                s.set_value(String::new(), window, cx);
                                                            });
                                                            this.status = ui_text(
                                                                &this.settings.ui_language,
                                                                "Cleared session credentials for this document",
                                                            );
                                                            cx.notify();
                                                        })),
                                                )
                                            }),
                                    )
                            }),
                    );
                }
                preview_items.push(connection_details.flex_none().into_any_element());
            }
        }
        }
        if self.preview_section == PreviewSection::Endpoints {
        let method_counts: Vec<(String, usize)> = ["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "HEAD", "TRACE"]
            .iter()
            .filter_map(|method| {
                let count = operations
                    .iter()
                    .filter(|operation| operation.method == *method)
                    .count();
                (count > 0 || method_filter == *method).then(|| (method.to_string(), count))
            })
            .collect();
        let method_chips = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(
                Button::new("method-chip-all")
                    .label(format!(
                        "{} · {}",
                        ui_text(&self.settings.ui_language, "All"),
                        operations.len()
                    ))
                    .ghost()
                    .small()
                    .selected(method_filter.is_empty())
                    .aria_selected(method_filter.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.method_filter.clear();
                        cx.notify();
                    })),
            )
            .children(method_counts.iter().map(|(method, count)| {
                let selected = method_filter == *method;
                let value = method.clone();
                let color = method_color(method, cx.theme());
                Button::new(format!("method-chip-{method}"))
                    .label(format!("{method} · {count}"))
                    .ghost()
                    .small()
                    .selected(selected)
                    .aria_selected(selected)
                    .text_color(color)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.method_filter == value {
                            this.method_filter.clear();
                        } else {
                            this.method_filter = value.clone();
                        }
                        cx.notify();
                    }))
            }));
        let deprecated_filter_button = Button::new("deprecated-filter")
            .label(ui_text(&self.settings.ui_language, "Deprecated only"))
            .ghost()
            .selected(deprecated_only)
            .aria_selected(deprecated_only)
            .accessibility_label(ui_text(&self.settings.ui_language, if deprecated_only {
                "Show only deprecated endpoints, selected"
            } else {
                "Show only deprecated endpoints"
            }))
            .tooltip(if deprecated_only {
                "Show all endpoints"
            } else {
                "Show only deprecated endpoints"
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.deprecated_only = !this.deprecated_only;
                cx.notify();
            }));
        preview = preview.child(
            div()
                .w_full()
                .px_4()
                .pt_3()
                .child(
            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(section_label_owned(ui_text(&self.settings.ui_language, "Endpoints"), cx.theme().foreground))
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted_foreground)
                                .child(format!(
                                    "{} {}",
                                    operations.len(),
                                    ui_text(&self.settings.ui_language, "documented")
                                )),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(Input::new(&self.operation_filter).flex_1().min_w(px(140.)))
                        .child(deprecated_filter_button)
                        .when(!filter_value.trim().is_empty(), |this| {
                            this.child(
                                Button::new("clear-endpoint-filter")
                                    .label(ui_text(&self.settings.ui_language, "Clear search"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.operation_filter.update(cx, |state, cx| {
                                            state.set_value(String::new(), window, cx);
                                        });
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .when(!method_counts.is_empty(), |this| this.child(method_chips))
                )
        );
        let filtered_count = operations
            .iter()
            .filter(|operation| {
                (filter.is_empty()
                    || format!(
                        "{} {} {} {} {}",
                        operation.method,
                        operation.path,
                        operation.tag,
                        operation.summary,
                        operation.operation_id
                    )
                    .to_lowercase()
                    .contains(&filter))
                    && (method_filter.is_empty() || operation.method == method_filter)
                    && (!deprecated_only || operation.deprecated)
            })
            .count();
        let mut active_filters = Vec::new();
        if !filter_value.trim().is_empty() {
            active_filters.push(ui_text_with(
                &self.settings.ui_language,
                "Search: {query}",
                &[("{query}", filter_value.trim())],
            ));
        }
        if !method_filter.is_empty() {
            active_filters.push(ui_text_with(
                &self.settings.ui_language,
                "Method: {method}",
                &[("{method}", &method_filter)],
            ));
        }
        if deprecated_only {
            active_filters.push(ui_text(
                &self.settings.ui_language,
                "Deprecated only",
            ));
        }
        let has_active_filters = !active_filters.is_empty();
        preview = preview.child(
            div()
                .w_full()
                .px_4()
                .pt_2()
                .child(div().text_sm().text_color(muted_foreground).child(
                    if has_active_filters {
                        ui_text_with(
                            &self.settings.ui_language,
                            "{shown} of {total} endpoints match",
                            &[
                                ("{shown}", &filtered_count.to_string()),
                                ("{total}", &operations.len().to_string()),
                            ],
                        )
                    } else {
                        ui_text_with(
                            &self.settings.ui_language,
                            "Showing {count} endpoints",
                            &[("{count}", &filtered_count.to_string())],
                        )
                    },
                )),
        );
        if has_active_filters {
            preview = preview.child(
                div()
                    .w_full()
                    .px_4()
                    .pt_1()
                    .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(muted_foreground)
                            .child(format!("{} · {}", ui_text(&self.settings.ui_language, "Active filters"), active_filters.join(" · "))),
                    )
                    .child(
                        Button::new("clear-all-endpoint-filters")
                            .label(ui_text(&self.settings.ui_language, "Clear filters"))
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.operation_filter.update(cx, |state, cx| {
                                    state.set_value(String::new(), window, cx);
                                });
                                this.method_filter.clear();
                                this.deprecated_only = false;
                                this.status = ui_text(&this.settings.ui_language, "Endpoint filters cleared");
                                cx.notify();
                            })),
                    )
                    .with_animation(
                        "active-endpoint-filters",
                        Animation::new(motion::FAST),
                        |element, progress| element.opacity(progress),
                    ),
                    ),
            );
        }
        if operations.is_empty() {
            let has_api = api_info.is_some();
            preview_items.push(
                div()
                    .flex_none()
                    .w_full()
                    .child(empty_state(
                        if has_api {
                            assets::IconName::FileCode
                        } else {
                            assets::IconName::Hexagon
                        },
                        ui_text(&self.settings.ui_language, if has_api {
                            "No endpoints documented"
                        } else {
                            "Start exploring an API"
                        }),
                        ui_text(&self.settings.ui_language, if has_api {
                            "This OpenAPI document has no endpoints. Open another document or load the sample to explore operations."
                        } else {
                            "Open an OpenAPI file or URL, or load the sample to see endpoints and schemas."
                        }),
                        vec![
                            Button::new("empty-open-file")
                                .label(ui_text(&self.settings.ui_language, "Open file…"))
                                .on_click(cx.listener(|this, _, window, cx| this.on_open(&OpenDocument, window, cx)))
                                .into_any_element(),
                            Button::new("empty-open-url")
                                .label(ui_text(&self.settings.ui_language, "Open URL…"))
                                .on_click(cx.listener(|this, _, window, cx| this.on_open_url(&OpenUrl, window, cx)))
                                .into_any_element(),
                            Button::new("empty-load-sample")
                                .label(ui_text(&self.settings.ui_language, "Load sample"))
                                .primary()
                                .on_click(cx.listener(|this, _, window, cx| this.on_load_sample(&LoadSample, window, cx)))
                                .into_any_element(),
                        ],
                        cx.theme(),
                    ))
                    .into_any_element(),
            );
        }
        let mut tagged_operations: Vec<(String, Vec<usize>)> = Vec::new();
        for (index, operation) in operations.iter().enumerate() {
            if !filter.is_empty()
                && !format!(
                    "{} {} {} {} {}",
                    operation.method,
                    operation.path,
                    operation.tag,
                    operation.summary,
                    operation.operation_id
                )
                .to_lowercase()
                .contains(&filter)
            {
                continue;
            }
            if (!method_filter.is_empty() && operation.method != method_filter)
                || (deprecated_only && !operation.deprecated)
            {
                continue;
            }
            if let Some((_, indices)) = tagged_operations
                .iter_mut()
                .find(|(tag, _)| tag == &operation.tag)
            {
                indices.push(index);
            } else {
                tagged_operations.push((operation.tag.clone(), vec![index]));
            }
        }
        if !operations.is_empty() && tagged_operations.is_empty() {
            preview_items.push(
                div()
                    .flex_none()
                    .w_full()
                    .child(empty_state(
                        assets::IconName::Search,
                        ui_text(&self.settings.ui_language, "No endpoints match these filters"),
                        ui_text(&self.settings.ui_language, "Try a broader search or method to see more endpoints."),
                        vec![
                            Button::new("clear-filters-empty")
                                .label(ui_text(&self.settings.ui_language, "Clear filters"))
                                .outline()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.operation_filter.update(cx, |state, cx| {
                                        state.set_value(String::new(), window, cx);
                                    });
                                    this.method_filter.clear();
                                    this.deprecated_only = false;
                                    this.status = ui_text(&this.settings.ui_language, "Endpoint filters cleared");
                                    cx.notify();
                                }))
                                .into_any_element(),
                        ],
                        cx.theme(),
                    ))
                    .into_any_element(),
            );
        }
        for (tag, indices) in tagged_operations {
            let collapsed = collapsed_tags.contains(&tag);
            let description = api_info
                .as_ref()
                .and_then(|info| info.tags.iter().find(|tag_info| tag_info.name == tag))
                .map(|tag_info| tag_info.description.clone())
                .unwrap_or_default();
            let has_description = !description.is_empty();
            let tag_workspace = cx.entity();
            let activation_tag = tag.clone();
            let header = clickable_row(
                format!("tag-header-{document_id}-{tag}"),
                ui_text(&self.settings.ui_language, "Toggle tag"),
                cx.theme(),
                Some(cx.theme().list_hover),
                move |_window, cx| {
                    let _ = tag_workspace.update(cx, |this, cx| {
                        this.toggle_tag(document_id, &activation_tag, cx);
                    });
                },
            )
            .w_full()
            .gap_2()
            .py_1()
                .child(section_label_owned(tag.clone(), cx.theme().foreground))
                .when(has_description, |this| {
                    this.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(muted_foreground)
                            .child(description),
                    )
                })
                .when(!has_description, |this| this.child(div().flex_1()))
                .child(
                    Icon::new(assets::IconName::ChevronDown)
                        .small()
                        .text_color(muted_foreground)
                        .with_animation(
                            format!("tag-chevron-{document_id}-{tag}-{collapsed}"),
                            Animation::new(motion::BASE)
                                .with_easing(ease_out_cubic),
                            move |icon, progress| {
                                let angle = if collapsed {
                                    std::f32::consts::PI * (1.0 - progress)
                                } else {
                                    std::f32::consts::PI * progress
                                };
                                icon.rotate(Radians(angle))
                            },
                        ),
                );
            preview_items.push(
                div()
                    .flex_none()
                    .w_full()
                    .pt_2()
                    .child(header)
                    .into_any_element(),
            );
            if !collapsed {
                for index in indices {
                    if let Some(operation) = operations.get(index) {
                        if pending_scroll == Some(PreviewScrollTarget::Operation(index)) {
                            scroll_target_index = Some(preview_items.len());
                        }
                        preview_items.push(self.render_operation_card(
                            document_id,
                            index,
                            operation,
                            api_info.as_ref(),
                            cx,
                        ));
                    }
                }
            }
        }
        }
        if self.preview_section == PreviewSection::Schemas {
            let (schema_items, schema_target) =
                self.render_schemas_section(pending_scroll.as_ref(), cx);
            let offset = preview_items.len();
            if let Some(rel_ix) = schema_target {
                scroll_target_index = Some(offset + rel_ix);
            }
            preview_items.extend(schema_items);
        }
        if self.preview_section == PreviewSection::History {
            preview_items.push(
                div()
                    .flex_none()
                    .w_full()
                    .child(self.render_history_section(cx))
                    .into_any_element(),
            );
        }

        if let Some(target_ix) = scroll_target_index {
            self.preview_scroll_handle.scroll_to_top_of_item(target_ix);
            if self.pending_preview_scroll_passes > 1 {
                self.pending_preview_scroll_passes -= 1;
                cx.notify();
            } else {
                self.pending_preview_scroll = None;
                self.pending_preview_scroll_passes = 0;
            }
        } else if self.pending_preview_scroll.is_some() {
            self.pending_preview_scroll = None;
            self.pending_preview_scroll_passes = 0;
        }

        preview = preview.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("preview-body-scroll")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_4()
                        .overflow_y_scroll()
                        .track_scroll(&self.preview_scroll_handle)
                        .children(preview_items),
                )
                .vertical_scrollbar(&self.preview_scroll_handle),
        );
        preview.into_any_element()
    }
    pub(crate) fn render_history_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let request_history = self.request_history.clone();
        let mono_font = cx.theme().mono_font_family.clone();
        let muted_foreground = cx.theme().muted_foreground;
        let mut preview_body = v_flex();
            preview_body = preview_body.child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(section_label_owned(ui_text(&self.settings.ui_language, "Recent requests"), cx.theme().foreground))
                    .child(div().text_sm().text_color(muted_foreground).child(ui_text(&self.settings.ui_language, "History reopens the operation, not input values or credentials; review the request before sending.")))
                    .when(request_history.is_empty(), |this| {
                        this.child(empty_state(
                            assets::IconName::Send,
                            ui_text(&self.settings.ui_language, "No requests yet"),
                            ui_text(&self.settings.ui_language, "Send a request from an endpoint to see it here."),
                            Vec::new(),
                            cx.theme(),
                        ))
                    })
                    .children(request_history.iter().take(50).enumerate().map(|(index, entry)| {
                        let method = entry.method.clone();
                        let path = entry.operation_path.clone();
                        let operation_url = entry.url.clone();
                        let status = entry.status.clone();
                        let timestamp = entry.timestamp;
                        let history_now = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs();
                        let history_relative = relative_history_time(
                            timestamp,
                            history_now,
                            &self.settings.ui_language,
                        );
                        let history_status_color =
                            status_color(&status, cx.theme());
                        let history_content = h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                method_badge(&method, cx.theme())
                                    .min_w(px(58.))
                                    .px_2()
                                    .py_1(),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_sm()
                                            .truncate()
                                            .child(path.clone()),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .truncate()
                                            .child(operation_url.clone()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_none()
                                    .items_end()
                                    .gap_1()
                                    .child(status_chip(
                                        format!("HTTP {status}"),
                                        history_status_color,
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(history_relative),
                                    ),
                            );
                        let history_radius = cx.theme().radius_lg;
                        let history_focus = cx.theme().blue;
                        let activate_history = {
                            let method = method.clone();
                            let path = path.clone();
                            let operation_url = operation_url.clone();
                            move |this: &mut Workspace,
                                  window: &mut Window,
                                  cx: &mut Context<Workspace>| {
                                let found = this.active().and_then(|document| {
                                    document
                                        .operations
                                        .iter()
                                        .position(|operation| {
                                            operation.method == method && operation.path == path
                                        })
                                        .map(|index| (document.id, index))
                                });
                                if let Some((document_id, index)) = found {
                                    this.request_result.clear();
                                    this.request_result_document = None;
                                    this.request_result_operation = None;
                                    this.request_validation_message.clear();
                                    this.preview_section = PreviewSection::Endpoints;
                                    this.open_request_tab(document_id, index, window, cx);
                                    this.status = if this.settings.ui_language == "es" {
                                        format!("Restaurada {method} {operation_url} · revisa los datos antes de enviar")
                                    } else {
                                        format!("Restored {method} {operation_url} · review inputs before sending")
                                    };
                                } else {
                                    this.status = ui_text(&this.settings.ui_language, "The saved operation is no longer in this document");
                                }
                                cx.notify();
                            }
                        };
                        panel_card(cx.theme())
                            .w_full()
                            .id(format!("history-{timestamp}-{method}-{index}"))
                            .cursor_pointer()
                            .aria_label(format!("{method} {path} · HTTP {status}"))
                            .hover(|this| this.bg(cx.theme().muted))
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(move |style| {
                                style
                                    .rounded(history_radius)
                                    .border_2()
                                    .border_color(history_focus)
                            })
                            .on_key_down(cx.listener({
                                let activate = activate_history.clone();
                                move |this, event: &KeyDownEvent, window, cx| {
                                    if is_activation_key(event) {
                                        activate(this, window, cx);
                                    }
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                activate_history(this, window, cx)
                            }))
                            .child(history_content)
                    })),
            );
        preview_body.into_any_element()
    }
    pub(crate) fn render_schemas_section(
        &mut self,
        pending_scroll: Option<&PreviewScrollTarget>,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Option<usize>) {
        let document_id = self.active().map(|document| document.id).unwrap_or_default();
        let document = self.documents.iter().find(|document| document.id == document_id);
        let api_info = document.and_then(|document| document.api_info.clone());
        let operations = document.map(|document| document.operations.clone()).unwrap_or_default();
        let collapsed_schemas = document
            .map(|document| document.collapsed_schemas.clone())
            .unwrap_or_default();
        let collapsed_schema_nodes = document
            .map(|document| document.collapsed_schema_nodes.clone())
            .unwrap_or_default();
        let schema_display_limit = document
            .map(|document| document.schema_display_limit)
            .unwrap_or(SCHEMA_PAGE_SIZE);
        let focused_schema = self.focused_schema.clone();
        let filter_value = self.operation_filter.read(cx).value().to_string();
        let filter = filter_value.trim().to_lowercase();
        let muted_foreground = cx.theme().muted_foreground;
        let mut items: Vec<AnyElement> = Vec::new();
        let mut scroll_target: Option<usize> = None;
        if let Some(api_info) = api_info.as_ref() {
            items.push(
                v_flex()
                    .flex_none()
                    .w_full()
                    .gap_2()
                    .pt_2()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(section_label_owned(
                                ui_text(&self.settings.ui_language, "Schemas"),
                                cx.theme().foreground,
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(muted_foreground)
                                    .child(format!(
                                        "{} {}",
                                        api_info.schemas.len(),
                                        ui_text(&self.settings.ui_language, "total · read-only definitions")
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .child(Input::new(&self.operation_filter).flex_1())
                            .when(!filter_value.trim().is_empty(), |this| {
                                this.child(
                                    Button::new("clear-schema-filter")
                                        .label(ui_text(&self.settings.ui_language, "Clear search"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.operation_filter.update(cx, |state, cx| {
                                                state.set_value(String::new(), window, cx);
                                            });
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_foreground)
                            .child(ui_text(&self.settings.ui_language, "Search schema names to find definitions and references.")),
                    )
                    .into_any_element(),
            );
            let matching_schemas = api_info
                .schemas
                .iter()
                .filter(|(name, _)| filter.is_empty() || name.to_lowercase().contains(&filter))
                .collect::<Vec<_>>();
            let visible_schema_count = if filter.is_empty() {
                matching_schemas.len().min(schema_display_limit)
            } else {
                matching_schemas.len()
            };
            let mut schema_usages = api_info
                .schemas
                .iter()
                .map(|(name, _)| (name.clone(), Vec::new()))
                .collect::<Vec<(String, Vec<usize>)>>();
            for (operation_index, operation) in operations.iter().enumerate() {
                for referenced_schema in api::operation_schema_references(operation) {
                    if let Some((_, operation_indices)) = schema_usages
                        .iter_mut()
                        .find(|(schema_name, _)| schema_name == &referenced_schema)
                    {
                        operation_indices.push(operation_index);
                    }
                }
            }
            items.push(
                div()
                    .flex_none()
                    .w_full()
                    .text_sm()
                    .text_color(muted_foreground)
                    .child(format!(
                        "{} {} {} {}{}",
                        ui_text(&self.settings.ui_language, "Showing"),
                        visible_schema_count,
                        ui_text(&self.settings.ui_language, "of"),
                        format!("{} {}", matching_schemas.len(), ui_text(&self.settings.ui_language, "matching schemas")),
                        if filter.is_empty() && matching_schemas.len() > schema_display_limit {
                            format!(" · {}", ui_text(&self.settings.ui_language, "filter to reveal any schema"))
                        } else {
                            String::new()
                        }
                    ))
                    .into_any_element(),
            );
            if matching_schemas.is_empty() {
                let schemas_empty = api_info.schemas.is_empty();
                let actions = if schemas_empty {
                    Vec::new()
                } else {
                    vec![
                        Button::new("clear-schema-search-empty")
                            .label(ui_text(&self.settings.ui_language, "Clear schema search"))
                            .outline()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.operation_filter.update(cx, |state, cx| {
                                    state.set_value(String::new(), window, cx);
                                });
                                cx.notify();
                            }))
                            .into_any_element(),
                    ]
                };
                items.push(
                    div()
                        .flex_none()
                        .w_full()
                        .child(empty_state(
                            if schemas_empty {
                                assets::IconName::FileBraces
                            } else {
                                assets::IconName::Search
                            },
                            ui_text(&self.settings.ui_language, if schemas_empty {
                                "No reusable schemas defined"
                            } else {
                                "No schemas match this search"
                            }),
                            ui_text(&self.settings.ui_language, if schemas_empty {
                                "This document does not define any reusable schemas."
                            } else {
                                "Try a different schema name or clear the search to see all definitions."
                            }),
                            actions,
                            cx.theme(),
                        ))
                        .into_any_element(),
                );
            }
            for (name, schema) in matching_schemas.iter().take(visible_schema_count).copied() {
                let schema_name = name.clone();
                let is_collapsed = collapsed_schemas.contains(name);
                let is_focused = focused_schema.as_deref() == Some(name.as_str());
                let referring_operations = schema_usages
                    .iter()
                    .find(|(schema_name, _)| schema_name == name)
                    .map(|(_, operation_indices)| operation_indices.as_slice())
                    .unwrap_or_default();
                let lines = api::schema_lines(name, schema, &api_info.schemas);
                let node_keys = lines
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| schema_node_has_children(&lines, *index))
                    .map(|(index, _)| format!("{name}:{index}"))
                    .collect::<Vec<_>>();
                let any_node_expanded = node_keys
                    .iter()
                    .any(|key| !collapsed_schema_nodes.contains(key));
                let toggle_all_label = ui_text(
                    &self.settings.ui_language,
                    if any_node_expanded {
                        "Collapse all"
                    } else {
                        "Expand all"
                    },
                );
                let header_toggle_keys = node_keys.clone();
                let focused_fragment = if is_focused {
                    ui_text(&self.settings.ui_language, ", focused")
                } else {
                    String::new()
                };
                let mut schema_card = panel_card(cx.theme())
                    .w_full()
                    .border_color(if is_focused { cx.theme().blue } else { cx.theme().border })
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(format!("schema-toggle-{document_id}-{name}"))
                                    .label(format!("{} {}", if is_collapsed { "▸" } else { "▾" }, name))
                                    .ghost()
                                    .flex_1()
                                    .selected(is_focused)
                                    .aria_selected(is_focused)
                                    .accessibility_label(ui_text_with(
                                        &self.settings.ui_language,
                                        "{action} schema {name}{focused}",
                                        &[
                                            (
                                                "{action}",
                                                if is_collapsed { "Expand" } else { "Collapse" },
                                            ),
                                            ("{name}", name),
                                            (
                                                "{focused}",
                                                &focused_fragment,
                                            ),
                                        ],
                                    ))
                                    .tooltip(ui_text_with(
                                        &self.settings.ui_language,
                                        "{action} schema {name}",
                                        &[
                                            (
                                                "{action}",
                                                if is_collapsed { "Expand" } else { "Collapse" },
                                            ),
                                            ("{name}", name),
                                        ],
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(document) = this.documents.iter_mut().find(|document| document.id == document_id) {
                                            if !document.collapsed_schemas.remove(&schema_name) {
                                                document.collapsed_schemas.insert(schema_name.clone());
                                            }
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child({
                                let jump_schema = name.clone();
                                let ref_pointer = format!("#/components/schemas/{name}");
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap_0p5()
                                    .pr_1()
                                    .child(
                                        Clipboard::new(format!("copy-schema-ref-{document_id}-{name}"))
                                            .label(ui_text(&self.settings.ui_language, "Copy $ref"))
                                            .value(ref_pointer),
                                    )
                                    .child(
                                        Button::new(format!("jump-schema-source-{document_id}-{name}"))
                                            .icon(assets::IconName::FileCode)
                                            .ghost()
                                            .small()
                                            .tooltip(ui_text(&self.settings.ui_language, "Jump to source"))
                                            .accessibility_label(ui_text(
                                                &self.settings.ui_language,
                                                "Jump to source",
                                            ))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.jump_to_schema_source(
                                                    document_id,
                                                    &jump_schema,
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    )
                            })
                            .when(!is_collapsed && !node_keys.is_empty(), |this| {
                                this.child(
                                    Button::new(format!("schema-toggle-all-{document_id}-{name}"))
                                        .label(toggle_all_label)
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(document) = this
                                                .documents
                                                .iter_mut()
                                                .find(|document| document.id == document_id)
                                            {
                                                for key in &header_toggle_keys {
                                                    if any_node_expanded {
                                                        document
                                                            .collapsed_schema_nodes
                                                            .insert(key.clone());
                                                    } else {
                                                        document.collapsed_schema_nodes.remove(key);
                                                    }
                                                }
                                            }
                                            cx.notify();
                                        })),
                                )
                            }),
                    );
                if !is_collapsed && !referring_operations.is_empty() {
                    schema_card = schema_card.child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .px_2()
                            .pt_1()
                            .children(referring_operations.iter().map(|operation_index| {
                                let operation = &operations[*operation_index];
                                let label = ui_text_with(
                                    &self.settings.ui_language,
                                    "Used by {method} {path}",
                                    &[
                                        ("{method}", &operation.method),
                                        ("{path}", &operation.path),
                                    ],
                                );
                                let operation_index = *operation_index;
                                Button::new(format!("schema-use-{document_id}-{name}-{operation_index}"))
                                    .label(label)
                                    .ghost()
                                    .w_full()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.navigate_to_referring_operation(
                                            document_id,
                                            operation_index,
                                            window,
                                            cx,
                                        );
                                    }))
                            })),
                    );
                }
                if !is_collapsed {
                    let schema_line_hover = cx.theme().list_hover;
                    let schema_line_radius = cx.theme().radius;
                    let visible_lines = visible_schema_tree_lines(
                        name,
                        &lines,
                        &collapsed_schema_nodes,
                    );
                    schema_card = schema_card.child(
                        v_flex()
                            .w_full()
                            .p_2()
                            .bg(cx.theme().background)
                            .overflow_x_scrollbar()
                            .children(visible_lines.into_iter().map(|(line_index, line, has_children, node_collapsed)| {
                                let node_key = format!("{name}:{line_index}");
                                let disclosure = if has_children {
                                    let toggle_key = node_key.clone();
                                    Button::new(format!("schema-node-{document_id}-{name}-{line_index}"))
                                        .label(if node_collapsed { "▸" } else { "▾" })
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_schema_node(document_id, toggle_key.clone(), cx);
                                        }))
                                        .into_any_element()
                                } else {
                                    div().w(px(18.)).into_any_element()
                                };
                                let trimmed = line.trim();
                                let line_content = if let Some(target) = trimmed.strip_prefix("→ #/components/schemas/") {
                                    let target = target.replace("~1", "/").replace("~0", "~");
                                    let exists = api_info.schemas.iter().any(|(candidate, _)| candidate == &target);
                                    if exists {
                                        let workspace = cx.entity();
                                        let click_target = target.clone();
                                        let go_to_definition = ui_text(&self.settings.ui_language, "Go to definition");
                                        Button::new(format!("schema-ref-{name}-{target}-{line_index}"))
                                            .label(format!("→ {target}"))
                                            .ghost()
                                            .text_color(cx.theme().link)
                                            .tooltip(go_to_definition.clone())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.navigate_to_schema_definition(
                                                    document_id,
                                                    click_target.clone(),
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .context_menu({
                                                let target = target.clone();
                                                let workspace = workspace.clone();
                                                let go_to_definition = go_to_definition.clone();
                                                move |menu, _, _| {
                                                    let workspace = workspace.clone();
                                                    let target = target.clone();
                                                    menu.item(
                                                        PopupMenuItem::new(go_to_definition.clone())
                                                            .on_click(move |_, window, app| {
                                                                let _ = workspace.update(
                                                                    app,
                                                                    |this, cx| {
                                                                        this.navigate_to_schema_definition(
                                                                            document_id,
                                                                            target.clone(),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                }
                                            })
                                            .into_any_element()
                                    } else {
                                        schema_code_line(line, cx.theme())
                                    }
                                } else {
                                    schema_code_line(line, cx.theme())
                                };
                                h_flex()
                                    .w_full()
                                    .items_start()
                                    .gap_1()
                                    .px_1()
                                    .rounded(schema_line_radius)
                                    .hover(|this| this.bg(schema_line_hover))
                                    .child(disclosure)
                                    .child(line_content)
                            })),
                    );
                }
                if matches!(pending_scroll, Some(PreviewScrollTarget::Schema(target)) if target == name) {
                    scroll_target = Some(items.len());
                }
                items.push(schema_card.flex_none().into_any_element());
            }
            if filter.is_empty() && matching_schemas.len() > schema_display_limit {
                items.push(
                    div()
                        .flex_none()
                        .w_full()
                        .child(
                            Button::new(format!("show-more-schemas-{document_id}"))
                                .label(ui_text_with(
                                    &self.settings.ui_language,
                                    "Show {count} more schemas",
                                    &[("{count}", &SCHEMA_PAGE_SIZE.to_string())],
                                ))
                                .outline()
                                .w_full()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.show_more_schemas(document_id, cx);
                                })),
                        )
                        .into_any_element(),
                );
            }
        } else {
            items.push(
                div()
                    .flex_none()
                    .w_full()
                    .child(empty_state(
                        assets::IconName::FileBraces,
                        ui_text(&self.settings.ui_language, "Schemas unavailable"),
                        ui_text(&self.settings.ui_language, "Schemas are available when this document is recognized as OpenAPI."),
                        Vec::new(),
                        cx.theme(),
                    ))
                    .into_any_element(),
            );
        }
        (items, scroll_target)
    }
}
